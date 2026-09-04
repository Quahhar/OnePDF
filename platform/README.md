# Platform reference

Not built by this crate, and not wired to anything. These are the host-side
files from Titan that concern PDF, kept here so whatever app is built on
`one_pdf` starts from what already worked rather than from a blank file.

| Path | What it is |
|---|---|
| `flutter/lib/src/pdf_ocr.dart` | The Dart side of the OCR channel |
| `flutter/lib/src/rust/api/pdf_canvas.dart` | Generated flutter_rust_bridge binding for `api::pdf_canvas` |
| `flutter/integration_test/pdf_ocr_channel_test.dart` | Integration test for the channel |
| `flutter/test/rust_bridge_test.dart` | Titan's bridge test, carried whole; its `group('pdf', ...)` is the part that concerns this engine |
| `android/PdfOcrChannel.kt` | Android's OCR provider, via ML Kit |
| `ios/PdfOcrChannel.swift` | iOS's OCR provider, via Vision |

## Why OCR lives out here

The engine plans OCR and absorbs its results — `Document::pdf_ocr_plan` decides
which pages have no text layer and therefore need it, and
`Document::apply_pdf_ocr` writes recognised text back onto the page. What it
does *not* do is recognise anything. The recognition comes from the operating
system, because both platforms ship a good engine and neither can be called
from portable Rust. So the engine defines the shape of the work and the host
performs it.

An app on a platform without a system OCR engine has to supply its own provider
against the same shape; nothing in the engine assumes where the text came from.

## Regenerating the Dart binding

`pdf_canvas.dart` is generated output, not source. It matches Titan's
`api::pdf_canvas` at the time of the copy. This crate's `api` module is the same
file, so regenerating with `flutter_rust_bridge_codegen` against `src/api/`
reproduces it — with the two functions that needed the Word and Excel writers
absent, because they did not come across.

## Tauri

Titan's Tauri layer has no PDF-engine commands to bring. Its one PDF entry
point, `host_start_pdf_export`, exports a *spreadsheet* to PDF and calls into
the sheet API; the rest is the string `"pdf"` in a format lookup.
