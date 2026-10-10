//! Cropping, duplicating, importing and merging PDF pages.

use one_pdf::codec::pdf::canvas::{PdfCanvasBounds, PdfCanvasElementKind};
use one_pdf::codec::pdf::page_ops::{
    crop_page, duplicate_page, import_pages, merge_documents, merge_documents_with_passwords,
};
use one_pdf::codec::pdf::document::PdfDocument;
use one_pdf::codec::pdf::object::Object;
use one_pdf::codec::pdf::page::pages;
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
fn a_form_is_imported_flattened_rather_than_refused() {
    // Its fields live in its catalogue, which an import cannot bring: the
    // pages come with the fields drawn on them instead of as widgets.
    let target = write_text_pdf("Target").expect("target");
    let merged = import_pages(&target, "", &fixture("titan-acroform.pdf"), "", &[0], 1)
        .expect("a form's pages are imported, flattened");
    let document = PdfDocument::parse(&merged).expect("merged");
    assert_eq!(pages(&document).len(), 2);
    let imported = &pages(&document)[1];
    let widgets = document
        .resolve_in(&imported.dict, "Annots")
        .and_then(Object::as_array)
        .map_or(0, |annotations| {
            annotations
                .iter()
                .filter(|annotation| {
                    document.resolve(annotation).as_dict().and_then(|dict| dict.get("Subtype")).and_then(Object::as_name)
                        == Some("Widget")
                })
                .count()
        });
    assert_eq!(widgets, 0, "a widget came without its field");
}

#[test]
fn a_page_of_a_form_can_be_deleted_and_its_fields_go_with_it() {
    // The form on page 1, a page of text after it.
    let form = fixture("titan-acroform.pdf");
    let two = import_pages(&form, "", &write_text_pdf("After the form").expect("text"), "", &[0], 1)
        .expect("a page after the form");
    let fields = Document::open(&two, FormatId::Pdf).expect("open").pdf_form_fields().expect("fields").len();
    assert!(fields > 0, "the fixture has no fields");

    // Deleting the page after the form keeps every field.
    let mut document = Document::open(&two, FormatId::Pdf).expect("open");
    document.delete_pdf_canvas_page(1).expect("the page without fields goes");
    let kept = Document::open(&document.encode().expect("save"), FormatId::Pdf).expect("reopen");
    assert_eq!(kept.pdf_form_fields().expect("fields").len(), fields);

    // Deleting the form's page takes its fields out of the form.
    let mut document = Document::open(&two, FormatId::Pdf).expect("open");
    document.delete_pdf_canvas_page(0).expect("a page with fields can be deleted");
    let saved = document.encode().expect("save");
    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    assert_eq!(reopened.pdf_canvas_pages().expect("pages").len(), 1);
    assert_eq!(reopened.pdf_form_fields().expect("fields").len(), 0, "fields of a deleted page are still listed");
    assert!(!PdfDocument::parse(&saved).expect("parse").recovered);
}

/// A PDF whose pages all draw with one shared font object.
fn pages_sharing_a_font(words: &[&str]) -> Vec<u8> {
    let mut objects: Vec<String> = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            (0..words.len()).map(|index| format!("{} 0 R", 4 + 2 * index)).collect::<Vec<_>>().join(" "),
            words.len()
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
    ];
    for (index, word) in words.iter().enumerate() {
        let content = format!("BT /F1 18 Tf 20 100 Td ({word}) Tj ET");
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 200] /Resources << /Font << /F1 3 0 R >> >> /Contents {} 0 R >>",
            5 + 2 * index
        ));
        objects.push(format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()));
    }
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (index, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", index + 1).as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for offset in offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1).as_bytes(),
    );
    out
}

#[test]
fn what_the_merged_pages_share_is_copied_once() {
    // Each page cloning its own fonts made a 12-page document's fonts arrive
    // 12 times: a merge several times the size of its sources.
    let merged = merge_documents(&[write_text_pdf("First").expect("first"), pages_sharing_a_font(&["one", "two", "three"])])
        .expect("merge");
    assert_eq!(page_texts(&merged), ["First", "one", "two", "three"]);
    let document = one_pdf::codec::pdf::PdfDocument::parse(&merged).expect("reopen");
    let fonts: std::collections::BTreeSet<_> = one_pdf::codec::pdf::pages(&document)[1..]
        .iter()
        .map(|page| {
            let resources = document.resolve(page.dict.get("Resources").expect("resources"));
            let fonts = document.resolve(resources.as_dict().expect("dict").get("Font").expect("fonts"));
            fonts.as_dict().expect("font dict").get("F1").and_then(|font| font.as_reference()).expect("an indirect font")
        })
        .collect();
    assert_eq!(fonts.len(), 1, "the three pages share one copy of their font: {fonts:?}");
}

#[test]
fn a_page_duplicated_twice_is_two_independent_copies() {
    let source = pages_sharing_a_font(&["only"]);
    let target = write_text_pdf("Target").expect("target");
    let twice = import_pages(&target, "", &source, "", &[0, 0], 1).expect("import one page twice");
    assert_eq!(page_texts(&twice), ["Target", "only", "only"]);
}

#[test]
fn pages_are_imported_from_a_damaged_file_once_it_is_repaired() {
    let target = fixture("titan-sample.pdf");
    let damaged = fixture("titan-damaged.pdf");
    let before = pages(&PdfDocument::parse(&target).expect("target")).len();
    let merged = import_pages(&target, "", &damaged, "", &[0], before as u32)
        .expect("a damaged source is repaired, not refused");
    let after = PdfDocument::parse(&merged).expect("merged");
    assert!(!after.recovered);
    assert_eq!(pages(&after).len(), before + 1);
}
