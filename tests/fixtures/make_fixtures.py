#!/usr/bin/env python3
"""Build the PDF fixtures the test suite reads.

Why these are generated rather than saved out of a viewer
---------------------------------------------------------
The suite used to open whatever real PDF happened to exist on the build
machine and *skip* when none did. That silently deleted most of the coverage
on a clean checkout — the worst failure mode a test can have, because the suite
still reports green.

These fixtures are checked in as bytes, so every machine runs the same tests.
They deliberately carry the shapes that have broken the parser before:

  * a PDF whose text has no space characters in it at all — the gaps are `TJ`
    adjustments, and reconstructing them is the difference between "Hello
    world" and "Helloworld"
  * an inline image whose binary data contains the bytes `EI`, which ends an
    inline image and would otherwise send the content parser into the pixels
  * a subset font whose codes mean nothing without its `/ToUnicode` map
  * a page that inherits `/Resources` and `/MediaBox` from its parent, as
    everything LaTeX produces does
  * a page that is an image with no text, so the OCR routing has something
    real to decide about
  * the same document written with a 1.5 cross-reference *stream* and an object
    stream, which is a completely different code path from the 1.4 table
  * a deliberately corrupted `startxref`, so the recovery scan is exercised
    rather than merely written
  * a PDF that already carries annotations — a highlight with `/QuadPoints`, a
    note with a `/Popup`, a form field's `/Widget`, a `/Link`, and one written
    as a *direct* dictionary in `/Annots` with no object number to replace
  * an AcroForm, a tagged-structure tree, and an XFA form
  * pages carrying `/LastModified` and `/PieceInfo`, which make a page
    dependent on data a rewrite must not orphan

The TrueType faces are synthesised for the same reason: the PDF writer has to
embed a font covering scripts WinAnsi cannot, and that path has to be tested
without depending on whatever is installed on the machine.

One face is not synthesised: `noto-sans-marks.ttf` is a subset of Google's Noto
Sans Regular (SIL Open Font License 1.1, whose text is beside it in
`noto-sans-marks.OFL.txt`), because what it tests is a real face's own mark
positioning — the `GPOS` that raises a grave over a capital — which no
synthesised face here has. It is the file `npm run fonts` fetches for the web
app (`OnePDFWeb/web/fonts.json`), cut down with:

    pyftsubset NotoSans-Regular.ttf --notdef-outline --name-IDs='*' \
      --layout-features=ccmp,mark,mkmk,kern,locl --unicodes=U+0300,U+0301,U+0323 \
      --text="ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789 .,-ỌọẸẹṢṣÀÁÈÉÌÍÒÓÙÚàáèéìíòóùú₦" \
      --output-file=noto-sans-marks.ttf

Nor is `unifraktur-maguntia.ttf`: Google Fonts' own file of UnifrakturMaguntia
(SIL Open Font License 1.1, text in `unifraktur-maguntia.OFL.txt`), unchanged,
because `tests/pdf_font_library.rs` checks it against the engine's font
library catalogue by its SHA-256 (6fbbc819…863b8) and matches a scan printed
in a blackletter by the pictures of its letters. Fetched from:

    https://fonts.gstatic.com/s/unifrakturmaguntia/v22/WWXPlieVYwiGNomYU-ciRLRvEmK7oaVunw.ttf

Extracted from Titan's `make_fixtures.py`, which builds these alongside the
DOCX, XLSX, PPTX, ODF and legacy-binary fixtures. Only the PDF and font halves
came across, and this regenerates every fixture in this directory byte for
byte.

Regenerate with:  python3 tests/fixtures/make_fixtures.py
"""

import pathlib
import struct
import zlib

HERE = pathlib.Path(__file__).resolve().parent

# ---------------------------------------------------------------------------
# titan-unicode.ttf — a real TrueType font, synthesised
# ---------------------------------------------------------------------------
#
# The PDF writer has to embed a font that covers scripts WinAnsi cannot, and
# that path has to be tested without depending on whatever happens to be
# installed on the machine — a suite that skips when a system font is missing
# silently loses its coverage on a clean checkout.
#
# So this builds a genuine, structurally valid TrueType: real table directory,
# real checksums, cmap format 4 *and* format 12 (format 4 cannot address
# anything above U+FFFF), hmtx advances that differ per glyph so a width bug is
# visible, and a zero-advance combining mark.

# Codepoint -> (glyph id, advance in units, name). unitsPerEm is 1000, so an
# advance is already in PDF text-space thousandths.
UNICODE_FONT_GLYPHS = [
    (0x0041, 1, 600, "A"),            # Latin, the baseline case
    (0x4E2D, 2, 1000, "cjk"),         # CJK: full width
    (0x0915, 3, 700, "deva"),         # Devanagari KA
    (0x0301, 4, 0, "acute"),          # combining mark: zero advance
    (0x05D0, 5, 550, "alef"),         # Hebrew: right-to-left
    (0x20BB7, 6, 1000, "plane2"),     # non-BMP: two UTF-16 code units
]
UNICODE_FONT_UNITS_PER_EM = 1000
UNICODE_FONT_NUM_GLYPHS = len(UNICODE_FONT_GLYPHS) + 1  # + .notdef


def _ttf_box_glyph(height: int = 700) -> bytes:
    """One simple closed contour. A real outline, so the font is renderable.

    `height` lets two glyphs of one face look different on a rendered page,
    which is how a test can see the order they were drawn in.
    """
    # numberOfContours=1, xMin/yMin/xMax/yMax
    out = struct.pack(">hhhhh", 1, 50, 0, 550, height)
    out += struct.pack(">H", 3)          # endPtsOfContours: 4 points (index 3)
    out += struct.pack(">H", 0)          # instructionLength
    # flags: on-curve (bit 0), x and y as signed 16-bit deltas
    out += bytes([0x01, 0x01, 0x01, 0x01])
    out += struct.pack(">hhhh", 50, 500, 0, -500)     # x deltas
    out += struct.pack(">hhhh", 0, 0, height, 0)      # y deltas
    return out


def _ttf_cmap_format4(mapping: "dict[int, int]") -> bytes:
    """BMP subtable. Each character gets its own segment: simple and exact."""
    bmp = sorted((cp, gid) for cp, gid in mapping.items() if cp <= 0xFFFF)
    segments = [(cp, cp, gid) for cp, gid in bmp]
    segments.append((0xFFFF, 0xFFFF, 0))  # required terminator
    seg_count = len(segments)

    search_range = 2
    entry_selector = 0
    while search_range * 2 <= seg_count * 2:
        search_range *= 2
        entry_selector += 1
    search_range = min(search_range, seg_count * 2)

    end_codes = b"".join(struct.pack(">H", end) for _, end, _ in segments)
    start_codes = b"".join(struct.pack(">H", start) for start, _, _ in segments)
    # idDelta maps the character straight onto its glyph, mod 65536.
    id_deltas = b"".join(
        struct.pack(">h", ((gid - start) % 65536) - (65536 if ((gid - start) % 65536) > 32767 else 0))
        for start, _, gid in segments
    )
    id_range_offsets = b"".join(struct.pack(">H", 0) for _ in segments)

    body = (
        struct.pack(">HHHH", seg_count * 2, search_range, entry_selector,
                    seg_count * 2 - search_range)
        + end_codes
        + struct.pack(">H", 0)  # reservedPad
        + start_codes
        + id_deltas
        + id_range_offsets
    )
    return struct.pack(">HHH", 4, 14 + len(body), 0) + body


def _ttf_cmap_format12(mapping: "dict[int, int]") -> bytes:
    """Full-range subtable: the only way to reach a non-BMP codepoint."""
    groups = sorted(mapping.items())
    body = b"".join(struct.pack(">III", cp, cp, gid) for cp, gid in groups)
    length = 16 + len(body)
    return struct.pack(">HHIII", 12, 0, length, 0, len(groups)) + body


def _ttf_table_checksum(data: bytes) -> int:
    padded = data + b"\x00" * (-len(data) % 4)
    total = 0
    for offset in range(0, len(padded), 4):
        total = (total + struct.unpack(">I", padded[offset:offset + 4])[0]) & 0xFFFFFFFF
    return total


# A second face covering nothing but `A`. Font *fallback* cannot be tested with
# one font: the layout tests need a primary face that demonstrably does not
# cover CJK, so that the face which does is reached by falling back rather than
# by being installed on the machine running the suite.
LATIN_FONT_GLYPHS = [
    (0x0041, 1, 600, "A"),
]


