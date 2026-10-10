//! Files at rest: encrypted, so a copy of the blob store reads as noise.
//!
//! What this protects, said plainly, because "encrypted" invites more belief
//! than it earns. The master key lives on this server (`MASTER_KEY_FILE`), so
//! somebody who takes the whole server takes the key with it, and this server
//! can read every file: that is the "encrypted on the server" choice the owner
//! made on 2026-10-02, over end-to-end encryption. What it does protect is
//! every copy that is not the running server: the blob store when it moves to
//! Backblaze B2 or Cloudflare R2, a disk image, a backup, a stolen volume.
//!
//! Envelope encryption. Each version of each file gets its own random key; the
//! file is encrypted under it, and the key is encrypted ("wrapped") under the
//! master key and kept in the database beside the file's row. Rotating the
//! master key then means rewrapping 48-byte keys, not re-encrypting files, and
//! a key leaked for one file opens that version of that file and nothing else.
//!
//! The file itself is encrypted in 1 MiB chunks, so a 100 MB PDF never has to
//! be in memory at once — this server has 1.8 GB of it. Each chunk is
//! AES-256-GCM under the file's key, with a nonce built from a random prefix,
//! the chunk's number and whether it is the last: the STREAM construction
//! (Hoang, Reyhanitabar, Rogaway, Vizár, 2015). That is what stops chunks being
//! reordered, dropped from the end, or the file being cut short at a chunk
//! boundary without decryption failing.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use rand::RngCore;
use zeroize::Zeroizing;

/// Plaintext bytes per chunk.
pub const CHUNK: usize = 1 << 20;
/// What GCM adds to each chunk.
pub const TAG: usize = 16;

/// What every encrypted blob starts with: a format marker, the chunk size it
/// was written with, and the nonce prefix. 16 bytes.
const MAGIC: &[u8; 5] = b"OPDF\x01";
pub const HEADER: usize = 16;
const PREFIX: usize = 7;

#[derive(Debug, thiserror::Error)]
pub enum CryptoError {
    #[error("the master key must be 32 bytes, base64-encoded")]
    BadMasterKey,
    #[error("the encrypted data is damaged or is not this file's")]
    Damaged,
}

/// The key every file key is wrapped under.
pub struct MasterKey(Aes256Gcm);

impl MasterKey {
    /// From the key file's contents: 32 random bytes, base64.
    pub fn from_base64(text: &str) -> Result<Self, CryptoError> {
        use base64::Engine as _;
        let bytes = Zeroizing::new(
            base64::engine::general_purpose::STANDARD
                .decode(text.trim())
                .map_err(|_| CryptoError::BadMasterKey)?,
        );
        if bytes.len() != 32 {
            return Err(CryptoError::BadMasterKey);
        }
        Ok(Self(Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&bytes))))
    }

    /// A new key file's contents.
    pub fn generate_base64() -> String {
        use base64::Engine as _;
        let mut bytes = Zeroizing::new([0u8; 32]);
        rand::rng().fill_bytes(bytes.as_mut());
        base64::engine::general_purpose::STANDARD.encode(bytes.as_ref())
    }

    /// Encrypts a file key for keeping. `context` binds it to the account and
    /// file it belongs to: a wrapped key moved to another row will not unwrap.
    pub fn wrap(&self, key: &FileKey, context: &str) -> Vec<u8> {
        self.seal(key.0.as_ref(), context)
    }

    pub fn unwrap(&self, wrapped: &[u8], context: &str) -> Result<FileKey, CryptoError> {
        let bytes = Zeroizing::new(self.open(wrapped, context)?);
        let key: [u8; 32] = bytes.as_slice().try_into().map_err(|_| CryptoError::Damaged)?;
        Ok(FileKey(Zeroizing::new(key)))
    }

    /// Small things encrypted directly under the master key, with a random
    /// nonce: a file key, a thumbnail. Random 96-bit nonces are safe here far
    /// past the number of things this server will ever seal.
    pub fn seal(&self, plaintext: &[u8], context: &str) -> Vec<u8> {
        let mut nonce = [0u8; 12];
        rand::rng().fill_bytes(&mut nonce);
        let sealed = self
            .0
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: plaintext,
                    aad: context.as_bytes(),
                },
            )
            .expect("AES-GCM encryption does not fail for inputs this size");
        let mut out = Vec::with_capacity(12 + sealed.len());
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&sealed);
        out
    }

    pub fn open(&self, sealed: &[u8], context: &str) -> Result<Vec<u8>, CryptoError> {
        if sealed.len() < 12 + TAG {
            return Err(CryptoError::Damaged);
        }
        let (nonce, body) = sealed.split_at(12);
        self.0
            .decrypt(
                Nonce::from_slice(nonce),
                Payload {
                    msg: body,
                    aad: context.as_bytes(),
                },
            )
            .map_err(|_| CryptoError::Damaged)
    }
}

