//! Editing recognised text on a scan, keeping the scan.
//!
//! A scanned page is a picture. Recognition finds its words; rewriting them has
//! to cover the pixels they were read from, in the paper they were printed on,
//! and set the new words over the cover in the ink they were printed in —
//! otherwise the old words show through the new ones, or a white patch sits on
//! a cream page.

use one_pdf::codec::pdf::canvas::{
    sample_scan_colors, PdfCanvasBounds, PdfCanvasElementOrigin, PdfOcrBlock, PdfOcrBox,
    PdfOcrLine, PdfOcrPageResult, PdfOcrWord, ScanColors,
};
use one_pdf::codec::pdf::raster::{render_page, RenderedPage};
use one_pdf::codec::FormatId;
use one_pdf::core::document::Document;

const PAPER: [u8; 3] = [232, 228, 218];
const INK: [u8; 3] = [35, 40, 70];

/// Pixels to the point the scans made from real type are made at.
const SCALE: f64 = 3.0;

/// A PDF of `objects`, numbered from 1, the first being the catalog.
fn pdf_of(objects: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets = Vec::with_capacity(objects.len());
    for (index, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let start = out.len();
    let size = objects.len() + 1;
    out.extend_from_slice(format!("xref\n0 {size}\n0000000000 65535 f \n").as_bytes());
    for offset in &offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n").as_bytes(),
    );
    out
}

fn stream(dictionary: &str, data: &[u8]) -> Vec<u8> {
    let mut out = format!("<< {dictionary} /Length {} >>\nstream\n", data.len()).into_bytes();
    out.extend_from_slice(data);
    out.extend_from_slice(b"\nendstream");
    out
}

/// A page `width` by `height` points that is only a picture: `rgb`, `columns`
/// by `rows` pixels, stretched over the page and stored uncompressed.
fn picture_page(width: f64, height: f64, columns: usize, rows: usize, rgb: &[u8]) -> Vec<u8> {
    pdf_of(&[
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        format!("<< /Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 {width} {height}] >>")
            .into_bytes(),
        b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Resources << /XObject << /Im1 5 0 R >> >> >>"
            .to_vec(),
        stream("", format!("q\n{width} 0 0 {height} 0 0 cm\n/Im1 Do\nQ").as_bytes()),
        stream(
            &format!(
                "/Type /XObject /Subtype /Image /Width {columns} /Height {rows} \
                 /ColorSpace /DeviceRGB /BitsPerComponent 8"
            ),
            rgb,
        ),
    ])
}

/// A 200 x 100 point page that is only a picture: cream paper, with a band of
/// navy "words" from 40 to 120 points across and 30 to 50 down. One image pixel
/// to the point, stored uncompressed.
fn scanned_page() -> Vec<u8> {
    let (width, height) = (200usize, 100usize);
    let mut pixels = Vec::with_capacity(width * height * 3);
    for y in 0..height {
        for x in 0..width {
            let inked = (40..120).contains(&x) && (30..50).contains(&y);
            pixels.extend_from_slice(if inked { &INK } else { &PAPER });
        }
    }
    picture_page(200.0, 100.0, width, height, &pixels)
}

/// A scan of real type: a page drawing `content` — the standard sans as `/F1`,
/// its bold as `/F2`, Courier as `/F3`, the sans leaning as `/F4` — rendered at
/// [`SCALE`], its black type
/// turned into navy ink on cream paper, and the picture made a page of its own.
struct Scan {
    pdf: Vec<u8>,
    rgb: Vec<u8>,
    columns: usize,
    rows: usize,
}

fn scan_of(width: f64, height: f64, content: &str) -> Scan {
    let font = |name: &str| {
        format!("<< /Type /Font /Subtype /Type1 /BaseFont /{name} /Encoding /WinAnsiEncoding >>")
            .into_bytes()
    };
    let typeset = pdf_of(&[
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        format!("<< /Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 {width} {height}] >>")
            .into_bytes(),
        b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R \
          /Resources << /Font << /F1 5 0 R /F2 6 0 R /F3 7 0 R /F4 8 0 R /F5 9 0 R >> >> >>"
            .to_vec(),
        stream("", content.as_bytes()),
        font("Helvetica"),
        font("Helvetica-Bold"),
        font("Courier"),
        font("Helvetica-Oblique"),
        font("Times-Roman"),
    ]);
    let drawn = render_page(&typeset, 0, SCALE as f32).expect("render the type");
    let (columns, rows) = (drawn.width as usize, drawn.height as usize);
    let mut rgb = Vec::with_capacity(columns * rows * 3);
    for pixel in drawn.pixels.chunks_exact(4) {
        // The pixel over white paper, however the renderer stores coverage.
        let over_white = |channel: u8| (u32::from(channel) + 255 - u32::from(pixel[3])).min(255);
        let lightness =
            f64::from(over_white(pixel[0]) + over_white(pixel[1]) + over_white(pixel[2]))
                / (3.0 * 255.0);
        for (paper, ink) in PAPER.iter().zip(INK) {
            rgb.push(
                (f64::from(*paper) * lightness + f64::from(ink) * (1.0 - lightness)).round() as u8,
            );
        }
    }
    Scan {
        pdf: picture_page(width, height, columns, rows, &rgb),
        rgb,
        columns,
        rows,
    }
}

