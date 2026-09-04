//! Detecting a PDF's signatures — without verifying any of them.
//!
//! `AGENTS.md` §5 records why Titan neither verifies nor creates cryptographic
//! signatures, and that decision stands. What it also recorded was a real gap
//! it left: because nothing detected a signature at all, Titan could not warn
//! that saving would make a viewer report the document as changed since it was
//! signed. Detecting one needs no cryptography, and the warning is most of the
//! value.
//!
//! The fixtures here are built in this file rather than by `make_fixtures.py`
//! because each is one deliberately-shaped dictionary and the shape *is* the
//! test. None carries a real signature: there is nothing to verify and nothing
//! here claims to.

use one_pdf::codec::pdf::security::pdf_signature_info;

/// A one-page PDF whose `/AcroForm` holds `fields`, with `extra` appended as
/// further objects. Object numbers 1-4 are the catalogue, pages, page and
/// content; callers number their own from 5.
fn pdf_with_objects(acroform: &str, extra: &[(usize, String)]) -> Vec<u8> {
    let highest = extra.iter().map(|(number, _)| *number).max().unwrap_or(4);
    let mut out = b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets = vec![0usize; highest + 1];
    let add = |out: &mut Vec<u8>, number: usize, body: &str, offsets: &mut Vec<usize>| {
        offsets[number] = out.len();
        out.extend_from_slice(format!("{number} 0 obj\n{body}\nendobj\n").as_bytes());
    };
    add(
        &mut out,
        1,
        &format!("<< /Type /Catalog /Pages 2 0 R {acroform} >>"),
        &mut offsets,
    );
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
    for (number, body) in extra {
        add(&mut out, *number, body, &mut offsets);
    }

    let start = out.len();
    let size = highest + 1;
    out.extend_from_slice(format!("xref\n0 {size}\n0000000000 65535 f \n").as_bytes());
    for offset in offsets.iter().skip(1) {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n").as_bytes(),
    );
    out
}

#[test]
fn a_document_with_no_signature_says_so_and_warns_about_nothing() {
    let bytes = pdf_with_objects("", &[]);
    let info = pdf_signature_info(&bytes, "").expect("read");
    assert_eq!(info.count, 0);
    assert!(!info.certified);
    assert!(!info.unsigned_fields);
    assert!(
        !info.save_will_report_a_change(),
        "an unsigned document must not warn — a warning nobody needs is one \
         nobody reads when it matters"
    );
}

#[test]
fn an_approval_signature_is_detected_and_makes_a_save_worth_warning_about() {
    // A signature dictionary is recognisable by the two keys only it carries:
    // the byte range it covers and the signature over them.
    let bytes = pdf_with_objects(
        "/AcroForm << /Fields [5 0 R] >>",
        &[
            (
                5,
                "<< /FT /Sig /T (Signature1) /V 6 0 R /Type /Annot /Subtype /Widget \
                 /Rect [100 100 300 150] >>"
                    .to_string(),
            ),
            (
                6,
                "<< /Type /Sig /Filter /Adobe.PPKLite /SubFilter /adbe.pkcs7.detached \
                 /ByteRange [0 840 960 240] /Contents <00> >>"
                    .to_string(),
            ),
        ],
    );
    let info = pdf_signature_info(&bytes, "").expect("read");
    assert_eq!(info.count, 1);
    assert!(!info.certified, "an approval signature does not certify");
    assert!(
        !info.unsigned_fields,
        "the field is filled, so it is not waiting for a signature"
    );
    assert!(info.save_will_report_a_change());
}

#[test]
fn a_signature_without_a_type_key_is_still_a_signature() {
    // `/Type /Sig` is optional. A reader that insisted on it would miss real
    // files and warn about nothing on exactly the documents that need it.
    let bytes = pdf_with_objects(
        "",
        &[(
            5,
            "<< /Filter /Adobe.PPKLite /ByteRange [0 100 200 300] /Contents <00> >>".to_string(),
        )],
    );
    assert_eq!(pdf_signature_info(&bytes, "").expect("read").count, 1);
}

#[test]
fn a_certifying_signature_is_told_apart_from_an_approval_one() {
    // A `/DocMDP` transform is what makes a signature certify the document —
    // it declares which later changes are permitted at all, so a UI has more
    // to say about it than "this was signed".
    let bytes = pdf_with_objects(
        "/AcroForm << /Fields [5 0 R] >>",
        &[
            (5, "<< /FT /Sig /T (Certification) /V 6 0 R >>".to_string()),
            (
                6,
                "<< /Type /Sig /ByteRange [0 100 200 300] /Contents <00> /Reference [7 0 R] >>"
                    .to_string(),
            ),
            (
                7,
                "<< /Type /SigRef /TransformMethod /DocMDP \
                 /TransformParams << /Type /TransformParams /P 2 /V /1.2 >> >>"
                    .to_string(),
            ),
        ],
    );
    let info = pdf_signature_info(&bytes, "").expect("read");
    assert_eq!(info.count, 1);
    assert!(info.certified);
}

#[test]
fn an_empty_signature_field_is_a_document_asking_to_be_signed() {
    // Not the same as a signed document, and the opposite advice: there is
    // nothing to invalidate, and filling it in is something Titan cannot do.
    let bytes = pdf_with_objects(
        "/AcroForm << /Fields [5 0 R] >>",
        &[(
            5,
            "<< /FT /Sig /T (SignHere) /Type /Annot /Subtype /Widget /Rect [0 0 10 10] >>"
                .to_string(),
        )],
    );
    let info = pdf_signature_info(&bytes, "").expect("read");
    assert_eq!(info.count, 0, "an empty field is not a signature");
    assert!(info.unsigned_fields);
    assert!(
        !info.save_will_report_a_change(),
        "there is nothing signed to report a change against"
    );
}

#[test]
fn several_signatures_are_all_counted() {
    // A countersigned contract. Each signature covers its own revision, so a
    // save is worth warning about once, not once per signature — but the count
    // is what tells a UI it is looking at a countersigned document.
    let bytes = pdf_with_objects(
        "",
        &[
            (
                5,
                "<< /Type /Sig /ByteRange [0 100 200 300] /Contents <00> >>".to_string(),
            ),
            (
                6,
                "<< /Type /Sig /ByteRange [0 400 500 600] /Contents <00> >>".to_string(),
            ),
        ],
    );
    assert_eq!(pdf_signature_info(&bytes, "").expect("read").count, 2);
}