/// One file version's own key.
pub struct FileKey(Zeroizing<[u8; 32]>);

impl FileKey {
    pub fn generate() -> Self {
        let mut key = Zeroizing::new([0u8; 32]);
        rand::rng().fill_bytes(key.as_mut());
        Self(key)
    }

    fn cipher(&self) -> Aes256Gcm {
        Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(self.0.as_ref()))
    }
}

fn nonce(prefix: &[u8; PREFIX], counter: u32, last: bool) -> [u8; 12] {
    let mut nonce = [0u8; 12];
    nonce[..PREFIX].copy_from_slice(prefix);
    nonce[PREFIX..PREFIX + 4].copy_from_slice(&counter.to_be_bytes());
    nonce[11] = u8::from(last);
    nonce
}

/// Encrypts a file a chunk at a time. Feed it the plaintext in any pieces with
/// [`Encryptor::push`]; it hands back ciphertext as whole chunks fill, and
/// [`Encryptor::finish`] writes the last.
pub struct Encryptor {
    cipher: Aes256Gcm,
    prefix: [u8; PREFIX],
    counter: u32,
    pending: Vec<u8>,
}

impl Encryptor {
    /// The encryptor, and the header to write before anything it returns.
    pub fn new(key: &FileKey) -> (Self, [u8; HEADER]) {
        let mut prefix = [0u8; PREFIX];
        rand::rng().fill_bytes(&mut prefix);
        let mut header = [0u8; HEADER];
        header[..5].copy_from_slice(MAGIC);
        header[5..9].copy_from_slice(&(CHUNK as u32).to_be_bytes());
        header[9..16].copy_from_slice(&prefix);
        let encryptor = Self {
            cipher: key.cipher(),
            prefix,
            counter: 0,
            pending: Vec::with_capacity(CHUNK),
        };
        (encryptor, header)
    }

    /// More plaintext. Returns the ciphertext of every chunk it completed.
    ///
    /// A full chunk is held back until more data arrives, because whether it
    /// is the last is part of its nonce, and that is not known until either
    /// more arrives or the input ends.
    pub fn push(&mut self, mut data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        while !data.is_empty() {
            if self.pending.len() == CHUNK {
                out.extend(self.seal_pending(false));
            }
            let room = CHUNK - self.pending.len();
            let take = room.min(data.len());
            self.pending.extend_from_slice(&data[..take]);
            data = &data[take..];
        }
        out
    }

    /// The last chunk: whatever is pending, possibly nothing.
    pub fn finish(mut self) -> Vec<u8> {
        self.seal_pending(true)
    }

    fn seal_pending(&mut self, last: bool) -> Vec<u8> {
        let nonce = nonce(&self.prefix, self.counter, last);
        let sealed = self
            .cipher
            .encrypt(Nonce::from_slice(&nonce), self.pending.as_slice())
            .expect("AES-GCM encryption does not fail for inputs this size");
        self.counter = self.counter.checked_add(1).expect("fewer than 4 billion chunks");
        self.pending.clear();
        sealed
    }
}

/// Decrypts what [`Encryptor`] wrote, a chunk at a time.
pub struct Decryptor {
    cipher: Aes256Gcm,
    prefix: [u8; PREFIX],
    counter: u32,
    /// Ciphertext bytes still to come, excluding the header.
    remaining: u64,
}

impl Decryptor {
    /// From the header and the blob's total length.
    pub fn new(key: &FileKey, header: &[u8], blob_len: u64) -> Result<Self, CryptoError> {
        if header.len() != HEADER || &header[..5] != MAGIC || blob_len < (HEADER + TAG) as u64 {
            return Err(CryptoError::Damaged);
        }
        if u32::from_be_bytes(header[5..9].try_into().expect("four bytes")) as usize != CHUNK {
            return Err(CryptoError::Damaged);
        }
        let mut prefix = [0u8; PREFIX];
        prefix.copy_from_slice(&header[9..16]);
        Ok(Self {
            cipher: key.cipher(),
            prefix,
            counter: 0,
            remaining: blob_len - HEADER as u64,
        })
    }

    /// How many ciphertext bytes the next chunk is, or `None` when done.
    pub fn next_len(&self) -> Option<usize> {
        if self.remaining == 0 {
            None
        } else {
            Some(self.remaining.min((CHUNK + TAG) as u64) as usize)
        }
    }