impl Scan {
    fn inked(&self, x: usize, y: usize) -> bool {
        let at = (y * self.columns + x) * 3;
        let luma =
            |c: &[u8]| 0.299 * f64::from(c[0]) + 0.587 * f64::from(c[1]) + 0.114 * f64::from(c[2]);
        luma(&PAPER) - luma(&self.rgb[at..at + 3]) > 60.0
    }

    /// The words of ink on the line of type between `top` and `bottom` points
    /// down the page, as pixel boxes `[left, top, right, bottom]`: ink parted by
    /// more than `space` points is two words.
    fn words(&self, top: f64, bottom: f64, space: f64) -> Vec<[usize; 4]> {
        let first = (top * SCALE) as usize;
        let last = ((bottom * SCALE) as usize).min(self.rows);
        let mut words: Vec<[usize; 4]> = Vec::new();
        for x in (0..self.columns).filter(|&x| (first..last).any(|y| self.inked(x, y))) {
            match words.last_mut() {
                Some(word) if (x - word[2]) as f64 <= space * SCALE => word[2] = x + 1,
                _ => words.push([x, 0, x + 1, 0]),
            }
        }
        for word in &mut words {
            let rows: Vec<usize> = (first..last)
                .filter(|&y| (word[0]..word[2]).any(|x| self.inked(x, y)))
                .collect();
            word[1] = rows[0];
            word[3] = rows[rows.len() - 1] + 1;
        }
        words
    }

    /// What a recognition engine reads off the scan: one block of `lines`, each
    /// its words' text and their boxes of ink.
    fn recognition(&self, lines: &[(&[&str], &[[usize; 4]])]) -> PdfOcrPageResult {
        let normal = |boxes: &[[usize; 4]]| PdfOcrBox {
            left: boxes.iter().map(|b| b[0]).min().unwrap() as f64 / self.columns as f64,
            top: boxes.iter().map(|b| b[1]).min().unwrap() as f64 / self.rows as f64,
            right: boxes.iter().map(|b| b[2]).max().unwrap() as f64 / self.columns as f64,
            bottom: boxes.iter().map(|b| b[3]).max().unwrap() as f64 / self.rows as f64,
        };
        let every: Vec<[usize; 4]> = lines
            .iter()
            .flat_map(|(_, boxes)| boxes.iter().copied())
            .collect();
        PdfOcrPageResult {
            page_index: 0,
            image_width: self.columns as u32,
            image_height: self.rows as u32,
            engine: "test-engine".to_string(),
            script: Some("latin".to_string()),
            blocks: vec![PdfOcrBlock {
                bounds: normal(&every),
                lines: lines
                    .iter()
                    .map(|(texts, boxes)| {
                        assert_eq!(texts.len(), boxes.len(), "a word for each box of ink");
                        PdfOcrLine {
                            text: texts.join(" "),
                            bounds: normal(boxes),
                            confidence: Some(0.97),
                            language: Some("en".to_string()),
                            rotation_degrees: Some(0.0),
                            words: texts
                                .iter()
                                .zip(boxes.iter())
                                .map(|(text, bounds)| PdfOcrWord {
                                    text: text.to_string(),
                                    bounds: normal(std::slice::from_ref(bounds)),
                                    confidence: Some(0.97),
                                    language: Some("en".to_string()),
                                    rotation_degrees: Some(0.0),
                                })
                                .collect(),
                        }
                    })
                    .collect(),
            }],
        }
    }
}

fn normalized(left: f64, top: f64, right: f64, bottom: f64) -> PdfOcrBox {
    PdfOcrBox {
        left,
        top,
        right,
        bottom,
    }
}

