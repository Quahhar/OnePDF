//! Positioned PDF canvas and scanned-page OCR ingestion.

use one_pdf::codec::pdf::annot::PdfAnnotationStyle;
use one_pdf::codec::pdf::canvas::{
    PdfCanvas, PdfCanvasAlignment, PdfCanvasBlendMode, PdfCanvasBounds, PdfCanvasColor,
    PdfCanvasDistribution, PdfCanvasEditOutcome, PdfCanvasElement, PdfCanvasElementKind,
    PdfCanvasImageCrop, PdfCanvasImageMask, PdfCanvasPoint, PdfCanvasTextPatch,
    PdfDocumentDecorationKind, PdfOcrBlock, PdfOcrBox, PdfOcrLine, PdfOcrPageResult, PdfOcrWord,
};
use one_pdf::codec::pdf::document::PdfDocument;
use one_pdf::codec::pdf::object::Object;
use one_pdf::codec::pdf::page::{page_content, pages};
use one_pdf::codec::pdf::raster::render_page;
use one_pdf::codec::pdf::text::form_use_counts;
use one_pdf::codec::FormatId;
use one_pdf::core::document::Document;

fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|error| panic!("missing fixture {path}: {error}"))
}

fn box_at(left: f64, top: f64, right: f64, bottom: f64) -> PdfOcrBox {
    PdfOcrBox {
        left,
        top,
        right,
        bottom,
    }
}

fn scanned_result(page_index: u32) -> PdfOcrPageResult {
    PdfOcrPageResult {
        page_index,
        image_width: 1224,
        image_height: 1584,
        engine: "test-engine".to_string(),
        script: Some("latin".to_string()),
        blocks: vec![PdfOcrBlock {
            bounds: box_at(0.08, 0.08, 0.72, 0.22),
            lines: vec![PdfOcrLine {
                text: "Scanned \u{20bb7} text".to_string(),
                bounds: box_at(0.1, 0.1, 0.7, 0.2),
                confidence: Some(0.94),
                language: Some("en".to_string()),
                rotation_degrees: Some(0.0),
                words: vec![
                    PdfOcrWord {
                        text: "Scanned".to_string(),
                        bounds: box_at(0.1, 0.1, 0.3, 0.2),
                        confidence: Some(0.95),
                        language: Some("en".to_string()),
                        rotation_degrees: Some(0.0),
                    },
                    PdfOcrWord {
                        text: "\u{20bb7}".to_string(),
                        bounds: box_at(0.32, 0.1, 0.38, 0.2),
                        confidence: Some(0.9),
                        language: Some("zh-Hans".to_string()),
                        rotation_degrees: Some(0.0),
                    },
                    PdfOcrWord {
                        text: "text".to_string(),
                        bounds: box_at(0.4, 0.1, 0.55, 0.2),
                        confidence: Some(0.96),
                        language: Some("en".to_string()),
                        rotation_degrees: Some(0.0),
                    },
                ],
            }],
        }],
    }
}

fn latin_scanned_result(page_index: u32) -> PdfOcrPageResult {
    let mut result = scanned_result(page_index);
    let line = &mut result.blocks[0].lines[0];
    line.text = "Scanned text".to_string();
    line.words.remove(1);
    line.words[1].bounds = box_at(0.32, 0.1, 0.48, 0.2);
    result
}

fn apply_document_ocr(
    document: &mut Document,
    results: Vec<PdfOcrPageResult>,
) -> one_pdf::codec::pdf::canvas::PdfOcrApplyOutcome {
    let plan = document.pdf_ocr_plan().expect("OCR plan");
    document
        .apply_pdf_ocr(plan.document_revision, &plan.source_fingerprint, results)
        .expect("apply OCR")
}

fn apply_canvas_ocr(
    canvas: &mut PdfCanvas,
    current_revision: u64,
    results: Vec<PdfOcrPageResult>,
) -> one_pdf::core::error::Result<one_pdf::codec::pdf::canvas::PdfOcrApplyOutcome> {
    let plan = canvas.ocr_plan(0);
    canvas.apply_ocr(
        plan.document_revision,
        current_revision,
        &plan.source_fingerprint,
        results,
    )
}

#[test]
fn the_canvas_uses_pdf_geometry_for_born_digital_text() {
    let canvas = PdfCanvas::from_bytes(&fixture("titan-sample.pdf")).expect("canvas");
    let first = &canvas.pages()[0];
    let title = first
        .elements
        .iter()
        .find(|element| element.text.as_deref() == Some("Titan reads PDFs"))
        .expect("title canvas object");

    assert_eq!(title.kind, PdfCanvasElementKind::Text);
    assert!((title.bounds.left - 72.0).abs() < 0.01);
    assert!(title.bounds.top > 40.0 && title.bounds.top < 80.0);
    assert!(title.bounds.width > 150.0 && title.bounds.width < 220.0);
    assert!(!title.invisible);
    assert!(title.source_operation.is_some());

    let hits = first.hit_test(PdfCanvasPoint {
        x: title.bounds.left + 1.0,
        y: title.bounds.top + 1.0,
    });
    assert_eq!(hits.first().map(|element| element.id), Some(title.id));
}

#[test]
fn ocr_is_planned_only_for_image_only_pages() {
    let document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    let plan = document.pdf_ocr_plan().expect("plan");
    assert_eq!(plan.document_revision, 0);
    assert_eq!(plan.pages.len(), 1);
    assert_eq!(plan.pages[0].page_index, 2);
    assert_eq!(
        (plan.pages[0].width_points, plan.pages[0].height_points),
        (612.0, 792.0)
    );
}

#[test]
fn ocr_words_become_positioned_searchable_canvas_objects() {
    let original = fixture("titan-sample.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    let outcome = apply_document_ocr(&mut document, vec![scanned_result(2)]);

    assert_eq!(outcome.pages_applied, 1);
    assert_eq!(outcome.words_added, 3);
    assert_eq!(outcome.remaining_pages, 0);
    assert!(outcome.text.ends_with("Scanned \u{20bb7} text"));

    let page = document.pdf_canvas_page(2).expect("page");
    assert!(page.ocr_complete);
    let word = page
        .elements
        .iter()
        .find(|element| element.text.as_deref() == Some("\u{20bb7}"))
        .expect("OCR word");
    assert_eq!(word.kind, PdfCanvasElementKind::OcrText);
    assert_eq!(word.bounds.left, 0.32 * 612.0);
    assert_eq!(word.bounds.top, 0.1 * 792.0);
    assert_eq!(word.block_index, Some(0));
    assert_eq!(word.line_index, Some(0));
    assert_eq!(word.word_index, Some(1));

    let stats = document.stats();
    assert!(!stats.dirty);
    assert_eq!(stats.revision, 0);
    assert_eq!(document.encode().expect("unchanged save"), original);
}

#[test]
fn utf16_page_ranges_are_rebuilt_after_ocr() {
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    apply_document_ocr(&mut document, vec![scanned_result(2)]);
    let text: Vec<u16> = document.text().encode_utf16().collect();
    for page in document.pdf_canvas_pages().expect("pages") {
        let start = page.text_start as usize;
        let end = page.text_end as usize;
        assert_eq!(String::from_utf16_lossy(&text[start..end]), page.text());
    }
    assert_eq!(
        document
            .pdf_canvas_page(2)
            .unwrap()
            .text()
            .encode_utf16()
            .count(),
        15
    );
}

/// Apply a patch the way the caller holding its own copy of the text would.
fn apply_patch(text: &str, patch: &PdfCanvasTextPatch) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut out = units[..patch.start as usize].to_vec();
    out.extend(patch.replacement.encode_utf16());
    out.extend_from_slice(&units[patch.end as usize..]);
    String::from_utf16(&out).expect("a patched document is still valid UTF-16")
}

/// The document text worked out from the pages alone, owing nothing to the
/// buffer the splice writes into.
fn text_from_pages(document: &Document) -> String {
    document
        .pdf_canvas_pages()
        .expect("pages")
        .iter()
        .map(|page| page.text())
        .collect::<Vec<_>>()
        .join("\n")
}

fn first_text_element_on(document: &Document, page_index: u32) -> u32 {
    document
        .pdf_canvas_page(page_index)
        .expect("page")
        .elements
        .iter()
        .find(|element| element.kind == PdfCanvasElementKind::Text && !element.locked)
        .unwrap_or_else(|| panic!("page {page_index} draws no editable text"))
        .id
}

#[test]
fn an_edit_reports_only_the_text_that_changed() {
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    let before = document.text();
    // The second page, not the first: a patch addressed relative to its own
    // page instead of the document would still land correctly at offset zero.
    let element = first_text_element_on(&document, 1);
    let untouched = document
        .pdf_canvas_page(0)
        .expect("page")
        .text()
        .to_string();
    assert!(
        !untouched.is_empty(),
        "the first page needs text to preserve"
    );

    // A different length to the text it replaces, so an end offset taken after
    // the edit rather than before it lands in the wrong place.
    let outcome = document
        .replace_pdf_canvas_text(element, "Rewritten by the differential test".to_string())
        .expect("replace text");

    let patch = outcome.text_patch.expect("a text edit reports its splice");
    assert_eq!(
        apply_patch(&before, &patch),
        document.text(),
        "patching the caller's copy must give what the document now holds"
    );
    assert_eq!(
        document.text(),
        text_from_pages(&document),
        "the spliced buffer must match a rebuild from the pages"
    );
    // The point of the patch: the untouched page is not in the payload.
    assert!(
        !patch.replacement.contains(&untouched),
        "the splice carries page 1 only, not the whole document"
    );
    assert!(
        patch.start > 0,
        "page 1 does not start at the document head"
    );
}

#[test]
fn a_structural_change_asks_the_caller_to_re_read_the_text() {
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");

    // Adding a page moves every range after it, so no single splice describes
    // the change and the caller is told to re-read instead.
    let outcome = document
        .add_pdf_canvas_page(1, 612.0, 792.0)
        .expect("add page");
    assert!(
        outcome.text_patch.is_none(),
        "a page insertion cannot be described as one splice"
    );
    assert_eq!(document.text(), text_from_pages(&document));
}

#[test]
fn every_kind_of_canvas_edit_leaves_the_text_and_the_pages_agreeing() {
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    let text_element = first_text_element_on(&document, 0);
    let second_page_element = first_text_element_on(&document, 1);

    /// One named edit, so the sweep can drive them all the same way.
    type Step<'a> = (
        &'a str,
        Box<dyn FnMut(&mut Document) -> PdfCanvasEditOutcome>,
    );

    // Driven as a list so a newly added operation is one line away from being
    // covered, rather than needing a test of its own that nobody writes.
    let mut run: Vec<Step<'_>> = vec![
        (
            "replace text",
            Box::new(move |document: &mut Document| {
                document
                    .replace_pdf_canvas_text(text_element, "much longer replacement text".into())
                    .expect("replace")
            }),
        ),
        (
            "replace text on a later page",
            Box::new(move |document: &mut Document| {
                document
                    .replace_pdf_canvas_text(second_page_element, "short".into())
                    .expect("replace on page 1")
            }),
        ),
        (
            "add text",
            Box::new(|document: &mut Document| {
                document
                    .add_pdf_canvas_text(
                        0,
                        PdfCanvasBounds {
                            left: 72.0,
                            top: 200.0,
                            width: 300.0,
                            height: 24.0,
                        },
                        "Added run".into(),
                        None,
                        12.0,
                        0.0,
                        None,
                    )
                    .expect("add text")
            }),
        ),
        (
            "move an element",
            Box::new(move |document: &mut Document| {
                document
                    .transform_pdf_canvas_element(
                        text_element,
                        PdfCanvasBounds {
                            left: 100.0,
                            top: 300.0,
                            width: 200.0,
                            height: 20.0,
                        },
                        0.0,
                    )
                    .expect("transform")
            }),
        ),
        (
            "delete an element",
            Box::new(move |document: &mut Document| {
                document
                    .delete_pdf_canvas_element(text_element)
                    .expect("delete element")
            }),
        ),
        (
            "add a page",
            Box::new(|document: &mut Document| {
                document
                    .add_pdf_canvas_page(1, 612.0, 792.0)
                    .expect("add page")
            }),
        ),
        (
            "reorder pages",
            Box::new(|document: &mut Document| {
                document.reorder_pdf_canvas_page(0, 2).expect("reorder")
            }),
        ),
        (
            "delete a page",
            Box::new(|document: &mut Document| {
                document.delete_pdf_canvas_page(1).expect("delete page")
            }),
        ),
        (
            "undo",
            Box::new(|document: &mut Document| document.undo_pdf_canvas().expect("undo")),
        ),
        (
            "redo",
            Box::new(|document: &mut Document| document.redo_pdf_canvas().expect("redo")),
        ),
    ];

    for (name, step) in run.iter_mut() {
        let before = document.text();
        let outcome = step(&mut document);
        let after = document.text();
        assert_eq!(
            after,
            text_from_pages(&document),
            "after {name} the flat text disagrees with the pages"
        );
        if let Some(patch) = &outcome.text_patch {
            assert_eq!(
                apply_patch(&before, patch),
                after,
                "after {name} the reported splice does not reproduce the new text"
            );
        } else {
            // No patch is only honest when the caller could not have applied
            // one; a step that left the text alone should have said so.
            assert_ne!(
                before, after,
                "{name} changed no text, so it should have reported an empty splice rather than a re-read"
            );
        }
    }
}

#[test]
fn ocr_spacing_and_punctuation_remain_canonical_after_editor_only_changes() {
    let mut result = scanned_result(2);
    result.blocks[0].lines = vec![
        PdfOcrLine {
            text: "Hello, world!".to_string(),
            bounds: box_at(0.1, 0.1, 0.7, 0.18),
            confidence: Some(0.95),
            language: Some("en".to_string()),
            rotation_degrees: Some(0.0),
            words: vec![
                PdfOcrWord {
                    text: "Hello,".to_string(),
                    bounds: box_at(0.1, 0.1, 0.3, 0.18),
                    confidence: Some(0.95),
                    language: Some("en".to_string()),
                    rotation_degrees: Some(0.0),
                },
                PdfOcrWord {
                    text: "world!".to_string(),
                    bounds: box_at(0.34, 0.1, 0.55, 0.18),
                    confidence: Some(0.95),
                    language: Some("en".to_string()),
                    rotation_degrees: Some(0.0),
                },
            ],
        },
        PdfOcrLine {
            text: "你好世界".to_string(),
            bounds: box_at(0.1, 0.22, 0.5, 0.3),
            confidence: Some(0.94),
            language: Some("zh-Hans".to_string()),
            rotation_degrees: Some(0.0),
            words: vec![
                PdfOcrWord {
                    text: "你好".to_string(),
                    bounds: box_at(0.1, 0.22, 0.28, 0.3),
                    confidence: Some(0.94),
                    language: Some("zh-Hans".to_string()),
                    rotation_degrees: Some(0.0),
                },
                PdfOcrWord {
                    text: "世界".to_string(),
                    bounds: box_at(0.28, 0.22, 0.46, 0.3),
                    confidence: Some(0.94),
                    language: Some("zh-Hans".to_string()),
                    rotation_degrees: Some(0.0),
                },
            ],
        },
    ];
    let mut canvas = PdfCanvas::from_bytes(&fixture("titan-sample.pdf")).expect("canvas");
    apply_canvas_ocr(&mut canvas, 0, vec![result]).expect("OCR");
    assert!(canvas.text().ends_with("Hello, world!\n你好世界"));

    let first = canvas
        .page(2)
        .unwrap()
        .elements
        .iter()
        .find(|element| element.text.as_deref() == Some("Hello,"))
        .unwrap()
        .id;
    canvas.set_element_locked(first, true).expect("lock");
    assert!(canvas.text().ends_with("Hello, world!\n你好世界"));
}

#[test]
fn ocr_cannot_replace_an_exact_pdf_text_layer() {
    let mut canvas = PdfCanvas::from_bytes(&fixture("titan-sample.pdf")).expect("canvas");
    let error = apply_canvas_ocr(&mut canvas, 0, vec![scanned_result(0)])
        .expect_err("born-digital page must refuse OCR");
    assert!(error.to_string().contains("already has a PDF text layer"));
}

#[test]
fn a_mixed_page_gains_words_over_its_picture_and_keeps_the_text_it_had() {
    // J2. A page that is half typed and half scanned used to refuse OCR
    // outright, because recognition is planned per page and running it would
    // have written a second copy of every already-searchable word. Recognition
    // still reads the whole page; the duplicates are dropped here instead.
    let mut canvas = PdfCanvas::from_bytes(&fixture("titan-sample.pdf")).expect("canvas");
    let page = &canvas.pages()[0];
    assert!(
        !page.needs_ocr,
        "this fixture page is expected to have real text"
    );
    let text_before = page
        .elements
        .iter()
        .filter(|element| element.kind == PdfCanvasElementKind::Text)
        .count();
    let (width, height) = (page.width, page.height);

    // One word over the existing text and one well clear of it. Bounds are
    // normalized, so put the second in the lower third of the page.
    let occupied = canvas.pages()[0]
        .elements
        .iter()
        .filter(|element| element.kind == PdfCanvasElementKind::Text)
        .map(|element| element.bounds.bottom())
        .fold(0.0f64, f64::max);
    let clear_top = (occupied / height + 0.05).min(0.85);

    let mut result = latin_scanned_result(0);
    let line = &mut result.blocks[0].lines[0];
    line.words[1].bounds = box_at(0.1, clear_top, 0.4, clear_top + 0.05);
    line.bounds = box_at(0.05, 0.05, 0.9, clear_top + 0.1);
    result.blocks[0].bounds = line.bounds;

    let outcome = apply_canvas_ocr(&mut canvas, 0, vec![result])
        .expect("a page with a picture on it accepts recognition");
    assert_eq!(
        outcome.words_added, 1,
        "the word over existing text should have been dropped as a duplicate"
    );

    let page = &canvas.pages()[0];
    assert_eq!(
        page.elements
            .iter()
            .filter(|element| element.kind == PdfCanvasElementKind::Text)
            .count(),
        text_before,
        "the page's own text must be untouched"
    );
    let recognized: Vec<&PdfCanvasElement> = page
        .elements
        .iter()
        .filter(|element| element.kind == PdfCanvasElementKind::OcrText)
        .collect();
    assert_eq!(recognized.len(), 1);
    assert!(
        recognized[0].bounds.top > occupied,
        "the surviving word is not the one clear of the text: {:?}",
        recognized[0].bounds
    );
    let _ = width;
}

