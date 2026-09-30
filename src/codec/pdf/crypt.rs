//! The PDF standard security handler: opening password-protected files.
//!
//! A PDF is "encrypted" in a narrow sense: the structure stays readable, and
//! only **strings and streams** are ciphertext. That is why a protected file
//! parses perfectly and then yields pages full of binary noise.
//!
//! Two families, both here:
//!
//! * **Revisions 2–4** derive a key with MD5 from the password, the `/O` entry,
//!   the permissions and the file identifier, then encrypt each object with a
//!   key derived from that plus the object number: RC4, or AES-128 from
//!   revision 4.
//! * **Revisions 5–6** use SHA-2 and AES-256, and encrypt every object with the
//!   *same* file key; the object number does not enter into it.
//!
//! # An empty user password is normal, not a bypass
//!
//! Most "protected" PDFs, bank statements, payslips, invoices, carry an owner
//! password that restricts printing or copying and leave the *user* password
//! empty, so the document itself opens. Every reader opens these without
//! prompting, and so does Titan. A file with a real user password is reported
//! as needing one; nothing here attempts to find a password it was not given.
//!
//! The primitives are hand-rolled and dependency-free, as `core::hash` is, and
//! each is checked against the published test vectors for its algorithm.

use super::object::{Dictionary, Object, ObjectId};
use crate::core::error::{CoreError, Result};

/// The padding string from the PDF specification, used to bring a password to
/// exactly 32 bytes.
const PAD: [u8; 32] = [
    0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA, 0x01, 0x08,
    0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68, 0x3E, 0x80, 0x2F, 0x0C, 0xA9, 0xFE, 0x64, 0x53, 0x69, 0x7A,
];

/// How one document's strings and streams are encrypted.
#[derive(Debug, Clone)]
pub(crate) struct Decryptor {
    key: Vec<u8>,
    method: Method,
    /// Revision 5 and 6 use the file key directly; earlier ones derive a key
    /// per object.
    per_object_key: bool,
    /// The `/Encrypt` dictionary's own object, which is never encrypted.
    exclude: Option<ObjectId>,
    authentication: PdfAuthentication,
    permissions: PdfPermissions,
}

/// Which password authenticated an encrypted PDF.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfAuthentication {
    User,
    Owner,
}

/// Standard security-handler capabilities represented by `/P`.
///
/// These describe what a conforming reader should allow after the *user*
/// password is supplied. An owner password bypasses them. Titan reports the
/// policy to its caller; PDF encryption cannot stop a hostile program from
/// ignoring these advisory flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PdfPermissions {
    pub print_low_quality: bool,
    pub modify: bool,
    pub copy: bool,
    pub annotate: bool,
    pub fill_forms: bool,
    pub accessibility: bool,
    pub assemble: bool,
    pub print_high_quality: bool,
}

impl PdfPermissions {
    pub const fn all() -> Self {
        Self {
            print_low_quality: true,
            modify: true,
            copy: true,
            annotate: true,
            fill_forms: true,
            accessibility: true,
            assemble: true,
            print_high_quality: true,
        }
    }

    pub const fn none() -> Self {
        Self {
            print_low_quality: false,
            modify: false,
            copy: false,
            annotate: false,
            fill_forms: false,
            accessibility: false,
            assemble: false,
            print_high_quality: false,
        }
    }

    pub(crate) fn from_bits(bits: i32, revision: i64) -> Self {
        let allowed = |bit: u32| bits as u32 & (1 << (bit - 1)) != 0;
        Self {
            print_low_quality: allowed(3),
            modify: allowed(4),
            copy: allowed(5),
            annotate: allowed(6),
            fill_forms: revision >= 3 && allowed(9),
            accessibility: revision >= 3 && allowed(10),
            assemble: revision >= 3 && allowed(11),
            print_high_quality: revision >= 3 && allowed(12),
        }
    }