/// What a recognition engine reads off [`scanned_page`]: "Invoice total" over
/// the navy band.
fn recognised() -> PdfOcrPageResult {
    let word = |text: &str, left: f64, right: f64| PdfOcrWord {
        text: text.to_string(),
        bounds: normalized(left, 0.3, right, 0.5),
        confidence: Some(0.97),
        language: Some("en".to_string()),
        rotation_degrees: Some(0.0),
    };
    PdfOcrPageResult {
        page_index: 0,
        image_width: 400,
        image_height: 200,
        engine: "test-engine".to_string(),
        script: Some("latin".to_string()),
        blocks: vec![PdfOcrBlock {
            bounds: normalized(0.2, 0.3, 0.6, 0.5),
            lines: vec![PdfOcrLine {
                text: "Invoice total".to_string(),
                bounds: normalized(0.2, 0.3, 0.6, 0.5),
                confidence: Some(0.97),
                language: Some("en".to_string()),
                rotation_degrees: Some(0.0),
                words: vec![word("Invoice", 0.2, 0.4), word("total", 0.42, 0.6)],
            }],
        }],
    }
}

fn recognise(pdf: &[u8], result: PdfOcrPageResult) -> Document {
    let mut document = Document::open(pdf, FormatId::Pdf).expect("open");
    let plan = document.pdf_ocr_plan().expect("OCR plan");
    assert_eq!(plan.pages.len(), 1, "an image-only page needs recognition");
    document
        .apply_pdf_ocr(
            plan.document_revision,
            &plan.source_fingerprint,
            vec![result],
        )
        .expect("apply OCR");
    document
}

fn open_recognised() -> Document {
    recognise(&scanned_page(), recognised())
}

fn pixel(page: &RenderedPage, x: usize, y: usize) -> [u8; 3] {
    let at = (y * page.width as usize + x) * 4;
    [page.pixels[at], page.pixels[at + 1], page.pixels[at + 2]]
}

fn near(actual: [u8; 3], expected: [u8; 3], tolerance: u8) -> bool {
    actual
        .iter()
        .zip(expected)
        .all(|(a, e)| a.abs_diff(e) <= tolerance)
}

/// How many pixels of `area` — `[left, top, right, bottom]` — differ between
/// two renders.
fn changed_pixels(before: &RenderedPage, after: &RenderedPage, area: [usize; 4]) -> usize {
    let [left, top, right, bottom] = area;
    (top..bottom)
        .flat_map(|y| (left..right).map(move |x| (x, y)))
        .filter(|&(x, y)| !near(pixel(after, x, y), pixel(before, x, y), 24))
        .count()
}

#[test]
fn recognised_words_on_a_scan_are_a_block_that_can_be_edited() {
    let document = open_recognised();
    let blocks = document.pdf_text_blocks(0).expect("blocks");
    assert_eq!(blocks.len(), 1, "{blocks:#?}");
    let block = &blocks[0];
    assert_eq!(block.text, "Invoice total");
    assert!(block.refusal.is_none(), "{:?}", block.refusal);
    // 20 points of ink for "Invoice total": a capital and ascenders over the
    // baseline, no descenders. The type is the ink over the share of an em
    // those letters cover — about three quarters in any sans face — so well
    // over the 20 points the box measures.
    assert!(
        (20.0 / 0.80..=20.0 / 0.68).contains(&block.font_size),
        "type size {}",
        block.font_size
    );
}

#[test]
fn retyping_words_on_a_scan_covers_them_in_the_paper_and_sets_the_new_ones_in_the_ink() {
    let original = scanned_page();
    let before = render_page(&original, 0, 1.0).expect("render the scan");
    assert!(
        near(pixel(&before, 110, 40), INK, 8),
        "precondition: the old words are in the picture"
    );

    let mut document = open_recognised();
    let block = document.pdf_text_blocks(0).unwrap().remove(0);
    document
        .replace_pdf_text_block(block.element_ids.clone(), "Paid".to_string())
        .expect("rewrite on the scan");

    let rewritten = document.pdf_text_blocks(0).unwrap().remove(0);
    assert_eq!(rewritten.text, "Paid");
    let ink = rewritten.color.expect("the new words carry the scan's ink");
    for (channel, expected) in [ink.red, ink.green, ink.blue].into_iter().zip(INK) {
        assert!(
            (channel - f64::from(expected) / 255.0).abs() < 0.04,
            "ink {ink:?}, expected {INK:?}"
        );
    }

    // "Paid" at 16pt ends well before 110pt, so what is left of the old band
    // there is under the cover alone: paper, not ink, once saved.
    let saved = document.encode().expect("save");
    let after = render_page(&saved, 0, 1.0).expect("render the saved scan");
    let covered = pixel(&after, 110, 40);
    assert!(
        near(covered, PAPER, 10),
        "the old words still show through: {covered:?}"
    );
    // The paper outside the words is untouched.
    assert!(near(pixel(&after, 180, 80), PAPER, 4));

    // One step back puts the recognised words back.
    document.undo_pdf_canvas().expect("undo");
    assert_eq!(
        document.pdf_text_blocks(0).unwrap()[0].text,
        "Invoice total"
    );
}

