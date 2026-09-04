//! Error type shared by the core and the codecs.

use thiserror::Error;

pub type Result<T> = std::result::Result<T, CoreError>;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum CoreError {
    #[error("no open document with id {0}")]
    NoSuchDocument(u32),

    /// Offsets that cross the bridge are UTF-16 code units, to match Dart.
    #[error("range {start}..{end} is outside the document (length {len} UTF-16 units)")]
    OutOfBounds {
        start: usize,
        end: usize,
        len: usize,
    },

    #[error("range start {start} is after its end {end}")]
    InvertedRange { start: usize, end: usize },

    #[error("no line {line} — the document has {count}")]
    NoSuchLine { line: usize, count: usize },

    #[error("invalid search pattern: {0}")]
    BadPattern(String),

    #[error("nothing to undo")]
    NothingToUndo,

    #[error("nothing to redo")]
    NothingToRedo,

    /// The bytes could not be turned into text at all.
    #[error("could not decode this file: {0}")]
    Decode(String),

    #[error("could not encode this document: {0}")]
    Encode(String),

    #[error("unsupported format: {0}")]
    UnsupportedFormat(String),
}
