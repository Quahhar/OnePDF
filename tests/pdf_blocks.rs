//! Paragraph blocks: recovering them from runs, and rewriting them.

use one_pdf::codec::pdf::blocks::PdfTextAlignment;
use one_pdf::codec::pdf::canvas::PdfCanvasBounds;
use one_pdf::codec::FormatId;
use one_pdf::core::document::Document;

/// A one-page PDF drawing `content`, with Helvetica as `/F1` and Times as
/// `/F2`.
///
/// Written by hand rather than taken from a fixture because these tests are
/// about *how a producer drew the text*: one run per word, two fonts in one
/// sentence, a line broken where the paragraph did not end, and that is
/// exactly what a fixture file fixes in place.
fn pdf_with(content: &str) -> Vec<u8> {
    pdf_with_parts(content, "", "", &[])
}

/// The same page, with more fonts, more in its resource dictionary, and more
/// objects after the fonts, numbered from 7 in the order given.
fn pdf_with_parts(
    content: &str,
    extra_fonts: &str,
    extra_resources: &str,
    extra_objects: &[Vec<u8>],
) -> Vec<u8> {
    let content = content.as_bytes();
    let mut out = b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let total = 7 + extra_objects.len();
    let mut offsets = vec![0usize; total];
    let add = |out: &mut Vec<u8>, number: usize, body: Vec<u8>, offsets: &mut Vec<usize>| {
        offsets[number] = out.len();
        out.extend_from_slice(format!("{number} 0 obj\n").as_bytes());
        out.extend_from_slice(&body);
        out.extend_from_slice(b"\nendobj\n");
    };
    add(
        &mut out,
        1,
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        &mut offsets,
    );
    add(
        &mut out,
        2,
        format!(
            "<< /Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 612 792] \
             /Resources << /Font << /F1 5 0 R /F2 6 0 R {extra_fonts} >> {extra_resources} >> >>"
        )
        .into_bytes(),
        &mut offsets,
    );
    add(
        &mut out,
        3,
        b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>".to_vec(),
        &mut offsets,
    );
    let mut stream = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
    stream.extend_from_slice(content);
    stream.extend_from_slice(b"\nendstream");
    add(&mut out, 4, stream, &mut offsets);
    // Every glyph is half an em wide, as these pages are laid out: a line is
    // as wide as its letters, whichever face draws it.
    add(&mut out, 5, half_em_font("Helvetica"), &mut offsets);
    add(&mut out, 6, half_em_font("Times-Bold"), &mut offsets);
    for (index, body) in extra_objects.iter().enumerate() {
        add(&mut out, 7 + index, body.clone(), &mut offsets);
    }

    let start = out.len();
    out.extend_from_slice(format!("xref\n0 {total}\n0000000000 65535 f \n").as_bytes());
    for offset in offsets.iter().skip(1) {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size {total} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n").as_bytes(),
    );
    out
}

/// A stream object's body.
fn stream(dictionary: &str, data: &str) -> Vec<u8> {
    let mut body = format!("<< {dictionary} /Length {} >>\nstream\n", data.len()).into_bytes();
    body.extend_from_slice(data.as_bytes());
    body.extend_from_slice(b"\nendstream");
    body
}

/// The fill colour of the page's only block, read from a saved and reopened
/// copy of `document`.
fn colour_after_save(document: &Document) -> Option<(f64, f64, f64)> {
    let reopened = open(&document.encode().expect("save"));
    let blocks = reopened.pdf_text_blocks(0).expect("blocks after reopen");
    assert_eq!(blocks.len(), 1, "one block after reopening: {blocks:#?}");
    blocks[0].color.map(|c| (c.red, c.green, c.blue))
}

fn assert_grey(colour: Option<(f64, f64, f64)>, level: f64, what: &str) {
    let (red, green, blue) = colour.unwrap_or_else(|| panic!("{what}: no colour, so black"));
    for channel in [red, green, blue] {
        assert!(
            (channel - level).abs() < 0.01,
            "{what}: expected grey {level}, got {colour:?}"
        );
    }
}

/// Two lines of one paragraph, drawn one word at a time: the way LibreOffice,
/// Word and most producers actually write text, with one word in a second
/// font.
fn word_by_word_paragraph() -> Vec<u8> {
    let mut content = String::from("BT\n/F1 12 Tf\n72 720 Td\n");
    let first = ["The ", "quick ", "brown "];
    for word in first {
        content.push_str(&format!("({word}) Tj\n"));
    }
    content.push_str("/F2 12 Tf\n(fox ) Tj\n/F1 12 Tf\n");
    // The first line is set as full as the second, as wrapped text is: a
    // first line with room for the next line's first word would have been
    // broken on purpose.
    for word in ["jumps ", "over ", "the"] {
        content.push_str(&format!("({word}) Tj\n"));
    }
    content.push_str("ET\nBT\n/F1 12 Tf\n72 706 Td\n");
    for word in [
        "lazy ", "dog ", "near ", "the ", "river ", "bank ", "today.",
    ] {
        content.push_str(&format!("({word}) Tj\n"));
    }
    content.push_str("ET\n");
    pdf_with(&content)
}

fn open(bytes: &[u8]) -> Document {
    Document::open(bytes, FormatId::Pdf).expect("open")
}

const PARAGRAPH: &str = "The quick brown fox jumps over the lazy dog near the river bank today.";

#[test]
fn a_paragraph_is_one_block_however_many_runs_drew_it() {
    let document = open(&word_by_word_paragraph());
    let blocks = document.pdf_text_blocks(0).expect("blocks");

    assert_eq!(blocks.len(), 1, "one paragraph, one block: {blocks:#?}");
    let block = &blocks[0];
    assert_eq!(block.text, PARAGRAPH);
    assert_eq!(block.lines.len(), 2);
    assert_eq!(
        block.element_ids.len(),
        14,
        "every run belongs to the block"
    );
    assert!(block.refusal.is_none());
}

