//! Cryptographic signatures on a PDF: making one, and checking one.
//!
//! # What a PDF signature actually is
//!
//! A detached CMS (PKCS#7) `SignedData` blob, stored as a hex string in a
//! signature dictionary, over a digest of *the whole file with that hex string
//! cut out of it*. The hole is described by `/ByteRange [a b c d]`: bytes
//! `a..a+b` and `c..c+d` are covered, and the gap between them is exactly the
//! `/Contents` string including its angle brackets.
//!
//! That circularity: the signature is over the file that contains the
//! signature: is the whole difficulty, and it is solved the same way
//! everywhere: write the file once with a placeholder of the final size, then
//! overwrite the placeholder in place without moving a single byte. Anything
//! that changes a length after the digest is taken invalidates the signature,
//! which is why [`super::edit::append_objects_located`] reports where it put
//! things instead of this module searching for them.
//!
//! # Why the signature is its own revision
//!
//! Signing appends an incremental update and touches nothing that was there
//! before. It is deliberately not fused with ordinary editing: a signature has
//! to cover a *specific* set of bytes, and the clearest way to guarantee that
//! is for those bytes to be the file exactly as it stood a moment ago. Sign a
//! second time and the second signature covers the first, which is how a
//! countersigned document is built.
//!
//! # What this does not claim
//!
//! [`verify_pdf_signatures`] checks the mathematics: that the digest matches
//! the bytes, and that the signature matches the digest under the certificate's
//! public key. It does **not** claim the certificate is trustworthy: that is a
//! statement about who vouched for it, which needs a trust store this engine
//! deliberately does not ship. The result says which of the two it established,
//! separately, because reporting "valid" for a document signed by anybody with
//! a keyboard is worse than reporting nothing.

use cms::cert::{CertificateChoices, IssuerAndSerialNumber};
use cms::content_info::CmsVersion;
use cms::content_info::ContentInfo;
use cms::signed_data::{
    CertificateSet, EncapsulatedContentInfo, SignedData, SignerIdentifier, SignerInfo, SignerInfos,
};
use const_oid::db::rfc5911::{ID_DATA, ID_SIGNED_DATA};
use const_oid::db::rfc5912::ID_SHA_256;
use const_oid::ObjectIdentifier;
use der::asn1::{OctetString, SetOfVec, UtcTime};
use der::{Any, Decode, Encode, Sequence};
use sha2::{Digest, Sha256};
use spki::AlgorithmIdentifierOwned;
use x509_cert::attr::{Attribute, AttributeValue};
use x509_cert::Certificate;

use super::annot::{
    standard_font_dict, wrap, AppearanceFont, Content, EMBEDDED_FONT, STANDARD_FONT,
};
use super::document::PdfDocument;
use super::edit::{append_objects_located, ensure_incremental_source, pdf_number};
use super::font::Font;
use super::fontset::{FontSet, SaveFonts};
use super::identity::{describe_certificate, CertificateDescription, SigningIdentity};
use super::object::{Dictionary, Object, ObjectId, Stream, StringFormat};
use super::page::pages;
use crate::core::error::{CoreError, Result};
use crate::core::time::Utc;

/// `contentType`, a signed attribute naming what was signed.
const ID_CONTENT_TYPE: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.3");
/// `messageDigest`, the signed attribute holding the digest of the byte ranges.
const ID_MESSAGE_DIGEST: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.4");
/// `signingTime`, what the signer's clock said.
const ID_SIGNING_TIME: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.5");
/// `id-aa-signingCertificateV2` (RFC 5035). Binds the signature to one exact
/// certificate, so a signature cannot be replayed under a different one that
/// happens to hold the same key.
const ID_SIGNING_CERTIFICATE_V2: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.16.2.47");

/// Every `/ByteRange` number is written this wide so the real value can be
/// dropped in later without moving anything after it. Ten digits reaches
/// 10 GB, and a PDF that large has other problems.
const BYTE_RANGE_DIGITS: usize = 10;
/// The placeholder each `/ByteRange` number is written as.
const BYTE_RANGE_PLACEHOLDER: i64 = 9_999_999_999;

/// Spare room left in `/Contents` beyond the signature's measured size.
///
/// The measurement is exact for a given key and chain, but a DER length field
/// grows by a byte as its content crosses 127, 255 and 65 535, and the signing
/// time's encoding can differ by a byte between one second and the next. The
/// margin is padding in the hex string, which every verifier ignores because it
/// reads the length out of the DER itself.
const CONTENTS_MARGIN: usize = 512;

// ---------------------------------------------------------------------------
// What the caller asks for
// ---------------------------------------------------------------------------

/// How much a certifying signature permits afterwards (`/DocMDP`).
///
/// A *certification* is the author's seal: at most one per document, and it
/// states what later changes are still allowed. An ordinary approval signature
/// has none of this and simply attests to the bytes as they stood.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CertificationLevel {
    /// Any later change breaks the certification.
    NoChangesAllowed,
    /// Filling in form fields and adding signatures is still allowed.
    FormFillingAndSignatures,
    /// The above, plus comments and other annotations.
    FormFillingSignaturesAndAnnotations,
}

impl CertificationLevel {
    /// The `/P` value the `/DocMDP` transform parameters carry.
    fn permission(self) -> i64 {
        match self {
            CertificationLevel::NoChangesAllowed => 1,
            CertificationLevel::FormFillingAndSignatures => 2,
            CertificationLevel::FormFillingSignaturesAndAnnotations => 3,
        }
    }
}

/// Where a signature shows on the page, and what it says there.
#[derive(Debug, Clone, PartialEq)]
pub struct SignatureAppearance {
    pub page_index: u32,
    /// `[x0, y0, x1, y1]` in PDF user space, with y measured from the bottom.
    pub rect: [f64; 4],
    /// What to draw. `None` writes the signer's name, the date and the reason.
    pub text: Option<String>,
}

/// Everything about a signature except the key that makes it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SignatureOptions {
    /// Why it was signed: "I am the author", "I approve this".
    pub reason: Option<String>,
    pub location: Option<String>,
    pub contact_info: Option<String>,
    /// The signer's name. Defaults to the certificate's subject.
    pub name: Option<String>,
    /// Whole seconds since the Unix epoch. `None` reads the clock.
    ///
    /// Passed in rather than read so a test can produce the same bytes twice,
    /// and so a caller with a better clock than the device's can use it.
    pub signing_time: Option<u64>,
    /// The form field's name. Defaults to `Signature1`, `Signature2`, …
    pub field_name: Option<String>,
    /// `None` signs invisibly, which is what most signatures are.
    pub appearance: Option<SignatureAppearance>,
    /// `Some` makes this the document's certifying signature.
    pub certification: Option<CertificationLevel>,
}

// ---------------------------------------------------------------------------
// What a reader is told back
// ---------------------------------------------------------------------------

