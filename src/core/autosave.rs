//! Not losing an afternoon's work.
//!
//! `SHIP.md` task 14, which words the stakes plainly: *a spreadsheet that loses
//! an afternoon's work is not shippable at any feature count, and it is the
//! single most reliable way to lose a user permanently.*
//!
//! # Where the line between this and the host is, and why it is there
//!
//! **Rust never touches the filesystem.** That is not an omission — an Android
//! `Uri` obtained through the system picker cannot be held here, so the host
//! reads and writes every byte and passes them across the bridge. Every part of
//! this file respects that: it decides *what* to write and *when*, produces the
//! bytes, and hands them over. The host owns the directory, the file names and
//! the cleanup.
//!
//! That split also makes the whole thing testable without a filesystem, which
//! is why the tests at the bottom exercise real crash and conflict scenarios
//! rather than mocking a disk.
//!
//! # The two failures this is for, and they are different
//!
//! * **A crash.** The process dies with unsaved work in memory. The answer is a
//!   periodic snapshot and, on the next launch, an offer to recover it. The
//!   snapshot is a *complete document*, so recovery is an ordinary open.
//! * **A file that moved under you.** Something else — Dropbox, a colleague, a
//!   second window — rewrote the file while it was open here. Saving over it
//!   silently destroys their work, which is the same afternoon lost, just
//!   somebody else's. The answer is to notice and refuse.
//!
//! # What is deliberately *not* snapshotted, and what it would take
//!
//! `SHIP.md` says *"the open workbook plus its undo stack"*. The workbook is
//! here; the undo stack is not, and that is a measured decision rather than an
//! oversight.
//!
//! A grid edit pushes `Change::Structure(Box<Workbook>)` — a **complete clone of
//! the workbook** — because that is what makes undo of a structural change
//! exact. The stack holds up to a few hundred of them. Snapshotting it would
//! mean writing hundreds of copies of the document every thirty seconds, which
//! for the 100 MB workbook `SHIP.md` task 16 asks about is tens of gigabytes of
//! disk per minute. It would also need a serialisation of the entire workbook
//! model, which does not exist and would become a second file format to keep
//! correct.
//!
//! Excel's own AutoRecover makes the same call: it recovers the document, not
//! the undo history. Doing it properly means a *journal* — recording each
//! operation rather than each resulting state — and that is a real piece of work
//! that belongs beside the operation log, not bolted onto a snapshot.
//!
//! So: recovery restores the work. It does not restore the ability to undo what
//! happened before the crash, and [`Snapshot::keeps_undo_history`] says so out
//! loud rather than leaving a host to assume either way.

use crate::codec::FormatId;
use crate::core::hash::sha256_hex;
use crate::core::refusal::{Refusal, RefusalKind};

/// How often a snapshot is taken, when there is anything to take.
///
/// Excel's default is ten minutes, Word's is ten, LibreOffice's is fifteen.
/// Thirty seconds instead, because all three of those defaults were set when a
/// snapshot meant a disk seek and this one is a memory copy and a write the
/// host schedules — and because *"I lost ten minutes"* is still an answer
/// nobody accepts.
pub const DEFAULT_INTERVAL_SECONDS: u64 = 30;

/// A complete document, ready for the host to write somewhere it will survive.
#[derive(Debug, Clone)]
pub struct Snapshot {
    /// The document as it would be saved. An ordinary file of its format, so
    /// recovering it is an ordinary open and a user can also just find it.
    pub bytes: Vec<u8>,
    /// The format the bytes are in, so a recovery knows how to open them.
    pub format: FormatId,
    /// The revision this was taken at. A host compares it with the document's
    /// current revision to know whether the snapshot is still current.
    pub revision: u64,
    /// SHA-256 of `bytes`, so a truncated or half-written snapshot can be
    /// detected rather than opened.
    pub digest: String,
    /// Unix seconds, for the *"recovered from 14:32"* a user needs in order to
    /// decide whether they want it.
    pub taken_at: u64,
}

impl Snapshot {
    /// Whether recovering this restores the undo stack. It does not; see the
    /// module note for the measurement behind that.
    pub const fn keeps_undo_history(&self) -> bool {
        false
    }

