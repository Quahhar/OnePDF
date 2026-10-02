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
fn a_box_over_one_use_of_a_shared_form_cuts_only_that_use() {
    // Page 4 draws one form twice, side by side, and each use shows "Twice".
    let forms = fixture("titan-forms.pdf");
    let canvas = PdfCanvas::from_bytes(&forms).expect("forms canvas");
    let uses: Vec<PdfCanvasBounds> = canvas.pages()[3]
        .elements
        .iter()
        .filter(|element| element.text.as_deref() == Some("Twice"))
        .map(|element| element.bounds)
        .collect();
    assert_eq!(uses.len(), 2, "the fixture draws the shared form twice");
    let first = if uses[0].left < uses[1].left { uses[0] } else { uses[1] };
    let result = redact_pdf(&forms, &[region(3, first)], PdfRedactionOptions::default())
        .expect("a box over one use of a shared form is redacted");
    assert!(result.bytes.starts_with(&forms), "redaction is append-only");

    let after = PdfCanvas::from_bytes(&result.bytes).expect("reopen");
    let left: Vec<PdfCanvasBounds> = after.pages()[3]
        .elements
        .iter()
        .filter(|element| element.text.as_deref() == Some("Twice"))
        .map(|element| element.bounds)
        .collect();
    assert_eq!(left.len(), 1, "only the covered use loses its word: {left:?}");
    assert!(left[0].left > first.right(), "the other use keeps its word: {left:?}");
    for page in [0usize, 1, 2] {
        assert_eq!(
            after.pages()[page].text(),
            canvas.pages()[page].text(),
            "page {} is unchanged",
            page + 1
        );
    }
    black_at(&result.bytes, "", 3, first);
}

#[test]
fn painted_clips_and_piece_info_refuse_before_output() {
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
fn usage_rights_are_not_a_signature_on_the_content() {
    // How the IRS signs its fillable forms so old Readers can save them.
    let mut source = single_page_pdf(b"BT /F1 12 Tf 20 100 Td (secret) Tj ET\n", "secret", false);
    let rights = b"6 0 obj\n<< /Type /Sig /Filter /Adobe.PPKLite /SubFilter /adbe.pkcs7.detached /Reference [<< /Type /SigRef /TransformMethod /UR3 /TransformParams << /Type /TransformParams /V /2.2 /Form [/FillIn] >> >>] /ByteRange [0 0 0 0] /Contents <00> >>\nendobj\n";
    let prev = String::from_utf8_lossy(&source)
        .rsplit("startxref\n")
        .next()
        .and_then(|tail| tail.lines().next())
        .and_then(|line| line.trim().parse::<usize>().ok())
        .expect("startxref");
    let offset = source.len();
    source.extend_from_slice(rights);
    let xref = source.len();
    source.extend_from_slice(
        format!("xref\n6 1\n{offset:010} 00000 n \ntrailer\n<< /Size 7 /Root 1 0 R /Prev {prev} >>\nstartxref\n{xref}\n%%EOF\n").as_bytes(),
    );
    let canvas = PdfCanvas::from_bytes(&source).expect("rights-enabled canvas");
    let text = canvas.pages()[0]
        .elements
        .iter()
        .find(|element| element.text.as_deref() == Some("secret"))
        .expect("secret");
    let result = redact_pdf(&source, &[region(0, text.bounds)], PdfRedactionOptions::default())
        .expect("usage rights need no consent");
    assert_eq!(result.report.signatures_affected, 0);
    assert!(!page_text(&result.bytes).contains("secret"));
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

/// "Call 0803 555 0199 today" in Helvetica 12 from (20, 100): the number
/// runs from x 44 to 124.064 and "today" starts at 127.4.
const CALL_LINE: &[u8] = b"BT /F1 12 Tf 20 100 Td (Call 0803 555 0199 today) Tj ET\n";

/// The box over the number of [`CALL_LINE`], in display space.
fn call_number_box() -> PdfCanvasBounds {
    PdfCanvasBounds { left: 45.0, top: 90.0, width: 78.0, height: 14.0 }
}

fn assert_number_cut(bytes: &[u8]) {
    let text = page_text(bytes);
    for digits in ["0803", "555", "0199"] {
        assert!(!text.contains(digits), "{digits} survived: {text:?}");
    }
    assert!(text.contains("Call") && text.contains("today"), "the words either side were lost: {text:?}");
}

#[test]
fn a_background_behind_the_line_gets_a_hole_and_stays_everywhere_else() {
    // A browser-printed mail: the page's background is one rectangle behind
    // every line, so a box over a few words covers part of it.
    let mut content = b"0.8 g 0 0 200 200 re f 0 g\n".to_vec();
    content.extend_from_slice(CALL_LINE);
    let source = single_page_pdf(&content, "", false);
    let result = redact_pdf(&source, &[region(0, call_number_box())], PdfRedactionOptions::default())
        .expect("a box over a line on a background is redacted");
    assert_number_cut(&result.bytes);
    black_at(&result.bytes, "", 0, call_number_box());

    let cut = before_cover(&result.bytes);
    assert!(pixel(&cut, 0, 84.0, 97.0)[0] > 250, "no hole in the background under the box");
    for (x, y) in [(10.0, 10.0), (40.0, 97.0), (150.0, 150.0), (84.0, 120.0)] {
        let gray = pixel(&result.bytes, 0, x, y)[0];
        assert!((200..=208).contains(&gray), "the background at ({x}, {y}) is {gray}");
    }
}

/// A page that is one 20 × 20 picture of mid-gray, drawn over all of it.
fn scan_pdf(image: Vec<u8>) -> Vec<u8> {
    write_pdf(vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Resources << /XObject << /Im1 5 0 R >> >> /Contents 4 0 R >>".to_vec(),
        stream_object("", b"q 200 0 0 200 0 0 cm /Im1 Do Q"),
        image,
    ])
}

fn a_scan_loses_the_pixels_under_the_box(source: Vec<u8>) {
    let scan = PdfCanvasBounds { left: 50.0, top: 50.0, width: 100.0, height: 40.0 };
    let result = redact_pdf(&source, &[region(0, scan)], PdfRedactionOptions::default())
        .expect("a box over part of a scan is redacted");
    assert!(result.bytes.starts_with(&source));
    black_at(&result.bytes, "", 0, scan);
    // Before the cover is drawn, the picture itself is black under the box.
    let cut = before_cover(&result.bytes);
    assert!(pixel(&cut, 0, 100.0, 70.0)[0] < 16, "the picture still shows under the box");
    for (x, y) in [(20.0, 20.0), (100.0, 120.0), (40.0, 70.0), (160.0, 70.0)] {
        let before = pixel(&source, 0, x, y)[0];
        let after = pixel(&cut, 0, x, y)[0];
        assert!(before.abs_diff(after) <= 6, "the picture changed outside the box at ({x}, {y}): {before} -> {after}");
    }
}

#[test]
fn a_scan_under_the_box_loses_those_pixels_and_keeps_the_rest() {
    let gray = vec![128u8; 20 * 20];
    a_scan_loses_the_pixels_under_the_box(scan_pdf(stream_object(
        "/Type /XObject /Subtype /Image /Width 20 /Height 20 /ColorSpace /DeviceGray /BitsPerComponent 8",
        &gray,
    )));

    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90)
        .encode(&gray, 20, 20, image::ExtendedColorType::L8)
        .expect("encode a JPEG");
    a_scan_loses_the_pixels_under_the_box(scan_pdf(stream_object(
        "/Type /XObject /Subtype /Image /Width 20 /Height 20 /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /DCTDecode",
        &jpeg,
    )));
}