/// What could be established about one signature in a document.
///
/// The three questions are kept apart on purpose. A signature can cover the
/// whole file and verify perfectly under a certificate nobody trusts; it can
/// also be made by a well-known authority and cover only half the document.
/// Collapsing those into one "valid" is how a reader gets misled.
#[derive(Debug, Clone, PartialEq)]
pub struct SignatureVerification {
    /// The form field's name, if it has one.
    pub field_name: Option<String>,
    /// What the signature dictionary says about itself. Unverified claims.
    pub name: Option<String>,
    pub reason: Option<String>,
    pub location: Option<String>,
    pub contact_info: Option<String>,
    /// The `/M` date the signature dictionary carries, as ISO-8601.
    pub claimed_time: Option<String>,
    /// The `signingTime` inside the signed attributes: this one is covered by
    /// the signature, unlike `/M`.
    pub signed_time: Option<String>,
    /// The signer's certificate, and whatever issuers travelled with it.
    pub chain: Vec<CertificateDescription>,
    /// The digest matched: the bytes the signature covers are unchanged.
    pub digest_matches: bool,
    /// The signature verified under the certificate's public key.
    pub signature_valid: bool,
    /// Every byte of the file is inside the signed ranges.
    ///
    /// `false` means someone appended a revision afterwards. That is legal and
    /// often innocent, a second signature does exactly this, but it means the
    /// document a reader sees is not the document that was signed.
    pub covers_whole_document: bool,
    /// The page a visible signature is drawn on, if it is visible.
    pub page_index: Option<u32>,
    /// `Some` if this is a certifying signature, with what it still permits.
    pub certification: Option<CertificationLevel>,
    /// Why verification could not be completed, if it could not.
    pub problem: Option<String>,
}

impl SignatureVerification {
    /// The strongest honest one-line summary.
    ///
    /// Never says "valid" on its own: no trust decision is made here, so the
    /// wording always names what was actually checked.
    pub fn summary(&self) -> String {
        if let Some(problem) = &self.problem {
            return format!("could not be checked: {problem}");
        }
        if !self.digest_matches {
            return "the document has been changed since it was signed".to_string();
        }
        if !self.signature_valid {
            return "the signature does not match its certificate".to_string();
        }
        let who = self
            .chain
            .first()
            .map(|certificate| certificate.subject.clone())
            .unwrap_or_else(|| "an unnamed signer".to_string());
        let scope = if self.covers_whole_document {
            "the whole document"
        } else {
            "an earlier revision of this document"
        };
        let trust = match self
            .chain
            .first()
            .map(|certificate| certificate.self_signed)
        {
            Some(true) => " The certificate vouches for itself, so who signed is unconfirmed.",
            _ => " Whether to trust the issuer is for you to decide.",
        };
        format!("signed by {who}, and {scope} is unchanged since.{trust}")
    }
}

// ---------------------------------------------------------------------------
// Signing
// ---------------------------------------------------------------------------

