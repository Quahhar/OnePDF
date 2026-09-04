//! The editor: a document model over the PDF format layer.

pub mod analysis;
pub mod autosave;
pub mod buffer;
pub mod convert;
pub mod document;
pub mod encoding;
pub mod error;
pub mod hash;
pub mod history;
pub mod operations;
pub mod refusal;
pub mod search;
pub mod time;

pub use error::{CoreError, Result};