#[test]
fn a_scans_paper_and_ink_are_read_from_its_pixels() {
    let (width, height) = (100u32, 50u32);
    let paint = |background: [u8; 3], type_color: [u8; 3]| {
        let mut rgb = Vec::new();
        for y in 0..height {
            for x in 0..width {
                // Strokes: every other column of the words' box.
                let stroke = (20..60).contains(&x) && (20..30).contains(&y) && x % 2 == 0;
                rgb.extend_from_slice(if stroke { &type_color } else { &background });
            }
        }
        rgb
    };
    let image = PdfCanvasBounds {
        left: 0.0,
        top: 0.0,
        width: 100.0,
        height: 50.0,
    };
    let words = PdfCanvasBounds {
        left: 20.0,
        top: 20.0,
        width: 40.0,
        height: 10.0,
    };
    let as_bytes = |colors: ScanColors| {
        (
            [colors.paper.red, colors.paper.green, colors.paper.blue]
                .map(|c| (c * 255.0).round() as u8),
            [colors.ink.red, colors.ink.green, colors.ink.blue].map(|c| (c * 255.0).round() as u8),
        )
    };

    let (paper, ink) = as_bytes(sample_scan_colors(
        &paint(PAPER, INK),
        width,
        height,
        image,
        words,
    ));
    assert!(near(paper, PAPER, 2), "paper {paper:?}");
    assert!(near(ink, INK, 2), "ink {ink:?}");

    // White type on a navy band: the ink is the light side.
    let (paper, ink) = as_bytes(sample_scan_colors(
        &paint([31, 58, 95], [250, 250, 250]),
        width,
        height,
        image,
        words,
    ));
    assert!(near(paper, [31, 58, 95], 2), "paper {paper:?}");
    assert!(near(ink, [250, 250, 250], 2), "ink {ink:?}");

    // Nothing readable: black on white.
    assert_eq!(
        sample_scan_colors(&[], 0, 0, image, words),
        ScanColors::PLAIN
    );
}

#[test]
fn what_a_retype_leaves_unchanged_on_a_scan_stays_the_scans_own_pixels() {
    // "500.00" printed in bold, which recognition misreads as "S00.00". Adding
    // a digit must not redraw the misreading over the printed amount.
    let scan = scan_of(200.0, 100.0, "BT /F2 20 Tf 1 0 0 1 40 40 Tm (500.00) Tj ET");
    let boxes = scan.words(38.0, 66.0, 4.0);
    assert_eq!(boxes.len(), 1, "one word of ink: {boxes:?}");
    let mut document = recognise(&scan.pdf, scan.recognition(&[(&["S00.00"], &boxes)]));
    let block = document.pdf_text_blocks(0).unwrap().remove(0);
    assert_eq!(block.text, "S00.00");
    document
        .replace_pdf_text_block(block.element_ids.clone(), "S00.000".to_string())
        .expect("retype on the scan");
    assert_eq!(document.pdf_text_blocks(0).unwrap()[0].text, "S00.000");

    let before = render_page(&scan.pdf, 0, SCALE as f32).expect("render the scan");
    let after = render_page(&document.encode().expect("save"), 0, SCALE as f32).expect("render");
    let [left, top, right, bottom] = boxes[0];
    let changed = changed_pixels(&before, &after, boxes[0]);
    assert_eq!(changed, 0, "{changed} of the kept word's pixels changed");
    // The added digit is set straight after it, in the scan's ink.
    let reach = (right + (15.0 * SCALE) as usize).min(after.width as usize);
    assert!(
        (right..reach).any(|x| (top..bottom).any(|y| near(pixel(&after, x, y), INK, 40))),
        "no new digit after the kept amount"
    );
    assert!(left < right);
}