    pub(crate) fn to_bits(self) -> i32 {
        // Bits outside the defined permissions are required to be one. Bit 1
        // and bit 2 are required to be zero.
        let mut bits = 0xffff_f0c0u32;
        let mut set = |bit: u32, enabled: bool| {
            if enabled {
                bits |= 1 << (bit - 1);
            }
        };
        set(3, self.print_low_quality || self.print_high_quality);
        set(4, self.modify);
        set(5, self.copy);
        set(6, self.annotate);
        set(9, self.fill_forms);
        set(10, self.accessibility);
        set(11, self.assemble);
        set(12, self.print_high_quality);
        bits as i32
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Method {
    Rc4,
    Aes,
    /// `/Identity`: the crypt filter that does nothing. Real files use it to
    /// leave metadata or attachments readable.
    None,
}

impl Decryptor {
    /// Work out how to read this document, or say why it cannot be read.
    ///
    /// `password` is the user password; pass `""` for the common case of a file
    /// whose user password is empty.
    pub(crate) fn new(
        encrypt: &Dictionary,
        encrypt_id: Option<ObjectId>,
        first_file_id: &[u8],
        password: &str,
    ) -> Result<Self> {
        let filter = encrypt.get("Filter").and_then(Object::as_name);
        if filter != Some("Standard") {
            return Err(CoreError::Decode(format!(
                "this PDF uses the {} security handler, which Titan cannot read; open it in the application that produced it",
                filter.unwrap_or("unnamed")
            )));
        }

        let revision = encrypt.get("R").and_then(Object::as_i64).unwrap_or(0);
        let version = encrypt.get("V").and_then(Object::as_i64).unwrap_or(0);
        let owner = string_entry(encrypt, "O")?;
        let user = string_entry(encrypt, "U")?;
        let permissions = encrypt.get("P").and_then(Object::as_i64).unwrap_or(-1) as i32;

        let (key, method, authentication) = match revision {
            2..=4 => {
                let length = encrypt
                    .get("Length")
                    .and_then(Object::as_i64)
                    .unwrap_or(40)
                    .clamp(40, 128) as usize
                    / 8;
                let length = if revision == 2 { 5 } else { length };
                let method = crypt_method(encrypt, version)?;
                let encrypt_metadata = encrypt
                    .get("EncryptMetadata")
                    .map(|value| !matches!(value, Object::Boolean(false)))
                    .unwrap_or(true);
                let user_key = legacy_key(
                    password,
                    &owner,
                    permissions,
                    first_file_id,
                    revision,
                    length,
                    encrypt_metadata,
                );
                if legacy_password_matches(&user_key, &user, first_file_id, revision) {
                    (user_key, method, PdfAuthentication::User)
                } else if let Some(owner_user_password) = legacy_owner_user_password(
                    password,
                    &owner,
                    revision,
                    length,
                ) {
                    let owner_key = legacy_key_bytes(
                        &owner_user_password,
                        &owner,
                        permissions,
                        first_file_id,
                        revision,
                        length,
                        encrypt_metadata,
                    );
                    if !legacy_password_matches(&owner_key, &user, first_file_id, revision) {
                        return Err(wrong_password());
                    }
                    (owner_key, method, PdfAuthentication::Owner)
                } else {
                    return Err(wrong_password());
                }
            }
            5..=6 => {
                let (key, authentication) = aes256_key(password, &owner, &user, encrypt, revision)?;
                (key, Method::Aes, authentication)
            }
            other => {
                return Err(CoreError::Decode(format!(
                    "this PDF uses security handler revision {other}, which Titan does not know how to read"
                )))
            }
        };

        Ok(Decryptor {
            key,
            method,
            per_object_key: revision <= 4,
            exclude: encrypt_id,
            authentication,
            permissions: PdfPermissions::from_bits(permissions, revision),
        })
    }

    fn for_rewrite(
        key: Vec<u8>,
        method: Method,
        per_object_key: bool,
        authentication: PdfAuthentication,
        permissions: PdfPermissions,
    ) -> Self {
        Self {
            key,
            method,
            per_object_key,
            exclude: None,
            authentication,
            permissions,
        }
    }

    pub(crate) fn aes256_rewrite(key: Vec<u8>, permissions: PdfPermissions) -> Self {
        Self::for_rewrite(
            key,
            Method::Aes,
            false,
            PdfAuthentication::Owner,
            permissions,
        )
    }

    pub fn authentication(&self) -> PdfAuthentication {
        self.authentication
    }

    pub fn permissions(&self) -> PdfPermissions {
        self.permissions
    }

    /// Decrypt one object read straight from the file, in place.
    ///
    /// Objects unpacked from an object *stream* must not come through here: the
    /// container they were packed into was itself encrypted, so once it is
    /// decrypted its contents are already plaintext, and decrypting them a
    /// second time would destroy them.
    pub(crate) fn decrypt_one(&self, id: ObjectId, object: &mut Object) {
        // The encryption dictionary describes the encryption; it is not itself
        // encrypted, and running it through would turn the key material into
        // noise.
        //
        // **This guard is currently unobservable**, and the comment says so
        // rather than a test pretending otherwise: the decryptor is built from
        // a standalone parse of this object *before* the load begins, so
        // corrupting the stored copy afterwards changes nothing anyone reads.
        // It stays because that stops being true the moment saving into an
        // encrypted file is built, and finding it then would be expensive.
        if Some(id) == self.exclude {
            return;
        }
        self.decrypt_object(id, object);
    }

    /// Encrypt one object on its way into the file, in place.
    ///
    /// The counterpart to [`Self::decrypt_one`], and what makes saving into a
    /// protected file possible: an incremental update appends new objects, and
    /// in an encrypted document those have to be ciphertext like everything
    /// else. Appending plaintext produces a file that saves without complaint
    /// and reopens as noise.
    pub(crate) fn encrypt_one(&self, id: ObjectId, object: &mut Object) {
        if Some(id) == self.exclude {
            return;
        }
        self.encrypt_object(id, object);
    }

    /// Encrypt an object in an explicit full-file rewrite.
    ///
    /// [`Self::encrypt_one`] excludes the source encryption dictionary by its
    /// old object id. A rewrite may renumber some unrelated object onto that
    /// number, so carrying the exclusion across would leave that object's
    /// strings and streams in plaintext. Rewrite callers already identify and
    /// skip their *new* encryption dictionary; every object handed here must be
    /// encrypted unconditionally.
    pub(crate) fn encrypt_rewritten_object(&self, id: ObjectId, object: &mut Object) {
        self.encrypt_object(id, object);
    }

    fn encrypt_object(&self, id: ObjectId, object: &mut Object) {
        match object {
            Object::String(bytes, _) => *bytes = self.encrypt(id, bytes),
            Object::Array(items) => {
                for item in items {
                    self.encrypt_object(id, item);
                }
            }
            Object::Dictionary(dict) => {
                for (_, value) in dict.iter_mut() {
                    self.encrypt_object(id, value);
                }
            }
            Object::Stream(stream) => {
                for (_, value) in stream.dict.iter_mut() {
                    self.encrypt_object(id, value);
                }
                stream.raw = self.encrypt(id, &stream.raw);
                // `/Length` describes the bytes actually in the file, and AES
                // adds an initialisation vector and padding. A stale length
                // truncates the stream for every reader.
                stream
                    .dict
                    .set("Length", Object::Integer(stream.raw.len() as i64));
            }
            _ => {}
        }
    }

    fn encrypt(&self, id: ObjectId, data: &[u8]) -> Vec<u8> {
        match self.method {
            Method::None => data.to_vec(),
            // RC4 is its own inverse, so one direction serves both.
            Method::Rc4 => rc4(&self.object_key(id), data),
            Method::Aes => {
                let key = self.object_key(id);
                // CBC needs an initialisation vector, and Titan has no source
                // of randomness. This derives one from the key, the object and
                // the content, which gives a different vector for every object
                // and every edit while keeping a save **reproducible**: the
                // same document saved twice produces the same bytes, which is
                // what makes an unchanged save comparable and a diff useful.
                let mut seed = key.clone();
                seed.extend_from_slice(&id.0.to_le_bytes());
                seed.extend_from_slice(&id.1.to_le_bytes());
                seed.extend_from_slice(data);
                let iv = &crate::core::hash::sha256_bytes(&seed)[..16];

                let mut out = iv.to_vec();
                out.extend_from_slice(&aes_cbc_encrypt_raw(&key, iv, &pkcs7(data)));
                out
            }
        }
    }

    fn decrypt_object(&self, id: ObjectId, object: &mut Object) {
        match object {
            Object::String(bytes, _) => *bytes = self.decrypt(id, bytes),
            Object::Array(items) => {
                for item in items {
                    self.decrypt_object(id, item);
                }
            }
            Object::Dictionary(dict) => {
                for (_, value) in dict.iter_mut() {
                    self.decrypt_object(id, value);
                }
            }
            Object::Stream(stream) => {
                for (_, value) in stream.dict.iter_mut() {
                    self.decrypt_object(id, value);
                }
                stream.raw = self.decrypt(id, &stream.raw);
            }
            _ => {}
        }
    }

    fn decrypt(&self, id: ObjectId, data: &[u8]) -> Vec<u8> {
        match self.method {
            Method::None => data.to_vec(),
            Method::Rc4 => rc4(&self.object_key(id), data),
            Method::Aes => aes_cbc_decrypt(&self.object_key(id), data),
        }
    }

    /// The key this object's data is encrypted with.
    fn object_key(&self, id: ObjectId) -> Vec<u8> {
        if !self.per_object_key {
            return self.key.clone();
        }
        let (number, generation) = id;
        let mut input = self.key.clone();
        input.extend_from_slice(&number.to_le_bytes()[..3]);
        input.extend_from_slice(&generation.to_le_bytes()[..2]);
        if self.method == Method::Aes {
            // The four bytes "sAlT", which distinguish an AES object key from
            // the RC4 one derived from the same inputs.
            input.extend_from_slice(&[0x73, 0x41, 0x6C, 0x54]);
        }
        let digest = md5(&input);
        digest[..(self.key.len() + 5).min(16)].to_vec()
    }
}

fn wrong_password() -> CoreError {
    CoreError::Decode(
        "this PDF needs a password to open. Titan opened it with an empty one, which is what most protected files use; supply the document's password to read it"
            .to_string(),
    )
}

fn string_entry(dict: &Dictionary, key: &str) -> Result<Vec<u8>> {
    dict.get(key)
        .and_then(Object::as_bytes)
        .map(<[u8]>::to_vec)
        .ok_or_else(|| {
            CoreError::Decode(format!(
                "this PDF's encryption dictionary has no /{key} entry, so it cannot be opened"
            ))
        })
}

/// Which algorithm revision 4 selected through its crypt filters.
fn crypt_method(encrypt: &Dictionary, version: i64) -> Result<Method> {
    if version < 4 {
        return Ok(Method::Rc4);
    }
    let name = encrypt
        .get("StmF")
        .and_then(Object::as_name)
        .unwrap_or("Identity");
    if name == "Identity" {
        return Ok(Method::None);
    }
    let filters = encrypt.get("CF").and_then(Object::as_dict);
    let method = filters
        .and_then(|filters| filters.get(name))
        .and_then(Object::as_dict)
        .and_then(|filter| filter.get("CFM"))
        .and_then(Object::as_name)
        .unwrap_or("V2");
    match method {
        "V2" => Ok(Method::Rc4),
        "AESV2" | "AESV3" => Ok(Method::Aes),
        "None" => Ok(Method::None),
        other => Err(CoreError::Decode(format!(
            "this PDF encrypts its streams with {other}, which Titan does not know how to read"
        ))),
    }
}

/// Algorithm 2: the file encryption key, for revisions 2 to 4.
fn legacy_key(
    password: &str,
    owner: &[u8],
    permissions: i32,
    file_id: &[u8],
    revision: i64,
    length: usize,
    encrypt_metadata: bool,
) -> Vec<u8> {
    legacy_key_bytes(
        password.as_bytes(),
        owner,
        permissions,
        file_id,
        revision,
        length,
        encrypt_metadata,
    )
}

fn legacy_key_bytes(
    password: &[u8],
    owner: &[u8],
    permissions: i32,
    file_id: &[u8],
    revision: i64,
    length: usize,
    encrypt_metadata: bool,
) -> Vec<u8> {
    let mut input = padded(password);
    input.extend_from_slice(owner);
    input.extend_from_slice(&permissions.to_le_bytes());
    input.extend_from_slice(file_id);
    if revision >= 4 && !encrypt_metadata {
        input.extend_from_slice(&[0xFF; 4]);
    }

    let mut digest = md5(&input);
    if revision >= 3 {
        // Fifty more rounds over the truncated key. The cost is the point: it
        // slows an exhaustive search by the same factor.
        for _ in 0..50 {
            digest = md5(&digest[..length]);
        }
    }
    digest[..length].to_vec()
}

/// Algorithms 3 and 7: recover the padded user password from `/O` with a
/// candidate owner password. Its result still has to pass `/U`; decryption
/// alone cannot authenticate a password.
fn legacy_owner_user_password(
    owner_password: &str,
    owner: &[u8],
    revision: i64,
    length: usize,
) -> Option<Vec<u8>> {
    if owner.len() < 32 {
        return None;
    }
    let mut digest = md5(&padded(owner_password.as_bytes()));
    if revision >= 3 {
        for _ in 0..50 {
            digest = md5(&digest);
        }
    }
    let key = &digest[..if revision == 2 { 5 } else { length }];
    let mut value = owner[..32].to_vec();
    if revision == 2 {
        value = rc4(key, &value);
    } else {
        for round in (0..=19u8).rev() {
            let rotated: Vec<u8> = key.iter().map(|byte| byte ^ round).collect();
            value = rc4(&rotated, &value);
        }
    }
    Some(value)
}

/// Algorithms 4 and 5: does this key match the `/U` the file recorded?
fn legacy_password_matches(key: &[u8], user: &[u8], file_id: &[u8], revision: i64) -> bool {
    if revision == 2 {
        return rc4(key, &PAD) == user;
    }
    let mut input = PAD.to_vec();
    input.extend_from_slice(file_id);
    let mut value = rc4(key, &md5(&input));
    for round in 1..=19u8 {
        let rotated: Vec<u8> = key.iter().map(|byte| byte ^ round).collect();
        value = rc4(&rotated, &value);
    }
    // Only the first sixteen bytes are the check; the rest is arbitrary
    // padding, and some producers fill it with anything at all.
    user.len() >= 16 && value[..16] == user[..16]
}

/// Algorithm 2.A: the file key for revisions 5 and 6, via SHA-2 and AES-256.
fn aes256_key(
    password: &str,
    owner: &[u8],
    user: &[u8],
    encrypt: &Dictionary,
    revision: i64,
) -> Result<(Vec<u8>, PdfAuthentication)> {
    if user.len() < 48 {
        return Err(CoreError::Decode(
            "this PDF's /U entry is too short for its stated encryption revision".to_string(),
        ));
    }
    let password = prepared_password(password, false)?;
    let password = password.as_slice();
    if owner.len() >= 48 {
        let validation_salt = &owner[32..40];
        let key_salt = &owner[40..48];
        let mut input = password.to_vec();
        input.extend_from_slice(validation_salt);
        input.extend_from_slice(&user[..48]);
        if password_hash(&input, password, &user[..48], revision) == owner[..32] {
            let mut input = password.to_vec();
            input.extend_from_slice(key_salt);
            input.extend_from_slice(&user[..48]);
            let intermediate = password_hash(&input, password, &user[..48], revision);
            let encrypted_key = string_entry(encrypt, "OE")?;
            if encrypted_key.len() < 32 {
                return Err(CoreError::Decode(
                    "this PDF's /OE entry is too short to hold an encryption key".to_string(),
                ));
            }
            let key = aes_cbc_decrypt_raw(&intermediate, &[0u8; 16], &encrypted_key[..32]);
            validate_aes256_permissions(&key, encrypt)?;
            return Ok((key, PdfAuthentication::Owner));
        }
    }
    let validation_salt = &user[32..40];
    let key_salt = &user[40..48];

    let mut input = password.to_vec();
    input.extend_from_slice(validation_salt);
    if password_hash(&input, password, &[], revision) != user[..32] {
        return Err(wrong_password());
    }

    let mut input = password.to_vec();
    input.extend_from_slice(key_salt);
    let intermediate = password_hash(&input, password, &[], revision);

    let encrypted_key = string_entry(encrypt, "UE")?;
    if encrypted_key.len() < 32 {
        return Err(CoreError::Decode(
            "this PDF's /UE entry is too short to hold an encryption key".to_string(),
        ));
    }
    // CBC with a zero initialisation vector and no padding, per the spec.
    let key = aes_cbc_decrypt_raw(&intermediate, &[0u8; 16], &encrypted_key[..32]);
    validate_aes256_permissions(&key, encrypt)?;
    Ok((key, PdfAuthentication::User))
}

fn validate_aes256_permissions(key: &[u8], encrypt: &Dictionary) -> Result<()> {
    let encrypted = string_entry(encrypt, "Perms")?;
    let block: [u8; 16] = encrypted.as_slice().try_into().map_err(|_| {
        CoreError::Decode(
            "this PDF's /Perms entry is not one AES block, so its permission policy cannot be authenticated"
                .to_string(),
        )
    })?;
    let schedule = expand_key(key);
    let plain = decrypt_block(&block, &schedule, 14);
    let permissions = encrypt.get("P").and_then(Object::as_i64).unwrap_or(-1) as i32;
    let encrypt_metadata = encrypt
        .get("EncryptMetadata")
        .map(|value| !matches!(value, Object::Boolean(false)))
        .unwrap_or(true);
    if plain[..4] != permissions.to_le_bytes()
        || plain[4..8] != [0xff; 4]
        || plain[8] != if encrypt_metadata { b'T' } else { b'F' }
        || &plain[9..12] != b"adb"
    {
        return Err(CoreError::Decode(
            "this PDF's encrypted permission record does not match its declared policy; opening it as trusted could grant permissions its owner did not set"
                .to_string(),
        ));
    }
    Ok(())
}

fn prepared_password(password: &str, writing: bool) -> Result<Vec<u8>> {
    let normalized = stringprep::saslprep(password).map_err(|error| {
        let message = format!(
            "this PDF password contains text the PDF security standard does not permit: {error}"
        );
        if writing {
            CoreError::Encode(message)
        } else {
            CoreError::Decode(message)
        }
    })?;
    let bytes = normalized.as_bytes();
    if writing && bytes.len() > 127 {
        return Err(CoreError::Encode(
            "a PDF password may contain at most 127 UTF-8 bytes after Unicode normalization"
                .to_string(),
        ));
    }
    Ok(bytes[..bytes.len().min(127)].to_vec())
}

pub(crate) struct Aes256Protection {
    pub dictionary: Dictionary,
    pub file_key: Vec<u8>,
}

/// Build a revision-6 Standard security-handler dictionary.
///
/// Random salt is ideal, but Titan has no platform RNG on the Rust side. The
/// salts and file key are domain-separated hashes of the source bytes and
/// requested policy. That makes two distinct documents or policies produce
/// different material while keeping an explicit rewrite reproducible.
pub(crate) fn build_aes256_protection(
    source: &[u8],
    user_password: &str,
    owner_password: &str,
    permissions: PdfPermissions,
) -> Result<Aes256Protection> {
    let user = prepared_password(user_password, true)?;
    let owner = prepared_password(owner_password, true)?;
    if owner.is_empty() {
        return Err(CoreError::Encode(
            "the PDF owner password normalizes to empty text; choose a password that retains at least one permitted character"
                .to_string(),
        ));
    }
    // One password is sound only while it withholds nothing: whoever opens the
    // file is then its owner, and there is no restriction to lift.
    if user == owner && permissions != PdfPermissions::all() {
        return Err(CoreError::Encode(
            "the PDF user and owner passwords normalize to the same text; choose distinct passwords so user access cannot grant owner authority"
                .to_string(),
        ));
    }
    let user = user.as_slice();
    let owner = owner.as_slice();
    let permission_bits = permissions.to_bits();
    let derive = |label: &[u8], length: usize| {
        let mut seed = Vec::new();
        seed.extend_from_slice(b"Titan PDF AES-256 revision 6\0");
        seed.extend_from_slice(label);
        seed.extend_from_slice(&crate::core::hash::sha256_bytes(source));
        seed.extend_from_slice(user);
        seed.push(0);
        seed.extend_from_slice(owner);
        seed.extend_from_slice(&permission_bits.to_le_bytes());
        crate::core::hash::sha256_bytes(&seed)[..length].to_vec()
    };
    let file_key = derive(b"file-key", 32);
    let user_validation_salt = derive(b"user-validation", 8);
    let user_key_salt = derive(b"user-key", 8);
    let owner_validation_salt = derive(b"owner-validation", 8);
    let owner_key_salt = derive(b"owner-key", 8);

    let mut input = user.to_vec();
    input.extend_from_slice(&user_validation_salt);
    let mut user_entry = password_hash(&input, user, &[], 6);
    user_entry.extend_from_slice(&user_validation_salt);
    user_entry.extend_from_slice(&user_key_salt);

    let mut input = user.to_vec();
    input.extend_from_slice(&user_key_salt);
    let user_intermediate = password_hash(&input, user, &[], 6);
    let ue = aes_cbc_encrypt_raw(&user_intermediate, &[0u8; 16], &file_key);

    let mut input = owner.to_vec();
    input.extend_from_slice(&owner_validation_salt);
    input.extend_from_slice(&user_entry);
    let mut owner_entry = password_hash(&input, owner, &user_entry, 6);
    owner_entry.extend_from_slice(&owner_validation_salt);
    owner_entry.extend_from_slice(&owner_key_salt);

    let mut input = owner.to_vec();
    input.extend_from_slice(&owner_key_salt);
    input.extend_from_slice(&user_entry);
    let owner_intermediate = password_hash(&input, owner, &user_entry, 6);
    let oe = aes_cbc_encrypt_raw(&owner_intermediate, &[0u8; 16], &file_key);

    // Algorithm 10: AES-ECB encrypt permissions, metadata policy, the "adb"
    // marker, and four arbitrary bytes. Directly test this property because
    // readers commonly ignore a malformed /Perms value.
    let mut permission_plain = [0u8; 16];
    permission_plain[..4].copy_from_slice(&permission_bits.to_le_bytes());
    permission_plain[4..8].fill(0xff);
    permission_plain[8] = b'T';
    permission_plain[9..12].copy_from_slice(b"adb");
    permission_plain[12..].copy_from_slice(&derive(b"perms-tail", 4));
    let schedule = expand_key(&file_key);
    let perms = encrypt_block(&permission_plain, &schedule, 14).to_vec();

    let mut std_cf = Dictionary::new();
    std_cf.set("CFM", Object::Name("AESV3".to_string()));
    std_cf.set("AuthEvent", Object::Name("DocOpen".to_string()));
    std_cf.set("Length", Object::Integer(32));
    let mut cf = Dictionary::new();
    cf.set("StdCF", Object::Dictionary(std_cf));

    let mut dictionary = Dictionary::new();
    dictionary.set("Filter", Object::Name("Standard".to_string()));
    dictionary.set("V", Object::Integer(5));
    dictionary.set("Length", Object::Integer(256));
    dictionary.set("CF", Object::Dictionary(cf));
    dictionary.set("StmF", Object::Name("StdCF".to_string()));
    dictionary.set("StrF", Object::Name("StdCF".to_string()));
    dictionary.set("R", Object::Integer(6));
    dictionary.set(
        "O",
        Object::String(owner_entry, super::object::StringFormat::Hex),
    );
    dictionary.set(
        "U",
        Object::String(user_entry, super::object::StringFormat::Hex),
    );
    dictionary.set("OE", Object::String(oe, super::object::StringFormat::Hex));
    dictionary.set("UE", Object::String(ue, super::object::StringFormat::Hex));
    dictionary.set("P", Object::Integer(permission_bits as i64));
    dictionary.set("EncryptMetadata", Object::Boolean(true));
    dictionary.set(
        "Perms",
        Object::String(perms, super::object::StringFormat::Hex),
    );
    Ok(Aes256Protection {
        dictionary,
        file_key,
    })
}

fn password_hash(input: &[u8], password: &[u8], user_key: &[u8], revision: i64) -> Vec<u8> {
    if revision == 5 {
        sha256(input).to_vec()
    } else {
        hash_2b(input, password, user_key)
    }
}

/// Algorithm 2.B: the iterated hash revision 6 uses.
///
/// Revision 5 was withdrawn for using a single SHA-256; this repeats a
/// SHA-2/AES round until the data settles, which is what makes a guess
/// expensive.
fn hash_2b(input: &[u8], password: &[u8], user_key: &[u8]) -> Vec<u8> {
    let mut k = sha256(input).to_vec();
    let mut round = 0;
    loop {
        let mut k1 = Vec::new();
        for _ in 0..64 {
            k1.extend_from_slice(password);
            k1.extend_from_slice(&k);
            k1.extend_from_slice(user_key);
        }
        let e = aes_cbc_encrypt_raw(&k[..16], &k[16..32], &k1);
        // The next digest is chosen by the sum of the first sixteen bytes.
        let sum: u32 = e[..16].iter().map(|byte| *byte as u32).sum();
        k = match sum % 3 {
            0 => sha256(&e).to_vec(),
            1 => sha384(&e).to_vec(),
            _ => sha512(&e).to_vec(),
        };
        round += 1;
        // At least 64 rounds, then until the last byte of E is small enough.
        if round >= 64 && (*e.last().unwrap_or(&0) as usize) <= round - 32 {
            break;
        }
        if round > 256 {
            // Defensive: the loop above terminates for well-formed input, and
            // a malformed file should not spin.
            break;
        }
    }
    k[..32].to_vec()
}

fn padded(password: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(32);
    out.extend_from_slice(&password[..password.len().min(32)]);
    out.extend_from_slice(&PAD[..32 - out.len()]);
    out
}

// ---------------------------------------------------------------------------
// RC4
// ---------------------------------------------------------------------------

pub(crate) fn rc4(key: &[u8], data: &[u8]) -> Vec<u8> {
    if key.is_empty() {
        return data.to_vec();
    }
    let mut state: [u8; 256] = std::array::from_fn(|index| index as u8);
    let mut j = 0u8;
    for i in 0..256 {
        j = j.wrapping_add(state[i]).wrapping_add(key[i % key.len()]);
        state.swap(i, j as usize);
    }

    let mut out = Vec::with_capacity(data.len());
    let (mut i, mut j) = (0u8, 0u8);
    for byte in data {
        i = i.wrapping_add(1);
        j = j.wrapping_add(state[i as usize]);
        state.swap(i as usize, j as usize);
        let k = state[(state[i as usize].wrapping_add(state[j as usize])) as usize];
        out.push(byte ^ k);
    }
    out
}

// ---------------------------------------------------------------------------
// AES
// ---------------------------------------------------------------------------

/// Pad to a whole number of AES blocks, the way CBC requires.
///
/// PKCS#7: every added byte holds the number of bytes added, and a message that
/// is already a whole number of blocks gains a **full block** of padding, so
/// there is always something to strip, and stripping can never eat real data.
fn pkcs7(data: &[u8]) -> Vec<u8> {
    let pad = 16 - (data.len() % 16);
    let mut out = data.to_vec();
    out.extend(std::iter::repeat_n(pad as u8, pad));
    out
}

/// Decrypt AES-CBC data whose first sixteen bytes are the initialisation
/// vector, and strip the PKCS#7 padding. This is how PDF stores an encrypted
/// string or stream.
pub(crate) fn aes_cbc_decrypt(key: &[u8], data: &[u8]) -> Vec<u8> {
    if data.len() <= 16 {
        return Vec::new();
    }
    let (iv, body) = data.split_at(16);
    let mut out = aes_cbc_decrypt_raw(key, iv, body);
    // The padding byte says how many were added; a value outside 1..=16 means
    // the data is not what it claims, and truncating on it would lose content.
    if let Some(&pad) = out.last() {
        if (1..=16).contains(&pad) && out.len() >= pad as usize {
            out.truncate(out.len() - pad as usize);
        }
    }
    out
}

fn aes_cbc_decrypt_raw(key: &[u8], iv: &[u8], data: &[u8]) -> Vec<u8> {
    let schedule = expand_key(key);
    let rounds = rounds_for(key.len());
    let mut out = Vec::with_capacity(data.len());
    let mut previous: [u8; 16] = iv.try_into().unwrap_or([0; 16]);
    for chunk in data.chunks(16) {
        if chunk.len() < 16 {
            break;
        }
        let block: [u8; 16] = chunk.try_into().expect("length checked");
        let mut plain = decrypt_block(&block, &schedule, rounds);
        for index in 0..16 {
            plain[index] ^= previous[index];
        }
        out.extend_from_slice(&plain);
        previous = block;
    }
    out
}

fn aes_cbc_encrypt_raw(key: &[u8], iv: &[u8], data: &[u8]) -> Vec<u8> {
    let schedule = expand_key(key);
    let rounds = rounds_for(key.len());
    let mut out = Vec::with_capacity(data.len());
    let mut previous: [u8; 16] = iv.try_into().unwrap_or([0; 16]);
    for chunk in data.chunks(16) {
        if chunk.len() < 16 {
            break;
        }
        let mut block: [u8; 16] = chunk.try_into().expect("length checked");
        for index in 0..16 {
            block[index] ^= previous[index];
        }
        let cipher = encrypt_block(&block, &schedule, rounds);
        out.extend_from_slice(&cipher);
        previous = cipher;
    }
    out
}

fn rounds_for(key_len: usize) -> usize {
    match key_len {
        16 => 10,
        24 => 12,
        _ => 14,
    }
}

const SBOX: [u8; 256] = [
    0x63, 0x7c, 0x77, 0x7b, 0xf2, 0x6b, 0x6f, 0xc5, 0x30, 0x01, 0x67, 0x2b, 0xfe, 0xd7, 0xab, 0x76,
    0xca, 0x82, 0xc9, 0x7d, 0xfa, 0x59, 0x47, 0xf0, 0xad, 0xd4, 0xa2, 0xaf, 0x9c, 0xa4, 0x72, 0xc0,
    0xb7, 0xfd, 0x93, 0x26, 0x36, 0x3f, 0xf7, 0xcc, 0x34, 0xa5, 0xe5, 0xf1, 0x71, 0xd8, 0x31, 0x15,
    0x04, 0xc7, 0x23, 0xc3, 0x18, 0x96, 0x05, 0x9a, 0x07, 0x12, 0x80, 0xe2, 0xeb, 0x27, 0xb2, 0x75,
    0x09, 0x83, 0x2c, 0x1a, 0x1b, 0x6e, 0x5a, 0xa0, 0x52, 0x3b, 0xd6, 0xb3, 0x29, 0xe3, 0x2f, 0x84,
    0x53, 0xd1, 0x00, 0xed, 0x20, 0xfc, 0xb1, 0x5b, 0x6a, 0xcb, 0xbe, 0x39, 0x4a, 0x4c, 0x58, 0xcf,
    0xd0, 0xef, 0xaa, 0xfb, 0x43, 0x4d, 0x33, 0x85, 0x45, 0xf9, 0x02, 0x7f, 0x50, 0x3c, 0x9f, 0xa8,
    0x51, 0xa3, 0x40, 0x8f, 0x92, 0x9d, 0x38, 0xf5, 0xbc, 0xb6, 0xda, 0x21, 0x10, 0xff, 0xf3, 0xd2,
    0xcd, 0x0c, 0x13, 0xec, 0x5f, 0x97, 0x44, 0x17, 0xc4, 0xa7, 0x7e, 0x3d, 0x64, 0x5d, 0x19, 0x73,
    0x60, 0x81, 0x4f, 0xdc, 0x22, 0x2a, 0x90, 0x88, 0x46, 0xee, 0xb8, 0x14, 0xde, 0x5e, 0x0b, 0xdb,
    0xe0, 0x32, 0x3a, 0x0a, 0x49, 0x06, 0x24, 0x5c, 0xc2, 0xd3, 0xac, 0x62, 0x91, 0x95, 0xe4, 0x79,
    0xe7, 0xc8, 0x37, 0x6d, 0x8d, 0xd5, 0x4e, 0xa9, 0x6c, 0x56, 0xf4, 0xea, 0x65, 0x7a, 0xae, 0x08,
    0xba, 0x78, 0x25, 0x2e, 0x1c, 0xa6, 0xb4, 0xc6, 0xe8, 0xdd, 0x74, 0x1f, 0x4b, 0xbd, 0x8b, 0x8a,
    0x70, 0x3e, 0xb5, 0x66, 0x48, 0x03, 0xf6, 0x0e, 0x61, 0x35, 0x57, 0xb9, 0x86, 0xc1, 0x1d, 0x9e,
    0xe1, 0xf8, 0x98, 0x11, 0x69, 0xd9, 0x8e, 0x94, 0x9b, 0x1e, 0x87, 0xe9, 0xce, 0x55, 0x28, 0xdf,
    0x8c, 0xa1, 0x89, 0x0d, 0xbf, 0xe6, 0x42, 0x68, 0x41, 0x99, 0x2d, 0x0f, 0xb0, 0x54, 0xbb, 0x16,
];

fn inverse_sbox() -> [u8; 256] {
    let mut out = [0u8; 256];
    for (index, value) in SBOX.iter().enumerate() {
        out[*value as usize] = index as u8;
    }
    out
}

/// Multiply in GF(2^8), the field AES is defined over.
fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut out = 0u8;
    for _ in 0..8 {
        if b & 1 != 0 {
            out ^= a;
        }
        let high = a & 0x80;
        a <<= 1;
        if high != 0 {
            // The irreducible polynomial x^8 + x^4 + x^3 + x + 1.
            a ^= 0x1B;
        }
        b >>= 1;
    }
    out
}

fn expand_key(key: &[u8]) -> Vec<[u8; 4]> {
    let words = key.len() / 4;
    let rounds = rounds_for(key.len());
    let total = 4 * (rounds + 1);
    let mut schedule: Vec<[u8; 4]> = key
        .chunks(4)
        .map(|chunk| chunk.try_into().expect("key length is a multiple of four"))
        .collect();

    let mut rcon = 1u8;
    for index in words..total {
        let mut temp = schedule[index - 1];
        if index % words == 0 {
            temp.rotate_left(1);
            for byte in &mut temp {
                *byte = SBOX[*byte as usize];
            }
            temp[0] ^= rcon;
            rcon = gf_mul(rcon, 2);
        } else if words > 6 && index % words == 4 {
            for byte in &mut temp {
                *byte = SBOX[*byte as usize];
            }
        }
        let previous = schedule[index - words];
        schedule.push(std::array::from_fn(|i| previous[i] ^ temp[i]));
    }
    schedule
}

fn add_round_key(state: &mut [u8; 16], schedule: &[[u8; 4]], round: usize) {
    for column in 0..4 {
        let word = schedule[round * 4 + column];
        for row in 0..4 {
            state[column * 4 + row] ^= word[row];
        }
    }
}

fn encrypt_block(input: &[u8; 16], schedule: &[[u8; 4]], rounds: usize) -> [u8; 16] {
    let mut state = *input;
    add_round_key(&mut state, schedule, 0);
    for round in 1..=rounds {
        for byte in &mut state {
            *byte = SBOX[*byte as usize];
        }
        shift_rows(&mut state);
        if round != rounds {
            mix_columns(&mut state);
        }
        add_round_key(&mut state, schedule, round);
    }
    state
}

fn decrypt_block(input: &[u8; 16], schedule: &[[u8; 4]], rounds: usize) -> [u8; 16] {
    let inverse = inverse_sbox();
    let mut state = *input;
    add_round_key(&mut state, schedule, rounds);
    for round in (1..=rounds).rev() {
        inverse_shift_rows(&mut state);
        for byte in &mut state {
            *byte = inverse[*byte as usize];
        }
        add_round_key(&mut state, schedule, round - 1);
        if round != 1 {
            inverse_mix_columns(&mut state);
        }
    }
    state
}

fn shift_rows(state: &mut [u8; 16]) {
    let original = *state;
    for row in 1..4 {
        for column in 0..4 {
            state[column * 4 + row] = original[((column + row) % 4) * 4 + row];
        }
    }
}

fn inverse_shift_rows(state: &mut [u8; 16]) {
    let original = *state;
    for row in 1..4 {
        for column in 0..4 {
            state[((column + row) % 4) * 4 + row] = original[column * 4 + row];
        }
    }
}

fn mix_columns(state: &mut [u8; 16]) {
    for column in 0..4 {
        let c = &mut state[column * 4..column * 4 + 4];
        let a: [u8; 4] = [c[0], c[1], c[2], c[3]];
        c[0] = gf_mul(a[0], 2) ^ gf_mul(a[1], 3) ^ a[2] ^ a[3];
        c[1] = a[0] ^ gf_mul(a[1], 2) ^ gf_mul(a[2], 3) ^ a[3];
        c[2] = a[0] ^ a[1] ^ gf_mul(a[2], 2) ^ gf_mul(a[3], 3);
        c[3] = gf_mul(a[0], 3) ^ a[1] ^ a[2] ^ gf_mul(a[3], 2);
    }
}

fn inverse_mix_columns(state: &mut [u8; 16]) {
    for column in 0..4 {
        let c = &mut state[column * 4..column * 4 + 4];
        let a: [u8; 4] = [c[0], c[1], c[2], c[3]];
        c[0] = gf_mul(a[0], 14) ^ gf_mul(a[1], 11) ^ gf_mul(a[2], 13) ^ gf_mul(a[3], 9);
        c[1] = gf_mul(a[0], 9) ^ gf_mul(a[1], 14) ^ gf_mul(a[2], 11) ^ gf_mul(a[3], 13);
        c[2] = gf_mul(a[0], 13) ^ gf_mul(a[1], 9) ^ gf_mul(a[2], 14) ^ gf_mul(a[3], 11);
        c[3] = gf_mul(a[0], 11) ^ gf_mul(a[1], 13) ^ gf_mul(a[2], 9) ^ gf_mul(a[3], 14);
    }
}

// ---------------------------------------------------------------------------
// MD5
// ---------------------------------------------------------------------------

/// MD5, present only because the PDF specification requires it for revisions 2
/// to 4. It is not used for anything security-critical that Titan chooses.
pub(crate) fn md5(input: &[u8]) -> [u8; 16] {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    let k: [u32; 64] =
        std::array::from_fn(|index| ((index as f64 + 1.0).sin().abs() * 4_294_967_296.0) as u32);

    let mut message = input.to_vec();
    let bit_length = (input.len() as u64).wrapping_mul(8);
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_length.to_le_bytes());

