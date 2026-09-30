//! PDF protection management: roadmap item A2.

use std::sync::Arc;

use one_pdf::codec::pdf::crypt::{PdfAuthentication, PdfPermissions};
use one_pdf::codec::pdf::security::{pdf_security_info, rewrite_pdf_security, PdfSecurityOptions};
use one_pdf::codec::pdf::{read_pdf, read_pdf_with_password, PdfCanvas, PdfDocument};

fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|error| panic!("missing fixture {path}: {error}"))
}

fn restricted() -> PdfPermissions {
    PdfPermissions {
        print_low_quality: true,
        modify: false,
        copy: false,
        annotate: true,
        fill_forms: true,
        accessibility: true,
        assemble: false,
        print_high_quality: false,
    }
}

fn protected(source: &[u8]) -> Vec<u8> {
    rewrite_pdf_security(
        source,
        "",
        PdfSecurityOptions {
            user_password: Some("reader-key".to_string()),
            owner_password: Some("owner-key".to_string()),
            permissions: restricted(),
            allow_signature_invalidation: false,
        },
    )
    .expect("set password")
}

#[test]
fn set_password_is_a_real_aes256_pdf_both_roles_can_open() {
    let original = fixture("titan-sample.pdf");
    let result = protected(&original);
    assert!(
        !result.starts_with(&original),
        "changing keys must fully rewrite"
    );
    assert!(result.windows(8).any(|part| part == b"/Encrypt"));
    assert!(PdfDocument::parse(&result).is_err());

    let user = PdfDocument::parse_with_password(&result, "reader-key").expect("user opens");
    assert_eq!(
        user.security_access(),
        Some((PdfAuthentication::User, restricted()))
    );
    let owner = PdfDocument::parse_with_password(&result, "owner-key").expect("owner opens");
    assert_eq!(
        owner.security_access(),
        Some((PdfAuthentication::Owner, restricted()))
    );

    // Hayro is a fully independent standard-handler implementation. Opening
    // both roles catches a writer and reader that merely share Titan's mistake.
    hayro::hayro_syntax::Pdf::new_with_password(Arc::new(result.clone()), "reader-key")
        .expect("outside reader accepts user password");
    hayro::hayro_syntax::Pdf::new_with_password(Arc::new(result), "owner-key")
        .expect("outside reader accepts owner password");
}

#[test]
fn empty_user_password_and_owner_restrictions_are_distinct() {
    let result = rewrite_pdf_security(
        &fixture("titan-sample.pdf"),
        "",
        PdfSecurityOptions {
            user_password: Some(String::new()),
            owner_password: Some("owner-only".to_string()),
            permissions: PdfPermissions::none(),
            allow_signature_invalidation: false,
        },
    )
    .expect("protect without an open password");
    let info = pdf_security_info(&result, "").expect("empty user password opens");
    assert_eq!(info.authentication, Some(PdfAuthentication::User));
    assert_eq!(info.permissions, PdfPermissions::none());
    assert_eq!(
        pdf_security_info(&result, "owner-only")
            .expect("owner opens")
            .authentication,
        Some(PdfAuthentication::Owner)
    );
}

#[test]
fn foreign_legacy_permission_flags_are_reported_bit_for_bit() {
    let info = pdf_security_info(&fixture("titan-encrypted.pdf"), "").expect("open");
    assert_eq!(info.authentication, Some(PdfAuthentication::User));
    assert_eq!(
        info.permissions,
        PdfPermissions {
            print_low_quality: true,
            modify: false,
            copy: true,
            annotate: false,
            // Revision 2 predates the four granular permission bits.
            fill_forms: false,
            accessibility: false,
            assemble: false,
            print_high_quality: false,
        }
    );
}

#[test]
fn protection_can_be_changed_only_with_owner_authority() {
    let protected = protected(&fixture("titan-sample.pdf"));
    let options = PdfSecurityOptions {
        user_password: Some("next-reader".to_string()),
        owner_password: Some("next-owner".to_string()),
        permissions: PdfPermissions::all(),
        allow_signature_invalidation: false,
    };
    let error = rewrite_pdf_security(&protected, "reader-key", options.clone())
        .expect_err("a user cannot grant itself owner capabilities");
    assert!(error.to_string().contains("owner password"), "{error}");

    let changed = rewrite_pdf_security(&protected, "owner-key", options).expect("change");
    assert!(PdfDocument::parse_with_password(&changed, "reader-key").is_err());
    assert!(PdfDocument::parse_with_password(&changed, "owner-key").is_err());
    PdfDocument::parse_with_password(&changed, "next-reader").expect("new user password");
    PdfDocument::parse_with_password(&changed, "next-owner").expect("new owner password");
}

#[test]
fn owner_can_remove_protection_without_losing_the_object_graph() {
    let original = fixture("titan-annotated.pdf");
    let original_text = read_pdf(&original).expect("source text").to_text();
    let original_elements = PdfCanvas::from_bytes(&original)
        .expect("source canvas")
        .pages()
        .iter()
        .map(|page| page.elements.len())
        .collect::<Vec<_>>();
    let protected = protected(&original);
    assert_eq!(
        read_pdf_with_password(&protected, "reader-key")
            .expect("protected text")
            .to_text(),
        original_text
    );
    let removed = rewrite_pdf_security(
        &protected,
        "owner-key",
        PdfSecurityOptions {
            user_password: None,
            owner_password: None,
            permissions: PdfPermissions::all(),
            allow_signature_invalidation: false,
        },
    )
    .expect("remove");
    let reopened = PdfDocument::parse(&removed).expect("no password required");
    assert!(!reopened.is_encrypted());
    assert_eq!(
        one_pdf::codec::pdf::pages(&reopened).len(),
        one_pdf::codec::pdf::pages(&PdfDocument::parse(&original).expect("source")).len()
    );
    assert_eq!(
        PdfCanvas::from_bytes(&removed)
            .expect("unprotected canvas")
            .pages()
            .iter()
            .map(|page| page.elements.len())
            .collect::<Vec<_>>(),
        original_elements,
        "foreign annotations and widgets must survive both rewrites"
    );
    assert!(removed.windows(7).all(|part| part != b"/Encrypt"));
    hayro::hayro_syntax::Pdf::new(Arc::new(removed)).expect("outside reader opens unprotected");
}