/// Sign `bytes`, returning the signed file.
///
/// The original bytes are the start of the result, unchanged: everything the
/// signature needs is appended. That is what lets the signature cover them.
pub fn sign_pdf(
    bytes: &[u8],
    password: &str,
    identity: &SigningIdentity,
    options: &SignatureOptions,
) -> Result<Vec<u8>> {
    let document = PdfDocument::parse_with_password(bytes, password)?;
    ensure_incremental_source(&document)?;

    let catalog_id = document
        .trailer
        .get("Root")
        .and_then(Object::as_reference)
        .ok_or_else(|| CoreError::Encode("this PDF's catalogue is not an object".to_string()))?;
    let mut catalog = document
        .catalog()
        .cloned()
        .ok_or_else(|| CoreError::Encode("this PDF has no catalogue".to_string()))?;

    let existing = existing_signature_fields(&document);
    if options.certification.is_some() {
        if !existing.is_empty() {
            return Err(CoreError::Encode(
                "this document is already signed, and a certifying signature has to be the first one. Sign it as an approval instead".to_string(),
            ));
        }
        if document_is_certified(&document, &catalog) {
            return Err(CoreError::Encode(
                "this document already carries a certifying signature, and a PDF may only have one"
                    .to_string(),
            ));
        }
    }

    let mut next = document.max_object_number().saturating_add(1);
    let mut objects: Vec<(ObjectId, Object)> = Vec::new();
    let signature_id = take_id(&mut next)?;
    let field_id = take_id(&mut next)?;

    // ----------------------------------------------------------- the widget
    let mut field = Dictionary::new();
    field.set("Type", Object::Name("Annot".to_string()));
    field.set("Subtype", Object::Name("Widget".to_string()));
    field.set("FT", Object::Name("Sig".to_string()));
    field.set("V", Object::Reference(signature_id));
    let field_name = options
        .field_name
        .clone()
        .unwrap_or_else(|| format!("Signature{}", existing.len() + 1));
    if existing.iter().any(|name| name == &field_name) {
        return Err(CoreError::Encode(format!(
            "this document already has a signature field called {field_name:?}"
        )));
    }
    field.set("T", super::annot::text_string(&field_name));
    // Print, and locked against being edited or deleted through a reader's
    // interface, which is what every signature widget carries.
    field.set("F", Object::Integer(132));

    let fonts = FontSet::new();
    let save_fonts = SaveFonts::new(&fonts);
    let mut fallback_font_key: Option<String> = None;

    match options.appearance.as_ref() {
        None => {
            // An invisible signature is a widget with no area. Readers show it
            // in the signature panel and draw nothing on the page.
            field.set(
                "Rect",
                Object::Array(vec![
                    Object::Integer(0),
                    Object::Integer(0),
                    Object::Integer(0),
                    Object::Integer(0),
                ]),
            );
        }
        Some(appearance) => {
            let page_list = pages(&document);
            let page = page_list
                .get(appearance.page_index as usize)
                .ok_or_else(|| {
                    CoreError::Encode(format!(
                        "this document has {} pages, so there is no page {}",
                        page_list.len(),
                        appearance.page_index + 1
                    ))
                })?;
            let page_id = page.id.ok_or_else(|| {
                CoreError::Encode(
                    "that page is not an object and cannot carry a signature".to_string(),
                )
            })?;
            let [x0, y0, x1, y1] = appearance.rect;
            let (left, right) = (x0.min(x1), x0.max(x1));
            let (bottom, top) = (y0.min(y1), y0.max(y1));
            if right - left < 1.0 || top - bottom < 1.0 {
                return Err(CoreError::Encode(
                    "a visible signature needs somewhere to be drawn, and its box is empty"
                        .to_string(),
                ));
            }

            let text = appearance
                .text
                .clone()
                .unwrap_or_else(|| default_appearance_text(identity, options));
            super::annot::validate_drawn_text(&text, &fonts)?;

            let (stream, key) =
                appearance_stream(&text, right - left, top - bottom, &save_fonts, &fonts)?;
            fallback_font_key = key;
            let appearance_id = take_id(&mut next)?;
            objects.push((appearance_id, Object::Stream(stream)));

            field.set(
                "Rect",
                Object::Array(
                    [left, bottom, right, top]
                        .into_iter()
                        .map(Object::Real)
                        .collect(),
                ),
            );
            field.set("P", Object::Reference(page_id));
            let mut normal = Dictionary::new();
            normal.set("N", Object::Reference(appearance_id));
            field.set("AP", Object::Dictionary(normal));

            // The widget joins the page's annotations. Everything already
            // there is kept: this is an append, not a replacement.
            let mut page_dict = page.dict.clone();
            let mut annots = match page_dict.get("Annots") {
                Some(Object::Array(items)) => items.clone(),
                Some(reference @ Object::Reference(_)) => document
                    .resolve(reference)
                    .as_array()
                    .map(<[Object]>::to_vec)
                    .unwrap_or_default(),
                _ => Vec::new(),
            };
            annots.push(Object::Reference(field_id));
            page_dict.set("Annots", Object::Array(annots));
            objects.push((page_id, Object::Dictionary(page_dict)));
        }
    }
    objects.push((field_id, Object::Dictionary(field)));

    // ------------------------------------------------- the signature itself
    let signing_time = match options.signing_time {
        Some(seconds) => seconds,
        None => {
            // A signature with no time is worse than one with an approximate
            // time, but inventing 1970 would be worse than either.
            Utc::now().map(|_| unix_now()).ok_or_else(|| {
                CoreError::Encode(
                    "this device's clock is not set, so a signature cannot be dated".to_string(),
                )
            })?
        }
    };

    let reserve = contents_reserve(identity, signing_time)?;
    let mut signature = Dictionary::new();
    signature.set("Type", Object::Name("Sig".to_string()));
    signature.set("Filter", Object::Name("Adobe.PPKLite".to_string()));
    signature.set("SubFilter", Object::Name("adbe.pkcs7.detached".to_string()));
    // Order matters only in that both placeholders must be findable inside
    // this object, and `Dictionary` keeps insertion order.
    signature.set(
        "ByteRange",
        Object::Array(vec![
            Object::Integer(0),
            Object::Integer(BYTE_RANGE_PLACEHOLDER),
            Object::Integer(BYTE_RANGE_PLACEHOLDER),
            Object::Integer(BYTE_RANGE_PLACEHOLDER),
        ]),
    );
    signature.set(
        "Contents",
        Object::String(vec![0u8; reserve], StringFormat::Hex),
    );
    signature.set(
        "M",
        Object::String(pdf_date(signing_time).into_bytes(), StringFormat::Literal),
    );
    let signer_name = options
        .name
        .clone()
        .unwrap_or_else(|| subject_common_name(identity.certificate()));
    signature.set("Name", super::annot::text_string(&signer_name));
    for (key, value) in [
        ("Reason", options.reason.as_deref()),
        ("Location", options.location.as_deref()),
        ("ContactInfo", options.contact_info.as_deref()),
    ] {
        if let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) {
            signature.set(key, super::annot::text_string(value));
        }
    }
    if let Some(level) = options.certification {
        signature.set(
            "Reference",
            Object::Array(vec![Object::Dictionary(doc_mdp_reference(level))]),
        );
    }

    // --------------------------------------------------------- the catalogue
    let mut acroform = match catalog.get("AcroForm") {
        Some(value) => document
            .resolve(value)
            .as_dict()
            .cloned()
            .unwrap_or_default(),
        None => Dictionary::new(),
    };
    let mut fields = match acroform.get("Fields") {
        Some(value) => document
            .resolve(value)
            .as_array()
            .map(<[Object]>::to_vec)
            .unwrap_or_default(),
        None => Vec::new(),
    };
    fields.push(Object::Reference(field_id));
    acroform.set("Fields", Object::Array(fields));
    // 1 = the document holds signature fields, 2 = they must be appended to
    // rather than rewritten. A reader that rewrites would break the signature.
    acroform.set("SigFlags", Object::Integer(3));
    if let Some(key) = fallback_font_key.clone() {
        // A fallback face in an appearance needs a name in the form's default
        // resources as well, or a reader that rebuilds appearances loses it.
        let _ = key;
    }
    catalog.set("AcroForm", Object::Dictionary(acroform));
    if let Some(_level) = options.certification {
        let mut perms = match catalog.get("Perms") {
            Some(value) => document
                .resolve(value)
                .as_dict()
                .cloned()
                .unwrap_or_default(),
            None => Dictionary::new(),
        };
        perms.set("DocMDP", Object::Reference(signature_id));
        catalog.set("Perms", Object::Dictionary(perms));
    }
    objects.push((catalog_id, Object::Dictionary(catalog)));

    // The signature dictionary goes last so that nothing written after it can
    // change its length.
    objects.push((signature_id, Object::Dictionary(signature)));

    // The fonts an appearance drew through, if any.
    let (font_ids, font_objects) = save_fonts.write(&mut next)?;
    for object in font_objects {
        objects.push(object);
    }
    if let Some(key) = fallback_font_key {
        let id = font_ids.get(&key).copied().ok_or_else(|| {
            CoreError::Encode("internal error: a signature's font was not written".to_string())
        })?;
        // Patch the appearance's resources now that the face has a number.
        for (_, object) in objects.iter_mut() {
            let Object::Stream(stream) = object else {
                continue;
            };
            let Some(Object::Dictionary(resources)) = stream.dict.get("Resources").cloned() else {
                continue;
            };
            let Some(Object::Dictionary(mut table)) = resources.get("Font").cloned() else {
                continue;
            };
            if table.contains(EMBEDDED_FONT) {
                table.set(EMBEDDED_FONT, Object::Reference(id));
                let mut resources = resources;
                resources.set("Font", Object::Dictionary(table));
                stream.dict.set("Resources", Object::Dictionary(resources));
            }
        }
    }

    // ------------------------------------------------------------ write it
    let (mut out, spans) = append_objects_located(&document, bytes, objects)?;
    let span = spans
        .iter()
        .find(|(id, _)| *id == signature_id)
        .map(|(_, range)| range.clone())
        .ok_or_else(|| {
            CoreError::Encode("internal error: the signature was not written".to_string())
        })?;

    let contents = locate_delimited(&out, span.clone(), b"/Contents", b'<', b'>')?;
    let byte_range = locate_delimited(&out, span, b"/ByteRange", b'[', b']')?;

    // `/ByteRange [0 a b c]`: everything up to the opening angle bracket of
    // `/Contents`, then everything from just after its closing one.
    let first_len = contents.start;
    let second_start = contents.end;
    let second_len = out.len() - second_start;
    write_byte_range(&mut out, byte_range, first_len, second_start, second_len)?;

    let mut digest = Sha256::new();
    digest.update(&out[..first_len]);
    digest.update(&out[second_start..]);
    let digest = digest.finalize();

    let cms = build_signed_data(identity, &digest, signing_time)?;
    // `contents` spans `<` … `>`, so the hex itself is the inside of it.
    let room = (contents.end - contents.start - 2) / 2;
    if cms.len() > room {
        return Err(CoreError::Encode(format!(
            "internal error: the signature needs {} bytes but {room} were reserved",
            cms.len()
        )));
    }
    write_hex_in_place(&mut out, contents.start + 1, &cms, room);

    Ok(out)
}

/// The exact number of bytes to reserve for `/Contents`.
///
/// Measured rather than guessed: the CMS is built once against a digest of the
/// right shape, which fixes every length in it except the few that a margin
/// covers. Reserving a fixed 16 KB would work too and would waste most of it in
/// every signed file.
fn contents_reserve(identity: &SigningIdentity, signing_time: u64) -> Result<usize> {
    let sample = build_signed_data(identity, &[0u8; 32], signing_time)?;
    Ok(sample.len() + CONTENTS_MARGIN)
}

fn take_id(next: &mut u32) -> Result<ObjectId> {
    let id = *next;
    *next = next
        .checked_add(1)
        .ok_or_else(|| CoreError::Encode("this PDF has no object numbers left".to_string()))?;
    Ok((id, 0))
}

