//! Reading and writing what a document says about itself.
//!
//! # Why this is more than a dictionary
//!
//! Two things make metadata harder than it looks, and both are tested here.
//!
//! A document records its title in two places: the `/Info` dictionary and an
//! XMP packet, and readers prefer the XMP one. Writing only `/Info` therefore
//! *looks like it did nothing* in Acrobat, which is the worst kind of bug: the
//! engine is sure it worked and the user is sure it did not.
//!
//! And most documents have no `/Info` at all. Giving one a title means adding
//! an entry to the trailer, which is one of only two things in a PDF that
//! cannot be changed by appending an object under its own number.

use one_pdf::codec::pdf::metadata::{read_pdf_info, write_pdf_info, PdfInfoEdit};

fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|error| panic!("missing fixture {path}: {error}"))
}

/// A one-page PDF carrying the `/Info` and XMP given.
///
/// Built here rather than by `make_fixtures.py` because the shape *is* the
/// test: each variant differs by exactly which of the two metadata stores it
/// has, and that is easier to read as five lines of Rust than as five files.
fn pdf_with(info: Option<&str>, xmp: Option<&str>) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets = vec![0usize; 8];
    let add = |out: &mut Vec<u8>, number: usize, body: &str, offsets: &mut Vec<usize>| {
        offsets[number] = out.len();
        out.extend_from_slice(format!("{number} 0 obj\n{body}\nendobj\n").as_bytes());
    };

    let catalog = if xmp.is_some() {
        "<< /Type /Catalog /Pages 2 0 R /Metadata 6 0 R >>".to_string()
    } else {
        "<< /Type /Catalog /Pages 2 0 R >>".to_string()
    };
    add(&mut out, 1, &catalog, &mut offsets);
    add(
        &mut out,
        2,
        "<< /Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 612 792] >>",
        &mut offsets,
    );
    add(
        &mut out,
        3,
        "<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>",
        &mut offsets,
    );
    add(
        &mut out,
        4,
        "<< /Length 0 >>\nstream\n\nendstream",
        &mut offsets,
    );
    if let Some(info) = info {
        add(&mut out, 5, info, &mut offsets);
    }
    if let Some(xmp) = xmp {
        add(
            &mut out,
            6,
            &format!(
                "<< /Type /Metadata /Subtype /XML /Length {} >>\nstream\n{xmp}\nendstream",
                xmp.len() + 1
            ),
            &mut offsets,
        );
    }

    let highest = if xmp.is_some() {
        6
    } else if info.is_some() {
        5
    } else {
        4
    };
    let start = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n", highest + 1).as_bytes());
    out.extend_from_slice(b"0000000000 65535 f \n");
    for offset in &offsets[1..=highest] {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    let info_key = if info.is_some() { " /Info 5 0 R" } else { "" };
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R{info_key} >>\nstartxref\n{start}\n%%EOF\n",
            highest + 1
        )
        .as_bytes(),
    );
    out
}

const XMP: &str = r#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF
 xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
 xmlns:dc="http://purl.org/dc/elements/1.1/"
 xmlns:pdf="http://ns.adobe.com/pdf/1.3/">
 <rdf:Description rdf:about="" pdf:Producer="Old Producer">
  <dc:title><rdf:Alt><rdf:li xml:lang="x-default">XMP Title</rdf:li></rdf:Alt></dc:title>
  <acme:Ledger xmlns:acme="http://acme.example/">keep me</acme:Ledger>
 </rdf:Description></rdf:RDF></x:xmpmeta>
<?xpacket end="w"?>"#;

// ---------------------------------------------------------------------------

#[test]
fn a_documents_info_dictionary_is_read() {
    let source = pdf_with(
        Some("<< /Title (A Report) /Author (A Person) /Producer (Some Library) /CreationDate (D:20260918143000Z) >>"),
        None,
    );
    let info = read_pdf_info(&source, "").expect("read");
    assert_eq!(info.title.as_deref(), Some("A Report"));
    assert_eq!(info.author.as_deref(), Some("A Person"));
    assert_eq!(info.producer.as_deref(), Some("Some Library"));
    assert_eq!(info.created.as_deref(), Some("2026-09-18T14:30:00Z"));
    assert!(!info.has_xmp);
}

#[test]
fn xmp_wins_over_info_because_that_is_what_readers_do() {
    // Both stores disagree on purpose. Showing the `/Info` answer would mean
    // this app and Acrobat display different titles for the same file.
    let source = pdf_with(
        Some("<< /Title (Info Title) /Author (A Person) >>"),
        Some(XMP),
    );
    let info = read_pdf_info(&source, "").expect("read");
    assert!(info.has_xmp);
    assert_eq!(info.title.as_deref(), Some("XMP Title"));
    assert_eq!(info.producer.as_deref(), Some("Old Producer"));
    // And `/Info` still answers for anything XMP is silent about.
    assert_eq!(info.author.as_deref(), Some("A Person"));
}

