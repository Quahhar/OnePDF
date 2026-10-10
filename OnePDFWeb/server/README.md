# OnePDF's server

**What it is for:** keeping the PDFs of people signed in to OnePDF with their
TensorActivity account, so a file opened on a laptop is there on a phone, and
does not vanish when the browser's list of 24 recent files moves on. Everything
else OnePDF does — opening, editing, converting, signing, text recognition —
stays in the browser, and works without this server or an account.

**What it does:** signs people in with TensorActivity Accounts, keeps a session
for them, and stores, lists, returns and deletes their files, encrypted. It
tells TensorActivity Base how much each account stores, and refuses a file when
Base says there is no room.

It was asked for on 2026-10-02: "when I sign in, my PDFs will save on the
account, it shouldn't delete; TensorActivity will tell me how much storage I
have used across all apps", and "if I have document.pdf in one account, it
shouldn't be in the second account."

## Decisions, with their reasons

| Decided | Why | Rejected |
|---|---|---|
| **Signing in moves here from the page** | Once files are kept, every request must say whose. A page holding a token would hold one Base accepts — every token the provider issues to a client of the TensorActivity project names the project in its audience — readable by every script on tensoractivity.com, Oblix's included, and could not renew it, since the provider is another origin. A session cookie that is `HttpOnly` has neither problem | Tokens in the page with refresh tokens: a long-lived credential in browser storage, which the account page already refused (TensorActivity's implementation log §16.3) |
| **Confidential client** | The code a browser brings back is useless without this server's secret | Public client from the server: PKCE alone, and a server can keep a secret |
| **Files keyed by (account, id), account from the session only** | "Not in the second account" as a property of the schema, not of each handler remembering. Another account's file answers 404, as if it never existed | 403: confirms the id exists |
| **Encrypted on the server, key on the server** | The owner's choice over end-to-end encryption. It protects every copy that is not the running server — the blob store once it moves to B2/R2, disk images, backups. It does not protect against somebody who takes the server, and the privacy page says so | End-to-end: needs Base's key custody and a recovery phrase; lose it, lose the files |
| **Per-file keys wrapped by a master key; 1 MiB chunks, STREAM nonces** | A leaked file key opens one version of one file. Chunks keep a 100 MB file out of memory on a 1.8 GB machine; the nonce carries the chunk number and a last-chunk flag, so reordering or truncation fails to decrypt | One key for everything; whole-file GCM |
| **Backblaze B2 since 2026-10-08** (`ONEPDF_STORAGE=s3`) | The owner's choice, made with a bucket to test against. Files and thumbnails are objects under `onepdf/` in `tensoractivity-cloud`; the database keeps what a list shows and the wrapped keys, so a copy of the bucket decrypts nothing. Deleting removes every version by id: B2's plain DELETE only hides, and leaves a marker on a missing key. One PUT per object, its SHA-256 signed. `disk` stays for development and the tests. TensorActivity's implementation log §23 has the probes, the move and its checks | `aws-sdk-s3`: two hundred crates for four requests (`s3.rs` signs SigV4 itself, tested on AWS's examples). Deleting through the bucket's lifecycle: a day late. Multipart: never cancelled in this bucket |
| **Thumbnails are objects too** (2026-10-08) | "Don't store files in database". `files.thumbnail_key`; the old `thumbnail` column, empty since the move, is dropped in the next release | Dropping it in the same release: migrations run before anything can move them |
| **SQLite** | One process, one machine; small; holds the wrapped keys, which should not travel with the ciphertext | A second Postgres: another service to run for a few kilobytes of rows |
| **Usage through an outbox** | Written in the same transaction as the file change; sent to Base after; retried with Base's idempotency key. An outage in Base delays a count and never loses or doubles it | Calling Base inside the request: a Base outage would either lose the count or fail the save |
| **Quota from Base, fail closed** | Base owns allowances (`products[onepdf].remaining`, TensorActivity's log §13.4). If Base cannot be asked, nothing is saved, and the page says the file is still on the device | Saving anyway: a way round any quota is to save while Base is down |
| **One session for the whole site** | Signed in to TensorActivity, OnePDF signs in by itself: `GET /auth/signin?silent=1` asks the provider with `prompt=none`, which answers at once, and a refusal returns quietly rather than as an error. Its session lasts as long as the account session — `auth_time` plus the provider's `passwordCheckLifetime` (one year since 2026-10-03; it was 30 days) — and no longer, and the same round trip follows a newer sign-in elsewhere. The page asks only when the site's `ta_signed_in` cookie says somebody is signed in, once per answer, and never while a document is open | A longer session of OnePDF's own: it would outlive the account session it came from |
| **A deleted account's files go too** (2026-10-08) | Every ten minutes the sweeper asks Base, about each account it keeps anything for, whether it was deleted (`GET /v1/internal/accounts/{subject}`, Base's 02-api-contract.md §8.2), and on a 410 deletes its files, blobs, sessions and unsent usage (`routes::forget_deleted`). Asking finds deletions made while this server was down. Base deletes the account's ledger itself, so nothing is recorded for the files. The privacy page promises "within an hour" | A notice from Base on deletion: one that is missed, because this server was down, keeps the files for good. Asking Base's usage endpoint instead: before 2026-10-08 that re-created the account it was asked about |
| **Deleted means unreadable on disk** (2026-10-08) | `secure_delete` zeroes a deleted row in the database file, and each sweep empties the write-ahead log (`Store::compact`). A deleted file's row held its name and its wrapped key; zeroed, its blob cannot be decrypted even where the disk still has the bytes. A test reads every file under the data folder for a deleted file's name | Leaving it to SQLite: free pages kept deleted rows, and the WAL kept them until overwritten |
| **One refused usage entry does not stop the queue** (2026-10-08) | A 410 drops the entry (the account is gone, and Base would never take it), and a 4xx about one entry leaves it and goes on. The outbox used to stop at the first refusal, so one deleted account's record held up everybody's | |
| **`base:usage`, not `base:service`** | This server faces the internet and parses uploads; its credential can record and read usage and nothing else. `base:service` could give any account a paid plan | |