fn unix_now() -> u64 {
    // `Utc::now` has already been asked whether the clock is set; this converts
    // the same instant back to seconds through the same civil arithmetic.
    let now = Utc::now().unwrap_or(Utc {
        year: 1970,
        month: 1,
        day: 1,
        hour: 0,
        minute: 0,
        second: 0,
    });
    let days = Utc::to_days(now.year, now.month as i64, now.day as i64);
    (days.max(0) as u64) * 86_400
        + u64::from(now.hour) * 3_600
        + u64::from(now.minute) * 60
        + u64::from(now.second)
}

fn pdf_date(seconds: u64) -> String {
    let time = Utc::from_unix_seconds(seconds);
    format!(
        "D:{:04}{:02}{:02}{:02}{:02}{:02}Z",
        time.year, time.month, time.day, time.hour, time.minute, time.second
    )
}

/// The `/DocMDP` reference a certifying signature carries.
fn doc_mdp_reference(level: CertificationLevel) -> Dictionary {
    let mut parameters = Dictionary::new();
    parameters.set("Type", Object::Name("TransformParams".to_string()));
    parameters.set("P", Object::Integer(level.permission()));
    parameters.set("V", Object::Name("1.2".to_string()));

    let mut reference = Dictionary::new();
    reference.set("Type", Object::Name("SigRef".to_string()));
    reference.set("TransformMethod", Object::Name("DocMDP".to_string()));
    reference.set("TransformParams", Object::Dictionary(parameters));
    reference.set("DigestMethod", Object::Name("SHA256".to_string()));
    reference
}

fn subject_common_name(certificate: &Certificate) -> String {
    let subject = certificate.tbs_certificate.subject.to_string();
    // An RFC 4514 name reads most-specific first, so the common name is at the
    // front when one is present.
    subject
        .split(',')
        .find_map(|part| part.trim().strip_prefix("CN=").map(str::to_string))
        .unwrap_or(subject)
}

fn default_appearance_text(identity: &SigningIdentity, options: &SignatureOptions) -> String {
    let name = options
        .name
        .clone()
        .unwrap_or_else(|| subject_common_name(identity.certificate()));
    let mut lines = vec![format!("Signed by {name}")];
    if let Some(reason) = options
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|reason| !reason.is_empty())
    {
        lines.push(reason.to_string());
    }
    if let Some(location) = options
        .location
        .as_deref()
        .map(str::trim)
        .filter(|location| !location.is_empty())
    {
        lines.push(location.to_string());
    }
    if let Some(seconds) = options.signing_time {
        lines.push(Utc::from_unix_seconds(seconds).iso8601());
    } else if let Some(now) = Utc::now() {
        lines.push(now.iso8601());
    }
    lines.join("\n")
}

/// The Form XObject a visible signature draws.
///
/// Returns the stream and, when the text needed a face the standard fourteen
/// do not have, that face's key so the save can install it.
fn appearance_stream(
    text: &str,
    width: f64,
    height: f64,
    save_fonts: &SaveFonts<'_>,
    fonts: &FontSet,
) -> Result<(Stream, Option<String>)> {
    let font = if Font::helvetica_win_ansi().covers(text) {
        AppearanceFont::Standard
    } else {
        match fonts.for_text(&text.replace(['\n', '\r'], "")) {
            Some(face) => AppearanceFont::Embedded(face, save_fonts),
            None => AppearanceFont::Standard,
        }
    };

    // Size the type to the box rather than fixing it: a signature is placed by
    // dragging a rectangle, and text that overflows it looks broken.
    const PADDING: f64 = 3.0;
    let available = (width - PADDING * 2.0).max(1.0);
    let mut size = 10.0_f64;
    let mut lines;
    loop {
        lines = wrap(&font, text, size, available)?;
        let needed = lines.len() as f64 * size * 1.2 + PADDING * 2.0;
        if needed <= height || size <= 4.0 {
            break;
        }
        size -= 0.5;
    }

    let mut content = Content::default();
    content.raw("q\n");
    // A hairline frame, so the signature reads as a block rather than as text
    // that happens to be on the page.
    content.raw("0.35 w\n0.25 0.25 0.25 RG\n");
    content.raw(&format!(
        "{} {} {} {} re\nS\n",
        pdf_number(0.2),
        pdf_number(0.2),
        pdf_number(width - 0.4),
        pdf_number(height - 0.4)
    ));
    content.raw("0 0 0 rg\n");
    content.raw("BT\n");
    content.raw(&format!(
        "/{} {} Tf\n{} TL\n",
        font.resource(),
        pdf_number(size),
        pdf_number(size * 1.2)
    ));
    let mut baseline = height - PADDING - size * 0.85;
    for line in &lines {
        if baseline < -size {
            break;
        }
        content.raw(&format!(
            "1 0 0 1 {} {} Tm\n",
            pdf_number(PADDING),
            pdf_number(baseline)
        ));
        content.string(&font.encode(line)?);
        content.raw(" Tj\n");
        baseline -= size * 1.2;
    }
    content.raw("ET\nQ\n");

    let mut table = Dictionary::new();
    let key = match &font {
        AppearanceFont::Standard => {
            table.set(STANDARD_FONT, standard_font_dict());
            None
        }
        AppearanceFont::Embedded(face, _) => {
            // Filled in once the save knows the face's object number.
            table.set(EMBEDDED_FONT, Object::Null);
            Some(face.key())
        }
    };
    let mut resources = Dictionary::new();
    resources.set("Font", Object::Dictionary(table));

    let raw = content.into_bytes();
    let mut dict = Dictionary::new();
    dict.set("Type", Object::Name("XObject".to_string()));
    dict.set("Subtype", Object::Name("Form".to_string()));
    dict.set(
        "BBox",
        Object::Array(vec![
            Object::Integer(0),
            Object::Integer(0),
            Object::Real(width),
            Object::Real(height),
        ]),
    );
    dict.set("Resources", Object::Dictionary(resources));
    dict.set("Length", Object::Integer(raw.len() as i64));
    Ok((Stream { dict, raw }, key))
}

// ---------------------------------------------------------------------------
// Patching the placeholders
// ---------------------------------------------------------------------------