#[test]
fn a_title_can_be_given_to_a_document_that_has_no_info_at_all() {
    // Most documents have none. Adding one means changing the trailer, which
    // is the case an append-only writer has to be taught specially.
    let source = pdf_with(None, None);
    assert_eq!(read_pdf_info(&source, "").expect("read").title, None);

    let written = write_pdf_info(
        &source,
        "",
        &PdfInfoEdit {
            title: Some("Given a Name".to_string()),
            ..Default::default()
        },
    )
    .expect("write");

    assert_eq!(
        &written[..source.len()],
        &source[..],
        "the original bytes must be untouched: this is an incremental update"
    );
    assert_eq!(
        read_pdf_info(&written, "").expect("read").title.as_deref(),
        Some("Given a Name")
    );
}

#[test]
fn a_field_nobody_edited_is_left_exactly_as_it_was() {
    let source = pdf_with(
        Some("<< /Title (Keep Me) /Author (Keep Me Too) /Producer (And Me) >>"),
        None,
    );
    let written = write_pdf_info(
        &source,
        "",
        &PdfInfoEdit {
            subject: Some("Added".to_string()),
            ..Default::default()
        },
    )
    .expect("write");

    let info = read_pdf_info(&written, "").expect("read");
    assert_eq!(info.subject.as_deref(), Some("Added"));
    assert_eq!(info.title.as_deref(), Some("Keep Me"));
    assert_eq!(info.author.as_deref(), Some("Keep Me Too"));
    assert_eq!(info.producer.as_deref(), Some("And Me"));
}

#[test]
fn an_empty_value_clears_a_field_rather_than_setting_it_to_nothing() {
    let source = pdf_with(Some("<< /Title (Delete Me) /Author (Keep Me) >>"), None);
    let written = write_pdf_info(
        &source,
        "",
        &PdfInfoEdit {
            title: Some(String::new()),
            ..Default::default()
        },
    )
    .expect("write");

    let info = read_pdf_info(&written, "").expect("read");
    assert_eq!(info.title, None, "cleared");
    assert_eq!(info.author.as_deref(), Some("Keep Me"), "and only that one");
}

#[test]
fn writing_info_keeps_the_xmp_packet_in_step() {
    // The bug this exists to prevent: `/Info` updated, XMP left stale, and
    // every reader that prefers XMP still showing the old title.
    let source = pdf_with(Some("<< /Title (Info Title) >>"), Some(XMP));
    let written = write_pdf_info(
        &source,
        "",
        &PdfInfoEdit {
            title: Some("The New Title".to_string()),
            producer: Some("OnePDF".to_string()),
            ..Default::default()
        },
    )
    .expect("write");

    let info = read_pdf_info(&written, "").expect("read");
    assert!(info.has_xmp);
    // Read prefers XMP, so this passing means the XMP really was rewritten.
    assert_eq!(info.title.as_deref(), Some("The New Title"));
    assert_eq!(info.producer.as_deref(), Some("OnePDF"));

    let text = String::from_utf8_lossy(&written);
    assert!(
        text.contains("keep me"),
        "a schema the engine does not model was deleted from the packet"
    );
    assert!(
        !text[source.len()..].contains("XMP Title"),
        "the old title is still in the new revision"
    );
}

#[test]
fn a_custom_key_survives_an_edit_to_a_standard_one() {
    let source = pdf_with(
        Some("<< /Title (A Report) /Company (Quahhar) /Matter (2026-014) >>"),
        None,
    );
    let before = read_pdf_info(&source, "").expect("read");
    assert_eq!(
        before.custom,
        vec![
            ("Company".to_string(), "Quahhar".to_string()),
            ("Matter".to_string(), "2026-014".to_string()),
        ]
    );

    let written = write_pdf_info(
        &source,
        "",
        &PdfInfoEdit {
            title: Some("Renamed".to_string()),
            ..Default::default()
        },
    )
    .expect("write");
    assert_eq!(
        read_pdf_info(&written, "").expect("read").custom,
        before.custom,
        "an edit to the title dropped the producer's own keys"
    );
}

#[test]
fn a_custom_key_can_be_set_and_removed() {
    let source = pdf_with(Some("<< /Title (A Report) >>"), None);
    let written = write_pdf_info(
        &source,
        "",
        &PdfInfoEdit {
            custom: vec![("Matter".to_string(), "2026-014".to_string())],
            ..Default::default()
        },
    )
    .expect("write");
    assert_eq!(
        read_pdf_info(&written, "").expect("read").custom,
        vec![("Matter".to_string(), "2026-014".to_string())]
    );

    let cleared = write_pdf_info(
        &written,
        "",
        &PdfInfoEdit {
            custom: vec![("Matter".to_string(), String::new())],
            ..Default::default()
        },
    )
    .expect("write");
    assert!(read_pdf_info(&cleared, "").expect("read").custom.is_empty());
}

#[test]
fn a_standard_field_cannot_be_smuggled_in_as_a_custom_key() {
    // Otherwise `/Title` could be set twice in one edit, once as a field and
    // once as a custom key, and which won would depend on iteration order.
    let error = write_pdf_info(
        &pdf_with(Some("<< >>"), None),
        "",
        &PdfInfoEdit {
            custom: vec![("Title".to_string(), "Sneaky".to_string())],
            ..Default::default()
        },
    )
    .expect_err("refused");
    assert!(
        error.to_string().contains("standard metadata field"),
        "{error}"
    );
}