    /// Whether these bytes are the ones the digest was taken over.
    ///
    /// A snapshot is written while the process may be about to die, so a
    /// half-written one is the expected case rather than the exotic one.
    /// Opening a truncated workbook and calling it recovered work is worse than
    /// admitting the snapshot is unusable.
    pub fn is_intact(&self) -> bool {
        sha256_hex(&self.bytes) == self.digest
    }
}

/// When to take the next one.
///
/// Deliberately a policy object with no I/O and no clock of its own: the host
/// passes the time, which makes every scenario below testable and makes the
/// interval configurable without this file knowing how.
#[derive(Debug, Clone)]
pub struct Autosave {
    interval: u64,
    /// The revision the last snapshot was taken at, or `None` for never.
    snapshotted: Option<u64>,
    taken_at: u64,
    /// Set once a snapshot has been superseded by a real save, so a host can
    /// delete it. Kept rather than acted on here, because deleting is I/O.
    superseded: bool,
}

impl Default for Autosave {
    fn default() -> Self {
        Autosave::new(DEFAULT_INTERVAL_SECONDS)
    }
}

impl Autosave {
    pub fn new(interval_seconds: u64) -> Self {
        Autosave {
            // A zero interval would mean snapshotting on every keystroke, which
            // is a way to make an editor unusable rather than safe.
            interval: interval_seconds.max(1),
            snapshotted: None,
            taken_at: 0,
            superseded: false,
        }
    }

    pub fn interval_seconds(&self) -> u64 {
        self.interval
    }

    /// Whether a snapshot is worth taking now.
    ///
    /// Three conditions, and each one is there to stop a specific waste:
    ///
    /// * **The document has unsaved work.** A clean document has nothing to
    ///   recover; snapshotting it writes a copy of a file that already exists.
    /// * **Something changed since the last snapshot.** A user who walks away
    ///   mid-edit should not have the same bytes rewritten every thirty seconds
    ///   for an hour, which on a phone is a battery cost and on any device is a
    ///   pointless write cycle.
    /// * **The interval has passed.** Encoding a large workbook is real work —
    ///   `SHIP.md` task 16 measures it — and doing it per keystroke would make
    ///   typing stutter.
    pub fn due(&self, revision: u64, dirty: bool, now: u64) -> bool {
        if !dirty {
            return false;
        }
        match self.snapshotted {
            None => true,
            Some(taken) => revision != taken && now.saturating_sub(self.taken_at) >= self.interval,
        }
    }

    /// Record that one was taken.
    pub fn took(&mut self, snapshot: &Snapshot) {
        self.snapshotted = Some(snapshot.revision);
        self.taken_at = snapshot.taken_at;
        self.superseded = false;
    }

    /// Record that the document was saved for real, so any snapshot on disk is
    /// now stale and the host may delete it.
    pub fn saved(&mut self) {
        self.superseded = self.snapshotted.is_some();
        self.snapshotted = None;
    }

    /// Whether a snapshot the host wrote is now redundant.
    pub fn snapshot_is_stale(&self) -> bool {
        self.superseded
    }

    /// The revision the outstanding snapshot was taken at, if any.
    pub fn snapshot_revision(&self) -> Option<u64> {
        self.snapshotted
    }
}

// ---------------------------------------------------------------------------
// The file that moved under you
// ---------------------------------------------------------------------------

/// What the document knows about the bytes it was opened from.
///
/// A digest rather than a modification time on purpose. An mtime is the obvious
/// choice and it is wrong in both directions: a sync client can rewrite a file
/// with the same mtime, and a backup tool can touch one without changing a
/// byte. Hashing what was opened costs one pass over bytes already in memory
/// and answers the question actually being asked — *are these still the bytes I
/// am editing a copy of?*
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFingerprint {
    pub digest: String,
    pub bytes: usize,
}

impl SourceFingerprint {
    pub fn of(bytes: &[u8]) -> Self {
        SourceFingerprint {
            digest: sha256_hex(bytes),
            bytes: bytes.len(),
        }
    }
}

