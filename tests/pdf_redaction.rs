//! Destructive redaction: remove the selected drawing objects before covering
//! their former positions.

use one_pdf::codec::pdf::canvas::{PdfCanvas, PdfCanvasBounds, PdfCanvasElementKind};
use one_pdf::codec::pdf::document::PdfDocument;
use one_pdf::codec::pdf::page::{page_content, pages};
use one_pdf::codec::pdf::raster::render_page_with_password;
use one_pdf::codec::pdf::redact::{
    redact_pdf, redact_pdf_with_password, PdfRedactionOptions, PdfRedactionRegion,
};
use one_pdf::codec::FormatId;
use one_pdf::core::document::Document;

fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|error| panic!("missing fixture {path}: {error}"))
}

fn region(page_index: u32, bounds: PdfCanvasBounds) -> PdfRedactionRegion {
    PdfRedactionRegion {
        page_index,
        left: bounds.left,
        top: bounds.top,
        width: bounds.width,
        height: bounds.height,
    }
}

fn black_at(bytes: &[u8], password: &str, page: u32, bounds: PdfCanvasBounds) {
    let rendered = render_page_with_password(bytes, password, page, 1.0).expect("render redaction");
    let x = (bounds.left + bounds.width / 2.0)
        .floor()
        .clamp(0.0, rendered.width.saturating_sub(1) as f64) as usize;
    let y = (bounds.top + bounds.height / 2.0)
        .floor()
        .clamp(0.0, rendered.height.saturating_sub(1) as f64) as usize;
    let pixel = &rendered.pixels[(y * rendered.width as usize + x) * 4..][..4];
    assert!(
        pixel[0] < 10 && pixel[1] < 10 && pixel[2] < 10 && pixel[3] == 255,
        "replacement is not opaque black at ({x}, {y}): {pixel:?}"
    );
}

#[test]
fn text_is_removed_from_the_current_program_before_the_cover_is_drawn() {
    let source = fixture("titan-sample.pdf");
    let canvas = PdfCanvas::from_bytes(&source).expect("canvas");
    let title = canvas.pages()[0]
        .elements
        .iter()
        .find(|element| element.text.as_deref() == Some("Titan reads PDFs"))
        .expect("title");

    let result = redact_pdf(
        &source,
        &[region(0, title.bounds)],
        PdfRedactionOptions::default(),
    )
    .expect("redact title");
    assert!(
        result.bytes.starts_with(&source),
        "redaction is append-only"
    );
    assert_eq!(result.report.pages_redacted, 1);
    assert_eq!(result.report.regions_applied, 1);
    assert_eq!(result.report.content_objects_removed, 1);
    assert!(result.report.source_revision_retained);

    let reopened = Document::open(&result.bytes, FormatId::Pdf).expect("reopen");
    assert!(!reopened.text().contains("Titan reads PDFs"));
    assert!(reopened.text().contains("Words without spaces"));
    let document = PdfDocument::parse(&result.bytes).expect("parse latest revision");
    let latest = page_content(&document, &pages(&document)[0]);
    assert!(
        !latest
            .windows(b"Titan reads PDFs".len())
            .any(|window| window == b"Titan reads PDFs"),
        "the replacement page program still carries the redacted literal"
    );
    black_at(&result.bytes, "", 0, title.bounds);
}

#[test]
fn rotated_unicode_text_uses_display_coordinates_and_is_removed() {
    let source = fixture("titan-sample.pdf");
    let canvas = PdfCanvas::from_bytes(&source).expect("canvas");
    let page = &canvas.pages()[1];
    assert_eq!(page.rotate, 90);
    let unicode = page
        .elements
        .iter()
        .find(|element| {
            element
                .text
                .as_deref()
                .is_some_and(|text| text.contains('\u{201c}') || text.contains('\u{2022}'))
        })
        .expect("curly quote/bullet text");
    let old_text = unicode.text.clone().expect("text");

    let result = redact_pdf(
        &source,
        &[region(1, unicode.bounds)],
        PdfRedactionOptions::default(),
    )
    .expect("redact rotated Unicode text");
    let reopened = PdfCanvas::from_bytes(&result.bytes).expect("reopen canvas");
    assert_eq!(reopened.pages()[1].rotate, 90);
    assert!(!reopened.pages()[1].text().contains(&old_text));
    black_at(&result.bytes, "", 1, unicode.bounds);
}

