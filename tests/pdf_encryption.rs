//! Opening password-protected PDFs — roadmap item A1.

use one_pdf::codec::pdf::raster::render_page;
use one_pdf::codec::FormatId;
use one_pdf::core::document::Document;

fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|error| panic!("missing fixture {path}: {error}"))
}

#[test]
fn a_protected_file_opens_and_reads() {
    // The common shape of a "protected" PDF: an owner password restricts
    // printing and copying, the user password is empty, and the document itself
    // opens. Every reader opens these without prompting. Titan used to refuse
    // the file outright, which stopped a user before they saw anything.
    let document = Document::open(&fixture("titan-encrypted.pdf"), FormatId::Pdf).expect("open");
    assert_eq!(
        document.text(),
        "Confidential salary review\nThis page is inside an encrypted PDF."
    );
}

#[test]
fn an_untouched_protected_file_is_written_back_byte_for_byte() {
    // Decryption happens in memory. The file on disk is never rewritten, so the
    // protection and every byte of it survive a save that changed nothing.
    let original = fixture("titan-encrypted.pdf");
    let document = Document::open(&original, FormatId::Pdf).expect("open");
    assert_eq!(document.encode().expect("unchanged save"), original);
}

#[test]
fn a_protected_file_can_be_edited_and_stays_protected() {
    // Appended objects are encrypted with the document's own key. Get this
    // wrong and the save *succeeds* while the file reopens empty — which is
    // what it did before this was built, and is the silent corruption §2.3
    // exists to prevent.
    let original = fixture("titan-encrypted.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    let text = document.text();
    let at = text.find("Confidential").expect("a word to change");
    document.replace(at, at + 12, "Public").expect("edit");
    let saved = document.encode().expect("save");

    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    assert_eq!(
        reopened.text(),
        "Public salary review\nThis page is inside an encrypted PDF."
    );

    // The file must still be encrypted — an edit that quietly dropped the
    // protection would publish a document the user locked.
    assert!(
        saved.windows(8).any(|window| window == b"/Encrypt"),
        "the saved file is no longer protected"
    );

    // And an independent reader has to agree. Titan reading back what Titan
    // wrote proves only that the two halves share a mistake; `hayro` parses
    // and decrypts the file on its own terms.
    let drawn = render_page(&saved, 0, 0.5).expect("an outside renderer opens it");
    let ink = drawn
        .pixels
        .chunks(4)
        .filter(|pixel| pixel[0] < 200)
        .count();
    assert!(
        ink > 100,
        "the edited encrypted page renders blank to an outside reader: {ink} inked pixels"
    );
}

#[test]
fn a_canvas_edit_survives_into_a_protected_file() {
    let original = fixture("titan-encrypted.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    let element = document
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .first()
        .expect("an object")
        .id;
    document
        .replace_pdf_canvas_text(element, "Rewritten".to_string())
        .expect("the canvas edit is allowed now");
    let saved = document.encode().expect("save");
    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    assert!(
        reopened.text().contains("Rewritten"),
        "the canvas edit did not survive: {:?}",
        reopened.text()
    );
}

#[test]
fn an_ordinary_file_is_unaffected() {
    // Decryption is on the parsing path, so a file with no /Encrypt must be
    // read exactly as before.
    for name in ["titan-sample.pdf", "titan-inherit.pdf", "titan-forms.pdf"] {
        let bytes = fixture(name);
        let document = Document::open(&bytes, FormatId::Pdf)
            .unwrap_or_else(|error| panic!("{name} stopped opening: {error}"));
        assert!(
            !document.text().is_empty(),
            "{name} now reads as empty, so decryption touched a file it should not have"
        );
        assert_eq!(
            document.encode().expect("unchanged save"),
            bytes,
            "{name} is no longer written back unchanged"
        );
    }
}

#[test]
fn a_file_needing_a_real_password_says_so_rather_than_opening_wrong() {
    // Titan tries the empty user password, which is what most protected files
    // use. When that is not the password, the derived key is wrong and every
    // string and stream would come out as noise — so the check that the key
    // matches the file's own `/U` entry is what turns "unreadable rubbish" into
    // "this needs a password".
    //
    // Without a fixture that actually *has* a user password, that check has
    // nothing to reject and passes whether or not it is there.
    let error = Document::open(&fixture("titan-encrypted-userpw.pdf"), FormatId::Pdf)
        .expect_err("a file with a real user password cannot be opened without it");
    assert!(
        error.to_string().contains("needs a password"),
        "the refusal should say a password is needed, not that the file is broken: {error}"
    );
}

#[test]
fn a_real_user_password_opens_edits_and_reencrypts_the_update() {
    let original = fixture("titan-encrypted-userpw.pdf");
    let mut document = Document::open_with_password(&original, FormatId::Pdf, Some("opensesame"))
        .expect("the declared user password opens the file");
    assert!(document.text().contains("password"));

    let text = document.text();
    let at = text.find("password").expect("fixture text");
    document
        .replace(at, at + "password".len(), "secret")
        .expect("edit protected text");
    let saved = document.encode().expect("encrypt the incremental update");
    assert!(
        saved.starts_with(&original),
        "the protected save is append-only"
    );
    assert!(
        Document::open(&saved, FormatId::Pdf).is_err(),
        "saving must not remove the user password"
    );
    let reopened = Document::open_with_password(&saved, FormatId::Pdf, Some("opensesame"))
        .expect("the same password reopens the update");
    assert!(reopened.text().contains("secret"));
}

#[test]
fn a_wrong_real_password_refuses_before_a_document_is_created() {
    let error = Document::open_with_password(
        &fixture("titan-encrypted-userpw.pdf"),
        FormatId::Pdf,
        Some("not-the-password"),
    )
    .expect_err("a wrong key must never produce a canvas full of ciphertext");
    assert!(error.to_string().contains("needs a password"), "{error}");
}

#[test]
fn a_canvas_edit_uses_the_real_user_password_again_at_save() {
    let original = fixture("titan-encrypted-userpw.pdf");
    let mut document =
        Document::open_with_password(&original, FormatId::Pdf, Some("opensesame")).expect("open");
    let element = document
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .first()
        .expect("text")
        .id;
    document
        .replace_pdf_canvas_text(element, "Protected canvas text".to_string())
        .expect("canvas edit");
    let saved = document.encode().expect("save");
    let reopened =
        Document::open_with_password(&saved, FormatId::Pdf, Some("opensesame")).expect("reopen");
    assert!(reopened.text().contains("Protected canvas text"));
}

#[test]
fn an_aes_protected_file_reads_edits_and_stays_readable() {
    // The other fixture is RC4, which is the older half of the specification
    // and exercises none of the AES path — not the padding, not the
    // initialisation vector, and not the `/Length` that has to grow to cover
    // them. Two reintroduced bugs passed the whole suite before this existed.
    let original = fixture("titan-encrypted-aes.pdf");
    let document = Document::open(&original, FormatId::Pdf).expect("open");
    assert_eq!(document.text(), "Encrypted with AES");
    assert_eq!(document.encode().expect("unchanged save"), original);

    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    let text = document.text();
    let at = text.find("AES").expect("a word to change");
    document.replace(at, at + 3, "AES-128").expect("edit");
    let saved = document.encode().expect("save");

    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    assert_eq!(reopened.text(), "Encrypted with AES-128");

    // An outside reader has to agree, because Titan reading back what Titan
    // wrote only proves the two halves share any mistake.
    let drawn = render_page(&saved, 0, 0.5).expect("an outside renderer opens it");
    let ink = drawn
        .pixels
        .chunks(4)
        .filter(|pixel| pixel[0] < 200)
        .count();
    assert!(
        ink > 50,
        "the edited AES page renders blank to an outside reader: {ink} inked pixels"
    );
}
