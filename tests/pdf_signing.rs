//! Signing a PDF, and checking a signature.
//!
//! # What these tests are actually for
//!
//! A signature is the one feature where a test that only reads back the
//! writer's own model proves nothing at all. The model will always agree with
//! itself. What has to hold is arithmetic over the *bytes*:
//!
//! * the original file is still there, byte for byte, at the front;
//! * `/ByteRange` describes exactly the file minus the `/Contents` hex string;
//! * the digest over those ranges is the digest inside the signature;
//! * changing any covered byte afterwards is detected.
//!
//! So these tests go to the bytes. `verify_pdf_signatures` is the reader, and
//! it shares no code path with the writer beyond the CMS types themselves: it
//! re-parses the finished file from scratch, re-derives the ranges from what
//! the file says, and re-computes the digest.

use one_pdf::codec::pdf::forms::PdfForms;
use one_pdf::codec::pdf::identity::{SigningIdentity, SubjectIdentity};
use one_pdf::codec::pdf::raster::{render_page, RenderedPage};
use one_pdf::codec::pdf::sign::{
    sign_pdf, verify_pdf_signatures, CertificationLevel, SignatureAppearance, SignatureOptions,
};

fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|error| panic!("missing fixture {path}: {error}"))
}

/// 2026-09-18T00:00:00Z, so a certificate's validity and a signing time are
/// facts rather than whatever the clock says while the suite runs.
const NOW: u64 = 1_789_689_600;

fn subject() -> SubjectIdentity {
    SubjectIdentity {
        common_name: "Ayokunle Alayande".to_string(),
        organization: Some("Quahhar".to_string()),
        organizational_unit: None,
        country: Some("NG".to_string()),
        email: Some("x@quahhar.com".to_string()),
    }
}

/// One identity for the whole binary.
///
/// Generating an RSA key takes tens of seconds in a debug build and none of
/// these tests is about key generation: `identity.rs` covers that. 2048 bits
/// because this is a test key that exists for a few milliseconds.
fn identity() -> SigningIdentity {
    use std::sync::OnceLock;
    static PKCS12: OnceLock<Vec<u8>> = OnceLock::new();
    let file = PKCS12.get_or_init(|| {
        SigningIdentity::self_signed_rsa(&subject(), 2048, 3650, NOW)
            .expect("certify")
            .to_pkcs12("test")
            .expect("write")
    });
    SigningIdentity::from_pkcs12(file, "test").expect("read")
}

fn options() -> SignatureOptions {
    SignatureOptions {
        reason: Some("I approve this document".to_string()),
        location: Some("Lagos".to_string()),
        signing_time: Some(NOW),
        ..Default::default()
    }
}

/// Where the `/Contents` hex string sits, read out of the finished file the
/// way an independent reader would: find the signature dictionary, then its
/// `/Contents`.
fn contents_span(bytes: &[u8]) -> (usize, usize) {
    // Every page dictionary in every PDF has a `/Contents` of its own, so the
    // first one in the file is not the signature's. The signature dictionary
    // is the last object the signer appends, so its `/Contents` is the last.
    let at = rfind(bytes, b"/Contents").expect("a signature was written");
    let open = at
        + bytes[at..]
            .iter()
            .position(|byte| *byte == b'<')
            .expect("<");
    let close = open
        + bytes[open..]
            .iter()
            .position(|byte| *byte == b'>')
            .expect(">");
    (open, close + 1)
}