/// Where a dictionary value delimited by `open`/`close` sits inside `span`.
///
/// The returned range includes both delimiters, which is exactly what
/// `/ByteRange` has to describe for `/Contents`.
fn locate_delimited(
    bytes: &[u8],
    span: core::ops::Range<usize>,
    key: &[u8],
    open: u8,
    close: u8,
) -> Result<core::ops::Range<usize>> {
    let slice = &bytes[span.clone()];
    let at = find(slice, key).ok_or_else(|| {
        CoreError::Encode(format!(
            "internal error: a signature was written without {}",
            String::from_utf8_lossy(key)
        ))
    })?;
    let start = slice[at..]
        .iter()
        .position(|byte| *byte == open)
        .map(|offset| at + offset)
        .ok_or_else(|| {
            CoreError::Encode("internal error: a signature's placeholder is malformed".to_string())
        })?;
    let end = slice[start..]
        .iter()
        .position(|byte| *byte == close)
        .map(|offset| start + offset + 1)
        .ok_or_else(|| {
            CoreError::Encode("internal error: a signature's placeholder is malformed".to_string())
        })?;
    Ok(span.start + start..span.start + end)
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// Overwrite the `/ByteRange` placeholder with the real numbers.
///
/// Every number is padded back to the placeholder's width with spaces, because
/// a shorter array would pull every following byte back and invalidate the
/// digest that is about to be taken over them.
fn write_byte_range(
    out: &mut [u8],
    span: core::ops::Range<usize>,
    first_len: usize,
    second_start: usize,
    second_len: usize,
) -> Result<()> {
    let mut text = String::from("[0 ");
    for value in [first_len, second_start, second_len] {
        if value > BYTE_RANGE_PLACEHOLDER as usize {
            return Err(CoreError::Encode(
                "this PDF is too large to sign: it is over ten gigabytes".to_string(),
            ));
        }
        text.push_str(&format!("{value:<width$} ", width = BYTE_RANGE_DIGITS));
    }
    // Replace the trailing separator with the closing bracket.
    text.pop();
    text.push(']');

    let width = span.end - span.start;
    if text.len() != width {
        return Err(CoreError::Encode(format!(
            "internal error: a signature's byte range is {} bytes where {width} were reserved",
            text.len()
        )));
    }
    out[span].copy_from_slice(text.as_bytes());
    Ok(())
}

/// Write `data` as uppercase hex at `at`, zero-padded out to `room` bytes.
///
/// The padding is what a reader skips: DER carries its own length, so the zeros
/// after the structure are never looked at. It is there so the file's length
/// does not depend on how long this particular signature turned out to be.
fn write_hex_in_place(out: &mut [u8], at: usize, data: &[u8], room: usize) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    for (index, byte) in data.iter().enumerate() {
        out[at + index * 2] = HEX[usize::from(byte >> 4)];
        out[at + index * 2 + 1] = HEX[usize::from(byte & 0x0f)];
    }
    for index in data.len()..room {
        out[at + index * 2] = b'0';
        out[at + index * 2 + 1] = b'0';
    }
}

// ---------------------------------------------------------------------------
// CMS
// ---------------------------------------------------------------------------

/// `ESSCertIDv2`, with the hash algorithm left at its SHA-256 default.
#[derive(Sequence)]
struct EssCertIdV2 {
    cert_hash: OctetString,
}

/// `SigningCertificateV2` (RFC 5035), the attribute that pins the signature to
/// one certificate.
#[derive(Sequence)]
struct SigningCertificateV2 {
    certs: Vec<EssCertIdV2>,
}

fn sha256_algorithm() -> AlgorithmIdentifierOwned {
    AlgorithmIdentifierOwned {
        oid: ID_SHA_256,
        // Absent, not NULL. Both are seen in the wild; RFC 5754 says to omit
        // it, and a verifier that re-derives the attribute compares bytes.
        parameters: None,
    }
}

fn attribute(oid: ObjectIdentifier, value: Vec<u8>) -> Result<Attribute> {
    let any = Any::from_der(&value)
        .map_err(|error| CoreError::Encode(format!("could not build a signature: {error}")))?;
    let values = SetOfVec::<AttributeValue>::try_from(vec![any])
        .map_err(|error| CoreError::Encode(format!("could not build a signature: {error}")))?;
    Ok(Attribute { oid, values })
}

/// Build the detached `SignedData` over `digest`.
fn build_signed_data(
    identity: &SigningIdentity,
    digest: &[u8],
    signing_time: u64,
) -> Result<Vec<u8>> {
    let certificate = identity.certificate();
    let certificate_der = certificate
        .to_der()
        .map_err(|error| CoreError::Encode(format!("could not read the certificate: {error}")))?;

    // ------------------------------------------------- the signed attributes
    let content_type = attribute(
        ID_CONTENT_TYPE,
        ID_DATA
            .to_der()
            .map_err(|error| CoreError::Encode(format!("could not build a signature: {error}")))?,
    )?;
    let message_digest = attribute(
        ID_MESSAGE_DIGEST,
        OctetString::new(digest.to_vec())
            .and_then(|octets| octets.to_der())
            .map_err(|error| CoreError::Encode(format!("could not build a signature: {error}")))?,
    )?;
    let signing_time_attribute = attribute(
        ID_SIGNING_TIME,
        UtcTime::from_unix_duration(core::time::Duration::from_secs(signing_time))
            .and_then(|time| time.to_der())
            .map_err(|error| CoreError::Encode(format!("could not date the signature: {error}")))?,
    )?;
    let signing_certificate = attribute(
        ID_SIGNING_CERTIFICATE_V2,
        SigningCertificateV2 {
            certs: vec![EssCertIdV2 {
                cert_hash: OctetString::new(Sha256::digest(&certificate_der).to_vec()).map_err(
                    |error| CoreError::Encode(format!("could not build a signature: {error}")),
                )?,
            }],
        }
        .to_der()
        .map_err(|error| CoreError::Encode(format!("could not build a signature: {error}")))?,
    )?;

    // `SetOfVec` sorts by DER encoding, which is what a SET OF requires and
    // what a verifier re-derives when it checks the signature.
    let signed_attrs = SetOfVec::try_from(vec![
        content_type,
        message_digest,
        signing_time_attribute,
        signing_certificate,
    ])
    .map_err(|error| CoreError::Encode(format!("could not build a signature: {error}")))?;

    // The signature covers the attributes encoded as a plain SET OF, not as the
    // `[0] IMPLICIT` form they appear in inside the `SignerInfo`. Getting this
    // wrong produces a signature that is well-formed and verifies nowhere.
    let signed_bytes = signed_attrs
        .to_der()
        .map_err(|error| CoreError::Encode(format!("could not build a signature: {error}")))?;
    let (signature, signature_algorithm) = identity.key().sign(&signed_bytes)?;

    // ------------------------------------------------------------ assemble
    let signer = SignerInfo {
        version: CmsVersion::V1,
        sid: SignerIdentifier::IssuerAndSerialNumber(IssuerAndSerialNumber {
            issuer: certificate.tbs_certificate.issuer.clone(),
            serial_number: certificate.tbs_certificate.serial_number.clone(),
        }),
        digest_alg: sha256_algorithm(),
        signed_attrs: Some(signed_attrs),
        signature_algorithm,
        signature: OctetString::new(signature)
            .map_err(|error| CoreError::Encode(format!("could not build a signature: {error}")))?,
        unsigned_attrs: None,
    };

    let certificates = SetOfVec::try_from(
        identity
            .chain()
            .iter()
            .map(|certificate| CertificateChoices::Certificate(certificate.clone()))
            .collect::<Vec<_>>(),
    )
    .map_err(|error| CoreError::Encode(format!("could not build a signature: {error}")))?;

    let signed_data = SignedData {
        version: CmsVersion::V1,
        digest_algorithms: SetOfVec::try_from(vec![sha256_algorithm()])
            .map_err(|error| CoreError::Encode(format!("could not build a signature: {error}")))?,
        encap_content_info: EncapsulatedContentInfo {
            econtent_type: ID_DATA,
            // Detached: what was signed is the PDF, not anything carried here.
            econtent: None,
        },
        certificates: Some(CertificateSet(certificates)),
        crls: None,
        signer_infos: SignerInfos(
            SetOfVec::try_from(vec![signer]).map_err(|error| {
                CoreError::Encode(format!("could not build a signature: {error}"))
            })?,
        ),
    };

    let content_info = ContentInfo {
        content_type: ID_SIGNED_DATA,
        content: Any::encode_from(&signed_data)
            .map_err(|error| CoreError::Encode(format!("could not build a signature: {error}")))?,
    };
    content_info
        .to_der()
        .map_err(|error| CoreError::Encode(format!("could not build a signature: {error}")))
}