#[test]
fn a_complete_scanned_image_and_vector_path_can_be_redacted() {
    let source = fixture("titan-sample.pdf");
    let canvas = PdfCanvas::from_bytes(&source).expect("canvas");
    let scan = canvas.pages()[2]
        .elements
        .iter()
        .find(|element| element.kind == PdfCanvasElementKind::Image)
        .expect("scan image");
    let result = redact_pdf(
        &source,
        &[region(2, scan.bounds)],
        PdfRedactionOptions::default(),
    )
    .expect("redact scan");
    assert!(result.report.content_objects_removed >= 1);
    black_at(&result.bytes, "", 2, scan.bounds);

    let vector_source = single_page_pdf(b"10 10 50 40 re f\n", "", false);
    let vector_canvas = PdfCanvas::from_bytes(&vector_source).expect("vector canvas");
    let path = vector_canvas.pages()[0]
        .elements
        .iter()
        .find(|element| element.kind == PdfCanvasElementKind::VectorPath)
        .expect("vector path");
    let vector = redact_pdf(
        &vector_source,
        &[region(0, path.bounds)],
        PdfRedactionOptions::default(),
    )
    .expect("redact vector");
    assert_eq!(vector.report.content_objects_removed, 1);
    black_at(&vector.bytes, "", 0, path.bounds);
}

#[test]
fn protected_output_stays_protected_and_opens_for_an_outside_renderer() {
    let source = fixture("titan-encrypted-userpw.pdf");
    let canvas =
        PdfCanvas::from_bytes_with_password(&source, "opensesame").expect("protected canvas");
    let text = canvas.pages()[0]
        .elements
        .iter()
        .find(|element| element.kind == PdfCanvasElementKind::Text)
        .expect("protected text");
    let old_text = text.text.clone().unwrap_or_default();
    let result = redact_pdf_with_password(
        &source,
        "opensesame",
        &[region(0, text.bounds)],
        PdfRedactionOptions::default(),
    )
    .expect("redact protected PDF");
    assert!(result.bytes.starts_with(&source));
    assert!(
        PdfDocument::parse(&result.bytes).is_err(),
        "password was removed"
    );
    let reopened = PdfCanvas::from_bytes_with_password(&result.bytes, "opensesame")
        .expect("reopen protected output");
    assert!(!reopened.pages()[0].text().contains(&old_text));
    black_at(&result.bytes, "opensesame", 0, text.bounds);
}

#[test]
fn a_page_framed_by_a_clip_is_redacted_as_any_other() {
    // Word processors clip every page to its own box (`re W n`). A clip that
    // only clips is no object and nothing removes it; what is inside the
    // region goes, and the cover is drawn beyond the clip's reach.
    let framed = single_page_pdf(
        b"q 0 0 200 200 re W n BT /F1 12 Tf 20 100 Td (secret) Tj ET 120 20 40 30 re f Q\n",
        "secret",
        false,
    );
    let canvas = PdfCanvas::from_bytes(&framed).expect("canvas");
    let secret = canvas.pages()[0]
        .elements
        .iter()
        .find(|element| element.text.as_deref() == Some("secret"))
        .expect("the word");
    let result = redact_pdf(&framed, &[region(0, secret.bounds)], PdfRedactionOptions::default())
        .expect("a clip that only clips does not block redaction");
    assert_eq!(result.report.content_objects_removed, 1, "only the word");
    black_at(&result.bytes, "", 0, secret.bounds);
    let after = PdfCanvas::from_bytes(&result.bytes).expect("reopen");
    assert!(
        after.pages()[0].elements.iter().all(|element| element.text.as_deref() != Some("secret")),
        "the word is gone from the file, not only covered"
    );
    assert!(
        after.pages()[0].elements.iter().any(|element| element.kind == PdfCanvasElementKind::VectorPath),
        "the box outside the region is untouched"
    );
}

