//! The rich-text model, and the numbering and style resolution behind it.
//!
//! These types were born in Titan's OOXML layer: a `FormattedParagraph` is
//! what reading a `word/document.xml` produces, and they keep that name and
//! that module path here, because they are also the input
//! [`crate::codec::pdf::export`] draws a formatted PDF from. Nothing in this
//! module reads a package or opens a ZIP: what came across is the model, the
//! list-numbering resolver and the style table, which between them depend on
//! nothing but `core::error` and the render core.
//!
//! Keeping the path means a caller that already builds `FormattedParagraph`
//! values against Titan can hand them here unchanged.

pub mod docx_body;
pub mod docx_format;
pub mod docx_numbering;
pub mod docx_styles;