// ---------------------------------------------------------------------------
// Reading the document's signature fields
// ---------------------------------------------------------------------------

fn existing_signature_fields(document: &PdfDocument) -> Vec<String> {
    let Some(catalog) = document.catalog() else {
        return Vec::new();
    };
    let Some(acroform) = catalog.get("AcroForm").map(|value| document.resolve(value)) else {
        return Vec::new();
    };
    let Some(fields) = acroform
        .as_dict()
        .and_then(|dict| dict.get("Fields"))
        .map(|value| document.resolve(value))
    else {
        return Vec::new();
    };
    let Some(items) = fields.as_array() else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| document.resolve(item).as_dict().cloned())
        .filter(|dict| matches!(dict.get("FT"), Some(Object::Name(kind)) if kind == "Sig"))
        .filter_map(|dict| {
            dict.get("T")
                .and_then(Object::as_bytes)
                .and_then(super::annot::read_text_string)
        })
        .collect()
}

fn document_is_certified(document: &PdfDocument, catalog: &Dictionary) -> bool {
    catalog
        .get("Perms")
        .map(|value| document.resolve(value))
        .and_then(|value| value.as_dict().cloned())
        .map(|perms| perms.contains("DocMDP"))
        .unwrap_or(false)
}

// ---------------------------------------------------------------------------
// Verifying
// ---------------------------------------------------------------------------

/// Check every signature in `bytes`, in the order the document lists them.
///
/// A document with no signatures returns an empty list rather than an error:
/// "not signed" is an answer, not a failure.
///
/// One signature failing never stops the others being reported. A reader has to
/// be able to say "the first signature holds and the second does not", which is
/// exactly what a signed document that was then edited and signed again looks
/// like.
pub fn verify_pdf_signatures(bytes: &[u8], password: &str) -> Result<Vec<SignatureVerification>> {
    let document = PdfDocument::parse_with_password(bytes, password)?;
    let mut out = Vec::new();
    for field in signature_fields(&document) {
        out.push(verify_one(&document, bytes, &field));
    }
    Ok(out)
}

/// One signature field, with whatever the document says about it.
struct SignatureField {
    name: Option<String>,
    signature: Dictionary,
    page_index: Option<u32>,
    /// The signature's object number, which rises with each incremental
    /// update and so orders signatures by when they were made.
    order: u32,
}

/// Every signature field, from the form and from the pages.
///
/// Both are consulted because a widget can sit on a page without being listed
/// in `/AcroForm /Fields`, which is malformed, and which happens. A signature
/// that exists but is not reported is the one failure mode this must not have.
fn signature_fields(document: &PdfDocument) -> Vec<SignatureField> {
    let mut out: Vec<SignatureField> = Vec::new();
    let mut seen: Vec<ObjectId> = Vec::new();

    fn take(
        out: &mut Vec<SignatureField>,
        seen: &mut Vec<ObjectId>,
        document: &PdfDocument,
        value: &Object,
        page_index: Option<u32>,
    ) {
        if let Some(id) = value.as_reference() {
            if seen.contains(&id) {
                return;
            }
            seen.push(id);
        }
        let Some(dict) = document.resolve(value).as_dict().cloned() else {
            return;
        };
        if !matches!(dict.get("FT"), Some(Object::Name(kind)) if kind == "Sig") {
            return;
        }
        let Some(signature) = dict
            .get("V")
            .map(|value| document.resolve(value))
            .and_then(|value| value.as_dict().cloned())
        else {
            // A signature *field* with nothing in it: a place for a signature,
            // not one. Reporting it as a broken signature would be wrong.
            return;
        };
        let name = dict
            .get("T")
            .and_then(Object::as_bytes)
            .and_then(super::annot::read_text_string);
        // A widget with no area is an invisible signature, whatever page it is
        // attached to.
        let visible = dict
            .get("Rect")
            .map(|value| document.resolve(value))
            .and_then(|value| value.as_array().map(<[Object]>::to_vec))
            .map(|values| {
                let numbers: Vec<f64> = values.iter().filter_map(Object::as_f64).collect();
                numbers.len() == 4
                    && ((numbers[2] - numbers[0]).abs() > 0.5
                        || (numbers[3] - numbers[1]).abs() > 0.5)
            })
            .unwrap_or(false);
        out.push(SignatureField {
            name,
            signature,
            page_index: if visible { page_index } else { None },
            order: dict
                .get("V")
                .and_then(Object::as_reference)
                .map(|(number, _)| number)
                .unwrap_or(u32::MAX),
        });
    }

    // The pages come first, and that order matters: a widget reached through
    // a page knows which page it is on, and one reached through the form does
    // not. Taking the form first would mark every visible signature invisible.
    for page in pages(document) {
        let Some(annots) = page.dict.get("Annots").cloned() else {
            continue;
        };
        let Some(items) = document.resolve(&annots).as_array().map(<[Object]>::to_vec) else {
            continue;
        };
        for item in &items {
            take(&mut out, &mut seen, document, item, Some(page.index as u32));
        }
    }
    if let Some(catalog) = document.catalog() {
        if let Some(fields) = catalog
            .get("AcroForm")
            .map(|value| document.resolve(value))
            .and_then(|value| value.as_dict().cloned())
            .and_then(|form| form.get("Fields").cloned())
        {
            if let Some(items) = document.resolve(&fields).as_array().map(<[Object]>::to_vec) {
                for item in &items {
                    take(&mut out, &mut seen, document, item, None);
                }
            }
        }
    }
    // Back into the order the document lists them, which is the order they
    // were signed in: the pages pass alone would order by page, and a second
    // signature on page one would come before a first on page two.
    out.sort_by_key(|field| field.order);
    out
}

fn text_field(dict: &Dictionary, key: &str) -> Option<String> {
    dict.get(key)
        .and_then(Object::as_bytes)
        .and_then(super::annot::read_text_string)
}

fn verify_one(
    document: &PdfDocument,
    bytes: &[u8],
    field: &SignatureField,
) -> SignatureVerification {
    let signature = &field.signature;
    let mut result = SignatureVerification {
        field_name: field.name.clone(),
        name: text_field(signature, "Name"),
        reason: text_field(signature, "Reason"),
        location: text_field(signature, "Location"),
        contact_info: text_field(signature, "ContactInfo"),
        claimed_time: signature
            .get("M")
            .and_then(Object::as_bytes)
            .and_then(read_pdf_date),
        signed_time: None,
        chain: Vec::new(),
        digest_matches: false,
        signature_valid: false,
        covers_whole_document: false,
        page_index: field.page_index,
        certification: certification_of(document, signature),
        problem: None,
    };
    if let Err(error) = check(bytes, signature, &mut result) {
        result.problem = Some(error.to_string());
    }
    result
}