def build_font(
    glyphs=UNICODE_FONT_GLYPHS,
    family: str = "Titan Unicode",
    postscript: str = "TitanUnicode",
    heights: "dict[int, int] | None" = None,
    extra_tables: "dict[bytes, bytes] | None" = None,
    weight: int = 400,
    fs_type: int = 0,
    fs_selection: int = 0,
    italic_angle: int = 0,
    subfamily: str = "Regular",
    empty: "set[int] | None" = None,
) -> bytes:
    num_glyphs = len(glyphs) + 1  # + .notdef
    mapping = {cp: gid for cp, gid, _, _ in glyphs}
    advances = {gid: advance for _, gid, advance, _ in glyphs}
    advances[0] = 500  # .notdef
    heights = heights or {}
    empty = empty or set()

    # Every glyph is the same box unless `heights` makes one taller or shorter;
    # the advances differ, which is what the PDF side reads. loca is the long
    # form, so indexToLocFormat is 1. A glyph in `empty` has no outline at
    # all, as a space has.
    glyf = b""
    loca_offsets = []
    for gid in range(num_glyphs):
        loca_offsets.append(len(glyf))
        if gid in empty:
            continue
        glyf += _ttf_box_glyph(heights.get(gid, 700))
    loca_offsets.append(len(glyf))
    loca = b"".join(struct.pack(">I", offset) for offset in loca_offsets)

    hmtx = b"".join(
        struct.pack(">Hh", advances.get(gid, 500), 50)
        for gid in range(num_glyphs)
    )

    head = struct.pack(
        ">IIIIHHQQhhhhHHhhh",
        0x00010000,           # version
        0x00010000,           # fontRevision
        0,                    # checkSumAdjustment, patched below
        0x5F0F3CF5,           # magicNumber
        0b0000_0000_0000_0011,  # flags
        UNICODE_FONT_UNITS_PER_EM,
        0, 0,                 # created, modified
        50, 0, 550, 700,      # xMin yMin xMax yMax
        0,                    # macStyle
        8,                    # lowestRecPPEM
        2,                    # fontDirectionHint
        1,                    # indexToLocFormat: long
        0,                    # glyphDataFormat
    )
    hhea = struct.pack(
        ">IhhhHhhhhhhhhhhhH",
        0x00010000,
        800, -200, 0,         # ascender, descender, lineGap
        1000,                 # advanceWidthMax
        0, 0, 1000,           # minLSB, minRSB, xMaxExtent
        1, 0,                 # caretSlopeRise, caretSlopeRun
        0, 0, 0, 0, 0,        # caretOffset + 4 reserved
        0,                    # metricDataFormat
        num_glyphs,  # numberOfHMetrics
    )
    maxp = struct.pack(">IHHHHHHHHHHHHHH", 0x00010000, num_glyphs,
                       4, 1, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0)

    # Version 4 is exactly 96 bytes; a short table shifts every field after the
    # gap, so the length is asserted below rather than trusted.
    # fsType 0 = installable embedding. A restricted-licence font must be
    # refused, so the permissive value has to be explicit rather than absent.
    os2 = struct.pack(
        ">HhHHHhhhhhhhhhhh",
        4,        # version
        500,      # xAvgCharWidth
        weight,   # usWeightClass
        5,        # usWidthClass
        fs_type,  # fsType: installable unless asked otherwise
        0, 0, 0, 0,   # subscript size/offset
        0, 0, 0, 0,   # superscript size/offset
        0, 0,         # strikeout size/position
        0,            # sFamilyClass
    )
    os2 += bytes(10)                         # panose
    os2 += struct.pack(">IIII", 0, 0, 0, 0)  # ulUnicodeRange 1..4
    os2 += b"Titn"                           # achVendID
    os2 += struct.pack(">HHH", fs_selection, 0, 0xFFFF)  # fsSelection, first/last char
    os2 += struct.pack(">hhhHHII", 800, -200, 0, 800, 200, 0, 0)
    os2 += struct.pack(">hhH", 500, 400, 0)  # sxHeight, sCapHeight, usDefaultChar
    os2 += struct.pack(">HH", 0x20, 0)       # usBreakChar, usMaxContext
    assert len(os2) == 96, f"OS/2 v4 must be 96 bytes, built {len(os2)}"

    cmap_subtables = [(3, 1, _ttf_cmap_format4(mapping)),
                      (3, 10, _ttf_cmap_format12(mapping))]
    header = struct.pack(">HH", 0, len(cmap_subtables))
    offset = 4 + 8 * len(cmap_subtables)
    records = b""
    body = b""
    for platform, encoding, table in cmap_subtables:
        records += struct.pack(">HHI", platform, encoding, offset + len(body))
        body += table
    cmap = header + records + body

    names = [(1, family), (2, subfamily), (4, family), (6, postscript)]
    name_records = b""
    name_body = b""
    for name_id, value in names:
        encoded = value.encode("utf-16-be")
        name_records += struct.pack(">HHHHHH", 3, 1, 0x0409, name_id,
                                    len(encoded), len(name_body))
        name_body += encoded
    name = struct.pack(">HHH", 0, len(names), 6 + 12 * len(names)) + name_records + name_body

    post = struct.pack(">IihhIIIII", 0x00030000, italic_angle * 65536, 0, 0, 0, 0, 0, 0, 0)

    tables = {
        b"OS/2": os2, b"cmap": cmap, b"glyf": glyf, b"head": head,
        b"hhea": hhea, b"hmtx": hmtx, b"loca": loca, b"maxp": maxp,
        b"name": name, b"post": post,
    }
    tables.update(extra_tables or {})

    tags = sorted(tables)
    num_tables = len(tags)
    search_range = 16
    entry_selector = 0
    while search_range * 2 <= num_tables * 16:
        search_range *= 2
        entry_selector += 1
    out = struct.pack(">IHHHH", 0x00010000, num_tables, search_range,
                      entry_selector, num_tables * 16 - search_range)

    offset = 12 + 16 * num_tables
    directory = b""
    body = b""
    for tag in tags:
        data = tables[tag]
        directory += struct.pack(">4sIII", tag, _ttf_table_checksum(data),
                                 offset + len(body), len(data))
        body += data + b"\x00" * (-len(data) % 4)
    font = bytearray(out + directory + body)

    # head.checkSumAdjustment is 0xB1B0AFBA minus the whole file's checksum.
    head_offset = None
    for index, tag in enumerate(tags):
        if tag == b"head":
            head_offset = struct.unpack(">I", font[12 + 16 * index + 8:12 + 16 * index + 12])[0]
    adjustment = (0xB1B0AFBA - _ttf_table_checksum(bytes(font))) & 0xFFFFFFFF
    font[head_offset + 8:head_offset + 12] = struct.pack(">I", adjustment)
    return bytes(font)


def build_unicode_font() -> bytes:
    """The multi-script face: Latin, CJK, Devanagari, Hebrew and plane 2."""
    return build_font()


def build_latin_font() -> bytes:
    """A face that covers `A` and nothing else, for testing fallback."""
    return build_font(LATIN_FONT_GLYPHS, "Titan Latin", "TitanLatin")


# Printable ASCII, each glyph its own width, so text laid out with the wrong
# widths lands visibly in the wrong place. The space has no outline, as a real
# space has none.
TEXT_FONT_GLYPHS = [
    (code, code - 0x1F, 250 if code == 0x20 else 420 + (code * 37) % 260, chr(code))
    for code in range(0x20, 0x7F)
]


def build_text_font(
    weight: int = 400,
    italic: bool = False,
    fs_type: int = 0,
) -> bytes:
    """A face with a whole Latin keyboard, for text a document draws in a font
    it embeds: its weight, slope and licence are the face's own to say."""
    subfamily = {
        (400, False): "Regular",
        (700, False): "Bold",
        (400, True): "Italic",
    }.get((weight, italic), "Regular")
    return build_font(
        TEXT_FONT_GLYPHS,
        "Titan Text",
        "TitanText-" + subfamily,
        weight=weight,
        fs_type=fs_type,
        fs_selection=0x01 if italic else 0x40,
        italic_angle=-12 if italic else 0,
        subfamily=subfamily,
        empty={1},
    )


# Two faces that share nothing but a space, so a paragraph holding both scripts
# can only be drawn by falling back from one to the other.
HEBREW_FONT_GLYPHS = [
    (0x0020, 1, 250, "space"),
    (0x05D0, 2, 550, "alef"),
    (0x05D1, 3, 560, "bet"),
]
CJK_FONT_GLYPHS = [
    (0x0020, 1, 500, "space"),
    (0x4E2D, 2, 1000, "zhong"),
    (0x6587, 3, 1000, "wen"),
]


def build_hebrew_font() -> bytes:
    """A face with Hebrew letters and no Latin or CJK at all.

    Alef is a tall box and bet a short one, so a rendered page shows which way
    a line of them was drawn.
    """
    return build_font(
        HEBREW_FONT_GLYPHS, "Titan Hebrew", "TitanHebrew", heights={2: 700, 3: 300}
    )


def build_cjk_font() -> bytes:
    """A face with two Han characters and no Latin or Hebrew at all."""
    return build_font(CJK_FONT_GLYPHS, "Titan CJK", "TitanCJK")


