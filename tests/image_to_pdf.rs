//! Raster-image conversion produces real image-only PDF pages, not fake text
//! pages with pictures pasted over a placeholder paragraph.

use std::io::Write;

use one_pdf::codec::pdf::canvas::{PdfCanvas, PdfCanvasElementKind};
use one_pdf::codec::pdf::image_document::{images_to_pdf, PdfImageDocumentOptions};
use one_pdf::codec::pdf::raster::render_page;

fn png(width: u32, height: u32, rgb: [u8; 3]) -> Vec<u8> {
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
    let mut row = vec![0u8];
    for _ in 0..width {
        row.extend_from_slice(&rgb);
    }
    let mut raw = Vec::with_capacity(row.len() * height as usize);
    for _ in 0..height {
        raw.extend_from_slice(&row);
    }
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(&raw).unwrap();
    let compressed = encoder.finish().unwrap();
    let mut header = width.to_be_bytes().to_vec();
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, 2, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    out.extend(chunk(b"IHDR", &header));
    out.extend(chunk(b"IDAT", &compressed));
    out.extend(chunk(b"IEND", b""));
    out
}

fn natural() -> PdfImageDocumentOptions {
    PdfImageDocumentOptions {
        dpi: 72.0,
        margin: 12.0,
        page_width: None,
        page_height: None,
    }
}

#[test]
fn multiple_images_become_independent_image_only_pages() {
    let result = images_to_pdf(
        vec![png(100, 50, [220, 10, 20]), png(40, 80, [10, 30, 220])],
        natural(),
    )
    .expect("convert images");
    assert_eq!(result.page_count, 2);
    let canvas = PdfCanvas::from_bytes(&result.bytes).expect("reopen");
    assert_eq!(canvas.pages().len(), 2);
    assert_eq!(
        (canvas.pages()[0].width, canvas.pages()[0].height),
        (124.0, 74.0)
    );
    assert_eq!(
        (canvas.pages()[1].width, canvas.pages()[1].height),
        (64.0, 104.0)
    );
    for page in canvas.pages() {
        assert!(
            page.needs_ocr,
            "an image-only page gained a fake text layer"
        );
        assert_eq!(page.text(), "");
        assert_eq!(
            page.elements
                .iter()
                .filter(|element| element.kind == PdfCanvasElementKind::Image)
                .count(),
            1
        );
    }
    render_page(&result.bytes, 0, 1.0).expect("outside renderer opens page 1");
    render_page(&result.bytes, 1, 1.0).expect("outside renderer opens page 2");
}

#[test]
fn a_fixed_page_contains_and_centres_each_image() {
    let result = images_to_pdf(
        vec![png(200, 100, [40, 180, 60])],
        PdfImageDocumentOptions {
            dpi: 100.0,
            margin: 20.0,
            page_width: Some(300.0),
            page_height: Some(300.0),
        },
    )
    .expect("fixed page");
    let canvas = PdfCanvas::from_bytes(&result.bytes).expect("reopen");
    let image = canvas.pages()[0]
        .elements
        .iter()
        .find(|element| element.kind == PdfCanvasElementKind::Image)
        .expect("image");
    assert!((image.bounds.left - 20.0).abs() < 0.001);
    assert!((image.bounds.width - 260.0).abs() < 0.001);
    assert!((image.bounds.top - 85.0).abs() < 0.001);
    assert!((image.bounds.height - 130.0).abs() < 0.001);
}

#[test]
fn every_input_is_validated_before_conversion() {
    let error = images_to_pdf(
        vec![png(2, 2, [0, 0, 0]), b"not an image".to_vec()],
        natural(),
    )
    .expect_err("bad second input");
    assert!(error.to_string().contains("JPEG or non-interlaced PNG"));

    let error = images_to_pdf(
        vec![png(2, 2, [0, 0, 0])],
        PdfImageDocumentOptions {
            dpi: 72.0,
            margin: 60.0,
            page_width: Some(100.0),
            page_height: Some(100.0),
        },
    )
    .expect_err("margin consumes page");
    assert!(error.to_string().contains("no drawable area"));
}
