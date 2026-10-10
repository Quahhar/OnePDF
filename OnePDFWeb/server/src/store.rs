//! The server's own records, in SQLite: sign-ins under way, sessions, the
//! files' rows, and usage Base has not been told about yet.
//!
//! SQLite because this is one server with one process, and the database sits
//! beside the files it describes. When the blobs move to B2 or R2 this stays
//! here: it is small, and it holds the wrapped keys, which should not travel
//! with the ciphertext they open.
//!
//! **Every function about files takes the account.** There is no way to ask
//! for a file by id alone, so no request, however it is made, reaches another
//! account's file: the primary key is (account, id), and the account always
//! comes from the session, never from the request.

use std::path::Path;
use std::str::FromStr;

use sha2::{Digest, Sha256};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Row, SqlitePool};

pub struct Store {
    pool: SqlitePool,
}

/// A sign-in this server started, as the callback finds it.
pub struct Pending {
    pub verifier: String,
    pub nonce: String,
    pub back: String,
    /// Asked with `prompt=none`: a refusal returns quietly.
    pub silent: bool,
}

/// A signed-in browser, as a request sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    pub account: String,
    pub name: String,
    pub given_name: String,
    pub email: String,
    /// Seconds since the epoch.
    pub expires_at: i64,
}

/// A file's row: everything but its contents.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileMeta {
    pub id: String,
    pub name: String,
    pub size: i64,
    pub pages: i64,
    pub starred: bool,
    pub scanned: bool,
    pub signed: bool,
    pub hash: String,
    /// Milliseconds since the epoch, as the browser keeps it.
    pub opened_at: i64,
    pub updated_at: i64,
    pub has_thumbnail: bool,
}

/// Where a file's contents are, and the key to them.
pub struct Contents {
    pub size: i64,
    pub blob_key: String,
    pub wrapped_key: Vec<u8>,
}

/// A file's thumbnail, sealed with the master key, wherever it is.
pub enum Thumbnail {
    /// In the blob store, under this key.
    Stored(String),
    /// In the `thumbnail` column, as before 2026-10-08, until moved.
    InDatabase(Vec<u8>),
}

/// One file, as `move-to-s3` goes through them.
pub struct Placement {
    pub account: String,
    pub id: String,
    pub blob_key: String,
    pub thumbnail_key: Option<String>,
    pub thumbnail_in_database: bool,
}

/// What replacing or deleting a file changes, for usage and for the sweeper.
pub struct Replaced {
    pub old_size: i64,
    pub old_blob: Option<String>,
}