/// Redact the digits of "Call 0803 555 0199 today" drawn by `content`, and
/// check they are gone from the file while the words either side stay put.
fn number_in_a_line_is_cut_out(content: &[u8]) {
    let source = single_page_pdf(content, "", false);
    let canvas = PdfCanvas::from_bytes(&source).expect("canvas");
    let line = canvas.pages()[0]
        .elements
        .iter()
        .filter(|element| element.kind == PdfCanvasElementKind::Text)
        .fold(None::<PdfCanvasBounds>, |acc, element| {
            Some(match acc {
                None => element.bounds,
                Some(bounds) => {
                    let left = bounds.left.min(element.bounds.left);
                    let right = bounds.right().max(element.bounds.right());
                    PdfCanvasBounds { left, width: right - left, ..bounds }
                }
            })
        })
        .expect("the line");
    // Helvetica at 12 pt from x 20: "Call " is 24 pt wide and the number
    // 80.064 pt, so it runs from 44 to 124.064. The box sits just inside it.
    let number = PdfCanvasBounds {
        left: 45.0,
        width: 78.0,
        ..line
    };
    let result = redact_pdf(&source, &[region(0, number)], PdfRedactionOptions::default())
        .expect("a box over part of a line is redacted");
    assert!(result.bytes.starts_with(&source), "redaction is append-only");

    let after = PdfCanvas::from_bytes(&result.bytes).expect("reopen");
    let text = after.pages()[0].text();
    for digits in ["0803", "555", "0199"] {
        assert!(!text.contains(digits), "{digits} survived: {text:?}");
    }
    assert!(text.contains("Call") && text.contains("today"), "the words either side were lost: {text:?}");
    let document = PdfDocument::parse(&result.bytes).expect("parse latest revision");
    let latest = page_content(&document, &pages(&document)[0]);
    assert!(
        !latest.windows(4).any(|window| window == b"0803" || window == b"0199"),
        "the digits are still in the page's program: {}",
        String::from_utf8_lossy(&latest)
    );

    let left_of = |needle: &str| {
        after.pages()[0]
            .elements
            .iter()
            .find(|element| element.text.as_deref().is_some_and(|text| text.contains(needle)))
            .map(|element| element.bounds.left)
            .unwrap_or_else(|| panic!("no run holds {needle:?}"))
    };
    assert!((left_of("Call") - 20.0).abs() < 0.01, "Call moved to {}", left_of("Call"));
    let runs: Vec<(String, f64, f64)> = canvas.pages()[0]
        .elements
        .iter()
        .chain(after.pages()[0].elements.iter())
        .filter_map(|element| element.text.clone().map(|text| (text, element.bounds.left, element.bounds.right())))
        .collect();
    assert!((left_of("today") - 124.064).abs() < 0.01, "today moved to {}: {runs:?}", left_of("today"));
    black_at(&result.bytes, "", 0, number);
}

#[test]
fn a_box_over_part_of_a_line_takes_out_only_the_letters_under_it() {
    number_in_a_line_is_cut_out(b"BT /F1 12 Tf 20 100 Td (Call 0803 555 0199 today) Tj ET\n");
    // A kerned line: the number runs across two strings of one array.
    number_in_a_line_is_cut_out(b"BT /F1 12 Tf 20 100 Td [(Call 0803) 0 (555 0199 today)] TJ ET\n");
    // Moved to the next line and shown, with its spacing set by the operator.
    number_in_a_line_is_cut_out(b"BT /F1 12 Tf 14 TL 20 114 Td 0 0 (Call 0803 555 0199 today) \" ET\n");

    // A real file's title, half covered: the covered half goes.
    let source = fixture("titan-sample.pdf");
    let canvas = PdfCanvas::from_bytes(&source).expect("canvas");
    let title = canvas.pages()[0]
        .elements
        .iter()
        .find(|element| element.text.as_deref() == Some("Titan reads PDFs"))
        .expect("title");
    let half = PdfCanvasBounds {
        width: title.bounds.width / 2.0,
        ..title.bounds
    };
    let result = redact_pdf(&source, &[region(0, half)], PdfRedactionOptions::default())
        .expect("half a title is redacted");
    let reopened = PdfCanvas::from_bytes(&result.bytes).expect("reopen");
    let text = reopened.pages()[0].text();
    assert!(!text.contains("Titan"), "{text:?}");
    assert!(text.contains("PDFs"), "{text:?}");
    black_at(&result.bytes, "", 0, half);
}

