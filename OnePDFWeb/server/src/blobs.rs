//! Where encrypted files, and their thumbnails, are kept.
//!
//! In Backblaze B2 since 2026-10-08 (`ONEPDF_STORAGE=s3`), at the owner's
//! request: "Don't store files in database". On this server's disk before
//! that, and still for development and the tests (`disk`). The rest of the
//! server does not know which: both keep the same contract.
//!
//! - `create` hands back a writer to a file in a staging folder. `finish`
//!   makes it visible under its key: a rename on disk, one signed PUT to the
//!   bucket. A half-written or half-sent blob is never visible.
//! - `open` streams a blob back, with its length.
//! - `delete` removes a blob for good, and is not an error when it is already
//!   gone, which is how the sweeper finishes what a crash interrupted. In the
//!   bucket that means deleting every version by id (s3.rs says why).
//! - `put_small` and `read_small` do the same in memory, for thumbnails.
//!
//! Keys are `<account digest>/<file id>/<random>`: no subject, file name or
//! anything else about the person appears in a path or an object name, which
//! matters now that objects live with another company. In the bucket they sit
//! under a prefix, `onepdf/`, since the bucket is TensorActivity's and OnePDF
//! is one product in it.
//!
//! What is stored is always ciphertext (crypto.rs), and the keys to it stay in
//! this server's database. A copy of the bucket alone decrypts nothing.

use std::path::{Path, PathBuf};
use std::pin::Pin;

use futures::TryStreamExt as _;
use sha2::{Digest, Sha256};
use tokio::fs;
use tokio::io::{AsyncRead, AsyncWriteExt};

use crate::s3::{self, Bucket, S3Error};

#[derive(Debug, thiserror::Error)]
pub enum BlobError {
    #[error("blob store: {0}")]
    Io(#[from] std::io::Error),
    #[error("blob store: a key that is not one this server makes")]
    BadKey,
    #[error("blob store: {0}")]
    S3(#[from] S3Error),
}

pub enum Blobs {
    Disk(DiskBlobs),
    S3(S3Blobs),
}

pub struct DiskBlobs {
    root: PathBuf,
}

pub struct S3Blobs {
    bucket: Bucket,
    /// Before every key in the bucket: `onepdf/`.
    prefix: String,
    /// Where an upload is written before it is sent.
    staging: PathBuf,
}

/// A blob being written. Nothing is visible under its key until `finish`.
pub struct BlobWriter<'a> {
    file: fs::File,
    temporary: PathBuf,
    target: Target<'a>,
    hasher: Sha256,
    len: u64,
}

enum Target<'a> {
    Disk(PathBuf),
    S3 { store: &'a S3Blobs, key: String },
}

/// A blob being read, and its length.
pub struct BlobReader {
    pub len: u64,
    pub body: Pin<Box<dyn AsyncRead + Send>>,
}

impl Blobs {
    pub async fn disk(root: impl Into<PathBuf>) -> Result<Self, BlobError> {
        let root = root.into();
        fs::create_dir_all(&root).await?;
        Ok(Self::Disk(DiskBlobs { root }))
    }

    /// The store `config` names: the bucket, or `data_dir/blobs`.
    pub async fn from_config(config: &crate::config::Config, http: reqwest::Client) -> Result<Self, BlobError> {
        match &config.storage {
            crate::config::Storage::Disk => Self::disk(config.data_dir.join("blobs")).await,
            crate::config::Storage::S3(s3) => {
                let signer = s3::Signer::new(&s3.key_id, &s3.secret, &s3.region);
                let bucket = Bucket::new(http, &s3.endpoint, &s3.bucket, signer)?;
                Self::s3(bucket, &s3.prefix, config.data_dir.join("staging")).await
            }
        }
    }

    /// The bucket, with `staging` for uploads on their way. Whatever a crash
    /// left in `staging` was never sent, and is cleared.
    pub async fn s3(bucket: Bucket, prefix: &str, staging: impl Into<PathBuf>) -> Result<Self, BlobError> {
        let staging = staging.into();
        if fs::try_exists(&staging).await? {
            fs::remove_dir_all(&staging).await?;
        }
        fs::create_dir_all(&staging).await?;
        Ok(Self::S3(S3Blobs {
            bucket,
            prefix: prefix.to_owned(),
            staging,
        }))
    }

