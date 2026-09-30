//! A signing identity: one private key, and the certificates that name it.
//!
//! # Why this is its own module
//!
//! Signing a PDF and *having something to sign it with* are separate problems.
//! [`sign`](super::sign) knows about byte ranges, `/ByteRange` and CMS; nothing
//! in it should know that a `.p12` file written by Windows in 2009 shrouds its
//! key with 3DES under a key derivation nobody else uses. That belongs here.
//!
//! # Where an identity comes from
//!
//! Two places, and the difference matters to the user:
//!
//! * **A certificate authority**, as a PKCS#12 file (`.p12`, `.pfx`) with a
//!   password. This is the real thing. If the issuer is on Adobe's Approved
//!   Trust List, Acrobat shows the signature green.
//! * **[`SigningIdentity::self_signed`]**, generated here. The cryptography is
//!   exactly as strong: the document really is sealed, and any later change
//!   really is detected, but no reader has ever heard of the issuer, so every
//!   reader says "validity unknown" rather than "valid". That is not a bug and
//!   it cannot be fixed from this side: trust is a statement about who vouched
//!   for the key, not about the mathematics.
//!
//! Both produce the same [`SigningIdentity`], so nothing downstream has a
//! special case for either.
//!
//! # Pure Rust, on purpose
//!
//! The same engine compiles to `wasm32-unknown-unknown` for the browser and to
//! Android arm64. Every primitive below is a Rust implementation for that
//! reason; there is no path here that shells out to a system crypto library,
//! and so no path that works on one platform and not another.

use cbc::cipher::{BlockDecryptMut, InnerIvInit, KeyIvInit, StreamCipher};
use cms::content_info::ContentInfo;
use cms::encrypted_data::EncryptedData;
use const_oid::db::rfc5911::ID_DATA;
use const_oid::ObjectIdentifier;
use der::asn1::{BmpString, OctetString, SetOfVec};
use der::{Any, Decode, Encode, Tag, TagNumber, Tagged};
use pkcs12::authenticated_safe::AuthenticatedSafe;
use pkcs12::digest_info::DigestInfo;
use pkcs12::kdf::{derive_key_utf8, Pkcs12KeyType};
use pkcs12::mac_data::MacData;
use pkcs12::pbe_params::{EncryptedPrivateKeyInfo, Pkcs12PbeParams};
use pkcs12::pfx::{Pfx, Version as PfxVersion};
use pkcs12::safe_bag::SafeBag;
use pkcs12::{
    PKCS_12_CERT_BAG_OID, PKCS_12_PBEWITH_SHAAND40_BIT_RC2_CBC,
    PKCS_12_PBE_WITH_SHAAND128_BIT_RC2_CBC, PKCS_12_PBE_WITH_SHAAND128_BIT_RC4,
    PKCS_12_PBE_WITH_SHAAND2_KEY_TRIPLE_DES_CBC, PKCS_12_PBE_WITH_SHAAND3_KEY_TRIPLE_DES_CBC,
    PKCS_12_PBE_WITH_SHAAND40_BIT_RC4, PKCS_12_PKCS8_KEY_BAG_OID, PKCS_12_X509_CERT_OID,
};
use pkcs8::{DecodePrivateKey, EncodePrivateKey, PrivateKeyInfo};
use rsa::traits::PublicKeyParts;
use rsa::RsaPrivateKey;
use sha2::{Digest, Sha256};
use spki::AlgorithmIdentifierOwned;
use x509_cert::builder::{Builder, CertificateBuilder, Profile};
use x509_cert::ext::pkix::{ExtendedKeyUsage, KeyUsage, KeyUsages};
use x509_cert::name::Name;
use x509_cert::serial_number::SerialNumber;
use x509_cert::time::Validity;
use x509_cert::Certificate;

use crate::core::error::{CoreError, Result};
use crate::core::time::Utc;

/// `id-keyBag`, the unencrypted form of a private key inside a `.p12`.
const PKCS_12_KEY_BAG_OID: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("1.2.840.113549.1.12.10.1.1");
/// `id-encryptedData`, the wrapper round an encrypted `SafeContents`.
const ID_ENCRYPTED_DATA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.6");
/// `id-PBES2`. Not in the OID database this crate ships, and spelling it here
/// beats reaching into a dependency's private tables.
const ID_PBES2: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.5.13");
/// `friendlyName`, the human label a `.p12` carries for a bag.
const FRIENDLY_NAME: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.20");
/// `id-kp-emailProtection`. Adobe accepts a document signature whose
/// certificate either says nothing about its purpose or names this.
const ID_KP_EMAIL_PROTECTION: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.6.1.5.5.7.3.4");
/// Adobe's own `id-adbe-documentSigning` extended key purpose.
const ID_ADBE_DOCUMENT_SIGNING: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("1.2.840.113583.1.1.5");

/// How many rounds the PKCS#12 key derivation runs when this code writes a
/// file. RFC 7292 sets no floor; 2048 is what OpenSSL has used for decades and
/// 100 000 is what anything written today should use.
const PKCS12_ITERATIONS: i32 = 100_000;

fn crypto_error(what: &str, error: impl core::fmt::Display) -> CoreError {
    CoreError::Encode(format!("{what}: {error}"))
}

// ---------------------------------------------------------------------------
// The key
// ---------------------------------------------------------------------------

/// The private half of an identity.
///
/// Only the two algorithms that document-signing certificates are actually
/// issued under. Anything else is refused by name when it is read, rather than
/// silently mis-signed.
pub enum SigningKey {
    /// RSA with PKCS#1 v1.5 padding, which is what a PDF signature uses.
    /// Boxed because an `RsaPrivateKey` is large and this enum is moved about.
    Rsa(Box<RsaPrivateKey>),
    /// ECDSA over NIST P-256.
    P256(Box<p256::ecdsa::SigningKey>),
}

impl core::fmt::Debug for SigningKey {
    /// Deliberately says nothing about the key material.
    ///
    /// A private key that reaches a log file, a crash report or an error
    /// message has stopped being private. Every other type here derives
    /// `Debug`; this one cannot.
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            SigningKey::Rsa(key) => write!(f, "Rsa({} bits, redacted)", key.n().bits()),
            SigningKey::P256(_) => write!(f, "P256(redacted)"),
        }
    }
}

