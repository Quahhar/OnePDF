# OnePDF

An all-in-one PDF reader and editor: a Rust engine (`one_pdf`, at the root) and
the Android app built on it ([`app/`](app/)).

Lifted from [Titan](../titan)'s PDF layer — the object model, the readers, the
editors, the render core they sit on, and the bridge surface over them — with
the spreadsheet, word-processing, presentation and macro halves left behind.

```toml
[dependencies]
one_pdf = { path = "../one_pdf" }
```

```rust
use one_pdf::{read_pdf, Document};
use one_pdf::codec::FormatId;

// Read: pages, their text, their geometry, and whether a page needs OCR.
let summary = read_pdf(&bytes)?;
println!("{} pages", summary.page_count());

// Edit: a session with undo/redo over the positioned canvas.
let mut document = Document::open(&bytes, FormatId::Pdf)?;
let page_count = document.pdf_canvas_pages()?.len();
document.rotate_pdf_canvas_page(0, 90)?;
let saved = document.encode()?;
```

## Layout

60 source files, ~48k lines.

| Module | What it holds |
|---|---|
| `one_pdf::pdf` (`codec::pdf`) | The format: objects, cross-reference tables and damaged-file recovery, stream filters, fonts, content streams, text extraction, the positioned canvas, annotations, AcroForms, encryption, redaction, flattening, optimisation, page operations, navigation, tagged-PDF structure, rasterising, and formatted-PDF authoring |
| `one_pdf::core` | The editor: `Document`, with undo/redo, autosave, search, line operations, format conversion, and the canvas/forms/structure editing sessions layered over the format |
| `one_pdf::render` | Text layout — font resolution, shaping, line breaking — shared by rasterising and text placement |
| `one_pdf::codec::ooxml` | The rich-text model: formatted paragraphs, list numbering, the style table. The input `pdf::export` draws a formatted PDF from. No package layer, no ZIP |
| `one_pdf::codec::markdown`, `::plain`, `::limits` | Markdown and plain text, so a document can be authored into a PDF; and the hostile-input guards |
| `one_pdf::api` | The flutter_rust_bridge translation layer, behind the `bridge` feature |

`Document` is the editor surface: ~100 PDF methods (canvas elements, annotations,
watermarks, headers and footers, bookmarks and named destinations, form fields,
layers and accessibility, OCR planning and application, page insert/delete/
reorder/rotate/resize) plus the generic text-editing ones it inherits.

## Features

`bridge` (**on by default**) compiles `api`, the flutter_rust_bridge
translation layer, and pulls in `flutter_rust_bridge` and `serde`. Taking the
crate with `default-features = false` drops the module and both dependencies,
leaving a library with no FFI surface at all. Both configurations are tested.

## Reading is not editing

A PDF is full of things no model represents: colour profiles, digital
signatures, vendor extensions. Losing any of them on save destroys the user's
document. So the original bytes are kept beside the model, an unchanged file is
handed back exactly as it arrived, and a foreign file is patched as an
append-only incremental update rather than regenerated. Only a file this engine
wrote — plain text on a page, fully modelled — is rebuilt whole.

That marker is the catalogue key `TitanSimpleText`, kept deliberately: files
Titan wrote stay editable here, and vice versa. Renaming it would strand every
document either side already produced.

## The flate2 backend is not optional

`Cargo.toml` asks for flate2's `zlib-rs` feature explicitly, and the engine is
incorrect without it. `filter::inflate_complete` drives `Decompress` with
`FlushDecompress::Finish` against an 8 KiB output buffer, looping until the
stream ends. zlib-rs returns `Ok` and asks to be called again when that buffer
fills. miniz_oxide — flate2's default backend — reads the same call as a failed
finish and errors, so every stream decompressing to more than 8 KiB fails to
inflate.

In Titan this feature is never requested. It arrives through Cargo's feature
unification from the `zip` crate that OOXML needs, which leaves Titan's PDF
reader depending on a spreadsheet dependency for its correctness — a coupling
nothing records and no test would catch until `zip` changed. Naming it here is
what turned two failing tests back into passing ones.

## Tests

```
cargo test                        # 523 tests
cargo test --no-default-features  # 521; the two bridge tests are gated off
```

31 integration files plus the unit tests, against 26 checked-in fixtures.
`tests/fixtures/make_fixtures.py` regenerates every one of them byte for byte —
it is the PDF and font half of Titan's fixture builder, and the fixtures in this
directory were verified against it.

### Fuzzing

`fuzz/` is a separate cargo-fuzz workspace with the PDF target and a corpus of
2,724 seeds — the 350 PDFs LibreOffice rendered from Titan's DOCX conformance
corpus, plus the checked-in fixtures. `fuzz/corpus/` is gitignored and derived;
`python3 fuzz/seed.py` rebuilds it. Findings are landed as replayable
reproducers in `tests/fixtures/fuzz-regressions/`, which `tests/fuzz_regressions.rs`
re-runs on every ordinary `cargo test`.

