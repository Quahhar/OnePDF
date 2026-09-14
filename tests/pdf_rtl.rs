//! Right-to-left text: drawn right to left, read back in the order it was typed.
//!
//! Hebrew and Arabic are typed in logical order — the first letter first — and
//! read from right to left. A retyped line has to put its first letter at the
//! right, and a reader of the saved file has to get the letters back in the
//! order they were typed, not the order they sit on the page.
//!
//! The Hebrew fixture draws alef as a tall box and bet as a short one, so the
//! rendered page shows the order the letters were drawn in.

use one_pdf::codec::FormatId;
use one_pdf::core::document::Document;

const ALEF: char = '\u{05D0}';
const BET: char = '\u{05D1}';

fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|error| panic!("missing fixture {path}: {error}"))
}

/// A one-page PDF drawing one line of Helvetica.
fn one_line_pdf(line: &str) -> Vec<u8> {
    let content = format!("BT /F1 12 Tf 72 700 Td ({line}) Tj ET");
    let bodies = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 300 792] >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>"
            .to_string(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_string(),
        format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len() + 1
        ),
    ];
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (index, body) in bodies.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", index + 1).as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", bodies.len() + 1).as_bytes(),
    );
    for offset in offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            bodies.len() + 1
        )
        .as_bytes(),
    );
    out
}

/// The height in pixels of each separate patch of ink on the page, left to
/// right. A patch is a run of columns that all hold ink.
fn ink_patches(pdf: &[u8]) -> Vec<usize> {
    let page = one_pdf::codec::pdf::raster::render_page(pdf, 0, 4.0)
        .unwrap_or_else(|error| panic!("the page does not render: {error}"));
    let (width, height) = (page.width as usize, page.height as usize);
    let dark = |x: usize, y: usize| page.pixels[(y * width + x) * 4] < 128;
    let mut patches = Vec::new();
    let mut current: Option<(usize, usize)> = None;
    for x in 0..width {
        let rows: Vec<usize> = (0..height).filter(|&y| dark(x, y)).collect();
        match (rows.first(), rows.last(), current.as_mut()) {
            (Some(&top), Some(&bottom), Some((low, high))) => {
                *low = (*low).min(top);
                *high = (*high).max(bottom);
            }
            (Some(&top), Some(&bottom), None) => current = Some((top, bottom)),
            (None, _, _) => {
                if let Some((low, high)) = current.take() {
                    patches.push(high - low + 1);
                }
            }
            _ => {}
        }
    }
    if let Some((low, high)) = current {
        patches.push(high - low + 1);
    }
    patches
}

/// A line retyped as `text` in the Hebrew fixture, saved.
fn retyped(text: &str) -> (Vec<u8>, Document) {
    let mut document = Document::open(&one_line_pdf("Total 500"), FormatId::Pdf).expect("open");
    document
        .register_pdf_font(fixture("titan-hebrew.ttf"))
        .expect("register");
    let block = document.pdf_text_blocks(0).expect("blocks").remove(0);
    document
        .replace_pdf_text_block(block.element_ids, text.to_string())
        .expect("the Hebrew face draws it");
    let saved = document.encode().expect("save");
    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    (saved, reopened)
}

#[test]
fn hebrew_is_drawn_from_right_to_left() {
    // Typed alef, bet, bet. Read from the right, the page has to show alef
    // first: short, short, tall from the left.
    let text: String = [ALEF, BET, BET].iter().collect();
    let (saved, _) = retyped(&text);
    let patches = ink_patches(&saved);
    assert_eq!(
        patches.len(),
        3,
        "expected three letters, found {patches:?}"
    );
    assert!(
        patches[0] < patches[2] && patches[1] < patches[2],
        "the letters were drawn left to right: heights {patches:?}"
    );
}

#[test]
fn hebrew_reads_back_in_the_order_it_was_typed() {
    let text: String = [ALEF, BET, BET].iter().collect();
    let (_, reopened) = retyped(&text);
    let blocks = reopened.pdf_text_blocks(0).expect("blocks");
    let read: Vec<&str> = blocks.iter().map(|block| block.text.as_str()).collect();
    assert_eq!(read, vec![text.as_str()]);
}

/// The left edge of the first saved run holding `needle`, after reopening.
fn left_of(document: &Document, needle: &str) -> f64 {
    document
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .find(|element| {
            element
                .text
                .as_deref()
                .is_some_and(|text| text.contains(needle))
        })
        .unwrap_or_else(|| panic!("no run holds {needle:?}"))
        .bounds
        .left
}

#[test]
fn a_left_to_right_line_keeps_its_words_in_place_and_reads_back_exactly() {
    // A Hebrew word inside a Latin line: the line runs left to right, so
    // "Total" stays at the left, and the whole line reads back as typed.
    let hebrew: String = [ALEF, BET, BET].iter().collect();
    let text = format!("Total {hebrew} due");
    let (_, reopened) = retyped(&text);
    assert!(left_of(&reopened, "Total") < left_of(&reopened, &hebrew));
    assert!(left_of(&reopened, &hebrew) < left_of(&reopened, "due"));
    let blocks = reopened.pdf_text_blocks(0).expect("blocks");
    let read: Vec<&str> = blocks.iter().map(|block| block.text.as_str()).collect();
    assert_eq!(read, vec![text.as_str()]);
}

#[test]
fn a_right_to_left_line_puts_its_first_word_at_the_right_and_reads_back_exactly() {
    // A line that opens with Hebrew runs right to left: the Hebrew word is
    // read first, so it sits at the right, and the number after it is to its
    // left.
    let hebrew: String = [ALEF, BET, BET].iter().collect();
    let text = format!("{hebrew} 500");
    let (_, reopened) = retyped(&text);
    assert!(
        left_of(&reopened, "500") < left_of(&reopened, &hebrew),
        "the number should be left of the Hebrew word in a right-to-left line"
    );
    let blocks = reopened.pdf_text_blocks(0).expect("blocks");
    let read: Vec<&str> = blocks.iter().map(|block| block.text.as_str()).collect();
    assert_eq!(read, vec![text.as_str()]);
}