impl SigningKey {
    /// Read a key from a PKCS#8 `PrivateKeyInfo`, whatever algorithm it names.
    fn from_pkcs8_der(der: &[u8]) -> Result<Self> {
        if let Ok(key) = RsaPrivateKey::from_pkcs8_der(der) {
            return Ok(SigningKey::Rsa(Box::new(key)));
        }
        if let Ok(key) = p256::ecdsa::SigningKey::from_pkcs8_der(der) {
            return Ok(SigningKey::P256(Box::new(key)));
        }
        // Name what was found, so "my certificate does not work" has an answer.
        let named = PrivateKeyInfo::from_der(der)
            .map(|info| info.algorithm.oid.to_string())
            .unwrap_or_else(|_| "unreadable".to_string());
        Err(CoreError::Encode(format!(
            "this private key uses algorithm {named}, which OnePDF cannot sign with; it signs with RSA or ECDSA P-256"
        )))
    }

    fn to_pkcs8_der(&self) -> Result<Vec<u8>> {
        let document = match self {
            SigningKey::Rsa(key) => key
                .to_pkcs8_der()
                .map_err(|error| crypto_error("could not encode the RSA key", error))?,
            SigningKey::P256(key) => key
                .to_pkcs8_der()
                .map_err(|error| crypto_error("could not encode the P-256 key", error))?,
        };
        Ok(document.as_bytes().to_vec())
    }

