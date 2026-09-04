//! Charset detection, decoding and re-encoding.
//!
//! The contract this module exists to uphold: **open → save with no edits must
//! reproduce the original bytes exactly.** That means remembering three things
//! the naive "just use UTF-8" approach throws away — the charset, whether the
//! file carried a byte-order mark, and the original line endings.

use chardetng::EncodingDetector;
use encoding_rs::Encoding;

use super::error::{CoreError, Result};

/// How the file's bytes map to text.
///
/// UTF-16 is split out from [`Charset::Legacy`] because `encoding_rs` is
/// decode-only for UTF-16 — encoding back to it is done by hand below.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Charset {
    Utf8,
    Utf16Le,
    Utf16Be,
    Legacy(&'static Encoding),
}

impl Charset {
    pub fn name(&self) -> &'static str {
        match self {
            Charset::Utf8 => "UTF-8",
            Charset::Utf16Le => "UTF-16LE",
            Charset::Utf16Be => "UTF-16BE",
            Charset::Legacy(enc) => enc.name(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EncodingInfo {
    pub charset: Charset,
    /// The file began with a byte-order mark, which must be re-emitted on save.
    pub bom: bool,
    /// Decoding replaced at least one malformed byte. A save would therefore
    /// *not* be byte-faithful, so the UI should warn before overwriting.
    pub lossy: bool,
}

impl EncodingInfo {
    pub fn utf8() -> Self {
        Self {
            charset: Charset::Utf8,
            bom: false,
            lossy: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    CrLf,
    Cr,
    /// More than one convention present — preserved verbatim, never normalised.
    Mixed,
    /// No line break at all (single-line or empty file).
    None,
}

impl LineEnding {
    pub fn as_str(&self) -> &'static str {
        match self {
            LineEnding::CrLf => "\r\n",
            LineEnding::Cr => "\r",
            // A file with no line break yet still gets LF when the user makes one.
            LineEnding::Lf | LineEnding::Mixed | LineEnding::None => "\n",
        }
    }
}

const BOM_UTF8: &[u8] = &[0xEF, 0xBB, 0xBF];
const BOM_UTF16LE: &[u8] = &[0xFF, 0xFE];
const BOM_UTF16BE: &[u8] = &[0xFE, 0xFF];
const BOM_UTF32LE: &[u8] = &[0xFF, 0xFE, 0x00, 0x00];
const BOM_UTF32BE: &[u8] = &[0x00, 0x00, 0xFE, 0xFF];

/// Decode bytes to text, reporting how it was done so [`encode`] can undo it.
pub fn decode(bytes: &[u8]) -> Result<(String, EncodingInfo)> {
    // UTF-32 must be tested before UTF-16: a UTF-32LE BOM *starts with* a
    // UTF-16LE BOM, so checking UTF-16 first silently mis-decodes the file.
    // encoding_rs has no UTF-32, so refuse rather than corrupt.
    if bytes.starts_with(BOM_UTF32LE) || bytes.starts_with(BOM_UTF32BE) {
        return Err(CoreError::UnsupportedFormat("UTF-32".to_string()));
    }

    if let Some(rest) = bytes.strip_prefix(BOM_UTF8) {
        let (text, _, lossy) = encoding_rs::UTF_8.decode(rest);
        return Ok((
            text.into_owned(),
            EncodingInfo {
                charset: Charset::Utf8,
                bom: true,
                lossy,
            },
        ));
    }
    if let Some(rest) = bytes.strip_prefix(BOM_UTF16LE) {
        let (text, _, lossy) = encoding_rs::UTF_16LE.decode(rest);
        return Ok((
            text.into_owned(),
            EncodingInfo {
                charset: Charset::Utf16Le,
                bom: true,
                lossy,
            },
        ));
    }
    if let Some(rest) = bytes.strip_prefix(BOM_UTF16BE) {
        let (text, _, lossy) = encoding_rs::UTF_16BE.decode(rest);
        return Ok((
            text.into_owned(),
            EncodingInfo {
                charset: Charset::Utf16Be,
                bom: true,
                lossy,
            },
        ));
    }

    // No BOM. Valid UTF-8 is overwhelmingly the common case and is decidable
    // exactly, so try it before falling back to statistical guessing.
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Ok((text.to_string(), EncodingInfo::utf8()));
    }

    let mut detector = EncodingDetector::new();
    detector.feed(bytes, true);
    let guess = detector.guess(None, true);
    let (text, _, lossy) = guess.decode(bytes);
    Ok((
        text.into_owned(),
        EncodingInfo {
            charset: Charset::Legacy(guess),
            bom: false,
            lossy,
        },
    ))
}

/// Re-encode text using the encoding it was decoded with.
pub fn encode(text: &str, info: &EncodingInfo) -> Result<Vec<u8>> {
    let mut out = Vec::new();

    match info.charset {
        Charset::Utf8 => {
            if info.bom {
                out.extend_from_slice(BOM_UTF8);
            }
            out.extend_from_slice(text.as_bytes());
        }
        Charset::Utf16Le | Charset::Utf16Be => {
            let little = info.charset == Charset::Utf16Le;
            if info.bom {
                out.extend_from_slice(if little { BOM_UTF16LE } else { BOM_UTF16BE });
            }
            // encoding_rs decodes UTF-16 but will not encode to it, so do it here.
            for unit in text.encode_utf16() {
                let pair = if little {
                    unit.to_le_bytes()
                } else {
                    unit.to_be_bytes()
                };
                out.extend_from_slice(&pair);
            }
        }
        Charset::Legacy(enc) => {
            let (bytes, _, unmappable) = enc.encode(text);
            if unmappable {
                // Silently writing HTML numeric references into a user's file is
                // worse than refusing; the UI should offer "save as UTF-8".
                return Err(CoreError::Encode(format!(
                    "text contains characters that {} cannot represent",
                    enc.name()
                )));
            }
            out.extend_from_slice(&bytes);
        }
    }

    Ok(out)
}

/// Identify the dominant line ending so newly typed breaks can match the file.
pub fn detect_line_ending(text: &str) -> LineEnding {
    let (mut crlf, mut lf, mut cr) = (0usize, 0usize, 0usize);
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\r' => {
                if bytes.get(i + 1) == Some(&b'\n') {
                    crlf += 1;
                    i += 1;
                } else {
                    cr += 1;
                }
            }
            b'\n' => lf += 1,
            _ => {}
        }
        i += 1;
    }

    match (crlf > 0, lf > 0, cr > 0) {
        (false, false, false) => LineEnding::None,
        (true, false, false) => LineEnding::CrLf,
        (false, true, false) => LineEnding::Lf,
        (false, false, true) => LineEnding::Cr,
        _ => LineEnding::Mixed,
    }
}
