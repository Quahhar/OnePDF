//! `onepdf-server move-to-s3`: everything kept on this server's disk, and
//! every thumbnail kept in its database, moved to the bucket.
//!
//! Run once, with the server stopped, when `ONEPDF_STORAGE` becomes `s3`
//! (TensorActivity's 08-implementation-log.md §23 has the run). It is written
//! to be safe to run again, and to stop short rather than guess:
//!
//! - **Nothing local is deleted.** The disk's copies stay until a person has
//!   seen the server work from the bucket and removes them.
//! - **Every object is read back** from the bucket and its SHA-256 compared
//!   with the original before it counts as moved. A thumbnail's row changes
//!   only after that.
//! - **An object already in the bucket** with the same contents is left as it
//!   is. One with different contents is reported and not overwritten: keys
//!   are never reused, so that would mean something is wrong, and a person
//!   should look.
//! - **Contents found nowhere** are reported, and the run ends non-zero.

use sha2::{Digest, Sha256};
use tokio::io::AsyncReadExt as _;

use crate::blobs::{self, BlobError, Blobs};
use crate::store::{self, Store, Thumbnail};

#[derive(Debug, Default)]
pub struct Moved {
    /// Files whose contents were copied to the bucket, and their bytes.
    pub files: usize,
    pub bytes: u64,
    /// Files whose contents were already there, the same.
    pub already: usize,
    /// Thumbnails moved out of the database.
    pub thumbnails: usize,
    /// What could not be moved, and why. Empty is success.
    pub problems: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum MoveError {
    #[error("{0}")]
    Blob(#[from] BlobError),
    #[error("database: {0}")]
    Database(#[from] sqlx::Error),
}

/// Moves every file's contents from `from` to `to`, and every thumbnail held
/// in the database to `to`. `now` is for the loose-blob notes.
pub async fn move_all(store: &Store, from: &Blobs, to: &Blobs, now: i64) -> Result<Moved, MoveError> {
    let mut moved = Moved::default();
    for file in store.placements().await? {
        // Named in reports by digest and id only, never by subject or name.
        let label = format!("{}/{}", store::account_digest(&file.account), file.id);
        match move_object(from, to, &file.blob_key).await? {
            Outcome::Copied(bytes) => {
                moved.files += 1;
                moved.bytes += bytes;
            }
            Outcome::Already => moved.already += 1,
            Outcome::Problem(why) => moved.problems.push(format!("{label}: its contents {why}")),
        }
        // A thumbnail already stored as an object, on disk, as this server
        // keeps them from 2026-10-08 when `ONEPDF_STORAGE` is `disk`.
        if let Some(key) = &file.thumbnail_key {
            match move_object(from, to, key).await? {
                Outcome::Copied(_) => moved.thumbnails += 1,
                Outcome::Already => {}
                Outcome::Problem(why) => moved.problems.push(format!("{label}: its thumbnail {why}")),
            }
        }

        if file.thumbnail_in_database && file.thumbnail_key.is_none() {
            let Some(Thumbnail::InDatabase(sealed)) = store.thumbnail(&file.account, &file.id).await? else {
                continue;
            };
            let key = blobs::new_key(&store::account_digest(&file.account), &file.id);
            store.note_loose_blob(&key, now).await?;
            to.put_small(&key, sealed.clone()).await?;
            if to.read_small(&key).await? != sealed {
                moved.problems.push(format!("{label}: its thumbnail came back different; it stays in the database"));
                continue;
            }
            if store.moved_thumbnail(&file.account, &file.id, &key).await? {
                moved.thumbnails += 1;
            }
        }
    }
    Ok(moved)
}

enum Outcome {
    Copied(u64),
    Already,
    Problem(&'static str),
}

/// One object from `from` to `to`, checked by SHA-256 after it lands.
async fn move_object(from: &Blobs, to: &Blobs, key: &str) -> Result<Outcome, BlobError> {
    let here = from.exists(key).await?;
    let there = to.exists(key).await?;
    Ok(match (here, there) {
        (true, true) => {
            if sha256_of(from, key).await? == sha256_of(to, key).await? {
                Outcome::Already
            } else {
                Outcome::Problem("are different in the bucket under the same key; left as they are")
            }
        }
        (true, false) => {
            let original = sha256_of(from, key).await?;
            let bytes = copy(from, to, key).await?;
            if sha256_of(to, key).await? == original {
                Outcome::Copied(bytes)
            } else {
                Outcome::Problem("came back from the bucket different from what was sent")
            }
        }
        (false, true) => Outcome::Already,
        (false, false) => Outcome::Problem("are neither on disk nor in the bucket"),
    })
}

async fn copy(from: &Blobs, to: &Blobs, key: &str) -> Result<u64, BlobError> {
    let mut reader = from.open(key).await?;
    let mut writer = to.create(key).await?;
    let mut buffer = vec![0u8; 1 << 20];
    let mut total = 0u64;
    loop {
        let n = reader.body.read(&mut buffer).await?;
        if n == 0 {
            break;
        }
        writer.write(&buffer[..n]).await?;
        total += n as u64;
    }
    writer.finish().await?;
    Ok(total)
}

async fn sha256_of(blobs: &Blobs, key: &str) -> Result<Vec<u8>, BlobError> {
    let mut reader = blobs.open(key).await?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    loop {
        let n = reader.body.read(&mut buffer).await?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
    }
    Ok(hasher.finalize().to_vec())
}