impl Store {
    pub async fn open(path: &Path) -> Result<Self, sqlx::Error> {
        let options = SqliteConnectOptions::from_str(&format!("sqlite://{}", path.display()))?
            .create_if_missing(true)
            // WAL: readers do not wait for the one writer, which is what a
            // file list loading during an upload needs.
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Full)
            // Deleted rows are overwritten with zeros rather than left in the
            // file's free pages. A deleted file's row holds its name and the
            // key its contents were encrypted with; zeroed, the blob it points
            // at is unreadable even if the disk still has its bytes. Without
            // it, "deleted from the server" was true of the list and not of
            // the database file (TensorActivity's 08-implementation-log.md §22).
            .pragma("secure_delete", "ON")
            .foreign_keys(true)
            .busy_timeout(std::time::Duration::from_secs(10));
        let pool = SqlitePoolOptions::new().max_connections(4).connect_with(options).await?;
        sqlx::migrate!("./migrations").run(&pool).await?;
        Ok(Self { pool })
    }

    // ------------------------------------------------------------ sign-in --

    pub async fn begin_sign_in(
        &self,
        state: &str,
        verifier: &str,
        nonce: &str,
        back: &str,
        silent: bool,
        now: i64,
    ) -> Result<(), sqlx::Error> {
        // Ten minutes is long enough to type a password; anything older was
        // abandoned, and is cleared here rather than by a timer.
        sqlx::query("DELETE FROM signins WHERE created_at < ?")
            .bind(now - 600)
            .execute(&self.pool)
            .await?;
        sqlx::query("INSERT INTO signins (state, verifier, nonce, back, silent, created_at) VALUES (?, ?, ?, ?, ?, ?)")
            .bind(state)
            .bind(verifier)
            .bind(nonce)
            .bind(back)
            .bind(silent)
            .bind(now)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// The sign-in a callback names, removed as it is read: a code can only
    /// ever be redeemed once, by the browser that started it.
    pub async fn take_sign_in(&self, state: &str, now: i64) -> Result<Option<Pending>, sqlx::Error> {
        let row = sqlx::query("DELETE FROM signins WHERE state = ? AND created_at >= ? RETURNING verifier, nonce, back, silent")
            .bind(state)
            .bind(now - 600)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(|r| Pending {
            verifier: r.get("verifier"),
            nonce: r.get("nonce"),
            back: r.get("back"),
            silent: r.get("silent"),
        }))
    }

    // ----------------------------------------------------------- sessions --

    pub async fn create_session(&self, id: &str, session: &Session, now: i64) -> Result<(), sqlx::Error> {
        sqlx::query("DELETE FROM sessions WHERE expires_at <= ?")
            .bind(now)
            .execute(&self.pool)
            .await?;
        sqlx::query(
            "INSERT INTO sessions (id_hash, account, name, given_name, email, created_at, expires_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(digest(id))
        .bind(&session.account)
        .bind(&session.name)
        .bind(&session.given_name)
        .bind(&session.email)
        .bind(now)
        .bind(session.expires_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn session(&self, id: &str, now: i64) -> Result<Option<Session>, sqlx::Error> {
        let row = sqlx::query("SELECT account, name, given_name, email, expires_at FROM sessions WHERE id_hash = ? AND expires_at > ?")
            .bind(digest(id))
            .bind(now)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(|r| Session {
            account: r.get("account"),
            name: r.get("name"),
            given_name: r.get("given_name"),
            email: r.get("email"),
            expires_at: r.get("expires_at"),
        }))
    }

    pub async fn end_session(&self, id: &str) -> Result<(), sqlx::Error> {
        sqlx::query("DELETE FROM sessions WHERE id_hash = ?")
            .bind(digest(id))
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    // -------------------------------------------------------------- files --

    pub async fn list(&self, account: &str) -> Result<Vec<FileMeta>, sqlx::Error> {
        let rows = sqlx::query(
            "SELECT id, name, size, pages, starred, scanned, signed, hash, opened_at, updated_at,
                    (thumbnail_key IS NOT NULL OR thumbnail IS NOT NULL) AS has_thumbnail
               FROM files WHERE account = ? ORDER BY opened_at DESC",
        )
        .bind(account)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.iter().map(meta_of).collect())
    }

    pub async fn meta(&self, account: &str, id: &str) -> Result<Option<FileMeta>, sqlx::Error> {
        let row = sqlx::query(
            "SELECT id, name, size, pages, starred, scanned, signed, hash, opened_at, updated_at,
                    (thumbnail_key IS NOT NULL OR thumbnail IS NOT NULL) AS has_thumbnail
               FROM files WHERE account = ? AND id = ?",
        )
        .bind(account)
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.as_ref().map(meta_of))
    }

    pub async fn contents(&self, account: &str, id: &str) -> Result<Option<Contents>, sqlx::Error> {
        let row = sqlx::query("SELECT size, blob_key, wrapped_key FROM files WHERE account = ? AND id = ?")
            .bind(account)
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(|r| Contents {
            size: r.get("size"),
            blob_key: r.get("blob_key"),
            wrapped_key: r.get("wrapped_key"),
        }))
    }

    /// Where a file's thumbnail is: its key in the blob store, or, until
    /// `move-to-s3` has run, its sealed bytes in this database.
    pub async fn thumbnail(&self, account: &str, id: &str) -> Result<Option<Thumbnail>, sqlx::Error> {
        let row = sqlx::query("SELECT thumbnail_key, thumbnail FROM files WHERE account = ? AND id = ?")
            .bind(account)
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.and_then(|r| {
            match (r.get::<Option<String>, _>("thumbnail_key"), r.get::<Option<Vec<u8>>, _>("thumbnail")) {
                (Some(key), _) => Some(Thumbnail::Stored(key)),
                (None, Some(sealed)) => Some(Thumbnail::InDatabase(sealed)),
                (None, None) => None,
            }
        }))
    }

    /// Bytes this account's files hold here, and usage not yet in Base. The
    /// second matters: Base's `remaining` cannot know about an upload whose
    /// usage is still waiting in the outbox.
    pub async fn unrecorded(&self, account: &str) -> Result<i64, sqlx::Error> {
        let row = sqlx::query("SELECT COALESCE(SUM(delta), 0) AS pending FROM usage_outbox WHERE account = ?")
            .bind(account)
            .fetch_one(&self.pool)
            .await?;
        Ok(row.get("pending"))
    }

    pub async fn size_of(&self, account: &str, id: &str) -> Result<Option<i64>, sqlx::Error> {
        let row = sqlx::query("SELECT size FROM files WHERE account = ? AND id = ?")
            .bind(account)
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(|r| r.get("size")))
    }

    /// Notes a blob about to be written, so a crash before its row commits
    /// leaves something the sweeper will clear.
    pub async fn note_loose_blob(&self, blob_key: &str, now: i64) -> Result<(), sqlx::Error> {
        sqlx::query("INSERT OR IGNORE INTO loose_blobs (blob_key, created_at) VALUES (?, ?)")
            .bind(blob_key)
            .bind(now)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Creates or replaces a file, in one transaction with the usage it costs.
    ///
    /// The new blob stops being loose; the old one, if any, becomes loose, for
    /// the caller to delete after the commit (or the sweeper, if it cannot).
    #[allow(clippy::too_many_arguments)]
    pub async fn put(
        &self,
        account: &str,
        meta: &FileMeta,
        blob_key: &str,
        wrapped_key: &[u8],
        usage_key: &str,
        now: i64,
    ) -> Result<Replaced, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        let old = sqlx::query("SELECT size, blob_key FROM files WHERE account = ? AND id = ?")
            .bind(account)
            .bind(&meta.id)
            .fetch_optional(&mut *tx)
            .await?;
        let replaced = Replaced {
            old_size: old.as_ref().map(|r| r.get("size")).unwrap_or(0),
            old_blob: old.as_ref().map(|r| r.get("blob_key")),
        };
        sqlx::query(
            "INSERT INTO files (account, id, name, size, pages, starred, scanned, signed, hash, opened_at,
                                updated_at, blob_key, wrapped_key)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (account, id) DO UPDATE SET
                name = excluded.name, size = excluded.size, pages = excluded.pages,
                starred = excluded.starred, scanned = excluded.scanned, signed = excluded.signed,
                hash = excluded.hash, opened_at = excluded.opened_at, updated_at = excluded.updated_at,
                blob_key = excluded.blob_key, wrapped_key = excluded.wrapped_key",
        )
        .bind(account)
        .bind(&meta.id)
        .bind(&meta.name)
        .bind(meta.size)
        .bind(meta.pages)
        .bind(meta.starred)
        .bind(meta.scanned)
        .bind(meta.signed)
        .bind(&meta.hash)
        .bind(meta.opened_at)
        .bind(now * 1000)
        .bind(blob_key)
        .bind(wrapped_key)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM loose_blobs WHERE blob_key = ?")
            .bind(blob_key)
            .execute(&mut *tx)
            .await?;
        if let Some(old_blob) = &replaced.old_blob {
            sqlx::query("INSERT OR IGNORE INTO loose_blobs (blob_key, created_at) VALUES (?, ?)")
                .bind(old_blob)
                .bind(now)
                .execute(&mut *tx)
                .await?;
        }
        let delta = meta.size - replaced.old_size;
        if delta != 0 {
            sqlx::query("INSERT INTO usage_outbox (key, account, delta, created_at) VALUES (?, ?, ?, ?)")
                .bind(usage_key)
                .bind(account)
                .bind(delta)
                .bind(now)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(replaced)
    }

    /// Changes what can change without new contents: the name, the star, when
    /// it was last opened. `None` leaves a field as it is.
    pub async fn update(
        &self,
        account: &str,
        id: &str,
        name: Option<&str>,
        starred: Option<bool>,
        opened_at: Option<i64>,
        now: i64,
    ) -> Result<bool, sqlx::Error> {
        let done = sqlx::query(
            "UPDATE files SET name = COALESCE(?, name), starred = COALESCE(?, starred),
                              opened_at = COALESCE(?, opened_at), updated_at = ?
              WHERE account = ? AND id = ?",
        )
        .bind(name)
        .bind(starred)
        .bind(opened_at)
        .bind(now * 1000)
        .bind(account)
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(done.rows_affected() == 1)
    }

    /// Points a file at a new thumbnail, already stored under `key` and noted
    /// loose. `None` if there is no such file, and then `key` stays loose for
    /// the sweeper. Otherwise the previous thumbnail's key, now loose, for the
    /// caller to delete, and the thumbnail once kept in the database emptied.
    pub async fn set_thumbnail(&self, account: &str, id: &str, key: &str, now: i64) -> Result<Option<Option<String>>, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        let Some(row) = sqlx::query("SELECT thumbnail_key FROM files WHERE account = ? AND id = ?")
            .bind(account)
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
        else {
            return Ok(None);
        };
        let old: Option<String> = row.get("thumbnail_key");
        sqlx::query("UPDATE files SET thumbnail_key = ?, thumbnail = NULL WHERE account = ? AND id = ?")
            .bind(key)
            .bind(account)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM loose_blobs WHERE blob_key = ?")
            .bind(key)
            .execute(&mut *tx)
            .await?;
        if let Some(old) = &old {
            sqlx::query("INSERT OR IGNORE INTO loose_blobs (blob_key, created_at) VALUES (?, ?)")
                .bind(old)
                .bind(now)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(Some(old))
    }

    /// Every file and where its contents and thumbnail are, for `move-to-s3`.
    pub async fn placements(&self) -> Result<Vec<Placement>, sqlx::Error> {
        let rows = sqlx::query("SELECT account, id, blob_key, thumbnail_key, thumbnail IS NOT NULL AS in_db FROM files ORDER BY account, id")
            .fetch_all(&self.pool)
            .await?;
        Ok(rows
            .iter()
            .map(|r| Placement {
                account: r.get("account"),
                id: r.get("id"),
                blob_key: r.get("blob_key"),
                thumbnail_key: r.get("thumbnail_key"),
                thumbnail_in_database: r.get("in_db"),
            })
            .collect())
    }

    /// Records that a thumbnail kept in the database is now stored under
    /// `key`, and empties the column. Only if it is still where it was found,
    /// so a thumbnail set meanwhile is never overwritten.
    pub async fn moved_thumbnail(&self, account: &str, id: &str, key: &str) -> Result<bool, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        let done = sqlx::query(
            "UPDATE files SET thumbnail_key = ?, thumbnail = NULL
              WHERE account = ? AND id = ? AND thumbnail_key IS NULL AND thumbnail IS NOT NULL",
        )
        .bind(key)
        .bind(account)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        if done.rows_affected() == 1 {
            sqlx::query("DELETE FROM loose_blobs WHERE blob_key = ?")
                .bind(key)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(done.rows_affected() == 1)
    }

    /// Deletes files — one, or every one the account has — with the usage it
    /// frees. Their blobs become loose, for the caller to delete.
    pub async fn delete(&self, account: &str, id: Option<&str>, usage_key: &str, now: i64) -> Result<Vec<String>, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        let rows = sqlx::query("DELETE FROM files WHERE account = ? AND (? IS NULL OR id = ?) RETURNING size, blob_key, thumbnail_key")
            .bind(account)
            .bind(id)
            .bind(id)
            .fetch_all(&mut *tx)
            .await?;
        let freed: i64 = rows.iter().map(|r| r.get::<i64, _>("size")).sum();
        let blobs = keys_of(&rows);
        for blob in &blobs {
            sqlx::query("INSERT OR IGNORE INTO loose_blobs (blob_key, created_at) VALUES (?, ?)")
                .bind(blob)
                .bind(now)
                .execute(&mut *tx)
                .await?;
        }
        if freed != 0 {
            sqlx::query("INSERT INTO usage_outbox (key, account, delta, created_at) VALUES (?, ?, ?, ?)")
                .bind(usage_key)
                .bind(account)
                .bind(-freed)
                .bind(now)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(blobs)
    }

    // ------------------------------------------------------ housekeeping --

    /// Every account this server keeps anything for: files, a session, or
    /// usage Base has not been told yet.
    pub async fn accounts(&self) -> Result<Vec<String>, sqlx::Error> {
        let rows = sqlx::query("SELECT account FROM files UNION SELECT account FROM sessions UNION SELECT account FROM usage_outbox")
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.iter().map(|r| r.get("account")).collect())
    }

    /// Removes everything kept for an account whose TensorActivity account was
    /// deleted: its files (whose blobs become loose, for the caller to delete),
    /// its sessions, which hold its name and email address, and usage not yet
    /// sent, which Base would refuse. No usage is recorded for the files: Base
    /// deleted the account's ledger with it.
    pub async fn forget_account(&self, account: &str, now: i64) -> Result<Vec<String>, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        let rows = sqlx::query("DELETE FROM files WHERE account = ? RETURNING blob_key, thumbnail_key")
            .bind(account)
            .fetch_all(&mut *tx)
            .await?;
        let blobs = keys_of(&rows);
        for blob in &blobs {
            sqlx::query("INSERT OR IGNORE INTO loose_blobs (blob_key, created_at) VALUES (?, ?)")
                .bind(blob)
                .bind(now)
                .execute(&mut *tx)
                .await?;
        }
        sqlx::query("DELETE FROM sessions WHERE account = ?")
            .bind(account)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM usage_outbox WHERE account = ?")
            .bind(account)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(blobs)
    }

    /// Moves the write-ahead log into the database and empties it.
    ///
    /// `secure_delete` zeroes a deleted row in the database file, but in WAL
    /// mode the row's earlier versions are also in `onepdf.sqlite3-wal` until a
    /// checkpoint, and a plain checkpoint leaves the old frames in the file to
    /// be overwritten later. TRUNCATE empties it. Best effort: with a reader in
    /// the middle of something it does what it can, and the next run finishes.
    pub async fn compact(&self) -> Result<(), sqlx::Error> {
        sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)").execute(&self.pool).await?;
        Ok(())
    }

    /// Ended sessions and abandoned sign-ins. Each was cleared only when the
    /// next person signed in, so a quiet week kept every ended session, name
    /// and email address with it, for the week.
    pub async fn purge_expired(&self, now: i64) -> Result<(), sqlx::Error> {
        sqlx::query("DELETE FROM sessions WHERE expires_at <= ?")
            .bind(now)
            .execute(&self.pool)
            .await?;
        sqlx::query("DELETE FROM signins WHERE created_at < ?")
            .bind(now - 600)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Loose blobs older than `before` that no file refers to: safe to delete.
    pub async fn loose_blobs(&self, before: i64) -> Result<Vec<String>, sqlx::Error> {
        let rows = sqlx::query(
            "SELECT l.blob_key FROM loose_blobs l
              WHERE l.created_at < ?
                AND NOT EXISTS (SELECT 1 FROM files f WHERE f.blob_key = l.blob_key OR f.thumbnail_key = l.blob_key)",
        )
        .bind(before)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.iter().map(|r| r.get("blob_key")).collect())
    }

    pub async fn forget_loose_blob(&self, blob_key: &str) -> Result<(), sqlx::Error> {
        sqlx::query(
            "DELETE FROM loose_blobs WHERE blob_key = ?
                AND NOT EXISTS (SELECT 1 FROM files WHERE blob_key = ? OR thumbnail_key = ?)",
        )
        .bind(blob_key)
        .bind(blob_key)
        .bind(blob_key)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn outbox(&self, limit: i64) -> Result<Vec<(String, String, i64)>, sqlx::Error> {
        let rows = sqlx::query("SELECT key, account, delta FROM usage_outbox ORDER BY created_at LIMIT ?")
            .bind(limit)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.iter().map(|r| (r.get("key"), r.get("account"), r.get("delta"))).collect())
    }

    pub async fn recorded(&self, key: &str) -> Result<(), sqlx::Error> {
        sqlx::query("DELETE FROM usage_outbox WHERE key = ?")
            .bind(key)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn not_recorded(&self, key: &str) -> Result<(), sqlx::Error> {
        sqlx::query("UPDATE usage_outbox SET attempts = attempts + 1 WHERE key = ?")
            .bind(key)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}

fn meta_of(r: &sqlx::sqlite::SqliteRow) -> FileMeta {
    FileMeta {
        id: r.get("id"),
        name: r.get("name"),
        size: r.get("size"),
        pages: r.get("pages"),
        starred: r.get("starred"),
        scanned: r.get("scanned"),
        signed: r.get("signed"),
        hash: r.get("hash"),
        opened_at: r.get("opened_at"),
        updated_at: r.get("updated_at"),
        has_thumbnail: r.get("has_thumbnail"),
    }
}

/// The blob keys and thumbnail keys of deleted rows: every object they had.
fn keys_of(rows: &[sqlx::sqlite::SqliteRow]) -> Vec<String> {
    rows.iter()
        .flat_map(|r| [Some(r.get::<String, _>("blob_key")), r.get::<Option<String>, _>("thumbnail_key")])
        .flatten()
        .collect()
}

fn digest(text: &str) -> Vec<u8> {
    Sha256::digest(text.as_bytes()).to_vec()
}

/// An account's name in blob keys: a digest, so no subject appears in a path
/// or, later, in an object name another company holds.
pub fn account_digest(account: &str) -> String {
    let full = Sha256::digest(account.as_bytes());
    full[..16].iter().map(|b| format!("{b:02x}")).collect()
}