#[test]
fn a_scanned_word_retyped_at_its_end_is_cut_where_its_letters_part() {
    let scan = scan_of(200.0, 100.0, "BT /F1 24 Tf 1 0 0 1 40 40 Tm (Paid) Tj ET");
    let boxes = scan.words(36.0, 68.0, 4.0);
    assert_eq!(boxes.len(), 1, "one word of ink: {boxes:?}");
    let mut document = recognise(&scan.pdf, scan.recognition(&[(&["Paid"], &boxes)]));
    let block = document.pdf_text_blocks(0).unwrap().remove(0);
    document
        .replace_pdf_text_block(block.element_ids.clone(), "Pain".to_string())
        .expect("retype on the scan");
    assert_eq!(document.pdf_text_blocks(0).unwrap()[0].text, "Pain");

    // "Pai" is still a recognised word, over its own pixels.
    let page = document.pdf_canvas_page(0).expect("page");
    assert!(
        page.elements
            .iter()
            .any(|element| element.origin == PdfCanvasElementOrigin::Ocr
                && element.text.as_deref() == Some("Pai")),
        "the kept letters are no longer the recognised word"
    );

    let before = render_page(&scan.pdf, 0, SCALE as f32).expect("render the scan");
    let after = render_page(&document.encode().expect("save"), 0, SCALE as f32).expect("render");
    let [left, top, right, bottom] = boxes[0];
    // "Pa" untouched.
    let changed = changed_pixels(
        &before,
        &after,
        [left, top, left + (right - left) / 2, bottom],
    );
    assert_eq!(changed, 0, "{changed} of the kept letters' pixels changed");
    // The top of the "d" — above anything an "n" reaches — is covered.
    let ascender = [
        right - (2.0 * SCALE) as usize,
        top,
        right,
        top + (3.0 * SCALE) as usize,
    ];
    assert!(
        changed_pixels(&before, &before, ascender) == 0
            && (ascender[1]..ascender[3]).any(|y| near(pixel(&before, right - 2, y), INK, 60)),
        "precondition: the d's stem reaches the top of the word"
    );
    for y in ascender[1]..ascender[3] {
        for x in ascender[0]..ascender[2] {
            assert!(
                near(pixel(&after, x, y), PAPER, 30),
                "the removed d still shows at {x},{y}: {:?}",
                pixel(&after, x, y)
            );
        }
    }
    assert!(bottom > top);
}

#[test]
fn a_retyped_line_that_stands_alone_grows_along_its_row_before_it_wraps() {
    // A name over a name, set flush right at 380 points by the sans's widths:
    // "ABDUL" is 3.334 ems and "ALAYANDE" 5.335, at 16 points. The page is wide
    // enough that its margins leave the longer line room to grow.
    let scan = scan_of(
        400.0,
        100.0,
        "BT /F1 16 Tf 1 0 0 1 326.656 60 Tm (ABDUL) Tj ET\n\
         BT /F1 16 Tf 1 0 0 1 294.64 42 Tm (ALAYANDE) Tj ET",
    );
    let first = scan.words(24.0, 42.0, 4.0);
    let second = scan.words(44.0, 60.0, 4.0);
    assert_eq!((first.len(), second.len()), (1, 1), "{first:?} {second:?}");
    let mut document = recognise(
        &scan.pdf,
        scan.recognition(&[(&["ABDUL"], &first), (&["ALAYANDE"], &second)]),
    );
    let block = document.pdf_text_blocks(0).unwrap().remove(0);
    assert_eq!(
        (block.text.as_str(), block.lines.len()),
        ("ABDUL\nALAYANDE", 2),
        "precondition: two lines, each standing alone: {block:#?}"
    );
    let right = block.bounds.right();

    document
        .replace_pdf_text_block(
            block.element_ids.clone(),
            "ABDUL\nEdited : ALAYANDE".to_string(),
        )
        .expect("retype on the scan");
    let rewritten = document.pdf_text_blocks(0).unwrap().remove(0);
    assert_eq!(rewritten.text, "ABDUL\nEdited : ALAYANDE");
    assert_eq!(
        rewritten.lines.len(),
        2,
        "the longer line wrapped instead of growing to the left: {rewritten:#?}"
    );
    assert!(
        (rewritten.bounds.right() - right).abs() < 2.0,
        "the right edge moved from {right} to {}",
        rewritten.bounds.right()
    );
}

