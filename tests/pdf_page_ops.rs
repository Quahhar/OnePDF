//! Cropping, duplicating, importing and merging PDF pages.

use one_pdf::codec::pdf::canvas::{PdfCanvasBounds, PdfCanvasElementKind};
use one_pdf::codec::pdf::page_ops::{
    crop_page, duplicate_page, import_pages, merge_documents, merge_documents_with_passwords,
};
use one_pdf::codec::pdf::writer::write_text_pdf;
use one_pdf::codec::FormatId;
use one_pdf::core::document::Document;

fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|error| panic!("missing fixture {path}: {error}"))
}

fn page_texts(bytes: &[u8]) -> Vec<String> {
    Document::open(bytes, FormatId::Pdf)
        .expect("open")
        .pdf_canvas_pages()
        .expect("pages")
        .iter()
        .map(|page| page.text().to_string())
        .collect()
}

#[test]
fn a_crop_uses_display_coordinates_and_changes_no_source_content() {
    let original = fixture("titan-sample.pdf");
    let source = Document::open(&original, FormatId::Pdf).expect("open");
    let source_text = source.pdf_canvas_page(0).expect("page").text().to_string();
    let cropped = crop_page(
        &original,
        "",
        0,
        PdfCanvasBounds {
            left: 50.0,
            top: 40.0,
            width: 300.0,
            height: 400.0,
        },
    )
    .expect("crop");
    assert!(cropped.starts_with(&original));
    let reopened = Document::open(&cropped, FormatId::Pdf).expect("reopen");
    let page = reopened.pdf_canvas_page(0).expect("page");
    assert_eq!((page.width, page.height), (300.0, 400.0));
    assert_eq!(page.text(), source_text);
    let title = page
        .elements
        .iter()
        .find(|element| element.text.as_deref() == Some("Titan reads PDFs"))
        .expect("title remains in the cropped view");
    assert!(
        (title.bounds.left - 22.0).abs() < 0.01,
        "{:?}",
        title.bounds
    );
}

#[test]
fn a_duplicated_page_has_an_independent_object_graph() {
    let original = fixture("titan-sample.pdf");
    let duplicated = duplicate_page(&original, "", 0, 1).expect("duplicate");
    assert!(duplicated.starts_with(&original));
    let texts = page_texts(&duplicated);
    assert_eq!(texts.len(), 4);
    assert_eq!(texts[0], texts[1]);

    let mut document = Document::open(&duplicated, FormatId::Pdf).expect("open copy");
    let copied_title = document
        .pdf_canvas_page(1)
        .expect("copy")
        .elements
        .iter()
        .find(|element| {
            element.kind == PdfCanvasElementKind::Text
                && element.text.as_deref() == Some("Titan reads PDFs")
        })
        .expect("copied title")
        .id;
    document
        .replace_pdf_canvas_text(copied_title, "Independent copy".to_string())
        .expect("edit only the copy");
    let saved = document.encode().expect("save");
    let reopened = page_texts(&saved);
    assert!(reopened[0].contains("Titan reads PDFs"));
    assert!(reopened[1].contains("Independent copy"));
}

#[test]
fn imported_pages_keep_caller_order_and_real_duplicates() {
    let target = write_text_pdf("Target page").expect("target");
    let source = fixture("titan-sample.pdf");
    let source_text = page_texts(&source);
    let imported = import_pages(&target, "", &source, "", &[2, 0, 2], 1).expect("import");
    assert!(imported.starts_with(&target));
    let text = page_texts(&imported);
    assert_eq!(text.len(), 4);
    assert_eq!(text[0], "Target page");
    assert_eq!(text[1], source_text[2]);
    assert_eq!(text[2], source_text[0]);
    assert_eq!(text[3], source_text[2]);
}

#[test]
fn links_between_imported_pages_are_remapped_to_their_copies() {
    let target = write_text_pdf("Target page").expect("target");
    let source = fixture("titan-navigation.pdf");
    let imported = import_pages(&target, "", &source, "", &[0, 1], 1).expect("import");
    let document = Document::open(&imported, FormatId::Pdf).expect("open");
    let link = document
        .pdf_canvas_page(1)
        .expect("imported first page")
        .elements
        .iter()
        .find_map(|element| element.link_target.as_ref())
        .expect("copied link");
    assert_eq!(
        link,
        &one_pdf::codec::pdf::canvas::PdfCanvasLinkTarget::Page { page_index: 2 }
    );
}

#[test]
fn merge_appends_every_document_in_order() {
    let first = write_text_pdf("First").expect("first");
    let second = write_text_pdf("Second").expect("second");
    let third = write_text_pdf("Third").expect("third");
    let merged = merge_documents(&[first.clone(), second, third]).expect("merge");
    assert!(merged.starts_with(&first));
    assert_eq!(page_texts(&merged), ["First", "Second", "Third"]);
}

#[test]
fn encrypted_targets_and_sources_merge_with_their_user_passwords() {
    let protected = fixture("titan-encrypted-userpw.pdf");
    let ordinary = write_text_pdf("Ordinary source").expect("source");
    let merged = merge_documents_with_passwords(&[
        (protected.clone(), "opensesame".to_string()),
        (ordinary, String::new()),
    ])
    .expect("merge into protected target");
    assert!(merged.starts_with(&protected));
    assert!(Document::open(&merged, FormatId::Pdf).is_err());
    let reopened = Document::open_with_password(&merged, FormatId::Pdf, Some("opensesame"))
        .expect("password still opens merged target");
    assert_eq!(reopened.pdf_canvas_pages().expect("pages").len(), 2);
    assert!(reopened
        .pdf_canvas_page(1)
        .expect("imported")
        .text()
        .contains("Ordinary source"));
}

#[test]
fn importing_an_unflattened_form_refuses_before_copying_orphans() {
    let target = write_text_pdf("Target").expect("target");
    let error = import_pages(&target, "", &fixture("titan-acroform.pdf"), "", &[0], 1)
        .expect_err("a widget without its catalogue field tree would be broken");
    assert!(error.to_string().contains("form widgets"), "{error}");
}
