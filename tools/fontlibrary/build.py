"""Choose the font library's families and fetch each face once to measure it.

    py tools/fontlibrary/build.py <cache-dir>

Applies rules.json to Google Fonts' own data (popularity, category, style
tags), resolves each chosen style to the static TrueType file Google serves
for it, downloads it into <cache-dir> (kept between runs), and writes
<cache-dir>/faces.json: every face with its URL, SHA-256 and size. Then run

    cargo run --release --example fontlibrary -- <cache-dir>/faces.json

which draws every face, measures its letters, and writes the catalogue the
engine carries (src/codec/pdf/library/catalogue.json).

Nothing here names a family except `standIns` and `alike` in rules.json,
which are facts about particular faces, each with where it is stated.
"""

import csv
import hashlib
import io
import json
import os
import re
import sys
import time
import urllib.parse
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
# Google serves whole static TrueType files, not per-script WOFF2 slices, to a
# client it cannot place as a browser that reads anything newer. That is the
# form a PDF can embed. (Name an old Internet Explorer and it serves EOT.)
AGENT = "Mozilla/4.0"


def fetch(url, cache=None, attempts=4):
    if cache and os.path.exists(cache):
        with open(cache, "rb") as file:
            return file.read()
    last = None
    for attempt in range(attempts):
        try:
            request = urllib.request.Request(url, headers={"User-Agent": AGENT})
            with urllib.request.urlopen(request, timeout=60) as response:
                data = response.read()
            if cache:
                os.makedirs(os.path.dirname(cache), exist_ok=True)
                with open(cache + ".part", "wb") as file:
                    file.write(data)
                os.replace(cache + ".part", cache)
            return data
        except Exception as error:  # noqa: BLE001 - retried, then reported
            last = error
            time.sleep(1 + attempt * 2)
    raise RuntimeError(f"{url}: {last}")


def metadata(rules, cache_dir):
    raw = fetch(rules["metadata"], os.path.join(cache_dir, "metadata.json")).decode("utf8")
    # The endpoint prefixes its JSON with a guard against script inclusion.
    return json.loads(raw[raw.index("{"):])["familyMetadataList"]


def tags(rules, cache_dir):
    url = rules["repository"] + "/tags/all/families.csv"
    text = fetch(url, os.path.join(cache_dir, "families.csv")).decode("utf8")
    out = {}
    for row in csv.reader(io.StringIO(text)):
        if len(row) >= 4 and row[2].startswith("/"):
            try:
                out.setdefault(row[0], {})[row[2]] = float(row[3])
            except ValueError:
                pass
    return out


def eligible(family, rules):
    # Families made for another script first (Japanese, Arabic…) are left to
    # the fallback fonts, which already cover every script.
    return (
        family.get("isOpenSource")
        and rules["subset"] in family.get("subsets", [])
        and family.get("primaryScript", "") in ("", rules["primaryScript"])
        and not family.get("colorCapabilities")
    )


def choose(families, family_tags, rules):
    """The chosen families, most popular first, with the classes that chose them."""
    pool = sorted((f for f in families if eligible(f, rules)), key=lambda f: f["popularity"])
    chosen = {}

    def take(family, reason):
        chosen.setdefault(family["family"], {"family": family, "reasons": []})["reasons"].append(reason)

    for family in pool[: rules["mostPopular"]]:
        take(family, "popular")
    classes = {}
    for family in pool:
        for tag, weight in family_tags.get(family["family"], {}).items():
            if weight >= rules["classTagWeight"] and any(tag.startswith(p) for p in rules["classPrefixes"]):
                classes.setdefault(tag, []).append(family)
    for tag, members in sorted(classes.items()):
        for family in members[: rules["perClass"]]:
            take(family, tag)
    for category, count in rules["perCategory"].items():
        for family in [f for f in pool if f.get("category") == category][:count]:
            take(family, "category " + category)
    by_name = {f["family"]: f for f in families}
    for name in rules["standIns"]:
        if name in by_name:
            take(by_name[name], "stand-in")
        else:
            print(f"stand-in {name} is not on Google Fonts", file=sys.stderr)
    return sorted(chosen.values(), key=lambda entry: entry["family"]["popularity"])


def styles_of(family, rules):
    """The styles to fetch: each wanted weight and slant the family has, or
    its nearest weight when it lacks that one exactly."""
    have = []
    for key in family.get("fonts", {}):
        match = re.fullmatch(r"(\d+)(i?)", key)
        if match:
            have.append((int(match.group(1)), match.group(2) == "i"))
    picked = []
    for wanted in rules["styles"]:
        same_slant = [weight for weight, italic in have if italic == wanted["italic"]]
        if not same_slant:
            continue
        weight = min(same_slant, key=lambda w: (abs(w - wanted["weight"]), w))
        # A bold that is the regular again is no bold.
        if wanted["weight"] >= 600 and weight < 600:
            continue
        if (weight, wanted["italic"]) not in picked:
            picked.append((weight, wanted["italic"]))
    return picked