#[test]
fn partial_shared_forms_painted_clips_and_piece_info_refuse_before_output() {
    let forms = fixture("titan-forms.pdf");
    let canvas = PdfCanvas::from_bytes(&forms).expect("forms canvas");
    let shared = canvas.pages()[3]
        .elements
        .iter()
        .find(|element| element.kind == PdfCanvasElementKind::Form)
        .expect("shared form invocation");
    let sliver = PdfCanvasBounds {
        width: shared.bounds.width / 2.0,
        ..shared.bounds
    };
    let error = redact_pdf(&forms, &[region(3, sliver)], PdfRedactionOptions::default())
        .expect_err("partial shared form refuses");
    assert!(error.to_string().contains("shared Form XObject"), "{error}");

    // A path that is painted *and* clips is an object whose removal would lift
    // its clip from everything drawn after it.
    let painted_clip = single_page_pdf(b"q 0 0 100 100 re W f 10 10 50 40 re f Q\n", "", false);
    let error = redact_pdf(
        &painted_clip,
        &[region(
            0,
            PdfCanvasBounds {
                left: 0.0,
                top: 0.0,
                width: 200.0,
                height: 200.0,
            },
        )],
        PdfRedactionOptions::default(),
    )
    .expect_err("a painted clipping path is not removed");
    assert!(error.to_string().contains("clipping path"), "{error}");

    let piece = fixture("titan-pieceinfo.pdf");
    let error = redact_pdf(
        &piece,
        &[region(
            0,
            PdfCanvasBounds {
                left: 0.0,
                top: 0.0,
                width: 10.0,
                height: 10.0,
            },
        )],
        PdfRedactionOptions::default(),
    )
    .expect_err("PieceInfo blocks the rewrite");
    assert!(error.to_string().contains("PieceInfo"), "{error}");
}

#[test]
fn a_signed_document_requires_explicit_post_signature_change_consent() {
    let source = single_page_pdf(b"BT /F1 12 Tf 20 100 Td (secret) Tj ET\n", "secret", true);
    let canvas = PdfCanvas::from_bytes(&source).expect("signed canvas");
    let text = canvas.pages()[0]
        .elements
        .iter()
        .find(|element| element.text.as_deref() == Some("secret"))
        .expect("secret");
    let error = redact_pdf(
        &source,
        &[region(0, text.bounds)],
        PdfRedactionOptions::default(),
    )
    .expect_err("signature policy requires consent");
    assert!(error.to_string().contains("signature"), "{error}");

    let confirmed = PdfRedactionOptions {
        allow_signed_document_change: true,
        ..Default::default()
    };
    let result =
        redact_pdf(&source, &[region(0, text.bounds)], confirmed).expect("confirmed redaction");
    assert_eq!(result.report.signatures_affected, 1);
    assert!(result.bytes.starts_with(&source));
}

#[test]
fn crop_box_coordinates_are_the_visible_page_coordinates() {
    let source = cropped_text_pdf();
    let canvas = PdfCanvas::from_bytes(&source).expect("cropped canvas");
    assert_eq!(
        (canvas.pages()[0].width, canvas.pages()[0].height),
        (200.0, 160.0)
    );
    let text = canvas.pages()[0]
        .elements
        .iter()
        .find(|element| element.text.as_deref() == Some("cropped secret"))
        .expect("cropped text");
    let result = redact_pdf(
        &source,
        &[region(0, text.bounds)],
        PdfRedactionOptions::default(),
    )
    .expect("redact cropped page");
    black_at(&result.bytes, "", 0, text.bounds);
    assert!(!Document::open(&result.bytes, FormatId::Pdf)
        .expect("reopen")
        .text()
        .contains("cropped secret"));
}

fn single_page_pdf(content: &[u8], _text: &str, signed: bool) -> Vec<u8> {
    let mut objects = vec![
        if signed {
            b"<< /Type /Catalog /Pages 2 0 R /Perms << /DocMDP 6 0 R >> >>".to_vec()
        } else {
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()
        },
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>".to_vec(),
        format!("<< /Length {} >>\nstream\n{}\nendstream", content.len(), String::from_utf8_lossy(content)).into_bytes(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
    ];
    if signed {
        objects.push(b"<< /Type /Sig /Filter /Adobe.PPKLite /SubFilter /adbe.pkcs7.detached /ByteRange [0 0 0 0] /Contents <00> >>".to_vec());
    }
    write_pdf(objects)
}

fn cropped_text_pdf() -> Vec<u8> {
    let content = b"BT /F1 12 Tf 70 100 Td (cropped secret) Tj ET\n";
    write_pdf(vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 200] /CropBox [50 20 250 180] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>".to_vec(),
        format!("<< /Length {} >>\nstream\n{}\nendstream", content.len(), String::from_utf8_lossy(content)).into_bytes(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
    ])
}

fn write_pdf(objects: Vec<Vec<u8>>) -> Vec<u8> {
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