#[test]
fn rewriting_a_block_keeps_the_style_of_the_words_it_did_not_touch() {
    let mut document = open(&word_by_word_paragraph());
    let block = document.pdf_text_blocks(0).unwrap().remove(0);
    let ids = block.element_ids.clone();

    // Change one word at the very start and add one at the very end: the word
    // set in the second font sits between them and must keep that font.
    let rewritten = PARAGRAPH
        .replacen("The", "One", 1)
        .replace("today.", "today, and tomorrow.");
    let outcome = document
        .replace_pdf_text_block(ids, rewritten.clone())
        .expect("rewrite");

    // A rewritten run names the document's font by the object it is: `/F1`
    // is object 5 and `/F2` object 6, however the page named it.
    let styled: Vec<&str> = outcome
        .elements
        .iter()
        .filter(|element| {
            element
                .text
                .as_deref()
                .is_some_and(|text| text.contains("fox"))
        })
        .filter_map(|element| element.text_style.font_key.as_deref())
        .collect();
    assert_eq!(
        styled,
        vec!["6 0 R"],
        "the untouched word kept its own font"
    );
    assert!(
        outcome
            .elements
            .iter()
            .filter(|element| element.text.as_deref() == Some("One"))
            .all(|element| element.text_style.font_key.as_deref() == Some("5 0 R")),
        "a word typed at the start takes the style of the text it replaced"
    );

    let blocks = document.pdf_text_blocks(0).unwrap();
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].text, rewritten);
}

#[test]
fn a_rewritten_block_saves_and_reopens_as_the_same_block() {
    let mut document = open(&word_by_word_paragraph());
    let block = document.pdf_text_blocks(0).unwrap().remove(0);
    let width = block.bounds.width;
    let rewritten = format!("{PARAGRAPH} And a second sentence, added on a phone.");
    document
        .replace_pdf_text_block(block.element_ids.clone(), rewritten.clone())
        .expect("rewrite");

    let saved = document.encode().expect("save");
    let reopened = open(&saved);
    let blocks = reopened.pdf_text_blocks(0).expect("blocks after reopen");

    assert_eq!(blocks.len(), 1, "reopened as one block: {blocks:#?}");
    assert_eq!(blocks[0].text, rewritten);
    assert!(
        (blocks[0].bounds.width - width).abs() < 1.0,
        "the frame kept its width: {} vs {width}",
        blocks[0].bounds.width
    );
    // The original bytes are still the start of the file: this is an
    // incremental update, like every other canvas edit.
    assert!(saved.starts_with(&word_by_word_paragraph()[..64]));
}

#[test]
fn a_character_no_available_font_can_draw_refuses_the_edit_and_names_it() {
    let mut document = open(&word_by_word_paragraph());
    let block = document.pdf_text_blocks(0).unwrap().remove(0);

    let error = document
        .replace_pdf_text_block(block.element_ids.clone(), format!("{PARAGRAPH} \u{4e2d}"))
        .expect_err("a Han character has no glyph in Helvetica or Times");
    let message = error.to_string();
    assert!(
        message.contains('\u{4e2d}'),
        "the refusal names it: {message}"
    );

    // And the refusal left nothing behind.
    let blocks = document.pdf_text_blocks(0).unwrap();
    assert_eq!(blocks[0].text, PARAGRAPH);
    assert!(!document.stats().dirty);
}

#[test]
fn a_narrower_block_rewraps_and_a_wider_one_unwraps() {
    let mut document = open(&word_by_word_paragraph());
    let block = document.pdf_text_blocks(0).unwrap().remove(0);
    let narrow = PdfCanvasBounds {
        left: block.bounds.left,
        top: block.bounds.top,
        width: block.bounds.width / 2.0,
        height: block.bounds.height,
    };
    let outcome = document
        .move_pdf_text_block(block.element_ids.clone(), narrow)
        .expect("narrow");
    let narrowed = document.pdf_text_blocks(0).unwrap().remove(0);
    assert!(
        narrowed.lines.len() > block.lines.len(),
        "half the width takes more lines: {} then {}",
        block.lines.len(),
        narrowed.lines.len()
    );
    assert_eq!(narrowed.text, PARAGRAPH, "re-wrapping changed no text");
    assert_eq!(outcome.page_index, 0);

    let wide = PdfCanvasBounds {
        left: block.bounds.left,
        top: block.bounds.top,
        width: 468.0,
        height: block.bounds.height,
    };
    document
        .move_pdf_text_block(narrowed.element_ids.clone(), wide)
        .expect("widen");
    let widened = document.pdf_text_blocks(0).unwrap().remove(0);
    assert_eq!(widened.lines.len(), 1, "it all fits on one line now");
    assert_eq!(widened.text, PARAGRAPH);
}

#[test]
fn emptying_a_block_deletes_it() {
    let mut document = open(&word_by_word_paragraph());
    let block = document.pdf_text_blocks(0).unwrap().remove(0);
    document
        .replace_pdf_text_block(block.element_ids.clone(), String::new())
        .expect("empty");

    assert!(document.pdf_text_blocks(0).unwrap().is_empty());
    let saved = document.encode().expect("save");
    let reopened = open(&saved);
    assert!(
        reopened.pdf_text_blocks(0).unwrap().is_empty(),
        "and it stays deleted in the saved file"
    );
}

#[test]
fn an_edit_and_its_undo_are_one_step_each() {
    let mut document = open(&word_by_word_paragraph());
    let block = document.pdf_text_blocks(0).unwrap().remove(0);
    document
        .replace_pdf_text_block(block.element_ids.clone(), "Rewritten entirely.".to_string())
        .expect("rewrite");
    assert_eq!(
        document.pdf_text_blocks(0).unwrap()[0].text,
        "Rewritten entirely."
    );

    document.undo_pdf_canvas().expect("undo");
    let blocks = document.pdf_text_blocks(0).unwrap();
    assert_eq!(blocks.len(), 1);
    assert_eq!(
        blocks[0].text, PARAGRAPH,
        "one undo brought the whole paragraph back"
    );

    document.redo_pdf_canvas().expect("redo");
    assert_eq!(
        document.pdf_text_blocks(0).unwrap()[0].text,
        "Rewritten entirely."
    );
}

#[test]
fn a_hard_line_break_survives_the_save() {
    let mut document = open(&word_by_word_paragraph());
    let block = document.pdf_text_blocks(0).unwrap().remove(0);
    let broken = "First line.\nSecond line.\n\nAfter a blank one.".to_string();
    document
        .replace_pdf_text_block(block.element_ids.clone(), broken.clone())
        .expect("rewrite");
    assert_eq!(document.pdf_text_blocks(0).unwrap()[0].text, broken);

    let saved = document.encode().expect("save");
    let reopened = open(&saved);
    assert_eq!(
        reopened.pdf_text_blocks(0).unwrap()[0].text,
        broken,
        "the breaks came back, not spaces"
    );
}

