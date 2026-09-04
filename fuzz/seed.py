#!/usr/bin/env python3
"""Fill the PDF fuzz corpus from the fixtures the test suite already ships.

A coverage-guided fuzzer starting from nothing spends its first hours
rediscovering what a cross-reference table is; started from 350 real PDFs it
spends them on the object and filter parsers, which is where the bugs are.

Everything written here is derived, never authored — `fuzz/corpus/` is
gitignored and this script rebuilds it:

    python3 fuzz/seed.py

Sources, both already in the tree:

  * `tests/fixtures/docx-conformance/corpus.zip` — the 350 PDFs LibreOffice
    rendered from its DOCX corpus. The archive carries the `.docx` originals
    too; only the PDFs are read here. Its licence is beside it in COPYING.MPL.
  * `tests/fixtures/*.pdf` — the hand-authored samples, each one written to
    carry a shape that has broken a parser before: a damaged xref, an object
    stream, an encrypted file, an XFA form, a page tree with inherited
    attributes.

Seeds are capped at 64 KiB from the bulk archive: a fuzzer spending its budget
mutating byte 900,000 of a 3 MB file is not fuzzing. The cap is deliberately
*not* applied to the checked-in fixtures — there are a couple of dozen, each
one is a shape rather than bulk, and a cap applied there silently leaves the
most interesting seeds out.
"""

import hashlib
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FIXTURES = ROOT / "tests" / "fixtures"
CORPUS = Path(__file__).resolve().parent / "corpus"

DOCX_ARCHIVE = FIXTURES / "docx-conformance" / "corpus.zip"

# Big enough for a real document, small enough that a mutation run stays fast.
MAX_SEED_BYTES = 64 * 1024


def write_seed(target: str, data: bytes) -> bool:
    """Write one seed, named by its content so re-running changes nothing."""
    directory = CORPUS / target
    directory.mkdir(parents=True, exist_ok=True)
    path = directory / hashlib.sha256(data).hexdigest()[:32]
    if path.exists():
        return False
    path.write_bytes(data)
    return True


def seed_from_archive(target: str, archive: Path, suffixes: tuple) -> int:
    """Every entry of `archive` whose name ends in one of `suffixes`."""
    if not archive.exists():
        raise SystemExit(f"missing corpus {archive} — it is checked in; is this a full clone?")
    written = 0
    with zipfile.ZipFile(archive) as zf:
        for info in zf.infolist():
            if info.is_dir() or not info.filename.lower().endswith(suffixes):
                continue
            if info.file_size > MAX_SEED_BYTES or info.file_size == 0:
                continue
            written += write_seed(target, zf.read(info))
    return written


def seed_from_fixtures(target: str, suffixes: tuple) -> int:
    """Every checked-in fixture of these types, **cap or no cap**."""
    written = 0
    for path in sorted(FIXTURES.glob("*")):
        if not path.is_file() or not path.name.lower().endswith(suffixes):
            continue
        written += write_seed(target, path.read_bytes())
    return written


def main() -> int:
    counts = {
        "pdf": seed_from_archive("pdf", DOCX_ARCHIVE, (".pdf",))
        + seed_from_fixtures("pdf", (".pdf",)),
    }

    for target in sorted(counts):
        held = len(list((CORPUS / target).glob("*"))) if (CORPUS / target).is_dir() else 0
        print(f"{target:8} +{counts[target]:<6} {held} seeds")

    # A target with no seed at all is worth failing on: it is silently the
    # weakest fuzzer in the set, and it looks identical to a healthy one.
    empty = [t for t in counts if not (CORPUS / t).is_dir() or not any((CORPUS / t).iterdir())]
    if empty:
        print(f"no seeds for: {', '.join(sorted(empty))}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