def resolve(family, styles, rules):
    """URL of each style's static TrueType file, from Google's CSS."""
    pairs = sorted(styles, key=lambda s: (s[1], s[0]))
    spec = family["family"] + ":ital,wght@" + ";".join(f"{int(italic)},{weight}" for weight, italic in pairs)
    url = rules["css"] + "?" + urllib.parse.urlencode({"family": spec})
    css = fetch(url).decode("utf8")
    out = {}
    for block in re.findall(r"@font-face\s*{([^}]*)}", css):
        style = re.search(r"font-style:\s*(\w+)", block).group(1)
        weight = int(re.search(r"font-weight:\s*(\d+)", block).group(1))
        source = re.search(r"url\(([^)]+)\)\s*format\('truetype'\)", block)
        if source:
            out[(weight, style == "italic")] = source.group(1)
    return out


def alike(family, rules, cache_dir):
    """What a stand-in is drawn to the widths of, as its own description says."""
    names = list(rules.get("alike", {}).get(family["family"], {}).get("names", []))
    folder = re.sub(r"[^a-z0-9]", "", family["family"].lower())
    for licence in ("ofl", "apache", "ufl"):
        url = f"{rules['repository']}/{licence}/{folder}/DESCRIPTION.en_us.html"
        try:
            text = fetch(url, os.path.join(cache_dir, "descriptions", f"{licence}-{folder}.html"), attempts=1)
        except RuntimeError:
            continue
        text = re.sub(r"<[^>]+>", " ", text.decode("utf8"))
        for found in re.findall(r"compatible with\s+(?:MS\s+)?([A-Z][A-Za-z ]*[A-Za-z])", text):
            if found not in names:
                names.append(found)
        break
    return names


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    cache_dir = os.path.abspath(sys.argv[1])
    os.makedirs(cache_dir, exist_ok=True)
    with open(os.path.join(HERE, "rules.json"), encoding="utf8") as file:
        rules = json.load(file)
    families = metadata(rules, cache_dir)
    family_tags = tags(rules, cache_dir)
    chosen = choose(families, family_tags, rules)
    print(f"{len(chosen)} families chosen", file=sys.stderr)

    out = []
    for entry in chosen:
        family = entry["family"]
        styles = styles_of(family, rules)
        if not styles:
            continue
        urls = resolve(family, styles, rules)
        faces = []
        for weight, italic in styles:
            url = urls.get((weight, italic))
            if not url:
                print(f"  {family['family']} {weight}{'i' if italic else ''}: no TrueType file", file=sys.stderr)
                continue
            # Named by the URL's hash: some of Google's file names are longer
            # than a Windows path may be.
            name = hashlib.sha1(url.encode("utf8")).hexdigest()[:20] + ".ttf"
            folder = re.sub(r"[^a-z0-9]", "", family["family"].lower())
            path = os.path.join(cache_dir, "faces", folder, name)
            data = fetch(url, path)
            if len(data) > rules["maxFaceBytes"]:
                print(f"  {family['family']} {weight}: {len(data)} bytes, over the limit", file=sys.stderr)
                continue
            faces.append({
                "weight": weight,
                "italic": italic,
                "url": url,
                "sha256": hashlib.sha256(data).hexdigest(),
                "bytes": len(data),
                "file": path,
            })
        if not any(not face["italic"] for face in faces):
            continue
        classes = sorted(
            tag for tag, weight in family_tags.get(family["family"], {}).items()
            if weight >= rules["classTagWeight"] and any(tag.startswith(p) for p in rules["classPrefixes"])
        )
        out.append({
            "name": family["family"],
            "category": family.get("category"),
            "classes": classes,
            "popularity": family.get("popularity"),
            "reasons": entry["reasons"],
            "alike": alike(family, rules, cache_dir) if "stand-in" in entry["reasons"] else [],
            "faces": faces,
        })
        print(f"{family['family']}: {len(faces)} faces", file=sys.stderr)

    total = sum(face["bytes"] for family in out for face in family["faces"])
    print(f"{len(out)} families, {sum(len(f['faces']) for f in out)} faces, {total / 1e6:.1f} MB", file=sys.stderr)
    with open(os.path.join(cache_dir, "faces.json"), "w", encoding="utf8") as file:
        json.dump({"source": "Google Fonts", "rules": rules, "families": out}, file, indent=1)
    # The same, a face to a line, for the engine's tool, which reads no JSON:
    # family, category, classes, alike, weight, italic, size, SHA-256, URL and
    # the file it was downloaded to.
    with open(os.path.join(cache_dir, "faces.tsv"), "w", encoding="utf8", newline="\n") as file:
        for family in out:
            for face in family["faces"]:
                file.write("\t".join([
                    family["name"],
                    family["category"] or "",
                    "|".join(family["classes"]),
                    "|".join(family["alike"]),
                    str(face["weight"]),
                    "1" if face["italic"] else "0",
                    str(face["bytes"]),
                    face["sha256"],
                    face["url"],
                    face["file"],
                ]) + "\n")


if __name__ == "__main__":
    main()