#[test]
fn grey_text_is_still_grey_after_it_is_rewritten_and_saved() {
    let mut document = open(&pdf_with(
        "BT\n/F1 11 Tf\n0.5 g\n72 700 Td\n(Grey footer text on a receipt) Tj\nET\n",
    ));
    let block = document.pdf_text_blocks(0).unwrap().remove(0);
    assert_grey(block.color.map(|c| (c.red, c.green, c.blue)), 0.5, "read");
    document
        .replace_pdf_text_block(block.element_ids.clone(), "Rewritten footer".to_string())
        .expect("rewrite");
    assert_grey(colour_after_save(&document), 0.5, "rewritten and reopened");
}

#[test]
fn text_inside_a_form_keeps_its_colour_when_it_is_rewritten() {
    // Producers that wrap the whole page in one form XObject are common, and
    // every paragraph in one of those came back black. The grey is set on the
    // page, before the form is drawn, and inherited by the text inside it.
    let form = stream(
        "/Type /XObject /Subtype /Form /BBox [0 0 612 792] \
         /Resources << /Font << /F1 5 0 R >> >>",
        "BT\n/F1 11 Tf\n72 700 Td\n(Words inside a form) Tj\nET",
    );
    let mut document = open(&pdf_with_parts(
        "q\n0.4 0.4 0.4 rg\n/Fm1 Do\nQ\n",
        "",
        "/XObject << /Fm1 7 0 R >>",
        &[form],
    ));
    let block = document.pdf_text_blocks(0).unwrap().remove(0);
    assert!(block.refusal.is_none(), "a form drawn once is editable");
    assert_grey(
        block.color.map(|c| (c.red, c.green, c.blue)),
        0.4,
        "read from inside the form",
    );
    document
        .replace_pdf_text_block(block.element_ids.clone(), "Words, changed".to_string())
        .expect("rewrite");
    assert_grey(colour_after_save(&document), 0.4, "rewritten and reopened");
}

#[test]
fn a_spot_colour_tint_is_never_read_as_white() {
    // `1 scn` in a Separation space is full ink, not white. Reading its one
    // number as a gray level would rewrite the text invisible.
    let tint = b"<< /FunctionType 2 /Domain [0 1] /C0 [1 1 1] /C1 [0 0.5 0] /N 1 >>".to_vec();
    let document = open(&pdf_with_parts(
        "BT\n/F1 11 Tf\n/CS0 cs\n1 scn\n72 700 Td\n(Brand coloured words) Tj\nET\n",
        "",
        "/ColorSpace << /CS0 [/Separation /Brand /DeviceRGB 7 0 R] >>",
        &[tint],
    ));
    let block = document.pdf_text_blocks(0).unwrap().remove(0);
    assert!(
        block
            .color
            .is_none_or(|c| c.red < 0.99 || c.green < 0.99 || c.blue < 0.99),
        "a tint was read as white: {:?}",
        block.color
    );
}

/// A receipt's details: a label on the left and its value on the right, row
/// after row, `pitch` points apart.
fn label_value_rows(pitch: usize) -> Vec<u8> {
    let rows = [
        ("Transaction Type", "Transfer to Bank"),
        ("Transaction No.", "250912020100884471923615"),
        ("Session ID", "100004250912143208133490112"),
        ("Fee", "10.00"),
    ];
    let mut content = String::new();
    for (row, (label, value)) in rows.iter().enumerate() {
        let y = 600 - row * pitch;
        content.push_str(&format!(
            "BT\n/F1 12 Tf\n56 {y} Td\n({label}) Tj\nET\nBT\n/F1 12 Tf\n380 {y} Td\n({value}) Tj\nET\n"
        ));
    }
    pdf_with(&content)
}

#[test]
fn rows_of_labels_and_values_are_separate_blocks_not_paragraphs() {
    // Found on a real receipt: its rows are set at an even two ems, so the
    // labels merged into one "paragraph" and the values into another, and
    // retyping "Fee" re-flowed all four labels into one sentence.
    for pitch in [26, 20] {
        let document = open(&label_value_rows(pitch));
        let blocks = document.pdf_text_blocks(0).unwrap();
        let texts: Vec<&str> = blocks.iter().map(|block| block.text.as_str()).collect();
        assert_eq!(
            blocks.len(),
            8,
            "rows {pitch}pt apart are eight cells: {texts:?}"
        );
        for cell in ["Transaction Type", "Fee", "Transfer to Bank", "10.00"] {
            assert!(
                texts.contains(&cell),
                "{cell:?} is its own block: {texts:?}"
            );
        }
    }
}

#[test]
fn moving_a_block_does_not_rewrap_it() {
    // Found on the emulator: dragging "Transaction Receipt" down one line
    // landed it as two lines. The producer set the two words closer together
    // than a full space, so the text measured wider than its own box and
    // wrapped on a move that changed only its position.
    //
    // Where the first word ends is read from the engine rather than worked out
    // from font metrics by hand: a guess that is a point off puts the gap under
    // the word-space threshold, the words read as one, and the test proves
    // nothing.
    let first = open(&pdf_with(
        "BT\n/F1 15 Tf\n400 700 Td\n(Transaction) Tj\nET\n",
    ));
    let first_word = first.pdf_text_blocks(0).unwrap().remove(0);
    // Just over the 0.2em a gap needs to read as a space at 15pt, and well
    // under a real space.
    let second_word = first_word.bounds.left + first_word.bounds.width + 3.4;
    let mut document = open(&pdf_with(&format!(
        "BT\n/F1 15 Tf\n400 700 Td\n(Transaction) Tj\nET\n\
         BT\n/F1 15 Tf\n{second_word} 700 Td\n(Receipt) Tj\nET\n"
    )));
    let block = document.pdf_text_blocks(0).unwrap().remove(0);
    assert_eq!(
        block.text, "Transaction Receipt",
        "precondition: the narrow gap reads as a space"
    );
    assert_eq!(
        block.lines.len(),
        1,
        "precondition: one line before the move"
    );

    let moved = PdfCanvasBounds {
        top: block.bounds.top + 20.0,
        ..block.bounds
    };
    document
        .move_pdf_text_block(block.element_ids.clone(), moved)
        .expect("move");
    let after = document.pdf_text_blocks(0).unwrap().remove(0);
    assert_eq!(after.text, "Transaction Receipt");
    assert_eq!(after.lines.len(), 1, "a move is not a re-wrap: {after:#?}");
    assert!((after.bounds.top - moved.top).abs() < 1.0, "it did move");

    // A paragraph keeps its lines too.
    let mut document = open(&word_by_word_paragraph());
    let paragraph = document.pdf_text_blocks(0).unwrap().remove(0);
    let moved = PdfCanvasBounds {
        top: paragraph.bounds.top + 30.0,
        ..paragraph.bounds
    };
    document
        .move_pdf_text_block(paragraph.element_ids.clone(), moved)
        .expect("move paragraph");
    let after = document.pdf_text_blocks(0).unwrap().remove(0);
    assert_eq!(after.text, PARAGRAPH);
    assert_eq!(after.lines.len(), paragraph.lines.len());
}

