//! Exporting a formatted document to PDF.

use one_pdf::codec::markdown::to_paragraphs;
use one_pdf::codec::pdf::embed::EmbeddedFont;
use one_pdf::codec::pdf::export::{write_formatted_pdf, write_formatted_pdf_with};
use one_pdf::codec::FormatId;
use one_pdf::core::convert::convert;
use one_pdf::core::document::Document;

/// Reopen the export with Titan's own PDF reader.
///
/// The point of every test here: bytes that Titan's PDF parser cannot read are
/// not a PDF, whatever they look like.
fn reopen(bytes: &[u8]) -> Document {
    Document::open(bytes, FormatId::Pdf).expect("the export is not a readable PDF")
}

fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|error| panic!("missing fixture {path}: {error}"))
}

#[test]
fn a_markdown_document_becomes_a_readable_pdf() {
    let source = "# Quarterly Report\n\nRevenue rose by **12 percent**.\n\n- North\n- South\n";
    let converted =
        convert(source.as_bytes(), FormatId::Markdown, FormatId::Pdf).expect("markdown to pdf");

    let document = reopen(&converted.bytes);
    let text = document.text();
    for expected in ["Quarterly Report", "Revenue rose by", "12 percent", "North"] {
        assert!(
            text.contains(expected),
            "the export lost {expected:?}: {text:?}"
        );
    }
    // The markers must not survive as literal characters.
    assert!(
        !text.contains("**") && !text.contains("# "),
        "Markdown syntax was drawn into the page: {text:?}"
    );
}

#[test]
fn a_heading_is_drawn_larger_and_bolder_than_the_body() {
    // The whole reason for a formatted export rather than a plain-text one. A
    // text dump would put every word at the same size in the same face.
    let paragraphs = to_paragraphs("# Big\n\nsmall\n");
    let bytes = write_formatted_pdf(&paragraphs).expect("export");
    let content = String::from_utf8_lossy(&bytes);

    assert!(
        content.contains("/F2 24 Tf"),
        "the heading is not drawn in bold at heading size: {content}"
    );
    assert!(
        content.contains("/F1 11 Tf"),
        "the body is not drawn in the regular face at body size: {content}"
    );
}

#[test]
fn a_long_document_breaks_into_pages() {
    let source: String = (0..200)
        .map(|line| format!("Paragraph number {line} with enough words to occupy a line.\n\n"))
        .collect();
    let paragraphs = to_paragraphs(&source);
    let bytes = write_formatted_pdf(&paragraphs).expect("export");

    let document = reopen(&bytes);
    let pages = document.pdf_canvas_pages().expect("pages");
    assert!(
        pages.len() > 1,
        "200 paragraphs were squeezed onto {} page(s)",
        pages.len()
    );
    // Content from the end of the document has to have reached the file, not
    // been dropped when the first page filled up.
    assert!(
        document.text().contains("Paragraph number 199"),
        "the last paragraph never reached the file"
    );
}

#[test]
fn a_line_too_long_for_the_page_is_wrapped_rather_than_run_off_it() {
    let long = "word ".repeat(60);
    let paragraphs = to_paragraphs(&long);
    let bytes = write_formatted_pdf(&paragraphs).expect("export");
    let document = reopen(&bytes);

    // Every drawn run must start inside the right margin. A writer that did not
    // wrap would place text at ever-increasing x until it left the page, and
    // the text would still "be there" in the file while being invisible.
    for page in document.pdf_canvas_pages().expect("pages") {
        for element in &page.elements {
            assert!(
                element.bounds.left < 612.0 - 72.0 + 1.0,
                "text was drawn past the right margin at x={}",
                element.bounds.left
            );
        }
    }
}

#[test]
fn an_indented_list_item_is_drawn_indented() {
    let paragraphs = to_paragraphs("- one\n");
    let bytes = write_formatted_pdf(&paragraphs).expect("export");
    let document = reopen(&bytes);
    let element = document
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .first()
        .expect("the item was drawn")
        .clone();
    assert!(
        element.bounds.left > 72.0,
        "the list item is not indented: x={}",
        element.bounds.left
    );
}

#[test]
fn text_no_standard_font_can_draw_is_refused_rather_than_mangled() {
    // The export embeds nothing, so it can only draw what WinAnsi holds.
    // Writing `?` instead would silently destroy the content.
    let paragraphs = to_paragraphs("価格表\n");
    let error = write_formatted_pdf(&paragraphs)
        .expect_err("text the standard fonts cannot draw must be refused");
    assert!(
        !error.to_string().is_empty(),
        "the refusal carries no reason"
    );
}

#[test]
fn a_supplied_font_exports_the_text_the_standard_faces_refused() {
    // The other half of the refusal above: given a font that can draw it, the
    // same text has to come out readable rather than merely not-refused.
    let font = EmbeddedFont::parse(fixture("titan-unicode.ttf")).expect("fixture font parses");
    // CJK, Devanagari, Hebrew and a non-BMP character, all of which the fixture
    // font covers and WinAnsi cannot hold.
    let paragraphs = to_paragraphs("Revenue \u{4E2D}\u{0915}\u{05D0}\u{20BB7}\n");
    let bytes = write_formatted_pdf_with(&paragraphs, Some(&font))
        .expect("a supplied font must export text WinAnsi cannot hold");

    let document = reopen(&bytes);
    let text = document.text();
    for expected in ['\u{4E2D}', '\u{0915}', '\u{05D0}', '\u{20BB7}'] {
        assert!(
            text.contains(expected),
            "{expected:?} did not survive the round trip: {text:?}"
        );
    }
    // Western text still takes a standard face, so choosing a font must not
    // route everything through the embedded one.
    assert!(text.contains("Revenue"), "the ASCII run was lost: {text:?}");
}

#[test]
fn text_the_supplied_font_also_cannot_draw_is_still_refused() {
    // A font is not a licence to mangle: a glyph neither the standard faces nor
    // the chosen font can draw still has to refuse rather than emit `?`.
    let font = EmbeddedFont::parse(fixture("titan-unicode.ttf")).expect("fixture font parses");
    let paragraphs = to_paragraphs("\u{1F600}\n");
    write_formatted_pdf_with(&paragraphs, Some(&font))
        .expect_err("a glyph the chosen font lacks must still refuse");
}

#[test]
fn an_empty_document_still_produces_one_valid_page() {
    let bytes = write_formatted_pdf(&[]).expect("export an empty document");
    let document = reopen(&bytes);
    assert_eq!(document.pdf_canvas_pages().expect("pages").len(), 1);
}
