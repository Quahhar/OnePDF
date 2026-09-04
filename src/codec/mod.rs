//! The format layer.
//!
//! # Why [`Residue`] exists
//!
//! A document contains far more than any model can represent: colour
//! profiles, digital signatures, embedded files, vendor extensions. Rendering
//! those imperfectly is a bug the user forgives. *Dropping them on save*
//! destroys their file, which they will not.
//!
//! So `decode` returns whatever it could not model, and `encode` is handed it
//! back. That decouples round-trip safety from rendering fidelity: an
//! incomplete renderer can ship for years without ever damaging a document.
//! For PDF the residue is the whole original file, which is what lets an edit
//! be appended to the bytes it started from.

pub mod limits;
pub mod markdown;
pub mod ooxml;
pub mod pdf;
pub mod plain;

use crate::core::encoding::{EncodingInfo, LineEnding};
use crate::core::error::{CoreError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatId {
    PlainText,
    Markdown,
    Pdf,
}

impl FormatId {
    pub fn name(&self) -> &'static str {
        match self {
            FormatId::PlainText => "Plain text",
            FormatId::Markdown => "Markdown document",
            FormatId::Pdf => "PDF document",
        }
    }
}

/// One part of the source file that the codec parsed but does not model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResiduePart {
    /// Identifier meaningful to the codec that produced it.
    pub name: String,
    pub bytes: Vec<u8>,
}

/// Everything a codec preserved verbatim so that saving cannot lose it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Residue {
    pub parts: Vec<ResiduePart>,
}

impl Residue {
    pub fn empty() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }
}

/// The result of reading a file.
#[derive(Debug, Clone)]
pub struct Decoded {
    pub text: String,
    pub encoding: EncodingInfo,
    pub line_ending: LineEnding,
    pub residue: Residue,
}

pub trait Codec: Send + Sync {
    fn id(&self) -> FormatId;

    fn decode(&self, bytes: &[u8]) -> Result<Decoded>;

    /// Serialise back to bytes. `residue` is whatever [`Codec::decode`]
    /// returned and must be written back out untouched.
    fn encode(&self, text: &str, encoding: &EncodingInfo, residue: &Residue) -> Result<Vec<u8>>;

    /// What this save will not do, or will do differently than asked.
    ///
    /// A codec that refuses something has always known why; until this
    /// existed, only the error string carried it, and a save that *succeeded*
    /// while preserving something it could not edit said nothing at all.
    fn refusals(&self, _text: &str, _residue: &Residue) -> Vec<crate::core::refusal::Refusal> {
        Vec::new()
    }

    /// A new, empty document in this format.
    fn blank(&self) -> Result<Decoded> {
        Ok(Decoded {
            text: String::new(),
            encoding: EncodingInfo::utf8(),
            line_ending: LineEnding::None,
            residue: Residue::empty(),
        })
    }
}

/// Decode a file, containing a panic in the parser rather than letting it end
/// the process.
///
/// Every parser here is reading bytes that arrived by email. This is the
/// boundary that means an unaudited path costs a refused file rather than a
/// lost afternoon.
///
/// **This is a backstop, not a licence.** A panic caught here is a bug and the
/// message says so, because a caught panic nobody hears about is a bug that
/// never gets fixed.
pub fn decode_guarded(format: FormatId, bytes: &[u8]) -> Result<Decoded> {
    let codec = codec_for(format);
    // The parsers hold no locks and share no state across a decode, so a panic
    // inside one leaves nothing half-updated to unwind into.
    let attempt = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| codec.decode(bytes)));
    match attempt {
        Ok(result) => result,
        Err(panic) => {
            let detail = panic
                .downcast_ref::<&str>()
                .map(|text| (*text).to_string())
                .or_else(|| panic.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "no detail".to_string());
            Err(CoreError::Decode(format!(
                "this {format:?} file made the reader fail in a way it does not handle \
                 ({detail}). The file has not been changed. This is a bug in the reader rather \
                 than something wrong with the file, and the file itself is what is needed to \
                 fix it."
            )))
        }
    }
}

pub fn codec_for(format: FormatId) -> &'static dyn Codec {
    match format {
        FormatId::PlainText => &plain::PlainTextCodec,
        FormatId::Markdown => &markdown::MarkdownCodec,
        FormatId::Pdf => &pdf::PdfCodec,
    }
}