/// Moving a paragraph is one step, and undoing it puts the paragraph back
/// where it was drawn, not merely back to its old text.
#[test]
fn undoing_a_move_puts_the_paragraph_back() {
    let mut document = open(&word_by_word_paragraph());
    let before = document.pdf_text_blocks(0).unwrap().remove(0);
    let moved = PdfCanvasBounds {
        left: before.bounds.left + 25.0,
        top: before.bounds.top + 40.0,
        ..before.bounds
    };
    document
        .move_pdf_text_block(before.element_ids.clone(), moved)
        .expect("move");
    let carried = document.pdf_text_blocks(0).unwrap().remove(0);
    assert!(
        (carried.bounds.left - moved.left).abs() < 1.0
            && (carried.bounds.top - moved.top).abs() < 1.0,
        "precondition: it moved, to {:?}",
        carried.bounds
    );

    document.undo_pdf_canvas().expect("undo the move");
    let back = document.pdf_text_blocks(0).unwrap().remove(0);
    assert_eq!(back.text, before.text);
    assert!(
        (back.bounds.left - before.bounds.left).abs() < 1.0
            && (back.bounds.top - before.bounds.top).abs() < 1.0,
        "undo left it at {:?}, not back at {:?}",
        back.bounds,
        before.bounds
    );
}

#[test]
fn a_double_spaced_paragraph_is_still_one_block() {
    let lines = [
        "This agreement is made between the parties named below and",
        "takes effect on the date on which the last of them signs it",
        "in front of a witness.",
    ];
    let mut content = String::from("BT\n/F1 12 Tf\n72 700 Td\n");
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            content.push_str("0 -28 Td\n");
        }
        content.push_str(&format!("({line}) Tj\n"));
    }
    content.push_str("ET\n");
    let document = open(&pdf_with(&content));
    let blocks = document.pdf_text_blocks(0).unwrap();
    assert_eq!(blocks.len(), 1, "one paragraph: {blocks:#?}");
    assert_eq!(blocks[0].text, lines.join(" "));
}

/// The first block whose text is `text`.
fn block_named(document: &Document, text: &str) -> one_pdf::codec::pdf::blocks::PdfTextBlock {
    document
        .pdf_text_blocks(0)
        .unwrap()
        .into_iter()
        .find(|block| block.text == text)
        .unwrap_or_else(|| panic!("no block reads {text:?}"))
}

#[test]
fn a_logos_initials_are_not_read_into_the_address_beside_them() {
    // Found auditing an invoice: a logo's "NB" sat on the baseline of the
    // address beside it, joined that line, and an unchanged rewrite of the
    // address set the logo's letters into it.
    let document = open(&pdf_with(
        "BT\n/F2 20 Tf\n42 700 Td\n(NB) Tj\nET\n\
         BT\n/F1 8 Tf\n80 706 Td\n(14 Adeola Odeku Street) Tj\nET\n\
         BT\n/F1 8 Tf\n80 697 Td\n(Lagos 101241, Nigeria) Tj\nET\n",
    ));
    let blocks = document.pdf_text_blocks(0).unwrap();
    let texts: Vec<&str> = blocks.iter().map(|block| block.text.as_str()).collect();
    assert!(
        texts.contains(&"NB"),
        "the initials are a block of their own: {texts:?}"
    );
    assert!(
        texts
            .iter()
            .all(|text| *text == "NB" || !text.contains("NB")),
        "and no other block reads them: {texts:?}"
    );
}

#[test]
fn an_items_note_in_another_style_is_not_part_of_its_name() {
    // Found auditing an invoice: the grey italic note under a line item's name
    // merged with it, so the name was edited in the note's grey italic.
    let document = open(&pdf_with(
        "BT\n/F1 9 Tf\n0 g\n72 700 Td\n(Ergonomic office chair, mesh back) Tj\nET\n\
         BT\n/F2 8 Tf\n0.53 g\n72 689 Td\n(Model EC-440, black) Tj\nET\n",
    ));
    let texts: Vec<String> = document
        .pdf_text_blocks(0)
        .unwrap()
        .into_iter()
        .map(|block| block.text)
        .collect();
    assert_eq!(
        texts,
        vec!["Ergonomic office chair, mesh back", "Model EC-440, black"]
    );
}

#[test]
fn rewriting_some_blocks_does_not_regroup_the_others() {
    // Found auditing an invoice: three address columns side by side. Each line
    // shares its row with the other columns, which keeps the lines apart, until
    // the first two columns were rewritten, stopped counting as evidence, and
    // the third column's lines merged into one block between two edits.
    let columns = [
        (
            40,
            [
                "Harbourline Logistics Plc",
                "Plot 7, Creek Road, Apapa",
                "Lagos, Nigeria",
            ],
        ),
        (
            220,
            [
                "Harbourline Warehouse 3",
                "KM 12 Badagry Expressway",
                "Ojo, Lagos",
            ],
        ),
        (
            400,
            [
                "Terms: Net 30",
                "Currency: NGN",
                "Account manager: T. Okonkwo",
            ],
        ),
    ];
    let mut content = String::new();
    for (x, lines) in columns {
        for (row, line) in lines.iter().enumerate() {
            let y = 700 - row * 11;
            content.push_str(&format!("BT\n/F1 8 Tf\n{x} {y} Td\n({line}) Tj\nET\n"));
        }
    }
    let mut document = open(&pdf_with(&content));
    let before = document.pdf_text_blocks(0).unwrap();
    let third = |blocks: &[one_pdf::codec::pdf::blocks::PdfTextBlock]| -> Vec<String> {
        blocks
            .iter()
            .filter(|block| block.bounds.left >= 390.0)
            .map(|block| block.text.clone())
            .collect()
    };
    let third_before = third(&before);
    for block in before.iter().filter(|block| block.bounds.left < 390.0) {
        document
            .replace_pdf_text_block(block.element_ids.clone(), block.text.clone())
            .expect("rewrite");
    }
    let after = document.pdf_text_blocks(0).unwrap();
    assert_eq!(
        third(&after),
        third_before,
        "the third column reads the same after the first two were edited"
    );
    for block in before.iter().filter(|block| block.bounds.left >= 390.0) {
        document
            .replace_pdf_text_block(block.element_ids.clone(), block.text.clone())
            .expect("the ids a block was selected with still name it");
    }
}

