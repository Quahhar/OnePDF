//! Explicit PDF optimisation is the one save path allowed to rewrite a file.
//!
//! These tests therefore prove more than a smaller byte count: the rebuilt
//! object graph must reopen in Titan, render in the independent renderer, keep
//! encryption, and stop before invalidating a signature unless the caller has
//! made that choice explicitly.

use image::codecs::jpeg::JpegEncoder;
use image::{ExtendedColorType, ImageEncoder};
use one_pdf::codec::pdf::canvas::PdfCanvasBounds;
use one_pdf::codec::pdf::document::PdfDocument;
use one_pdf::codec::pdf::embed::EmbeddedFont;
use one_pdf::codec::pdf::object::Object;
use one_pdf::codec::pdf::optimize::{optimize_pdf, repair_pdf, PdfOptimizeOptions};
use one_pdf::codec::pdf::read_pdf;
use one_pdf::codec::pdf::raster::render_page;
use one_pdf::codec::pdf::writer::{write_text_pdf, write_text_pdf_with};
use one_pdf::codec::FormatId;
use one_pdf::core::document::Document;

fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|error| panic!("missing fixture {path}: {error}"))
}

fn options() -> PdfOptimizeOptions {
    PdfOptimizeOptions {
        max_image_dimension: None,
        jpeg_quality: 75,
        subset_fonts: true,
        deduplicate_objects: true,
        drop_orphans: true,
        allow_signature_invalidation: false,
    }
}

fn jpeg(width: u32, height: u32) -> Vec<u8> {
    let mut pixels = Vec::with_capacity(width as usize * height as usize * 3);
    for y in 0..height {
        for x in 0..width {
            // Enough high-frequency detail that reducing dimensions is a real
            // size win, while remaining deterministic across platforms.
            pixels.extend_from_slice(&[
                ((x * 17 + y * 3) & 0xff) as u8,
                ((x * 5 + y * 29) & 0xff) as u8,
                ((x * 11 + y * 7) & 0xff) as u8,
            ]);
        }
    }
    let mut encoded = Vec::new();
    JpegEncoder::new_with_quality(&mut encoded, 94)
        .write_image(&pixels, width, height, ExtendedColorType::Rgb8)
        .expect("encode fixture JPEG");
    encoded
}

fn append_latin_text(bytes: &[u8], label: &str) -> Vec<u8> {
    let mut document = Document::open(bytes, FormatId::Pdf).expect("open revision");
    document
        .add_pdf_canvas_text(
            0,
            PdfCanvasBounds {
                left: 72.0,
                top: 200.0,
                width: 240.0,
                height: 24.0,
            },
            label.to_string(),
            None,
            12.0,
            0.0,
            None,
        )
        .expect("append text");
    document.encode().expect("save revision")
}

fn largest_image_dimensions(bytes: &[u8]) -> (u32, u32) {
    PdfDocument::parse(bytes)
        .expect("parse image dimensions")
        .objects()
        .filter_map(|(_, object)| object.as_stream())
        .filter(|stream| stream.dict.get("Subtype").and_then(Object::as_name) == Some("Image"))
        .filter_map(|stream| {
            let width = stream
                .dict
                .get("Width")
                .and_then(Object::as_i64)
                .and_then(|value| u32::try_from(value).ok())?;
            let height = stream
                .dict
                .get("Height")
                .and_then(Object::as_i64)
                .and_then(|value| u32::try_from(value).ok())?;
            Some((width, height))
        })
        .max_by_key(|(width, height)| *width as u64 * *height as u64)
        .expect("image XObject")
}

#[test]
fn an_incremental_file_is_compacted_and_still_opens_and_renders() {
    let original = fixture("titan-sample.pdf");
    let first = append_latin_text(&original, "First optimization revision");
    let incremental = append_latin_text(&first, "Second optimization revision");
    assert!(incremental.starts_with(&first));

    let result = optimize_pdf(&incremental, "", options()).expect("optimize");
    assert!(result.report.rewritten, "candidate was not a size win");
    assert!(result.bytes.len() < incremental.len());
    assert!(!result.bytes.starts_with(&original));
    let reopened = Document::open(&result.bytes, FormatId::Pdf).expect("reopen optimized PDF");
    assert!(reopened.text().contains("First optimization revision"));
    assert!(reopened.text().contains("Second optimization revision"));
    let raster = render_page(&result.bytes, 0, 0.5).expect("render optimized PDF");
    assert!(raster.pixels.chunks(4).any(|pixel| pixel[0] < 220));
}

#[test]
fn a_large_image_is_downsampled_without_changing_its_page_footprint() {
    let original = write_text_pdf("Image optimization").expect("source PDF");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    document
        .add_pdf_canvas_image(
            0,
            PdfCanvasBounds {
                left: 100.0,
                top: 100.0,
                width: 256.0,
                height: 180.0,
            },
            jpeg(384, 256),
            0.0,
        )
        .expect("add image");
    let incremental = document.encode().expect("save");
    let before = Document::open(&incremental, FormatId::Pdf)
        .expect("reopen before")
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .find(|element| element.kind == one_pdf::codec::pdf::canvas::PdfCanvasElementKind::Image)
        .expect("image")
        .bounds;

    let mut optimize = options();
    optimize.max_image_dimension = Some(48);
    let result = optimize_pdf(&incremental, "", optimize).expect("downsample");
    assert!(result.report.rewritten);
    assert_eq!(result.report.images_downsampled, 1);
    assert!(result.report.image_bytes_saved > 0);
    let after = Document::open(&result.bytes, FormatId::Pdf)
        .expect("reopen after")
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .find(|element| element.kind == one_pdf::codec::pdf::canvas::PdfCanvasElementKind::Image)
        .expect("image")
        .bounds;
    assert_eq!(after, before);
    let (pixel_width, pixel_height) = largest_image_dimensions(&result.bytes);
    assert!(pixel_width <= 48, "optimized width is {pixel_width}");
    assert!(pixel_height <= 48, "optimized height is {pixel_height}");
    render_page(&result.bytes, 0, 0.5).expect("render downsampled image");
}