/// What a `/DocMDP` reference on this signature permits, if it has one.
fn certification_of(document: &PdfDocument, signature: &Dictionary) -> Option<CertificationLevel> {
    let references = signature
        .get("Reference")
        .map(|value| document.resolve(value))?
        .as_array()
        .map(<[Object]>::to_vec)?;
    for reference in &references {
        let Some(dict) = document.resolve(reference).as_dict().cloned() else {
            continue;
        };
        if !matches!(dict.get("TransformMethod"), Some(Object::Name(name)) if name == "DocMDP") {
            continue;
        }
        let permission = dict
            .get("TransformParams")
            .map(|value| document.resolve(value))
            .and_then(|value| value.as_dict().cloned())
            .and_then(|params| params.get("P").and_then(Object::as_i64))
            .unwrap_or(2);
        return Some(match permission {
            1 => CertificationLevel::NoChangesAllowed,
            3 => CertificationLevel::FormFillingSignaturesAndAnnotations,
            _ => CertificationLevel::FormFillingAndSignatures,
        });
    }
    None
}

/// Read a `D:YYYYMMDDHHmmSS` date into ISO-8601.
///
/// The zone offset a PDF date may carry is deliberately ignored rather than
/// applied: the digits before it are the signer's local wall clock, and
/// pretending to convert them without knowing whether the offset was written
/// correctly invents precision.
fn read_pdf_date(raw: &[u8]) -> Option<String> {
    let text = core::str::from_utf8(raw).ok()?;
    let digits: String = text
        .trim_start_matches("D:")
        .chars()
        .take_while(|character| character.is_ascii_digit())
        .collect();
    if digits.len() < 8 {
        return None;
    }
    let part =
        |from: usize, len: usize| -> Option<u32> { digits.get(from..from + len)?.parse().ok() };
    Some(format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        part(0, 4)?,
        part(4, 2)?,
        part(6, 2)?,
        part(8, 2).unwrap_or(0),
        part(10, 2).unwrap_or(0),
        part(12, 2).unwrap_or(0),
    ))
}