#[test]
fn deliberate_line_breaks_are_kept_when_a_block_is_rewritten() {
    // Found auditing an invoice: bank details, one fact to a line, came back
    // from an unchanged rewrite run together as a paragraph, because every
    // join between lines was read as a wrap.
    let lines = [
        "Bank: Zenith Bank Plc",
        "Account name: Northbridge Supplies Ltd",
        "Account no: 1014 2297 83",
    ];
    let mut content = String::new();
    for (row, line) in lines.iter().enumerate() {
        let y = 700 - row * 10;
        content.push_str(&format!("BT\n/F1 8 Tf\n72 {y} Td\n({line}) Tj\nET\n"));
    }
    let mut document = open(&pdf_with(&content));
    let block = document.pdf_text_blocks(0).unwrap().remove(0);
    assert_eq!(block.text, lines.join("\n"));
    document
        .replace_pdf_text_block(block.element_ids.clone(), block.text.clone())
        .expect("rewrite");
    let reopened = open(&document.encode().expect("save"));
    let after = reopened.pdf_text_blocks(0).unwrap().remove(0);
    assert_eq!(after.text, lines.join("\n"));
    assert_eq!(after.lines.len(), 3);
}

#[test]
fn a_column_of_prices_is_right_aligned_and_quantities_are_centred() {
    // Found auditing an invoice: unit prices in a right-aligned column read as
    // left-aligned, so a longer price retyped grew into the next column.
    // Half an em per glyph at 8pt is what extraction measures a standard face
    // with no widths at, so these right edges and centres line up exactly.
    let rows = [
        ("24", "145,000.00"),
        ("12", "389,500.00"),
        ("6", "65,000.00"),
        ("1", "120,000.00"),
    ];
    let mut content = String::new();
    for (row, (quantity, price)) in rows.iter().enumerate() {
        let y = 700 - row * 15;
        let quantity_x = 350.0 - quantity.len() as f64 * 2.0;
        let price_x = 440.0 - price.len() as f64 * 4.0;
        content.push_str(&format!(
            "BT\n/F1 8 Tf\n{quantity_x} {y} Td\n({quantity}) Tj\nET\n\
             BT\n/F1 8 Tf\n{price_x} {y} Td\n({price}) Tj\nET\n"
        ));
    }
    let document = open(&pdf_with(&content));
    let blocks = document.pdf_text_blocks(0).unwrap();
    assert_eq!(blocks.len(), 8, "eight cells");
    for block in &blocks {
        let expected = if block.text.contains(',') {
            PdfTextAlignment::Right
        } else {
            PdfTextAlignment::Center
        };
        assert_eq!(block.alignment, expected, "{:?}", block.text);
    }
}

#[test]
fn two_lines_ending_at_one_edge_are_right_aligned_not_indented() {
    // A receipt's recipient: a name over an account, set against the right,
    // was read as a left-aligned paragraph with its first line indented.
    let (name, account) = ("ADA EZE", "Moniepoint | 8123456789");
    let right = 540.0;
    let content = format!(
        "BT\n/F1 9 Tf\n{} 700 Td\n({name}) Tj\nET\nBT\n/F1 9 Tf\n{} 689 Td\n({account}) Tj\nET\n",
        right - name.len() as f64 * 4.5,
        right - account.len() as f64 * 4.5
    );
    let document = open(&pdf_with(&content));
    let block = document.pdf_text_blocks(0).unwrap().remove(0);
    assert_eq!(block.alignment, PdfTextAlignment::Right);
    assert_eq!(block.text, format!("{name}\n{account}"));
}

#[test]
fn retyping_one_cell_of_a_column_does_not_realign_the_cell_above_it() {
    // Found replaying edits to a scanned receipt: a heading ending at the right
    // margin shares its left edge with the line under it, which says the two
    // are set to the left. Once that line was retyped it stopped counting as
    // evidence, and the untouched heading turned right-aligned, so the next
    // edit to it would have grown to the left instead of the right.
    let content =
        "BT\n/F1 10 Tf\n72 760 Td\n(A left-aligned line puts the margin at an inch.) Tj\nET\n\
                   BT\n/F1 15 Tf\n397.5 700 Td\n(Transaction Receipt) Tj\nET\n\
                   BT\n/F1 13 Tf\n397.5 675 Td\n(PalmPay | 8141883522) Tj\nET\n";
    let mut document = open(&pdf_with(content));
    assert_eq!(
        block_named(&document, "Transaction Receipt").alignment,
        PdfTextAlignment::Left,
        "precondition: the column's shared left edge says left"
    );
    let account = block_named(&document, "PalmPay | 8141883522");
    document
        .replace_pdf_text_block(
            account.element_ids.clone(),
            "PalmPay | 8141883523".to_string(),
        )
        .expect("rewrite");
    assert_eq!(
        block_named(&document, "Transaction Receipt").alignment,
        PdfTextAlignment::Left
    );
}

#[test]
fn rewriting_a_right_aligned_line_keeps_its_right_edge() {
    // Found auditing an invoice: an unchanged rewrite of "INVOICE", set against
    // the right margin, came back a few points further right, because its
    // frame was widened from the left to fit the measured text.
    let measure = |word: &str| {
        let document = open(&pdf_with(&format!(
            "BT\n/F1 15 Tf\n300 700 Td\n({word}) Tj\nET\n"
        )));
        document.pdf_text_blocks(0).unwrap().remove(0).bounds.width
    };
    let right = 540.0;
    let receipt_x = right - measure("Receipt");
    // Closer than a space, so the rewrite measures the text wider than its box.
    let transaction_x = receipt_x - 3.4 - measure("Transaction");
    let mut document = open(&pdf_with(&format!(
        "BT\n/F1 10 Tf\n72 760 Td\n(A left-aligned line puts the margin at an inch.) Tj\nET\n\
         BT\n/F1 15 Tf\n{transaction_x} 700 Td\n(Transaction) Tj\nET\n\
         BT\n/F1 15 Tf\n{receipt_x} 700 Td\n(Receipt) Tj\nET\n"
    )));
    let block = block_named(&document, "Transaction Receipt");
    assert_eq!(block.alignment, PdfTextAlignment::Right, "precondition");
    document
        .replace_pdf_text_block(block.element_ids.clone(), block.text.clone())
        .expect("rewrite");
    let after = block_named(&document, "Transaction Receipt");
    let (before_right, after_right) = (
        block.bounds.left + block.bounds.width,
        after.bounds.left + after.bounds.width,
    );
    assert!(
        (after_right - before_right).abs() < 0.5,
        "right edge moved from {before_right} to {after_right}"
    );
}