    pub async fn create(&self, key: &str) -> Result<BlobWriter<'_>, BlobError> {
        valid_key(key)?;
        let (temporary, target) = match self {
            Self::Disk(disk) => {
                let destination = disk.path(key)?;
                let parent = destination.parent().expect("a key has a directory");
                fs::create_dir_all(parent).await?;
                let temporary = parent.join(format!(
                    ".{}.partial",
                    destination.file_name().and_then(|n| n.to_str()).unwrap_or("blob")
                ));
                (temporary, Target::Disk(destination))
            }
            Self::S3(store) => (
                store.staging.join(format!("{}.partial", key.replace('/', "-"))),
                Target::S3 {
                    store,
                    key: key.to_owned(),
                },
            ),
        };
        let file = fs::File::create(&temporary).await?;
        Ok(BlobWriter {
            file,
            temporary,
            target,
            hasher: Sha256::new(),
            len: 0,
        })
    }

    pub async fn open(&self, key: &str) -> Result<BlobReader, BlobError> {
        valid_key(key)?;
        match self {
            Self::Disk(disk) => {
                let file = fs::File::open(disk.path(key)?).await?;
                let len = file.metadata().await?.len();
                Ok(BlobReader { len, body: Box::pin(file) })
            }
            Self::S3(store) => {
                let response = store.bucket.get(&store.object(key)).await?;
                let len = response
                    .content_length()
                    .ok_or(S3Error::Malformed("an object without a Content-Length"))?;
                let body = response.bytes_stream().map_err(std::io::Error::other);
                Ok(BlobReader {
                    len,
                    body: Box::pin(tokio_util::io::StreamReader::new(body)),
                })
            }
        }
    }

    /// Removes a blob, for good. Not there already is not an error.
    pub async fn delete(&self, key: &str) -> Result<(), BlobError> {
        valid_key(key)?;
        match self {
            Self::Disk(disk) => match fs::remove_file(disk.path(key)?).await {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(error) => Err(error.into()),
            },
            Self::S3(store) => Ok(store.bucket.delete_all_versions(&store.object(key)).await?),
        }
    }

    /// Stores a few bytes under a key: a thumbnail.
    pub async fn put_small(&self, key: &str, bytes: Vec<u8>) -> Result<(), BlobError> {
        valid_key(key)?;
        match self {
            Self::Disk(_) => {
                let mut writer = self.create(key).await?;
                writer.write(&bytes).await?;
                writer.finish().await
            }
            Self::S3(store) => Ok(store.bucket.put_bytes(&store.object(key), bytes).await?),
        }
    }

    /// Reads back what `put_small` stored.
    pub async fn read_small(&self, key: &str) -> Result<Vec<u8>, BlobError> {
        valid_key(key)?;
        match self {
            Self::Disk(disk) => Ok(fs::read(disk.path(key)?).await?),
            Self::S3(store) => {
                let response = store.bucket.get(&store.object(key)).await?;
                let bytes = response.bytes().await.map_err(|e| S3Error::Transport(e.to_string()))?;
                Ok(bytes.to_vec())
            }
        }
    }

    /// Whether a blob is there, as `move-to-s3` checks before and after.
    /// Asked of the versions, not with a HEAD: B2 answers a HEAD for a missing
    /// object with 403, which a missing object must not be mistaken for.
    pub async fn exists(&self, key: &str) -> Result<bool, BlobError> {
        valid_key(key)?;
        match self {
            Self::Disk(disk) => Ok(fs::try_exists(disk.path(key)?).await?),
            Self::S3(store) => Ok(!store.bucket.versions(&store.object(key)).await?.is_empty()),
        }
    }
}

impl DiskBlobs {
    fn path(&self, key: &str) -> Result<PathBuf, BlobError> {
        valid_key(key)?;
        Ok(key.split('/').fold(self.root.clone(), |path, part| path.join(part)))
    }

    /// The folder blobs are kept in, for `move-to-s3`.
    pub fn root(&self) -> &Path {
        &self.root
    }
}

impl S3Blobs {
    fn object(&self, key: &str) -> String {
        format!("{}{key}", self.prefix)
    }
}

/// A key may only be what [`new_key`] makes: three segments of letters,
/// digits, `-` and `_` (an account digest, a file id as routes.rs admits them,
/// a random version). No dot, no slash inside a segment, nothing else: nothing
/// a request carries reaches a path or an object name without passing here.
fn valid_key(key: &str) -> Result<(), BlobError> {
    let parts: Vec<&str> = key.split('/').collect();
    let well_formed = parts.len() == 3
        && parts.iter().all(|part| {
            !part.is_empty() && part.len() <= 64 && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        });
    if well_formed { Ok(()) } else { Err(BlobError::BadKey) }
}

