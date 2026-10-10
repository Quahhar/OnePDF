-- OnePDF's server: who is signed in, and the files they keep.
--
-- `account` everywhere is the provider's subject claim for the person: the
-- same identifier Base's internal endpoints take, so usage is recorded against
-- exactly the account the file belongs to. Every query about files names it,
-- which is what keeps one account's files out of another's (routes.rs).

-- A sign-in this server started and the provider has not yet returned. Kept
-- here, not in a cookie, so the PKCE verifier never leaves the server; the
-- browser holds only the `state` that names the row.
CREATE TABLE signins (
    state       TEXT    PRIMARY KEY,
    verifier    TEXT    NOT NULL,
    nonce       TEXT    NOT NULL,
    back        TEXT    NOT NULL,
    -- Asked with prompt=none, because the person is already signed in to
    -- TensorActivity: a refusal sends them back quietly, not with an error.
    silent      INTEGER NOT NULL DEFAULT 0,
    created_at  INTEGER NOT NULL
) STRICT;

-- A signed-in browser. The cookie holds a random id; only its SHA-256 is kept,
-- so a copy of this database signs nobody in.
CREATE TABLE sessions (
    id_hash     BLOB    PRIMARY KEY,
    account     TEXT    NOT NULL,
    name        TEXT    NOT NULL,
    given_name  TEXT    NOT NULL,
    email       TEXT    NOT NULL,
    created_at  INTEGER NOT NULL,
    -- When the provider would want the password again: auth_time plus its
    -- passwordCheckLifetime. No session outlives the sign-in it came from.
    expires_at  INTEGER NOT NULL
) STRICT;

CREATE INDEX sessions_by_account ON sessions (account);

-- The files. `id` is the browser's own id for the file, unique within an
-- account only: the primary key is the pair, so two accounts using the same id
-- are two different files and can never be confused.
CREATE TABLE files (
    account       TEXT    NOT NULL,
    id            TEXT    NOT NULL,
    name          TEXT    NOT NULL,
    -- Bytes of the PDF itself: what is metered, and what the person sees.
    size          INTEGER NOT NULL,
    pages         INTEGER NOT NULL,
    starred       INTEGER NOT NULL,
    scanned       INTEGER NOT NULL,
    signed        INTEGER NOT NULL,
    -- SHA-256 of the PDF, hex: how the browser recognises a file it has.
    hash          TEXT    NOT NULL,
    opened_at     INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL,
    -- Where the encrypted contents are (blobs.rs), and the key they were
    -- encrypted with, itself encrypted with the master key (crypto.rs).
    blob_key      TEXT    NOT NULL,
    wrapped_key   BLOB    NOT NULL,
    -- The first page, small, encrypted with the master key. In this database
    -- rather than the blob store: a few kilobytes, and never metered.
    thumbnail     BLOB,
    PRIMARY KEY (account, id)
) STRICT;

-- Usage not yet recorded in Base. Written in the same transaction as the file
-- change it counts, and removed once Base has it, so an outage in Base delays
-- the count and never loses it. The key is Base's idempotency key: a retry
-- after a lost response is absorbed there rather than counted twice.
CREATE TABLE usage_outbox (
    key         TEXT    PRIMARY KEY,
    account     TEXT    NOT NULL,
    delta       INTEGER NOT NULL,
    created_at  INTEGER NOT NULL,
    attempts    INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE INDEX usage_outbox_by_account ON usage_outbox (account);

-- Blobs that may need deleting: one being written whose row has not committed
-- yet, or one a replacement or deletion has just made unreferenced. The
-- sweeper deletes any of these the files table does not refer to, so a crash
-- at any moment leaves at worst a stray blob for a few minutes, never a row
-- pointing at nothing.
CREATE TABLE loose_blobs (
    blob_key    TEXT    PRIMARY KEY,
    created_at  INTEGER NOT NULL
) STRICT;
