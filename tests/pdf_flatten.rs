//! Explicitly flattening forms and annotations to ordinary page content.
//!
//! A successful flatten is intentionally destructive to interactivity, but it
//! is still residue-safe: the complete input is the prefix of one incremental
//! update, and every appearance that used to be a page annotation is invoked
//! from new content before `/Annots` and `/AcroForm` are detached.

use one_pdf::codec::pdf::annot::PdfAnnotationStyle;
use one_pdf::codec::pdf::canvas::{PdfCanvasBounds, PdfCanvasColor};
use one_pdf::codec::pdf::flatten::{flatten_pdf, flatten_pdf_with_password};
use one_pdf::codec::pdf::page::pages;
use one_pdf::codec::pdf::raster::{render_page, RenderedPage};
use one_pdf::codec::pdf::{Object, PdfDocument};
use one_pdf::codec::FormatId;
use one_pdf::core::document::Document;

fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|error| panic!("missing fixture {path}: {error}"))
}

fn bounds(left: f64, top: f64, width: f64, height: f64) -> PdfCanvasBounds {
    PdfCanvasBounds {
        left,
        top,
        width,
        height,
    }
}

fn style() -> PdfAnnotationStyle {
    PdfAnnotationStyle {
        color: PdfCanvasColor {
            red: 0.8,
            green: 0.1,
            blue: 0.1,
        },
        fill: Some(PdfCanvasColor {
            red: 1.0,
            green: 0.9,
            blue: 0.6,
        }),
        opacity: 1.0,
        border_width: 2.0,
        font_size: 18.0,
    }
}

fn page_has_annotations(document: &PdfDocument, page_index: usize) -> bool {
    pages(document)[page_index].dict.contains("Annots")
}

fn contents_bytes(document: &PdfDocument, page: &one_pdf::codec::pdf::Page) -> Vec<u8> {
    let contents = page.dict.get("Contents").expect("page contents");
    match document.resolve(contents) {
        Object::Array(parts) => parts
            .last()
            .and_then(|part| document.stream_data(part))
            .expect("flatten suffix"),
        _ => document.stream_data(contents).expect("page stream"),
    }
}

fn differing_pixels(before: &RenderedPage, after: &RenderedPage) -> usize {
    assert_eq!((before.width, before.height), (after.width, after.height));
    before
        .pixels
        .chunks_exact(4)
        .zip(after.pixels.chunks_exact(4))
        .filter(|(left, right)| {
            left[..3]
                .iter()
                .zip(&right[..3])
                .any(|(a, b)| a.abs_diff(*b) > 2)
        })
        .count()
}

