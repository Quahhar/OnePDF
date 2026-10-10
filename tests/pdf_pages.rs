//! Turning, extracting and splitting pages.

use one_pdf::codec::pdf::raster::render_page;
use one_pdf::codec::FormatId;
use one_pdf::core::convert::{extract_pdf_pages, split_pdf_pages};
use one_pdf::core::document::Document;

fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|error| panic!("missing fixture {path}: {error}"))
}

#[test]
fn a_page_can_be_turned_and_the_turn_reaches_the_file() {
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    let before = document.pdf_canvas_page(0).expect("page").clone();
    assert_eq!(before.rotate, 0);

    document.rotate_pdf_canvas_page(0, 90).expect("turn it");
    let after = document.pdf_canvas_page(0).expect("page");
    assert_eq!(after.rotate, 90);
    // A quarter turn swaps what the page measures on screen. Without this,
    // everything positioned on the page lands off the side of it.
    assert_eq!((after.width, after.height), (before.height, before.width));

    let saved = document.encode().expect("save");
    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    assert_eq!(reopened.pdf_canvas_page(0).expect("page").rotate, 90);

    // And the renderer, which knows nothing of Titan's model, must agree ,
    // a turned page comes out landscape.
    let drawn = render_page(&saved, 0, 1.0).expect("render");
    assert!(
        drawn.width > drawn.height,
        "the turned page did not render landscape: {}x{}",
        drawn.width,
        drawn.height
    );
}

#[test]
fn turning_accumulates_and_normalises() {
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    document.rotate_pdf_canvas_page(0, 270).expect("turn");
    document.rotate_pdf_canvas_page(0, 180).expect("turn again");
    // 270 + 180 = 450, which is 90. A reader given 450 either ignores it or
    // calls the file broken, so it must never be written.
    assert_eq!(document.pdf_canvas_page(0).expect("page").rotate, 90);

    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    document.rotate_pdf_canvas_page(0, -90).expect("turn back");
    assert_eq!(document.pdf_canvas_page(0).expect("page").rotate, 270);
}

#[test]
fn a_turn_that_is_not_a_quarter_is_refused() {
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    let error = document
        .rotate_pdf_canvas_page(0, 45)
        .expect_err("a PDF page cannot be turned by 45 degrees");
    assert!(error.to_string().contains("quarter turns"), "{error}");
}

#[test]
fn a_page_can_be_turned_where_a_resize_is_refused() {
    // The point of turning being a page-dictionary change rather than a content
    // rewrite. A scanned page that came out of the feeder sideways is exactly
    // the page that carries the boxes and annotations a resize cannot survive.
    let mut document =
        Document::open(&fixture("titan-pieceinfo.pdf"), FormatId::Pdf).expect("open");
    assert!(
        document.resize_pdf_canvas_page(0, 595.0, 842.0).is_err(),
        "this fixture is here because its content cannot be replaced"
    );
    document
        .rotate_pdf_canvas_page(0, 90)
        .expect("turning it changes no content, so it is allowed");
    document.encode().expect("and it saves");
}

#[test]
fn pages_can_be_extracted_into_a_smaller_document() {
    let original = fixture("titan-sample.pdf");
    let all = Document::open(&original, FormatId::Pdf).expect("open");
    assert_eq!(all.pdf_canvas_pages().expect("pages").len(), 3);
    let second_page_text = all.pdf_canvas_page(1).expect("page").text().to_string();

    let extracted = extract_pdf_pages(&original, &[1]).expect("extract page 2");
    let document = Document::open(&extracted, FormatId::Pdf).expect("reopen");
    assert_eq!(document.pdf_canvas_pages().expect("pages").len(), 1);
    assert_eq!(
        document.pdf_canvas_page(0).expect("page").text(),
        second_page_text,
        "the wrong page was kept"
    );
}

#[test]
fn extraction_is_a_source_order_set_selection() {
    let original = fixture("titan-sample.pdf");
    let source = Document::open(&original, FormatId::Pdf).expect("open");
    let expected = [
        source
            .pdf_canvas_page(0)
            .expect("page 1")
            .text()
            .to_string(),
        source
            .pdf_canvas_page(2)
            .expect("page 3")
            .text()
            .to_string(),
    ];

    let extracted = extract_pdf_pages(&original, &[2, 0, 2]).expect("extract");
    let reopened = Document::open(&extracted, FormatId::Pdf).expect("reopen");
    let actual: Vec<String> = reopened
        .pdf_canvas_pages()
        .expect("pages")
        .iter()
        .map(|page| page.text().to_string())
        .collect();
    assert_eq!(actual, expected);
}

