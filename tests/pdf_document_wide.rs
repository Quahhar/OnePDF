//! Document-wide PDF additions: watermarks, running text, numbering, and backgrounds.

use std::io::Write;

use one_pdf::codec::pdf::canvas::{
    PdfCanvasColor, PdfDocumentDecorationKind, PdfHeaderFooterOptions, PdfHeaderFooterRow,
    PdfImageWatermarkOptions, PdfPageNumberOptions, PdfPageTextPosition, PdfTextWatermarkOptions,
};
use one_pdf::codec::pdf::document::PdfDocument;
use one_pdf::codec::pdf::page::{page_content, pages};
use one_pdf::codec::pdf::raster::render_page;
use one_pdf::codec::FormatId;
use one_pdf::core::document::Document;

fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|error| panic!("missing fixture {path}: {error}"))
}

fn color(red: f64, green: f64, blue: f64) -> PdfCanvasColor {
    PdfCanvasColor { red, green, blue }
}

fn png_1x1() -> Vec<u8> {
    fn chunk(tag: &[u8], data: &[u8]) -> Vec<u8> {
        let mut crc = flate2::Crc::new();
        crc.update(tag);
        crc.update(data);
        let mut out = (data.len() as u32).to_be_bytes().to_vec();
        out.extend_from_slice(tag);
        out.extend_from_slice(data);
        out.extend_from_slice(&crc.sum().to_be_bytes());
        out
    }

    let mut ihdr = 1u32.to_be_bytes().to_vec();
    ihdr.extend_from_slice(&1u32.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(&[0x00, 0x9a, 0x62, 0x2c]).unwrap();
    let idat = encoder.finish().unwrap();
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    out.extend_from_slice(&chunk(b"IHDR", &ihdr));
    out.extend_from_slice(&chunk(b"IDAT", &idat));
    out.extend_from_slice(&chunk(b"IEND", b""));
    out
}

#[test]
fn text_watermarks_span_pages_as_one_persistent_undo_step() {
    let original = fixture("titan-sample.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    let outcome = document
        .add_pdf_text_watermark(PdfTextWatermarkOptions {
            page_indices: vec![2, 0, 2],
            text: "CONFIDENTIAL {page}/{pages}".to_string(),
            font_name: None,
            font_size: 28.0,
            color: color(0.8, 0.1, 0.2),
            opacity: 0.35,
            rotation_degrees: -35.0,
        })
        .expect("watermark");
    assert_eq!(outcome.page_indices, [0, 2]);
    assert_eq!(outcome.elements.len(), 2);
    assert!(document
        .pdf_canvas_page(0)
        .unwrap()
        .text()
        .contains("CONFIDENTIAL 1/3"));
    assert!(!document
        .pdf_canvas_page(1)
        .unwrap()
        .text()
        .contains("CONFIDENTIAL"));
    assert!(document
        .pdf_canvas_page(2)
        .unwrap()
        .text()
        .contains("CONFIDENTIAL 3/3"));

    document
        .undo_pdf_canvas()
        .expect("one undo removes the command");
    assert!(!document.text().contains("CONFIDENTIAL"));
    document
        .redo_pdf_canvas()
        .expect("one redo restores the command");

    let saved = document.encode().expect("save");
    assert!(saved.starts_with(&original));
    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    let watermarks: Vec<_> = reopened
        .pdf_canvas_pages()
        .unwrap()
        .iter()
        .flat_map(|page| &page.elements)
        .filter(|element| element.decoration_kind == Some(PdfDocumentDecorationKind::Watermark))
        .collect();
    assert_eq!(watermarks.len(), 2);
    assert!(watermarks
        .iter()
        .all(|element| element.color == Some(color(0.8, 0.1, 0.2))));
    assert!(watermarks
        .iter()
        .all(|element| (element.opacity - 0.35).abs() < 0.001));
}

#[test]
fn image_watermarks_and_backgrounds_keep_their_real_stacking_order() {
    let original = fixture("titan-sample.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    document
        .set_pdf_page_background_color(vec![0], color(0.2, 0.7, 0.9))
        .expect("background");
    document
        .add_pdf_image_watermark(PdfImageWatermarkOptions {
            page_indices: vec![0],
            bytes: png_1x1(),
            width_fraction: 0.25,
            opacity: 0.4,
            rotation_degrees: 15.0,
        })
        .expect("image watermark");
    let saved = document.encode().expect("save");

    let parsed = PdfDocument::parse(&saved).expect("parse");
    let content = page_content(&parsed, &pages(&parsed)[0]);
    let text = String::from_utf8_lossy(&content);
    let background = text.find("/TitanKind /Background").expect("background tag");
    let watermark = text.find("/TitanKind /Watermark").expect("watermark tag");
    assert!(
        background < watermark,
        "the background was not emitted as an underlay"
    );

    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    let page = reopened.pdf_canvas_page(0).unwrap();
    let background = page
        .elements
        .iter()
        .find(|element| element.decoration_kind == Some(PdfDocumentDecorationKind::Background))
        .expect("background object");
    assert!(background.underlay);
    assert_eq!(background.color, Some(color(0.2, 0.7, 0.9)));
    let watermark = page
        .elements
        .iter()
        .find(|element| {
            element.decoration_kind == Some(PdfDocumentDecorationKind::Watermark)
                && !element.underlay
        })
        .expect("watermark object");
    assert!((watermark.opacity - 0.4).abs() < 0.001);

    let raster = render_page(&saved, 0, 1.0).expect("render");
    let corner = &raster.pixels[(5 * raster.width as usize + 5) * 4..][..3];
    assert!(
        corner[2] > corner[0],
        "background did not render behind the page: {corner:?}"
    );
}

#[test]
fn running_text_page_numbers_and_bates_labels_expand_per_page() {
    let original = fixture("titan-sample.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    document
        .add_pdf_headers_and_footers(PdfHeaderFooterOptions {
            page_indices: vec![0, 1],
            header: PdfHeaderFooterRow {
                left: Some("Titan".to_string()),
                center: Some("Page {page} of {pages}".to_string()),
                right: None,
            },
            footer: PdfHeaderFooterRow {
                left: None,
                center: None,
                right: Some("Internal".to_string()),
            },
            font_name: None,
            font_size: 10.0,
            color: color(0.1, 0.2, 0.3),
            opacity: 0.8,
            margin: 18.0,
        })
        .expect("running text");
    document
        .add_pdf_page_numbers(PdfPageNumberOptions {
            page_indices: vec![0, 1, 2],
            start_number: 7,
            prefix: "p. ".to_string(),
            suffix: String::new(),
            zero_pad: 0,
            position: PdfPageTextPosition::BottomCenter,
            font_name: None,
            font_size: 9.0,
            color: color(0.0, 0.0, 0.0),
            opacity: 1.0,
            margin: 12.0,
        })
        .expect("page numbers");
    document
        .add_pdf_page_numbers(PdfPageNumberOptions {
            page_indices: vec![1, 2],
            start_number: 42,
            prefix: "CASE-".to_string(),
            suffix: "-A".to_string(),
            zero_pad: 6,
            position: PdfPageTextPosition::TopRight,
            font_name: None,
            font_size: 8.0,
            color: color(0.4, 0.0, 0.0),
            opacity: 1.0,
            margin: 12.0,
        })
        .expect("Bates numbers");
    assert!(document
        .pdf_canvas_page(0)
        .unwrap()
        .text()
        .contains("Page 1 of 3"));
    assert!(document
        .pdf_canvas_page(1)
        .unwrap()
        .text()
        .contains("Page 2 of 3"));
    assert!(document.pdf_canvas_page(0).unwrap().text().contains("p. 7"));
    assert!(document.pdf_canvas_page(2).unwrap().text().contains("p. 9"));
    assert!(document
        .pdf_canvas_page(1)
        .unwrap()
        .text()
        .contains("CASE-000042-A"));
    assert!(document
        .pdf_canvas_page(2)
        .unwrap()
        .text()
        .contains("CASE-000043-A"));

    let saved = document.encode().expect("save");
    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    let kinds: Vec<_> = reopened
        .pdf_canvas_pages()
        .unwrap()
        .iter()
        .flat_map(|page| &page.elements)
        .filter_map(|element| element.decoration_kind)
        .collect();
    assert_eq!(
        kinds
            .iter()
            .filter(|kind| **kind == PdfDocumentDecorationKind::Header)
            .count(),
        4
    );
    assert_eq!(
        kinds
            .iter()
            .filter(|kind| **kind == PdfDocumentDecorationKind::Footer)
            .count(),
        2
    );
    assert_eq!(
        kinds
            .iter()
            .filter(|kind| **kind == PdfDocumentDecorationKind::PageNumber)
            .count(),
        3
    );
    assert_eq!(
        kinds
            .iter()
            .filter(|kind| **kind == PdfDocumentDecorationKind::BatesNumber)
            .count(),
        2
    );
}

#[test]
fn backgrounds_replace_clear_and_refuse_without_partial_state() {
    let original = fixture("titan-sample.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    document
        .set_pdf_page_background_image(vec![0, 1], png_1x1(), 0.6)
        .expect("two backgrounds");
    document
        .set_pdf_page_background_color(vec![0, 1], color(1.0, 0.9, 0.2))
        .expect("replace backgrounds");
    for page in [0, 1] {
        let backgrounds: Vec<_> = document
            .pdf_canvas_page(page)
            .unwrap()
            .elements
            .iter()
            .filter(|element| {
                element.decoration_kind == Some(PdfDocumentDecorationKind::Background)
            })
            .collect();
        assert_eq!(backgrounds.len(), 1);
        assert_eq!(backgrounds[0].color, Some(color(1.0, 0.9, 0.2)));
    }
    document
        .clear_pdf_page_background(vec![0, 1])
        .expect("clear backgrounds");
    assert!(document
        .pdf_canvas_pages()
        .unwrap()
        .iter()
        .take(2)
        .all(|page| page.elements.iter().all(|element| {
            element.decoration_kind != Some(PdfDocumentDecorationKind::Background)
        })));

    let mut protected =
        Document::open(&fixture("titan-pieceinfo.pdf"), FormatId::Pdf).expect("open protected");
    let revision = protected.stats().revision;
    let error = protected
        .set_pdf_page_background_color(vec![0], color(0.1, 0.1, 0.1))
        .expect_err("PieceInfo blocks a content underlay");
    assert!(error.to_string().contains("PieceInfo"));
    assert_eq!(protected.stats().revision, revision);
    assert!(protected
        .pdf_canvas_page(0)
        .unwrap()
        .elements
        .iter()
        .all(|element| element.decoration_kind.is_none()));
}