#[test]
fn a_unicode_font_is_subset_without_losing_its_cid_mapping() {
    let font = EmbeddedFont::parse(fixture("titan-unicode.ttf")).expect("fixture font");
    let original = write_text_pdf_with("A\u{4e2d}", Some(&font)).expect("Unicode PDF");
    let incremental = append_latin_text(&original, "A later revision");
    let result = optimize_pdf(&incremental, "", options()).expect("subset font");
    assert!(result.report.rewritten);
    assert_eq!(result.report.fonts_subset, 1);
    assert!(result.report.font_bytes_saved > 0);
    let reopened = Document::open(&result.bytes, FormatId::Pdf).expect("reopen subset font");
    assert!(reopened.text().contains("A\u{4e2d}"), "{}", reopened.text());
    render_page(&result.bytes, 0, 1.0).expect("render subset font");
}

#[test]
fn a_full_rewrite_keeps_real_user_password_encryption() {
    let original = fixture("titan-encrypted-userpw.pdf");
    let mut document =
        Document::open_with_password(&original, FormatId::Pdf, Some("opensesame")).expect("open");
    let text = document.text();
    let at = text.find("password").expect("fixture word");
    document
        .replace(at, at + "password".len(), "protected secret")
        .expect("edit");
    let incremental = document.encode().expect("save encrypted revision");

    let result = optimize_pdf(&incremental, "opensesame", options()).expect("optimize encrypted");
    assert!(result.report.rewritten);
    assert!(Document::open(&result.bytes, FormatId::Pdf).is_err());
    assert!(
        Document::open_with_password(&result.bytes, FormatId::Pdf, Some("wrong password")).is_err()
    );
    let reopened = Document::open_with_password(&result.bytes, FormatId::Pdf, Some("opensesame"))
        .expect("correct password reopens");
    assert!(
        reopened.text().contains("protected secret"),
        "optimized protected text was {:?}",
        reopened.text()
    );
}

#[test]
fn signatures_require_explicit_invalidation_and_orphans_are_then_removed() {
    let signed = signed_pdf_with_large_orphan();
    let error = optimize_pdf(&signed, "", options()).expect_err("signature must stop rewrite");
    assert!(error
        .to_string()
        .contains("invalidate 1 cryptographic signature"));

    let mut confirmed = options();
    confirmed.allow_signature_invalidation = true;
    let result = optimize_pdf(&signed, "", confirmed).expect("confirmed rewrite");
    assert!(result.report.rewritten);
    assert_eq!(result.report.signatures_invalidated, 1);
    assert!(result.report.orphan_objects_dropped >= 1);
    assert!(result.bytes.len() + 8_000 < signed.len());
    Document::open(&result.bytes, FormatId::Pdf).expect("rewritten signed PDF still opens");
}

fn signed_pdf_with_large_orphan() -> Vec<u8> {
    let objects = [
        b"<< /Type /Catalog /Pages 2 0 R /Perms << /DocMDP 5 0 R >> >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 200] /Resources << >> /Contents 4 0 R >>".to_vec(),
        b"<< /Length 0 >>\nstream\n\nendstream".to_vec(),
        b"<< /Type /Sig /Filter /Adobe.PPKLite /SubFilter /adbe.pkcs7.detached /ByteRange [0 0 0 0] /Contents <00> >>".to_vec(),
        format!("<< /Length 10000 >>\nstream\n{}\nendstream", "x".repeat(10_000)).into_bytes(),
    ];
    let mut out = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = vec![0usize];
    for (index, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
        out.extend_from_slice(object);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n", offsets.len()).as_bytes());
    out.extend_from_slice(b"0000000000 65535 f \n");
    for offset in offsets.into_iter().skip(1) {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size 7 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes(),
    );
    out
}

#[test]
fn a_damaged_file_is_repaired_whole_and_a_sound_one_is_left_alone() {
    let damaged = fixture("titan-damaged.pdf");
    let before = read_pdf(&damaged).expect("read the damaged file");
    assert!(before.recovered, "the fixture is no longer damaged");

    let repaired = repair_pdf(&damaged, "")
        .expect("repair")
        .expect("a damaged file needs repair");
    let after = read_pdf(&repaired).expect("read the repaired file");
    assert!(!after.recovered, "the repaired file still needs recovery");
    assert_eq!(after.pages.len(), before.pages.len());
    for (repaired, damaged) in after.pages.iter().zip(&before.pages) {
        assert_eq!(repaired.text, damaged.text, "the repair changed what a page says");
    }

    assert!(repair_pdf(&fixture("titan-sample.pdf"), "")
        .expect("check")
        .is_none());
}