/// The cryptography, filled into `result`.
fn check(bytes: &[u8], signature: &Dictionary, result: &mut SignatureVerification) -> Result<()> {
    if let Some(Object::Name(sub_filter)) = signature.get("SubFilter") {
        if sub_filter == "adbe.x509.rsa.sha1" {
            // A bare PKCS#1 signature with the certificate in `/Cert`,
            // deprecated since PDF 1.6. Saying so beats reporting it broken.
            return Err(CoreError::Encode(
                "this signature uses the obsolete adbe.x509.rsa.sha1 form, which OnePDF does not check"
                    .to_string(),
            ));
        }
    }

    let ranges = signature
        .get("ByteRange")
        .and_then(Object::as_array)
        .map(|values| values.iter().filter_map(Object::as_i64).collect::<Vec<_>>())
        .filter(|values| values.len() >= 4)
        .ok_or_else(|| {
            CoreError::Encode("this signature does not say what it covers".to_string())
        })?;
    let mut covered = Vec::new();
    for pair in ranges.chunks_exact(2) {
        let (start, len) = (pair[0], pair[1]);
        if start < 0 || len < 0 {
            return Err(CoreError::Encode(
                "this signature's byte range is not a range".to_string(),
            ));
        }
        let (start, len) = (start as usize, len as usize);
        let end = start.checked_add(len).ok_or_else(|| {
            CoreError::Encode("this signature's byte range overflows the file".to_string())
        })?;
        if end > bytes.len() {
            return Err(CoreError::Encode(
                "this signature covers bytes past the end of the file".to_string(),
            ));
        }
        covered.push(start..end);
    }
    // Everything after the last covered byte is either this signature's own hex
    // string or a revision appended afterwards. Trailing whitespace is not a
    // change anybody made on purpose.
    let last = covered.last().map(|range| range.end).unwrap_or(0);
    result.covers_whole_document = bytes[last..].iter().all(u8::is_ascii_whitespace);

    let contents = signature
        .get("Contents")
        .and_then(Object::as_bytes)
        .ok_or_else(|| CoreError::Encode("this signature holds nothing".to_string()))?;
    // The reserved room is zero-padded, so the structure ends where its own DER
    // length says it does rather than where the string does.
    let content_info = ContentInfo::from_der(trim_der(contents))
        .map_err(|error| CoreError::Encode(format!("this signature is unreadable: {error}")))?;
    if content_info.content_type != ID_SIGNED_DATA {
        return Err(CoreError::Encode(
            "this signature is not a CMS SignedData".to_string(),
        ));
    }
    let signed_data: SignedData = content_info
        .content
        .decode_as()
        .map_err(|error| CoreError::Encode(format!("this signature is unreadable: {error}")))?;

    let signer = signed_data
        .signer_infos
        .0
        .as_slice()
        .first()
        .ok_or_else(|| CoreError::Encode("this signature has no signer".to_string()))?;

    let certificates: Vec<Certificate> = signed_data
        .certificates
        .as_ref()
        .map(|set| {
            set.0
                .as_slice()
                .iter()
                .filter_map(|choice| match choice {
                    CertificateChoices::Certificate(certificate) => Some(certificate.clone()),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();

    let certificate = match &signer.sid {
        SignerIdentifier::IssuerAndSerialNumber(id) => certificates.iter().find(|candidate| {
            candidate.tbs_certificate.issuer == id.issuer
                && candidate.tbs_certificate.serial_number == id.serial_number
        }),
        // Matching on a subject key identifier means reading the extension off
        // each certificate; with one certificate, which is the overwhelming
        // case, the first is the signer's.
        SignerIdentifier::SubjectKeyIdentifier(_) => certificates.first(),
    }
    .cloned()
    .ok_or_else(|| {
        CoreError::Encode(
            "this signature does not carry the certificate it was made with".to_string(),
        )
    })?;

    // The signer's certificate first, then the rest of what travelled with it.
    let mut ordered = vec![certificate.clone()];
    ordered.extend(
        certificates
            .into_iter()
            .filter(|candidate| candidate != &certificate),
    );
    result.chain = ordered
        .iter()
        .filter_map(|candidate| describe_certificate(candidate).ok())
        .collect();

    let computed = digest_ranges(bytes, &covered, signer.digest_alg.oid)?;

    let signed_bytes = match &signer.signed_attrs {
        Some(attributes) => {
            let declared = attributes
                .as_slice()
                .iter()
                .find(|attribute| attribute.oid == ID_MESSAGE_DIGEST)
                .and_then(|attribute| attribute.values.as_slice().first())
                .and_then(|value| value.decode_as::<OctetString>().ok())
                .ok_or_else(|| {
                    CoreError::Encode(
                        "this signature does not say what digest it covers".to_string(),
                    )
                })?;
            result.digest_matches = declared.as_bytes() == computed.as_slice();
            result.signed_time = attributes
                .as_slice()
                .iter()
                .find(|attribute| attribute.oid == ID_SIGNING_TIME)
                .and_then(|attribute| attribute.values.as_slice().first())
                // `Time` is an ASN.1 CHOICE, so it is decoded from its
                // own bytes rather than through `decode_as`, which
                // only serves types with one fixed tag.
                .and_then(|value| value.to_der().ok())
                .and_then(|der| x509_cert::time::Time::from_der(&der).ok())
                .map(|time| Utc::from_unix_seconds(time.to_unix_duration().as_secs()).iso8601());
            // The signature covers the attributes as a plain SET OF, not as the
            // `[0] IMPLICIT` form they appear in inside the `SignerInfo`.
            attributes.to_der().map_err(|error| {
                CoreError::Encode(format!("this signature is unreadable: {error}"))
            })?
        }
        None => {
            // No signed attributes: the signature is over the content digest
            // itself, which is what the oldest documents do.
            result.digest_matches = true;
            computed.clone()
        }
    };

    result.signature_valid = verify_signature(
        &certificate,
        &signer.signature_algorithm,
        &signed_bytes,
        signer.signature.as_bytes(),
    );
    Ok(())
}

/// The DER at the front of `contents`, without the reserved zero padding.
///
/// A signature dictionary's `/Contents` is a fixed-size hex string whose tail is
/// padding: the writer could not know the exact length before it reserved the
/// room. Handing the padding to a DER parser makes it complain about trailing
/// data, so the outer structure's own length decides where it ends.
fn trim_der(contents: &[u8]) -> &[u8] {
    // A SEQUENCE: 0x30, then either a short length or 0x80|n followed by n
    // length bytes.
    let Some((&0x30, rest)) = contents.split_first() else {
        return contents;
    };
    let Some((&first, rest)) = rest.split_first() else {
        return contents;
    };
    let (length, header) = if first < 0x80 {
        (usize::from(first), 2)
    } else {
        let count = usize::from(first & 0x7f);
        if count == 0 || count > 4 || rest.len() < count {
            return contents;
        }
        let mut length = 0usize;
        for byte in &rest[..count] {
            length = (length << 8) | usize::from(*byte);
        }
        (length, 2 + count)
    };
    match header.checked_add(length) {
        Some(end) if end <= contents.len() => &contents[..end],
        _ => contents,
    }
}

/// Digest the covered ranges under whichever algorithm the signer named.
///
/// SHA-1 is accepted for *reading*: documents signed a decade ago exist, and a
/// reader that cannot look at them is not a reader. Nothing here writes one.
fn digest_ranges(
    bytes: &[u8],
    ranges: &[core::ops::Range<usize>],
    algorithm: ObjectIdentifier,
) -> Result<Vec<u8>> {
    fn run<D: Digest>(bytes: &[u8], ranges: &[core::ops::Range<usize>]) -> Vec<u8> {
        let mut digest = D::new();
        for range in ranges {
            digest.update(&bytes[range.clone()]);
        }
        digest.finalize().to_vec()
    }
    if algorithm == ID_SHA_256 {
        Ok(run::<Sha256>(bytes, ranges))
    } else if algorithm == const_oid::db::rfc5912::ID_SHA_384 {
        Ok(run::<sha2::Sha384>(bytes, ranges))
    } else if algorithm == const_oid::db::rfc5912::ID_SHA_512 {
        Ok(run::<sha2::Sha512>(bytes, ranges))
    } else if algorithm == const_oid::db::rfc5912::ID_SHA_1 {
        Ok(run::<sha1::Sha1>(bytes, ranges))
    } else {
        Err(CoreError::Encode(format!(
            "this signature uses digest {algorithm}, which OnePDF does not know"
        )))
    }
}

/// Check `signature` over `message` under the certificate's public key.
///
/// Returns `false` rather than erroring: a signature that does not verify is an
/// answer about the document, not a failure of the check.
fn verify_signature(
    certificate: &Certificate,
    algorithm: &AlgorithmIdentifierOwned,
    message: &[u8],
    signature: &[u8],
) -> bool {
    let Ok(spki) = certificate.tbs_certificate.subject_public_key_info.to_der() else {
        return false;
    };
    let oid = algorithm.oid;

    if oid == const_oid::db::rfc5912::ECDSA_WITH_SHA_256 {
        use p256::ecdsa::signature::Verifier;
        use p256::pkcs8::DecodePublicKey;
        let Ok(key) = p256::ecdsa::VerifyingKey::from_public_key_der(&spki) else {
            return false;
        };
        let Ok(parsed) = p256::ecdsa::DerSignature::try_from(signature) else {
            return false;
        };
        return key.verify(message, &parsed).is_ok();
    }

    use rsa::pkcs1v15::{Signature, VerifyingKey};
    use rsa::pkcs8::DecodePublicKey;
    use rsa::signature::Verifier;
    let Ok(key) = rsa::RsaPublicKey::from_public_key_der(&spki) else {
        return false;
    };
    let Ok(parsed) = Signature::try_from(signature) else {
        return false;
    };
    // `sha256WithRSAEncryption` and a bare `rsaEncryption` beside a separate
    // digest algorithm both appear in real files.
    if oid == const_oid::db::rfc5912::SHA_256_WITH_RSA_ENCRYPTION
        || oid == const_oid::db::rfc5912::RSA_ENCRYPTION
    {
        return VerifyingKey::<Sha256>::new(key)
            .verify(message, &parsed)
            .is_ok();
    }
    if oid == const_oid::db::rfc5912::SHA_384_WITH_RSA_ENCRYPTION {
        return VerifyingKey::<sha2::Sha384>::new(key)
            .verify(message, &parsed)
            .is_ok();
    }
    if oid == const_oid::db::rfc5912::SHA_512_WITH_RSA_ENCRYPTION {
        return VerifyingKey::<sha2::Sha512>::new(key)
            .verify(message, &parsed)
            .is_ok();
    }
    if oid == const_oid::db::rfc5912::SHA_1_WITH_RSA_ENCRYPTION {
        return VerifyingKey::<sha1::Sha1>::new(key)
            .verify(message, &parsed)
            .is_ok();
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_byte_range_keeps_its_width_however_small_the_numbers() {
        // A shorter array would pull the rest of the file back and break the
        // digest that is taken straight afterwards.
        let placeholder = "[0 9999999999 9999999999 9999999999]";
        let mut out = placeholder.as_bytes().to_vec();
        let width = out.len();
        write_byte_range(&mut out, 0..width, 7, 41, 3).expect("written");
        assert_eq!(out.len(), width);
        assert_eq!(
            String::from_utf8(out).expect("text"),
            "[0 7          41         3         ]"
        );
    }

    #[test]
    fn a_file_over_ten_gigabytes_is_refused_rather_than_mis_signed() {
        let mut out = b"[0 9999999999 9999999999 9999999999]".to_vec();
        let width = out.len();
        let error =
            write_byte_range(&mut out, 0..width, 20_000_000_000, 1, 1).expect_err("refused");
        assert!(error.to_string().contains("too large"), "{error}");
    }

    #[test]
    fn hex_is_written_uppercase_and_padded_to_the_room_reserved() {
        let mut out = vec![b'x'; 12];
        write_hex_in_place(&mut out, 0, &[0xde, 0xad], 6);
        assert_eq!(&out, b"DEAD00000000");
    }

    #[test]
    fn a_placeholder_is_found_by_its_key_and_includes_its_delimiters() {
        let bytes = b"9 0 obj\n<< /ByteRange [0 1 2 3] /Contents <ABCD> >>\nendobj\n";
        let span = 0..bytes.len();
        let contents =
            locate_delimited(bytes, span.clone(), b"/Contents", b'<', b'>').expect("found");
        assert_eq!(&bytes[contents.clone()], b"<ABCD>");
        let range = locate_delimited(bytes, span, b"/ByteRange", b'[', b']').expect("found");
        assert_eq!(&bytes[range], b"[0 1 2 3]");
    }

    #[test]
    fn a_pdf_date_is_written_the_way_the_format_asks() {
        assert_eq!(pdf_date(1_789_689_600), "D:20260918000000Z");
    }
}
