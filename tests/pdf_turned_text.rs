//! Text set at an angle: labels turned up the side of a chart, a form's note
//! running up its margin, a stamp set at a slant.
//!
//! Such text was refused ("rotated text is not laid out in lines across the
//! page"): every run was a block of its own that could not be rewritten. It is
//! read the way level text is, in its own frame: lines along the direction it
//! runs, paragraphs down from it; rewritten in that frame; and set back on the
//! page at its angle.

use one_pdf::codec::pdf::blocks::PdfTextBlock;
use one_pdf::codec::pdf::raster::render_page;
use one_pdf::codec::FormatId;
use one_pdf::core::document::Document;

/// A 300 by 300 point page drawing `content` with the standard sans as `/F1`.
fn page_drawing(content: &str) -> Vec<u8> {
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 300 300] >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>"
            .to_string(),
        format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_string(),
    ];
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (index, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", index + 1).as_bytes());
    }
    let start = out.len();
    out.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for offset in offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    out
}

fn block_reading<'a>(blocks: &'a [PdfTextBlock], text: &str) -> &'a PdfTextBlock {
    blocks
        .iter()
        .find(|block| block.text == text)
        .unwrap_or_else(|| panic!("no block reads {text:?}: {blocks:#?}"))
}

/// Where a block's first line starts on the page: the left end of its first
/// baseline in the block's own frame, turned onto the page.
fn start_of(block: &PdfTextBlock) -> (f64, f64) {
    let frame = block.frame;
    let (cx, cy) = (
        frame.left + frame.width / 2.0,
        frame.top + frame.height / 2.0,
    );
    let (x, y) = (frame.left, block.lines[0].baseline);
    let (sin, cos) = block.rotation_degrees.to_radians().sin_cos();
    (
        cx + (x - cx) * cos - (y - cy) * sin,
        cy + (x - cx) * sin + (y - cy) * cos,
    )
}

/// The same angle, whichever way round it is written.
fn same_angle(a: f64, b: f64) -> bool {
    let difference = (a - b).rem_euclid(360.0);
    !(0.5..=359.5).contains(&difference)
}

#[test]
fn text_set_sideways_is_a_paragraph_that_can_be_retyped() {
    // Up the page, as a chart's axis label or a form's margin note runs.
    let pdf = page_drawing("BT /F1 12 Tf 0 1 -1 0 100 60 Tm (Weight 400 Regular) Tj ET");
    let mut document = Document::open(&pdf, FormatId::Pdf).expect("open");
    let blocks = document.pdf_text_blocks(0).expect("blocks");
    let block = block_reading(&blocks, "Weight 400 Regular").clone();
    assert!(block.refusal.is_none(), "{:?}", block.refusal);
    assert!(
        same_angle(block.rotation_degrees, 270.0),
        "running up the page is a quarter turn back: {}",
        block.rotation_degrees
    );
    // Its own frame is as long as the text and as tall as a line: the level
    // box, not the tall one the page sees.
    assert!(
        block.frame.width > block.frame.height * 3.0,
        "frame {:?}",
        block.frame
    );
    assert!(
        block.bounds.height > block.bounds.width * 3.0,
        "bounds {:?}",
        block.bounds
    );
    let (x, y) = start_of(&block);
    assert!(
        (x - 100.0).abs() < 1.0 && (y - 240.0).abs() < 1.0,
        "starts where the page set it, at (100, 240) from the top left: ({x}, {y})"
    );

    document
        .replace_pdf_text_block(block.element_ids.clone(), "Weight 700 Bold".to_string())
        .expect("retype sideways text");
    let blocks = document.pdf_text_blocks(0).expect("blocks");
    let retyped = block_reading(&blocks, "Weight 700 Bold").clone();
    assert!(same_angle(retyped.rotation_degrees, 270.0));
    let (x, y) = start_of(&retyped);
    assert!(
        (x - 100.0).abs() < 1.0 && (y - 240.0).abs() < 1.0,
        "the new text starts where the old did: ({x}, {y})"
    );
    assert!(retyped.refusal.is_none(), "{:?}", retyped.refusal);

    // Saved, it is drawn up the page: its ink stands taller than it is wide.
    let saved = document.encode().expect("save");
    let drawn = render_page(&saved, 0, 2.0).expect("render");
    let (columns, rows) = (drawn.width as usize, drawn.height as usize);
    let mut ink = (usize::MAX, usize::MAX, 0usize, 0usize);
    for y in 0..rows {
        for x in 0..columns {
            let at = (y * columns + x) * 4;
            let pixel = &drawn.pixels[at..at + 4];
            if pixel[3] > 128
                && u32::from(pixel[0]) + u32::from(pixel[1]) + u32::from(pixel[2]) < 300
            {
                ink = (ink.0.min(x), ink.1.min(y), ink.2.max(x), ink.3.max(y));
            }
        }
    }
    let (width, height) = (ink.2.saturating_sub(ink.0), ink.3.saturating_sub(ink.1));
    assert!(height > width * 3, "ink {width} wide and {height} tall");

    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    let blocks = reopened.pdf_text_blocks(0).expect("blocks");
    let again = block_reading(&blocks, "Weight 700 Bold");
    assert!(same_angle(again.rotation_degrees, 270.0));
    assert!(again.refusal.is_none(), "{:?}", again.refusal);
    let (x, y) = start_of(again);
    assert!(
        (x - 100.0).abs() < 1.0 && (y - 240.0).abs() < 1.0,
        "and there after a save: ({x}, {y})"
    );
}