#[test]
fn splitting_gives_one_file_per_page_and_loses_nothing() {
    let original = fixture("titan-sample.pdf");
    let whole = Document::open(&original, FormatId::Pdf).expect("open");
    let expected: Vec<String> = whole
        .pdf_canvas_pages()
        .expect("pages")
        .iter()
        .map(|page| page.text().to_string())
        .collect();

    let parts = split_pdf_pages(&original).expect("split");
    assert_eq!(parts.len(), expected.len());
    for (index, part) in parts.iter().enumerate() {
        let document = Document::open(part, FormatId::Pdf).expect("each part reopens");
        assert_eq!(document.pdf_canvas_pages().expect("pages").len(), 1);
        assert_eq!(
            document.pdf_canvas_page(0).expect("page").text(),
            expected[index],
            "part {index} holds the wrong page"
        );
    }
}

#[test]
fn extracting_asks_for_a_page_that_exists() {
    let original = fixture("titan-sample.pdf");
    assert!(
        extract_pdf_pages(&original, &[]).is_err(),
        "a PDF must keep at least one page"
    );
    let error = extract_pdf_pages(&original, &[9])
        .expect_err("page 10 of a three-page document does not exist");
    assert!(error.to_string().contains("3 pages"), "{error}");
}

/// Two pages, and an article thread whose beads sit on them: the one thing in
/// a catalogue that still makes a page deletion refuse.
fn threaded() -> Vec<u8> {
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R /Threads [5 0 R] >>",
        "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /B [6 0 R] >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] >>",
        "<< /Type /Thread /F 6 0 R >>",
        "<< /Type /Bead /T 5 0 R /N 6 0 R /V 6 0 R /P 3 0 R /R [0 0 612 792] >>",
    ];
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (index, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n{body}\nendobj\n", index + 1).into_bytes());
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).into_bytes());
    for offset in &offsets {
        out.extend(format!("{offset:010} 00000 n \n").into_bytes());
    }
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1).into_bytes());
    out
}

#[test]
fn extracting_inherits_the_refusals_that_guard_deletion() {
    // Extraction deletes the pages it is not keeping, so a document where a
    // deletion is refused refuses here too, and says the same thing, rather
    // than inventing a second explanation for the same rule. (This used page
    // labels as its example until 2026-10-03, when labels stopped refusing:
    // tests/pdf_page_labels.rs.)
    let error = extract_pdf_pages(&threaded(), &[1])
        .expect_err("an article thread may still lead to the page left out");
    assert!(
        error.to_string().contains("Threads"),
        "the refusal should name the reason deletion is blocked: {error}"
    );
}

#[test]
fn extracting_from_a_labelled_file_keeps_its_labels() {
    let extracted = extract_pdf_pages(&fixture("titan-pagelabels.pdf"), &[0]).expect("labels refuse nothing");
    let reopened = one_pdf::codec::pdf::document::PdfDocument::parse(&extracted).expect("reopen");
    assert!(reopened.catalog().is_some_and(|catalog| catalog.contains("PageLabels")));
}

#[test]
fn extracting_leaves_behind_what_led_to_the_pages_left_out() {
    // Deleting a page by hand refuses while a named destination still leads
    // to it. Choosing the pages to keep is the asking: a destination into a
    // page left out cannot come along, so it goes.
    let original = fixture("titan-dests.pdf");
    let source = Document::open(&original, FormatId::Pdf).expect("open");
    assert!(
        source.pdf_named_destinations().expect("names").iter().any(|name| name.name == "Chapter2"),
        "the fixture names its second page"
    );
    let first = extract_pdf_pages(&original, &[0]).expect("extract the first page");
    let kept = Document::open(&first, FormatId::Pdf).expect("reopen");
    assert_eq!(kept.pdf_canvas_pages().expect("pages").len(), 1);
    assert!(
        kept.pdf_named_destinations().expect("names").iter().all(|name| name.name != "Chapter2"),
        "the name for the page left out went with it"
    );

    let second = extract_pdf_pages(&original, &[1]).expect("extract the named page");
    let kept = Document::open(&second, FormatId::Pdf).expect("reopen");
    assert!(
        kept.pdf_named_destinations()
            .expect("names")
            .iter()
            .any(|name| name.name == "Chapter2" && name.page_index == Some(0)),
        "a name for a page that stays stays, pointing at it"
    );
}
