//! Plain text (`.txt`, and any file with no richer structure).
//!
//! The simplest possible [`Codec`], and the one that proves the contract: the
//! text is stored exactly as decoded — line endings included, never normalised —
//! so an untouched open→save reproduces the original bytes.

use super::{Codec, Decoded, FormatId, Residue};
use crate::core::encoding::{self, EncodingInfo};
use crate::core::error::Result;

/// `frb(ignore)`: internal to the core, never crosses the bridge.
#[cfg_attr(feature = "bridge", flutter_rust_bridge::frb(ignore))]
pub struct PlainTextCodec;

impl Codec for PlainTextCodec {
    fn id(&self) -> FormatId {
        FormatId::PlainText
    }

    fn decode(&self, bytes: &[u8]) -> Result<Decoded> {
        let (text, encoding) = encoding::decode(bytes)?;
        let line_ending = encoding::detect_line_ending(&text);
        Ok(Decoded {
            text,
            encoding,
            line_ending,
            // Plain text has no unmodelled parts, by definition.
            residue: Residue::empty(),
        })
    }

    fn encode(
        &self,
        text: &str,
        encoding_info: &EncodingInfo,
        _residue: &Residue,
    ) -> Result<Vec<u8>> {
        encoding::encode(text, encoding_info)
    }
}