#[test]
fn the_type_a_scan_was_printed_in_is_read_off_its_pixels() {
    use one_pdf::codec::pdf::canvas::PdfCanvasElementKind;

    // The same two words printed regular, bold, and regular squeezed to four
    // fifths of its width, each retyped in full: the new words' face, and how
    // wide they are set.
    let retyped = |content: &str| {
        let scan = scan_of(300.0, 100.0, content);
        let boxes = scan.words(38.0, 66.0, 3.0);
        assert_eq!(boxes.len(), 2, "two words of ink: {boxes:?}");
        let mut document = recognise(&scan.pdf, scan.recognition(&[(&["Amount", "due"], &boxes)]));
        let block = document.pdf_text_blocks(0).unwrap().remove(0);
        document
            .replace_pdf_text_block(block.element_ids.clone(), "Balance paid".to_string())
            .expect("retype on the scan");
        let page = document.pdf_canvas_page(0).expect("page");
        let runs: Vec<_> = page
            .elements
            .iter()
            .filter(|element| {
                element.kind == PdfCanvasElementKind::Text
                    && element.origin == PdfCanvasElementOrigin::User
            })
            .collect();
        assert!(!runs.is_empty(), "nothing was set");
        let left = runs
            .iter()
            .map(|run| run.bounds.left)
            .fold(f64::INFINITY, f64::min);
        let right = runs
            .iter()
            .map(|run| run.bounds.right())
            .fold(f64::NEG_INFINITY, f64::max);
        (runs[0].font_name.clone().unwrap_or_default(), right - left)
    };

    let (regular, regular_width) = retyped("BT /F1 20 Tf 1 0 0 1 30 40 Tm (Amount due) Tj ET");
    let (bold, _) = retyped("BT /F2 20 Tf 1 0 0 1 30 40 Tm (Amount due) Tj ET");
    let (squeezed, squeezed_width) =
        retyped("BT /F1 20 Tf 80 Tz 1 0 0 1 30 40 Tm (Amount due) Tj ET");
    assert!(
        !regular.contains("Bold"),
        "regular type retyped in {regular}"
    );
    assert!(bold.contains("Bold"), "bold type retyped in {bold}");
    assert!(
        !squeezed.contains("Bold"),
        "narrow type retyped in {squeezed}"
    );
    let ratio = squeezed_width / regular_width;
    assert!(
        (0.74..=0.86).contains(&ratio),
        "type printed at 80% of its width retyped at {ratio:.3} of it"
    );
}

#[test]
fn a_space_deleted_after_kept_words_stays_deleted() {
    // "PalmPay | 8141883522" with the space after the bar deleted and a letter
    // typed into the number: the bar is kept, and must not bring back the space
    // recognition read after it.
    let scan = scan_of(
        300.0,
        100.0,
        "BT /F1 13 Tf 1 0 0 1 30 40 Tm (PalmPay | 8141883522) Tj ET",
    );
    // Helvetica's digits sit three points apart at this size, its spaces five.
    let boxes = scan.words(44.0, 66.0, 4.0);
    assert_eq!(boxes.len(), 3, "three words of ink: {boxes:?}");
    let mut document = recognise(
        &scan.pdf,
        scan.recognition(&[(&["PalmPay", "|", "8141883522"], &boxes)]),
    );
    let block = document.pdf_text_blocks(0).unwrap().remove(0);
    assert_eq!(block.text, "PalmPay | 8141883522");
    document
        .replace_pdf_text_block(
            block.element_ids.clone(),
            "PalmPay |8141u883522".to_string(),
        )
        .expect("retype on the scan");
    assert_eq!(
        document.pdf_text_blocks(0).unwrap()[0].text,
        "PalmPay |8141u883522"
    );
    document.encode().expect("save");
}

#[test]
fn a_cover_keeps_off_letters_recognition_did_not_read() {
    // A time set tight whose seconds recognition missed: "20:41" is read,
    // ":51" is not. Retyping the time must leave every pixel of the colon and
    // the seconds as they were — a cover's margin may not take a sliver of them.
    let content = |text: &str| format!("BT /F1 12 Tf -2.4 Tc 1 0 0 1 30 40 Tm ({text}) Tj ET");
    let full = scan_of(200.0, 100.0, &content("20:41:51"));
    let read = scan_of(200.0, 100.0, &content("20:41"));
    let recognised = read.words(40.0, 66.0, 10.0);
    let whole = full.words(40.0, 66.0, 10.0);
    assert_eq!(
        (recognised.len(), whole.len()),
        (1, 1),
        "{recognised:?} {whole:?}"
    );
    let [_, top, right, bottom] = whole[0];
    // Where the unread colon's ink starts.
    let colon = (recognised[0][2]..right)
        .find(|&x| (top..bottom).any(|y| full.inked(x, y)))
        .expect("precondition: ink after the recognised word");
    assert!(
        colon > recognised[0][2],
        "precondition: paper between the read and unread letters"
    );

    let mut document = recognise(&full.pdf, full.recognition(&[(&["20:41"], &recognised)]));
    let block = document.pdf_text_blocks(0).unwrap().remove(0);
    document
        .replace_pdf_text_block(block.element_ids.clone(), "19:41".to_string())
        .expect("retype on the scan");
    let before = render_page(&full.pdf, 0, SCALE as f32).expect("render the scan");
    let after = render_page(&document.encode().expect("save"), 0, SCALE as f32).expect("render");
    let changed = changed_pixels(&before, &after, [colon, top, right, bottom]);
    assert_eq!(changed, 0, "{changed} pixels of the unread \":51\" changed");
}