#[test]
fn lines_set_sideways_are_one_paragraph() {
    // Down the page, two lines: the second sits "below" the first in the
    // text's own frame, which on the page is to its left.
    let pdf = page_drawing(
        "BT /F1 10 Tf 0 -1 1 0 200 250 Tm (The grantor signs here and) Tj \
         0 -1 1 0 188 250 Tm (the witness below them.) Tj ET",
    );
    let mut document = Document::open(&pdf, FormatId::Pdf).expect("open");
    let blocks = document.pdf_text_blocks(0).expect("blocks");
    let block = block_reading(
        &blocks,
        "The grantor signs here and the witness below them.",
    )
    .clone();
    assert!(
        same_angle(block.rotation_degrees, 90.0),
        "{}",
        block.rotation_degrees
    );
    assert_eq!(block.lines.len(), 2);
    assert!(block.refusal.is_none(), "{:?}", block.refusal);

    document
        .replace_pdf_text_block(
            block.element_ids.clone(),
            "The grantor signs here and the witness signs below them.".to_string(),
        )
        .expect("rewrite a sideways paragraph");
    let blocks = document.pdf_text_blocks(0).expect("blocks");
    let rewritten = block_reading(
        &blocks,
        "The grantor signs here and the witness signs below them.",
    );
    assert!(same_angle(rewritten.rotation_degrees, 90.0));
    // Re-wrapped in its own frame: no line is longer than the frame is wide.
    for line in &rewritten.lines {
        assert!(
            line.bounds.width <= rewritten.frame.width + 0.5,
            "{:?} in {:?}",
            line.bounds,
            rewritten.frame
        );
    }
    let saved = document.encode().expect("save");
    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    let blocks = reopened.pdf_text_blocks(0).expect("blocks");
    block_reading(
        &blocks,
        "The grantor signs here and the witness signs below them.",
    );
}

#[test]
fn text_at_any_angle_is_edited_at_that_angle() {
    // Thirty degrees up from level: a stamp or a seal's wording.
    let pdf = page_drawing(
        "BT /F1 14 Tf 0.8660254 0.5 -0.5 0.8660254 60 80 Tm (Approved for release) Tj ET",
    );
    let mut document = Document::open(&pdf, FormatId::Pdf).expect("open");
    let blocks = document.pdf_text_blocks(0).expect("blocks");
    let block = block_reading(&blocks, "Approved for release").clone();
    assert!(
        same_angle(block.rotation_degrees, 330.0),
        "{}",
        block.rotation_degrees
    );
    assert!(block.refusal.is_none(), "{:?}", block.refusal);
    let before = start_of(&block);

    document
        .replace_pdf_text_block(block.element_ids.clone(), "Approved".to_string())
        .expect("retype slanted text");
    let saved = document.encode().expect("save");
    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    let blocks = reopened.pdf_text_blocks(0).expect("blocks");
    let retyped = block_reading(&blocks, "Approved");
    assert!(
        same_angle(retyped.rotation_degrees, 330.0),
        "{}",
        retyped.rotation_degrees
    );
    let after = start_of(retyped);
    assert!(
        (after.0 - before.0).abs() < 1.0 && (after.1 - before.1).abs() < 1.0,
        "starts where it did: {before:?} then {after:?}"
    );
}

#[test]
fn level_text_beside_turned_text_is_read_as_before() {
    // A level heading and a turned label on one page are two paragraphs, and
    // the level one is untouched by the other being read in its own frame.
    let pdf = page_drawing(
        "BT /F1 16 Tf 1 0 0 1 40 260 Tm (Brand colours) Tj ET \
         BT /F1 9 Tf 0 1 -1 0 30 40 Tm (CMYK 48 55 0 0) Tj ET",
    );
    let document = Document::open(&pdf, FormatId::Pdf).expect("open");
    let blocks = document.pdf_text_blocks(0).expect("blocks");
    let level = block_reading(&blocks, "Brand colours");
    assert!(same_angle(level.rotation_degrees, 0.0));
    assert_eq!(level.frame, level.bounds);
    let turned = block_reading(&blocks, "CMYK 48 55 0 0");
    assert!(same_angle(turned.rotation_degrees, 270.0));
}