#[test]
fn a_form_nested_in_a_shared_form_is_cut_for_the_covered_use_only() {
    // A design tool's page: one form drawn twice, and inside it another form
    // with a panel and a line of its own.
    let outer = stream_object(
        "/Type /XObject /Subtype /Form /BBox [0 0 90 60] /Resources << /Font << /F1 5 0 R >> /XObject << /Fm2 7 0 R >> >>",
        b"BT /F1 10 Tf 5 40 Td (secret 12345) Tj ET /Fm2 Do",
    );
    let inner = stream_object(
        "/Type /XObject /Subtype /Form /BBox [0 0 90 30] /Resources << /Font << /F1 5 0 R >> >>",
        b"0.8 g 0 0 90 30 re f 0 g BT /F1 10 Tf 5 10 Td (inner 678) Tj ET",
    );
    let content = b"q 1 0 0 1 10 100 cm /Fm1 Do Q q 1 0 0 1 105 100 cm /Fm1 Do Q";
    let source = write_pdf(vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Resources << /Font << /F1 5 0 R >> /XObject << /Fm1 6 0 R >> >> /Contents 4 0 R >>".to_vec(),
        stream_object("", content),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
        outer,
        inner,
    ]);
    // Over "t 12345" of the first use's line and "678" of its panel.
    let covered = PdfCanvasBounds { left: 40.0, top: 45.0, width: 40.0, height: 50.0 };
    let result = redact_pdf(&source, &[region(0, covered)], PdfRedactionOptions::default())
        .expect("a box over part of a nested shared form is redacted");
    let text = page_text(&result.bytes);
    assert_eq!(text.matches("secret 12345").count(), 1, "{text:?}");
    assert_eq!(text.matches("inner 678").count(), 1, "{text:?}");
    assert_eq!(text.matches("secre").count(), 2, "{text:?}");
    assert_eq!(text.matches("inner").count(), 2, "{text:?}");
    assert_eq!(text.matches("12345").count(), 1, "{text:?}");

    let cut = before_cover(&result.bytes);
    // The panels run from y 70 to 100; their lines of text sit below y 82.
    assert!(pixel(&cut, 0, 60.0, 75.0)[0] > 250, "the covered use's panel has no hole");
    assert!((200..=208).contains(&pixel(&cut, 0, 30.0, 75.0)[0]), "the covered use's panel lost more than the box");
    assert!((200..=208).contains(&pixel(&cut, 0, 155.0, 75.0)[0]), "the other use's panel changed");
}