/// The face the first new run of a full retype of "Amount due" is set in, on a
/// scan of `content`.
fn face_retyped_over(content: &str) -> String {
    use one_pdf::codec::pdf::canvas::PdfCanvasElementKind;

    let scan = scan_of(300.0, 100.0, content);
    let boxes = scan.words(38.0, 66.0, 3.0);
    assert_eq!(boxes.len(), 2, "two words of ink: {boxes:?}");
    let mut document = recognise(&scan.pdf, scan.recognition(&[(&["Amount", "due"], &boxes)]));
    let block = document.pdf_text_blocks(0).unwrap().remove(0);
    document
        .replace_pdf_text_block(block.element_ids.clone(), "Balance paid".to_string())
        .expect("retype on the scan");
    let page = document.pdf_canvas_page(0).expect("page");
    page.elements
        .iter()
        .find(|element| {
            element.kind == PdfCanvasElementKind::Text
                && element.origin == PdfCanvasElementOrigin::User
        })
        .and_then(|element| element.font_name.clone())
        .expect("nothing was set")
}

#[test]
fn leaning_type_on_a_scan_is_retyped_leaning_and_upright_type_upright() {
    let upright = face_retyped_over("BT /F1 20 Tf 1 0 0 1 30 40 Tm (Amount due) Tj ET");
    let leaning = face_retyped_over("BT /F4 20 Tf 1 0 0 1 30 40 Tm (Amount due) Tj ET");
    assert!(
        !upright.contains("Oblique"),
        "upright type retyped in {upright}"
    );
    assert!(
        leaning.contains("Oblique"),
        "leaning type retyped in {leaning}"
    );
}

#[test]
fn words_drawn_as_shapes_are_read_from_the_page_as_it_is_drawn() {
    // A receipt an app exported can draw its amount as filled shapes over a
    // watermark picture: no picture holds the amount. Its ink is still green,
    // and a retype must be set in that green over a cover hiding the shapes.
    const GREEN: [u8; 3] = [0, 160, 110];
    const WATERMARK: [u8; 3] = [240, 240, 240];
    let channel = |value: u8| f64::from(value) / 255.0;
    let content = format!(
        "q 200 0 0 100 0 0 cm /Im1 Do Q\nq {} {} {} rg 40 50 80 20 re f Q",
        channel(GREEN[0]),
        channel(GREEN[1]),
        channel(GREEN[2])
    );
    let watermark: Vec<u8> = WATERMARK.repeat(4);
    let pdf = pdf_of(&[
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 200 100] >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Resources << /XObject << /Im1 5 0 R >> >> >>"
            .to_vec(),
        stream("", content.as_bytes()),
        stream(
            "/Type /XObject /Subtype /Image /Width 2 /Height 2 /ColorSpace /DeviceRGB /BitsPerComponent 8",
            &watermark,
        ),
    ]);
    let mut document = recognise(&pdf, recognised());
    let block = document.pdf_text_blocks(0).unwrap().remove(0);
    assert_eq!(block.text, "Invoice total");
    document
        .replace_pdf_text_block(block.element_ids.clone(), "Paid".to_string())
        .expect("retype over the shapes");

    let ink = document.pdf_text_blocks(0).unwrap()[0]
        .color
        .expect("the new words carry the shapes' ink");
    for (channel, expected) in [ink.red, ink.green, ink.blue].into_iter().zip(GREEN) {
        assert!(
            (channel - f64::from(expected) / 255.0).abs() < 0.06,
            "ink {ink:?}, expected {GREEN:?}"
        );
    }
    let after = render_page(&document.encode().expect("save"), 0, 1.0).expect("render");
    let covered = pixel(&after, 110, 40);
    assert!(
        near(covered, WATERMARK, 12),
        "the old shapes still show: {covered:?}"
    );
}

