//! Explicit PDF protection management.
//!
//! Changing the encryption key cannot be an incremental update: old strings
//! and streams would remain ciphertext under the previous key while the newest
//! trailer advertised the new one. Protection management is therefore a named
//! full-file rewrite, like optimisation. It rewrites every loaded object from
//! Titan's lossless object graph and requires explicit consent before invalidating
//! byte-range signatures.

use std::collections::HashMap;

use super::crypt::{build_aes256_protection, Decryptor, PdfAuthentication, PdfPermissions};
use super::document::PdfDocument;
use super::object::{write_object, Dictionary, Object, ObjectId};
use crate::core::error::{CoreError, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfSecurityOptions {
    /// `None` removes encryption. `Some("")` keeps a document openable without
    /// prompting while an owner password can still apply advisory restrictions.
    pub user_password: Option<String>,
    /// Needed, and different from the user password, when `permissions`
    /// withholds anything: otherwise the user role could not be told apart from
    /// full authority, and a reader could lift the restrictions. With nothing
    /// withheld there is no policy to protect, so `None` (or the same password)
    /// means one password that both opens the file and changes its protection.
    pub owner_password: Option<String>,
    pub permissions: PdfPermissions,
    pub allow_signature_invalidation: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PdfSecurityInfo {
    pub encrypted: bool,
    pub authentication: Option<PdfAuthentication>,
    pub permissions: PdfPermissions,
}

pub fn pdf_security_info(bytes: &[u8], password: &str) -> Result<PdfSecurityInfo> {
    let document = PdfDocument::parse_with_password(bytes, password)?;
    let Some((authentication, permissions)) = document.security_access() else {
        return Ok(PdfSecurityInfo {
            encrypted: false,
            authentication: None,
            permissions: PdfPermissions::all(),
        });
    };
    Ok(PdfSecurityInfo {
        encrypted: true,
        authentication: Some(authentication),
        permissions,
    })
}

/// Set, change, or remove PDF Standard security-handler protection.
///
/// `current_password` may be either the user or owner password for reading, but
/// changing protection on an already-encrypted file requires its owner
/// password. A user password is enough to view the document, not to grant
/// itself capabilities the owner withheld.
pub fn rewrite_pdf_security(
    bytes: &[u8],
    current_password: &str,
    options: PdfSecurityOptions,
) -> Result<Vec<u8>> {
    validate_passwords(&options)?;
    let document = PdfDocument::parse_with_password(bytes, current_password)?;
    if document.recovered || document.last_xref_offset.is_none() {
        return Err(CoreError::Encode(
            "this PDF was recovered from damaged cross-reference data; rewriting its protection could discard objects the damaged index no longer reaches"
                .to_string(),
        ));
    }
    if document.is_encrypted()
        && document
            .security_access()
            .is_some_and(|(authentication, _)| authentication != PdfAuthentication::Owner)
    {
        return Err(CoreError::Encode(
            "changing or removing this PDF's protection requires its owner password; the user password can open the document but cannot replace the owner's policy"
                .to_string(),
        ));
    }
    if document
        .objects()
        .any(|(_, object)| has_explicit_crypt_filter(object))
    {
        return Err(CoreError::Encode(
            "this PDF uses an explicit /Crypt stream filter; changing its protection would require rewriting that filter's named policy, which Titan cannot yet do faithfully"
                .to_string(),
        ));
    }
    let signatures = signature_count(&document);
    if signatures != 0 && !options.allow_signature_invalidation {
        return Err(CoreError::Encode(format!(
            "changing this PDF's protection would invalidate {signatures} cryptographic signature(s); confirm signature invalidation explicitly or leave its protection unchanged"
        )));
    }

    let old_encrypt = document
        .trailer
        .get("Encrypt")
        .and_then(Object::as_reference);
    let mut objects: HashMap<ObjectId, Object> = document
        .objects()
        .map(|(id, object)| (id, object.clone()))
        .collect();
    if let Some(id) = old_encrypt {
        objects.remove(&id);
    }
    objects.retain(|_, object| {
        !matches!(
            object.as_dict().and_then(Dictionary::type_name),
            Some("ObjStm" | "XRef")
        )
    });

    let mut trailer = document.trailer.clone();
    trailer.remove("Encrypt");
    trailer.remove("Prev");
    trailer.remove("XRefStm");
    drop_usage_rights(&mut objects, &trailer);

    let encryption = match &options.user_password {
        None => None,
        Some(user_password) => {
            // One password, validated as allowed only when nothing is withheld.
            let owner_password = options.owner_password.as_deref().unwrap_or(user_password);
            let protection =
                build_aes256_protection(bytes, user_password, owner_password, options.permissions)?;
            let encrypt_id = object_after(document.max_object_number())?;
            objects.insert(encrypt_id, Object::Dictionary(protection.dictionary));
            trailer.set("Encrypt", Object::Reference(encrypt_id));
            Some((
                encrypt_id,
                Decryptor::aes256_rewrite(protection.file_key, options.permissions),
            ))
        }
    };

    let minimum_size = objects
        .keys()
        .map(|(number, _)| number.saturating_add(1))
        .max()
        .unwrap_or(1);
    let size = trailer
        .get("Size")
        .and_then(Object::as_i64)
        .and_then(|value| u32::try_from(value).ok())
        .unwrap_or(0)
        .max(minimum_size);
    trailer.set("Size", Object::Integer(size as i64));
    write_full_pdf(&document, objects, &mut trailer, encryption.as_ref())
}

fn has_explicit_crypt_filter(object: &Object) -> bool {
    let Some(stream) = object.as_stream() else {
        return false;
    };
    match stream.dict.get("Filter") {
        Some(Object::Name(name)) => name == "Crypt",
        Some(Object::Array(filters)) => filters
            .iter()
            .any(|filter| filter.as_name() == Some("Crypt")),
        _ => false,
    }
}

fn validate_passwords(options: &PdfSecurityOptions) -> Result<()> {
    let Some(user) = options.user_password.as_deref() else {
        if options.owner_password.is_some() {
            return Err(CoreError::Encode(
                "an owner password cannot be kept while PDF protection is removed; omit both passwords to remove protection"
                    .to_string(),
            ));
        }
        return Ok(());
    };
    match options.owner_password.as_deref() {
        None => one_password(user, &options.permissions),
        Some(owner) if owner == user => one_password(user, &options.permissions),
        Some("") => Err(CoreError::Encode(
            "the PDF owner password cannot be empty, because anyone could then replace its permission policy"
                .to_string(),
        )),
        Some(_) => Ok(()),
    }
}

/// One password that both opens the file and changes its protection: sound
/// only while it withholds nothing, and only if there is a password to open it.
fn one_password(user: &str, permissions: &PdfPermissions) -> Result<()> {
    if *permissions != PdfPermissions::all() {
        return Err(CoreError::Encode(
            "restricting what a reader may do needs a separate owner password: with one password, whoever opens the file could lift the restrictions"
                .to_string(),
        ));
    }
    if user.is_empty() {
        return Err(CoreError::Encode(
            "a PDF protected by one password needs that password not to be empty, or anyone could open it"
                .to_string(),
        ));
    }
    Ok(())
}

fn signature_count(document: &PdfDocument) -> u32 {
    document
        .objects()
        .filter(|(_, object)| {
            object.as_dict().is_some_and(|dict| {
                (dict.get("Type").and_then(Object::as_name) == Some("Sig")
                    || (dict.contains("ByteRange") && dict.contains("Contents")))
                    && !is_usage_rights_signature(document, dict)
            })
        })
        .count()
        .try_into()
        .unwrap_or(u32::MAX)
}

/// Whether a signature dictionary is a usage-rights one: Adobe's "Reader
/// extensions" (`/Perms /UR3`), which let Adobe Reader save a filled-in form.
/// Government forms carry them. It signs nobody's content: any change to the
/// file ends it, and Reader then treats the file as it treats any other. So it
/// is no signature to count, and no reason to refuse a rewrite.
pub(crate) fn is_usage_rights_signature(document: &PdfDocument, dict: &Dictionary) -> bool {
    document
        .resolve_in(dict, "Reference")
        .and_then(Object::as_array)
        .is_some_and(|references| {
            references.iter().any(|reference| {
                matches!(
                    document
                        .resolve(reference)
                        .as_dict()
                        .and_then(|entry| entry.get("TransformMethod"))
                        .and_then(Object::as_name),
                    Some("UR" | "UR3")
                )
            })
        })
}

/// Take usage rights out of a file being rewritten: rewritten, they no longer
/// verify, and Reader warns about rights that do not.
pub(crate) fn drop_usage_rights(objects: &mut HashMap<ObjectId, Object>, trailer: &Dictionary) {
    let Some(root) = trailer.get("Root").and_then(Object::as_reference) else {
        return;
    };
    let without_rights = |perms: &mut Dictionary| {
        perms.remove("UR");
        perms.remove("UR3");
        perms.is_empty()
    };
    let held = match objects.get(&root).and_then(Object::as_dict).and_then(|catalog| catalog.get("Perms")) {
        Some(Object::Reference(id)) => Some(*id),
        _ => None,
    };
    let emptied = match held {
        Some(id) => match objects.get_mut(&id) {
            Some(Object::Dictionary(perms)) => without_rights(perms),
            _ => false,
        },
        None => match objects.get_mut(&root) {
            Some(Object::Dictionary(catalog)) => match catalog.get("Perms").and_then(Object::as_dict).cloned() {
                Some(mut perms) => {
                    let emptied = without_rights(&mut perms);
                    catalog.set("Perms", Object::Dictionary(perms));
                    emptied
                }
                None => false,
            },
            _ => false,
        },
    };
    if emptied {
        if let Some(Object::Dictionary(catalog)) = objects.get_mut(&root) {
            catalog.remove("Perms");
        }
    }
}

#[cfg(test)]
fn next_object_id(objects: &HashMap<ObjectId, Object>) -> Result<ObjectId> {
    let number = objects.keys().map(|(number, _)| *number).max().unwrap_or(0);
    object_after(number)
}

fn object_after(number: u32) -> Result<ObjectId> {
    number
        .checked_add(1)
        .map(|number| (number, 0))
        .ok_or_else(|| {
            CoreError::Encode("PDF has no object number left for encryption".to_string())
        })
}

fn write_full_pdf(
    source: &PdfDocument,
    mut objects: HashMap<ObjectId, Object>,
    trailer: &mut Dictionary,
    encryption: Option<&(ObjectId, Decryptor)>,
) -> Result<Vec<u8>> {
    let mut ids: Vec<ObjectId> = objects.keys().copied().collect();
    ids.sort_unstable();
    let version = source.effective_version().max((1, 7));
    let mut out = format!("%PDF-{}.{}\n", version.0, version.1).into_bytes();
    out.extend_from_slice(b"%\xE2\xE3\xCF\xD3\n");
    let mut written = Vec::with_capacity(objects.len());
    for id in ids {
        let mut object = objects.remove(&id).expect("id came from object table");
        if let Object::Stream(stream) = &mut object {
            stream
                .dict
                .set("Length", Object::Integer(stream.raw.len() as i64));
        }
        if let Some((encrypt_id, encryptor)) = encryption {
            if id != *encrypt_id {
                encryptor.encrypt_rewritten_object(id, &mut object);
            }
        }
        written.push((id, out.len()));
        out.extend_from_slice(format!("{} {} obj\n", id.0, id.1).as_bytes());
        write_object(&object, &mut out);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    if xref as u64 > 9_999_999_999 {
        return Err(CoreError::Encode(
            "protected PDF is too large for a classic cross-reference table".to_string(),
        ));
    }
    out.extend_from_slice(b"xref\n0 1\n0000000000 65535 f \n");
    let mut start = 0usize;
    while start < written.len() {
        let mut end = start + 1;
        while end < written.len() && written[end - 1].0 .0.checked_add(1) == Some(written[end].0 .0)
        {
            end += 1;
        }
        out.extend_from_slice(format!("{} {}\n", written[start].0 .0, end - start).as_bytes());
        for ((_, generation), offset) in &written[start..end] {
            out.extend_from_slice(format!("{offset:010} {generation:05} n \n").as_bytes());
        }
        start = end;
    }
    out.extend_from_slice(b"trailer\n");
    write_object(&Object::Dictionary(trailer.clone()), &mut out);
    out.extend_from_slice(format!("\nstartxref\n{xref}\n%%EOF\n").as_bytes());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::pdf::object::StringFormat;

    fn source_with_signature() -> Vec<u8> {
        let source =
            crate::codec::pdf::writer::write_text_pdf("signed document").expect("create source");
        let document = PdfDocument::parse(&source).expect("parse source");
        let mut objects: HashMap<ObjectId, Object> = document
            .objects()
            .map(|(id, object)| (id, object.clone()))
            .collect();
        let signature_id = next_object_id(&objects).expect("number");
        let mut signature = Dictionary::new();
        signature.set("Type", Object::Name("Sig".to_string()));
        signature.set(
            "ByteRange",
            Object::Array(vec![
                Object::Integer(0),
                Object::Integer(1),
                Object::Integer(2),
                Object::Integer(3),
            ]),
        );
        signature.set(
            "Contents",
            Object::String(vec![0x11; 64], StringFormat::Hex),
        );
        objects.insert(signature_id, Object::Dictionary(signature));

        let root = document
            .trailer
            .get("Root")
            .and_then(Object::as_reference)
            .expect("indirect catalog");
        objects
            .get_mut(&root)
            .and_then(|object| match object {
                Object::Dictionary(dict) => Some(dict),
                _ => None,
            })
            .expect("catalog dictionary")
            .set("TitanTestSignature", Object::Reference(signature_id));
        let mut trailer = document.trailer.clone();
        trailer.set("Size", Object::Integer(objects.len() as i64 + 1));
        write_full_pdf(&document, objects, &mut trailer, None).expect("write source")
    }

    /// A file carrying Adobe Reader's usage rights (`/Perms /UR3`), as
    /// government forms do: a signature dictionary, but nobody's signature.
    fn source_with_usage_rights() -> Vec<u8> {
        let source =
            crate::codec::pdf::writer::write_text_pdf("a form Reader may save").expect("create source");
        let document = PdfDocument::parse(&source).expect("parse source");
        let mut objects: HashMap<ObjectId, Object> = document
            .objects()
            .map(|(id, object)| (id, object.clone()))
            .collect();
        let signature_id = next_object_id(&objects).expect("number");
        let mut transform = Dictionary::new();
        transform.set("TransformMethod", Object::Name("UR3".to_string()));
        let mut signature = Dictionary::new();
        signature.set("Type", Object::Name("Sig".to_string()));
        signature.set(
            "ByteRange",
            Object::Array(vec![Object::Integer(0), Object::Integer(1), Object::Integer(2), Object::Integer(3)]),
        );
        signature.set("Contents", Object::String(vec![0x11; 64], StringFormat::Hex));
        signature.set("Reference", Object::Array(vec![Object::Dictionary(transform)]));
        objects.insert(signature_id, Object::Dictionary(signature));
        let root = document.trailer.get("Root").and_then(Object::as_reference).expect("indirect catalog");
        let mut perms = Dictionary::new();
        perms.set("UR3", Object::Reference(signature_id));
        if let Some(Object::Dictionary(catalog)) = objects.get_mut(&root) {
            catalog.set("Perms", Object::Dictionary(perms));
        }
        let mut trailer = document.trailer.clone();
        trailer.set("Size", Object::Integer(objects.len() as i64 + 1));
        write_full_pdf(&document, objects, &mut trailer, None).expect("write source")
    }

    #[test]
    fn usage_rights_are_no_signature_to_refuse_a_rewrite_for() {
        let source = source_with_usage_rights();
        assert_eq!(signature_info(&PdfDocument::parse(&source).expect("parse")).count, 0);
        let options = PdfSecurityOptions {
            user_password: Some("reader".to_string()),
            owner_password: None,
            permissions: PdfPermissions::all(),
            allow_signature_invalidation: false,
        };
        let protected = rewrite_pdf_security(&source, "", options).expect("protected without asking");
        let reopened = PdfDocument::parse_with_password(&protected, "reader").expect("reopen");
        assert!(
            reopened.catalog().expect("catalog").get("Perms").is_none(),
            "rights that no longer verify were kept"
        );
    }

    #[test]
    fn a_signature_requires_explicit_invalidation_consent() {
        let source = source_with_signature();
        let mut options = PdfSecurityOptions {
            user_password: Some("reader".to_string()),
            owner_password: Some("owner".to_string()),
            permissions: PdfPermissions::all(),
            allow_signature_invalidation: false,
        };
        let error = rewrite_pdf_security(&source, "", options.clone())
            .expect_err("signature must stop rewrite");
        assert!(error.to_string().contains("signature"), "{error}");
        options.allow_signature_invalidation = true;
        let protected = rewrite_pdf_security(&source, "", options).expect("confirmed rewrite");
        let reopened = PdfDocument::parse_with_password(&protected, "owner").expect("reopen");
        assert_eq!(signature_count(&reopened), 1, "signature object survives");
    }
}

// ---------------------------------------------------------------------------
// Signatures: what is there, said without any cryptography
// ---------------------------------------------------------------------------

/// What a PDF's signatures are, as far as a reader can tell without verifying
/// them.
///
/// # Why this exists before verification does
///
/// Titan deliberately neither verifies nor creates cryptographic signatures ,
/// `AGENTS.md` §5 records the reasoning, and it still holds. But that row also
/// admitted a real gap: because nothing detected a signature at all, Titan
/// could not **warn** that saving would make a viewer report the file as
/// changed since it was signed. Detecting one needs no cryptography, and the
/// warning is most of the value.
///
/// # What an ordinary Titan save actually does to a signature
///
/// Nothing, cryptographically. A save is an incremental update: the signed
/// bytes are still there, unchanged, at the start of the file, so the signed
/// revision still verifies. What changes is that a **later revision now
/// exists**, and every viewer says so: Acrobat shows the signature as valid
/// *for the revision it covers* and reports that the document has been changed
/// since. That is not corruption and it is not a broken signature, but it is
/// alarming if nobody warned you, and on a countersigned contract it matters.
///
/// A **full rewrite**, `optimize_pdf`, or changing the protection, is the
/// other case entirely: it does not preserve the signed bytes, so the
/// signature genuinely stops verifying. Both of those already refuse without
/// explicit consent.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PdfSignatureInfo {
    /// How many signature dictionaries the document holds.
    pub count: u32,
    /// Whether any of them certifies the document (a `/DocMDP` transform),
    /// which is the kind that declares what later changes are permitted at all.
    pub certified: bool,
    /// Whether any signature field is present but unsigned: a document asking
    /// to *be* signed rather than one already signed. Filling one in is not
    /// something Titan can do; saying it is there is.
    pub unsigned_fields: bool,
}

impl PdfSignatureInfo {
    /// Whether an ordinary append-only save will make viewers report the file
    /// as changed since signing.
    pub fn save_will_report_a_change(&self) -> bool {
        self.count > 0
    }
}

/// Read a PDF's signature situation. No cryptography, no verification claim.
pub fn pdf_signature_info(bytes: &[u8], password: &str) -> Result<PdfSignatureInfo> {
    let document = PdfDocument::parse_with_password(bytes, password)?;
    Ok(signature_info(&document))
}

pub(crate) fn signature_info(document: &PdfDocument) -> PdfSignatureInfo {
    let mut info = PdfSignatureInfo::default();
    for (_, object) in document.objects() {
        let Some(dict) = object.as_dict() else {
            continue;
        };
        // A signature dictionary says so, or is recognisable by carrying the
        // two keys that only it has: the byte range it covers and the
        // signature over them.
        let is_signature = (dict.get("Type").and_then(Object::as_name) == Some("Sig")
            || (dict.contains("ByteRange") && dict.contains("Contents")))
            && !is_usage_rights_signature(document, dict);
        if is_signature {
            info.count = info.count.saturating_add(1);
            // `/Reference` carrying a `/DocMDP` transform is what makes a
            // signature a *certification* rather than an ordinary approval.
            if let Some(references) = document
                .resolve_in(dict, "Reference")
                .and_then(Object::as_array)
            {
                for reference in references {
                    if document
                        .resolve(reference)
                        .as_dict()
                        .and_then(|entry| entry.get("TransformMethod"))
                        .and_then(Object::as_name)
                        == Some("DocMDP")
                    {
                        info.certified = true;
                    }
                }
            }
            continue;
        }
        // A widget whose field type is `/Sig` with nothing in `/V` is an empty
        // signature field: somewhere the document expects a signature to go.
        if dict.get("FT").and_then(Object::as_name) == Some("Sig")
            && dict
                .get("V")
                .is_none_or(|value| matches!(document.resolve(value), Object::Null))
        {
            info.unsigned_fields = true;
        }
    }
    info
}