    let (mut a0, mut b0, mut c0, mut d0) =
        (0x67452301u32, 0xefcdab89u32, 0x98badcfeu32, 0x10325476u32);
    for chunk in message.chunks(64) {
        let words: [u32; 16] = std::array::from_fn(|index| {
            u32::from_le_bytes(
                chunk[index * 4..index * 4 + 4]
                    .try_into()
                    .expect("chunk is 64 bytes"),
            )
        });
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for index in 0..64 {
            let (f, g) = match index / 16 {
                0 => ((b & c) | (!b & d), index),
                1 => ((d & b) | (!d & c), (5 * index + 1) % 16),
                2 => (b ^ c ^ d, (3 * index + 5) % 16),
                _ => (c ^ (b | !d), (7 * index) % 16),
            };
            let temp = d;
            d = c;
            c = b;
            let sum = a
                .wrapping_add(f)
                .wrapping_add(k[index])
                .wrapping_add(words[g]);
            b = b.wrapping_add(sum.rotate_left(S[index]));
            a = temp;
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }

    let mut out = [0u8; 16];
    out[..4].copy_from_slice(&a0.to_le_bytes());
    out[4..8].copy_from_slice(&b0.to_le_bytes());
    out[8..12].copy_from_slice(&c0.to_le_bytes());
    out[12..].copy_from_slice(&d0.to_le_bytes());
    out
}

// ---------------------------------------------------------------------------
// SHA-2
// ---------------------------------------------------------------------------

fn sha256(input: &[u8]) -> [u8; 32] {
    crate::core::hash::sha256_bytes(input)
}

const K512: [u64; 80] = [
    0x428a2f98d728ae22,
    0x7137449123ef65cd,
    0xb5c0fbcfec4d3b2f,
    0xe9b5dba58189dbbc,
    0x3956c25bf348b538,
    0x59f111f1b605d019,
    0x923f82a4af194f9b,
    0xab1c5ed5da6d8118,
    0xd807aa98a3030242,
    0x12835b0145706fbe,
    0x243185be4ee4b28c,
    0x550c7dc3d5ffb4e2,
    0x72be5d74f27b896f,
    0x80deb1fe3b1696b1,
    0x9bdc06a725c71235,
    0xc19bf174cf692694,
    0xe49b69c19ef14ad2,
    0xefbe4786384f25e3,
    0x0fc19dc68b8cd5b5,
    0x240ca1cc77ac9c65,
    0x2de92c6f592b0275,
    0x4a7484aa6ea6e483,
    0x5cb0a9dcbd41fbd4,
    0x76f988da831153b5,
    0x983e5152ee66dfab,
    0xa831c66d2db43210,
    0xb00327c898fb213f,
    0xbf597fc7beef0ee4,
    0xc6e00bf33da88fc2,
    0xd5a79147930aa725,
    0x06ca6351e003826f,
    0x142929670a0e6e70,
    0x27b70a8546d22ffc,
    0x2e1b21385c26c926,
    0x4d2c6dfc5ac42aed,
    0x53380d139d95b3df,
    0x650a73548baf63de,
    0x766a0abb3c77b2a8,
    0x81c2c92e47edaee6,
    0x92722c851482353b,
    0xa2bfe8a14cf10364,
    0xa81a664bbc423001,
    0xc24b8b70d0f89791,
    0xc76c51a30654be30,
    0xd192e819d6ef5218,
    0xd69906245565a910,
    0xf40e35855771202a,
    0x106aa07032bbd1b8,
    0x19a4c116b8d2d0c8,
    0x1e376c085141ab53,
    0x2748774cdf8eeb99,
    0x34b0bcb5e19b48a8,
    0x391c0cb3c5c95a63,
    0x4ed8aa4ae3418acb,
    0x5b9cca4f7763e373,
    0x682e6ff3d6b2b8a3,
    0x748f82ee5defb2fc,
    0x78a5636f43172f60,
    0x84c87814a1f0ab72,
    0x8cc702081a6439ec,
    0x90befffa23631e28,
    0xa4506cebde82bde9,
    0xbef9a3f7b2c67915,
    0xc67178f2e372532b,
    0xca273eceea26619c,
    0xd186b8c721c0c207,
    0xeada7dd6cde0eb1e,
    0xf57d4f7fee6ed178,
    0x06f067aa72176fba,
    0x0a637dc5a2c898a6,
    0x113f9804bef90dae,
    0x1b710b35131c471b,
    0x28db77f523047d84,
    0x32caab7b40c72493,
    0x3c9ebe0a15c9bebc,
    0x431d67c49c100d4c,
    0x4cc5d4becb3e42b6,
    0x597f299cfc657e2a,
    0x5fcb6fab3ad6faec,
    0x6c44198c4a475817,
];

/// The SHA-512 family, which shares everything but its starting state and how
/// much of the result is kept.
fn sha512_with(initial: [u64; 8], input: &[u8], output: usize) -> Vec<u8> {
    let mut state = initial;
    let mut message = input.to_vec();
    let bit_length = (input.len() as u128).wrapping_mul(8);
    message.push(0x80);
    while message.len() % 128 != 112 {
        message.push(0);
    }
    message.extend_from_slice(&bit_length.to_be_bytes());

    for chunk in message.chunks(128) {
        let mut w = [0u64; 80];
        for (index, word) in w.iter_mut().take(16).enumerate() {
            *word = u64::from_be_bytes(
                chunk[index * 8..index * 8 + 8]
                    .try_into()
                    .expect("chunk is 128 bytes"),
            );
        }
        for index in 16..80 {
            let s0 = w[index - 15].rotate_right(1)
                ^ w[index - 15].rotate_right(8)
                ^ (w[index - 15] >> 7);
            let s1 =
                w[index - 2].rotate_right(19) ^ w[index - 2].rotate_right(61) ^ (w[index - 2] >> 6);
            w[index] = w[index - 16]
                .wrapping_add(s0)
                .wrapping_add(w[index - 7])
                .wrapping_add(s1);
        }

        let mut v = state;
        for index in 0..80 {
            let s1 = v[4].rotate_right(14) ^ v[4].rotate_right(18) ^ v[4].rotate_right(41);
            let choice = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let temp1 = v[7]
                .wrapping_add(s1)
                .wrapping_add(choice)
                .wrapping_add(K512[index])
                .wrapping_add(w[index]);
            let s0 = v[0].rotate_right(28) ^ v[0].rotate_right(34) ^ v[0].rotate_right(39);
            let majority = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let temp2 = s0.wrapping_add(majority);

            v[7] = v[6];
            v[6] = v[5];
            v[5] = v[4];
            v[4] = v[3].wrapping_add(temp1);
            v[3] = v[2];
            v[2] = v[1];
            v[1] = v[0];
            v[0] = temp1.wrapping_add(temp2);
        }
        for (slot, value) in state.iter_mut().zip(v) {
            *slot = slot.wrapping_add(value);
        }
    }

    state
        .iter()
        .flat_map(|word| word.to_be_bytes())
        .take(output)
        .collect()
}

fn sha384(input: &[u8]) -> Vec<u8> {
    sha512_with(
        [
            0xcbbb9d5dc1059ed8,
            0x629a292a367cd507,
            0x9159015a3070dd17,
            0x152fecd8f70e5939,
            0x67332667ffc00b31,
            0x8eb44a8768581511,
            0xdb0c2e0d64f98fa7,
            0x47b5481dbefa4fa4,
        ],
        input,
        48,
    )
}

fn sha512(input: &[u8]) -> Vec<u8> {
    sha512_with(
        [
            0x6a09e667f3bcc908,
            0xbb67ae8584caa73b,
            0x3c6ef372fe94f82b,
            0xa54ff53a5f1d36f1,
            0x510e527fade682d1,
            0x9b05688c2b3e6c1f,
            0x1f83d9abfb41bd6b,
            0x5be0cd19137e2179,
        ],
        input,
        64,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    #[test]
    fn md5_matches_the_published_vectors() {
        // RFC 1321, appendix A.5.
        assert_eq!(hex(&md5(b"")), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(hex(&md5(b"abc")), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            hex(&md5(b"The quick brown fox jumps over the lazy dog")),
            "9e107d9d372bb6826bd81d3542a419d6"
        );
    }

    #[test]
    fn rc4_matches_the_published_vectors() {
        // The test vectors from RFC 6229 / the original specification.
        assert_eq!(hex(&rc4(b"Key", b"Plaintext")), "bbf316e8d940af0ad3");
        assert_eq!(hex(&rc4(b"Wiki", b"pedia")), "1021bf0420");
        // RC4 is its own inverse, which is what makes one function serve both
        // directions here.
        let cipher = rc4(b"Secret", b"Attack at dawn");
        assert_eq!(rc4(b"Secret", &cipher), b"Attack at dawn");
    }

    #[test]
    fn aes_matches_the_published_vectors() {
        // FIPS-197 appendix C.1 (AES-128) and C.3 (AES-256).
        let key: Vec<u8> = (0x00..=0x0fu8).collect();
        let plain: [u8; 16] = std::array::from_fn(|i| (i as u8) * 0x11);
        let schedule = expand_key(&key);
        let cipher = encrypt_block(&plain, &schedule, 10);
        assert_eq!(hex(&cipher), "69c4e0d86a7b0430d8cdb78070b4c55a");
        assert_eq!(decrypt_block(&cipher, &schedule, 10), plain);

        let key: Vec<u8> = (0x00..=0x1fu8).collect();
        let schedule = expand_key(&key);
        let cipher = encrypt_block(&plain, &schedule, 14);
        assert_eq!(hex(&cipher), "8ea2b7ca516745bfeafc49904b496089");
        assert_eq!(decrypt_block(&cipher, &schedule, 14), plain);
    }

    #[test]
    fn sha384_and_sha512_match_the_published_vectors() {
        assert_eq!(
            hex(&sha384(b"abc")),
            "cb00753f45a35e8bb5a03d699ac65007272c32ab0eded1631a8b605a43ff5bed8086072ba1e7cc2358baeca134c825a7"
        );
        assert_eq!(
            hex(&sha512(b"abc")),
            "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
        );
    }

    #[test]
    fn a_cbc_round_trip_returns_what_went_in() {
        let key: Vec<u8> = (0..32u8).collect();
        let iv = [7u8; 16];
        let plain = b"sixteen bytes...and sixteen more";
        let cipher = aes_cbc_encrypt_raw(&key, &iv, plain);
        assert_eq!(aes_cbc_decrypt_raw(&key, &iv, &cipher), plain);
    }

    #[test]
    fn permission_bits_match_the_standard_positions() {
        let permissions = PdfPermissions {
            print_low_quality: true,
            modify: false,
            copy: true,
            annotate: false,
            fill_forms: true,
            accessibility: true,
            assemble: false,
            print_high_quality: false,
        };
        let bits = permissions.to_bits();
        assert_eq!(bits as u32 & 0b11, 0, "reserved low bits must be zero");
        assert_eq!(PdfPermissions::from_bits(bits, 6), permissions);
        assert_eq!(
            bits as u32 >> 12,
            0x000f_ffff,
            "reserved high bits must be one"
        );
    }

    #[test]
    fn revision_six_permissions_entry_decrypts_to_policy_and_marker() {
        let permissions = PdfPermissions::none();
        let protection =
            build_aes256_protection(b"deterministic source", "reader", "owner", permissions)
                .expect("valid passwords");
        let encrypted = protection
            .dictionary
            .get("Perms")
            .and_then(Object::as_bytes)
            .expect("/Perms");
        let schedule = expand_key(&protection.file_key);
        let block: [u8; 16] = encrypted.try_into().expect("one AES block");
        let plain = decrypt_block(&block, &schedule, 14);
        assert_eq!(&plain[..4], &permissions.to_bits().to_le_bytes());
        assert_eq!(&plain[4..8], &[0xff; 4]);
        assert_eq!(plain[8], b'T');
        assert_eq!(&plain[9..12], b"adb");
    }

    #[test]
    fn legacy_owner_and_user_passwords_authenticate_as_distinct_roles() {
        let (user_password, owner_password) = ("reader", "owner");
        let (permissions, revision, length) = (PdfPermissions::none().to_bits(), 2, 5);
        let file_id = b"legacy-owner-fixture";
        let owner_key = &md5(&padded(owner_password.as_bytes()))[..length];
        let owner_entry = rc4(owner_key, &padded(user_password.as_bytes()));
        let file_key = legacy_key(
            user_password,
            &owner_entry,
            permissions,
            file_id,
            revision,
            length,
            true,
        );
        let user_entry = rc4(&file_key, &PAD);
        let mut dictionary = Dictionary::new();
        dictionary.set("Filter", Object::Name("Standard".to_string()));
        dictionary.set("V", Object::Integer(1));
        dictionary.set("R", Object::Integer(revision));
        dictionary.set(
            "O",
            Object::String(owner_entry, super::super::object::StringFormat::Hex),
        );
        dictionary.set(
            "U",
            Object::String(user_entry, super::super::object::StringFormat::Hex),
        );
        dictionary.set("P", Object::Integer(permissions as i64));

        let user = Decryptor::new(&dictionary, Some((9, 0)), file_id, user_password)
            .expect("user authenticates");
        assert_eq!(user.authentication(), PdfAuthentication::User);
        let owner = Decryptor::new(&dictionary, Some((9, 0)), file_id, owner_password)
            .expect("owner authenticates");
        assert_eq!(owner.authentication(), PdfAuthentication::Owner);
        assert_eq!(owner.key, user.key);
    }
}

#[cfg(test)]
mod write_tests {
    use super::*;

    #[test]
    fn padding_always_adds_a_strippable_amount() {
        // PKCS#7's rule, and the reason for the odd-looking "already aligned
        // gains a whole block": there must *always* be padding to strip, or
        // stripping cannot tell padding from data and eats real bytes.
        for length in 0..40usize {
            let padded = pkcs7(&vec![0xAB; length]);
            assert_eq!(padded.len() % 16, 0, "length {length} is not block-aligned");
            let added = padded.len() - length;
            assert!(
                (1..=16).contains(&added),
                "length {length} gained {added} bytes of padding"
            );
            assert!(
                padded[padded.len() - 1] as usize == added,
                "the last byte must say how many were added"
            );
        }
    }

    #[test]
    fn an_encrypted_stream_declares_the_length_it_actually_has() {
        // AES prepends an initialisation vector and appends padding, so the
        // ciphertext is always longer than the plaintext. A `/Length` left at
        // the old value describes a stream that stops short. Tolerant readers
        // recover by scanning for `endstream`, which is why this is asserted
        // directly rather than through one.
        let decryptor = Decryptor {
            key: vec![0x11; 16],
            method: Method::Aes,
            per_object_key: true,
            exclude: None,
            authentication: PdfAuthentication::User,
            permissions: PdfPermissions::all(),
        };
        for plaintext in [vec![0u8; 0], vec![0u8; 16], vec![0u8; 17], vec![0u8; 100]] {
            let mut stream = Object::Stream(super::super::object::Stream {
                dict: {
                    let mut dict = Dictionary::new();
                    dict.set("Length", Object::Integer(plaintext.len() as i64));
                    dict
                },
                raw: plaintext.clone(),
            });
            decryptor.encrypt_one((7, 0), &mut stream);
            let Object::Stream(stream) = &stream else {
                panic!("encryption changed the object kind");
            };
            assert_eq!(
                stream.dict.get("Length").and_then(Object::as_i64),
                Some(stream.raw.len() as i64),
                "the declared length does not match the bytes written"
            );
            assert!(
                stream.raw.len() > plaintext.len(),
                "AES output must be longer than its input"
            );
            // And it must come back.
            assert_eq!(decryptor.decrypt((7, 0), &stream.raw), plaintext);
        }
    }
}
