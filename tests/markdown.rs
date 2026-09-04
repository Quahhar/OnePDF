//! Markdown: the source is the document, and the parse is a reading of it.

use one_pdf::codec::markdown::{from_paragraphs, to_paragraphs};
use one_pdf::codec::FormatId;
use one_pdf::core::document::Document;

fn open(source: &str) -> Document {
    Document::open(source.as_bytes(), FormatId::Markdown).expect("open")
}

#[test]
fn the_source_is_what_is_edited_and_what_is_saved() {
    // The property the whole design rests on. A Markdown file is text its
    // author wrote; showing them rendered prose would leave them unable to type
    // `**bold**`, and rewriting the source from a parse would reformat a file
    // nobody asked to have reformatted.
    let source = "# Title\n\nSome *emphasis* and a [link](https://example.com).\n\n- one\n- two\n";
    let document = open(source);
    assert_eq!(document.text(), source);
    assert_eq!(document.encode().expect("save"), source.as_bytes());
}

#[test]
fn odd_spacing_and_unsupported_syntax_are_left_exactly_alone() {
    // A normaliser would "fix" every one of these.
    for source in [
        "#    Loose   heading\n\n\n\nthree blank lines above\n",
        "| a | b |\n|---|---|\n| 1 | 2 |\n",
        ":::note\nA container extension this parser does not know\n:::\n",
        "text with trailing spaces   \nand a hard break\n",
        "\r\nCRLF file\r\n",
    ] {
        let document = open(source);
        assert_eq!(
            document.encode().expect("save"),
            source.as_bytes(),
            "the file was rewritten: {source:?}"
        );
    }
}

#[test]
fn headings_are_read_at_their_level() {
    let paragraphs = to_paragraphs("# One\n## Two\n###### Six\n");
    let levels: Vec<_> = paragraphs
        .iter()
        .map(|p| p.format.style_id.clone().unwrap_or_default())
        .collect();
    assert_eq!(levels, ["Heading1", "Heading2", "Heading6"]);
    assert!(paragraphs[0].runs[0].format.is_bold());
    assert!(
        paragraphs[0].runs[0].format.size.unwrap() > paragraphs[1].runs[0].format.size.unwrap()
    );
}

#[test]
fn a_hashtag_is_not_a_heading() {
    // ATX requires a space after the hashes. Without this rule every `#tag`
    // in a document becomes a title.
    let paragraphs = to_paragraphs("#nothashtag\n");
    assert_eq!(paragraphs[0].format.style_id, None);
    assert_eq!(paragraphs[0].text(), "#nothashtag");
}

#[test]
fn emphasis_nests_rather_than_overwrites() {
    let paragraphs = to_paragraphs("**bold with *both* inside**\n");
    let both = paragraphs[0]
        .runs
        .iter()
        .find(|run| run.text == "both")
        .expect("the nested run");
    assert!(both.format.is_bold(), "the outer emphasis was lost");
    assert!(both.format.is_italic(), "the inner emphasis was lost");

    // Strong must beat emphasis: `**` read as `*` twice gives an empty span.
    let paragraphs = to_paragraphs("**strong**\n");
    assert_eq!(paragraphs[0].runs.len(), 1);
    assert_eq!(paragraphs[0].runs[0].text, "strong");
    assert!(paragraphs[0].runs[0].format.is_bold());
    assert!(!paragraphs[0].runs[0].format.is_italic());
}

#[test]
fn code_is_literal_and_emphasis_inside_it_is_not_emphasis() {
    let paragraphs = to_paragraphs("Call `a * b * c` please\n");
    let code = paragraphs[0]
        .runs
        .iter()
        .find(|run| run.text.contains('*'))
        .expect("the code span kept its asterisks");
    assert_eq!(code.text, "a * b * c");
    assert!(code.format.font.is_some());
}

#[test]
fn an_escaped_marker_is_literal_text() {
    let paragraphs = to_paragraphs(r"a \*not emphasis\* b");
    assert_eq!(paragraphs[0].text(), "a *not emphasis* b");
    assert!(paragraphs[0].runs.iter().all(|run| !run.format.is_italic()));
}

#[test]
fn links_carry_their_target() {
    let paragraphs = to_paragraphs("See [the docs](https://example.com/x) now\n");
    let link = paragraphs[0]
        .runs
        .iter()
        .find(|run| run.format.link.is_some())
        .expect("a run carrying the link");
    assert_eq!(link.text, "the docs");
    assert_eq!(link.format.link.as_deref(), Some("https://example.com/x"));
}

#[test]
fn lists_nest_by_indentation() {
    let paragraphs = to_paragraphs("- one\n  - inner\n1. numbered\n");
    assert_eq!(
        paragraphs[0].format.style_id.as_deref(),
        Some("ListParagraph")
    );
    assert!(
        paragraphs[1].format.left_indent.unwrap() > paragraphs[0].format.left_indent.unwrap(),
        "the nested item is not indented further"
    );
    assert_eq!(paragraphs[2].format.style_id.as_deref(), Some("ListNumber"));
}

#[test]
fn a_fenced_block_keeps_its_contents_verbatim() {
    let paragraphs = to_paragraphs("```rust\nlet x = *y;\n# not a heading\n```\n");
    let text: Vec<_> = paragraphs.iter().map(|p| p.text()).collect();
    assert_eq!(text, ["let x = *y;", "# not a heading"]);
    assert!(paragraphs.iter().all(|p| p.runs[0].format.font.is_some()));
}

#[test]
fn setext_headings_are_recognised() {
    let paragraphs = to_paragraphs("Title\n=====\n\nSubtitle\n--------\n");
    assert_eq!(paragraphs[0].format.style_id.as_deref(), Some("Heading1"));
    assert_eq!(paragraphs[0].text(), "Title");
    assert_eq!(paragraphs[1].format.style_id.as_deref(), Some("Heading2"));
}

#[test]
fn the_model_round_trips_back_to_markdown() {
    // This is the path a DOCX takes on its way to becoming a .md, so what
    // matters is that re-reading the generated source gives the same model
    // back — not that the bytes match the original, which they need not.
    let source =
        "# Title\n\nA **bold** and *italic* line with `code`.\n\n- one\n- two\n\n> quoted\n";
    let first = to_paragraphs(source);
    let regenerated = from_paragraphs(&first);
    let second = to_paragraphs(&regenerated);

    let describe = |paragraphs: &[_]| -> Vec<(String, String)> {
        paragraphs
            .iter()
            .map(
                |p: &one_pdf::codec::ooxml::docx_format::FormattedParagraph| {
                    (p.format.style_id.clone().unwrap_or_default(), p.text())
                },
            )
            .collect()
    };
    assert_eq!(
        describe(&first),
        describe(&second),
        "the model changed on its way through Markdown:\n{regenerated}"
    );
}

#[test]
fn a_blank_markdown_document_can_be_written_into() {
    let mut document = Document::blank(FormatId::Markdown).expect("blank");
    document.insert(0, "# Hello\n").expect("type");
    assert_eq!(document.encode().expect("save"), b"# Hello\n");
}