/// A standard-face font object whose every glyph is half an em wide.
fn half_em_font(base: &str) -> Vec<u8> {
    format!(
        "<< /Type /Font /Subtype /Type1 /BaseFont /{base} /Encoding /WinAnsiEncoding \
         /FirstChar 32 /LastChar 255 /Widths [{}] >>",
        vec!["500"; 224].join(" ")
    )
    .into_bytes()
}

/// A standard-face font object, with every glyph from space to tilde `width`
/// thousandths wide when a width is given.
fn font_object(base: &str, width: Option<u32>) -> Vec<u8> {
    let widths = width
        .map(|width| {
            format!(
                " /FirstChar 32 /LastChar 126 /Widths [{}]",
                vec![width.to_string(); 95].join(" ")
            )
        })
        .unwrap_or_default();
    format!(
        "<< /Type /Font /Subtype /Type1 /BaseFont /{base} /Encoding /WinAnsiEncoding{widths} >>"
    )
    .into_bytes()
}

#[test]
fn a_label_with_its_value_in_another_face_is_one_line_of_a_list() {
    // Found auditing an invoice: bank details with their numbers in a
    // monospaced face. "SWIFT: ZEIBNGLA" is mostly its value, so it read as a
    // line of another kind and the details split into two blocks.
    let rows = [
        ("Account name: ", "Northbridge Supplies Ltd", "F1"),
        ("Account no: ", "1014 2297 83", "F4"),
        ("Sort code: ", "057150013", "F4"),
        ("SWIFT: ", "ZEIBNGLA", "F4"),
    ];
    let mut content = String::new();
    for (row, (label, value, face)) in rows.iter().enumerate() {
        let y = 700 - row * 10;
        content.push_str(&format!(
            "BT\n/F1 8 Tf\n72 {y} Td\n({label}) Tj\n/{face} 8 Tf\n({value}) Tj\nET\n"
        ));
    }
    let document = open(&pdf_with_parts(
        &content,
        "/F4 7 0 R",
        "",
        &[font_object("Courier", None)],
    ));
    let blocks = document.pdf_text_blocks(0).unwrap();
    let expected = rows
        .iter()
        .map(|(label, value, _)| format!("{label}{value}"))
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(blocks.len(), 1, "one list of details: {blocks:#?}");
    assert_eq!(blocks[0].text, expected);
}

#[test]
fn a_line_that_opens_with_a_label_starts_a_new_line_of_a_list() {
    // Lines of nearly one length leave no room to judge a break by. A line
    // that opens with a label is the next fact of a list all the same.
    let lines = [
        "Account no: 1014 2297 83",
        "Sort code: 057150013X",
        "SWIFT: ZEIBNGLA00",
    ];
    let mut content = String::new();
    for (row, line) in lines.iter().enumerate() {
        let y = 700 - row * 10;
        content.push_str(&format!("BT\n/F1 8 Tf\n72 {y} Td\n({line}) Tj\nET\n"));
    }
    let document = open(&pdf_with(&content));
    let block = document.pdf_text_blocks(0).unwrap().remove(0);
    assert_eq!(block.text, lines.join("\n"));
}

#[test]
fn two_centred_lines_are_centred_not_indented() {
    // Found auditing an invoice: a signature's caption over a longer name,
    // both centred, read as a left-aligned paragraph with its first line
    // indented, and the break between them as a wrap.
    let (caption, name) = ("Authorised signature", "Tunde Okonkwo, Finance Director");
    let centre = 450.0;
    let content = format!(
        "BT\n/F1 8 Tf\n{} 700 Td\n({caption}) Tj\nET\nBT\n/F1 8 Tf\n{} 690 Td\n({name}) Tj\nET\n",
        centre - caption.len() as f64 * 2.0,
        centre - name.len() as f64 * 2.0
    );
    let document = open(&pdf_with(&content));
    let block = document.pdf_text_blocks(0).unwrap().remove(0);
    assert_eq!(block.alignment, PdfTextAlignment::Center);
    assert_eq!(block.text, format!("{caption}\n{name}"));
}

#[test]
fn a_trailing_space_does_not_push_right_aligned_text_right() {
    // Found auditing a Word invoice: "INVOICE" drawn with a space after it was
    // boxed to the end of the space, so an unchanged rewrite set the word a
    // space further right than it had been.
    let ink = open(&pdf_with("BT\n/F1 15 Tf\n300 700 Td\n(INVOICE) Tj\nET\n"))
        .pdf_text_blocks(0)
        .unwrap()
        .remove(0)
        .bounds
        .width;
    let right = 540.0;
    let mut document = open(&pdf_with(&format!(
        "BT\n/F1 10 Tf\n72 760 Td\n(A left-aligned line puts the margin at an inch.) Tj\nET\n\
         BT\n/F1 15 Tf\n{} 700 Td\n(INVOICE ) Tj\nET\n",
        right - ink
    )));
    let block = block_named(&document, "INVOICE");
    assert_eq!(block.alignment, PdfTextAlignment::Right, "precondition");
    document
        .replace_pdf_text_block(block.element_ids.clone(), block.text.clone())
        .expect("rewrite");
    let after = block_named(&document, "INVOICE");
    let after_right = after.bounds.left + after.bounds.width;
    assert!(
        (after_right - right).abs() < 0.5,
        "the word's right edge was {right} and is now {after_right}"
    );
}

