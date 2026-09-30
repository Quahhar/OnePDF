# Test files

What `npm run test:tools` (`web/scripts/try-tools.mjs`) runs every tool on.
Real documents rather than made-up ones: a tool that works on a fixture made to
suit it can still fail on the first file a person brings.

| File | What it is | Where it came from |
|---|---|---|
| `research-proposal.pdf` | 12 pages of text, headings, a contents page, references | Supplied by the user (2026-09-24) |
| `cv-okoh.pdf` | A one-page CV: plain text, sections, a two-column profile | Supplied by the user |
| `cv-designed.pdf` | A designed one-page CV: a photo, colour blocks, drawn marks | Supplied by the user |
| `sample.docx` | A Word document | Apache POI test data, `test-data/document/SampleDoc.docx` |
| `sample.xlsx` | A spreadsheet | Apache POI test data, `test-data/spreadsheet/SampleSS.xlsx` |
| `sample.pptx` | A presentation | Apache POI test data, `test-data/slideshow/SampleShow.pptx` |
| `fillable-form-w9.pdf` | A real fillable form (AcroForm) | IRS Form W-9, <https://www.irs.gov/pub/irs-pdf/fw9.pdf> |
| `photo.jpg` | A landscape photograph, 1280 × 575 | Wikimedia Commons, `Fronalpstock_big.jpg` (1280 px thumbnail), CC BY-SA |
| `diagram.png` | A PNG with transparency, 800 × 600 | Wikimedia Commons, `PNG_transparency_demonstration_1.png`, CC BY-SA |
| `notes.txt` | Plain text with a naira amount written as N | Written here |
| `plan.md` | Markdown: headings, emphasis, a list, a table | Written here |

Apache POI's test data is on GitHub at `apache/poi`, branch `trunk`, under the
Apache License 2.0.

The scanned page for OCR is not stored: the run makes it by drawing page 3 of
`research-proposal.pdf` as a picture and making a PDF of that, so what the
recognised text should say is known exactly.

The two CVs hold personal details. Keep this folder on this machine.