#[test]
fn an_underline_under_scanned_words_runs_under_what_is_typed_after_them() {
    // "Paid" underlined, retyped "Paid in full": the line reaches under all of
    // it, at the depth and thickness the scan shows.
    let scan = scan_of(
        300.0,
        100.0,
        "BT /F1 20 Tf 1 0 0 1 40 40 Tm (Paid) Tj ET\n40 36 40 1.2 re f",
    );
    let boxes = scan.words(38.0, 62.0, 4.0);
    assert_eq!(boxes.len(), 1, "one word of ink: {boxes:?}");
    // The scan's underline, in pixel rows.
    let rows: Vec<usize> = ((62.0 * SCALE) as usize..(66.0 * SCALE) as usize)
        .filter(|&y| scan.inked((60.0 * SCALE) as usize, y))
        .collect();
    assert!(!rows.is_empty(), "precondition: the scan is underlined");

    let mut document = recognise(&scan.pdf, scan.recognition(&[(&["Paid"], &boxes)]));
    let block = document.pdf_text_blocks(0).unwrap().remove(0);
    document
        .replace_pdf_text_block(block.element_ids.clone(), "Paid in full".to_string())
        .expect("retype on the scan");
    assert_eq!(document.pdf_text_blocks(0).unwrap()[0].text, "Paid in full");

    let after = render_page(&document.encode().expect("save"), 0, SCALE as f32).expect("render");
    let underlined = |x: f64| {
        let column = (x * SCALE) as usize;
        (rows[0].saturating_sub(2)..rows[rows.len() - 1] + 3)
            .any(|y| near(pixel(&after, column, y), INK, 60))
    };
    for x in [95.0, 110.0, 122.0] {
        assert!(underlined(x), "no underline under the new words at {x}pt");
    }
    assert!(!underlined(200.0), "an underline runs past the words");
}

#[test]
fn the_family_a_scan_was_printed_in_is_read_off_its_pixels() {
    // The same words printed in the serif and in the monospace face come back
    // in those families, not in the sans every other retype is set in.
    let serif = face_retyped_over("BT /F5 20 Tf 1 0 0 1 30 40 Tm (Amount due) Tj ET");
    let monospace = face_retyped_over("BT /F3 20 Tf 1 0 0 1 30 40 Tm (Amount due) Tj ET");
    let sans = face_retyped_over("BT /F1 20 Tf 1 0 0 1 30 40 Tm (Amount due) Tj ET");
    assert!(serif.contains("Times"), "serif type retyped in {serif}");
    assert!(
        monospace.contains("Courier"),
        "monospace type retyped in {monospace}"
    );
    assert!(
        !sans.contains("Times") && !sans.contains("Courier"),
        "sans type retyped in {sans}"
    );
}

#[test]
fn a_line_struck_through_scanned_words_runs_through_what_is_typed_after_them() {
    // "Paid" struck through, retyped "Paid in full": the line runs through all
    // of it, at the height and thickness the scan shows.
    let scan = scan_of(
        300.0,
        100.0,
        "BT /F1 20 Tf 1 0 0 1 40 40 Tm (Paid) Tj ET\n40 45 40 1.2 re f",
    );
    let boxes = scan.words(38.0, 66.0, 4.0);
    assert_eq!(boxes.len(), 1, "one word of ink: {boxes:?}");
    // The scan's strike, in pixel rows: 45 to 46.2 points up the page.
    let rows: Vec<usize> = ((53.0 * SCALE) as usize..(56.0 * SCALE) as usize)
        .filter(|&y| scan.inked((79.5 * SCALE) as usize, y))
        .collect();
    assert!(!rows.is_empty(), "precondition: the scan is struck through");

    let mut document = recognise(&scan.pdf, scan.recognition(&[(&["Paid"], &boxes)]));
    let block = document.pdf_text_blocks(0).unwrap().remove(0);
    document
        .replace_pdf_text_block(block.element_ids.clone(), "Paid in full".to_string())
        .expect("retype on the scan");
    assert_eq!(document.pdf_text_blocks(0).unwrap()[0].text, "Paid in full");

    let after = render_page(&document.encode().expect("save"), 0, SCALE as f32).expect("render");
    let struck = |x: f64| {
        let column = (x * SCALE) as usize;
        (rows[0].saturating_sub(2)..rows[rows.len() - 1] + 3)
            .all(|y| !near(pixel(&after, column, y), PAPER, 30))
            || (rows[0].saturating_sub(2)..rows[rows.len() - 1] + 3)
                .filter(|&y| near(pixel(&after, column, y), INK, 60))
                .count()
                >= rows.len()
    };
    // Between the words, where only the line can be ink.
    let gaps: Vec<f64> = document
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .filter(|element| {
            element.origin == PdfCanvasElementOrigin::User
                && matches!(element.text.as_deref(), Some("in") | Some("full"))
        })
        .map(|element| element.bounds.left - 1.0)
        .collect();
    assert_eq!(gaps.len(), 2, "the new words are \"in\" and \"full\"");
    for x in gaps {
        assert!(struck(x), "no line through the new words at {x}pt");
    }
    assert!(!struck(200.0), "a line runs past the words");
}