## What did not come across

Four files, all of which need an Office engine this crate does not carry:

| File | Needs |
|---|---|
| `codec/pdf/sheet_pdf.rs` | XLSX→PDF: `codec::ooxml::xlsx`, `xlsx_styles`, `xlsx_print`, `xlsx_appearance`, `core::sheet_print`, `core::calc::format` |
| `core/pdf_conversion.rs` | PDF→editable: the Word, Excel and PowerPoint *writers* |
| `tests/sheet_pdf.rs`, `tests/pdf_conversion.rs` | The two above |

Bringing them means bringing roughly 11k lines of spreadsheet engine plus the
OOXML package layer and `zip` — which is Titan again.

Smaller casualties of the same boundary: `convert_pdf_document` in the bridge
API, `Document`'s spreadsheet and macro methods, the CSV formula guard, the
macro trust boundary, and one test apiece in `export_pdf.rs` (CSV→PDF, needs the
Excel cell model) and `hostile_files.rs` (the OOXML and formula guards, which
still exist in `codec::limits` but have nothing here to guard).

## The app

[`app/`](app/) is OnePDF: a Flutter editor for Android, and the reason the
bridge surface exists. It holds no PDF logic of its own — the page image, the
object geometry, the undo stacks, the refusals and the save semantics all come
from this crate, through 164 generated bridge calls.

```bash
cd app && flutter run
```

Building the app builds this crate for the Android targets: `app/rust_builder`
points cargokit at this manifest directly rather than at a wrapper, which is
why `[lib] crate-type` carries `cdylib` and `staticlib` beside `rlib`.

Two patches to the vendored cargokit were what made that build run at all. Its
`gradle/plugin.gradle` called `project.exec {}`, which Gradle removed in 9.0
and the wrapper here pins 9.1, so the Rust step failed before it started; it
now takes an injected `ExecOperations`. And `rust_builder/android/build.gradle`
compiled against API 33 while the AndroidX libraries it pulls in transitively
require 34 or later, which failed the build behind the first fault. Both are
edits to vendored template code, and both have to survive a cargokit update.
`src/frb_generated.rs` is flutter_rust_bridge's glue, regenerated by
`flutter_rust_bridge_codegen generate` from `app/` and gated behind the
`bridge` feature like `api` itself.

The app opens in a reading mode — continuous pages, per-page zoom, a draggable
scroll thumb, nothing drawn over them — and editing is a mode you enter
deliberately. In it, objects are dragged and resized directly on the page with a
live preview, text is retyped in place, and form fields are shaded where they
sit so filling one is a tap on the box rather than a hunt through a panel. The
tool rail is grouped by the kind of work rather than laid out as eighteen
undifferentiated buttons.

It registers as a handler for `application/pdf`, so tapping a document in Files,
Gmail or Chrome opens it here; the home screen lists what has been opened before,
and any document can be handed back out through the system share sheet.

It autosaves through the engine's own snapshot API, so a crash costs nothing,
and it warns before the back gesture throws away work that has never been
written to a file.

What the app covers: page rendering with pan and zoom that redraws for the zoom
level rather than upscaling a bitmap, object selection,
direct-manipulation move and resize, text replacement and placement, images,
ink, highlights and the other markup kinds, notes, shapes, polygons, stamps,
links, comments with replies, form filling, bookmarks and named destinations,
page insert/delete/reorder/rotate/resize/crop/duplicate/extract/split/import/
merge, page export as PNG, authoring a PDF from text or Markdown, watermarks,
headers and footers, page numbers, backgrounds, layers, tagged-PDF alt text and
a drag-to-set reading order, OCR planning and application, redaction,
optimisation, flattening, passwords and permissions, signature reporting,
find & replace with match stepping, crash recovery, and recent documents.

RevenueCat and AdMob are wired behind `--dart-define` keys; with none supplied
the app is a complete, unrestricted editor showing no ads at all. There are no
banner ads in any configuration — the free tier is paid for by an occasional
full-screen ad between finished tasks, behind a consent gate and four pacing
rules. See [`app/README.md`](app/README.md).

## Platform

`platform/` holds the host-side PDF files from Titan — the OCR channel for
Android and iOS, the generated Dart binding, the bridge tests. Nothing there is
built by this crate; `app/` is where the Android half of it is actually wired
up, and `platform/ios/PdfOcrChannel.swift` is still waiting for an iOS target. The engine plans OCR and absorbs its results; the
recognition itself comes from the operating system. See `platform/README.md`.

## Provenance

Copied from Titan at `dda17fe` (branch `section-h-closeout`), including that
branch's uncommitted render-layer work. Titan itself was not modified.
`PDF_EDITING_HANDOFF.md` is Titan's PDF design and handoff document, carried
across unchanged.
