# DOCX conformance corpus

This directory is the checked-in oracle for `tests/docx_conformance.rs`.

- `corpus.zip` contains 350 `source/*.docx` files and matching
  `reference/*.pdf` files.
- Every source reports `Microsoft Office Word` in `docProps/app.xml`.
- The sources come from LibreOffice's Writer OOXML export regression corpus at
  commit `0e10904d3cbe9186b4ffdd96128dfcd398260632`, directory
  `sw/qa/extras/ooxmlexport/data/`.
- The references were rendered with LibreOffice Writer 24.2.7.2 on Linux. They
  are an independent open-source layout oracle, not a claim that LibreOffice
  and Microsoft Word render every document identically. Word's own cached page
  count is retained separately in `manifest.tsv` so the harness reports that
  disagreement too.
- `manifest.tsv` pins the SHA-256 of both members, Word's cached page count when
  present, the reference page count, and LibreOffice's source blob id.

The imported files and their rendered derivatives are distributed under the
Mozilla Public License 2.0; the complete text is in `COPYING.MPL`. The exact
upstream source for a file named `NAME.docx` is:

```text
https://github.com/LibreOffice/core/blob/0e10904d3cbe9186b4ffdd96128dfcd398260632/sw/qa/extras/ooxmlexport/data/NAME.docx
```

Do not replace these with generated Titan documents. The point of this corpus
is that the inputs were saved by Word and the references were rendered by a
second implementation. A generated self-oracle can only prove that Titan
agrees with itself.

The corpus is intentionally one outer archive rather than 700 loose binary
files. DOCX and PDF are already compressed, and keeping the pairs together
makes omissions and moving references obvious. Regeneration requires an
explicit fixture-maintenance change; ordinary tests never invoke LibreOffice or
use the network.