## Running it

```sh
docker compose --profile setup run --rm keygen     # once: the master key
bash /var/TensorActivity/deploy/zitadel/onepdf.sh  # once, and to rotate: its two provider credentials
docker compose up -d --build
```

It listens on `127.0.0.1:8095`. nginx serves it at `/onepdf/api/` on
tensoractivity.com, stripping the prefix (TensorActivity's
`deploy/nginx/tensoractivity.com.conf`), with uploads streamed through
(`proxy_request_buffering off`).

**Back up the master key, apart from the data.** It is the `onepdf_key`
volume's `master.key`. Without it no stored file can be read again, and the
server never writes a new one over an old one. With it and a copy of the data,
every file can be.

The data is the `onepdf_data` volume: `onepdf.sqlite3` and `blobs/`. **Nothing
backs it up yet**: that is the first open item below.

## Tests

| | |
|---|---|
| `cargo test` | 21 unit tests (encryption round trips and tampering, blob keys that cannot escape the store, ID token checks, SigV4 against AWS's examples) and 23 against the API with a stand-in provider and Base: two accounts that cannot see, read, change or delete each other's files; usage recorded once, through an outage; a full account refused; damaged uploads refused; signing out here and elsewhere; silent sign-in, and its quiet refusal; writes from another site refused; a deleted TensorActivity account's files, blobs and sessions deleted, and its usage dropped without holding up anybody else's; nothing deleted when Base cannot say; a deleted file's name gone from every file on disk; thumbnails as objects; `move-to-s3` moving, checking and re-running |
| `cargo test --test api -- --ignored live_` with `ONEPDF_TEST_S3_*` | The real bucket, under a fresh `_test/` prefix: a 3 MB file up and back, a thumbnail, a replacement and a delete leaving no version, a deleted account; the move, byte for byte |
| `../web: npm run test:account-storage` | Chrome, the built site, this server, stand-ins for the provider and Base: the owner's two-account test in a browser, sign-out clearing the browser, the menu's storage |
| `../web: npm run test:signin -- --live` | The real provider, through the published site |

## Live

Since 2026-10-02 20:05 UTC, at tensoractivity.com/onepdf/api/. The deploy and
its live checks are in TensorActivity's `08-implementation-log.md` §18.5.

## Open

0. **Back up the master key off the server** (`onepdf_key` volume), if that
   has not been done since the deploy.
1. **No backups of the bucket.** It keeps only the last version, so a deleted
   file is gone, which is the intent. Storage is no longer bounded by this
   server's disk (that half closed 2026-10-08).
1a. **Drop `files.thumbnail`** (migration 0003). The disk's old copies,
   `/data/blobs`, were removed on 2026-10-08 at 13:14.
2. ~~**Deleting the TensorActivity account does not delete OnePDF's files.**~~
   Closed 2026-10-08: the sweeper asks Base and deletes them (Decisions,
   above). Kept here, struck, because it was true from 2026-10-02 to then.
3. **No rate limit of its own** beyond one write at a time per account and the
   quota.