# A face whose own shaping rules join two characters into one glyph. Private
# Use Area codepoints, so no standard font can draw them and the text has to
# reach this face. The two components are tall boxes; the ligature is a short
# one, so a rendered page shows whether the rule was applied.
LIGATURE_FONT_GLYPHS = [
    (0x0020, 1, 250, "space"),
    (0xE001, 2, 600, "first"),
    (0xE002, 3, 600, "second"),
    (0xE000, 4, 700, "joined"),
]


def _gsub_ligature(first: int, second: int, joined: int) -> bytes:
    """A GSUB table with one `liga` feature: `first second` -> `joined`.

    Offered under both the `DFLT` and `latn` scripts, so a shaper finds it
    whatever script it decides the text is in.
    """
    # LangSys: no reordering table, no required feature, feature 0.
    lang_sys = struct.pack(">HHHH", 0, 0xFFFF, 1, 0)
    # Script: default LangSys straight after its own 4-byte header.
    script = struct.pack(">HH", 4, 0) + lang_sys
    script_list = struct.pack(">H", 2)
    script_offset = 2 + 6 * 2
    script_list += struct.pack(">4sH", b"DFLT", script_offset)
    script_list += struct.pack(">4sH", b"latn", script_offset)
    script_list += script

    feature = struct.pack(">HHH", 0, 1, 0)
    feature_list = struct.pack(">H4sH", 1, b"liga", 2 + 6) + feature

    coverage = struct.pack(">HHH", 1, 1, first)
    ligature = struct.pack(">HHH", joined, 2, second)
    ligature_set = struct.pack(">HH", 1, 4) + ligature
    subtable_header = 2 + 2 + 2 + 2  # format, coverage offset, set count, set offset
    subtable = struct.pack(
        ">HHHH", 1, subtable_header, 1, subtable_header + len(coverage)
    ) + coverage + ligature_set
    lookup = struct.pack(">HHHH", 4, 0, 1, 8) + subtable
    lookup_list = struct.pack(">HH", 1, 4) + lookup

    header = 10
    script_at = header
    feature_at = script_at + len(script_list)
    lookup_at = feature_at + len(feature_list)
    return (
        struct.pack(">HHHHH", 1, 0, script_at, feature_at, lookup_at)
        + script_list
        + feature_list
        + lookup_list
    )


def build_ligature_font() -> bytes:
    """Two characters the face's own GSUB joins into a single short glyph."""
    return build_font(
        LIGATURE_FONT_GLYPHS,
        "Titan Ligature",
        "TitanLigature",
        heights={2: 700, 3: 700, 4: 300},
        extra_tables={b"GSUB": _gsub_ligature(2, 3, 4)},
    )


def build_collection(*faces: bytes) -> bytes:
    """A TrueType collection holding these faces, in order.

    Each face is copied whole after the collection header. The table offsets in
    a collection count from the start of the file, not of the face, so every
    offset in each face's directory is moved by where the face now starts.
    """
    out = bytearray(struct.pack(">4sII", b"ttcf", 0x00010000, len(faces)))
    out += bytes(4 * len(faces))
    for index, face in enumerate(faces):
        out += b"\x00" * (-len(out) % 4)
        start = len(out)
        struct.pack_into(">I", out, 12 + 4 * index, start)
        font = bytearray(face)
        num_tables = struct.unpack(">H", font[4:6])[0]
        for table in range(num_tables):
            at = 12 + 16 * table + 8
            offset = struct.unpack(">I", font[at:at + 4])[0]
            struct.pack_into(">I", font, at, offset + start)
        out += font
    return bytes(out)


def build_restricted_font() -> bytes:
    """The same font with fsType bit 1 set: embedding is licence-restricted."""
    font = bytearray(build_unicode_font())
    # Locate OS/2 through the table directory rather than by searching for a
    # byte pattern, which could match somewhere else in the file.
    num_tables = struct.unpack(">H", font[4:6])[0]
    os2_offset = None
    for index in range(num_tables):
        record = 12 + 16 * index
        if bytes(font[record:record + 4]) == b"OS/2":
            os2_offset = struct.unpack(">I", font[record + 8:record + 12])[0]
            checksum_at = record + 4
            break
    assert os2_offset is not None, "the font has no OS/2 table"

    font[os2_offset + 8:os2_offset + 10] = struct.pack(">H", 0x0002)
    length = struct.unpack(">I", font[checksum_at + 8:checksum_at + 12])[0]
    patched = bytes(font[os2_offset:os2_offset + length])
    font[checksum_at:checksum_at + 4] = struct.pack(">I", _ttf_table_checksum(patched))
    return bytes(font)

# ---------------------------------------------------------------------------
# titan-sample.pdf and friends
# ---------------------------------------------------------------------------
#
# PDFs are assembled here rather than written out as literals because every
# object's byte offset goes into the cross-reference table. One hand-edited
# character would shift every offset after it and the file would need the
# recovery scan to open at all — which would quietly turn the "healthy file"
# fixture into a second copy of the "damaged file" one.


class Pdf:
    """A minimal PDF assembler: objects in, a valid file out."""

    def __init__(self, version: str = "1.7") -> None:
        self.version = version
        self.objects: "dict[int, bytes]" = {}

    def add(self, number: int, body: bytes) -> int:
        self.objects[number] = body
        return number

    def stream(self, number: int, extra: str, data: bytes, deflate: bool = False) -> int:
        if deflate:
            data = zlib.compress(data)
            extra = extra + " /Filter /FlateDecode"
        body = f"<< /Length {len(data)}{extra} >>\nstream\n".encode() + data + b"\nendstream"
        return self.add(number, body)

    def build(self, root: int, extra_trailer: str = "") -> bytes:
        out = bytearray(f"%PDF-{self.version}\n".encode())
        out += b"%\xe2\xe3\xcf\xd3\n"
        highest = max(self.objects)
        offsets = {}
        for number in sorted(self.objects):
            offsets[number] = len(out)
            out += f"{number} 0 obj\n".encode() + self.objects[number] + b"\nendobj\n"

        start = len(out)
        out += f"xref\n0 {highest + 1}\n".encode()
        out += b"0000000000 65535 f \n"
        for number in range(1, highest + 1):
            if number in offsets:
                out += f"{offsets[number]:010} 00000 n \n".encode()
            else:
                out += b"0000000000 65535 f \n"
        out += (
            f"trailer\n<< /Size {highest + 1} /Root {root} 0 R{extra_trailer} >>\n"
            f"startxref\n{start}\n%%EOF\n"
        ).encode()
        return bytes(out)


# Helvetica's real advance widths for codes 32..126, so positions and the
# reconstructed spaces are what a real viewer would compute.
HELVETICA_WIDTHS = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278,
    556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556,
    1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778,
    667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556,
    333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556,
    556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
]

# A subset font's codes carry no meaning; only this map says 0x0001 is "S".
SUBSET_TO_UNICODE = b"""/CIDInit /ProcSet findresource begin
12 dict begin
begincmap
/CMapName /Titan-Subset def
/CMapType 2 def
1 begincodespacerange
<0000> <FFFF>
endcodespacerange
6 beginbfchar
<0001> <0053>
<0002> <0075>
<0003> <0062>
<0004> <0073>
<0005> <0065>
<0006> <0074>
endbfchar
endcmap
CMapName currentdict /CMap defineresource pop
end
end"""

# `EI` inside the pixel data: the sequence that ends an inline image, appearing
# by chance in the middle of one. A parser that takes the first match reads the
# rest of the image as operators.
INLINE_IMAGE_DATA = b"\x00\x01\x02 EI\x80\x90\xa0\xb0\xff\xfe\x01\x02"

PAGE1_CONTENT = (
    b"q 1 0 0 1 0 0 cm\n"
    b"BT /F1 24 Tf 72 720 Td (Titan reads PDFs) Tj ET\n"
    # No space characters anywhere: the gaps are TJ adjustments.
    b"BT /F1 12 Tf 72 690 Td [(Words) -600 (without) -600 (spaces)] TJ ET\n"
    b"BT /F1 12 Tf 72 670 Td (Escaped \\( parens \\) and a backslash \\\\) Tj ET\n"
    b"Q\n"
    b"BI /W 4 /H 1 /CS /RGB /BPC 8 ID " + INLINE_IMAGE_DATA + b" EI\n"
    b"BT /F1 12 Tf 72 650 Td (After the inline image) Tj ET\n"
)

# Rotated, and drawing through two fonts whose codes mean nothing on their own.
PAGE2_CONTENT = (
    b"BT /F2 14 Tf 72 700 Td (ABC) Tj ET\n"
    b"BT /F3 14 Tf 72 680 Td <000100020003000400050006> Tj ET\n"
    # Render mode 3 is invisible, which is exactly how an OCR layer is stored.
    b"BT 3 Tr /F1 12 Tf 72 660 Td (Invisible but searchable) Tj ET\n"
)