/// Whether the file on disk is still the one this document was opened from.
///
/// `current` is what the host just read from the file, or its fingerprint —
/// Rust cannot look for itself. `None` for a document with no file behind it
/// (a new one, or bytes that arrived from a share sheet), which cannot conflict
/// with anything.
pub fn source_conflict(
    opened: Option<&SourceFingerprint>,
    current: Option<&SourceFingerprint>,
) -> Option<Refusal> {
    let (opened, current) = (opened?, current?);
    if opened == current {
        return None;
    }
    Some(
        Refusal::new(
            RefusalKind::SourceChangedOnDisk,
            "This file has changed since you opened it — something else has written to it. \
             Saving now would replace those changes with yours. Save a copy instead, or \
             reopen to see what changed.",
        )
        .about("the file on disk"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(revision: u64, at: u64) -> Snapshot {
        let bytes = format!("document at revision {revision}").into_bytes();
        Snapshot {
            digest: sha256_hex(&bytes),
            bytes,
            format: FormatId::Pdf,
            revision,
            taken_at: at,
        }
    }

    #[test]
    fn a_clean_document_is_never_snapshotted() {
        let autosave = Autosave::default();
        assert!(!autosave.due(7, false, 10_000));
    }

    #[test]
    fn the_first_snapshot_of_dirty_work_is_immediate() {
        // Waiting the full interval before the *first* one means a crash in the
        // first thirty seconds loses everything, which is exactly when a user
        // is most likely to be doing something they will not repeat.
        let autosave = Autosave::default();
        assert!(autosave.due(1, true, 0));
    }

    #[test]
    fn nothing_is_rewritten_while_nothing_changes() {
        let mut autosave = Autosave::default();
        autosave.took(&snapshot(5, 1_000));
        // An hour later, still at revision 5: there is nothing new to write.
        assert!(!autosave.due(5, true, 4_600));
        // One edit, and the next interval takes one.
        assert!(!autosave.due(6, true, 1_010), "the interval has not passed");
        assert!(autosave.due(6, true, 1_030));
    }

    #[test]
    fn a_real_save_makes_the_snapshot_stale() {
        let mut autosave = Autosave::default();
        autosave.took(&snapshot(5, 1_000));
        assert_eq!(autosave.snapshot_revision(), Some(5));
        assert!(!autosave.snapshot_is_stale());
        autosave.saved();
        assert!(autosave.snapshot_is_stale());
        assert_eq!(autosave.snapshot_revision(), None);
    }

    #[test]
    fn a_half_written_snapshot_is_detected_rather_than_opened() {
        let mut half = snapshot(3, 100);
        assert!(half.is_intact());
        half.bytes.truncate(half.bytes.len() / 2);
        assert!(
            !half.is_intact(),
            "a snapshot written as the process died must not read as recovered work"
        );
    }

    #[test]
    fn a_snapshot_does_not_claim_to_carry_undo_history() {
        assert!(!snapshot(1, 0).keeps_undo_history());
    }

    #[test]
    fn a_file_rewritten_underneath_is_refused_rather_than_overwritten() {
        let opened = SourceFingerprint::of(b"the original workbook");
        let now = SourceFingerprint::of(b"what a colleague saved instead");
        let refusal = source_conflict(Some(&opened), Some(&now)).expect("a conflict");
        assert_eq!(refusal.kind, RefusalKind::SourceChangedOnDisk);
        assert!(refusal.blocking, "this one is not a warning");
        assert!(refusal.message.contains("Save a copy"));
    }

    #[test]
    fn the_same_file_is_not_a_conflict() {
        let opened = SourceFingerprint::of(b"the original workbook");
        let same = SourceFingerprint::of(b"the original workbook");
        assert!(source_conflict(Some(&opened), Some(&same)).is_none());
    }

    #[test]
    fn a_document_with_no_file_behind_it_cannot_conflict() {
        let current = SourceFingerprint::of(b"anything at all");
        assert!(source_conflict(None, Some(&current)).is_none());
        assert!(source_conflict(Some(&current), None).is_none());
    }

    /// The case an mtime check gets wrong, which is why this uses a digest.
    #[test]
    fn a_file_of_the_same_length_still_conflicts() {
        let opened = SourceFingerprint::of(b"total: 1200");
        let edited = SourceFingerprint::of(b"total: 9900");
        assert_eq!(opened.bytes, edited.bytes);
        assert!(source_conflict(Some(&opened), Some(&edited)).is_some());
    }
}
