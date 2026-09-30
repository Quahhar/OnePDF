//! A photo with an orientation tag is drawn the right way up.
//!
//! # Why this needs a renderer
//!
//! A phone writes the sensor's own pixels and a tag saying which way round the
//! camera was held. Re-encoding the pixels to match would throw away JPEG
//! quality for nothing, so the engine carries the tag to the placement and
//! draws the picture through a matrix.
//!
//! That means nothing about the *stored* image changes, and a test that read
//! the image back would see exactly what it saw before, tag and all, whether
//! or not the matrix was applied. The only way to tell is to look at the page:
//! put a picture down whose two halves are different colours, and see which
//! half landed on the left.

use one_pdf::codec::pdf::canvas::PdfCanvasBounds;
use one_pdf::codec::pdf::raster::render_page;
use one_pdf::codec::FormatId;
use one_pdf::core::document::Document;

/// A 2×1 PNG, red on the left, blue on the right, carrying `orientation`.
///
/// Two pixels of different colours is the smallest picture whose orientation
/// can be seen at all: one pixel looks the same whichever way it is turned.
fn png_2x1(orientation: Option<u16>) -> Vec<u8> {
    use std::io::Write;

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

    // 2×1, 8 bits per channel, colour type 2 (truecolour).
    let mut ihdr = 2u32.to_be_bytes().to_vec();
    ihdr.extend_from_slice(&1u32.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);

    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    // Filter byte 0, then red, then blue.
    encoder
        .write_all(&[0x00, 0xff, 0x00, 0x00, 0x00, 0x00, 0xff])
        .unwrap();
    let idat = encoder.finish().unwrap();

    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    out.extend_from_slice(&chunk(b"IHDR", &ihdr));
    if let Some(orientation) = orientation {
        out.extend_from_slice(&chunk(b"eXIf", &exif(orientation)));
    }
    out.extend_from_slice(&chunk(b"IDAT", &idat));
    out.extend_from_slice(&chunk(b"IEND", b""));
    out
}

/// A little-endian TIFF header with one IFD entry: orientation.
fn exif(orientation: u16) -> Vec<u8> {
    let mut out = b"II\x2a\x00".to_vec();
    out.extend_from_slice(&8u32.to_le_bytes()); // the IFD starts at byte 8
    out.extend_from_slice(&1u16.to_le_bytes()); // one entry
    out.extend_from_slice(&0x0112u16.to_le_bytes()); // tag: Orientation
    out.extend_from_slice(&3u16.to_le_bytes()); // type: SHORT
    out.extend_from_slice(&1u32.to_le_bytes()); // count
    out.extend_from_slice(&orientation.to_le_bytes());
    out.extend_from_slice(&[0, 0]); // the value field is four bytes wide
    out.extend_from_slice(&0u32.to_le_bytes()); // no next IFD
    out
}

/// A page with the picture placed across the middle of it, rendered.
fn drawn(orientation: Option<u16>) -> one_pdf::codec::pdf::raster::RenderedPage {
    let mut document = Document::blank(FormatId::Pdf).expect("blank");
    document
        .add_pdf_canvas_image(
            0,
            PdfCanvasBounds {
                left: 100.0,
                top: 300.0,
                width: 200.0,
                height: 100.0,
            },
            png_2x1(orientation),
            0.0,
        )
        .expect("add the picture");
    let bytes = document.encode().expect("encode");
    render_page(&bytes, 0, 1.0).expect("render")
}

fn pixel(page: &one_pdf::codec::pdf::raster::RenderedPage, x: u32, y: u32) -> (u8, u8, u8) {
    let index = ((y * page.width + x) * 4) as usize;
    (
        page.pixels[index],
        page.pixels[index + 1],
        page.pixels[index + 2],
    )
}

/// Which colour is on the left half of the placed picture, as `"red"` or
/// `"blue"`, sampled well inside it.
fn left_half(page: &one_pdf::codec::pdf::raster::RenderedPage) -> &'static str {
    let (red, _, blue) = pixel(page, 150, 350);
    if red > 180 && blue < 80 {
        "red"
    } else if blue > 180 && red < 80 {
        "blue"
    } else {
        "neither"
    }
}

#[test]
fn an_untagged_picture_is_drawn_as_it_is_stored() {
    // The control. Red is the first pixel in the file, so red is on the left.
    // Without this the test below could pass for the wrong reason.
    assert_eq!(left_half(&drawn(None)), "red");
    assert_eq!(
        left_half(&drawn(Some(1))),
        "red",
        "orientation 1 is upright"
    );
}

#[test]
fn a_picture_tagged_upside_down_is_turned_the_right_way_up() {
    // Orientation 3 is a half turn, so the picture's right-hand pixel: blue:
    // ends up on the left. Before the tag was applied at placement this drew
    // red on the left: the tag was read, stored, and then ignored.
    assert_eq!(left_half(&drawn(Some(3))), "blue");
}

#[test]
fn a_picture_tagged_mirrored_is_flipped() {
    // Orientation 2 mirrors across the vertical axis, which for a picture that
    // is only one pixel tall is the same visible result as a half turn, and a
    // different matrix, so it is worth its own case.
    assert_eq!(left_half(&drawn(Some(2))), "blue");
}

#[test]
fn every_orientation_the_standard_defines_is_accepted() {
    // Eight is the whole set. A picture tagged with any of them must still
    // reach the page: a tag the engine did not expect must not lose the
    // photograph.
    for orientation in 1..=8u16 {
        let page = drawn(Some(orientation));
        assert_ne!(
            left_half(&page),
            "neither",
            "orientation {orientation} put nothing on the page"
        );
    }
}

#[test]
fn a_page_built_from_a_photo_is_the_shape_the_photo_looks() {
    // A phone photograph taken in portrait is *stored* landscape: the sensor
    // is always the same way round, with a tag saying to turn it. Building a
    // page from the stored shape gives a landscape page with a portrait
    // photograph rotated into it, which is the shape of nothing anybody has.
    use one_pdf::codec::pdf::image_document::{images_to_pdf, PdfImageDocumentOptions};

    // A natural-size page: no fixed width or height, so each page is made from
    // its picture's own shape, which is the case this is about.
    let options = PdfImageDocumentOptions {
        dpi: 72.0,
        margin: 0.0,
        page_width: None,
        page_height: None,
    };
    let untagged = images_to_pdf(vec![png_2x1(None)], options).expect("build");
    let sideways = images_to_pdf(vec![png_2x1(Some(6))], options).expect("build");

    let wide = render_page(&untagged.bytes, 0, 1.0).expect("render");
    let tall = render_page(&sideways.bytes, 0, 1.0).expect("render");

    assert!(
        wide.width > wide.height,
        "a 2x1 picture with no tag makes a wide page ({}x{})",
        wide.width,
        wide.height
    );
    assert!(
        tall.height > tall.width,
        "the same picture tagged as turned makes a tall page ({}x{})",
        tall.width,
        tall.height
    );
}