#[test]
fn stale_or_malformed_ocr_is_rejected_before_mutation() {
    let mut canvas = PdfCanvas::from_bytes(&fixture("titan-sample.pdf")).expect("canvas");
    let stale =
        apply_canvas_ocr(&mut canvas, 1, vec![scanned_result(2)]).expect_err("stale result");
    assert!(stale.to_string().contains("revision 0"));
    assert!(!canvas.page(2).unwrap().ocr_complete);

    let mut invalid = scanned_result(2);
    invalid.blocks[0].lines[0].words[0].bounds.right = f64::NAN;
    let malformed = apply_canvas_ocr(&mut canvas, 0, vec![invalid]).expect_err("malformed bounds");
    assert!(malformed.to_string().contains("non-finite bounding box"));
    assert!(!canvas.page(2).unwrap().ocr_complete);
}

#[test]
fn duplicate_pages_and_wrong_render_rotation_are_rejected() {
    let mut canvas = PdfCanvas::from_bytes(&fixture("titan-sample.pdf")).expect("canvas");
    let duplicate = apply_canvas_ocr(&mut canvas, 0, vec![scanned_result(2), scanned_result(2)])
        .expect_err("duplicate page");
    assert!(duplicate.to_string().contains("more than once"));

    let mut sideways = scanned_result(2);
    sideways.image_width = 1584;
    sideways.image_height = 1224;
    let rotation = apply_canvas_ocr(&mut canvas, 0, vec![sideways]).expect_err("wrong rotation");
    assert!(rotation.to_string().contains("aspect ratio"));
}

#[test]
fn empty_recognition_is_a_completed_blank_scan() {
    let mut result = scanned_result(2);
    result.blocks.clear();
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    let outcome = apply_document_ocr(&mut document, vec![result]);
    assert_eq!(outcome.words_added, 0);
    assert_eq!(outcome.remaining_pages, 0);
    assert!(document.pdf_canvas_page(2).unwrap().ocr_complete);
}

#[test]
fn flat_text_edits_after_ocr_refuse_an_unsafe_save() {
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    apply_document_ocr(&mut document, vec![scanned_result(2)]);
    let end = document.text().encode_utf16().count();
    document.insert(end, " more").expect("edit buffer");
    let error = document.encode().expect_err("unsafe flat save");
    assert!(error
        .to_string()
        .contains("positioned PDF canvas edit operations"));
}

