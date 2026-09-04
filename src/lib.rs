//! A PDF engine and editor.
//!
//! Extracted from Titan, whose PDF layer this is, and reduced to the PDF half:
//! the object model, the readers, the editors, and the shared render core they
//! sit on. Nothing here knows about spreadsheets, word processing, or any
//! bridge to a UI toolkit — it is a plain Rust library, and the app on top
//! chooses its own transport.
//!
//! Layering, which the rest of the codebase depends on staying honest:
//!
//! * [`codec::pdf`] is the format: objects, cross-reference tables, filters,
//!   fonts, content streams, annotations, forms, encryption. It reads and
//!   writes bytes and holds no session state.
//! * [`core`] is the editor: a document model with undo/redo, autosave, search
//!   and the canvas editing sessions layered over `codec::pdf`.
//! * [`render`] is text layout — font resolution, shaping, line breaking —
//!   shared by page rasterising and text placement.
//!
//! # Reading is not editing
//!
//! A PDF is full of things no model represents: colour profiles, digital
//! signatures, vendor extensions. Losing any of them on save destroys the
//! user's document. So the original bytes are kept alongside the model, an
//! unchanged file is handed back exactly as it arrived, and a foreign file is
//! patched as an append-only incremental update rather than regenerated.

#[cfg(feature = "bridge")]
pub mod api;
pub mod codec;
pub mod core;
pub mod render;

/// The PDF format layer, at the crate root: `one_pdf::pdf`.
pub use crate::codec::pdf;

pub use crate::core::document::Document;
pub use crate::core::error::{CoreError, Result};
pub use crate::codec::pdf::{read_pdf, read_pdf_with_password, PdfCanvas, PdfDocument, PdfSummary};