fn rfind(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .rposition(|window| window == needle)
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

// ---------------------------------------------------------------------------

#[test]
fn signing_leaves_the_original_file_untouched_at_the_front() {
    // The whole scheme rests on this: a signature covers the bytes that were
    // there, so those bytes cannot move. An incremental update is the only way
    // to add anything and still be able to say that.
    let original = fixture("titan-sample.pdf");
    let signed = sign_pdf(&original, "", &identity(), &options()).expect("sign");

    assert!(signed.len() > original.len(), "something was appended");
    assert_eq!(
        &signed[..original.len()],
        &original[..],
        "the original bytes were rewritten, which would break the signature"
    );
}

#[test]
fn a_signed_document_verifies_against_its_own_bytes() {
    let original = fixture("titan-sample.pdf");
    let signed = sign_pdf(&original, "", &identity(), &options()).expect("sign");

    let signatures = verify_pdf_signatures(&signed, "").expect("verify");
    assert_eq!(signatures.len(), 1, "one signature");
    let signature = &signatures[0];
    assert_eq!(signature.problem, None, "{:?}", signature.problem);
    assert!(
        signature.digest_matches,
        "the bytes are the bytes that were signed"
    );
    assert!(
        signature.signature_valid,
        "the signature matches its certificate"
    );
    assert!(
        signature.covers_whole_document,
        "nothing was appended after it"
    );
    assert_eq!(signature.reason.as_deref(), Some("I approve this document"));
    assert_eq!(signature.location.as_deref(), Some("Lagos"));
    assert_eq!(signature.field_name.as_deref(), Some("Signature1"));
    assert_eq!(
        signature.signed_time.as_deref(),
        Some("2026-09-18T00:00:00Z")
    );
    assert_eq!(
        signature.claimed_time.as_deref(),
        Some("2026-09-18T00:00:00Z")
    );
    assert_eq!(
        signature
            .chain
            .first()
            .map(|certificate| certificate.self_signed),
        Some(true),
        "a generated identity vouches for itself, and verification must say so"
    );
}

#[test]
fn changing_one_byte_of_a_signed_document_is_detected() {
    // The property the whole feature exists for. The byte changed is inside
    // the page's own content, which is what a tamperer would actually change.
    let original = fixture("titan-sample.pdf");
    let signed = sign_pdf(&original, "", &identity(), &options()).expect("sign");

    let at = find(&signed, b"BT").expect("the page draws text");
    let mut tampered = signed.clone();
    tampered[at] = b'b';

    let signatures = verify_pdf_signatures(&tampered, "").expect("verify");
    assert_eq!(signatures.len(), 1);
    assert!(
        !signatures[0].digest_matches,
        "a changed byte inside the signed range must not verify"
    );
    assert!(
        signatures[0].summary().contains("has been changed"),
        "{}",
        signatures[0].summary()
    );
}

#[test]
fn the_byte_range_is_exactly_the_file_minus_the_signature() {
    // An off-by-one here produces a file that signs and then fails to verify
    // in every other reader, which is the worst possible outcome: it looks
    // like it worked.
    let signed = sign_pdf(&fixture("titan-sample.pdf"), "", &identity(), &options()).expect("sign");
    let (open, after_close) = contents_span(&signed);

    let text = String::from_utf8_lossy(&signed);
    let at = text.rfind("/ByteRange").expect("a byte range");
    let start = text[at..].find('[').expect("[") + at;
    let end = text[start..].find(']').expect("]") + start;
    let numbers: Vec<usize> = text[start + 1..end]
        .split_whitespace()
        .map(|value| value.parse().expect("a number"))
        .collect();

    assert_eq!(numbers.len(), 4, "four numbers");
    assert_eq!(numbers[0], 0, "the file is covered from its first byte");
    assert_eq!(numbers[1], open, "the first range ends at the opening <");
    assert_eq!(
        numbers[2], after_close,
        "the second starts after the closing >"
    );
    assert_eq!(
        numbers[2] + numbers[3],
        signed.len(),
        "the second range runs to the end of the file"
    );
}

#[test]
fn a_second_signature_covers_the_first_and_both_still_verify() {
    // Counter-signing. The first signature is still sound; it just no longer
    // covers everything, and a reader has to be told the difference rather
    // than shown a red cross.
    let original = fixture("titan-sample.pdf");
    let once = sign_pdf(&original, "", &identity(), &options()).expect("sign");
    let twice = sign_pdf(
        &once,
        "",
        &identity(),
        &SignatureOptions {
            reason: Some("Countersigned".to_string()),
            signing_time: Some(NOW + 60),
            ..Default::default()
        },
    )
    .expect("sign again");

    let signatures = verify_pdf_signatures(&twice, "").expect("verify");
    assert_eq!(signatures.len(), 2, "two signatures");
    for signature in &signatures {
        assert_eq!(signature.problem, None, "{:?}", signature.problem);
        assert!(signature.digest_matches, "{:?}", signature.field_name);
        assert!(signature.signature_valid, "{:?}", signature.field_name);
    }
    let names: Vec<_> = signatures
        .iter()
        .filter_map(|signature| signature.field_name.clone())
        .collect();
    assert_eq!(names, vec!["Signature1", "Signature2"], "named in order");

    let first = signatures
        .iter()
        .find(|signature| signature.field_name.as_deref() == Some("Signature1"))
        .expect("the first");
    assert!(
        !first.covers_whole_document,
        "the first signature cannot cover the second, which came after it"
    );
    let second = signatures
        .iter()
        .find(|signature| signature.field_name.as_deref() == Some("Signature2"))
        .expect("the second");
    assert!(second.covers_whole_document, "the second covers everything");
}

#[test]
fn an_unsigned_document_reports_no_signatures_rather_than_an_error() {
    let signatures = verify_pdf_signatures(&fixture("titan-sample.pdf"), "").expect("verify");
    assert!(
        signatures.is_empty(),
        "nothing signed, and that is an answer"
    );
}

#[test]
fn a_visible_signature_is_drawn_on_the_page_it_was_placed_on() {
    let signed = sign_pdf(
        &fixture("titan-sample.pdf"),
        "",
        &identity(),
        &SignatureOptions {
            appearance: Some(SignatureAppearance {
                page_index: 0,
                rect: [72.0, 72.0, 272.0, 132.0],
                text: None,
            }),
            signing_time: Some(NOW),
            ..Default::default()
        },
    )
    .expect("sign");

    let signatures = verify_pdf_signatures(&signed, "").expect("verify");
    assert_eq!(signatures.len(), 1);
    assert_eq!(
        signatures[0].page_index,
        Some(0),
        "a visible signature says which page it is on"
    );
    assert!(signatures[0].digest_matches && signatures[0].signature_valid);

    // And an independent renderer really draws it. Reading the writer's own
    // bytes back would only prove the writer agrees with itself; the question
    // is whether a reader that shares no code with it puts ink on the page.
    //
    // The box was placed at 72,72 to 272,132 in PDF user space, which on a
    // page 792 points tall is y = 660..720 from the top. Sample the middle of
    // the frame's top edge, which the appearance draws and the fixture does
    // not.
    let before = render_page(&fixture("titan-sample.pdf"), 0, 1.0).expect("render");
    let after = render_page(&signed, 0, 1.0).expect("render");
    assert_eq!(
        darkest(&before, 72, 660, 200, 60),
        255,
        "the fixture must be blank where the signature lands, or this proves nothing"
    );
    assert!(
        darkest(&after, 72, 660, 200, 60) < 200,
        "no ink was drawn where the visible signature was placed"
    );
}

/// The darkest red channel inside a rectangle of the rendered page.
///
/// A single sampled pixel would depend on exactly where a glyph's stem fell;
/// the darkest pixel in the box answers "did anything get drawn here" without
/// depending on the shape of what was.
fn darkest(page: &RenderedPage, x: u32, y: u32, width: u32, height: u32) -> u8 {
    let mut darkest = 255u8;
    for row in y..(y + height).min(page.height) {
        for column in x..(x + width).min(page.width) {
            let index = ((row * page.width + column) * 4) as usize;
            darkest = darkest.min(page.pixels[index]);
        }
    }
    darkest
}

#[test]
fn an_invisible_signature_names_no_page() {
    let signed = sign_pdf(&fixture("titan-sample.pdf"), "", &identity(), &options()).expect("sign");
    let signatures = verify_pdf_signatures(&signed, "").expect("verify");
    assert_eq!(signatures[0].page_index, None);
}

#[test]
fn a_visible_signature_needs_a_page_that_exists() {
    let error = sign_pdf(
        &fixture("titan-sample.pdf"),
        "",
        &identity(),
        &SignatureOptions {
            appearance: Some(SignatureAppearance {
                page_index: 99,
                rect: [0.0, 0.0, 100.0, 40.0],
                text: None,
            }),
            ..Default::default()
        },
    )
    .expect_err("refused");
    assert!(error.to_string().contains("no page 100"), "{error}");
}

#[test]
fn a_certifying_signature_records_what_it_still_permits() {
    let signed = sign_pdf(
        &fixture("titan-sample.pdf"),
        "",
        &identity(),
        &SignatureOptions {
            certification: Some(CertificationLevel::FormFillingAndSignatures),
            signing_time: Some(NOW),
            ..Default::default()
        },
    )
    .expect("sign");

    let signatures = verify_pdf_signatures(&signed, "").expect("verify");
    assert_eq!(
        signatures[0].certification,
        Some(CertificationLevel::FormFillingAndSignatures)
    );
    assert!(signatures[0].digest_matches && signatures[0].signature_valid);
    // `/Perms /DocMDP` is what makes a reader treat it as the author's seal.
    assert!(
        find(&signed, b"/DocMDP").is_some(),
        "the catalogue points at the certifying signature"
    );
}

#[test]
fn a_document_can_only_be_certified_once() {
    let once = sign_pdf(
        &fixture("titan-sample.pdf"),
        "",
        &identity(),
        &SignatureOptions {
            certification: Some(CertificationLevel::NoChangesAllowed),
            signing_time: Some(NOW),
            ..Default::default()
        },
    )
    .expect("sign");

    let error = sign_pdf(
        &once,
        "",
        &identity(),
        &SignatureOptions {
            certification: Some(CertificationLevel::NoChangesAllowed),
            signing_time: Some(NOW + 60),
            ..Default::default()
        },
    )
    .expect_err("refused");
    assert!(error.to_string().contains("already"), "{error}");
}

#[test]
fn two_signatures_cannot_share_a_field_name() {
    let once = sign_pdf(
        &fixture("titan-sample.pdf"),
        "",
        &identity(),
        &SignatureOptions {
            field_name: Some("Approval".to_string()),
            signing_time: Some(NOW),
            ..Default::default()
        },
    )
    .expect("sign");
    let error = sign_pdf(
        &once,
        "",
        &identity(),
        &SignatureOptions {
            field_name: Some("Approval".to_string()),
            signing_time: Some(NOW + 60),
            ..Default::default()
        },
    )
    .expect_err("refused");
    assert!(error.to_string().contains("Approval"), "{error}");
}

#[test]
fn a_signature_reports_the_identity_that_actually_made_it() {
    let original = fixture("titan-sample.pdf");
    let theirs = SigningIdentity::self_signed_rsa(
        &SubjectIdentity {
            common_name: "Somebody Else".to_string(),
            ..Default::default()
        },
        2048,
        30,
        NOW,
    )
    .expect("certify");

    let mine = verify_pdf_signatures(
        &sign_pdf(&original, "", &identity(), &options()).expect("sign"),
        "",
    )
    .expect("verify");
    let others = verify_pdf_signatures(
        &sign_pdf(&original, "", &theirs, &options()).expect("sign"),
        "",
    )
    .expect("verify");

    assert!(mine[0].signature_valid && others[0].signature_valid);
    assert!(
        mine[0].chain[0].subject.contains("Ayokunle Alayande"),
        "{}",
        mine[0].chain[0].subject
    );
    assert!(
        others[0].chain[0].subject.contains("Somebody Else"),
        "{}",
        others[0].chain[0].subject
    );
    assert_ne!(
        mine[0].chain[0].fingerprint, others[0].chain[0].fingerprint,
        "two identities are two certificates"
    );
}

#[test]
fn a_damaged_signature_does_not_pass() {
    // The digest still matches, no covered byte was touched, but the CMS
    // itself has been altered. A checker that only compared digests would
    // report this as fine, which is exactly the hole worth having a test for.
    let signed = sign_pdf(&fixture("titan-sample.pdf"), "", &identity(), &options()).expect("sign");
    let (open, close) = contents_span(&signed);

    // Flip a hex digit well inside the DER, past the certificate and into the
    // signature value itself.
    let at = close - ((close - open) / 4);
    let mut damaged = signed.clone();
    damaged[at] = if damaged[at] == b'0' { b'1' } else { b'0' };

    let signatures = verify_pdf_signatures(&damaged, "").expect("verify");
    assert_eq!(signatures.len(), 1);
    assert!(
        signatures[0].problem.is_some() || !signatures[0].signature_valid,
        "a damaged signature must not be reported as made by its certificate"
    );
}

#[test]
fn a_signature_on_a_document_with_an_existing_form_joins_it() {
    // `/AcroForm /Fields` must gain the signature field without losing the
    // fields that were already there, or every existing field disappears.
    let original = fixture("titan-acroform.pdf");
    let before = PdfForms::from_bytes_with_password(&original, "")
        .map(|form| form.fields().len())
        .unwrap_or(0);
    let signed = sign_pdf(&original, "", &identity(), &options()).expect("sign");

    let after = PdfForms::from_bytes_with_password(&signed, "")
        .expect("fields")
        .fields()
        .len();
    assert_eq!(
        after,
        before + 1,
        "the signature field joined the form rather than replacing it"
    );
    let signatures = verify_pdf_signatures(&signed, "").expect("verify");
    assert!(signatures[0].digest_matches && signatures[0].signature_valid);
}

#[test]
fn the_summary_never_claims_more_than_was_checked() {
    let signed = sign_pdf(&fixture("titan-sample.pdf"), "", &identity(), &options()).expect("sign");
    let summary = verify_pdf_signatures(&signed, "").expect("verify")[0].summary();
    // Self-signed: the mathematics holds, and who signed is unconfirmed. The
    // wording has to carry both, because a reader that sees only "signed by"
    // has been told something the check did not establish.
    assert!(summary.contains("unchanged since"), "{summary}");
    assert!(summary.contains("unconfirmed"), "{summary}");
    assert!(!summary.contains("valid"), "{summary}");
}