#[test]
fn canvas_text_edits_are_patched_append_only() {
    let original = fixture("titan-sample.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    let title = document
        .pdf_canvas_page(0)
        .unwrap()
        .elements
        .iter()
        .find(|element| element.text.as_deref() == Some("Titan reads PDFs"))
        .unwrap()
        .id;
    let outcome = document
        .replace_pdf_canvas_text(title, "Titan opens PDFs".to_string())
        .expect("canvas text edit");
    assert!(outcome.can_undo);
    assert!(document.stats().dirty);

    let edited = document.encode().expect("incremental canvas save");
    assert!(edited.starts_with(&original));
    let reopened = Document::open(&edited, FormatId::Pdf).expect("reopen");
    assert!(reopened.text().starts_with("Titan opens PDFs"));
}

#[test]
fn an_image_can_be_moved_resized_deleted_and_duplicated() {
    let original = fixture("titan-sample.pdf");
    let mut moved = Document::open(&original, FormatId::Pdf).expect("open");
    let image = moved
        .pdf_canvas_page(2)
        .unwrap()
        .elements
        .iter()
        .find(|element| element.kind == PdfCanvasElementKind::Image)
        .unwrap()
        .clone();
    let target = PdfCanvasBounds {
        left: 180.0,
        top: 220.0,
        width: 240.0,
        height: 160.0,
    };
    moved
        .transform_pdf_canvas_element(image.id, target, 0.0)
        .expect("transform image");
    let moved_bytes = moved.encode().expect("save transformed image");
    assert!(moved_bytes.starts_with(&original));
    let reopened = Document::open(&moved_bytes, FormatId::Pdf).expect("reopen moved");
    let moved_image = reopened
        .pdf_canvas_page(2)
        .unwrap()
        .elements
        .iter()
        .find(|element| element.kind == PdfCanvasElementKind::Image)
        .unwrap();
    assert!((moved_image.bounds.left - target.left).abs() < 0.1);
    assert!((moved_image.bounds.top - target.top).abs() < 0.1);
    assert!((moved_image.bounds.width - target.width).abs() < 0.1);
    assert!((moved_image.bounds.height - target.height).abs() < 0.1);

    let mut duplicated = Document::open(&original, FormatId::Pdf).expect("open");
    duplicated
        .duplicate_pdf_canvas_element(image.id)
        .expect("duplicate image");
    let duplicate_bytes = duplicated.encode().expect("save duplicate");
    let duplicate_canvas = PdfCanvas::from_bytes(&duplicate_bytes).expect("duplicate canvas");
    assert_eq!(
        duplicate_canvas.pages()[2]
            .elements
            .iter()
            .filter(|element| element.kind == PdfCanvasElementKind::Image)
            .count(),
        2
    );

    let mut deleted = Document::open(&original, FormatId::Pdf).expect("open");
    deleted
        .delete_pdf_canvas_element(image.id)
        .expect("delete image");
    let deleted_bytes = deleted.encode().expect("save deletion");
    let deleted_canvas = PdfCanvas::from_bytes(&deleted_bytes).expect("deleted canvas");
    assert!(deleted_canvas.pages()[2]
        .elements
        .iter()
        .all(|element| element.kind != PdfCanvasElementKind::Image));
}

#[test]
fn new_text_is_written_in_the_colour_it_was_asked_for() {
    let original = fixture("titan-sample.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    let red = PdfCanvasColor {
        red: 0.8,
        green: 0.1,
        blue: 0.1,
    };
    document
        .add_pdf_canvas_text(
            0,
            PdfCanvasBounds {
                left: 80.0,
                top: 320.0,
                width: 200.0,
                height: 18.0,
            },
            "Overdue".to_string(),
            None,
            16.0,
            0.0,
            Some(red),
        )
        .expect("add text");
    let reopened =
        Document::open(&document.encode().expect("save"), FormatId::Pdf).expect("reopen");
    let block = reopened
        .pdf_text_blocks(0)
        .expect("blocks")
        .into_iter()
        .find(|block| block.text == "Overdue")
        .expect("the new paragraph");
    let color = block.color.expect("a colour");
    assert!(
        (color.red - red.red).abs() < 0.02 && color.blue < 0.2,
        "written in the colour asked for: {color:?}"
    );

    // Unstated is the PDF default, which is black, never the viewer's idea of
    // a text colour.
    let mut plain = Document::open(&original, FormatId::Pdf).expect("open");
    plain
        .add_pdf_canvas_text(
            0,
            PdfCanvasBounds {
                left: 80.0,
                top: 360.0,
                width: 200.0,
                height: 18.0,
            },
            "Plain".to_string(),
            None,
            16.0,
            0.0,
            None,
        )
        .expect("add text");
    let reopened = Document::open(&plain.encode().expect("save"), FormatId::Pdf).expect("reopen");
    let block = reopened
        .pdf_text_blocks(0)
        .expect("blocks")
        .into_iter()
        .find(|block| block.text == "Plain")
        .expect("the new paragraph");
    assert!(
        block
            .color
            .is_none_or(|color| color.red < 0.05 && color.green < 0.05 && color.blue < 0.05),
        "{:?}",
        block.color
    );
}

#[test]
fn new_canvas_text_is_written_with_a_page_resource() {
    let original = fixture("titan-sample.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    let outcome = document
        .add_pdf_canvas_text(
            0,
            PdfCanvasBounds {
                left: 80.0,
                top: 300.0,
                width: 180.0,
                height: 18.0,
            },
            "Canvas note".to_string(),
            None,
            16.0,
            0.0,
            None,
        )
        .expect("add text");
    assert_eq!(
        outcome
            .element
            .as_ref()
            .and_then(|element| element.text.as_deref()),
        Some("Canvas note")
    );
    let edited = document.encode().expect("save new text");
    let reopened = PdfCanvas::from_bytes(&edited).expect("reopen");
    let note = reopened.pages()[0]
        .elements
        .iter()
        .find(|element| element.text.as_deref() == Some("Canvas note"))
        .expect("new text object");
    assert!((note.bounds.left - 80.0).abs() < 0.1);
}

#[test]
fn a_text_object_can_be_dragged_and_resized_without_moving_its_neighbours() {
    let original = fixture("titan-sample.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    let title = document
        .pdf_canvas_page(0)
        .unwrap()
        .elements
        .iter()
        .find(|element| element.text.as_deref() == Some("Titan reads PDFs"))
        .unwrap()
        .clone();
    let target = PdfCanvasBounds {
        left: 140.0,
        top: 180.0,
        width: title.bounds.width * 0.7,
        height: title.bounds.height * 1.25,
    };
    document
        .transform_pdf_canvas_element(title.id, target, 8.0)
        .expect("transform text");
    let edited = document.encode().expect("save transformed text");
    assert!(edited.starts_with(&original));
    let reopened = PdfCanvas::from_bytes(&edited).expect("reopen");
    let titles: Vec<_> = reopened.pages()[0]
        .elements
        .iter()
        .filter(|element| element.text.as_deref() == Some("Titan reads PDFs"))
        .collect();
    assert_eq!(titles.len(), 1);
    assert!((titles[0].bounds.left - target.left).abs() < 1.0);
    assert!((titles[0].bounds.top - target.top).abs() < 2.0);
    assert!((titles[0].rotation_degrees - 8.0).abs() < 0.2);
}

#[test]
fn canvas_commands_undo_and_redo_exact_geometry() {
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    let image = document
        .pdf_canvas_page(2)
        .unwrap()
        .elements
        .iter()
        .find(|element| element.kind == PdfCanvasElementKind::Image)
        .unwrap()
        .clone();
    let target = PdfCanvasBounds {
        left: image.bounds.left + 25.0,
        top: image.bounds.top + 30.0,
        width: image.bounds.width * 0.5,
        height: image.bounds.height * 0.75,
    };
    document
        .transform_pdf_canvas_element(image.id, target, 12.0)
        .expect("move");
    assert_eq!(
        document
            .pdf_canvas_page(2)
            .unwrap()
            .elements
            .iter()
            .find(|element| element.id == image.id)
            .unwrap()
            .bounds,
        target
    );
    document.undo_pdf_canvas().expect("undo");
    assert_eq!(
        document
            .pdf_canvas_page(2)
            .unwrap()
            .elements
            .iter()
            .find(|element| element.id == image.id)
            .unwrap()
            .bounds,
        image.bounds
    );
    document.redo_pdf_canvas().expect("redo");
    assert_eq!(
        document
            .pdf_canvas_page(2)
            .unwrap()
            .elements
            .iter()
            .find(|element| element.id == image.id)
            .unwrap()
            .bounds,
        target
    );
}

#[test]
fn page_resize_add_delete_and_reorder_are_incremental() {
    let original = fixture("titan-sample.pdf");
    let mut resized = Document::open(&original, FormatId::Pdf).expect("open");
    resized
        .resize_pdf_canvas_page(0, 500.0, 700.0)
        .expect("resize page");
    let bytes = resized.encode().expect("save page size");
    assert!(bytes.starts_with(&original));
    let canvas = PdfCanvas::from_bytes(&bytes).expect("reopen resized");
    assert_eq!(
        (canvas.pages()[0].width, canvas.pages()[0].height),
        (500.0, 700.0)
    );

    let mut added = Document::open(&original, FormatId::Pdf).expect("open");
    added
        .add_pdf_canvas_page(1, 612.0, 792.0)
        .expect("model page");
    let added_bytes = added.encode().expect("save added page");
    assert!(added_bytes.starts_with(&original));
    let added_canvas = PdfCanvas::from_bytes(&added_bytes).expect("reopen added page");
    assert_eq!(added_canvas.pages().len(), 4);
    assert!(added_canvas.pages()[1].text().is_empty());

    let mut deleted = Document::open(&original, FormatId::Pdf).expect("open");
    deleted.delete_pdf_canvas_page(1).expect("delete page");
    let deleted_bytes = deleted.encode().expect("save deleted page");
    let deleted_canvas = PdfCanvas::from_bytes(&deleted_bytes).expect("reopen deleted pages");
    assert_eq!(deleted_canvas.pages().len(), 2);
    assert!(deleted_canvas.pages()[0]
        .text()
        .starts_with("Titan reads PDFs"));

    let mut reordered = Document::open(&original, FormatId::Pdf).expect("open");
    reordered
        .reorder_pdf_canvas_page(0, 2)
        .expect("reorder page");
    let reordered_bytes = reordered.encode().expect("save reordered pages");
    let reordered_canvas = PdfCanvas::from_bytes(&reordered_bytes).expect("reopen reordered");
    assert!(!reordered_canvas.pages()[0]
        .text()
        .starts_with("Titan reads PDFs"));
    assert!(reordered_canvas.pages()[2]
        .text()
        .starts_with("Titan reads PDFs"));
}

#[test]
fn locked_objects_refuse_mutation_until_unlocked() {
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    let element = document.pdf_canvas_page(0).unwrap().elements[0].clone();
    document
        .set_pdf_canvas_locked(element.id, true)
        .expect("lock");
    let error = document
        .delete_pdf_canvas_element(element.id)
        .expect_err("locked delete");
    assert!(error.to_string().contains("locked"));
    document
        .set_pdf_canvas_locked(element.id, false)
        .expect("unlock");
}

/// A page whose objects are drawn through an `/ExtGState` with real
/// transparency, so the render payload has something to get wrong.
fn form_content_pdf() -> Vec<u8> {
    // A page whose only drawing is one `Do`, and a form that fills a green
    // rectangle inside it. Before K6 the payload held a single opaque Form box
    // and nothing else: the rectangle was invisible to a canvas.
    let page_content = b"q 1 0 0 1 100 100 cm /Fm1 Do Q\n".to_vec();
    let form_content = b"0 1 0 rg 10 10 50 40 re f\n".to_vec();
    let objects: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 612 792] >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R \
           /Resources << /XObject << /Fm1 5 0 R >> >> >>"
            .to_vec(),
        [
            format!("<< /Length {} >>\nstream\n", page_content.len()).into_bytes(),
            page_content,
            b"\nendstream".to_vec(),
        ]
        .concat(),
        [
            format!(
                "<< /Type /XObject /Subtype /Form /BBox [0 0 200 200] /Length {} >>\nstream\n",
                form_content.len()
            )
            .into_bytes(),
            form_content,
            b"\nendstream".to_vec(),
        ]
        .concat(),
    ];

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
fn what_a_form_draws_reaches_the_payload_but_stays_locked() {
    // K6. A form used to be one opaque box. Its contents are on the page and a
    // canvas has to see them, but they cannot be moved on their own, because
    // a form's placement comes from its matrix and the operation that invokes
    // it. Visible and locked is the only honest combination.
    let canvas = PdfCanvas::from_bytes(&form_content_pdf()).expect("canvas");
    let elements = &canvas.pages()[0].elements;

    let form = elements
        .iter()
        .find(|element| element.kind == PdfCanvasElementKind::Form)
        .expect("the form itself is still an element");
    assert!(!form.locked, "the form as a whole stays selectable");

    let inner = elements
        .iter()
        .find(|element| element.kind == PdfCanvasElementKind::VectorPath)
        .expect("the rectangle inside the form never reached the payload");
    assert!(
        inner.locked,
        "an object inside a form must not be offered for editing"
    );
    let paint = inner.path_paint.expect("the inner path reports its paint");
    assert_eq!(
        paint.fill,
        Some(PdfCanvasColor {
            red: 0.0,
            green: 1.0,
            blue: 0.0
        })
    );

    // Placement composes the form's matrix with the `cm` that invoked it: the
    // rectangle sits at user (110, 110), which on a 792-high page is display
    // y 792 - 150 = 642 for its top edge.
    assert!(
        (inner.bounds.left - 110.0).abs() < 1e-6,
        "{:?}",
        inner.bounds
    );
    assert!(
        (inner.bounds.top - 642.0).abs() < 1e-6,
        "{:?}",
        inner.bounds
    );
    assert!(
        (inner.bounds.width - 50.0).abs() < 1e-6,
        "{:?}",
        inner.bounds
    );
    assert!(
        (inner.bounds.height - 40.0).abs() < 1e-6,
        "{:?}",
        inner.bounds
    );
}

fn nested_clip_pdf() -> Vec<u8> {
    // Two nested clips, then a rectangle far larger than either. The inner
    // clip is 200x200 at (100,100); the outer is 150x150 at (50,50), so the
    // visible intersection is 100x100 at (100,100): a payload that reported
    // only the newest clip would claim 200x200.
    let content = b"q 50 50 150 150 re W n\n\
                    q 100 100 200 200 re W n\n\
                    0 0 1 rg 0 0 600 700 re f\n\
                    Q Q\n\
                    1 0 0 rg 400 400 50 50 re f\n"
        .to_vec();
    single_page_pdf(
        content,
        b"<< /Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 612 792] >>",
    )
}

#[test]
fn a_clipped_element_reports_the_shape_and_the_true_intersection() {
    // K4. Without this a canvas draws the whole rectangle, spilling colour
    // across a page the file keeps inside a window.
    let canvas = PdfCanvas::from_bytes(&nested_clip_pdf()).expect("canvas");
    let paths: Vec<&PdfCanvasElement> = canvas.pages()[0]
        .elements
        .iter()
        .filter(|element| element.kind == PdfCanvasElementKind::VectorPath)
        .collect();
    assert_eq!(paths.len(), 2, "clip paths must not become elements");

    let close = |a: f64, b: f64| (a - b).abs() < 1e-6;

    let clipped = paths
        .iter()
        .find(|element| element.bounds.width > 500.0)
        .expect("the big filled rectangle");
    let bounds = clipped.clip_bounds.expect("the element is clipped");
    // Display space puts y=0 at the top: user y 100..300 on a 792-high page is
    // display 492..692, and the outer clip's 50..200 is display 592..742.
    // Intersecting gives display top 592, height 100.
    assert!(close(bounds.left, 100.0), "left {}", bounds.left);
    assert!(close(bounds.width, 100.0), "width {}", bounds.width);
    assert!(close(bounds.top, 592.0), "top {}", bounds.top);
    assert!(close(bounds.height, 100.0), "height {}", bounds.height);
    assert!(
        !clipped.clip_points.is_empty(),
        "the innermost clip shape was not reported"
    );

    // `Q` restores the state twice, so the last rectangle is unclipped.
    let free = paths
        .iter()
        .find(|element| element.bounds.width < 100.0)
        .expect("the small rectangle drawn after Q Q");
    assert_eq!(free.clip_bounds, None, "the clip outlived its q/Q scope");
    assert!(free.clip_points.is_empty());
}

fn vector_paint_pdf() -> Vec<u8> {
    // Four paths whose shape and paint are all different, and none of which is
    // its own bounding box:
    //   * a red 4pt diagonal line: two points, so a payload that kept only the
    //     box would draw a rectangle here
    //   * a green filled triangle: three points, stroke must stay absent
    //   * a rectangle painted with `B`, so it is filled *and* stroked
    //   * a rectangle whose fill is set in CMYK, which has to reach RGB
    let content = b"q 1 0 0 RG 4 w 10 700 m 200 750 l S Q\n\
                    q 0 1 0 rg 300 700 m 400 700 l 350 780 l f Q\n\
                    q 0 0 1 rg 1 0 0 RG 2 w 50 100 200 150 re B Q\n\
                    q 0 1 1 0 k 400 100 50 50 re f Q\n"
        .to_vec();
    single_page_pdf(
        content,
        b"<< /Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 612 792] >>",
    )
}

/// Assemble a one-page PDF around `content` and a caller-supplied page tree.
fn single_page_pdf(content: Vec<u8>, page_tree: &[u8]) -> Vec<u8> {
    let objects: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        page_tree.to_vec(),
        b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>".to_vec(),
        [
            format!("<< /Length {} >>\nstream\n", content.len()).into_bytes(),
            content,
            b"\nendstream".to_vec(),
        ]
        .concat(),
    ];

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
fn a_vector_path_reports_its_real_geometry_and_paint() {
    // K3. A path used to report only its bounding box, so a canvas could draw
    // a rectangle where a diagonal belonged, in a colour it had to guess.
    let canvas = PdfCanvas::from_bytes(&vector_paint_pdf()).expect("canvas");
    let paths: Vec<&PdfCanvasElement> = canvas.pages()[0]
        .elements
        .iter()
        .filter(|element| element.kind == PdfCanvasElementKind::VectorPath)
        .collect();
    assert_eq!(paths.len(), 4, "expected all four painted paths");

    let close = |a: f64, b: f64| (a - b).abs() < 1e-6;

    // The diagonal: two points, not four corners, and they must not share a y
    // or the shape has been flattened into its box.
    let line = paths
        .iter()
        .find(|element| element.path_paint.is_some_and(|paint| paint.fill.is_none()))
        .expect("the stroked line");
    assert_eq!(line.path_points.len(), 2, "{:?}", line.path_points);
    assert!(close(line.path_points[0].x, 10.0));
    assert!(close(line.path_points[1].x, 200.0));
    assert!(
        !close(line.path_points[0].y, line.path_points[1].y),
        "the diagonal was flattened: {:?}",
        line.path_points
    );
    let paint = line.path_paint.expect("paint");
    assert_eq!(
        paint.stroke,
        Some(PdfCanvasColor {
            red: 1.0,
            green: 0.0,
            blue: 0.0
        })
    );
    assert!(close(paint.line_width, 4.0));

    // The filled triangle: three points, filled and not stroked.
    let triangle = paths
        .iter()
        .find(|element| element.path_points.len() == 3)
        .expect("the filled triangle");
    let paint = triangle.path_paint.expect("paint");
    assert_eq!(
        paint.fill,
        Some(PdfCanvasColor {
            red: 0.0,
            green: 1.0,
            blue: 0.0
        })
    );
    assert_eq!(paint.stroke, None, "`f` fills without stroking");

    // `B` paints both, and each side keeps its own colour.
    let both = paths
        .iter()
        .find(|element| {
            element
                .path_paint
                .is_some_and(|paint| paint.fill.is_some() && paint.stroke.is_some())
        })
        .expect("the rectangle painted with B");
    let paint = both.path_paint.expect("paint");
    assert_eq!(
        paint.fill,
        Some(PdfCanvasColor {
            red: 0.0,
            green: 0.0,
            blue: 1.0
        })
    );
    assert_eq!(
        paint.stroke,
        Some(PdfCanvasColor {
            red: 1.0,
            green: 0.0,
            blue: 0.0
        })
    );

    // CMYK has to arrive as RGB: 0 1 1 0 is red, and reporting it verbatim
    // would make a canvas draw cyan.
    let cmyk = paths
        .iter()
        .find(|element| element.bounds.left > 390.0 && element.bounds.left < 410.0)
        .expect("the CMYK rectangle");
    let paint = cmyk.path_paint.expect("paint");
    assert_eq!(
        paint.fill,
        Some(PdfCanvasColor {
            red: 1.0,
            green: 0.0,
            blue: 0.0
        })
    );
}

fn transparent_page_pdf() -> Vec<u8> {
    let content = b"q /GS1 gs 0 0 1 rg 10 10 100 100 re f Q\n\
                    q 0 0 1 rg 200 10 100 100 re f Q\n"
        .to_vec();
    let objects: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 612 792] \
           /Resources << /ExtGState << /GS1 << /Type /ExtGState /ca 0.4 /BM /Multiply >> >> >> >>"
            .to_vec(),
        b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>".to_vec(),
        [
            format!("<< /Length {} >>\nstream\n", content.len()).into_bytes(),
            content,
            b"\nendstream".to_vec(),
        ]
        .concat(),
    ];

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
fn the_pages_own_transparency_reaches_the_render_payload() {
    // K5. The walk always tracked `gs`, but only applied what it read to
    // Titan's own decorations, so every object the *file* drew came back
    // opaque and Normal. A canvas drawing from that payload renders a
    // watermark as a solid block over the text it is supposed to tint.
    let canvas = PdfCanvas::from_bytes(&transparent_page_pdf()).expect("canvas");
    let paths: Vec<_> = canvas.pages()[0]
        .elements
        .iter()
        .filter(|element| element.kind == PdfCanvasElementKind::VectorPath)
        .collect();
    assert_eq!(paths.len(), 2, "expected both filled rectangles");

    let transparent = paths
        .iter()
        .find(|element| element.bounds.left < 100.0)
        .expect("the rectangle drawn through /GS1");
    assert!(
        (transparent.opacity - 0.4).abs() < 1e-9,
        "the page's own /ca never reached the payload: {}",
        transparent.opacity
    );
    assert_eq!(transparent.blend_mode, PdfCanvasBlendMode::Multiply);

    // `Q` restores the state, so the second rectangle must be unaffected.
    let opaque = paths
        .iter()
        .find(|element| element.bounds.left > 100.0)
        .expect("the rectangle drawn outside /GS1");
    assert!((opaque.opacity - 1.0).abs() < 1e-9);
    assert_eq!(opaque.blend_mode, PdfCanvasBlendMode::Normal);
}

#[test]
fn a_written_ocr_layer_keeps_the_scan_and_survives_a_reopen() {
    // The searchable-PDF contract: after saving, the page still looks like the
    // photograph and its words can be found. Converting to an editable blank
    // makes the text real but throws the picture away, which is a different
    // operation for a different purpose.
    let original = fixture("titan-sample.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    apply_document_ocr(&mut document, vec![latin_scanned_result(2)]);
    document
        .persist_pdf_ocr_layer(vec![2])
        .expect("write the recognized words onto the scan");

    let saved = document.encode().expect("save the written layer");
    assert!(
        saved.starts_with(&original),
        "the OCR layer rewrote the file"
    );

    let reopened = PdfCanvas::from_bytes(&saved).expect("reopen the searchable scan");
    let page = &reopened.pages()[2];
    assert!(
        page.elements
            .iter()
            .any(|element| element.kind == PdfCanvasElementKind::Image),
        "the scan was discarded instead of kept underneath"
    );
    assert!(
        page.text().contains("Scanned"),
        "the recognized words did not survive the reopen: {:?}",
        page.text()
    );
    assert!(
        !page.needs_ocr,
        "a page carrying a written text layer must not be planned for OCR again"
    );

    let written: Vec<_> = page
        .elements
        .iter()
        .filter(|element| element.decoration_kind == Some(PdfDocumentDecorationKind::OcrLayer))
        .collect();
    assert!(
        !written.is_empty(),
        "the written layer lost its OcrLayer marker, so a later pass cannot find it"
    );
    assert!(
        written.iter().all(|element| element.invisible),
        "recognized glyphs were painted over the scan instead of drawn invisibly"
    );
}

#[test]
fn writing_an_ocr_layer_twice_is_refused_rather_than_stacked() {
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    apply_document_ocr(&mut document, vec![latin_scanned_result(2)]);
    document
        .persist_pdf_ocr_layer(vec![2])
        .expect("first layer");

    // Within the session the marker is what stops a second copy of every word
    // being written underneath the first.
    let error = document
        .persist_pdf_ocr_layer(vec![2])
        .expect_err("a second layer would stack duplicate invisible text");
    assert!(error.to_string().contains("already carries"), "{error}");

    // After a reopen the page carries a real text layer, so it is no longer
    // planned for recognition at all: the duplicate cannot even be produced.
    let saved = document.encode().expect("save");
    let mut reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    let error = reopened
        .persist_pdf_ocr_layer(vec![2])
        .expect_err("a written page is not an OCR candidate");
    assert!(error.to_string().contains("no completed OCR"), "{error}");
}

#[test]
fn recognition_can_be_discarded_and_run_again_with_a_better_result() {
    // A first pass can be wrong: wrong language, upside-down page, an engine
    // that has improved since. Re-running has to replace the old words, not
    // add a second copy of them.
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    apply_document_ocr(&mut document, vec![latin_scanned_result(2)]);
    assert!(document
        .pdf_canvas_page(2)
        .unwrap()
        .text()
        .contains("Scanned"));
    assert!(
        document.pdf_ocr_plan().expect("plan").pages.is_empty(),
        "a recognized page must not still be planned"
    );

    let cleared = document
        .clear_pdf_ocr(vec![2])
        .expect("discard recognition");
    assert!(cleared > 0, "nothing was discarded");
    assert!(!document
        .pdf_canvas_page(2)
        .unwrap()
        .text()
        .contains("Scanned"));
    assert_eq!(
        document
            .pdf_ocr_plan()
            .expect("plan")
            .pages
            .iter()
            .map(|page| page.page_index)
            .collect::<Vec<_>>(),
        vec![2],
        "the cleared page was not offered for recognition again"
    );

    let mut second = latin_scanned_result(2);
    second.blocks[0].lines[0].text = "Rescanned text".to_string();
    apply_document_ocr(&mut document, vec![second]);
    let text = document.pdf_canvas_page(2).unwrap().text();
    assert!(text.contains("Rescanned"), "second pass lost: {text:?}");
    assert_eq!(
        text.matches("text").count(),
        1,
        "the second pass stacked a duplicate on the first: {text:?}"
    );
}

#[test]
fn recognition_written_into_the_page_refuses_a_plain_discard() {
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    apply_document_ocr(&mut document, vec![latin_scanned_result(2)]);
    document
        .persist_pdf_ocr_layer(vec![2])
        .expect("write layer");

    let error = document
        .clear_pdf_ocr(vec![2])
        .expect_err("written glyphs are in the file, not in the session");
    assert!(
        error.to_string().contains("written OCR text layer"),
        "{error}"
    );
}

#[test]
fn an_unrecognized_page_refuses_to_write_a_layer() {
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    let error = document
        .persist_pdf_ocr_layer(vec![0])
        .expect_err("a page with no OCR results has nothing to write");
    assert!(error.to_string().contains("no completed OCR"), "{error}");
}

#[test]
fn a_scanned_page_converts_to_an_editable_blank_text_canvas() {
    let original = fixture("titan-sample.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    apply_document_ocr(&mut document, vec![latin_scanned_result(2)]);
    let scanned = document
        .pdf_canvas_page(2)
        .unwrap()
        .elements
        .iter()
        .find(|element| element.text.as_deref() == Some("Scanned"))
        .unwrap()
        .id;
    document
        .convert_scanned_pdf_page_to_editable_blank(2)
        .expect("convert scan");
    document
        .replace_pdf_canvas_text(scanned, "Editable".to_string())
        .expect("edit recognized word");

    let edited = document.encode().expect("save reconstructed page");
    assert!(edited.starts_with(&original));
    let reopened = PdfCanvas::from_bytes(&edited).expect("reopen reconstructed page");
    assert!(!reopened.pages()[2].needs_ocr);
    assert!(
        reopened.pages()[2].text().contains("Editable text"),
        "reopened text was {:?}",
        reopened.pages()[2].text()
    );
    assert!(reopened.pages()[2]
        .elements
        .iter()
        .all(|element| element.kind != PdfCanvasElementKind::Image));
}

#[test]
fn text_inside_a_single_use_form_is_editable_and_a_shared_one_is_not() {
    // Nested text is on the page, so it has to be selectable and searchable
    // either way. Whether it is *editable* is decided by the form, not by the
    // nesting: rewriting a form's stream changes every place that form is
    // drawn, which is harmless when there is exactly one and destructive when
    // there is more than one.
    let canvas = PdfCanvas::from_bytes(&fixture("titan-forms.pdf")).expect("open forms");

    // Page 1 draws its form once, so its text can be addressed.
    let single = canvas.pages()[0]
        .elements
        .iter()
        .find(|element| element.text.as_deref() == Some("Nested form text"))
        .expect("the form's text is missing from the canvas");
    assert!(
        !single.locked,
        "text in a form drawn once was still offered as read-only"
    );
    assert!(single.source_operation.is_some());

    // Page 4 draws one form twice, so the same bytes serve both: locked.
    let shared: Vec<_> = canvas.pages()[3]
        .elements
        .iter()
        .filter(|element| element.text.as_deref() == Some("Twice"))
        .collect();
    assert_eq!(shared.len(), 2, "both uses should appear on the canvas");
    for element in &shared {
        assert!(
            element.locked,
            "text in a form drawn twice was offered as editable"
        );
        assert!(element.source_operation.is_none());
    }

    // The invoking Do is still its own selectable object.
    assert!(
        canvas.pages()[0]
            .elements
            .iter()
            .any(|element| element.kind == PdfCanvasElementKind::Form),
        "the outer form stopped being selectable"
    );

    // The page's own text is untouched: still editable, still there once.
    let direct: Vec<_> = canvas.pages()[0]
        .elements
        .iter()
        .filter(|element| element.text.as_deref() == Some("Direct page text"))
        .collect();
    assert_eq!(direct.len(), 1);
    assert!(!direct[0].locked);
    assert!(direct[0].source_operation.is_some());
}

#[test]
fn text_in_a_form_drawn_twice_still_refuses_editing() {
    // The safety half. This is the case the refusal exists for: one stream
    // drawn in two places, where a patch would change the use the user is not
    // looking at.
    let mut document =
        Document::open(&fixture("titan-forms.pdf"), FormatId::Pdf).expect("open forms");
    let shared = document
        .pdf_canvas_page(3)
        .expect("page")
        .elements
        .iter()
        .find(|element| element.text.as_deref() == Some("Twice"))
        .expect("the shared form's text")
        .id;

    let error = document
        .replace_pdf_canvas_text(shared, "Edited".to_string())
        .expect_err("a shared form's text cannot be edited");
    assert!(
        !error.to_string().contains("internal error"),
        "the refusal is not user-facing: {error}"
    );
}

#[test]
fn text_inside_a_single_use_form_can_be_edited_and_saved() {
    // End to end: the edit has to reach the *form's* stream, not the page's.
    // Patching page offsets with indices that belong to the form is the
    // corruption the old blanket refusal was protecting against, so this checks
    // the page's own text is still intact afterwards.
    let original = fixture("titan-forms.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open forms");
    let nested = document
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .find(|element| element.text.as_deref() == Some("Nested form text"))
        .expect("the form's text")
        .id;

    document
        .replace_pdf_canvas_text(nested, "Edited form text".to_string())
        .expect("text in a form drawn once can be edited");
    let saved = document.encode().expect("save");
    assert!(saved.starts_with(&original), "the update was not appended");

    let reopened = PdfCanvas::from_bytes(&saved).expect("reopen");
    let texts: Vec<String> = reopened.pages()[0]
        .elements
        .iter()
        .filter_map(|element| element.text.clone())
        .collect();
    assert!(
        texts.iter().any(|text| text == "Edited form text"),
        "the edit did not survive the save: {texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text == "Nested form text"),
        "the old text is still drawn: {texts:?}"
    );
    assert!(
        texts.iter().any(|text| text == "Direct page text"),
        "the page's own text was damaged: {texts:?}"
    );
}

/// Three pages: a title on the first, and one form, an icon with nothing but
/// a path in it, drawn once on each of the other two.
fn shared_icon_pdf() -> Vec<u8> {
    let stream = |dict: &str, content: &[u8]| {
        [
            format!("<< {dict} /Length {} >>\nstream\n", content.len()).into_bytes(),
            content.to_vec(),
            b"\nendstream".to_vec(),
        ]
        .concat()
    };
    let icon_page = b"q 1 0 0 1 100 600 cm /Fm1 Do Q\n";
    let objects: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Count 3 /Kids [3 0 R 4 0 R 5 0 R] /MediaBox [0 0 612 792] >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /Contents 6 0 R \
           /Resources << /Font << /F1 8 0 R >> >> >>"
            .to_vec(),
        b"<< /Type /Page /Parent 2 0 R /Contents 7 0 R \
           /Resources << /XObject << /Fm1 9 0 R >> >> >>"
            .to_vec(),
        b"<< /Type /Page /Parent 2 0 R /Contents 10 0 R \
           /Resources << /XObject << /Fm1 9 0 R >> >> >>"
            .to_vec(),
        stream("", b"BT /F1 24 Tf 72 700 Td (Mail Report) Tj ET\n"),
        stream("", icon_page),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
        stream(
            "/Type /XObject /Subtype /Form /BBox [0 0 21 21]",
            b"0.2 0.7 0.6 rg 0 0 21 21 re f\n",
        ),
        stream("", icon_page),
    ];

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
fn a_form_drawn_on_several_pages_does_not_stop_an_edit_elsewhere_saving() {
    // Found on a mail-tester report: retyping its title failed to save with
    // "object 77 was written twice", 77 being a check-mark icon drawn on three
    // other pages. Every page drawing a form was being rewritten, form and all,
    // although nothing on it had changed.
    let original = shared_icon_pdf();
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    let title = document
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .find(|element| element.text.as_deref() == Some("Mail Report"))
        .expect("the title")
        .id;
    document
        .replace_pdf_canvas_text(title, "Mail Reports".to_string())
        .expect("retype the title");
    let saved = document.encode().expect("an edit on the first page saves");

    let update = String::from_utf8_lossy(&saved[original.len()..]).into_owned();
    for untouched in ["4 0 obj", "5 0 obj", "9 0 obj"] {
        assert!(
            !update.contains(&format!("\n{untouched}")),
            "{untouched} did not change but was written again"
        );
    }
    let reopened = PdfCanvas::from_bytes(&saved).expect("reopen");
    assert!(reopened.pages()[0]
        .elements
        .iter()
        .any(|element| element.text.as_deref() == Some("Mail Reports")));
}

/// A real 1x1 PNG, CRCs and all: the image validator rejects anything less,
/// which is the point: it refuses malformed input rather than embedding it.
fn png_1x1() -> Vec<u8> {
    use std::io::Write;

    fn chunk(tag: &[u8], data: &[u8]) -> Vec<u8> {
        let mut crc = flate2::Crc::new();
        crc.update(tag);
        crc.update(data);
        let mut out = (data.len() as u32).to_be_bytes().to_vec();
        out.extend_from_slice(tag);
        out.extend_from_slice(data);
        out.extend_from_slice(&crc.sum().to_be_bytes());
        out
    }

    // 1x1, 8 bits per channel, colour type 2 (truecolour).
    let mut ihdr = 1u32.to_be_bytes().to_vec();
    ihdr.extend_from_slice(&1u32.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);

    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(&[0x00, 0x9a, 0x62, 0x2c]).unwrap();
    let idat = encoder.finish().unwrap();

    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    out.extend_from_slice(&chunk(b"IHDR", &ihdr));
    out.extend_from_slice(&chunk(b"IDAT", &idat));
    out.extend_from_slice(&chunk(b"IEND", b""));
    out
}

#[test]
fn adding_an_image_to_a_page_keeps_its_inherited_resources() {
    // Pages 1 and 2 of the sample carry no /Resources of their own: their fonts
    // come from the page tree. Installing an image used to build a *local*
    // dictionary from nothing, which replaces the inherited one wholesale: the
    // file stays valid, and every glyph on the page disappears.
    let original = fixture("titan-sample.pdf");
    let before = PdfCanvas::from_bytes(&original).expect("open");
    let before_text = before.pages()[0].text().to_string();
    assert!(before_text.contains("Titan reads PDFs"));

    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    document
        .add_pdf_canvas_image(
            0,
            PdfCanvasBounds {
                left: 10.0,
                top: 10.0,
                width: 40.0,
                height: 40.0,
            },
            png_1x1(),
            0.0,
        )
        .expect("insert image");
    let saved = document.encode().expect("save");
    assert!(saved.starts_with(&original), "the update was not appended");

    let after = PdfCanvas::from_bytes(&saved).expect("reopen");
    assert_eq!(
        after.pages()[0].text(),
        before_text,
        "the page's inherited fonts were lost when the image was installed"
    );
    assert!(after.pages()[0]
        .elements
        .iter()
        .any(|element| element.kind == PdfCanvasElementKind::Image));
}

#[test]
fn a_page_whose_resources_resolve_to_nothing_still_inherits_them() {
    // Page 1 says `/Resources null`; page 2 points at an object that is not in
    // the file. Both resolve to no dictionary, so both must fall back to the
    // page tree's. A syntactic `contains("Resources")` check sees a key and
    // skips the fallback, then the save writes a local dictionary holding only
    // the new image, and the page's font is gone.
    //
    // This is asserted on the *resource dictionary*, not on extracted text:
    // extraction falls back to a default font and would still produce the right
    // characters from a page whose real font had been dropped, so checking the
    // text would pass straight through the bug.
    let original = fixture("titan-inherit.pdf");

    for index in 0..2u32 {
        let mut document = Document::open(&original, FormatId::Pdf).expect("open");
        document
            .add_pdf_canvas_image(
                index,
                PdfCanvasBounds {
                    left: 10.0,
                    top: 10.0,
                    width: 40.0,
                    height: 40.0,
                },
                png_1x1(),
                0.0,
            )
            .expect("insert image");
        let saved = document.encode().expect("save");
        assert!(saved.starts_with(&original), "the update was not appended");

        let parsed = PdfDocument::parse(&saved).expect("reopen");
        let page = &pages(&parsed)[index as usize];
        let fonts = parsed
            .resolve_in(&page.resources, "Font")
            .and_then(Object::as_dict)
            .unwrap_or_else(|| {
                panic!("page {index} lost its inherited /Font when the image was installed")
            });
        assert!(
            fonts.contains("F1"),
            "page {index} kept a /Font dictionary but lost /F1"
        );
        // The image it was asked to add is really there too.
        let xobjects = parsed
            .resolve_in(&page.resources, "XObject")
            .and_then(Object::as_dict)
            .expect("the new image was not installed");
        assert!(xobjects
            .iter()
            .any(|(name, _)| name.starts_with("TitanImage")));
    }
}

/// A 1x1 PNG carrying an alpha channel, so the writer must emit a soft mask.
fn png_1x1_alpha() -> Vec<u8> {
    use std::io::Write;
    fn chunk(tag: &[u8], data: &[u8]) -> Vec<u8> {
        let mut crc = flate2::Crc::new();
        crc.update(tag);
        crc.update(data);
        let mut out = (data.len() as u32).to_be_bytes().to_vec();
        out.extend_from_slice(tag);
        out.extend_from_slice(data);
        out.extend_from_slice(&crc.sum().to_be_bytes());
        out
    }
    // Colour type 6: truecolour with alpha.
    let mut ihdr = 1u32.to_be_bytes().to_vec();
    ihdr.extend_from_slice(&1u32.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);

    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(&[0x00, 0x9a, 0x62, 0x2c, 0x80]).unwrap();
    let idat = encoder.finish().unwrap();

    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    out.extend_from_slice(&chunk(b"IHDR", &ihdr));
    out.extend_from_slice(&chunk(b"IDAT", &idat));
    out.extend_from_slice(&chunk(b"IEND", b""));
    out
}

fn image_bounds() -> PdfCanvasBounds {
    PdfCanvasBounds {
        left: 100.0,
        top: 100.0,
        width: 120.0,
        height: 80.0,
    }
}

fn pixel(page: &one_pdf::codec::pdf::raster::RenderedPage, x: usize, y: usize) -> [u8; 4] {
    let at = (y * page.width as usize + x) * 4;
    page.pixels[at..at + 4].try_into().expect("one RGBA pixel")
}

#[test]
fn an_image_element_hands_back_its_own_pixels_not_a_page_render() {
    // K2. A canvas showing a thumbnail strip should not have to rasterise whole
    // pages to get one picture. The preview is the image the *file* holds, so
    // its size is the image's size and its pixels are the original pixels.
    let seed = Document::blank(FormatId::Pdf)
        .expect("blank")
        .encode()
        .expect("seed PDF");
    let mut document = Document::open(&seed, FormatId::Pdf).expect("open");
    let image = document
        .add_pdf_canvas_image(0, image_bounds(), png_1x1(), 0.0)
        .expect("add image")
        .element
        .expect("created image");

    let (format, bytes, width, height) = document
        .pdf_canvas_image_preview(image.id)
        .expect("preview the embedded image");
    assert_eq!(format, "png");
    assert_eq!((width, height), (1, 1), "a page render would be page-sized");
    assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"), "not a PNG");

    // The pixels have to be the ones that went in. Returning a valid but blank
    // PNG of the right size would satisfy every assertion above.
    let idat_start = bytes
        .windows(4)
        .position(|window| window == b"IDAT")
        .expect("no IDAT chunk");
    let length = u32::from_be_bytes(
        bytes[idat_start - 4..idat_start]
            .try_into()
            .expect("length field"),
    ) as usize;
    let compressed = &bytes[idat_start + 4..idat_start + 4 + length];
    let mut decoded = Vec::new();
    std::io::Read::read_to_end(
        &mut flate2::read::ZlibDecoder::new(compressed),
        &mut decoded,
    )
    .expect("inflate IDAT");
    // One scanline: a leading filter byte, then the original RGB triple.
    assert_eq!(
        decoded,
        vec![0x00, 0x9a, 0x62, 0x2c],
        "pixels were not preserved"
    );

    // A non-image element has no picture, and saying so beats returning empty
    // bytes a caller would try to decode.
    let text = document.pdf_canvas_pages().expect("pages")[0]
        .elements
        .iter()
        .find(|element| element.kind == PdfCanvasElementKind::Text)
        .map(|element| element.id);
    if let Some(text) = text {
        assert!(document.pdf_canvas_image_preview(text).is_err());
    }

    // The path that actually matters: after a save and reopen there is no
    // decoded copy in memory, so the picture has to be read back out of the
    // file's own XObject. Serving only images inserted this session would make
    // the call useless for every document a user opens.
    let saved = document.encode().expect("save");
    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    let embedded = reopened.pdf_canvas_pages().expect("pages")[0]
        .elements
        .iter()
        .find(|element| element.kind == PdfCanvasElementKind::Image)
        .expect("the image survived the save")
        .id;
    let (format, bytes, width, height) = reopened
        .pdf_canvas_image_preview(embedded)
        .expect("preview an image read back out of the file");
    assert_eq!(format, "png");
    assert_eq!((width, height), (1, 1));
    assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
}

#[test]
fn an_image_crop_and_mask_survive_reopen_with_visible_geometry() {
    let seed = Document::blank(FormatId::Pdf)
        .expect("blank")
        .encode()
        .expect("seed PDF");
    let mut document = Document::open(&seed, FormatId::Pdf).expect("open");
    let image = document
        .add_pdf_canvas_image(0, image_bounds(), png_1x1(), 0.0)
        .expect("add image")
        .element
        .expect("created image");
    let crop = PdfCanvasImageCrop {
        left: 0.2,
        top: 0.1,
        width: 0.6,
        height: 0.7,
    };
    document
        .set_pdf_canvas_image_crop_and_mask(image.id, Some(crop), Some(PdfCanvasImageMask::Ellipse))
        .expect("crop and mask");
    let saved = document.encode().expect("save");
    assert!(saved.starts_with(&seed), "the crop was not append-only");

    let reopened = PdfCanvas::from_bytes(&saved).expect("reopen");
    let image = reopened.pages()[0]
        .elements
        .iter()
        .find(|element| element.kind == PdfCanvasElementKind::Image)
        .expect("saved image");
    assert_eq!(image.image_crop, Some(crop));
    assert_eq!(image.image_mask, Some(PdfCanvasImageMask::Ellipse));
    assert!((image.bounds.left - image_bounds().left).abs() < 0.001);
    assert!((image.bounds.top - image_bounds().top).abs() < 0.001);
    assert!((image.bounds.width - image_bounds().width).abs() < 0.001);
    assert!((image.bounds.height - image_bounds().height).abs() < 0.001);
    let quad = image.source_quad.as_ref().expect("visible crop corners");
    assert!((quad[0].x - image_bounds().left).abs() < 0.01, "{quad:?}");
    assert!(
        (quad[0].y - image_bounds().bottom()).abs() < 0.01,
        "{quad:?}"
    );

    // Metadata proves what the editor recovers; rendering proves the actual
    // clipping path agrees. A broken writer can satisfy either one alone.
    let rendered = render_page(&saved, 0, 1.0).expect("render cropped image");
    let corner = pixel(&rendered, 102, 102);
    let center = pixel(&rendered, 160, 140);
    assert!(
        corner[0] > 245 && corner[1] > 245 && corner[2] > 245,
        "ellipse did not clip its corner: {corner:?}"
    );
    assert!(
        center[0] < 220 || center[1] < 220 || center[2] < 220,
        "ellipse clipped its own centre: {center:?}"
    );
}

#[test]
fn image_opacity_and_blend_are_isolated_round_trip_state() {
    let original = fixture("titan-legacy13.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    let image = document
        .add_pdf_canvas_image(0, image_bounds(), png_1x1(), 0.0)
        .expect("add image")
        .element
        .expect("created image");
    document
        .set_pdf_canvas_image_style(image.id, 0.4, PdfCanvasBlendMode::Multiply)
        .expect("style image");
    let saved = document.encode().expect("save");
    let parsed = PdfDocument::parse(&saved).expect("parse");
    assert!(parsed.effective_version() >= (1, 4));
    let page = &pages(&parsed)[0];
    let states = parsed
        .resolve_in(&page.resources, "ExtGState")
        .and_then(Object::as_dict)
        .expect("image graphics state");
    let state = states
        .iter()
        .find(|(name, _)| name.starts_with("TitanImageGS"))
        .map(|(_, value)| parsed.resolve(value))
        .and_then(Object::as_dict)
        .expect("Titan image graphics state");
    assert_eq!(state.get("ca").and_then(Object::as_f64), Some(0.4));
    assert_eq!(state.get("BM").and_then(Object::as_name), Some("Multiply"));

    let reopened = PdfCanvas::from_bytes(&saved).expect("reopen");
    let image = reopened.pages()[0]
        .elements
        .iter()
        .find(|element| element.kind == PdfCanvasElementKind::Image)
        .expect("styled image");
    assert_eq!(image.opacity, 0.4);
    assert_eq!(image.blend_mode, PdfCanvasBlendMode::Multiply);
}

#[test]
fn an_image_that_came_with_the_file_can_be_cropped_and_blended() {
    let original = fixture("titan-sample.pdf");
    let source = PdfCanvas::from_bytes(&original).expect("open source");
    let source_image = source
        .pages()
        .iter()
        .flat_map(|page| &page.elements)
        .find(|element| element.kind == PdfCanvasElementKind::Image)
        .expect("fixture image")
        .clone();
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    let crop = PdfCanvasImageCrop {
        left: 0.15,
        top: 0.2,
        width: 0.7,
        height: 0.6,
    };
    document
        .set_pdf_canvas_image_crop_and_mask(
            source_image.id,
            Some(crop),
            Some(PdfCanvasImageMask::Rectangle),
        )
        .expect("crop source image");
    document
        .set_pdf_canvas_image_style(source_image.id, 0.65, PdfCanvasBlendMode::Overlay)
        .expect("blend source image");
    let saved = document.encode().expect("save source image edit");
    assert!(saved.starts_with(&original));

    let reopened = PdfCanvas::from_bytes(&saved).expect("reopen");
    let images: Vec<_> = reopened
        .pages()
        .iter()
        .flat_map(|page| &page.elements)
        .filter(|element| element.kind == PdfCanvasElementKind::Image)
        .collect();
    assert_eq!(
        images.len(),
        source
            .pages()
            .iter()
            .flat_map(|page| &page.elements)
            .filter(|element| element.kind == PdfCanvasElementKind::Image)
            .count(),
        "detaching the source drew it twice"
    );
    let edited = images
        .into_iter()
        .find(|element| element.page_index == source_image.page_index)
        .expect("edited image");
    assert_eq!(edited.image_crop, Some(crop));
    assert_eq!(edited.opacity, 0.65);
    assert_eq!(edited.blend_mode, PdfCanvasBlendMode::Overlay);
}

#[test]
fn replacing_an_image_retains_placement_and_style_and_undoes_atomically() {
    let seed = Document::blank(FormatId::Pdf)
        .expect("blank")
        .encode()
        .expect("seed PDF");
    let mut first = Document::open(&seed, FormatId::Pdf).expect("open");
    let image = first
        .add_pdf_canvas_image(0, image_bounds(), png_1x1(), 17.0)
        .expect("add image")
        .element
        .expect("created image");
    first
        .set_pdf_canvas_image_crop_and_mask(
            image.id,
            Some(PdfCanvasImageCrop {
                left: 0.1,
                top: 0.2,
                width: 0.8,
                height: 0.6,
            }),
            Some(PdfCanvasImageMask::RoundedRectangle),
        )
        .expect("crop");
    first
        .set_pdf_canvas_image_style(image.id, 0.7, PdfCanvasBlendMode::Screen)
        .expect("style");
    let styled = first.encode().expect("save styled source");

    let mut document = Document::open(&styled, FormatId::Pdf).expect("reopen");
    let before = document
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .find(|element| element.kind == PdfCanvasElementKind::Image)
        .expect("source image")
        .clone();
    document
        .replace_pdf_canvas_image(before.id, png_1x1_alpha())
        .expect("replace image");
    document.undo_pdf_canvas().expect("undo replacement");
    assert_eq!(
        document.encode().expect("encode after undo"),
        styled,
        "undo did not restore the exact pre-replacement revision"
    );
    document.redo_pdf_canvas().expect("redo replacement");
    let saved = document.encode().expect("save replacement");
    assert!(
        saved.starts_with(&styled),
        "replacement was not append-only"
    );

    let reopened = PdfCanvas::from_bytes(&saved).expect("reopen replacement");
    let images: Vec<&PdfCanvasElement> = reopened.pages()[0]
        .elements
        .iter()
        .filter(|element| element.kind == PdfCanvasElementKind::Image)
        .collect();
    assert_eq!(images.len(), 1, "the replaced pixels were drawn twice");
    let after = images[0];
    assert_eq!(after.bounds, before.bounds);
    assert_eq!(after.rotation_degrees, before.rotation_degrees);
    assert_eq!(after.image_crop, before.image_crop);
    assert_eq!(after.image_mask, before.image_mask);
    assert_eq!(after.opacity, before.opacity);
    assert_eq!(after.blend_mode, before.blend_mode);

    let parsed = PdfDocument::parse(&saved).expect("parse replacement");
    let page = &pages(&parsed)[0];
    let has_soft_mask = parsed
        .resolve_in(&page.resources, "XObject")
        .and_then(Object::as_dict)
        .into_iter()
        .flat_map(|objects| objects.iter())
        .map(|(_, value)| parsed.resolve(value))
        .filter_map(Object::as_dict)
        .any(|dictionary| dictionary.contains("SMask"));
    assert!(has_soft_mask, "the replacement's alpha channel was lost");
}

#[test]
fn an_invalid_image_crop_refuses_before_it_mutates_history() {
    let mut document = Document::blank(FormatId::Pdf).expect("blank");
    let image = document
        .add_pdf_canvas_image(0, image_bounds(), png_1x1(), 0.0)
        .expect("add image")
        .element
        .expect("created image");
    let before = document.pdf_canvas_page(0).expect("page").clone();
    let error = document
        .set_pdf_canvas_image_crop_and_mask(
            image.id,
            Some(PdfCanvasImageCrop {
                left: 0.8,
                top: 0.0,
                width: 0.3,
                height: 1.0,
            }),
            None,
        )
        .expect_err("crop extends beyond the source");
    assert!(error.to_string().contains("normalized"), "{error}");
    assert_eq!(document.pdf_canvas_page(0).expect("page"), &before);
}

fn add_image_at(document: &mut Document, left: f64, top: f64, width: f64, height: f64) -> u32 {
    document
        .add_pdf_canvas_image(
            0,
            PdfCanvasBounds {
                left,
                top,
                width,
                height,
            },
            png_1x1(),
            0.0,
        )
        .expect("add selection image")
        .element
        .expect("created image")
        .id
}

fn element_by_id(document: &Document, id: u32) -> PdfCanvasElement {
    document
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .find(|element| element.id == id)
        .expect("element")
        .clone()
}

#[test]
fn rubber_band_selection_distinguishes_overlap_from_containment() {
    let mut document = Document::blank(FormatId::Pdf).expect("blank");
    let inside = add_image_at(&mut document, 20.0, 20.0, 20.0, 20.0);
    let crossing = add_image_at(&mut document, 45.0, 45.0, 30.0, 30.0);
    add_image_at(&mut document, 200.0, 200.0, 20.0, 20.0);
    let rubber_band = PdfCanvasBounds {
        left: 10.0,
        top: 10.0,
        width: 50.0,
        height: 50.0,
    };
    let overlapping = document
        .select_pdf_canvas_elements(0, rubber_band, false)
        .expect("overlap selection");
    assert_eq!(
        overlapping
            .iter()
            .map(|element| element.id)
            .collect::<std::collections::HashSet<_>>(),
        [inside, crossing].into_iter().collect()
    );
    assert_eq!(
        document
            .select_pdf_canvas_elements(0, rubber_band, true)
            .expect("contained selection")
            .iter()
            .map(|element| element.id)
            .collect::<Vec<_>>(),
        vec![inside]
    );
}

#[test]
fn a_multi_object_transform_is_one_undo_and_a_late_refusal_rolls_back_all() {
    let mut document = Document::blank(FormatId::Pdf).expect("blank");
    let first = add_image_at(&mut document, 10.0, 20.0, 20.0, 20.0);
    let second = add_image_at(&mut document, 50.0, 40.0, 30.0, 30.0);
    let before = document.pdf_canvas_page(0).expect("page").clone();
    document
        .transform_pdf_canvas_elements(
            vec![first, second],
            PdfCanvasBounds {
                left: 100.0,
                top: 120.0,
                width: 140.0,
                height: 100.0,
            },
        )
        .expect("transform selection");
    document.undo_pdf_canvas().expect("one undo");
    assert_eq!(document.pdf_canvas_page(0).expect("page"), &before);
    document.redo_pdf_canvas().expect("one redo");

    document
        .set_pdf_canvas_locked(second, true)
        .expect("lock second");
    let before_refusal = document.pdf_canvas_page(0).expect("page").clone();
    let error = document
        .transform_pdf_canvas_elements(
            vec![first, second],
            PdfCanvasBounds {
                left: 20.0,
                top: 20.0,
                width: 80.0,
                height: 80.0,
            },
        )
        .expect_err("locked second member must refuse the batch");
    assert!(error.to_string().contains("locked"), "{error}");
    assert_eq!(
        document.pdf_canvas_page(0).expect("page"),
        &before_refusal,
        "the first member moved before the second refused"
    );
}

#[test]
fn batch_duplicate_delete_and_lock_each_have_atomic_history() {
    let mut document = Document::blank(FormatId::Pdf).expect("blank");
    let first = add_image_at(&mut document, 10.0, 20.0, 20.0, 20.0);
    let second = add_image_at(&mut document, 50.0, 40.0, 30.0, 30.0);
    let original_count = document.pdf_canvas_page(0).expect("page").elements.len();

    let duplicated = document
        .duplicate_pdf_canvas_elements(vec![first, second])
        .expect("duplicate selection");
    let duplicate_ids: Vec<u32> = duplicated
        .elements
        .iter()
        .map(|element| element.id)
        .collect();
    assert_eq!(duplicate_ids.len(), 2);
    document.undo_pdf_canvas().expect("undo both duplicates");
    assert_eq!(
        document.pdf_canvas_page(0).expect("page").elements.len(),
        original_count
    );
    document.redo_pdf_canvas().expect("redo both duplicates");

    document
        .delete_pdf_canvas_elements(duplicate_ids.clone())
        .expect("delete selection");
    assert_eq!(
        document.pdf_canvas_page(0).expect("page").elements.len(),
        original_count
    );
    document.undo_pdf_canvas().expect("restore both deletions");
    assert_eq!(
        document.pdf_canvas_page(0).expect("page").elements.len(),
        original_count + 2
    );

    document
        .set_pdf_canvas_elements_locked(vec![first, second], true)
        .expect("lock selection");
    assert!(element_by_id(&document, first).locked);
    assert!(element_by_id(&document, second).locked);
    document
        .undo_pdf_canvas()
        .expect("unlock selection in one undo");
    assert!(!element_by_id(&document, first).locked);
    assert!(!element_by_id(&document, second).locked);
}

#[test]
fn a_group_spans_content_and_annotations_and_survives_ungrouping() {
    let mut document = Document::blank(FormatId::Pdf).expect("blank");
    let image = add_image_at(&mut document, 40.0, 40.0, 60.0, 40.0);
    let note = document
        .add_pdf_canvas_note(
            0,
            PdfCanvasPoint { x: 140.0, y: 60.0 },
            PdfAnnotationStyle {
                color: PdfCanvasColor {
                    red: 1.0,
                    green: 0.8,
                    blue: 0.0,
                },
                fill: None,
                opacity: 1.0,
                border_width: 1.0,
                font_size: 12.0,
            },
            "Grouped note".to_string(),
            "Titan".to_string(),
        )
        .expect("add note")
        .element
        .expect("created note")
        .id;
    let grouped = document
        .group_pdf_canvas_elements(vec![image, note])
        .expect("group image and note");
    let group_id = grouped.elements[0].group_id.expect("group id");
    assert!(grouped
        .elements
        .iter()
        .all(|element| element.group_id == Some(group_id)));
    document.undo_pdf_canvas().expect("undo group");
    assert_eq!(element_by_id(&document, image).group_id, None);
    document.redo_pdf_canvas().expect("redo group");

    let saved = document.encode().expect("save group");
    let mut reopened = Document::open(&saved, FormatId::Pdf).expect("reopen group");
    let grouped_image = reopened
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .find(|element| element.kind == PdfCanvasElementKind::Image)
        .expect("grouped image")
        .clone();
    let members = reopened
        .pdf_canvas_group_members(grouped_image.id)
        .expect("group members");
    assert_eq!(members.len(), 2);
    assert!(members
        .iter()
        .any(|element| element.kind == PdfCanvasElementKind::Annotation));

    reopened
        .ungroup_pdf_canvas_elements(grouped_image.id)
        .expect("ungroup");
    let ungrouped = reopened.encode().expect("save ungroup");
    let final_canvas = PdfCanvas::from_bytes(&ungrouped).expect("reopen ungrouped");
    assert!(final_canvas.pages()[0]
        .elements
        .iter()
        .all(|element| element.group_id.is_none()));
}

#[test]
fn align_distribute_and_snap_report_exact_atomic_geometry() {
    let mut document = Document::blank(FormatId::Pdf).expect("blank");
    let first = add_image_at(&mut document, 10.0, 10.0, 10.0, 10.0);
    let middle = add_image_at(&mut document, 35.0, 40.0, 20.0, 10.0);
    let last = add_image_at(&mut document, 100.0, 80.0, 10.0, 10.0);

    let before_align = document.pdf_canvas_page(0).expect("page").clone();
    document
        .align_pdf_canvas_elements(
            vec![first, middle, last],
            PdfCanvasAlignment::VerticalCenter,
        )
        .expect("align centres");
    let centers: Vec<f64> = [first, middle, last]
        .into_iter()
        .map(|id| {
            let element = element_by_id(&document, id);
            element.bounds.top + element.bounds.height / 2.0
        })
        .collect();
    assert!(centers
        .windows(2)
        .all(|pair| (pair[0] - pair[1]).abs() < 0.001));
    document.undo_pdf_canvas().expect("undo align");
    assert_eq!(document.pdf_canvas_page(0).expect("page"), &before_align);

    document
        .distribute_pdf_canvas_elements(
            vec![last, first, middle],
            PdfCanvasDistribution::Horizontal,
        )
        .expect("distribute horizontally");
    assert!((element_by_id(&document, middle).bounds.left - 50.0).abs() < 0.001);
    document.undo_pdf_canvas().expect("undo distribution");

    // The moving object's right edge lands on the other object's centre at
    // x=120. That guide is closer than either edge, proving all three anchors
    // participate rather than only left-to-left snapping.
    let mut snap_document = Document::blank(FormatId::Pdf).expect("blank snap document");
    let moving = add_image_at(&mut snap_document, 10.0, 10.0, 10.0, 10.0);
    let guide = add_image_at(&mut snap_document, 100.0, 200.0, 40.0, 20.0);
    let snapped = snap_document
        .snap_pdf_canvas_elements(vec![moving], 97.0, 0.0, 4.0, None)
        .expect("snap to guide");
    assert_eq!(snapped.vertical_guide, Some(120.0));
    assert!((snapped.applied_delta_x - 100.0).abs() < 0.001);
    assert!((element_by_id(&snap_document, moving).bounds.left - 110.0).abs() < 0.001);
    assert_eq!(element_by_id(&snap_document, guide).bounds.left, 100.0);
    snap_document.undo_pdf_canvas().expect("undo snap");
    assert!((element_by_id(&snap_document, moving).bounds.left - 10.0).abs() < 0.001);

    let mut page_snap = Document::blank(FormatId::Pdf).expect("blank page snap");
    let near_edge = add_image_at(&mut page_snap, 2.0, 50.0, 10.0, 10.0);
    let edge_outcome = page_snap
        .snap_pdf_canvas_elements(vec![near_edge], 0.0, 0.0, 3.0, None)
        .expect("snap to page edge");
    assert_eq!(edge_outcome.vertical_guide, Some(0.0));
    assert_eq!(element_by_id(&page_snap, near_edge).bounds.left, 0.0);

    let mut grid_snap = Document::blank(FormatId::Pdf).expect("blank grid snap");
    let off_grid = add_image_at(&mut grid_snap, 13.0, 50.0, 10.0, 10.0);
    let grid_outcome = grid_snap
        .snap_pdf_canvas_elements(vec![off_grid], 0.0, 0.0, 3.0, Some(10.0))
        .expect("snap to grid");
    assert_eq!(grid_outcome.vertical_guide, Some(20.0));
    assert!((grid_outcome.applied_delta_x - 2.0).abs() < 0.001);
}

#[test]
fn an_alpha_image_raises_the_declared_pdf_version() {
    // A soft mask is a PDF 1.4 feature. Written into a file that still declares
    // 1.3, a reader is entitled to ignore it and paint the image opaque: the
    // transparency is silently lost. An append-only update cannot rewrite the
    // `%PDF-` header, so the catalogue's /Version has to carry the raise.
    let original = fixture("titan-legacy13.pdf");
    let before = PdfDocument::parse(&original).expect("parse");
    assert!(
        before.effective_version() < (1, 4),
        "the fixture no longer starts below 1.4, so this proves nothing"
    );

    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    document
        .add_pdf_canvas_image(
            0,
            PdfCanvasBounds {
                left: 10.0,
                top: 10.0,
                width: 40.0,
                height: 40.0,
            },
            png_1x1_alpha(),
            0.0,
        )
        .expect("insert alpha image");
    let saved = document.encode().expect("save");

    let after = PdfDocument::parse(&saved).expect("reopen");
    assert!(
        after.effective_version() >= (1, 4),
        "the declared version was not raised for the soft mask: {:?}",
        after.effective_version()
    );
    // The raise must not cost the catalogue anything it already carried.
    let catalog = after.catalog().expect("catalogue");
    assert!(catalog.contains("Pages"), "the catalogue lost /Pages");
}

#[test]
fn an_opaque_image_leaves_the_version_alone() {
    // Only the feature that needs it raises it; an ordinary image must not
    // rewrite the catalogue at all.
    let original = fixture("titan-legacy13.pdf");
    let before = PdfDocument::parse(&original)
        .expect("parse")
        .effective_version();

    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    document
        .add_pdf_canvas_image(
            0,
            PdfCanvasBounds {
                left: 10.0,
                top: 10.0,
                width: 40.0,
                height: 40.0,
            },
            png_1x1(),
            0.0,
        )
        .expect("insert image");
    let saved = document.encode().expect("save");

    assert_eq!(
        PdfDocument::parse(&saved)
            .expect("reopen")
            .effective_version(),
        before
    );
}

#[test]
fn a_refused_canvas_edit_leaves_no_trace() {
    // Text outside WinAnsi with no font registered is refused up front, before
    // anything is recorded: typing that the canvas accepts and the save later
    // rejects is the worst of both. Nothing may be left behind either way.
    let original = fixture("titan-sample.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");

    let before_text = document.text();
    let before_elements = document.pdf_canvas_page(0).expect("page").elements.len();

    // Several attempts, so a leak would accumulate rather than hide in noise.
    for _ in 0..3 {
        let error = document
            .add_pdf_canvas_text(
                0,
                PdfCanvasBounds {
                    left: 72.0,
                    top: 300.0,
                    width: 200.0,
                    height: 20.0,
                },
                "\u{4E2D}\u{6587}".to_string(),
                None,
                18.0,
                0.0,
                None,
            )
            .expect_err("no registered font can draw that text");
        assert!(error.to_string().contains("font"), "{error}");
    }

    assert_eq!(document.text(), before_text, "text drifted after refusals");
    assert_eq!(
        document.pdf_canvas_page(0).expect("page").elements.len(),
        before_elements,
        "a refused edit left an element behind"
    );
    assert!(
        document.undo_pdf_canvas().is_err(),
        "a refused edit reached the undo history"
    );
    assert_eq!(
        document
            .encode()
            .expect("an unchanged document must still save"),
        original,
        "the document no longer round-trips to its original bytes"
    );
}

#[test]
fn an_intermediate_page_tree_node_and_a_direct_leaf_are_both_read() {
    // Page 1 is written inline in /Kids rather than as a reference, and page 2
    // hangs off an intermediate /Pages node. Both shapes are legal and a walk
    // that assumes "every kid is a reference to a leaf" loses one of them.
    let canvas = PdfCanvas::from_bytes(&fixture("titan-pagetree.pdf")).expect("open");
    assert_eq!(canvas.pages().len(), 2, "a page shape was skipped");
    assert!(canvas.pages()[0].text().contains("Direct leaf page"));
    assert!(canvas.pages()[1].text().contains("Boxed page"));
    // Inheritance has to pass through the intermediate node: the font and the
    // media box are both declared only at the root.
    assert_eq!(
        (canvas.pages()[1].width, canvas.pages()[1].height),
        (612.0, 792.0),
        "the intermediate node lost its inherited /MediaBox"
    );
}

#[test]
fn resizing_a_page_with_trim_and_bleed_boxes_is_refused() {
    // /TrimBox and /BleedBox are geometry in the page's own coordinates. A
    // resize that left them untouched would put the trim marks in the wrong
    // place on a print run, which is expensive and invisible on screen.
    let mut document = Document::open(&fixture("titan-pagetree.pdf"), FormatId::Pdf).expect("open");
    let error = document
        .resize_pdf_canvas_page(1, 500.0, 700.0)
        .expect_err("a page with trim geometry must not be silently resized");
    let message = error.to_string();
    assert!(
        message.contains("TrimBox") || message.contains("BleedBox"),
        "the refusal does not name the geometry: {message}"
    );
}

#[test]
fn a_page_without_dependent_geometry_can_still_be_resized() {
    // The guard must not refuse ordinary pages, or resizing is dead.
    let mut document = Document::open(&fixture("titan-inherit.pdf"), FormatId::Pdf).expect("open");
    document
        .resize_pdf_canvas_page(0, 500.0, 700.0)
        .expect("an ordinary page must still resize");
    let saved = document.encode().expect("save");
    let reopened = PdfCanvas::from_bytes(&saved).expect("reopen");
    assert_eq!(
        (reopened.pages()[0].width, reopened.pages()[0].height),
        (500.0, 700.0)
    );
}

#[test]
fn the_incremental_text_splice_matches_a_full_rebuild() {
    // The buffer is spliced rather than rebuilt after a canvas edit. A wrong
    // offset there corrupts the document text silently: the edit looks fine
    // and the text is wrong from that point on. Every UTF-16 offset the editor
    // uses comes from this buffer, so it is checked against the canvas after
    // each step, including a non-BMP character where UTF-16 and chars disagree.
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    document
        .register_pdf_font(fixture("titan-unicode.ttf"))
        .expect("register");

    let expect_consistent = |document: &Document, step: &str| {
        let joined = document
            .pdf_canvas_pages()
            .expect("pages")
            .iter()
            .map(|page| page.text())
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(
            document.text(),
            joined,
            "buffer drifted from the canvas: {step}"
        );

        // The per-page ranges must still address the buffer correctly.
        let units: Vec<u16> = document.text().encode_utf16().collect();
        for page in document.pdf_canvas_pages().expect("pages") {
            assert_eq!(
                String::from_utf16_lossy(&units[page.text_start as usize..page.text_end as usize]),
                page.text(),
                "a page range stopped matching its text: {step}"
            );
        }
    };

    expect_consistent(&document, "before any edit");

    let bounds = |top: f64| PdfCanvasBounds {
        left: 72.0,
        top,
        width: 200.0,
        height: 20.0,
    };

    // A plain edit, then one whose text is longer, then one outside the BMP.
    document
        .add_pdf_canvas_text(0, bounds(300.0), "First".to_string(), None, 12.0, 0.0, None)
        .expect("add");
    expect_consistent(&document, "after adding to page 1");

    document
        .add_pdf_canvas_text(
            0,
            bounds(330.0),
            "A much longer run".to_string(),
            None,
            12.0,
            0.0,
            None,
        )
        .expect("add");
    expect_consistent(&document, "after a longer run");

    document
        .add_pdf_canvas_text(
            1,
            bounds(360.0),
            "\u{20BB7}".to_string(),
            None,
            12.0,
            0.0,
            None,
        )
        .expect("add non-BMP");
    expect_consistent(&document, "after a non-BMP character on page 2");

    document.undo_pdf_canvas().expect("undo");
    expect_consistent(&document, "after undo");

    document.redo_pdf_canvas().expect("redo");
    expect_consistent(&document, "after redo");
}

#[test]
fn deleting_a_page_a_named_destination_targets_takes_the_destination_too() {
    // The catalogue holds /Dests aimed at page 2. Removing that page used to
    // be refused, since the destination would point at an object no longer in
    // the page tree: a link that silently goes nowhere, or somewhere else. The
    // destination goes with the page instead.
    let original = fixture("titan-dests.pdf");
    let before = PdfCanvas::from_bytes(&original).expect("open");
    assert_eq!(before.pages().len(), 2);

    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    document.delete_pdf_canvas_page(1).expect("the page and its destination go");
    let saved = document.encode().expect("save");
    let parsed = PdfDocument::parse(&saved).expect("parse");
    assert_eq!(pages(&parsed).len(), 1);
    let catalog = parsed.catalog().expect("catalog");
    let leftover = catalog
        .get("Dests")
        .map(|dests| parsed.resolve(dests))
        .and_then(Object::as_dict)
        .is_some_and(|dests| dests.contains("Chapter2"));
    assert!(!leftover, "the destination into the deleted page is still there");
}

#[test]
fn deleting_a_page_with_no_destinations_still_works() {
    // The guard must not make page deletion impossible in general.
    let original = fixture("titan-inherit.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    document.delete_pdf_canvas_page(1).expect("delete");
    let saved = document.encode().expect("save");

    let reopened = PdfCanvas::from_bytes(&saved).expect("reopen");
    assert_eq!(reopened.pages().len(), 1);
    assert!(reopened.pages()[0].text().contains("Inherited font text"));
}

#[test]
fn restructuring_a_page_tree_with_a_direct_child_is_refused() {
    // A page written inline in /Kids has no object number of its own, so the
    // tree cannot be rebuilt by rearranging references, and anything private
    // hanging off that dictionary would be dropped by regenerating it.
    let mut document = Document::open(&fixture("titan-pagetree.pdf"), FormatId::Pdf).expect("open");
    let error = document
        .delete_pdf_canvas_page(1)
        .err()
        .or_else(|| document.encode().err())
        .expect("a direct page-tree child must not be reorganized");
    assert!(
        error.to_string().contains("direct child"),
        "the refusal does not name the reason: {error}"
    );
}

#[test]
fn a_rotated_image_keeps_its_real_corners_not_just_a_bounding_box() {
    // A rotated image is not its bounding box, and a sheared one cannot be
    // described as "a box plus an angle" at all. The quad is what a selection
    // outline and a future transform both need; reconstructing it from the box
    // would silently square off the shape.
    let canvas = PdfCanvas::from_bytes(&fixture("titan-rotated.pdf")).expect("open");
    let images: Vec<_> = canvas.pages()[0]
        .elements
        .iter()
        .filter(|element| element.kind == PdfCanvasElementKind::Image)
        .collect();
    assert_eq!(images.len(), 2, "both placements should be present");

    for image in &images {
        let quad = image
            .source_quad
            .as_ref()
            .expect("a source image must carry its corners");
        assert_eq!(quad.len(), 4);
        // The quad must be a real shape, not a degenerate point.
        let width = quad
            .iter()
            .map(|point| point.x)
            .fold(f64::NEG_INFINITY, f64::max)
            - quad
                .iter()
                .map(|point| point.x)
                .fold(f64::INFINITY, f64::min);
        assert!(width > 1.0, "the quad collapsed: {quad:?}");

        // At least one edge is off-axis: that is the whole point of keeping it.
        let off_axis = quad.windows(2).any(|edge| {
            (edge[1].x - edge[0].x).abs() > 0.001 && (edge[1].y - edge[0].y).abs() > 0.001
        });
        assert!(off_axis, "no off-axis edge survived: {quad:?}");
    }

    // Rotating one *by its bounding box* is still refused: the box does not
    // describe the shape, so there is no honest answer to what the rotated
    // version of it would be. Moving and resizing are allowed: see
    // `a_sheared_image_can_be_moved_and_duplicated`.
    let mut document = Document::open(&fixture("titan-rotated.pdf"), FormatId::Pdf).expect("open");
    let error = document
        .transform_pdf_canvas_element(
            images[0].id,
            PdfCanvasBounds {
                left: 10.0,
                top: 10.0,
                width: 50.0,
                height: 50.0,
            },
            30.0,
        )
        .expect_err("a rotated placement cannot be rotated again by an axis-aligned box");
    assert!(
        error.to_string().contains("rotated") || error.to_string().contains("sheared"),
        "unhelpful error: {error}"
    );
}

/// The image on page 3 of the sample, which is axis-aligned and upright.
fn sample_image(canvas: &PdfCanvas) -> PdfCanvasElement {
    canvas.pages()[2]
        .elements
        .iter()
        .find(|element| element.kind == PdfCanvasElementKind::Image)
        .expect("the sample must carry an image")
        .clone()
}

/// Whether a placement is off-axis, read from the corners rather than from the
/// canvas's own flag: the corners are what the writer uses.
fn off_axis(element: &PdfCanvasElement) -> bool {
    element.source_quad.as_ref().is_some_and(|quad| {
        let first = (quad[1].x - quad[0].x, quad[1].y - quad[0].y);
        let second = (quad[3].x - quad[0].x, quad[3].y - quad[0].y);
        let horizontal_vertical = first.1.abs() <= 0.001 && second.0.abs() <= 0.001;
        let vertical_horizontal = first.0.abs() <= 0.001 && second.1.abs() <= 0.001;
        !(horizontal_vertical || vertical_horizontal)
    })
}

/// Whether a placement is sheared, as opposed to merely rotated: a rotation
/// keeps the two edges perpendicular, a shear does not.
fn sheared(element: &PdfCanvasElement) -> bool {
    element.source_quad.as_ref().is_some_and(|quad| {
        let first = (quad[1].x - quad[0].x, quad[1].y - quad[0].y);
        let second = (quad[3].x - quad[0].x, quad[3].y - quad[0].y);
        (first.0 * second.0 + first.1 * second.1).abs() > 0.001
    })
}

fn images_on(canvas: &PdfCanvas, page: usize) -> Vec<PdfCanvasElement> {
    canvas.pages()[page]
        .elements
        .iter()
        .filter(|element| element.kind == PdfCanvasElementKind::Image)
        .cloned()
        .collect()
}

#[test]
fn a_placed_image_is_not_mirrored() {
    // PDF image space puts sample row 0 at the *top* of the unit square, and
    // display space puts y=0 at the top of the page. So the placement matrix
    // has to be built from the box's bottom corners; building it from the top
    // ones negates the vertical scale.
    //
    // Nothing else notices. The bounding box still lands exactly where it was
    // asked to, the file still reopens, the round trip still agrees, and
    // every picture Titan places is upside down. That is how this shipped:
    // the whole suite passed on both signs. Only the corner correspondence
    // shows it, so that is what is asserted here.
    let original = fixture("titan-sample.pdf");
    let image = sample_image(&PdfCanvas::from_bytes(&original).expect("canvas"));
    let before = image
        .source_quad
        .clone()
        .expect("a source image has corners");
    // Corner 0 is the source rectangle's origin, which for an upright
    // placement is the *bottom* left: further down the page than corner 3.
    assert!(
        before[0].y > before[3].y,
        "the fixture placement is not upright: {before:?}"
    );

    let mut duplicated = Document::open(&original, FormatId::Pdf).expect("open");
    duplicated
        .duplicate_pdf_canvas_element(image.id)
        .expect("duplicate");
    let saved = duplicated.encode().expect("save");
    let reopened = PdfCanvas::from_bytes(&saved).expect("reopen");

    let copies = images_on(&reopened, 2);
    assert_eq!(copies.len(), 2, "the duplicate did not survive the save");
    let copy = copies
        .iter()
        .find(|candidate| candidate.bounds.left > image.bounds.left + 4.0)
        .expect("the offset copy");
    let after = copy.source_quad.clone().expect("the copy has corners");

    // The copy is the original shifted by the duplication offset: corner for
    // corner. A mirrored placement reverses which corner is which, so this
    // fails on the flip even though the bounding boxes agree.
    for (index, (from, to)) in before.iter().zip(&after).enumerate() {
        assert!(
            (to.x - (from.x + 8.0)).abs() < 0.01 && (to.y - (from.y + 8.0)).abs() < 0.01,
            "corner {index} moved to {to:?}, expected {from:?} offset by 8"
        );
    }
}

#[test]
fn an_inserted_image_is_placed_upright() {
    // Same flip, reached through the other writer path: an inserted image is
    // placed from its bounds alone, with no recorded corners to copy.
    let original = fixture("titan-sample.pdf");
    let base = images_on(&PdfCanvas::from_bytes(&original).expect("canvas"), 0).len();
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    let bounds = PdfCanvasBounds {
        left: 100.0,
        top: 120.0,
        width: 90.0,
        height: 45.0,
    };
    document
        .add_pdf_canvas_image(0, bounds, png_1x1(), 0.0)
        .expect("insert an image");
    let saved = document.encode().expect("save");
    let reopened = PdfCanvas::from_bytes(&saved).expect("reopen");

    // Additions are appended to the content stream, so the new placement is
    // the last one discovered on the page.
    let inserted = images_on(&reopened, 0);
    assert_eq!(
        inserted.len(),
        base + 1,
        "the inserted image did not survive"
    );
    let quad = inserted
        .last()
        .expect("the inserted image")
        .source_quad
        .clone()
        .expect("a placed image has corners");
    assert!(
        quad[0].y > quad[3].y,
        "the inserted image was placed upside down: {quad:?}"
    );
    assert!((quad[0].x - bounds.left).abs() < 0.01, "{quad:?}");
    assert!((quad[0].y - bounds.bottom()).abs() < 0.01, "{quad:?}");
    assert!((quad[1].x - bounds.right()).abs() < 0.01, "{quad:?}");
    assert!((quad[3].y - bounds.top).abs() < 0.01, "{quad:?}");
}

#[test]
fn a_sheared_image_can_be_moved_and_duplicated() {
    // A box map is an axis-aligned scale and translation, which commutes with
    // taking a bounding box: it carries the real corners faithfully and their
    // bounding box lands exactly where the drag put it. So moving and resizing
    // a sheared object needs no refusal, only rotating it does.
    let original = fixture("titan-rotated.pdf");
    let sheared = images_on(&PdfCanvas::from_bytes(&original).expect("canvas"), 0)
        .into_iter()
        .find(sheared)
        .expect("the fixture carries a sheared placement");
    let before = sheared.source_quad.clone().expect("corners");

    let target = PdfCanvasBounds {
        left: 40.0,
        top: 60.0,
        width: sheared.bounds.width * 2.0,
        height: sheared.bounds.height * 0.5,
    };
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    document
        .transform_pdf_canvas_element(sheared.id, target, sheared.rotation_degrees)
        .expect("a sheared image can be moved and resized");
    let saved = document.encode().expect("save");
    let reopened = PdfCanvas::from_bytes(&saved).expect("reopen");

    let moved = images_on(&reopened, 0)
        .into_iter()
        .find(|image| off_axis(image) && image.bounds.left < 100.0)
        .expect("the moved placement");
    let after = moved.source_quad.clone().expect("corners");

    // The shear survived: the shape is still off-axis, not squared off.
    assert!(
        off_axis(&moved),
        "the move squared off a sheared object: {after:?}"
    );
    // And every corner is where the box map put it.
    let scale_x = target.width / sheared.bounds.width;
    let scale_y = target.height / sheared.bounds.height;
    for (index, (from, to)) in before.iter().zip(&after).enumerate() {
        let expected_x = target.left + (from.x - sheared.bounds.left) * scale_x;
        let expected_y = target.top + (from.y - sheared.bounds.top) * scale_y;
        assert!(
            (to.x - expected_x).abs() < 0.05 && (to.y - expected_y).abs() < 0.05,
            "corner {index} landed at {to:?}, expected ({expected_x}, {expected_y})"
        );
    }

    // Duplication is a pure translation, which every affine placement can
    // express, so it is allowed for a sheared object too.
    let mut copier = Document::open(&original, FormatId::Pdf).expect("open");
    copier
        .duplicate_pdf_canvas_element(sheared.id)
        .expect("a sheared image can be duplicated");
    let copied = PdfCanvas::from_bytes(&copier.encode().expect("save")).expect("reopen");
    let images = images_on(&copied, 0);
    assert_eq!(images.len(), 3, "the copy did not survive the save");
    // The copy is appended to the content stream, so it is discovered last.
    let copy = images.last().expect("the copy");
    for (index, (from, to)) in before
        .iter()
        .zip(copy.source_quad.as_ref().expect("corners"))
        .enumerate()
    {
        assert!(
            (to.x - (from.x + 8.0)).abs() < 0.05 && (to.y - (from.y + 8.0)).abs() < 0.05,
            "corner {index} of the copy landed at {to:?}"
        );
    }
}

#[test]
fn an_image_can_be_placed_by_its_corners() {
    // The general transform, and the only one that can rotate a shape a
    // bounding box does not describe. The corners written to the file must be
    // the corners that were asked for.
    let original = fixture("titan-sample.pdf");
    let image = sample_image(&PdfCanvas::from_bytes(&original).expect("canvas"));
    // A sheared parallelogram: no box and angle can express this.
    let quad = vec![
        PdfCanvasPoint { x: 120.0, y: 400.0 },
        PdfCanvasPoint { x: 300.0, y: 360.0 },
        PdfCanvasPoint { x: 340.0, y: 250.0 },
        PdfCanvasPoint { x: 160.0, y: 290.0 },
    ];

    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    document
        .set_pdf_canvas_element_quad(image.id, quad.clone())
        .expect("an image can be placed by its corners");
    let saved = document.encode().expect("save");
    let reopened = PdfCanvas::from_bytes(&saved).expect("reopen");

    let placed = images_on(&reopened, 2);
    assert_eq!(placed.len(), 1, "the placement was duplicated or lost");
    let after = placed[0].source_quad.clone().expect("corners");
    for (index, (want, got)) in quad.iter().zip(&after).enumerate() {
        assert!(
            (got.x - want.x).abs() < 0.05 && (got.y - want.y).abs() < 0.05,
            "corner {index} was written as {got:?}, asked for {want:?}"
        );
    }
    assert!(off_axis(&placed[0]), "the shear was squared off");
}

#[test]
fn a_shear_the_bounding_box_cannot_see_still_reaches_the_file() {
    // Two parallelograms can share a bounding box and a leading edge and still
    // be different shapes: lean the shear the other way. A writer that decides
    // whether an object moved by comparing boxes and angles sees no change at
    // all here, accepts the edit, reports success, and saves the old shape.
    let original = fixture("titan-sample.pdf");
    let leaning_left = vec![
        PdfCanvasPoint { x: 100.0, y: 300.0 },
        PdfCanvasPoint { x: 300.0, y: 300.0 },
        PdfCanvasPoint { x: 350.0, y: 200.0 },
        PdfCanvasPoint { x: 150.0, y: 200.0 },
    ];
    let image = sample_image(&PdfCanvas::from_bytes(&original).expect("canvas"));
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    document
        .set_pdf_canvas_element_quad(image.id, leaning_left)
        .expect("first placement");
    let once = document.encode().expect("save");

    let reopened = PdfCanvas::from_bytes(&once).expect("reopen");
    let placed = images_on(&reopened, 2);
    let first = placed[0].clone();
    let discovered = first.source_quad.clone().expect("corners");

    // Mirror the shape by permuting the corners' own x coordinates rather than
    // computing new ones, so the bounding box comes out bit-identical. A box
    // that differs even in the last place would make the comparison below fire
    // for the wrong reason and prove nothing.
    let leaning_right = vec![
        PdfCanvasPoint {
            x: discovered[3].x,
            y: discovered[0].y,
        },
        PdfCanvasPoint {
            x: discovered[2].x,
            y: discovered[1].y,
        },
        PdfCanvasPoint {
            x: discovered[1].x,
            y: discovered[2].y,
        },
        PdfCanvasPoint {
            x: discovered[0].x,
            y: discovered[3].y,
        },
    ];

    let mut second = Document::open(&once, FormatId::Pdf).expect("open");
    second
        .set_pdf_canvas_element_quad(first.id, leaning_right.clone())
        .expect("second placement");

    // The two shapes really are indistinguishable by box and angle.
    let after_edit = second
        .pdf_canvas_page(2)
        .expect("page")
        .elements
        .iter()
        .find(|element| element.id == first.id)
        .expect("the placed image")
        .clone();
    assert_eq!(first.bounds, after_edit.bounds, "the boxes must be equal");
    assert_eq!(
        first.rotation_degrees, after_edit.rotation_degrees,
        "the angles must be equal"
    );

    let twice = second.encode().expect("save");
    let final_quad = images_on(&PdfCanvas::from_bytes(&twice).expect("reopen"), 2)[0]
        .source_quad
        .clone()
        .expect("corners");
    for (index, (want, got)) in leaning_right.iter().zip(&final_quad).enumerate() {
        assert!(
            (got.x - want.x).abs() < 0.05 && (got.y - want.y).abs() < 0.05,
            "corner {index} was written as {got:?}, asked for {want:?}"
        );
    }
}

/// Every `cm` matrix in a page's content stream, in order.
fn placement_matrices(bytes: &[u8], page_index: usize) -> Vec<[f64; 6]> {
    let document = PdfDocument::parse(bytes).expect("reopen");
    let page = &pages(&document)[page_index];
    let content = page_content(&document, page);
    let text = String::from_utf8_lossy(&content);

    let mut out = Vec::new();
    let mut operands: Vec<f64> = Vec::new();
    for token in text.split_whitespace() {
        if token == "cm" {
            if operands.len() >= 6 {
                let tail = &operands[operands.len() - 6..];
                out.push([tail[0], tail[1], tail[2], tail[3], tail[4], tail[5]]);
            }
            operands.clear();
        } else if let Ok(value) = token.parse::<f64>() {
            operands.push(value);
        } else {
            operands.clear();
        }
    }
    out
}

#[test]
fn an_unchanged_placement_is_written_back_exactly_as_the_source_drew_it() {
    // The strongest statement available about placement, because it appeals to
    // nothing outside the file: whatever convention the source PDF used to draw
    // an image, Titan reproduces it. A duplicate changes only position, so its
    // matrix must be the original's with the translation moved and every other
    // term identical.
    //
    // This is what the other orientation tests cannot give on their own. They
    // assert that corners correspond the way the PDF specification says they
    // do, which is only as good as that reading. This one would fail on a
    // vertical mirror, a horizontal one, a transposition or a sign error
    // without knowing what any of those are: it just checks that Titan wrote
    // back what real software wrote in the first place.
    // An upright placement, a rotation and a shear. The upright one matters
    // most: it is the case the writer used to get wrong, and the one every
    // ordinary document is made of.
    for (name, page) in [("titan-sample.pdf", 2), ("titan-rotated.pdf", 0)] {
        check_placements_round_trip(&fixture(name), page, name);
    }
}

fn check_placements_round_trip(original: &[u8], page: usize, name: &str) {
    let before = placement_matrices(original, page);
    assert!(
        !before.is_empty(),
        "{name} page {page} draws no placement to check"
    );

    for (index, source) in before.iter().enumerate() {
        let canvas = PdfCanvas::from_bytes(original).expect("canvas");
        let image = images_on(&canvas, page)[index].clone();
        let mut document = Document::open(original, FormatId::Pdf).expect("open");
        document
            .duplicate_pdf_canvas_element(image.id)
            .expect("duplicate");
        let saved = document.encode().expect("save");

        // The page has no rotation and its crop starts at the origin, so the
        // 8-point display offset is +8 across and 8 *down* the page, which is
        // downward in display space and so downward in user space too.
        let expected = [
            source[0],
            source[1],
            source[2],
            source[3],
            source[4] + 8.0,
            source[5] - 8.0,
        ];
        let written = placement_matrices(&saved, page);
        let matched = written.iter().any(|candidate| {
            candidate
                .iter()
                .zip(&expected)
                .all(|(got, want)| (got - want).abs() < 0.01)
        });
        assert!(
            matched,
            "{name}: placement {index} was drawn as {source:?}; the copy should be \
             {expected:?} but the page holds {written:?}"
        );
    }
}

#[test]
fn a_perspective_quad_is_refused() {
    // A content stream places an XObject with `cm`, which is affine: it can
    // carry a rectangle to a parallelogram and to nothing else. Accepting a
    // general quadrilateral would draw one shape on the canvas and write a
    // different one to the file.
    let original = fixture("titan-sample.pdf");
    let image = sample_image(&PdfCanvas::from_bytes(&original).expect("canvas"));
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    let error = document
        .set_pdf_canvas_element_quad(
            image.id,
            vec![
                PdfCanvasPoint { x: 100.0, y: 400.0 },
                PdfCanvasPoint { x: 300.0, y: 400.0 },
                PdfCanvasPoint { x: 260.0, y: 250.0 },
                PdfCanvasPoint { x: 100.0, y: 200.0 },
            ],
        )
        .expect_err("a perspective quad has no affine placement");
    assert!(
        error.to_string().contains("parallelogram"),
        "unhelpful error: {error}"
    );
}

/// The canvas objects on a page, by the text they draw.
fn text_positions(bytes: &[u8]) -> Vec<(String, f64)> {
    let canvas = PdfCanvas::from_bytes(bytes).expect("canvas");
    canvas.pages()[0]
        .elements
        .iter()
        .filter(|element| element.kind == PdfCanvasElementKind::Text)
        .map(|element| {
            (
                element.text.clone().unwrap_or_default(),
                element.bounds.left,
            )
        })
        .collect()
}

#[test]
fn one_string_of_a_kerned_line_can_be_edited_without_moving_its_neighbours() {
    // §5 recorded this as a refusal: a `TJ` array places every string by the
    // accumulated advance of the ones before it, so changing one string's width
    // slides all of them. The compensating number was appended after the whole
    // operation, which cannot reach a string inside it, hence the refusal.
    //
    // Putting the number directly after the edited string does reach them. That
    // is what this checks: the *untouched* neighbours must not move, which is
    // the thing the refusal existed to protect.
    let original = fixture("titan-kerned.pdf");
    let before = text_positions(&original);
    assert!(
        before.len() >= 3,
        "the fixture should draw a kerned line of several strings: {before:?}"
    );

    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    let target = document
        .pdf_canvas_page(0)
        .unwrap()
        .elements
        .iter()
        .find(|element| element.text.as_deref() == Some("Wave"))
        .expect("the first string of the kerned line")
        .id;
    document
        .replace_pdf_canvas_text(target, "Wavelength".to_string())
        .expect("a string inside a kerned line can now be edited");

    let saved = document.encode().expect("save");
    assert!(saved.starts_with(&original), "the update was not appended");
    let after = text_positions(&saved);

    let find = |items: &[(String, f64)], text: &str| {
        items
            .iter()
            .find(|(value, _)| value == text)
            .map(|(_, left)| *left)
    };
    assert_eq!(
        find(&after, "Wave"),
        None,
        "the edited string is still there: {after:?}"
    );
    assert!(
        find(&after, "Wavelength").is_some(),
        "the new text was not written: {after:?}"
    );
    for neighbour in ["form", "Editor", "Second line"] {
        let (was, now) = (find(&before, neighbour), find(&after, neighbour));
        let was = was.unwrap_or_else(|| panic!("{neighbour} missing before: {before:?}"));
        let now = now.unwrap_or_else(|| panic!("{neighbour} missing after: {after:?}"));
        assert!(
            (now - was).abs() < 0.01,
            "{neighbour} moved from {was} to {now}; the edit slid its neighbours"
        );
    }
}

#[test]
fn a_form_drawn_once_is_told_apart_from_one_drawn_twice() {
    // Nested text is read-only because one form can be drawn on several pages,
    // so editing inside it would change every other use. That reason does not
    // reach a form drawn exactly once, and producers that wrap a whole page in
    // a single form would otherwise make the entire file uneditable. Counting
    // is what separates the two, and it has to count across the *document*:
    // "used once on this page" is not the same claim.
    let document = PdfDocument::parse(&fixture("titan-forms.pdf")).expect("parse");
    let counts = form_use_counts(&document);

    // The fixture draws Fx1 and Fx2 once each, Fx5 twice on one page, and has a
    // cycle where Fx3 is entered from the page and again from Fx4.
    let by_number: std::collections::HashMap<u32, usize> = counts
        .iter()
        .map(|((number, _), count)| (*number, *count))
        .collect();

    assert_eq!(
        by_number.get(&13),
        Some(&1),
        "Fx1 is drawn once: {by_number:?}"
    );
    assert_eq!(
        by_number.get(&14),
        Some(&1),
        "Fx2 is drawn once: {by_number:?}"
    );
    assert_eq!(
        by_number.get(&18),
        Some(&2),
        "Fx5 is drawn twice on one page: {by_number:?}"
    );
    assert_eq!(
        by_number.get(&16),
        Some(&2),
        "the cycle re-enters Fx3, so it is not single use: {by_number:?}"
    );
}

/// Every fixture that opens as a canvas, for the sweeps below.
#[test]
fn a_signature_can_be_drawn_and_lands_the_way_it_was_drawn() {
    // A drawn signature is written as vector paths, so what has to be checked
    // is that the strokes come out where the finger put them. This project has
    // already shipped a placement that passed every size assertion while
    // drawing the picture upside down, so the assertion here is *correspondence*:
    // a mark drawn near the top of the box must reach the file near the top
    // of the box.
    let original = fixture("titan-sample.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");

    // An L: down the left side, then along the bottom. Deliberately not
    // symmetric in either axis, so a mirror or a transposition cannot hide.
    let stroke = vec![
        PdfCanvasPoint { x: 100.0, y: 300.0 },
        PdfCanvasPoint { x: 100.0, y: 400.0 },
        PdfCanvasPoint { x: 180.0, y: 400.0 },
    ];
    let outcome = document
        .add_pdf_canvas_ink(
            0,
            vec![stroke.clone()],
            2.0,
            PdfCanvasColor {
                red: 0.0,
                green: 0.0,
                blue: 0.5,
            },
        )
        .expect("draw a signature");

    let element = outcome.element.expect("the drawing is an object");
    assert_eq!(element.kind, PdfCanvasElementKind::VectorPath);
    // The box contains the ink, not just the centre line: half a stroke width
    // on each side, or the selection clips what it is meant to hold.
    assert_eq!(element.bounds.left, 99.0);
    assert_eq!(element.bounds.top, 299.0);
    assert_eq!(element.bounds.width, 82.0);
    assert_eq!(element.bounds.height, 102.0);

    let saved = document.encode().expect("save");
    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    let redrawn = reopened
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .find(|element| element.kind == PdfCanvasElementKind::VectorPath)
        .expect("the drawing survived the round trip")
        .clone();

    // Read back from the file it is an ordinary vector path, and a path is
    // measured by the line itself: the file does not record that this was ink
    // drawn with a 2pt pen. So the box comes back as the *centre line*: the
    // drawn box less half a stroke width on each side.
    let tolerance = 0.5;
    assert!(
        (redrawn.bounds.left - 100.0).abs() < tolerance
            && (redrawn.bounds.top - 300.0).abs() < tolerance,
        "the drawing did not land where it was drawn: {:?}",
        redrawn.bounds
    );

    // And now the assertion that actually pins the orientation. **The box does
    // not**: mirror this L inside its own box and the box is bit-identical, so
    // every bounds check above passes against a drawing that comes out
    // backwards. That is not hypothetical: it is the shape of a bug this
    // project shipped once, in image placement, and a first version of this
    // very test passed against a deliberately flipped normalization.
    //
    // So check the corners against the file: display y counts down from the
    // top, PDF user space counts up from the bottom, so the first point of the
    // stroke, drawn at display y 300 on a 792-point page, must be written at
    // user y 492. A flip would write it at 392, where the stroke *ends*.
    let drawing = appended_drawing(&saved);
    assert!(
        drawing.contains("100 492 m"),
        "the stroke does not start where the finger started:\n{drawing}"
    );
    assert!(
        drawing.contains("180 392 l"),
        "the stroke does not end where the finger ended:\n{drawing}"
    );
}

/// The drawing operators Titan appended to `saved`.
///
/// Panics rather than returning nothing when the drawing cannot be found: a
/// check that quietly passes when it cannot see the thing it is checking is
/// worse than no check.
///
/// Reads the page's *decoded* content rather than scanning the file for
/// plaintext operators, because appended streams are Flate-encoded: scanning
/// raw bytes would find nothing and every caller would fail, which is exactly
/// what this function is built to make impossible to miss.
fn appended_drawing(saved: &[u8]) -> String {
    let document = PdfDocument::parse(saved).expect("the saved file parses");
    let page = pages(&document)
        .into_iter()
        .next()
        .expect("the saved file has a page");
    let text = String::from_utf8_lossy(&page_content(&document, &page)).into_owned();
    let colour = text
        .find(" RG")
        .expect("the saved file contains no stroked path");
    let start = text[..colour]
        .rfind("q\n")
        .expect("the drawing does not save the graphics state");
    let end = start
        + text[start..]
            .find("\nQ\n")
            .expect("the drawing never restores the graphics state");
    text[start..end].to_string()
}

#[test]
fn a_drawing_moves_and_copies_like_any_other_object() {
    let original = fixture("titan-sample.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    let ink = document
        .add_pdf_canvas_ink(
            0,
            vec![vec![
                PdfCanvasPoint { x: 100.0, y: 300.0 },
                PdfCanvasPoint { x: 160.0, y: 340.0 },
            ]],
            1.5,
            PdfCanvasColor {
                red: 0.1,
                green: 0.1,
                blue: 0.1,
            },
        )
        .expect("draw")
        .element
        .expect("element")
        .id;

    document
        .transform_pdf_canvas_element(
            ink,
            PdfCanvasBounds {
                left: 300.0,
                top: 500.0,
                width: 120.0,
                height: 80.0,
            },
            0.0,
        )
        .expect("a drawing can be moved and resized");
    document
        .duplicate_pdf_canvas_element(ink)
        .expect("a drawing can be copied");
    let saved = document.encode().expect("save");

    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    let drawings: Vec<_> = reopened
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .filter(|element| element.kind == PdfCanvasElementKind::VectorPath)
        .collect();
    assert_eq!(
        drawings.len(),
        2,
        "both the drawing and its copy should be in the file"
    );

    document
        .delete_pdf_canvas_element(ink)
        .expect("a drawing can be deleted");
}

#[test]
fn a_drawing_that_cannot_be_written_is_refused_as_it_is_made() {
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    let black = PdfCanvasColor {
        red: 0.0,
        green: 0.0,
        blue: 0.0,
    };
    let point = || vec![vec![PdfCanvasPoint { x: 100.0, y: 100.0 }]];

    assert!(
        document.add_pdf_canvas_ink(0, vec![], 2.0, black).is_err(),
        "a drawing with no points is not a drawing"
    );
    assert!(
        document.add_pdf_canvas_ink(0, point(), 0.0, black).is_err(),
        "a line of no width draws nothing"
    );
    assert!(
        document
            .add_pdf_canvas_ink(0, point(), f64::NAN, black)
            .is_err(),
        "a width that is not a number cannot be written"
    );
    assert!(
        document
            .add_pdf_canvas_ink(
                0,
                vec![vec![PdfCanvasPoint {
                    x: f64::INFINITY,
                    y: 100.0
                }]],
                2.0,
                black
            )
            .is_err(),
        "a point that is not finite cannot be written"
    );
    assert!(
        document
            .add_pdf_canvas_ink(
                0,
                point(),
                2.0,
                PdfCanvasColor {
                    red: 1.5,
                    green: 0.0,
                    blue: 0.0
                }
            )
            .is_err(),
        "a colour outside 0..1 is not a colour"
    );

    // A single dot is a real drawing, it is what the dot on an "i" is, so it
    // must be accepted where the cases above are refused.
    document
        .add_pdf_canvas_ink(0, point(), 2.0, black)
        .expect("a single dot is a drawing");
}

#[test]
fn an_image_written_inline_can_still_be_copied() {
    // An inline image lives in the drawing program itself, so there is no
    // resource to point a second `Do` at. Copying one used to be refused for
    // that reason. Re-emitting the original `BI … EI` run under a new placement
    // needs no resource and no decoding: the copy is the same bytes.
    let original = fixture("titan-sample.pdf");
    let source = Document::open(&original, FormatId::Pdf).expect("open");
    let (page_index, element_id) = source
        .pdf_canvas_pages()
        .expect("pages")
        .iter()
        .flat_map(|page| page.elements.iter().map(move |e| (page.index, e)))
        .find(|(_, element)| element.kind == PdfCanvasElementKind::Image)
        .map(|(page, element)| (page, element.id))
        .expect("the fixture draws an image");
    let before = source
        .pdf_canvas_page(page_index)
        .expect("page")
        .elements
        .iter()
        .filter(|element| element.kind == PdfCanvasElementKind::Image)
        .count();

    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    document
        .duplicate_pdf_canvas_element(element_id)
        .expect("an inline image can be copied");
    let saved = document.encode().expect("save");

    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    let images: Vec<_> = reopened
        .pdf_canvas_page(page_index)
        .expect("page")
        .elements
        .iter()
        .filter(|element| element.kind == PdfCanvasElementKind::Image)
        .collect();
    assert_eq!(
        images.len(),
        before + 1,
        "the copy did not survive the round trip"
    );

    // The copy is offset from the original rather than drawn on top of it,
    // which is what makes it visible as a separate object.
    assert_ne!(
        images[0].bounds.left, images[1].bounds.left,
        "the copy landed exactly on its original"
    );
    assert_eq!(
        images[0].bounds.width, images[1].bounds.width,
        "the copy is not the same size as its original"
    );
}

#[test]
fn editing_a_previewed_page_drops_the_stale_preview_instead_of_refusing() {
    // `/Thumb` is a cached picture of the page shown in a viewer's sidebar. It
    // is not part of what the page draws, and a viewer that wants one can make
    // it. Refusing the user's edit to keep a preview that is about to be wrong
    // protects bookkeeping at the document's expense.
    let original = fixture("titan-thumb.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    let element = first_text_element_on(&document, 0);

    document
        .replace_pdf_canvas_text(element, "Edited previewed page".to_string())
        .expect("a cached preview must not block an edit");
    let saved = document.encode().expect("save");

    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    assert!(
        reopened.text().contains("Edited previewed page"),
        "the edit did not survive the round trip: {:?}",
        reopened.text()
    );

    // The newest revision of page 1 must no longer claim a thumbnail. The
    // original bytes are still in the file: an incremental update appends,
    // so this checks the page object that now wins, not the whole file.
    let document = PdfDocument::parse(&saved).expect("parse saved");
    let page = pages(&document)
        .into_iter()
        .find(|page| page.index == 0)
        .expect("page 1");
    assert!(
        !page.dict.contains("Thumb"),
        "the stale preview is still attached to the edited page"
    );

    // Dropping it is targeted: an untouched page keeps everything it had, and
    // the page that lost its preview keeps the rest of its own entries.
    assert!(
        page.dict.contains("Contents"),
        "the page lost more than its preview"
    );
}

#[test]
fn a_file_that_cannot_be_saved_refuses_the_first_edit_not_the_save() {
    // Each of these was accepted for a whole session and then refused by the
    // save, which is the worst shape a refusal can take. They are properties of
    // the file, all knowable when it opens.
    // A damaged file is not one of them any more: it is repaired as it opens,
    // and its edits are saved like any other file's.
    let damaged = Document::open(&fixture("titan-damaged.pdf"), FormatId::Pdf).expect("open");
    let element = damaged
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .first()
        .expect("an object to edit")
        .id;
    let mut damaged = damaged;
    damaged
        .delete_pdf_canvas_element(element)
        .expect("a repaired file takes an edit");
    let saved = damaged.encode().expect("and saves it");
    assert!(
        !PdfDocument::parse(&saved)
            .expect("reopen")
            .recovered,
        "the saved file still needs recovery"
    );

    // Page labels index pages by position, so a structural change rebuilds
    // them for the new order (page_labels.rs) rather than refusing it, which it
    // did until 2026-10-03. tests/pdf_page_labels.rs checks the labels.
    for name in ["add", "delete", "reorder"] {
        let mut labelled =
            Document::open(&fixture("titan-pagelabels.pdf"), FormatId::Pdf).expect("open");
        match name {
            "add" => labelled.add_pdf_canvas_page(1, 612.0, 792.0).map(|_| ()),
            "delete" => labelled.delete_pdf_canvas_page(1).map(|_| ()),
            _ => labelled.reorder_pdf_canvas_page(0, 1).map(|_| ()),
        }
        .unwrap_or_else(|error| panic!("{name}: a labelled file takes a structural edit: {error}"));
        let saved = labelled.encode().unwrap_or_else(|error| panic!("{name}: and saves it: {error}"));
        let reopened = PdfDocument::parse(&saved).expect("reopen");
        assert!(
            reopened.catalog().is_some_and(|catalog| catalog.contains("PageLabels")),
            "{name}: the labels went"
        );
    }

    // A page carrying /PieceInfo cannot have its drawing program replaced, and
    // a resize rewrites that program to rescale what is on the page.
    let mut piece = Document::open(&fixture("titan-pieceinfo.pdf"), FormatId::Pdf).expect("open");
    let error = piece
        .resize_pdf_canvas_page(0, 595.0, 842.0)
        .expect_err("a /PieceInfo page refuses a resize");
    assert!(
        error.to_string().contains("PieceInfo"),
        "unexpected reason: {error}"
    );
}

fn every_canvas_fixture() -> Vec<(&'static str, Vec<u8>)> {
    [
        "titan-sample.pdf",
        "titan-forms.pdf",
        "titan-rotated.pdf",
        "titan-kerned.pdf",
        "titan-inherit.pdf",
        "titan-pagetree.pdf",
        "titan-dests.pdf",
        "titan-xrefstream.pdf",
        "titan-legacy13.pdf",
        "titan-lastmodified.pdf",
        // A page whose content rewrite is refused, and a file that may not open
        // at all: both belong in a sweep about refusals, which is where the
        // interesting cases live.
        "titan-pieceinfo.pdf",
        "titan-damaged.pdf",
        "titan-pagelabels.pdf",
        "titan-thumb.pdf",
    ]
    .into_iter()
    .map(|name| (name, fixture(name)))
    .collect()
}

#[test]
fn no_edit_the_canvas_accepts_is_refused_by_the_save() {
    // An edit accepted and then refused at save is the worst shape a refusal
    // can take: the user keeps working, and the failure arrives attached to a
    // save they cannot complete, about an object they may no longer have in
    // mind. Every refusal the canvas can reach on its own belongs at the
    // keystroke.
    //
    // This drives every operation on every object of every fixture and fails
    // if any of them is accepted and then rejected. It is a sweep rather than a
    // list of cases because the interesting ones were not the ones anybody
    // predicted: the last four found this way were an inline image with no
    // resource to copy, a page written directly into the page tree, an
    // *unrelated* such page blocking edits elsewhere, and a subset font with no
    // glyph for the typed character.
    let mut gaps: Vec<String> = Vec::new();

    for (name, bytes) in every_canvas_fixture() {
        let Ok(canvas) = PdfCanvas::from_bytes(&bytes) else {
            continue;
        };
        for page in canvas.pages() {
            for element in &page.elements {
                let id = element.id;
                for operation in [
                    "transform",
                    "delete",
                    "duplicate",
                    "text",
                    "z-index",
                    "quad",
                ] {
                    let Ok(mut document) = Document::open(&bytes, FormatId::Pdf) else {
                        continue;
                    };
                    let accepted = match operation {
                        "transform" => document
                            .transform_pdf_canvas_element(
                                id,
                                PdfCanvasBounds {
                                    left: element.bounds.left + 5.0,
                                    top: element.bounds.top + 5.0,
                                    width: element.bounds.width.max(1.0),
                                    height: element.bounds.height.max(1.0),
                                },
                                element.rotation_degrees,
                            )
                            .is_ok(),
                        "delete" => document.delete_pdf_canvas_element(id).is_ok(),
                        "duplicate" => document.duplicate_pdf_canvas_element(id).is_ok(),
                        "text" => document
                            .replace_pdf_canvas_text(id, "Zq".to_string())
                            .is_ok(),
                        "z-index" => document
                            .set_pdf_canvas_z_index(id, element.z_index + 1)
                            .is_ok(),
                        // The general placement, which the box drag cannot
                        // reach. A pure translation of the object's own corners
                        // is a parallelogram whatever shape it started as.
                        _ => match &element.source_quad {
                            Some(quad) => document
                                .set_pdf_canvas_element_quad(
                                    id,
                                    quad.iter()
                                        .map(|corner| PdfCanvasPoint {
                                            x: corner.x + 5.0,
                                            y: corner.y + 5.0,
                                        })
                                        .collect(),
                                )
                                .is_ok(),
                            None => false,
                        },
                    };
                    if !accepted {
                        continue;
                    }
                    if let Err(error) = document.encode() {
                        gaps.push(format!(
                            "{name} page {} {:?}/{:?} [{operation}] -> {error}",
                            page.index, element.kind, element.origin
                        ));
                    }
                }
            }
        }

        // The text blocks, which are what an editor actually rewrites. A block
        // is many runs at once, so a refusal any one of them could raise has to
        // arrive at the keystroke like every other.
        for page in canvas.pages() {
            let Ok(blocks) = canvas.text_blocks(page.index) else {
                continue;
            };
            for block in blocks {
                for operation in ["block text", "block move"] {
                    let Ok(mut document) = Document::open(&bytes, FormatId::Pdf) else {
                        continue;
                    };
                    let accepted = match operation {
                        "block text" => document
                            .replace_pdf_text_block(
                                block.element_ids.clone(),
                                format!("{} Zq", block.text),
                            )
                            .is_ok(),
                        _ => document
                            .move_pdf_text_block(
                                block.element_ids.clone(),
                                PdfCanvasBounds {
                                    left: block.bounds.left + 4.0,
                                    top: block.bounds.top + 4.0,
                                    width: (block.bounds.width - 8.0).max(12.0),
                                    height: block.bounds.height.max(1.0),
                                },
                            )
                            .is_ok(),
                    };
                    if !accepted {
                        continue;
                    }
                    if let Err(error) = document.encode() {
                        gaps.push(format!(
                            "{name} page {} block {} [{operation}] -> {error}",
                            page.index, block.id
                        ));
                    }
                }
            }
        }

        // The page-level operations, which no amount of walking the elements
        // reaches. A page can refuse for reasons none of its objects can see:
        // it is the page that carries `/Thumb`, `/PieceInfo` and the boxes a
        // resize would invalidate, and the page that may have no object of its
        // own to replace.
        let page_count = canvas.pages().len() as u32;
        for page_index in 0..page_count {
            for operation in ["add", "delete", "reorder", "resize", "convert scanned"] {
                let Ok(mut document) = Document::open(&bytes, FormatId::Pdf) else {
                    continue;
                };
                let accepted = match operation {
                    "add" => document
                        .add_pdf_canvas_page(page_index, 612.0, 792.0)
                        .is_ok(),
                    "delete" => document.delete_pdf_canvas_page(page_index).is_ok(),
                    "reorder" => {
                        let to = (page_index + 1) % page_count;
                        to != page_index && document.reorder_pdf_canvas_page(page_index, to).is_ok()
                    }
                    "resize" => document
                        .resize_pdf_canvas_page(page_index, 595.0, 842.0)
                        .is_ok(),
                    _ => document
                        .convert_scanned_pdf_page_to_editable_blank(page_index)
                        .is_ok(),
                };
                if !accepted {
                    continue;
                }
                if let Err(error) = document.encode() {
                    gaps.push(format!(
                        "{name} page {page_index} [{operation} page] -> {error}"
                    ));
                }
            }
        }
    }

    assert!(
        gaps.is_empty(),
        "{} edits were accepted and then refused by the save:\n  {}",
        gaps.len(),
        gaps.join("\n  ")
    );
}

/// The box a person drags says where new text goes, not how wide its letters
/// are.
///
/// Every run is drawn with a horizontal scale that makes its glyphs fill its
/// own box (`edit::fit_text_scale`). For text read from a document that is
/// exact: the box came from the producer's own glyph positions. For text just
/// typed, the box is whatever rectangle was dragged, so a short phrase in a
/// wide box was smeared across it, and then snapped back to its own shape the
/// first time it was moved, because a move re-measures. The user's words:
/// "instead of making a nonsense text in the first place, make a good and big
/// or small sized text depending on the box size and stick with it".
#[test]
fn added_text_takes_its_own_width_rather_than_the_box_it_was_drawn_in() {
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");

    // A short phrase in a box eight times wider than it needs.
    let outcome = document
        .add_pdf_canvas_text(
            0,
            PdfCanvasBounds {
                left: 60.0,
                top: 120.0,
                width: 400.0,
                height: 60.0,
            },
            "Demo Test".to_string(),
            None,
            12.0,
            0.0,
            None,
        )
        .expect("add text");
    let element = outcome.element.expect("the outcome names what it added");

    // Helvetica draws "Demo Test" at 12pt in a little under 60 points. The
    // test is not the exact number: it is that the box is the text's own
    // width and nothing like the 400 it was drawn in.
    assert!(
        (20.0..120.0).contains(&element.bounds.width),
        "added text kept the drawn box's width: {:?}",
        element.bounds
    );
    assert!(
        element.bounds.width < 200.0,
        "the text is still being stretched across its box: {:?}",
        element.bounds
    );
    // One line tall, so the baseline sits under the top of the box that was
    // drawn rather than three quarters of the way down it.
    assert!(
        (element.bounds.height - 12.0).abs() < 0.001,
        "a line of 12pt text should be 12 points tall, got {}",
        element.bounds.height
    );
    assert_eq!(element.bounds.left, 60.0, "it moved sideways");
    assert_eq!(element.bounds.top, 120.0, "it moved down the page");

    // And it stays: the width the canvas recorded is the width the writer
    // measures against, so the scale it writes is 100% and a later move
    // changes nothing about the letters.
    let bytes = document.encode().expect("save");
    let canvas = PdfCanvas::from_bytes(&bytes).expect("reopen");
    let saved = canvas.pages()[0]
        .elements
        .iter()
        .find(|element| element.text.as_deref() == Some("Demo Test"))
        .expect("the text is on the reopened page");
    assert!(
        (saved.bounds.width - element.bounds.width).abs() < 2.0,
        "reopening changed the text's width: {} then {}",
        element.bounds.width,
        saved.bounds.width
    );
}

/// Text too long for the room left on the page is made smaller, not run off
/// the edge: a box dragged near the right margin must not produce a line
/// nobody can read.
#[test]
fn added_text_shrinks_rather_than_running_off_the_page() {
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    let page_width = PdfCanvas::from_bytes(&fixture("titan-sample.pdf"))
        .expect("read")
        .pages()[0]
        .width;

    let outcome = document
        .add_pdf_canvas_text(
            0,
            PdfCanvasBounds {
                left: page_width - 80.0,
                top: 200.0,
                width: 60.0,
                height: 20.0,
            },
            "A sentence with rather a lot of words in it".to_string(),
            None,
            24.0,
            0.0,
            None,
        )
        .expect("add text");
    let element = outcome.element.expect("the outcome names what it added");
    assert!(
        element.bounds.left + element.bounds.width <= page_width + 0.5,
        "the text runs off the page: {:?} on a page {page_width} wide",
        element.bounds
    );
    assert!(
        element.font_size.is_some_and(|size| size < 24.0),
        "it should have been made smaller to fit, got {:?}",
        element.font_size
    );
}