/// A prefix as the bucket's keys may start with: segments of the same
/// characters as a key's, each ending in `/`. Empty is allowed.
pub fn valid_prefix(prefix: &str) -> bool {
    prefix.is_empty()
        || (prefix.ends_with('/')
            && !prefix.ends_with("//")
            && prefix
                .trim_end_matches('/')
                .split('/')
                .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')))
}

impl BlobWriter<'_> {
    pub async fn write(&mut self, data: &[u8]) -> Result<(), BlobError> {
        self.file.write_all(data).await?;
        self.hasher.update(data);
        self.len += data.len() as u64;
        Ok(())
    }

    /// Makes the blob visible under its key: on disk, flushed and renamed into
    /// place; in the bucket, sent in one PUT whose SHA-256 is signed, then the
    /// staged copy removed whether or not it went.
    pub async fn finish(mut self) -> Result<(), BlobError> {
        self.file.flush().await?;
        self.file.sync_all().await?;
        drop(self.file);
        match self.target {
            Target::Disk(destination) => {
                fs::rename(&self.temporary, &destination).await?;
                Ok(())
            }
            Target::S3 { store, key } => {
                let sha256 = s3::hex(&self.hasher.finalize());
                let sent = store.bucket.put_file(&store.object(&key), &self.temporary, self.len, &sha256).await;
                let _ = fs::remove_file(&self.temporary).await;
                Ok(sent?)
            }
        }
    }

    /// Gives up on a blob, leaving nothing behind.
    pub async fn abandon(self) {
        drop(self.file);
        let _ = fs::remove_file(&self.temporary).await;
    }
}

/// A fresh key for a new version of a file, or of its thumbnail. The random
/// last part means a replacement never overwrites what it replaces, which
/// stays readable until the row pointing at the new one has committed.
pub fn new_key(account_digest: &str, file_id: &str) -> String {
    format!("{account_digest}/{file_id}/{}", uuid::Uuid::new_v4().simple())
}

/// Whether a path is inside a store's root, for tests.
#[cfg(test)]
pub fn is_under(root: &std::path::Path, path: &std::path::Path) -> bool {
    path.starts_with(root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;

    #[tokio::test]
    async fn a_blob_appears_only_when_finished_and_reads_back() {
        let dir = tempfile::tempdir().unwrap();
        let blobs = Blobs::disk(dir.path()).await.unwrap();
        let key = new_key("ab12", "file_1-Xy");

        let mut writer = blobs.create(&key).await.unwrap();
        writer.write(b"ciphertext").await.unwrap();
        assert!(blobs.open(&key).await.is_err(), "nothing under the key before finish");
        writer.finish().await.unwrap();

        let mut reader = blobs.open(&key).await.unwrap();
        assert_eq!(reader.len, 10);
        let mut back = Vec::new();
        reader.body.read_to_end(&mut back).await.unwrap();
        assert_eq!(back, b"ciphertext");

        blobs.delete(&key).await.unwrap();
        blobs.delete(&key).await.unwrap();
        assert!(blobs.open(&key).await.is_err());
    }

    #[tokio::test]
    async fn small_blobs_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let blobs = Blobs::disk(dir.path()).await.unwrap();
        let key = new_key("ab12", "file_1");
        blobs.put_small(&key, b"sealed thumbnail".to_vec()).await.unwrap();
        assert!(blobs.exists(&key).await.unwrap());
        assert_eq!(blobs.read_small(&key).await.unwrap(), b"sealed thumbnail");
        blobs.delete(&key).await.unwrap();
        assert!(!blobs.exists(&key).await.unwrap());
    }

    #[tokio::test]
    async fn a_key_cannot_reach_outside_the_store() {
        let dir = tempfile::tempdir().unwrap();
        let blobs = Blobs::disk(dir.path()).await.unwrap();
        for key in [
            "../etc/passwd",
            "a/b",
            "a/b/c/d",
            "ab/../cd/ef",
            "/abs/olu/te",
            "ab/cd/e.f",
            "ab//cd",
        ] {
            assert!(matches!(blobs.open(key).await, Err(BlobError::BadKey)), "{key}");
            assert!(matches!(blobs.delete(key).await, Err(BlobError::BadKey)), "{key}");
            assert!(matches!(blobs.put_small(key, vec![1]).await, Err(BlobError::BadKey)), "{key}");
        }
        let Blobs::Disk(disk) = &blobs else { unreachable!() };
        assert!(is_under(dir.path(), &disk.path(&new_key("ab", "cd")).unwrap()));
    }

    #[test]
    fn a_prefix_is_segments_ending_in_a_slash() {
        for good in ["", "onepdf/", "a/b-c_d/"] {
            assert!(valid_prefix(good), "{good}");
        }
        for bad in ["onepdf", "/onepdf/", "one pdf/", "../", "a//", "a/./"] {
            assert!(!valid_prefix(bad), "{bad}");
        }
    }
}