#[test]
fn a_paragraph_opening_with_a_bold_word_is_not_widened_by_an_unchanged_rewrite() {
    // Found auditing an invoice: "Notes." in bold at the start of a paragraph
    // made every character on its line measure bold, the paragraph measured
    // wider than its box, and an unchanged rewrite re-flowed it into the box
    // beside it. The bold face here is 800/1000 wide, the body 500/1000.
    let content = "BT\n/F3 9 Tf\n72 700 Td\n(Notes. ) Tj\n/F1 9 Tf\n\
                   (Thank you for your business, and please quote the) Tj\nET\n\
                   BT\n/F1 9 Tf\n72 689 Td\n(invoice number on every payment you make to us now.) Tj\nET\n";
    let mut document = open(&pdf_with_parts(
        content,
        "/F3 7 0 R",
        "",
        &[font_object("Helvetica-Bold", Some(800))],
    ));
    let block = document.pdf_text_blocks(0).unwrap().remove(0);
    assert_eq!(block.lines.len(), 2, "precondition: {block:#?}");
    document
        .replace_pdf_text_block(block.element_ids.clone(), block.text.clone())
        .expect("rewrite");
    let after = document.pdf_text_blocks(0).unwrap().remove(0);
    assert_eq!(after.text, block.text);
    assert_eq!(after.lines.len(), 2, "not re-flowed: {after:#?}");
    assert!(
        (after.bounds.width - block.bounds.width).abs() < 1.0,
        "width was {} and is now {}",
        block.bounds.width,
        after.bounds.width
    );
}

#[test]
fn a_centred_line_is_recognised_and_stays_centred_when_it_grows() {
    // One short line, centred on the page: nothing about the line itself says
    // so, which is why the page has to decide.
    let document = open(&pdf_with("BT\n/F1 24 Tf\n252 700 Td\n(Receipt) Tj\nET\n"));
    let block = document.pdf_text_blocks(0).unwrap().remove(0);
    assert_eq!(block.alignment, PdfTextAlignment::Center);

    let mut document = document;
    let centre = block.bounds.left + block.bounds.width / 2.0;
    document
        .replace_pdf_text_block(
            block.element_ids.clone(),
            "Receipt for a payment made today".to_string(),
        )
        .expect("rewrite");
    let grown = document.pdf_text_blocks(0).unwrap().remove(0);
    assert_eq!(grown.lines.len(), 1, "it grew rather than wrapping");
    let moved = (grown.bounds.left + grown.bounds.width / 2.0) - centre;
    assert!(
        moved.abs() < 1.0,
        "it grew from its centre, not its left edge: {moved}"
    );
}

/// A page drawing `content` with `/F3`, a Type3 font in the shape Figma writes
/// one: an identity `/FontMatrix`, so its widths are fractions of an em, glyph
/// names that say nothing, and a `/ToUnicode` map for the text. Every letter is
/// 0.6 wide and the space `space` wide.
fn type3_page(space: f64, content: &str) -> Vec<u8> {
    let characters = [
        (32, ' '),
        (45, '-'),
        (52, '4'),
        (56, '8'),
        (67, 'C'),
        (75, 'K'),
        (77, 'M'),
        (89, 'Y'),
    ];
    let names: String = characters
        .iter()
        .map(|(code, _)| format!("/g{code} 8 0 R "))
        .collect();
    let differences: String = characters
        .iter()
        .map(|(code, _)| format!("{code} /g{code} "))
        .collect();
    let mappings: String = characters
        .iter()
        .map(|(code, text)| format!("<{code:02X}> <{:04X}> ", *text as u32))
        .collect();
    let widths = std::iter::once(space.to_string())
        .chain(std::iter::repeat_n("0.6".to_string(), 57))
        .collect::<Vec<_>>()
        .join(" ");
    let font = format!(
        "<< /Type /Font /Subtype /Type3 /FontMatrix [1 0 0 1 0 0] /FontBBox [0 0 1 1] \
         /FirstChar 32 /LastChar 89 /Widths [{widths}] /CharProcs << {names}>> \
         /Encoding << /Type /Encoding /Differences [{differences}] >> /ToUnicode 9 0 R \
         /Resources << >> >>"
    );
    let glyph = stream("", "0.6 0 d0 0 0 m 0.5 0 l 0.5 0.7 l 0 0.7 l f");
    let to_unicode = stream(
        "",
        &format!(
            "/CIDInit /ProcSet findresource begin 12 dict begin begincmap \
             1 begincodespacerange <00> <FF> endcodespacerange \
             {} beginbfchar {mappings}endbfchar endcmap end end",
            characters.len()
        ),
    );
    pdf_with_parts(
        content,
        "/F3 7 0 R",
        "",
        &[font.into_bytes(), glyph, to_unicode],
    )
}

#[test]
fn a_type3_font_is_read_in_its_own_glyph_space() {
    // Figma draws its text in Type3 fonts with an identity `/FontMatrix`, so
    // their widths are fractions of an em (0.6), not thousandths (600). Read
    // as thousandths, every letter sat within a point of the first and a
    // kerning adjustment moved "48" in front of "CMYK": the user's brand sheet
    // read "- 48, 55, 0, 0CMYK".
    let document = open(&type3_page(
        0.6,
        "BT\n16 0 0 16 72 700 Tm\n/F3 1 Tf\n[ (CMYK) ( ) (-) ( ) 20 (48) ] TJ\nET\n",
    ));
    let blocks = document.pdf_text_blocks(0).expect("blocks");
    assert_eq!(blocks.len(), 1, "{blocks:#?}");
    assert_eq!(blocks[0].text, "CMYK - 48");
    // Nine letters of 0.6 em at 16 points, less the 0.02 em kerning.
    let width = blocks[0].bounds.width;
    assert!(
        (80.0..=92.0).contains(&width),
        "the line is {width} points wide"
    );
}

#[test]
fn a_space_no_wider_than_a_letter_gap_is_written_so_it_reads_back() {
    // A rewrite sets each word where it goes and leaves the space between
    // them as a gap, which reads as a space only when it is wider than a gap
    // between letters, a fifth of an em. Figma's Manrope sets its space
    // exactly that wide, condensed faces narrower: "Royal Fuchsia" read back
    // "RoyalFuchsia" after any retype.
    let mut document = open(&type3_page(
        0.18,
        "BT\n24 0 0 24 72 700 Tm\n/F3 1 Tf\n[ (CMYK 48) ] TJ\nET\n",
    ));
    let block = document.pdf_text_blocks(0).unwrap().remove(0);
    assert_eq!(block.text, "CMYK 48");
    document
        .replace_pdf_text_block(block.element_ids.clone(), "CMYK 48 YMCK".to_string())
        .expect("retype");
    let texts = |document: &Document| -> Vec<String> {
        document
            .pdf_text_blocks(0)
            .unwrap()
            .into_iter()
            .map(|block| block.text)
            .collect()
    };
    assert_eq!(
        texts(&document),
        ["CMYK 48 YMCK"],
        "straight after the edit"
    );
    let reopened = open(&document.encode().expect("save"));
    assert_eq!(texts(&reopened), ["CMYK 48 YMCK"], "after a save");
}