fn pdf(objects: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = vec![0usize];
    for (index, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
        out.extend_from_slice(object);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n", offsets.len()).as_bytes());
    out.extend_from_slice(b"0000000000 65535 f \n");
    for offset in offsets.into_iter().skip(1) {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    out
}

#[test]
fn a_document_with_nothing_interactive_is_an_exact_noop() {
    let source = fixture("titan-sample.pdf");
    let result = flatten_pdf(&source).expect("flatten");
    assert_eq!(result.bytes, source);
    assert_eq!(result.report.page_count, 3);
    assert_eq!(result.report.pages_changed, 0);
    assert_eq!(result.report.form_fields_removed, 0);
    assert_eq!(result.report.form_widgets_flattened, 0);
    assert_eq!(result.report.annotation_appearances_flattened, 0);
    assert_eq!(result.report.annotations_removed, 0);
}

#[test]
fn forms_marks_and_links_become_plain_page_content_in_one_update() {
    let source = fixture("titan-acroform.pdf");
    let mut edited = Document::open(&source, FormatId::Pdf).expect("open");
    edited
        .add_pdf_canvas_stamp(
            0,
            bounds(340.0, 180.0, 180.0, 60.0),
            "APPROVED".to_string(),
            style(),
            "Titan".to_string(),
        )
        .expect("add stamp");
    let interactive = edited.encode().expect("save annotation");
    let before = PdfDocument::parse(&interactive).expect("parse interactive file");
    let original_contents = pages(&before)[0]
        .dict
        .get("Contents")
        .cloned()
        .expect("source contents");
    assert!(page_has_annotations(&before, 0));
    assert!(before.catalog().expect("catalog").contains("AcroForm"));

    let result = flatten_pdf(&interactive).expect("flatten everything");
    assert!(
        result.bytes.starts_with(&interactive),
        "flattening must append to the complete interactive source"
    );
    assert_eq!(result.report.page_count, 1);
    assert_eq!(result.report.pages_changed, 1);
    assert_eq!(result.report.form_fields_removed, 5);
    assert_eq!(result.report.form_widgets_flattened, 6);
    assert_eq!(result.report.annotation_appearances_flattened, 1);
    assert_eq!(result.report.annotations_removed, 8);

    let flattened = PdfDocument::parse(&result.bytes).expect("parse flattened file");
    assert!(!page_has_annotations(&flattened, 0));
    assert!(!flattened.catalog().expect("catalog").contains("AcroForm"));
    let flattened_page = &pages(&flattened)[0];
    let contents = flattened_page
        .dict
        .get("Contents")
        .map(|value| flattened.resolve(value))
        .and_then(Object::as_array)
        .expect("wrapped content array");
    let retained = match original_contents {
        Object::Array(ref original) => original
            .iter()
            .all(|source_part| contents.contains(source_part)),
        ref original => contents.contains(original),
    };
    assert!(
        retained,
        "the foreign page program was not retained by reference"
    );

    let reopened = Document::open(&result.bytes, FormatId::Pdf).expect("reopen");
    assert!(reopened.pdf_form_fields().expect("fields").is_empty());
    assert!(
        reopened
            .pdf_canvas_page(0)
            .expect("page")
            .elements
            .iter()
            .all(|element| element.annotation_kind.is_none()),
        "an annotation remained interactive after flattening"
    );
    let text = reopened.pdf_canvas_page(0).expect("page").text();
    assert!(text.contains("AcroForm fixture"), "{text}");
    assert!(
        text.contains("Ada"),
        "the field appearance vanished: {text}"
    );
    assert!(
        text.contains("APPROVED"),
        "the stamp appearance vanished: {text}"
    );

    // An independent renderer, rather than Titan's own reader, proves that
    // invoking the old appearance streams reproduces the visible page.
    let rendered_before = render_page(&interactive, 0, 1.0).expect("render interactive");
    let rendered_after = render_page(&result.bytes, 0, 1.0).expect("render flattened");
    let changed = differing_pixels(&rendered_before, &rendered_after);
    assert!(
        changed < 128,
        "flattening changed {changed} visible pixels instead of preserving the page"
    );
}

#[test]
fn an_unstored_annotation_appearance_refuses_the_whole_operation() {
    let source = fixture("titan-annotated.pdf");
    let error = flatten_pdf(&source).expect_err("foreign marks have no /AP");
    assert!(error.to_string().contains("normal appearance"), "{error}");

    // The pure bytes API cannot leave a half-flattened document behind. The
    // original remains independently parseable with all of its annotations.
    let parsed = PdfDocument::parse(&source).expect("source remains usable");
    assert!(page_has_annotations(&parsed, 0));
    assert!(parsed.catalog().expect("catalog").contains("AcroForm"));
}

#[test]
fn page_working_data_refuses_before_a_mark_is_moved_into_content() {
    let source = fixture("titan-pieceinfo.pdf");
    let mut edited = Document::open(&source, FormatId::Pdf).expect("open");
    edited
        .add_pdf_canvas_stamp(
            0,
            bounds(100.0, 250.0, 180.0, 60.0),
            "REVIEWED".to_string(),
            style(),
            "Titan".to_string(),
        )
        .expect("annotations do not rewrite /PieceInfo content");
    let interactive = edited.encode().expect("save annotation");
    let error = flatten_pdf(&interactive).expect_err("flattening does rewrite page content");
    assert!(error.to_string().contains("PieceInfo"), "{error}");

    let parsed = PdfDocument::parse(&interactive).expect("interactive file stays valid");
    assert!(page_has_annotations(&parsed, 0));
}

#[test]
fn xfa_refuses_instead_of_dropping_its_parallel_form_content() {
    let source = fixture("titan-xfa.pdf");
    let error = flatten_pdf(&source).expect_err("XFA cannot be flattened faithfully");
    assert!(error.to_string().contains("XFA"), "{error}");
    assert!(PdfDocument::parse(&source).is_ok());
}

#[test]
fn a_tagged_annotation_refuses_before_its_structure_reference_can_dangle() {
    let source = pdf(&[
        b"<< /Type /Catalog /Pages 2 0 R /StructTreeRoot 5 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 100 100] >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Annots [<< /Type /Annot /Subtype /Square /Rect [10 10 40 40] /StructParent 0 /AP << /N 6 0 R >> >>] >>".to_vec(),
        b"<< /Length 0 >>\nstream\n\nendstream".to_vec(),
        b"<< /Type /StructTreeRoot /ParentTree << /Nums [0 null] >> >>".to_vec(),
        b"<< /Type /XObject /Subtype /Form /BBox [0 0 30 30] /Length 4 >>\nstream\nq Q\nendstream".to_vec(),
    ]);
    let error = flatten_pdf(&source).expect_err("tagged annotation cannot be detached alone");
    assert!(error.to_string().contains("structure tree"), "{error}");
    let parsed = PdfDocument::parse(&source).expect("source");
    assert!(page_has_annotations(&parsed, 0));
}

#[test]
fn an_appearance_is_installed_and_its_matrix_is_respected() {
    let program = b"1 0 0 rg 0 0 10 20 re f\n";
    let page_program = b"2 0 0 2 10 10 cm\n0 1 0 rg\n";
    let source = pdf(&[
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 200 200] /Resources << >> >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Annots [<< /Type /Annot /Subtype /Square /Rect [40 60 140 110] /AP << /N 5 0 R >> >>] >>".to_vec(),
        format!(
            "<< /Length {} >>\nstream\n{}endstream",
            page_program.len(),
            String::from_utf8_lossy(page_program)
        )
        .into_bytes(),
        format!(
            "<< /Type /XObject /Subtype /Form /BBox [0 0 10 20] /Matrix [0 1 -1 0 20 0] /Length {} >>\nstream\n{}endstream",
            program.len(),
            String::from_utf8_lossy(program)
        )
        .into_bytes(),
    ]);
    let parsed_source = PdfDocument::parse(&source).expect("parse source");
    assert_eq!(
        pages(&parsed_source).len(),
        1,
        "synthetic source has no page"
    );
    let before = render_page(&source, 0, 1.0).expect("render source");
    let result = flatten_pdf(&source).expect("flatten direct appearance");
    assert_eq!(result.report.annotation_appearances_flattened, 1);
    let parsed = PdfDocument::parse(&result.bytes).expect("parse");
    assert!(!page_has_annotations(&parsed, 0));
    let page = &pages(&parsed)[0];
    let xobjects = parsed
        .resolve_in(&page.resources, "XObject")
        .and_then(Object::as_dict)
        .expect("flattened XObject resource");
    assert!(
        xobjects
            .get("TitanFlat1")
            .and_then(Object::as_reference)
            .is_some(),
        "the appearance was not installed as a page XObject"
    );
    // The annotation's matrix turns its 10x20 BBox into a 20x10 box. Mapping
    // that into a 100x50 Rect is therefore a scale of five followed by the
    // Rect's translation; ignoring /Matrix would produce 10 and 2.5 instead.
    let suffix = contents_bytes(&parsed, page);
    assert!(
        String::from_utf8_lossy(&suffix).contains("5 0 0 5 40 60 cm"),
        "the appearance /Matrix was not included in placement: {}",
        String::from_utf8_lossy(&suffix)
    );
    let content_parts = page
        .dict
        .get("Contents")
        .map(|value| parsed.resolve(value))
        .and_then(Object::as_array)
        .expect("content parts");
    assert_eq!(
        parsed.stream_data(&content_parts[0]).as_deref(),
        Some(b"q\n".as_slice()),
        "the foreign graphics state is not isolated"
    );
    assert!(
        suffix.starts_with(b"Q\n"),
        "the foreign transformation leaked into the appearance"
    );
    let after = render_page(&result.bytes, 0, 1.0).expect("render flattened");
    let changed = differing_pixels(&before, &after);
    assert!(changed < 8, "graphics isolation changed {changed} pixels");
}

#[test]
fn a_real_password_is_used_again_for_the_encrypted_incremental_update() {
    let source = fixture("titan-encrypted-userpw.pdf");
    let mut edited =
        Document::open_with_password(&source, FormatId::Pdf, Some("opensesame")).expect("open");
    edited
        .add_pdf_canvas_stamp(
            0,
            bounds(100.0, 250.0, 180.0, 60.0),
            "PRIVATE".to_string(),
            style(),
            "Titan".to_string(),
        )
        .expect("stamp");
    let interactive = edited.encode().expect("encrypted save");

    let result = flatten_pdf_with_password(&interactive, "opensesame").expect("flatten");
    assert!(result.bytes.starts_with(&interactive));
    assert!(
        PdfDocument::parse(&result.bytes).is_err(),
        "flattening silently removed the password"
    );
    assert!(PdfDocument::parse_with_password(&result.bytes, "wrong").is_err());
    let reopened =
        PdfDocument::parse_with_password(&result.bytes, "opensesame").expect("reopen protected");
    assert!(!page_has_annotations(&reopened, 0));
    assert_eq!(result.report.annotation_appearances_flattened, 1);
}