    /// Sign `message`: already the exact bytes to be signed, not a digest.
    ///
    /// Returns the signature and the algorithm identifier that names how it was
    /// made, because the two must agree and deciding them apart is how they
    /// stop agreeing.
    pub(crate) fn sign(&self, message: &[u8]) -> Result<(Vec<u8>, AlgorithmIdentifierOwned)> {
        match self {
            SigningKey::Rsa(key) => {
                use rsa::signature::{SignatureEncoding, Signer};
                let signer = rsa::pkcs1v15::SigningKey::<Sha256>::new((**key).clone());
                let signature = signer.sign(message);
                Ok((
                    signature.to_vec(),
                    AlgorithmIdentifierOwned {
                        // sha256WithRSAEncryption. `rsaEncryption` with a
                        // separate digest algorithm is also legal, but naming
                        // the pair is what every verifier expects to see.
                        oid: const_oid::db::rfc5912::SHA_256_WITH_RSA_ENCRYPTION,
                        parameters: Some(Any::null()),
                    },
                ))
            }
            SigningKey::P256(key) => {
                use p256::ecdsa::signature::Signer;
                let signature: p256::ecdsa::DerSignature = key.sign(message);
                Ok((
                    signature.as_bytes().to_vec(),
                    AlgorithmIdentifierOwned {
                        oid: const_oid::db::rfc5912::ECDSA_WITH_SHA_256,
                        // ECDSA takes no algorithm parameters, and writing
                        // NULL here is a common mistake that some verifiers
                        // reject outright.
                        parameters: None,
                    },
                ))
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Who the certificate says you are
// ---------------------------------------------------------------------------

/// The name to put in a certificate this code generates.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SubjectIdentity {
    pub common_name: String,
    pub organization: Option<String>,
    pub organizational_unit: Option<String>,
    pub country: Option<String>,
    pub email: Option<String>,
}

impl SubjectIdentity {
    /// Build an RFC 4514 distinguished name, escaping what has to be escaped.
    ///
    /// A comma or a plus in a common name, "Alayande, Ayokunle", would
    /// otherwise start a new attribute and produce a certificate naming
    /// somebody else.
    fn to_name(&self) -> Result<Name> {
        fn escape(value: &str) -> String {
            let mut out = String::with_capacity(value.len());
            for (index, character) in value.chars().enumerate() {
                let leading_space = character == ' ' && index == 0;
                let trailing = character == ' ' && index + character.len_utf8() == value.len();
                if matches!(
                    character,
                    ',' | '+' | '"' | '\\' | '<' | '>' | ';' | '=' | '#'
                ) || leading_space
                    || trailing
                {
                    out.push('\\');
                }
                out.push(character);
            }
            out
        }

        let common = self.common_name.trim();
        if common.is_empty() {
            return Err(CoreError::Encode(
                "a signing certificate needs a name to put on it".to_string(),
            ));
        }
        // Written most specific first, which is the order a distinguished name
        // is read in.
        let mut parts = vec![format!("CN={}", escape(common))];
        if let Some(unit) = self.organizational_unit.as_deref().map(str::trim) {
            if !unit.is_empty() {
                parts.push(format!("OU={}", escape(unit)));
            }
        }
        if let Some(organization) = self.organization.as_deref().map(str::trim) {
            if !organization.is_empty() {
                parts.push(format!("O={}", escape(organization)));
            }
        }
        if let Some(country) = self.country.as_deref().map(str::trim) {
            if !country.is_empty() {
                // X.520 defines the country as exactly two letters. A longer
                // one is not a country code and encodes to a certificate other
                // tools reject, so it is refused here rather than there.
                if country.chars().count() != 2 {
                    return Err(CoreError::Encode(format!(
                        "a certificate's country is a two-letter code, not {country:?}"
                    )));
                }
                parts.push(format!("C={}", escape(&country.to_uppercase())));
            }
        }
        if let Some(email) = self.email.as_deref().map(str::trim) {
            if !email.is_empty() {
                parts.push(format!("emailAddress={}", escape(email)));
            }
        }
        parts
            .join(",")
            .parse::<Name>()
            .map_err(|error| crypto_error("could not build the certificate's name", error))
    }
}

/// What a certificate says, for showing to a person.
///
/// Every field is what the certificate claims. None of it is verified here:
/// [`super::sign::verify_pdf_signatures`] is where claims are checked against
/// the document, and trust is a separate question again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CertificateDescription {
    pub subject: String,
    pub issuer: String,
    /// Uppercase hex, as every other tool shows a serial number.
    pub serial: String,
    /// `YYYY-MM-DDTHH:MM:SSZ`.
    pub not_before: String,
    pub not_after: String,
    /// Subject and issuer are the same name: nobody else vouched for this.
    pub self_signed: bool,
    /// SHA-256 over the certificate's DER, uppercase hex: what a person
    /// compares against a fingerprint they were given out of band.
    pub fingerprint: String,
}

/// Describe one certificate.
pub fn describe_certificate(certificate: &Certificate) -> Result<CertificateDescription> {
    let der = certificate
        .to_der()
        .map_err(|error| crypto_error("could not read the certificate", error))?;
    let subject = certificate.tbs_certificate.subject.to_string();
    let issuer = certificate.tbs_certificate.issuer.to_string();
    Ok(CertificateDescription {
        self_signed: subject == issuer,
        subject,
        issuer,
        serial: certificate
            .tbs_certificate
            .serial_number
            .as_bytes()
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect(),
        not_before: unix_to_iso(
            certificate
                .tbs_certificate
                .validity
                .not_before
                .to_unix_duration(),
        ),
        not_after: unix_to_iso(
            certificate
                .tbs_certificate
                .validity
                .not_after
                .to_unix_duration(),
        ),
        fingerprint: Sha256::digest(&der)
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect(),
    })
}

fn unix_to_iso(duration: core::time::Duration) -> String {
    Utc::from_unix_seconds(duration.as_secs()).iso8601()
}

// ---------------------------------------------------------------------------
// The identity
// ---------------------------------------------------------------------------

/// A private key and the chain of certificates that names its holder.
#[derive(Debug)]
pub struct SigningIdentity {
    key: SigningKey,
    /// The signer's own certificate first, then whatever issuers came with it.
    chain: Vec<Certificate>,
}

impl SigningIdentity {
    pub(crate) fn key(&self) -> &SigningKey {
        &self.key
    }

    /// The signer's own certificate.
    pub fn certificate(&self) -> &Certificate {
        // A `SigningIdentity` cannot be built with an empty chain: every
        // constructor below either finds a certificate or fails.
        &self.chain[0]
    }

    /// The signer's certificate, then any issuers that travelled with it.
    pub fn chain(&self) -> &[Certificate] {
        &self.chain
    }

    pub fn describe(&self) -> Result<CertificateDescription> {
        describe_certificate(self.certificate())
    }

    /// Build an identity from a key and a chain, checking they belong together.
    ///
    /// A `.p12` may hold several certificates: the signer's and its issuers,
    /// with nothing but the public keys to say which is which. Matching the
    /// key is what identifies the signer's own certificate; without this a
    /// chain in an unusual order signs under an issuer's name, which no
    /// verifier accepts.
    fn assemble(key: SigningKey, certificates: Vec<Certificate>) -> Result<Self> {
        if certificates.is_empty() {
            return Err(CoreError::Encode(
                "this file holds a private key but no certificate, so there is nothing to sign under".to_string(),
            ));
        }
        let public = public_key_der(&key)?;
        let leaf = certificates.iter().position(|certificate| {
            certificate
                .tbs_certificate
                .subject_public_key_info
                .to_der()
                .map(|der| der == public)
                .unwrap_or(false)
        });
        let Some(leaf) = leaf else {
            return Err(CoreError::Encode(
                "none of the certificates in this file match its private key; it may have been exported from more than one identity".to_string(),
            ));
        };
        let mut chain = certificates;
        chain.swap(0, leaf);
        Ok(Self { key, chain })
    }

    /// Read an identity from a PKCS#12 file.
    ///
    /// # What this has to cope with
    ///
    /// A `.p12` is a container of containers, and what is inside is encrypted
    /// under whatever scheme the exporting tool chose. Files in circulation
    /// today use PBES2 with AES; files exported by Windows and by older
    /// OpenSSL use the PKCS#12 schemes with 3DES or RC2, whose key derivation
    /// is not PBKDF2 and is implemented nowhere else in this dependency set.
    /// Refusing those would mean refusing certificates that people actually
    /// hold, so all of them are read. Nothing here *writes* a broken scheme.
    pub fn from_pkcs12(bytes: &[u8], password: &str) -> Result<Self> {
        let pfx = Pfx::from_der(bytes).map_err(|error| {
            crypto_error("this is not a readable PKCS#12 (.p12/.pfx) file", error)
        })?;
        if pfx.auth_safe.content_type != ID_DATA {
            return Err(CoreError::Encode(
                "this PKCS#12 file is signed rather than password-protected, which OnePDF cannot open".to_string(),
            ));
        }
        let auth_safe_der = pfx
            .auth_safe
            .content
            .decode_as::<OctetString>()
            .map_err(|error| crypto_error("could not read the PKCS#12 file's contents", error))?;
        let auth_safe_der = auth_safe_der.as_bytes();

        // Check the MAC before decrypting anything. A wrong password otherwise
        // surfaces as "could not parse" from deep inside a cipher, which tells
        // the user nothing about what to do.
        if let Some(mac) = pfx.mac_data.as_ref() {
            verify_mac(mac, auth_safe_der, password)?;
        }

        let safes = AuthenticatedSafe::from_der(auth_safe_der)
            .map_err(|error| crypto_error("could not read the PKCS#12 file's contents", error))?;

        let mut certificates = Vec::new();
        let mut key = None;
        for safe in safes.iter() {
            let contents = if safe.content_type == ID_DATA {
                safe.content
                    .decode_as::<OctetString>()
                    .map_err(|error| crypto_error("could not read a PKCS#12 section", error))?
                    .as_bytes()
                    .to_vec()
            } else if safe.content_type == ID_ENCRYPTED_DATA {
                let encrypted = safe.content.decode_as::<EncryptedData>().map_err(|error| {
                    crypto_error("could not read an encrypted PKCS#12 section", error)
                })?;
                let ciphertext = encrypted
                    .enc_content_info
                    .encrypted_content
                    .as_ref()
                    .ok_or_else(|| {
                        CoreError::Encode(
                            "a PKCS#12 section says it is encrypted but holds nothing".to_string(),
                        )
                    })?;
                decrypt_password_based(
                    &encrypted.enc_content_info.content_enc_alg,
                    password,
                    ciphertext.as_bytes(),
                )?
            } else {
                // A section this code does not model is skipped rather than
                // refused: the key and the certificates may well be in the
                // ones it does understand.
                continue;
            };

            // `SafeContents ::= SEQUENCE OF SafeBag`.
            for bag in Vec::<SafeBag>::from_der(&contents)
                .map_err(|error| crypto_error("could not read a PKCS#12 section", error))?
            {
                let value = bag_contents(&bag.bag_value)?;
                if bag.bag_id == PKCS_12_CERT_BAG_OID {
                    if let Some(certificate) = read_cert_bag(&value)? {
                        certificates.push(certificate);
                    }
                } else if bag.bag_id == PKCS_12_KEY_BAG_OID {
                    key = Some(SigningKey::from_pkcs8_der(&value)?);
                } else if bag.bag_id == PKCS_12_PKCS8_KEY_BAG_OID {
                    let shrouded = EncryptedPrivateKeyInfo::from_der(&value)
                        .map_err(|error| crypto_error("could not read the private key", error))?;
                    let plain = decrypt_password_based(
                        &shrouded.encryption_algorithm,
                        password,
                        shrouded.encrypted_data.as_bytes(),
                    )?;
                    key = Some(SigningKey::from_pkcs8_der(&plain)?);
                }
            }
        }

        let Some(key) = key else {
            return Err(CoreError::Encode(
                "this PKCS#12 file holds no private key, so it can verify a signature but not make one".to_string(),
            ));
        };
        Self::assemble(key, certificates)
    }

    /// Write this identity out as a PKCS#12 file, so it survives the session.
    ///
    /// The key is shrouded with PBES2: AES-256-CBC under PBKDF2-HMAC-SHA256,
    /// and the certificates are left in the clear, which is both legal and
    /// usual: a certificate is a public document. Integrity over the whole
    /// file comes from the `MacData`, which covers the certificates too.
    pub fn to_pkcs12(&self, password: &str) -> Result<Vec<u8>> {
        if password.is_empty() {
            return Err(CoreError::Encode(
                "a PKCS#12 file holds a private key and must have a password".to_string(),
            ));
        }
        let mut rng = rand_core::OsRng;

        // --- the key, shrouded ---------------------------------------------
        let pkcs8 = self.key.to_pkcs8_der()?;
        let shrouded = PrivateKeyInfo::from_der(&pkcs8)
            .map_err(|error| crypto_error("could not encode the private key", error))?
            .encrypt(&mut rng, password.as_bytes())
            .map_err(|error| crypto_error("could not protect the private key", error))?;
        let key_bag = SafeBag {
            bag_id: PKCS_12_PKCS8_KEY_BAG_OID,
            bag_value: shrouded.as_bytes().to_vec(),
            bag_attributes: Some(friendly_name(&self.describe()?.subject)?),
        };

        // --- the certificates, in the clear --------------------------------
        let mut cert_bags = Vec::with_capacity(self.chain.len());
        for certificate in &self.chain {
            let der = certificate
                .to_der()
                .map_err(|error| crypto_error("could not encode a certificate", error))?;
            let bag = pkcs12::cert_type::CertBag {
                cert_id: PKCS_12_X509_CERT_OID,
                cert_value: OctetString::new(der)
                    .map_err(|error| crypto_error("could not encode a certificate", error))?,
            };
            cert_bags.push(SafeBag {
                bag_id: PKCS_12_CERT_BAG_OID,
                bag_value: bag
                    .to_der()
                    .map_err(|error| crypto_error("could not encode a certificate", error))?,
                bag_attributes: None,
            });
        }

        let key_safe = data_content_info(
            &vec![key_bag]
                .to_der()
                .map_err(|error| crypto_error("could not assemble the PKCS#12 file", error))?,
        )?;
        let cert_safe = data_content_info(
            &cert_bags
                .to_der()
                .map_err(|error| crypto_error("could not assemble the PKCS#12 file", error))?,
        )?;

        let auth_safe = vec![key_safe, cert_safe]
            .to_der()
            .map_err(|error| crypto_error("could not assemble the PKCS#12 file", error))?;

        // --- the MAC over all of it ----------------------------------------
        let mut salt = [0u8; 20];
        fill_random(&mut salt)?;
        let mac_key =
            derive_key_utf8::<Sha256>(password, &salt, Pkcs12KeyType::Mac, PKCS12_ITERATIONS, 32)
                .map_err(|error| crypto_error("could not protect the PKCS#12 file", error))?;
        let digest = hmac_sha256(&mac_key, &auth_safe);

        let pfx = Pfx {
            version: PfxVersion::V3,
            auth_safe: data_content_info(&auth_safe)?,
            mac_data: Some(MacData {
                mac: DigestInfo {
                    algorithm: AlgorithmIdentifierOwned {
                        oid: const_oid::db::rfc5912::ID_SHA_256,
                        parameters: Some(Any::null()),
                    },
                    digest: OctetString::new(digest).map_err(|error| {
                        crypto_error("could not protect the PKCS#12 file", error)
                    })?,
                },
                mac_salt: OctetString::new(salt.to_vec())
                    .map_err(|error| crypto_error("could not protect the PKCS#12 file", error))?,
                iterations: PKCS12_ITERATIONS,
            }),
        };
        pfx.to_der()
            .map_err(|error| crypto_error("could not write the PKCS#12 file", error))
    }

    /// Generate a fresh key and a certificate for it, signed by itself.
    ///
    /// # What this is and is not
    ///
    /// It is a real, working signature: the document is sealed, and a reader
    /// will detect any later change to it. It is *not* a statement that anyone
    /// has checked who the holder is, so every reader reports the signature as
    /// "validity unknown" rather than "valid" until someone adds this
    /// certificate to their trusted list by hand. A certificate from an
    /// authority on Adobe's Approved Trust List is what removes that step, and
    /// [`SigningIdentity::from_pkcs12`] takes one with no change here.
    ///
    /// `now` is whole seconds since the Unix epoch, passed in rather than read,
    /// so a test can generate a certificate whose validity is known.
    pub fn self_signed(subject: &SubjectIdentity, valid_days: u32, now: u64) -> Result<Self> {
        if valid_days == 0 {
            return Err(CoreError::Encode(
                "a certificate that is valid for no days would be expired the moment it was made"
                    .to_string(),
            ));
        }
        // 3072 bits, not 2048: a signature outlives the document it is on, and
        // 2048 is the size everyone is being asked to move off.
        Self::self_signed_rsa(subject, 3072, valid_days, now)
    }

    /// [`SigningIdentity::self_signed`] at a key size of your choosing.
    ///
    /// Separate because the size is a real decision and not always ours to
    /// make: a hardware token or a corporate policy may require exactly 2048,
    /// and a caller that has to match one should not have to reimplement this
    /// to do it. Generation cost grows steeply with the size, so this is also
    /// how a test gets a working identity in a reasonable time.
    ///
    /// Sizes under 2048 bits are refused: they are breakable, and a signature
    /// that can be forged is worse than no signature, because it is believed.
    pub fn self_signed_rsa(
        subject: &SubjectIdentity,
        bits: usize,
        valid_days: u32,
        now: u64,
    ) -> Result<Self> {
        if bits < 2048 {
            return Err(CoreError::Encode(format!(
                "a {bits}-bit RSA key is too small to sign with: 2048 is the floor and 3072 is the default"
            )));
        }
        let mut rng = rand_core::OsRng;
        let key = RsaPrivateKey::new(&mut rng, bits)
            .map_err(|error| crypto_error("could not generate a signing key", error))?;
        Self::self_signed_with(SigningKey::Rsa(Box::new(key)), subject, valid_days, now)
    }

    /// Certify a key you already hold, under a name of your choosing.
    ///
    /// What [`SigningIdentity::self_signed`] does once it has generated a key.
    /// Separate because generating a 3072-bit RSA key takes seconds, and a
    /// caller that already has one: a test, or a user re-certifying an
    /// expiring identity without changing their key: should not pay that
    /// again.
    pub fn self_signed_with(
        key: SigningKey,
        subject: &SubjectIdentity,
        valid_days: u32,
        now: u64,
    ) -> Result<Self> {
        if valid_days == 0 {
            return Err(CoreError::Encode(
                "a certificate that is valid for no days would be expired the moment it was made"
                    .to_string(),
            ));
        }
        let SigningKey::Rsa(rsa_key) = &key else {
            // P-256 self-certification needs the ECDSA signer wired through the
            // same builder. Nothing asks for it yet, and a silent RSA
            // substitution would be worse than saying so.
            return Err(CoreError::Encode(
                "OnePDF generates RSA identities; an existing P-256 key can sign documents but cannot yet certify itself".to_string(),
            ));
        };
        let name = subject.to_name()?;
        let signing_key = rsa::pkcs1v15::SigningKey::<Sha256>::new((**rsa_key).clone());
        let public_key = rsa_key.to_public_key();

        // A serial number must be positive and unpredictable. Twenty bytes with
        // the top bit cleared is both.
        let mut serial = [0u8; 20];
        fill_random(&mut serial)?;
        serial[0] &= 0x7f;
        serial[0] |= 0x01;
        let serial = SerialNumber::new(&serial)
            .map_err(|error| crypto_error("could not generate a serial number", error))?;

        let validity = Validity {
            // Backdated five minutes. Clocks disagree, and a certificate that
            // is not yet valid on the verifier's clock fails for no reason a
            // user can act on.
            not_before: x509_cert::time::Time::UtcTime(
                der::asn1::UtcTime::from_unix_duration(core::time::Duration::from_secs(
                    now.saturating_sub(300),
                ))
                .map_err(|error| crypto_error("could not set the certificate's start", error))?,
            ),
            not_after: x509_cert::time::Time::UtcTime(
                der::asn1::UtcTime::from_unix_duration(core::time::Duration::from_secs(
                    now.saturating_add(u64::from(valid_days) * 86_400),
                ))
                .map_err(|error| crypto_error("could not set the certificate's end", error))?,
            ),
        };

        let public = spki::SubjectPublicKeyInfoOwned::from_key(public_key)
            .map_err(|error| crypto_error("could not encode the public key", error))?;

        let mut builder = CertificateBuilder::new(
            // Self-issued but not a certificate authority: this key signs
            // documents, and nothing else. A leaf profile is what says so.
            Profile::Leaf {
                issuer: name.clone(),
                enable_key_agreement: false,
                enable_key_encipherment: false,
            },
            serial,
            validity,
            name,
            public,
            &signing_key,
        )
        .map_err(|error| crypto_error("could not build a certificate", error))?;

        // Signing a document is exactly these two purposes: proving the key
        // made the signature, and not being able to deny having done so.
        builder
            .add_extension(&KeyUsage(
                KeyUsages::DigitalSignature | KeyUsages::NonRepudiation,
            ))
            .map_err(|error| crypto_error("could not build a certificate", error))?;
        // Adobe checks this list when one is present. Naming both the generic
        // purpose and Adobe's own keeps the certificate usable in Acrobat and
        // in everything else.
        builder
            .add_extension(&ExtendedKeyUsage(vec![
                ID_KP_EMAIL_PROTECTION,
                ID_ADBE_DOCUMENT_SIGNING,
            ]))
            .map_err(|error| crypto_error("could not build a certificate", error))?;

        let certificate: Certificate = builder
            .build()
            .map_err(|error| crypto_error("could not sign the certificate", error))?;

        Ok(Self {
            key,
            chain: vec![certificate],
        })
    }
}

/// The DER of a key's public half, for matching it against a certificate.
fn public_key_der(key: &SigningKey) -> Result<Vec<u8>> {
    use spki::EncodePublicKey;
    let document = match key {
        SigningKey::Rsa(key) => key.to_public_key().to_public_key_der(),
        SigningKey::P256(key) => key.verifying_key().to_public_key_der(),
    }
    .map_err(|error| crypto_error("could not read the key's public half", error))?;
    Ok(document.as_bytes().to_vec())
}

fn friendly_name(name: &str) -> Result<x509_cert::attr::Attributes> {
    let text = BmpString::from_utf8(name)
        .map_err(|error| crypto_error("could not label the identity", error))?;
    let value = SetOfVec::try_from(vec![Any::from_der(
        &text
            .to_der()
            .map_err(|error| crypto_error("could not label the identity", error))?,
    )
    .map_err(|error| crypto_error("could not label the identity", error))?])
    .map_err(|error| crypto_error("could not label the identity", error))?;
    SetOfVec::try_from(vec![x509_cert::attr::Attribute {
        oid: FRIENDLY_NAME,
        values: value,
    }])
    .map_err(|error| crypto_error("could not label the identity", error))
}

/// Wrap raw DER as a `ContentInfo` of type `id-data`.
fn data_content_info(der: &[u8]) -> Result<ContentInfo> {
    let octets = OctetString::new(der.to_vec())
        .map_err(|error| crypto_error("could not assemble the PKCS#12 file", error))?;
    Ok(ContentInfo {
        content_type: ID_DATA,
        content: Any::from_der(
            &octets
                .to_der()
                .map_err(|error| crypto_error("could not assemble the PKCS#12 file", error))?,
        )
        .map_err(|error| crypto_error("could not assemble the PKCS#12 file", error))?,
    })
}

/// The value inside a `SafeBag`, with its `[0] EXPLICIT` wrapper taken off.
///
/// `pkcs12::safe_bag::SafeBag` is asymmetric about this, and the asymmetry is
/// easy to miss: decoding keeps the whole tagged TLV in `bag_value`, while
/// encoding expects the bare value and applies the tag itself. Reading a bag
/// without this gives "expected SEQUENCE, got CONTEXT-SPECIFIC [0]" from
/// whatever tries to parse it, which is every `.p12` file in the world, not
/// only the ones written here.
fn bag_contents(bag_value: &[u8]) -> Result<Vec<u8>> {
    let any = Any::from_der(bag_value)
        .map_err(|error| crypto_error("could not read a PKCS#12 bag", error))?;
    let tagged = Tag::ContextSpecific {
        constructed: true,
        number: TagNumber::N0,
    };
    if any.tag() == tagged {
        return Ok(any.value().to_vec());
    }
    Ok(bag_value.to_vec())
}

fn read_cert_bag(der: &[u8]) -> Result<Option<Certificate>> {
    let bag = pkcs12::cert_type::CertBag::from_der(der)
        .map_err(|error| crypto_error("could not read a certificate", error))?;
    if bag.cert_id != PKCS_12_X509_CERT_OID {
        // A SDSI certificate, which nothing signs PDFs with.
        return Ok(None);
    }
    Certificate::from_der(bag.cert_value.as_bytes())
        .map(Some)
        .map_err(|error| crypto_error("could not read a certificate", error))
}

// ---------------------------------------------------------------------------
// Password-based decryption
// ---------------------------------------------------------------------------

/// Undo whatever a `.p12` file used to protect a section.
///
/// PBES2 is delegated to `pkcs5`, which implements it. The six PKCS#12 schemes
/// are not PBKDF2 and `pkcs5` does not know them, so they are done here.
fn decrypt_password_based(
    algorithm: &AlgorithmIdentifierOwned,
    password: &str,
    ciphertext: &[u8],
) -> Result<Vec<u8>> {
    let oid = algorithm.oid;

    // The modern case first.
    if oid == ID_PBES2 {
        let der = algorithm.to_der().map_err(|error| {
            crypto_error("could not read this PKCS#12 file's encryption", error)
        })?;
        let identifier = spki::AlgorithmIdentifierRef::from_der(&der).map_err(|error| {
            crypto_error("could not read this PKCS#12 file's encryption", error)
        })?;
        let scheme = pkcs5::EncryptionScheme::try_from(identifier).map_err(|error| {
            crypto_error("could not read this PKCS#12 file's encryption", error)
        })?;
        return scheme
            .decrypt(password.as_bytes(), ciphertext)
            .map(|plain| plain.to_vec())
            .map_err(|_| wrong_password());
    }

    let (cipher, key_len) = if oid == PKCS_12_PBE_WITH_SHAAND3_KEY_TRIPLE_DES_CBC {
        (Pkcs12Cipher::TripleDes, 24)
    } else if oid == PKCS_12_PBE_WITH_SHAAND2_KEY_TRIPLE_DES_CBC {
        (Pkcs12Cipher::TripleDes2Key, 16)
    } else if oid == PKCS_12_PBE_WITH_SHAAND128_BIT_RC2_CBC {
        (Pkcs12Cipher::Rc2, 16)
    } else if oid == PKCS_12_PBEWITH_SHAAND40_BIT_RC2_CBC {
        (Pkcs12Cipher::Rc2, 5)
    } else if oid == PKCS_12_PBE_WITH_SHAAND128_BIT_RC4 {
        (Pkcs12Cipher::Rc4, 16)
    } else if oid == PKCS_12_PBE_WITH_SHAAND40_BIT_RC4 {
        (Pkcs12Cipher::Rc4, 5)
    } else {
        return Err(CoreError::Encode(format!(
            "this PKCS#12 file is protected with {oid}, which OnePDF cannot open. Re-export it with a current tool and it will open"
        )));
    };

    let parameters = algorithm
        .parameters
        .as_ref()
        .ok_or_else(|| {
            CoreError::Encode("this PKCS#12 file's encryption is incomplete".to_string())
        })?
        .decode_as::<Pkcs12PbeParams>()
        .map_err(|error| crypto_error("could not read this PKCS#12 file's encryption", error))?;
    let salt = parameters.salt.as_bytes();
    let rounds = parameters.iterations;

    // The PKCS#12 derivation always uses SHA-1, whatever the cipher: the
    // scheme was defined that way and reading an existing file has to follow
    // it. Nothing here writes one.
    let key = derive_key_utf8::<sha1::Sha1>(
        password,
        salt,
        Pkcs12KeyType::EncryptionKey,
        rounds,
        key_len,
    )
    .map_err(|error| crypto_error("could not open this PKCS#12 file", error))?;

    match cipher {
        Pkcs12Cipher::Rc4 => {
            use rc4::{KeyInit as _, Rc4};
            let mut out = ciphertext.to_vec();
            let mut stream = Rc4::<rc4::consts::U256>::new_from_slice(&key)
                .map_err(|error| crypto_error("could not open this PKCS#12 file", error))?;
            stream.apply_keystream(&mut out);
            Ok(out)
        }
        Pkcs12Cipher::TripleDes | Pkcs12Cipher::TripleDes2Key | Pkcs12Cipher::Rc2 => {
            // Every one of these is a 64-bit block cipher, so the derived
            // initialisation vector is eight bytes whichever it is.
            const BLOCK: usize = 8;
            let iv =
                derive_key_utf8::<sha1::Sha1>(password, salt, Pkcs12KeyType::Iv, rounds, BLOCK)
                    .map_err(|error| crypto_error("could not open this PKCS#12 file", error))?;
            let mut buffer = ciphertext.to_vec();
            let plain_len = match cipher {
                Pkcs12Cipher::TripleDes => {
                    cbc::Decryptor::<des::TdesEde3>::new_from_slices(&key, &iv)
                        .map_err(|error| crypto_error("could not open this PKCS#12 file", error))?
                        .decrypt_padded_mut::<cbc::cipher::block_padding::Pkcs7>(&mut buffer)
                        .map_err(|_| wrong_password())?
                        .len()
                }
                Pkcs12Cipher::TripleDes2Key => {
                    cbc::Decryptor::<des::TdesEde2>::new_from_slices(&key, &iv)
                        .map_err(|error| crypto_error("could not open this PKCS#12 file", error))?
                        .decrypt_padded_mut::<cbc::cipher::block_padding::Pkcs7>(&mut buffer)
                        .map_err(|_| wrong_password())?
                        .len()
                }
                _ => {
                    // RC2's effective key length is carried separately from the
                    // key itself; the PKCS#12 schemes set it to the key's own
                    // length in bits.
                    let cipher = rc2::Rc2::new_with_eff_key_len(&key, key.len() * 8);
                    cbc::Decryptor::<rc2::Rc2>::inner_iv_slice_init(cipher, &iv)
                        .map_err(|error| crypto_error("could not open this PKCS#12 file", error))?
                        .decrypt_padded_mut::<cbc::cipher::block_padding::Pkcs7>(&mut buffer)
                        .map_err(|_| wrong_password())?
                        .len()
                }
            };
            buffer.truncate(plain_len);
            Ok(buffer)
        }
    }
}

enum Pkcs12Cipher {
    TripleDes,
    TripleDes2Key,
    Rc2,
    Rc4,
}

fn wrong_password() -> CoreError {
    CoreError::Encode("that password does not open this certificate file".to_string())
}

/// Check a `.p12` file's own integrity tag, which is also the password check.
fn verify_mac(mac: &MacData, auth_safe: &[u8], password: &str) -> Result<()> {
    let salt = mac.mac_salt.as_bytes();
    let rounds = mac.iterations;
    let expected = mac.mac.digest.as_bytes();
    let oid = mac.mac.algorithm.oid;

    let computed = if oid == const_oid::db::rfc5912::ID_SHA_256 {
        let key = derive_key_utf8::<Sha256>(password, salt, Pkcs12KeyType::Mac, rounds, 32)
            .map_err(|error| crypto_error("could not check this PKCS#12 file", error))?;
        hmac_sha256(&key, auth_safe)
    } else if oid == const_oid::db::rfc5912::ID_SHA_1 {
        let key = derive_key_utf8::<sha1::Sha1>(password, salt, Pkcs12KeyType::Mac, rounds, 20)
            .map_err(|error| crypto_error("could not check this PKCS#12 file", error))?;
        hmac_sha1(&key, auth_safe)
    } else {
        // An unknown MAC algorithm is not a reason to refuse the file: the
        // password still has to open the encrypted sections, which is a check
        // of its own.
        return Ok(());
    };

    // Constant-time comparison. A MAC check that leaks where two values first
    // differ is a MAC check an attacker can walk.
    if computed.len() != expected.len() {
        return Err(wrong_password());
    }
    let mut difference = 0u8;
    for (left, right) in computed.iter().zip(expected) {
        difference |= left ^ right;
    }
    if difference != 0 {
        return Err(wrong_password());
    }
    Ok(())
}

fn hmac_sha256(key: &[u8], message: &[u8]) -> Vec<u8> {
    use hmac::Mac;
    let mut mac = <hmac::Hmac<Sha256> as hmac::Mac>::new_from_slice(key)
        .expect("HMAC accepts a key of any length");
    mac.update(message);
    mac.finalize().into_bytes().to_vec()
}

fn hmac_sha1(key: &[u8], message: &[u8]) -> Vec<u8> {
    use hmac::Mac;
    let mut mac = <hmac::Hmac<sha1::Sha1> as hmac::Mac>::new_from_slice(key)
        .expect("HMAC accepts a key of any length");
    mac.update(message);
    mac.finalize().into_bytes().to_vec()
}

/// Fill `out` from the platform's random source.
///
/// A salt or a serial number that is not random is a real weakness, so a
/// failure here is an error rather than a fallback to something predictable.
fn fill_random(out: &mut [u8]) -> Result<()> {
    use rand_core::RngCore;
    rand_core::OsRng
        .try_fill_bytes(out)
        .map_err(|error| crypto_error("no source of randomness is available", error))
}

/// Read a certificate out of a DER or PEM file, for showing or for building a
/// chain by hand.
pub fn read_certificate(bytes: &[u8]) -> Result<Certificate> {
    if let Ok(certificate) = Certificate::from_der(bytes) {
        return Ok(certificate);
    }
    let text = core::str::from_utf8(bytes)
        .map_err(|_| CoreError::Encode("this is not a readable certificate file".to_string()))?;
    let der = pem_body(text, "CERTIFICATE")
        .ok_or_else(|| CoreError::Encode("this is not a readable certificate file".to_string()))?;
    Certificate::from_der(&der)
        .map_err(|error| crypto_error("this is not a readable certificate", error))
}

/// The bytes inside a `-----BEGIN <label>-----` block.
fn pem_body(text: &str, label: &str) -> Option<Vec<u8>> {
    let begin = format!("-----BEGIN {label}-----");
    let end = format!("-----END {label}-----");
    let start = text.find(&begin)? + begin.len();
    let finish = text[start..].find(&end)? + start;
    let base64: String = text[start..finish]
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect();
    decode_base64(&base64)
}

fn decode_base64(text: &str) -> Option<Vec<u8>> {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let mut accumulator = 0u32;
    let mut bits = 0u32;
    for byte in text.bytes() {
        if byte == b'=' {
            break;
        }
        let value = ALPHABET.iter().position(|candidate| *candidate == byte)? as u32;
        accumulator = (accumulator << 6) | value;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((accumulator >> bits) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One key for the whole binary.
    ///
    /// Generating a 3072-bit RSA key takes tens of seconds in a debug build,
    /// and none of these tests is about key generation: they are about what
    /// is done with a key. `generating_a_key_really_generates_one` is the one
    /// that pays for it.
    fn shared_key() -> SigningKey {
        use std::sync::OnceLock;
        static KEY: OnceLock<Vec<u8>> = OnceLock::new();
        let pkcs8 = KEY.get_or_init(|| {
            let key = RsaPrivateKey::new(&mut rand_core::OsRng, 2048).expect("generate");
            SigningKey::Rsa(Box::new(key))
                .to_pkcs8_der()
                .expect("encode")
        });
        let _ = SigningIdentity::self_signed_rsa;
        SigningKey::from_pkcs8_der(pkcs8).expect("decode")
    }

    /// A self-signed identity over the shared key.
    fn identity_for(subject: &SubjectIdentity, days: u32) -> Result<SigningIdentity> {
        SigningIdentity::self_signed_with(shared_key(), subject, days, NOW)
    }

    fn subject() -> SubjectIdentity {
        SubjectIdentity {
            common_name: "Ayokunle Alayande".to_string(),
            organization: Some("Quahhar".to_string()),
            organizational_unit: None,
            country: Some("NG".to_string()),
            email: Some("x@quahhar.com".to_string()),
        }
    }

    /// 2026-09-18T00:00:00Z.
    const NOW: u64 = 1_789_689_600;

    #[test]
    fn a_generated_identity_names_its_holder_and_signs_for_itself() {
        let identity = identity_for(&subject(), 365).expect("generate");
        let description = identity.describe().expect("describe");
        assert!(
            description.subject.contains("Ayokunle Alayande"),
            "{}",
            description.subject
        );
        assert!(description.self_signed, "nobody else vouched for it");
        assert_eq!(description.subject, description.issuer);
        assert_eq!(description.fingerprint.len(), 64, "SHA-256 as hex");
        assert!(
            description.not_after.starts_with("2027-09-1"),
            "{description:?}"
        );
    }

    #[test]
    fn generating_a_key_really_generates_one() {
        // The only test that pays for a 3072-bit key, because it is the only
        // one whose subject is the generation itself.
        let identity = SigningIdentity::self_signed(&subject(), 30, NOW).expect("generate");
        let SigningKey::Rsa(key) = identity.key() else {
            panic!("a generated identity is RSA");
        };
        assert_eq!(key.n().bits(), 3072, "the size the doc comment promises");
        let (signature, _) = identity.key().sign(b"anything").expect("sign");
        assert_eq!(signature.len(), 384, "3072 bits is 384 bytes of signature");
    }

    #[test]
    fn a_name_with_a_comma_in_it_stays_one_name() {
        // Unescaped, this would read as two attributes and the certificate
        // would name somebody else.
        let identity = identity_for(
            &SubjectIdentity {
                common_name: "Alayande, Ayokunle".to_string(),
                ..Default::default()
            },
            30,
        )
        .expect("generate");
        let subject = identity.describe().expect("describe").subject;
        assert!(subject.contains("Alayande\\, Ayokunle"), "{subject}");
    }

    #[test]
    fn a_country_that_is_not_a_country_code_is_refused() {
        let error = identity_for(
            &SubjectIdentity {
                common_name: "Someone".to_string(),
                country: Some("Nigeria".to_string()),
                ..Default::default()
            },
            30,
        )
        .expect_err("refused");
        assert!(error.to_string().contains("two-letter"), "{error}");
    }

    #[test]
    fn an_identity_survives_a_round_trip_through_a_pkcs12_file() {
        let identity = identity_for(&subject(), 365).expect("generate");
        let before = identity.describe().expect("describe");
        let file = identity.to_pkcs12("correct horse").expect("write");

        let read = SigningIdentity::from_pkcs12(&file, "correct horse").expect("read");
        let after = read.describe().expect("describe");
        assert_eq!(before, after, "the same certificate came back");

        // And the key came back too: the same message signs the same way.
        let (first, algorithm) = identity.key().sign(b"the message").expect("sign");
        let (second, again) = read.key().sign(b"the message").expect("sign");
        assert_eq!(first, second, "the same key signs the same bytes");
        assert_eq!(algorithm, again);
    }

    #[test]
    fn the_wrong_password_is_said_to_be_the_wrong_password() {
        let identity = identity_for(&subject(), 365).expect("generate");
        let file = identity.to_pkcs12("correct horse").expect("write");
        let error = SigningIdentity::from_pkcs12(&file, "battery staple").expect_err("refused");
        assert!(error.to_string().contains("password"), "{error}");
    }

    #[test]
    fn a_pkcs12_file_must_have_a_password() {
        let identity = identity_for(&subject(), 365).expect("generate");
        let error = identity.to_pkcs12("").expect_err("refused");
        assert!(error.to_string().contains("password"), "{error}");
    }

    #[test]
    fn something_that_is_not_a_pkcs12_file_says_so() {
        let error = SigningIdentity::from_pkcs12(b"%PDF-1.7\n", "anything").expect_err("refused");
        assert!(error.to_string().contains("PKCS#12"), "{error}");
    }

    #[test]
    fn a_certificate_reads_from_der_and_from_pem() {
        let identity = identity_for(&subject(), 30).expect("generate");
        let der = identity.certificate().to_der().expect("der");
        assert_eq!(
            read_certificate(&der).expect("der").tbs_certificate.subject,
            identity.certificate().tbs_certificate.subject
        );

        let mut pem = String::from("-----BEGIN CERTIFICATE-----\n");
        const ALPHABET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        for chunk in der.chunks(3) {
            let mut block = [0u8; 3];
            block[..chunk.len()].copy_from_slice(chunk);
            let value =
                (u32::from(block[0]) << 16) | (u32::from(block[1]) << 8) | u32::from(block[2]);
            for index in 0..4 {
                if index <= chunk.len() {
                    pem.push(ALPHABET[((value >> (18 - index * 6)) & 0x3f) as usize] as char);
                } else {
                    pem.push('=');
                }
            }
        }
        pem.push_str("\n-----END CERTIFICATE-----\n");
        assert_eq!(
            read_certificate(pem.as_bytes())
                .expect("pem")
                .tbs_certificate
                .subject,
            identity.certificate().tbs_certificate.subject
        );
    }

    #[test]
    fn a_generated_certificate_is_allowed_to_sign_documents() {
        let identity = identity_for(&subject(), 30).expect("generate");
        let extensions = identity
            .certificate()
            .tbs_certificate
            .extensions
            .as_ref()
            .expect("extensions");
        let usage = extensions
            .iter()
            .find(|extension| extension.extn_id == const_oid::db::rfc5280::ID_CE_KEY_USAGE)
            .expect("key usage");
        let usage = KeyUsage::from_der(usage.extn_value.as_bytes()).expect("key usage");
        assert!(usage.digital_signature(), "it may sign");
        assert!(usage.non_repudiation(), "and may not deny having signed");
    }

    #[test]
    fn a_key_that_does_not_match_any_certificate_is_refused() {
        let one = identity_for(&subject(), 30).expect("generate");
        // A second, genuinely different key. 1024 bits because this test is
        // about the mismatch, not about the key, and it has to generate a real
        // one to have a mismatch at all.
        let other = SigningKey::Rsa(Box::new(
            RsaPrivateKey::new(&mut rand_core::OsRng, 1024).expect("generate"),
        ));
        // That key with the first identity's certificate: a chain that would
        // sign under a name its key cannot back.
        let error =
            SigningIdentity::assemble(other, vec![one.certificate().clone()]).expect_err("refused");
        assert!(
            error.to_string().contains("match its private key"),
            "{error}"
        );
    }
}