#[test]
fn a_space_drawn_squeezed_is_still_a_space_after_a_retype() {
    // The IRS's W-9 draws the space in "* Note:" at half its width, before a
    // bold "Note:". A retype keeps that width for the space, and the gap it
    // leaves is narrower than any reader takes for a word break: every note
    // read "*Note:" after it.
    // Helvetica with the widths it declares there: a space is 278 thousandths.
    let widths: Vec<String> = (32u8..=126)
        .map(|code| match code {
            b' ' => "278",
            b'*' => "389",
            b':' => "278",
            b'i' | b'l' => "222",
            _ => "556",
        })
        .map(str::to_string)
        .collect();
    let font = format!(
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding \
         /FirstChar 32 /LastChar 126 /Widths [{}] >>",
        widths.join(" ")
    );
    let mut document = open(&pdf_with_parts(
        "BT\n/F3 8 Tf\n72 700 Td\n(*) Tj\n50 Tz\n( ) Tj\n100 Tz\n/F2 8 Tf\n(Note:) Tj\n\
         /F3 8 Tf\n( the grantor must sign) Tj\nET\n",
        "/F3 7 0 R",
        "",
        &[font.into_bytes()],
    ));
    let block = document.pdf_text_blocks(0).unwrap().remove(0);
    assert_eq!(block.text, "* Note: the grantor must sign");
    document
        .replace_pdf_text_block(block.element_ids.clone(), block.text.clone())
        .expect("retype");
    let text = document.pdf_text_blocks(0).unwrap().remove(0).text;
    assert_eq!(
        text, "* Note: the grantor must sign",
        "straight after the edit"
    );
    let reopened = open(&document.encode().expect("save"));
    let text = reopened.pdf_text_blocks(0).unwrap().remove(0).text;
    assert_eq!(text, "* Note: the grantor must sign", "after a save");
}

#[test]
fn a_word_wider_than_its_box_keeps_the_retyped_block_together() {
    // The W-9 sets a "–" in the narrow gap between the boxes of a taxpayer
    // number. Retyped longer, the text wraps in that gap, and a word wider
    // than it stands out of it. The block's stored frame then held less than
    // its own runs, so it was read as a frame the page had moved out from
    // under: the block fell apart, its dash read as a list marker.
    let mut document = open(&pdf_with(
        "0 0 0 RG 0.5 w\n80 690 18 18 re S\n108 690 18 18 re S\n\
         BT\n/F1 8 Tf\n100 696 Td\n(\\226) Tj\nET\n\
         BT\n/F1 8 Tf\n72 650 Td\n(Employer identification number) Tj\nET\n",
    ));
    let dash = document
        .pdf_text_blocks(0)
        .unwrap()
        .into_iter()
        .find(|block| block.text == "\u{2013}")
        .expect("the dash");
    document
        .replace_pdf_text_block(dash.element_ids.clone(), "\u{2013} overflowing".to_string())
        .expect("retype");
    let texts = |document: &Document| -> Vec<String> {
        document
            .pdf_text_blocks(0)
            .unwrap()
            .into_iter()
            .map(|block| block.text)
            .collect()
    };
    assert!(
        texts(&document).contains(&"\u{2013} overflowing".to_string()),
        "straight after the edit: {:?}",
        texts(&document)
    );
    let reopened = open(&document.encode().expect("save"));
    assert!(
        texts(&reopened).contains(&"\u{2013} overflowing".to_string()),
        "after a save: {:?}",
        texts(&reopened)
    );
}

#[test]
fn a_line_of_short_words_drawn_a_word_at_a_time_keeps_its_spaces() {
    // "for . . . x", one run a word: four of its five runs are a letter long,
    // which is what a line drawn a glyph at a time looks like too. The gaps
    // between them were taken for letters set apart, and it read "for...x".
    // Helvetica at 8 points, with the widths it declares: a space and a full
    // stop are 2.224 points wide, "for" 9.336, so each word starts a space
    // after the last one ends.
    let widths: Vec<&str> = (32u8..=126)
        .map(|code| match code {
            b' ' | b'.' | b'f' => "278",
            b'r' => "333",
            b'x' => "500",
            _ => "556",
        })
        .collect();
    let font = format!(
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding \
         /FirstChar 32 /LastChar 126 /Widths [{}] >>",
        widths.join(" ")
    );
    let document = open(&pdf_with_parts(
        "BT\n/F3 8 Tf\n72 700 Td\n(for) Tj\n11.56 0 Td\n(.) Tj\n4.448 0 Td\n(.) Tj\n\
         4.448 0 Td\n(.) Tj\n4.448 0 Td\n(x) Tj\nET\n",
        "/F3 7 0 R",
        "",
        &[font.into_bytes()],
    ));
    let texts: Vec<String> = document
        .pdf_text_blocks(0)
        .unwrap()
        .into_iter()
        .map(|block| block.text)
        .collect();
    assert_eq!(texts, ["for . . . x"]);
}

#[test]
fn a_retyped_line_of_one_letter_words_keeps_its_spaces() {
    // A line with nothing but one-letter words, ". . . . x", is drawn a word
    // at a time by a rewrite and cannot be told from a line drawn a glyph at
    // a time with its letters spaced a space apart. The rewrite draws its
    // spaces, so it reads back as typed.
    let mut document = open(&pdf_with("BT\n/F1 8 Tf\n72 700 Td\n(Total) Tj\nET\n"));
    let block = document.pdf_text_blocks(0).unwrap().remove(0);
    document
        .replace_pdf_text_block(block.element_ids.clone(), ". . . . x".to_string())
        .expect("retype");
    let texts = |document: &Document| -> Vec<String> {
        document
            .pdf_text_blocks(0)
            .unwrap()
            .into_iter()
            .map(|block| block.text)
            .collect()
    };
    assert_eq!(texts(&document), [". . . . x"], "straight after the edit");
    let reopened = open(&document.encode().expect("save"));
    assert_eq!(texts(&reopened), [". . . . x"], "after a save");
}