#[test]
fn touching_the_modified_date_records_one() {
    let source = pdf_with(Some("<< /Title (A Report) >>"), None);
    assert_eq!(read_pdf_info(&source, "").expect("read").modified, None);

    let written = write_pdf_info(
        &source,
        "",
        &PdfInfoEdit {
            title: Some("Edited".to_string()),
            touch_modified: true,
            ..Default::default()
        },
    )
    .expect("write");
    let modified = read_pdf_info(&written, "")
        .expect("read")
        .modified
        .expect("a modification date");
    assert!(
        modified.ends_with('Z') && modified.len() == 20,
        "{modified}"
    );
    assert!(modified.as_str() > "2024-01-01T00:00:00Z", "{modified}");
}

#[test]
fn a_real_document_round_trips_its_metadata() {
    // The synthetic files above prove the shapes; this proves the whole thing
    // against a PDF the rest of the suite already treats as real.
    let source = fixture("titan-sample.pdf");
    let written = write_pdf_info(
        &source,
        "",
        &PdfInfoEdit {
            title: Some("Quarterly Report".to_string()),
            author: Some("Ayokunle Alayande".to_string()),
            keywords: Some("quarterly, report, 2026".to_string()),
            ..Default::default()
        },
    )
    .expect("write");

    let info = read_pdf_info(&written, "").expect("read");
    assert_eq!(info.title.as_deref(), Some("Quarterly Report"));
    assert_eq!(info.author.as_deref(), Some("Ayokunle Alayande"));
    assert_eq!(info.keywords.as_deref(), Some("quarterly, report, 2026"));
    // And the document still opens as a document.
    assert_eq!(
        one_pdf::codec::pdf::page::pages(
            &one_pdf::codec::pdf::document::PdfDocument::parse(&written).expect("parse")
        )
        .len(),
        one_pdf::codec::pdf::page::pages(
            &one_pdf::codec::pdf::document::PdfDocument::parse(&source).expect("parse")
        )
        .len()
    );
}

// ---------------------------------------------------------------------------
// In an open document
// ---------------------------------------------------------------------------

/// A title given to an open document is an edit like any other.
///
/// The apps used to write it by rewriting the file's bytes and reopening
/// them, which lost the undo history, the mark that the document had unsaved
/// changes, and which of the page's objects the person had drawn. So: the
/// drawing before it can still be undone after it, the document reads as
/// unsaved, the save carries both, and undo takes the title back first.
#[test]
fn a_title_given_in_an_open_document_is_an_edit_like_any_other() {
    use one_pdf::codec::pdf::canvas::{PdfCanvasColor, PdfCanvasPoint};
    use one_pdf::codec::FormatId;
    use one_pdf::core::document::Document;

    let original = pdf_with(Some("<< /Title (Before) >>"), None);
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    let point = |x: f64, y: f64| PdfCanvasPoint { x, y };
    document
        .add_pdf_canvas_ink(
            0,
            vec![vec![point(100.0, 100.0), point(200.0, 150.0)]],
            2.0,
            PdfCanvasColor {
                red: 1.0,
                green: 0.0,
                blue: 0.0,
            },
        )
        .expect("draw");
    document
        .set_pdf_metadata(PdfInfoEdit {
            title: Some("After".into()),
            ..Default::default()
        })
        .expect("retitle");
    document
        .set_pdf_metadata(PdfInfoEdit {
            author: Some("Someone".into()),
            ..Default::default()
        })
        .expect("give an author");
    let stats = document.stats();
    assert!(stats.dirty, "a retitled document reads as unsaved");
    assert!(stats.can_undo);

    let saved = document.encode().expect("save");
    assert!(
        saved.starts_with(&original),
        "saved as an update of the original"
    );
    let info = read_pdf_info(&saved, "").expect("read");
    assert_eq!(info.title.as_deref(), Some("After"));
    assert_eq!(
        info.author.as_deref(),
        Some("Someone"),
        "the two changes merge"
    );
    let drawn = Document::open(&saved, FormatId::Pdf)
        .expect("reopen")
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .filter(|element| element.path_points.len() >= 2)
        .count();
    assert!(drawn >= 1, "the drawing was saved with the title");

    // Undo takes the author back, then the title, and then the drawing.
    document.undo_pdf_canvas().expect("undo the author");
    let info = read_pdf_info(&document.encode().expect("save"), "").expect("read");
    assert_eq!(info.title.as_deref(), Some("After"));
    assert_eq!(info.author, None);
    document.undo_pdf_canvas().expect("undo the title");
    let info = read_pdf_info(&document.encode().expect("save"), "").expect("read");
    assert_eq!(info.title.as_deref(), Some("Before"));
    document
        .undo_pdf_canvas()
        .expect("the drawing before the title can still be undone");
    assert!(!document.stats().can_undo);
}
