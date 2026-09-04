//! Every format Titan can open, it must also be able to create.
//!
//! The exhaustive `match` below is the point: adding a `FormatId` variant
//! without deciding how a blank document of that format is built will fail to
//! compile here, rather than shipping a "New document" that produces a file
//! nothing can open.
//!
//! # "Blank" is not always the empty string
//!
//! A blank DOCX is one empty paragraph, which reads as `""`. A blank PPTX is a
//! slide with a title *and* a body placeholder, which reads as two empty lines
//! — `"\n"`. That is not a defect to paper over: the placeholders are what make
//! it a deck PowerPoint will open, and a codec claiming `""` while its own
//! package says otherwise would diff two paragraphs against one on the first
//! save and delete a placeholder. So these tests assert against each format's
//! own blank text, and separately assert that it contains no *characters* —
//! only paragraph structure.

use one_pdf::codec::FormatId;
use one_pdf::core::document::Document;

/// Every format, listed exhaustively.
fn all_formats() -> Vec<FormatId> {
    let all = vec![
        FormatId::PlainText,
        FormatId::Markdown,
        FormatId::Pdf,
    ];


    // Compile-time exhaustiveness: extend `all` when this stops compiling.
    for format in &all {
        match format {
            FormatId::PlainText => {}
            FormatId::Markdown => {}
            FormatId::Pdf => {}
        }
    }
    all
}

/// What a freshly created document of this format reads as.
fn blank_text(format: FormatId) -> String {
    Document::blank(format)
        .unwrap_or_else(|e| panic!("cannot create a blank {}: {e}", format.name()))
        .text()
}

#[test]
fn every_format_can_be_created() {
    for format in all_formats() {
        let doc = Document::blank(format)
            .unwrap_or_else(|e| panic!("cannot create a blank {}: {e}", format.name()));
        assert!(
            doc.text().chars().all(|c| c == '\n'),
            "{} starts with content, not just empty paragraphs: {:?}",
            format.name(),
            doc.text()
        );
        assert!(!doc.stats().dirty, "{} starts clean", format.name());
    }
}

#[test]
fn every_created_format_writes_bytes_that_reopen() {
    for format in all_formats() {
        let doc = Document::blank(format).unwrap();
        let bytes = doc
            .encode()
            .unwrap_or_else(|e| panic!("cannot save a blank {}: {e}", format.name()));

        let reopened = Document::open(&bytes, format)
            .unwrap_or_else(|e| panic!("a blank {} did not reopen: {e}", format.name()));
        assert_eq!(
            reopened.text(),
            blank_text(format),
            "{} did not round trip empty",
            format.name()
        );
    }
}

#[test]
fn every_created_format_accepts_text_and_round_trips() {
    for format in all_formats() {
        let mut doc = Document::blank(format).unwrap();
        doc.insert(0, "Hello from Titan")
            .unwrap_or_else(|e| panic!("cannot type into a new {}: {e}", format.name()));

        let bytes = doc.encode().unwrap();
        let reopened = Document::open(&bytes, format).unwrap();
        assert_eq!(
            reopened.text(),
            format!("Hello from Titan{}", blank_text(format)),
            "{} lost its text",
            format.name()
        );
    }
}

#[test]
fn every_created_format_accepts_multiple_paragraphs() {
    for format in all_formats() {
        let mut doc = Document::blank(format).unwrap();
        doc.insert(0, "One\nTwo\nThree")
            .unwrap_or_else(|e| panic!("cannot add paragraphs to a new {}: {e}", format.name()));

        let bytes = doc.encode().unwrap();
        let reopened = Document::open(&bytes, format).unwrap();
        let expected = format!("One\nTwo\nThree{}", blank_text(format));
        assert_eq!(
            reopened.text(),
            expected,
            "{} lost paragraph structure",
            format.name()
        );
        assert_eq!(
            reopened.line_count(),
            expected.split('\n').count(),
            "{}",
            format.name()
        );
    }
}

#[test]
fn saving_a_created_document_twice_is_stable() {
    // A second save must not accumulate structure or drift.
    for format in all_formats() {
        let mut doc = Document::blank(format).unwrap();
        doc.insert(0, "Stable\nContent").unwrap();

        let first = doc.encode().unwrap();
        let reopened = Document::open(&first, format).unwrap();
        let second = reopened.encode().unwrap();

        assert_eq!(
            Document::open(&second, format).unwrap().text(),
            format!("Stable\nContent{}", blank_text(format)),
            "{} drifted on a second save",
            format.name()
        );
    }
}