#[test]
fn invalid_password_combinations_refuse_before_writing() {
    let source = fixture("titan-sample.pdf");
    for options in [
        // One password cannot also guard restrictions: whoever opens the file
        // could lift them.
        PdfSecurityOptions {
            user_password: Some("same".to_string()),
            owner_password: Some("same".to_string()),
            permissions: restricted(),
            allow_signature_invalidation: false,
        },
        PdfSecurityOptions {
            user_password: Some("reader".to_string()),
            owner_password: None,
            permissions: restricted(),
            allow_signature_invalidation: false,
        },
        // One password that is empty protects nothing.
        PdfSecurityOptions {
            user_password: Some(String::new()),
            owner_password: None,
            permissions: PdfPermissions::all(),
            allow_signature_invalidation: false,
        },
        PdfSecurityOptions {
            user_password: None,
            owner_password: Some("orphan-owner".to_string()),
            permissions: PdfPermissions::all(),
            allow_signature_invalidation: false,
        },
        PdfSecurityOptions {
            user_password: Some("reader".to_string()),
            owner_password: Some(String::new()),
            permissions: PdfPermissions::all(),
            allow_signature_invalidation: false,
        },
    ] {
        assert!(rewrite_pdf_security(&source, "", options).is_err());
    }
}

#[test]
fn one_password_opens_the_file_and_can_take_its_protection_off() {
    let original = fixture("titan-sample.pdf");
    let protected = rewrite_pdf_security(
        &original,
        "",
        PdfSecurityOptions {
            user_password: Some("only-one".to_string()),
            owner_password: None,
            permissions: PdfPermissions::all(),
            allow_signature_invalidation: false,
        },
    )
    .expect("one password, nothing withheld");
    assert!(PdfDocument::parse(&protected).is_err(), "it needs the password to open");
    let opened = PdfDocument::parse_with_password(&protected, "only-one").expect("the password opens it");
    assert_eq!(
        opened.security_access(),
        Some((PdfAuthentication::Owner, PdfPermissions::all())),
        "whoever has the one password has full authority"
    );
    let removed = rewrite_pdf_security(
        &protected,
        "only-one",
        PdfSecurityOptions {
            user_password: None,
            owner_password: None,
            permissions: PdfPermissions::all(),
            allow_signature_invalidation: false,
        },
    )
    .expect("the same password takes the protection off");
    assert!(!PdfDocument::parse(&removed).expect("opens with no password").is_encrypted());
}

#[test]
fn protection_rewrite_is_reproducible_for_the_same_inputs() {
    let original = fixture("titan-sample.pdf");
    assert_eq!(protected(&original), protected(&original));
}

#[test]
fn revision_six_passwords_follow_saslprep_normalization() {
    let source = fixture("titan-sample.pdf");
    let protected = rewrite_pdf_security(
        &source,
        "",
        PdfSecurityOptions {
            user_password: Some("\u{212b}-reader".to_string()),
            owner_password: Some("owner".to_string()),
            permissions: PdfPermissions::all(),
            allow_signature_invalidation: false,
        },
    )
    .expect("normalized password");
    // U+212B ANGSTROM SIGN normalizes to U+00C5 LATIN CAPITAL A WITH RING.
    PdfDocument::parse_with_password(&protected, "\u{00c5}-reader")
        .expect("canonical equivalent opens");

    // Where restrictions are set, two roles cannot normalize to one password.
    let error = rewrite_pdf_security(
        &source,
        "",
        PdfSecurityOptions {
            user_password: Some("\u{212b}".to_string()),
            owner_password: Some("\u{00c5}".to_string()),
            permissions: restricted(),
            allow_signature_invalidation: false,
        },
    )
    .expect_err("roles cannot normalize to one password");
    assert!(error.to_string().contains("normalize"), "{error}");

    // With nothing withheld they are simply one password, spelled two ways.
    let one = rewrite_pdf_security(
        &source,
        "",
        PdfSecurityOptions {
            user_password: Some("\u{212b}".to_string()),
            owner_password: Some("\u{00c5}".to_string()),
            permissions: PdfPermissions::all(),
            allow_signature_invalidation: false,
        },
    )
    .expect("one password, nothing withheld");
    let opened = PdfDocument::parse_with_password(&one, "\u{00c5}").expect("either spelling opens it");
    assert_eq!(opened.security_access().map(|(role, _)| role), Some(PdfAuthentication::Owner));
}

#[test]
fn damaged_source_refuses_before_a_protection_rewrite() {
    let error = rewrite_pdf_security(
        &fixture("titan-damaged.pdf"),
        "",
        PdfSecurityOptions {
            user_password: Some("reader".to_string()),
            owner_password: Some("owner".to_string()),
            permissions: PdfPermissions::all(),
            allow_signature_invalidation: false,
        },
    )
    .expect_err("recovered object graph is not a safe rewrite source");
    assert!(error.to_string().contains("damaged"), "{error}");
}