#[test]
fn a_dashed_rule_through_the_box_keeps_its_dashes_outside() {
    let source = single_page_pdf(b"0 g 2 w [6 4] 0 d 20 100 m 180 100 l S\n", "", false);
    let covered = PdfCanvasBounds { left: 80.0, top: 95.0, width: 40.0, height: 10.0 };
    let result = redact_pdf(&source, &[region(0, covered)], PdfRedactionOptions::default())
        .expect("a box over part of a dashed rule is redacted");
    let cut = before_cover(&result.bytes);
    let before = render_page_with_password(&source, "", 0, 1.0).expect("render source");
    let after = render_page_with_password(&cut, "", 0, 1.0).expect("render cut");
    let dark = |rendered: &one_pdf::codec::pdf::raster::RenderedPage, x: usize| {
        rendered.pixels[(100 * rendered.width as usize + x) * 4] < 128
    };
    for x in (20..78).chain(122..180) {
        assert_eq!(dark(&before, x), dark(&after, x), "the dashes moved at x {x}");
    }
    assert!((82..118).all(|x| !dark(&after, x)), "the rule still runs under the box");
}

#[test]
fn a_letter_kerned_into_the_box_stays() {
    let source = single_page_pdf(CALL_LINE, "", false);
    // The box reaches 0.05 pt into the "t" of "today".
    let covered = PdfCanvasBounds { left: 44.0, top: 90.0, width: 83.45, height: 14.0 };
    let result = redact_pdf(&source, &[region(0, covered)], PdfRedactionOptions::default())
        .expect("redact the number");
    assert_number_cut(&result.bytes);
    let text = page_text(&result.bytes);
    assert!(text.contains("today"), "{text:?}");
}

#[test]
fn a_scan_s_hidden_words_are_cut_with_it() {
    // A phone scan: the page is a picture, and the recognised words are
    // invisible text laid over it.
    let gray = vec![200u8; 20 * 20];
    let source = write_pdf(vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Resources << /Font << /F1 5 0 R >> /XObject << /Im1 6 0 R >> >> /Contents 4 0 R >>".to_vec(),
        stream_object("", b"q 200 0 0 200 0 0 cm /Im1 Do Q BT 3 Tr /F1 12 Tf 20 100 Td (Call 0803 555 0199 today) Tj ET"),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
        stream_object(
            "/Type /XObject /Subtype /Image /Width 20 /Height 20 /ColorSpace /DeviceGray /BitsPerComponent 8",
            &gray,
        ),
    ]);
    let result = redact_pdf(&source, &[region(0, call_number_box())], PdfRedactionOptions::default())
        .expect("a box over part of a scan's recognised line is redacted");
    assert_number_cut(&result.bytes);
    black_at(&result.bytes, "", 0, call_number_box());
}

/// The file as it stood before the cover was drawn: everything cut and
/// removed, but nothing over it yet. The cover is the picture the canvas adds,
/// named `TitanImage…`; a revision after it only tidies the resources.
fn before_cover(bytes: &[u8]) -> Vec<u8> {
    let ends: Vec<usize> = bytes
        .windows(5)
        .enumerate()
        .filter(|(_, window)| *window == b"%%EOF")
        .map(|(at, _)| at + 5)
        .collect();
    for end in ends.iter().rev() {
        let mut earlier = bytes[..*end].to_vec();
        earlier.push(b'\n');
        let document = PdfDocument::parse(&earlier).expect("an earlier revision");
        let covered = pages(&document).iter().any(|page| {
            document
                .resolve_in(&page.resources, "XObject")
                .and_then(|xobjects| xobjects.as_dict())
                .is_some_and(|xobjects| xobjects.iter().any(|(name, _)| name.starts_with("TitanImage")))
        });
        if !covered {
            return earlier;
        }
    }
    panic!("the redaction drew no cover");
}

fn pixel(bytes: &[u8], page: u32, x: f64, y: f64) -> [u8; 4] {
    let rendered = render_page_with_password(bytes, "", page, 1.0).expect("render");
    let at = (y as usize * rendered.width as usize + x as usize) * 4;
    rendered.pixels[at..at + 4].try_into().expect("a pixel")
}

fn page_text(bytes: &[u8]) -> String {
    PdfCanvas::from_bytes(bytes).expect("reopen").pages()[0].text().to_string()
}

fn stream_object(dict: &str, data: &[u8]) -> Vec<u8> {
    let mut out = format!("<< {dict} /Length {} >>\nstream\n", data.len()).into_bytes();
    out.extend_from_slice(data);
    out.extend_from_slice(b"\nendstream");
    out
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