    /// Decrypts the next chunk, which must be exactly [`Decryptor::next_len`]
    /// bytes. A chunk is the last when nothing follows it, and its nonce says
    /// whether it was written as the last: a file cut short at a chunk
    /// boundary fails here rather than decrypting to a shorter file.
    pub fn open(&mut self, chunk: &[u8]) -> Result<Vec<u8>, CryptoError> {
        if Some(chunk.len()) != self.next_len() || chunk.len() < TAG {
            return Err(CryptoError::Damaged);
        }
        let last = chunk.len() as u64 == self.remaining;
        let nonce = nonce(&self.prefix, self.counter, last);
        let plain = self
            .cipher
            .decrypt(Nonce::from_slice(&nonce), chunk)
            .map_err(|_| CryptoError::Damaged)?;
        self.counter = self.counter.checked_add(1).ok_or(CryptoError::Damaged)?;
        self.remaining -= chunk.len() as u64;
        Ok(plain)
    }
}

/// How long the encrypted form of `size` plaintext bytes is.
pub fn encrypted_len(size: u64) -> u64 {
    let chunks = size.div_ceil(CHUNK as u64).max(1);
    HEADER as u64 + size + chunks * TAG as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encrypt(key: &FileKey, data: &[u8], piece: usize) -> Vec<u8> {
        let (mut encryptor, header) = Encryptor::new(key);
        let mut out = header.to_vec();
        for part in data.chunks(piece.max(1)) {
            out.extend(encryptor.push(part));
        }
        out.extend(encryptor.finish());
        out
    }

    fn decrypt(key: &FileKey, blob: &[u8]) -> Result<Vec<u8>, CryptoError> {
        let mut decryptor = Decryptor::new(key, &blob[..HEADER.min(blob.len())], blob.len() as u64)?;
        let mut at = HEADER;
        let mut out = Vec::new();
        while let Some(len) = decryptor.next_len() {
            out.extend(decryptor.open(&blob[at..at + len])?);
            at += len;
        }
        Ok(out)
    }

    fn sample(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i * 31 % 251) as u8).collect()
    }

    #[test]
    fn every_size_round_trips_and_is_as_long_as_predicted() {
        let key = FileKey::generate();
        for len in [0, 1, CHUNK - 1, CHUNK, CHUNK + 1, 2 * CHUNK, 2 * CHUNK + 17] {
            for piece in [1 << 12, CHUNK, 3 * CHUNK] {
                let data = sample(len);
                let blob = encrypt(&key, &data, piece);
                assert_eq!(blob.len() as u64, encrypted_len(len as u64), "length of {len}");
                assert_eq!(decrypt(&key, &blob).unwrap(), data, "{len} bytes in pieces of {piece}");
            }
        }
    }

    #[test]
    fn one_changed_byte_is_refused() {
        let key = FileKey::generate();
        let mut blob = encrypt(&key, &sample(CHUNK + 10), CHUNK);
        blob[HEADER + 5] ^= 1;
        assert!(matches!(decrypt(&key, &blob), Err(CryptoError::Damaged)));
    }

    #[test]
    fn a_file_cut_at_a_chunk_boundary_is_refused() {
        // Without the last-chunk flag in the nonce this would decrypt, to the
        // first megabyte alone, and nothing would say a part was missing.
        let key = FileKey::generate();
        let blob = encrypt(&key, &sample(2 * CHUNK + 10), CHUNK);
        let cut = &blob[..HEADER + CHUNK + TAG];
        assert!(matches!(decrypt(&key, cut), Err(CryptoError::Damaged)));
    }

    #[test]
    fn swapped_chunks_are_refused() {
        let key = FileKey::generate();
        let blob = encrypt(&key, &sample(3 * CHUNK), CHUNK);
        let one = HEADER..HEADER + CHUNK + TAG;
        let two = HEADER + CHUNK + TAG..HEADER + 2 * (CHUNK + TAG);
        let mut swapped = blob.clone();
        swapped[one.clone()].copy_from_slice(&blob[two.clone()]);
        swapped[two].copy_from_slice(&blob[one]);
        assert!(matches!(decrypt(&key, &swapped), Err(CryptoError::Damaged)));
    }

    #[test]
    fn another_files_key_opens_nothing() {
        let blob = encrypt(&FileKey::generate(), &sample(100), 100);
        assert!(matches!(decrypt(&FileKey::generate(), &blob), Err(CryptoError::Damaged)));
    }

    #[test]
    fn a_wrapped_key_is_bound_to_its_file() {
        let master = MasterKey::from_base64(&MasterKey::generate_base64()).unwrap();
        let key = FileKey::generate();
        let wrapped = master.wrap(&key, "account-a/file-1");
        assert!(master.unwrap(&wrapped, "account-a/file-1").is_ok());
        // Moved to another account's row, or another file's, it opens nothing.
        assert!(master.unwrap(&wrapped, "account-b/file-1").is_err());
        assert!(master.unwrap(&wrapped, "account-a/file-2").is_err());
    }

    #[test]
    fn a_master_key_must_be_32_bytes() {
        assert!(MasterKey::from_base64("c2hvcnQ=").is_err());
        assert!(MasterKey::from_base64("not base64 at all!").is_err());
        assert!(MasterKey::from_base64(&MasterKey::generate_base64()).is_ok());
    }
}