# An image and nothing else: the page OCR exists for.
PAGE3_CONTENT = b"q 300 0 0 200 100 400 cm /Im1 Do Q\n"


def build_sample_pdf() -> bytes:
    pdf = Pdf()
    pdf.add(1, b"<< /Type /Catalog /Pages 2 0 R >>")
    # /Resources and /MediaBox live on the *parent*, so pages 1 and 2 have
    # neither of their own and must inherit both.
    pdf.add(
        2,
        b"<< /Type /Pages /Count 3 /Kids [3 0 R 5 0 R 7 0 R] "
        b"/MediaBox [0 0 612 792] "
        b"/Resources << /Font << /F1 10 0 R /F2 11 0 R /F3 12 0 R >> >> >>",
    )
    pdf.add(3, b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>")
    pdf.stream(4, "", PAGE1_CONTENT)
    pdf.add(5, b"<< /Type /Page /Parent 2 0 R /Contents 6 0 R /Rotate 90 >>")
    pdf.stream(6, "", PAGE2_CONTENT)
    pdf.add(
        7,
        b"<< /Type /Page /Parent 2 0 R /Contents 8 0 R "
        b"/Resources << /XObject << /Im1 9 0 R >> >> >>",
    )
    pdf.stream(8, "", PAGE3_CONTENT, deflate=True)
    pdf.stream(
        9,
        " /Type /XObject /Subtype /Image /Width 1 /Height 1"
        " /ColorSpace /DeviceRGB /BitsPerComponent 8",
        b"\x20\x40\x60",
    )
    pdf.add(
        10,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding"
        b" /FirstChar 32 /LastChar 126 /Widths ["
        + " ".join(str(w) for w in HELVETICA_WIDTHS).encode()
        + b"] >>",
    )
    # /Differences remaps three codes onto glyph names.
    pdf.add(
        11,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Times-Roman"
        b" /Encoding << /Type /Encoding /BaseEncoding /WinAnsiEncoding"
        b" /Differences [65 /A /quotedblleft /bullet] >> >>",
    )
    pdf.add(
        12,
        b"<< /Type /Font /Subtype /Type0 /BaseFont /AAAAAA+Custom"
        b" /Encoding /Identity-H /DescendantFonts [13 0 R] /ToUnicode 14 0 R >>",
    )
    pdf.add(
        13,
        b"<< /Type /Font /Subtype /CIDFontType2 /BaseFont /AAAAAA+Custom"
        b" /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >>"
        b" /DW 1000 /W [1 [600 600 600 600 600 600]] >>",
    )
    pdf.stream(14, "", SUBSET_TO_UNICODE, deflate=True)
    return pdf.build(1)


# A Form XObject runs its own content stream, with its own resources and its
# own /Matrix. Producers wrap whole pages in one, so a reader that treats a Form
# as opaque reports an ordinary page as empty and never notices the scan inside.
#
# Page 1: a form with its *own* font, invoked under a parent `cm`, so a wrong
# matrix order or a dropped scale lands the text somewhere else. The direct text
# alongside it must survive unduplicated and stay editable.
FORM_PAGE1_CONTENT = (
    b"q 2 0 0 2 100 50 cm /Fx1 Do Q\n"
    b"BT /F1 12 Tf 72 100 Td (Direct page text) Tj ET\n"
)
# (0,300) in form space -> /Matrix -> (10,320) -> parent cm -> (120,690), and
# the 12pt font is drawn at an effective 24pt.
FORM1_CONTENT = b"BT /FA 12 Tf 0 300 Td (Nested form text) Tj ET\n"

# Page 2: the page draws no text and no image *directly* — both are one level
# down. This is the routing case: miss the recursion and the page looks blank
# rather than scanned, and OCR never runs on it.
FORM_PAGE2_CONTENT = b"q 1 0 0 1 0 0 cm /Fx2 Do Q\n"
FORM2_CONTENT = b"q 300 0 0 200 100 400 cm /Im1 Do Q\n"

# Page 3: two forms that invoke each other. Nothing legitimate does this, but a
# file that does must terminate rather than hang the app, and the text drawn
# before the cycle closes is real content that still has to come out.
FORM_PAGE3_CONTENT = b"/Fx3 Do\n"
FORM3_CONTENT = b"BT /F1 10 Tf 0 500 Td (Cycle A) Tj ET\n/Fx4 Do\n"
FORM4_CONTENT = b"BT /F1 10 Tf 0 480 Td (Cycle B) Tj ET\n/Fx3 Do\n"

# Page 4: the same form invoked twice, and it carries no /Resources of its own —
# so it must inherit the page's to find /F1. A cycle guard that keys on the
# object instead of the active path would silently drop the second copy.
FORM_PAGE4_CONTENT = (
    b"q 1 0 0 1 0 0 cm /Fx5 Do Q\nq 1 0 0 1 200 0 cm /Fx5 Do Q\n"
)
FORM5_CONTENT = b"BT /F1 10 Tf 0 600 Td (Twice) Tj ET\n"


def build_form_pdf() -> bytes:
    pdf = Pdf()
    helvetica = (
        b" /Type /Font /Subtype /Type1 /BaseFont /Helvetica"
        b" /Encoding /WinAnsiEncoding /FirstChar 32 /LastChar 126 /Widths ["
        + " ".join(str(w) for w in HELVETICA_WIDTHS).encode()
        + b"]"
    )
    form_dict = b" /Type /XObject /Subtype /Form /BBox [0 0 612 792]"

    pdf.add(1, b"<< /Type /Catalog /Pages 2 0 R >>")
    pdf.add(
        2,
        b"<< /Type /Pages /Count 4 /Kids [3 0 R 5 0 R 7 0 R 9 0 R] "
        b"/MediaBox [0 0 612 792] >>",
    )
    pdf.add(
        3,
        b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Resources "
        b"<< /Font << /F1 11 0 R >> /XObject << /Fx1 13 0 R >> >> >>",
    )
    pdf.stream(4, "", FORM_PAGE1_CONTENT)
    pdf.add(
        5,
        b"<< /Type /Page /Parent 2 0 R /Contents 6 0 R /Resources "
        b"<< /XObject << /Fx2 14 0 R >> >> >>",
    )
    pdf.stream(6, "", FORM_PAGE2_CONTENT)
    pdf.add(
        7,
        b"<< /Type /Page /Parent 2 0 R /Contents 8 0 R /Resources "
        b"<< /Font << /F1 11 0 R >> /XObject << /Fx3 16 0 R >> >> >>",
    )
    pdf.stream(8, "", FORM_PAGE3_CONTENT)
    pdf.add(
        9,
        b"<< /Type /Page /Parent 2 0 R /Contents 10 0 R /Resources "
        b"<< /Font << /F1 11 0 R >> /XObject << /Fx5 18 0 R >> >> >>",
    )
    pdf.stream(10, "", FORM_PAGE4_CONTENT)

    pdf.add(11, b"<<" + helvetica + b" >>")
    pdf.add(12, b"<<" + helvetica + b" >>")

    # Its own /Font resources, and a /Matrix the parent `cm` composes with.
    pdf.stream(
        13,
        form_dict.decode()
        + " /Matrix [1 0 0 1 10 20] /Resources << /Font << /FA 12 0 R >> >>",
        FORM1_CONTENT,
    )
    pdf.stream(
        14,
        form_dict.decode() + " /Resources << /XObject << /Im1 15 0 R >> >>",
        FORM2_CONTENT,
    )
    pdf.stream(
        15,
        " /Type /XObject /Subtype /Image /Width 1 /Height 1"
        " /ColorSpace /DeviceRGB /BitsPerComponent 8",
        b"\x20\x40\x60",
    )
    pdf.stream(
        16,
        form_dict.decode()
        + " /Resources << /Font << /F1 11 0 R >> /XObject << /Fx4 17 0 R >> >>",
        FORM3_CONTENT,
    )
    pdf.stream(
        17,
        form_dict.decode()
        + " /Resources << /Font << /F1 11 0 R >> /XObject << /Fx3 16 0 R >> >>",
        FORM4_CONTENT,
    )
    # No /Resources at all: the page's must be inherited to resolve /F1.
    pdf.stream(18, form_dict.decode(), FORM5_CONTENT)
    return pdf.build(1)


# /Resources is inherited from the page tree, and a page can defeat a *syntactic*
# "does this page have its own?" check two ways: by setting the key to null, and
# by pointing it at an object that is not there. Both resolve to no dictionary,
# both must fall back to the inherited one. Getting this wrong on a save builds a
# local dictionary holding only what Titan just added, which drops the page's
# fonts — the file stays perfectly valid and every glyph on it disappears.
INHERIT_PAGE_CONTENT = b"BT /F1 12 Tf 72 700 Td (Inherited font text) Tj ET\n"


def build_inherited_resources_pdf() -> bytes:
    pdf = Pdf()
    pdf.add(1, b"<< /Type /Catalog /Pages 2 0 R >>")
    pdf.add(
        2,
        b"<< /Type /Pages /Count 2 /Kids [3 0 R 5 0 R] /MediaBox [0 0 612 792] "
        b"/Resources << /Font << /F1 7 0 R >> >> >>",
    )
    # Present, and explicitly null.
    pdf.add(3, b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Resources null >>")
    pdf.stream(4, "", INHERIT_PAGE_CONTENT)
    # Present, and pointing at an object that does not exist in the file.
    pdf.add(5, b"<< /Type /Page /Parent 2 0 R /Contents 6 0 R /Resources 99 0 R >>")
    pdf.stream(6, "", INHERIT_PAGE_CONTENT)
    pdf.add(
        7,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica"
        b" /Encoding /WinAnsiEncoding /FirstChar 32 /LastChar 126 /Widths ["
        + " ".join(str(w) for w in HELVETICA_WIDTHS).encode()
        + b"] >>",
    )
    return pdf.build(1)


# A file that predates transparency. Writing a soft mask into it without
# raising the declared version leaves a reader entitled to ignore the mask and
# paint the image opaque — the alpha is lost with no error anywhere.
# A kerned line, which is what a word processor or typesetter actually emits.
# The line is one `TJ` holding several strings separated by kerning numbers, so
# every string after the first is placed by the accumulated advance of the ones
# before it. Editing one string without compensating *inside* the array slides
# all of its neighbours sideways.
def build_kerned_pdf() -> bytes:
    pdf = Pdf()
    pdf.add(1, b"<< /Type /Catalog /Pages 2 0 R >>")
    pdf.add(
        2,
        b"<< /Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 612 792] "
        b"/Resources << /Font << /F1 5 0 R >> >> >>",
    )
    pdf.add(3, b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>")
    pdf.stream(
        4,
        "",
        b"BT /F1 12 Tf 72 700 Td [(Wave) -80 (form) 30 (Editor)] TJ ET\n"
        b"BT /F1 12 Tf 72 680 Td (Second line) Tj ET\n",
    )
    pdf.add(
        5,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica"
        b" /Encoding /WinAnsiEncoding /FirstChar 32 /LastChar 126 /Widths ["
        + " ".join(str(w) for w in HELVETICA_WIDTHS).encode()
        + b"] >>",
    )
    return pdf.build(1)


def build_legacy_version_pdf() -> bytes:
    pdf = Pdf(version="1.3")
    pdf.add(1, b"<< /Type /Catalog /Pages 2 0 R >>")
    pdf.add(
        2,
        b"<< /Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 612 792] "
        b"/Resources << /Font << /F1 5 0 R >> >> >>",
    )
    pdf.add(3, b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>")
    pdf.stream(4, "", b"BT /F1 12 Tf 72 700 Td (Older than transparency) Tj ET\n")
    pdf.add(
        5,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica"
        b" /Encoding /WinAnsiEncoding /FirstChar 32 /LastChar 126 /Widths ["
        + " ".join(str(w) for w in HELVETICA_WIDTHS).encode()
        + b"] >>",
    )
    return pdf.build(1)


# A page carrying the three keys that depend on its drawing program.
# /Thumb is a cached rendering and /PieceInfo is another application's private
# working data, so a content rewrite must refuse both. /LastModified records
# when the content changed, so a rewrite must *update* it instead.
# A document that already carries annotations, which is what a marked-up PDF
# arriving from someone else looks like. Every kind here exists to make a
# different mistake visible:
#   * a /Highlight with /QuadPoints, which must move *with* its /Rect — a reader
#     that regenerates the appearance draws from the quads, so a move that
#     rewrites only the rectangle shows the mark in two places at once
#   * a /Text note with a /Popup child, so removing the note has something to
#     leave dangling
#   * a /Widget, which is where a form field is drawn rather than a mark on the
#     page: moving or deleting it must be refused
#   * a /Link, which is harmless to move and must not be caught by that refusal
#   * an annotation written as a *direct* dictionary in /Annots rather than as a
#     reference, which has no object number to replace
def build_annotated_pdf() -> bytes:
    pdf = Pdf()
    pdf.add(1, b"<< /Type /Catalog /Pages 2 0 R /AcroForm << /Fields [8 0 R] >> >>")
    pdf.add(
        2,
        b"<< /Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 612 792] "
        b"/Resources << /Font << /F1 5 0 R >> >> >>",
    )
    pdf.add(
        3,
        b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Annots "
        b"[6 0 R 7 0 R 10 0 R 8 0 R 9 0 R << /Type /Annot /Subtype /Square "
        b"/Rect [400 600 500 650] /C [0 0 1] >>] >>",
    )
    pdf.stream(4, "", b"BT /F1 12 Tf 72 700 Td (Marked up already) Tj ET\n")
    pdf.add(
        5,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica"
        b" /Encoding /WinAnsiEncoding /FirstChar 32 /LastChar 126 /Widths ["
        + " ".join(str(w) for w in HELVETICA_WIDTHS).encode()
        + b"] >>",
    )
    # Two covered lines with a gap between them, and a second line shorter than
    # the first. A highlight whose quads merely repeat its rectangle cannot tell
    # a faithful redraw from one that threw the quads away and filled the box.
    pdf.add(
        6,
        b"<< /Type /Annot /Subtype /Highlight /Rect [72 680 200 712] "
        b"/QuadPoints [72 712 200 712 72 700 200 700 "
        b"72 692 160 692 72 680 160 680] /C [1 1 0] "
        # /Subj and /StructParent are keys Titan does not model. Redrawing this
        # mark must keep them: a colour change that quietly drops the tagging
        # tree's index breaks the document's accessibility structure, and
        # nothing about the mark on screen would show it.
        b"/Subj (Review note) /StructParent 3 "
        b"/Contents (someone else marked this) >>",
    )
    pdf.add(
        7,
        b"<< /Type /Annot /Subtype /Text /Rect [300 700 320 720] /C [1 0.8 0] "
        b"/Contents (a note with a window) /Popup 10 0 R >>",
    )
    pdf.add(
        8,
        b"<< /Type /Annot /Subtype /Widget /FT /Tx /T (name) /Rect [72 600 300 620] >>",
    )
    pdf.add(
        9,
        b"<< /Type /Annot /Subtype /Link /Rect [72 560 300 580] "
        b"/A << /S /URI /URI (https://example.invalid) >> >>",
    )
    pdf.add(10, b"<< /Type /Annot /Subtype /Popup /Rect [320 640 500 720] /Parent 7 0 R >>")
    return pdf.build(1)


# A real AcroForm tree rather than a collection of unrelated /Widget marks:
# combined field/widgets, a radio parent with two widget children, export and
# display values that differ, a multi-select list, and foreign keys at the
# catalogue, form, field and widget levels. Filling must patch those
# dictionaries rather than rebuilding them; flattening must draw the selected
# appearances and remove only the widgets.
def build_acroform_pdf() -> bytes:
    pdf = Pdf()
    pdf.add(1, b"<< /Type /Catalog /Pages 2 0 R /AcroForm 6 0 R /CustomCatalog (keep) >>")
    pdf.add(
        2,
        b"<< /Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 612 792] "
        b"/Resources << /Font << /F1 5 0 R >> >> >>",
    )
    pdf.add(
        3,
        b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Annots "
        b"[10 0 R 12 0 R 16 0 R 19 0 R 22 0 R 24 0 R 26 0 R] >>",
    )
    pdf.stream(4, "", b"BT /F1 12 Tf 72 740 Td (AcroForm fixture) Tj ET\n")
    pdf.add(
        5,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica "
        b"/Encoding /WinAnsiEncoding >>",
    )
    pdf.add(
        6,
        b"<< /Fields [10 0 R 12 0 R 15 0 R 22 0 R 24 0 R] "
        b"/DR << /Font << /Helv 5 0 R >> >> /DA (/Helv 10 Tf 0 g) "
        b"/CO [10 0 R] /CustomAcro (keep) >>",
    )

    pdf.add(
        10,
        b"<< /Type /Annot /Subtype /Widget /FT /Tx /T (profile.name) "
        b"/TU (Full name) /V (Ada) /DV (Default) /Ff 2 /P 3 0 R "
        b"/Rect [72 680 300 704] /AP << /N 11 0 R >> /CustomField (keep) >>",
    )
    pdf.stream(
        11,
        " /Type /XObject /Subtype /Form /BBox [0 0 228 24]",
        b"BT /F1 10 Tf 2 7 Td (Ada) Tj ET\n",
    )

    pdf.add(
        12,
        b"<< /Type /Annot /Subtype /Widget /FT /Btn /T (accept) /V /Yes /AS /Yes "
        b"/P 3 0 R /Rect [72 640 92 660] /AP << /N << /Off 13 0 R /Yes 14 0 R >> >> "
        b"/CustomWidget (keep) >>",
    )
    pdf.stream(13, " /Type /XObject /Subtype /Form /BBox [0 0 20 20]", b"q Q\n")
    pdf.stream(
        14,
        " /Type /XObject /Subtype /Form /BBox [0 0 20 20]",
        b"0 0 0 RG 2 w 3 10 m 8 4 l 17 17 l S\n",
    )

    pdf.add(
        15,
        b"<< /FT /Btn /Ff 32768 /T (colour) /V /Red /Kids [16 0 R 19 0 R] "
        b"/CustomParent (keep) >>",
    )
    pdf.add(
        16,
        b"<< /Type /Annot /Subtype /Widget /Parent 15 0 R /AS /Red /P 3 0 R "
        b"/Rect [72 600 92 620] /AP << /N << /Off 17 0 R /Red 18 0 R >> >> >>",
    )
    pdf.stream(17, " /Type /XObject /Subtype /Form /BBox [0 0 20 20]", b"q Q\n")
    pdf.stream(
        18,
        " /Type /XObject /Subtype /Form /BBox [0 0 20 20]",
        b"1 0 0 rg 10 10 7 0 360 arc f\n",
    )
    pdf.add(
        19,
        b"<< /Type /Annot /Subtype /Widget /Parent 15 0 R /AS /Off /P 3 0 R "
        b"/Rect [110 600 130 620] /AP << /N << /Off 20 0 R /Green 21 0 R >> >> >>",
    )
    pdf.stream(20, " /Type /XObject /Subtype /Form /BBox [0 0 20 20]", b"q Q\n")
    pdf.stream(
        21,
        " /Type /XObject /Subtype /Form /BBox [0 0 20 20]",
        b"0 1 0 rg 10 10 7 0 360 arc f\n",
    )

    pdf.add(
        22,
        b"<< /Type /Annot /Subtype /Widget /FT /Ch /Ff 131072 /T (country) "
        b"/Opt [[(gb)(United Kingdom)] [(us)(United States)]] /V (gb) /P 3 0 R "
        b"/Rect [72 550 300 574] /AP << /N 23 0 R >> >>",
    )
    pdf.stream(
        23,
        " /Type /XObject /Subtype /Form /BBox [0 0 228 24]",
        b"BT /F1 10 Tf 2 7 Td (United Kingdom) Tj ET\n",
    )
    pdf.add(
        24,
        b"<< /Type /Annot /Subtype /Widget /FT /Ch /Ff 2097152 /T (skills) "
        b"/Opt [(Rust) (Dart) (PDF)] /V [(Rust) (PDF)] /I [0 2] /P 3 0 R "
        b"/Rect [72 460 300 530] /AP << /N 25 0 R >> >>",
    )
    pdf.stream(
        25,
        " /Type /XObject /Subtype /Form /BBox [0 0 228 70]",
        b"BT /F1 10 Tf 2 54 Td (Rust, PDF) Tj ET\n",
    )
    pdf.add(
        26,
        b"<< /Type /Annot /Subtype /Link /Rect [350 680 520 704] "
        b"/A << /S /URI /URI (https://example.invalid/form-help) >> "
        b"/CustomLink (keep) >>",
    )
    return pdf.build(1)


# Optional-content and tagged-PDF accessibility in one deliberately nontrivial
# file. The layer order differs from paint order, one operation is unlayered,
# and the structure tree carries a custom role plus foreign dictionary keys.
# A rewrite that rebuilds either catalogue structure loses evidence immediately.
def build_structure_pdf() -> bytes:
    pdf = Pdf()
    pdf.add(
        1,
        b"<< /Type /Catalog /Pages 2 0 R /OCProperties 8 0 R "
        b"/StructTreeRoot 12 0 R /MarkInfo << /Marked true /Suspects false >> "
        b"/Lang (en-GB) /CustomCatalog (keep-structure) >>",
    )
    pdf.add(
        2,
        b"<< /Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 612 792] "
        b"/Resources << /Font << /F1 5 0 R >> /XObject << /Im1 6 0 R >> "
        b"/Properties << /Foreground 9 0 R /Both 11 0 R >> >> >>",
    )
    pdf.add(
        3,
        b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R /StructParents 7 "
        b"/CustomPage (keep-page) >>",
    )
    pdf.stream(
        4,
        "",
        b"/OC /Foreground BDC\n"
        b"/P << /MCID 0 >> BDC\nBT /F1 12 Tf 72 720 Td (Layered text) Tj ET\nEMC\n"
        b"/Figure << /MCID 1 >> BDC\nq 80 0 0 60 72 620 cm /Im1 Do Q\nEMC\n"
        b"EMC\n"
        b"/OC /Both BDC\n0 0 1 rg 72 560 80 30 re f\nEMC\n"
        b"q 40 0 0 30 200 550 cm /Im1 Do Q\n"
        b"BT /F1 12 Tf 72 520 Td (Unlayered tail) Tj ET\n",
    )
    pdf.add(
        5,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica "
        b"/Encoding /WinAnsiEncoding >>",
    )
    # Two distinct pixels make an image preview/render assertion meaningful.
    pdf.stream(
        6,
        " /Type /XObject /Subtype /Image /Width 2 /Height 1 "
        "/ColorSpace /DeviceRGB /BitsPerComponent 8",
        b"\xff\x00\x00\x00\xff\x00",
    )
    pdf.add(8, b"<< /OCGs [9 0 R 10 0 R] /D 14 0 R /CustomOC (keep-oc) >>")
    pdf.add(9, b"<< /Type /OCG /Name (Foreground) /Usage << /View << /ViewState /ON >> >> /VendorLayer 9 >>")
    pdf.add(10, b"<< /Type /OCG /Name (Background) /VendorLayer 10 >>")
    pdf.add(11, b"<< /Type /OCMD /OCGs [9 0 R 10 0 R] /P /AllOn /VendorMembership (keep) >>")
    pdf.add(
        14,
        b"<< /Name (Default view) /BaseState /ON /ON [9 0 R] /OFF [10 0 R] "
        b"/Order [10 0 R 9 0 R] /Locked [10 0 R] /CustomConfig (keep-config) >>",
    )
    pdf.add(
        12,
        b"<< /Type /StructTreeRoot /K [15 0 R 16 0 R] /ParentTree 13 0 R "
        b"/ParentTreeNextKey 8 /RoleMap << /CustomP /P >> /ClassMap << /Keep << >> >> "
        b"/CustomRoot (keep-root) >>",
    )
    pdf.add(13, b"<< /Nums [7 [15 0 R 16 0 R]] /CustomTree (keep-tree) >>")
    pdf.add(
        15,
        b"<< /Type /StructElem /S /CustomP /P 12 0 R /Pg 3 0 R /K 0 "
        b"/ActualText (Layered text) /Lang (en-GB) /CustomNode (keep-text-node) >>",
    )
    pdf.add(
        16,
        b"<< /Type /StructElem /S /Figure /P 12 0 R /Pg 3 0 R /K << /Type /MCR /Pg 3 0 R /MCID 1 >> "
        b"/Alt (Old image description) /T (Chart) /CustomNode (keep-figure-node) >>",
    )
    return pdf.build(1)


def build_xfa_pdf() -> bytes:
    pdf = Pdf()
    pdf.add(
        1,
        b"<< /Type /Catalog /Pages 2 0 R /AcroForm "
        b"<< /Fields [6 0 R] /XFA (opaque XFA packet) >> >>",
    )
    pdf.add(2, b"<< /Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 612 792] >>")
    pdf.add(3, b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Annots [6 0 R] >>")
    pdf.stream(4, "", b"q Q\n")
    pdf.add(
        6,
        b"<< /Type /Annot /Subtype /Widget /FT /Tx /T (xfa.name) /V (old) "
        b"/P 3 0 R /Rect [72 680 300 704] /AP << /N 7 0 R >> >>",
    )
    pdf.stream(7, " /Type /XObject /Subtype /Form /BBox [0 0 228 24]", b"q Q\n")
    return pdf.build(1)


def build_page_dependency_pdf(keys: bytes, number: int = 1) -> bytes:
    pdf = Pdf()
    pdf.add(1, b"<< /Type /Catalog /Pages 2 0 R >>")
    pdf.add(
        2,
        b"<< /Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 612 792] "
        b"/Resources << /Font << /F1 5 0 R >> >> >>",
    )
    pdf.add(3, b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R " + keys + b" >>")
    pdf.stream(4, "", b"BT /F1 12 Tf 72 700 Td (Dependent page data) Tj ET\n")
    pdf.add(
        5,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica"
        b" /Encoding /WinAnsiEncoding /FirstChar 32 /LastChar 126 /Widths ["
        + " ".join(str(w) for w in HELVETICA_WIDTHS).encode()
        + b"] >>",
    )
    return pdf.build(1)


# Structural page edits depend on things outside the page. These cover the
# cases the resize and page-tree code refuses or has to survive:
#  * page 1 is a *direct* leaf in /Kids, not a reference — the page tree cannot
#    be rebuilt by swapping object numbers alone.
#  * page 2 carries /TrimBox and /BleedBox, which are geometry in the page's own
#    coordinates and would be left misaligned by a resize.
#  * an intermediate /Pages node holds the second page, so inheritance passes
#    through a level a naive walk would flatten away.
# /Thumb is a cached preview of a page, held in the page dictionary and shown in
# a viewer's navigation panel. It is not part of what the page draws. Editing
# such a page drops the stale cache rather than refusing the edit, so the
# fixture carries a real image object to be dropped — a dangling reference would
# let a broken implementation look correct.
def build_thumbnail_pdf() -> bytes:
    pdf = Pdf()
    pdf.add(1, b"<< /Type /Catalog /Pages 2 0 R >>")
    pdf.add(
        2,
        b"<< /Type /Pages /Count 2 /Kids [3 0 R 5 0 R] /MediaBox [0 0 612 792] "
        b"/Resources << /Font << /F1 7 0 R >> >> >>",
    )
    # Page 1 carries the thumbnail; page 2 is plain, so a test can tell a
    # targeted drop from one that empties every page dictionary it touches.
    pdf.add(3, b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Thumb 8 0 R >>")
    pdf.stream(4, "", b"BT /F1 12 Tf 72 700 Td (Previewed page) Tj ET\n")
    pdf.add(5, b"<< /Type /Page /Parent 2 0 R /Contents 6 0 R >>")
    pdf.stream(6, "", b"BT /F1 12 Tf 72 700 Td (Ordinary page) Tj ET\n")
    pdf.add(
        7,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica"
        b" /Encoding /WinAnsiEncoding /FirstChar 32 /LastChar 126 /Widths ["
        + " ".join(str(w) for w in HELVETICA_WIDTHS).encode()
        + b"] >>",
    )
    pdf.stream(
        8,
        " /Type /XObject /Subtype /Image /Width 2 /Height 2"
        " /ColorSpace /DeviceGray /BitsPerComponent 8",
        b"\x00\x40\x80\xff",
    )
    return pdf.build(1)


# A catalogue /PageLabels number tree indexes pages by *position*, so adding,
# deleting or reordering a page leaves every label after the change describing
# the wrong page. Structural page edits are refused on a file like this, and
# without a fixture carrying one that refusal is never exercised.
def build_page_labels_pdf() -> bytes:
    pdf = Pdf()
    pdf.add(
        1,
        b"<< /Type /Catalog /Pages 2 0 R"
        b" /PageLabels << /Nums [0 << /S /r >> 1 << /S /D /St 1 >>] >> >>",
    )
    pdf.add(
        2,
        b"<< /Type /Pages /Count 2 /Kids [3 0 R 5 0 R] /MediaBox [0 0 612 792] "
        b"/Resources << /Font << /F1 7 0 R >> >> >>",
    )
    pdf.add(3, b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>")
    pdf.stream(4, "", b"BT /F1 12 Tf 72 700 Td (Front matter) Tj ET\n")
    pdf.add(5, b"<< /Type /Page /Parent 2 0 R /Contents 6 0 R >>")
    pdf.stream(6, "", b"BT /F1 12 Tf 72 700 Td (Numbered body) Tj ET\n")
    pdf.add(
        7,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica"
        b" /Encoding /WinAnsiEncoding /FirstChar 32 /LastChar 126 /Widths ["
        + " ".join(str(w) for w in HELVETICA_WIDTHS).encode()
        + b"] >>",
    )
    return pdf.build(1)


def build_page_tree_pdf() -> bytes:
    pdf = Pdf()
    pdf.add(1, b"<< /Type /Catalog /Pages 2 0 R >>")
    # The first kid is written inline; the second is an intermediate node.
    pdf.add(
        2,
        b"<< /Type /Pages /Count 2 /Kids ["
        b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R >> 6 0 R] "
        b"/MediaBox [0 0 612 792] "
        b"/Resources << /Font << /F1 5 0 R >> >> >>",
    )
    pdf.stream(4, "", b"BT /F1 12 Tf 72 700 Td (Direct leaf page) Tj ET\n")
    pdf.add(
        5,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica"
        b" /Encoding /WinAnsiEncoding /FirstChar 32 /LastChar 126 /Widths ["
        + " ".join(str(w) for w in HELVETICA_WIDTHS).encode()
        + b"] >>",
    )
    pdf.add(6, b"<< /Type /Pages /Parent 2 0 R /Count 1 /Kids [7 0 R] >>")
    pdf.add(
        7,
        b"<< /Type /Page /Parent 6 0 R /Contents 8 0 R"
        b" /TrimBox [10 10 602 782] /BleedBox [5 5 607 787] >>",
    )
    pdf.stream(8, "", b"BT /F1 12 Tf 72 700 Td (Boxed page) Tj ET\n")
    return pdf.build(1)


# A named destination pointing into page 2. Deleting that page would leave the
# destination aimed at an object that is no longer in the page tree, so the
# delete is refused until named destinations can be rewritten.
def build_destinations_pdf() -> bytes:
    pdf = Pdf()
    pdf.add(1, b"<< /Type /Catalog /Pages 2 0 R /Dests 9 0 R >>")
    pdf.add(
        2,
        b"<< /Type /Pages /Count 2 /Kids [3 0 R 6 0 R] /MediaBox [0 0 612 792] "
        b"/Resources << /Font << /F1 5 0 R >> >> >>",
    )
    pdf.add(3, b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>")
    pdf.stream(4, "", b"BT /F1 12 Tf 72 700 Td (First page) Tj ET\n")
    pdf.add(
        5,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica"
        b" /Encoding /WinAnsiEncoding /FirstChar 32 /LastChar 126 /Widths ["
        + " ".join(str(w) for w in HELVETICA_WIDTHS).encode()
        + b"] >>",
    )
    pdf.add(6, b"<< /Type /Page /Parent 2 0 R /Contents 7 0 R >>")
    pdf.stream(7, "", b"BT /F1 12 Tf 72 700 Td (Target page) Tj ET\n")
    pdf.add(9, b"<< /Chapter2 [6 0 R /XYZ 72 700 0] >>")
    return pdf.build(1)


# A catalogue action that uses a destination name outside the link/outline
# models. Renaming or deleting /Start without rewriting /OpenAction would leave
# a healthy-looking file whose launch action points nowhere, so Titan refuses.
def build_opaque_destination_pdf() -> bytes:
    pdf = Pdf()
    pdf.add(
        1,
        b"<< /Type /Catalog /Pages 2 0 R /Dests 6 0 R /OpenAction /Start >>",
    )
    pdf.add(
        2,
        b"<< /Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 612 792] "
        b"/Resources << /Font << /F1 5 0 R >> >> >>",
    )
    pdf.add(3, b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>")
    pdf.stream(4, "", b"BT /F1 12 Tf 72 700 Td (Launch target) Tj ET\n")
    pdf.add(
        5,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica"
        b" /Encoding /WinAnsiEncoding /FirstChar 32 /LastChar 126 /Widths ["
        + " ".join(str(w) for w in HELVETICA_WIDTHS).encode()
        + b"] >>",
    )
    pdf.add(6, b"<< /Start [3 0 R /Fit] >>")
    return pdf.build(1)


# A real outline tree plus a modern named-destination name tree. The first
# bookmark has view coordinates that differ from /Fit and keys Titan does not
# model; a reorder must change only the linked-list/tree keys and leave all of
# those alone. The child makes a flat-list implementation visibly wrong.
def build_navigation_pdf() -> bytes:
    pdf = Pdf()
    pdf.add(
        1,
        b"<< /Type /Catalog /Pages 2 0 R /Outlines 9 0 R "
        b"/Names << /Dests 13 0 R >> >>",
    )
    pdf.add(
        2,
        b"<< /Type /Pages /Count 2 /Kids [3 0 R 6 0 R] /MediaBox [0 0 612 792] "
        b"/Resources << /Font << /F1 5 0 R >> >> >>",
    )
    pdf.add(
        3,
        b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Annots [14 0 R] >>",
    )
    pdf.stream(4, "", b"BT /F1 12 Tf 72 700 Td (First chapter) Tj ET\n")
    pdf.add(
        5,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica"
        b" /Encoding /WinAnsiEncoding /FirstChar 32 /LastChar 126 /Widths ["
        + " ".join(str(w) for w in HELVETICA_WIDTHS).encode()
        + b"] >>",
    )
    pdf.add(6, b"<< /Type /Page /Parent 2 0 R /Contents 7 0 R >>")
    pdf.stream(7, "", b"BT /F1 12 Tf 72 700 Td (Appendix) Tj ET\n")
    pdf.add(9, b"<< /Type /Outlines /First 10 0 R /Last 11 0 R /Count 3 >>")
    pdf.add(
        10,
        b"<< /Title (Chapter one) /Parent 9 0 R /Next 11 0 R "
        b"/First 12 0 R /Last 12 0 R /Count 1 "
        b"/Dest [3 0 R /XYZ 72 700 1.25] /C [1 0 0] /F 2 "
        b"/TitanKeep (outline metadata) >>",
    )
    pdf.add(
        11,
        b"<< /Title (Appendix) /Parent 9 0 R /Prev 10 0 R /Dest (appendix) >>",
    )
    pdf.add(
        12,
        b"<< /Title (Details) /Parent 10 0 R /Dest [6 0 R /Fit] >>",
    )
    pdf.add(
        13,
        b"<< /Names [(appendix) [6 0 R /XYZ 90 650 1.5]] "
        b"/Limits [(appendix) (appendix)] /TitanKeep (name tree metadata) >>",
    )
    pdf.add(
        14,
        b"<< /Type /Annot /Subtype /Link /Rect [72 660 220 680] "
        b"/Dest [6 0 R /XYZ 33 44 2] /TitanKeep (link metadata) >>",
    )
    return pdf.build(1)


# A rotated image and a sheared one. Neither is its own bounding box, and a
# shear cannot be expressed as "a box plus an angle" at all — so the canvas has
# to keep the real four corners rather than trying to rebuild them.
def build_rotated_image_pdf() -> bytes:
    pdf = Pdf()
    pdf.add(1, b"<< /Type /Catalog /Pages 2 0 R >>")
    pdf.add(
        2,
        b"<< /Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 612 792] >>",
    )
    pdf.add(
        3,
        b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R "
        b"/Resources << /XObject << /Im1 5 0 R >> >> >>",
    )
    # A 45-degree rotation, then a shear, each around its own placement.
    pdf.stream(
        4,
        "",
        b"q 70.7 70.7 -70.7 70.7 200 300 cm /Im1 Do Q\n"
        b"q 100 0 50 100 350 500 cm /Im1 Do Q\n",
    )
    pdf.stream(
        5,
        " /Type /XObject /Subtype /Image /Width 1 /Height 1"
        " /ColorSpace /DeviceRGB /BitsPerComponent 8",
        b"\x20\x40\x60",
    )
    return pdf.build(1)


def build_xref_stream_pdf() -> bytes:
    """The 1.5 path: an xref *stream* plus an object stream.

    Nothing here is optional in the wild — a file saved by any current version
    of Word, Acrobat or LibreOffice looks like this, and a reader that only
    understands the 1.4 table finds no pages in it at all.
    """
    # Objects 1 (catalog), 2 (pages) and 4 (font) are packed into object
    # stream 6; the page and its content stay as file objects.
    packed = [
        (1, b"<< /Type /Catalog /Pages 2 0 R >>"),
        (2, b"<< /Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 612 792] >>"),
        (
            4,
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica"
            b" /Encoding /WinAnsiEncoding >>",
        ),
    ]
    header = b""
    body = b""
    for number, data in packed:
        header += f"{number} {len(body)} ".encode()
        body += data + b" "
    objstm_data = header + body
    first = len(header)

    content = b"BT /F1 18 Tf 72 700 Td (Compressed cross references) Tj ET\n"

    out = bytearray(b"%PDF-1.5\n%\xe2\xe3\xcf\xd3\n")
    offsets = {}

    def emit(number: int, body: bytes) -> None:
        offsets[number] = len(out)
        out.extend(f"{number} 0 obj\n".encode() + body + b"\nendobj\n")

    emit(
        3,
        b"<< /Type /Page /Parent 2 0 R /Contents 5 0 R"
        b" /Resources << /Font << /F1 4 0 R >> >> >>",
    )
    deflated = zlib.compress(content)
    emit(
        5,
        f"<< /Length {len(deflated)} /Filter /FlateDecode >>\nstream\n".encode()
        + deflated
        + b"\nendstream",
    )
    packed_deflated = zlib.compress(objstm_data)
    emit(
        6,
        f"<< /Type /ObjStm /N {len(packed)} /First {first} "
        f"/Length {len(packed_deflated)} /Filter /FlateDecode >>\nstream\n".encode()
        + packed_deflated
        + b"\nendstream",
    )

    # Object 7 is the cross-reference stream itself, so its own offset is where
    # it is about to be written.
    xref_offset = len(out)
    offsets[7] = xref_offset

    # /W [1 4 2]: one byte of type, four of offset-or-container, two of
    # generation-or-index.
    rows = bytearray()

    def row(kind: int, second: int, third: int) -> None:
        rows.append(kind)
        rows.extend(second.to_bytes(4, "big"))
        rows.extend(third.to_bytes(2, "big"))

    row(0, 0, 65535)  # object 0, free
    for number in range(1, 8):
        if number in (1, 2, 4):
            index = [n for n, _ in packed].index(number)
            row(2, 6, index)
        else:
            row(1, offsets[number], 0)

    rows_deflated = zlib.compress(bytes(rows))
    out.extend(
        f"7 0 obj\n<< /Type /XRef /Size 8 /W [1 4 2] /Root 1 0 R"
        f" /Length {len(rows_deflated)} /Filter /FlateDecode >>\nstream\n".encode()
    )
    out.extend(rows_deflated)
    out.extend(b"\nendstream\nendobj\n")
    out.extend(f"startxref\n{xref_offset}\n%%EOF\n".encode())
    return bytes(out)


def build_damaged_pdf(healthy: bytes) -> bytes:
    """A real file with a lying `startxref`.

    This is not a contrived case: an appended byte, a truncated transfer or a
    tool that rewrote the file without fixing its table all produce it, and
    every viewer people rely on recovers by scanning. Refusing to open a file
    that Preview and Acrobat open is not a defensible reading of the spec.
    """
    marker = healthy.rfind(b"startxref")
    return healthy[:marker] + b"startxref\n999999\n%%EOF\n"



# ---------------------------------------------------------------------------
# Write them out
# ---------------------------------------------------------------------------

if __name__ == "__main__":
    for name, data in [
        ("titan-unicode.ttf", build_unicode_font()),
        ("titan-latin.ttf", build_latin_font()),
        ("titan-restricted.ttf", build_restricted_font()),
        ("titan-hebrew.ttf", build_hebrew_font()),
        ("titan-cjk.ttf", build_cjk_font()),
        ("titan-ligature.ttf", build_ligature_font()),
        ("titan-collection.ttc", build_collection(build_latin_font(), build_unicode_font())),
        ("titan-text.ttf", build_text_font()),
        ("titan-text-bold.ttf", build_text_font(weight=700)),
        ("titan-text-italic.ttf", build_text_font(italic=True)),
        # Preview-and-print embedding: a document may show text in it, and
        # nothing may be edited with it.
        ("titan-text-preview.ttf", build_text_font(fs_type=0x0004)),
    ]:
        (HERE / name).write_bytes(data)
        print(f"{name}: {len(data)} bytes")

    sample_pdf = build_sample_pdf()
    for name, data in [
        ("titan-sample.pdf", sample_pdf),
        ("titan-xrefstream.pdf", build_xref_stream_pdf()),
        ("titan-forms.pdf", build_form_pdf()),
        ("titan-inherit.pdf", build_inherited_resources_pdf()),
        ("titan-legacy13.pdf", build_legacy_version_pdf()),
        ("titan-pagetree.pdf", build_page_tree_pdf()),
        ("titan-dests.pdf", build_destinations_pdf()),
        ("titan-dests-open-action.pdf", build_opaque_destination_pdf()),
        ("titan-navigation.pdf", build_navigation_pdf()),
        ("titan-pagelabels.pdf", build_page_labels_pdf()),
        ("titan-thumb.pdf", build_thumbnail_pdf()),
        ("titan-rotated.pdf", build_rotated_image_pdf()),
        ("titan-kerned.pdf", build_kerned_pdf()),
        (
            "titan-lastmodified.pdf",
            build_page_dependency_pdf(b"/LastModified (D:20200101000000Z)"),
        ),
        ("titan-pieceinfo.pdf", build_page_dependency_pdf(b"/PieceInfo << /Foo << >> >>")),
        ("titan-annotated.pdf", build_annotated_pdf()),
        ("titan-acroform.pdf", build_acroform_pdf()),
        ("titan-structure.pdf", build_structure_pdf()),
        ("titan-xfa.pdf", build_xfa_pdf()),
        ("titan-damaged.pdf", build_damaged_pdf(sample_pdf)),
    ]:
        (HERE / name).write_bytes(data)
        print(f"{name}: {len(data)} bytes")
