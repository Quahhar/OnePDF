//! The device's own fonts, used without registering anything.
//!
//! A test binary of its own, with one test: the device's fonts are decided once
//! per process, so a second test here could only ever see the first one's.

use std::path::Path;

use one_pdf::codec::pdf::canvas::{PdfCanvas, PdfCanvasBounds};
use one_pdf::codec::pdf::fontset::SystemFonts;
use one_pdf::codec::FormatId;
use one_pdf::core::document::Document;

#[test]
fn a_document_draws_with_the_devices_fonts_without_registering_any() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    assert!(
        SystemFonts::install(SystemFonts::from_faces([
            // A file the device lists but cannot read is passed over.
            (fixtures.join("missing.ttf"), 0, Vec::new()),
            (fixtures.join("titan-latin.ttf"), 0, Vec::new()),
            (
                fixtures.join("titan-cjk.ttf"),
                0,
                vec!["zh-Hans".to_string()]
            ),
        ])),
        "nothing may ask for the device's fonts before they are installed"
    );

    let sample = std::fs::read(fixtures.join("titan-sample.pdf")).expect("sample");
    let mut document = Document::open(&sample, FormatId::Pdf).expect("open");
    assert!(document
        .pdf_can_write_text("\u{4E2D}\u{6587}")
        .expect("ask"));

    let bounds = PdfCanvasBounds {
        left: 72.0,
        top: 300.0,
        width: 300.0,
        height: 24.0,
    };
    document
        .add_pdf_canvas_text(
            0,
            bounds,
            "\u{4E2D}\u{6587}".to_string(),
            None,
            18.0,
            0.0,
            None,
        )
        .expect("the device has a font for it");
    let saved = document.encode().expect("save");

    let reopened = PdfCanvas::from_bytes(&saved).expect("reopen");
    assert!(
        reopened.pages()[0].text().contains("\u{4E2D}\u{6587}"),
        "{:?}",
        reopened.pages()[0].text()
    );
}
