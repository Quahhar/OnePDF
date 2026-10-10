//! PDF: a fixed-layout page description, not a document model.
//!
//! # Why PDF gets its own layer rather than a crate
//!
//! The same reason the OOXML package layer is Titan's own: a crate that parses
//! a PDF into its model and re-serialises from that model can only write back
//! what the model represents. A PDF is full of things Titan will never
//! model: annotations, form fields, embedded files, colour profiles, digital
//! signatures, and losing any of them on save destroys the user's document.
//!
//! # The layers
//!
//! | Module | What it does |
//! |---|---|
//! | [`object`] | The eight object types and the lexer that reads them |
//! | [`filter`] | Stream filters: Flate, LZW, ASCII85, RunLength, predictors |
//! | [`document`] | Cross-reference tables, object streams, damaged-file recovery |
//! | [`page`] | The page tree, flattened, with inheritable attributes resolved |
//! | [`content`] | The content stream's operators |
//! | [`font`] | What a byte *means*, and how wide it is |
//! | [`text`] | Positioned text, and the text-layer-versus-OCR decision |
//! | [`writer`] | Creating a PDF from text |
//!
//! # Reading is not editing
//!
//! This milestone reads: text, positions, page geometry, and whether a page
//! needs OCR. It does **not** edit a PDF that Titan did not write, and
//! [`PdfCodec::encode`] says so rather than attempting it. Rebuilding a page's
//! content stream from extracted text would delete every graphic on it, which
//! is not a trade worth making for the ability to fix a typo. Editing a foreign
//! PDF is its own milestone and needs an incremental-update writer that
//! preserves the original bytes and appends changes.
//!
//! Documents Titan created are a different matter: they are plain text on a
//! page, fully modelled, and are regenerated freely.

pub mod annot;
pub(crate) mod bidi;
pub mod blocks;
pub mod compose;
pub mod canvas;
pub mod content;
pub mod crypt;
pub mod document;
pub mod edit;
pub mod embed;
pub mod export;
pub mod face;
pub mod filter;
pub mod flatten;
pub mod font;
pub mod fontset;
pub mod forms;
pub(crate) mod image;
pub mod identity;
pub mod image_document;
pub mod library;
pub mod metadata;
pub mod navigation;
pub mod object;
pub mod optimize;
pub mod page;
pub mod page_ops;
pub(crate) mod page_labels;
pub mod raster;
pub(crate) mod reach;
pub mod redact;
pub(crate) mod redact_cut;
pub(crate) mod redact_image;
pub(crate) mod redact_path;
pub(crate) mod redact_text;
pub(crate) mod reflow;
pub mod security;
pub mod sign;
pub(crate) mod shape;
pub mod standard;
pub mod structure;
pub(crate) mod tagged_pages;
pub mod text;
pub mod writer;

use crate::codec::{Codec, Decoded, FormatId, Residue, ResiduePart};
use crate::core::encoding::{EncodingInfo, LineEnding};
use crate::core::error::{CoreError, Result};

pub use canvas::{PdfCanvas, PdfCanvasPage};
pub use document::PdfDocument;
pub use object::{Dictionary, Object, ObjectId, Stream};
pub use page::{page_content, pages, Page, Rect};
pub use text::{extract_page_text, PageText, TextItem};

/// The catalogue key that marks a PDF as one Titan wrote.
///
/// A private key is legal: the spec reserves nothing in the second-class
/// namespace, and it is the only reliable signal. `/Producer` is copied
/// verbatim by many tools, so a file that merely *claims* to be from Titan may
/// have been rewritten by something else since, and regenerating it from text
/// would then delete whatever that tool added.
pub const TITAN_MARKER: &str = "TitanSimpleText";

/// The residue part holding the original file.
const ORIGINAL: &str = "pdf:original";

/// The exact bytes this PDF was opened from.
///
/// Kept in residue so an incremental save can append to the file it started
/// with. Reading it back is also how anything that needs the *file* rather
/// than Titan's model of it: extracting an embedded image, for instance:
/// gets there without holding a second copy in memory.
pub fn original_bytes(residue: &Residue) -> Option<&[u8]> {
    residue
        .parts
        .iter()
        .find(|part| part.name == ORIGINAL)
        .map(|part| part.bytes.as_slice())
}

/// A page, as far as reading needs it.
#[derive(Debug, Clone)]
pub struct PdfPage {
    pub index: usize,
    /// Width and height in points, after rotation.
    pub width: f64,
    pub height: f64,
    pub rotate: i32,
    pub text: String,
    /// The page draws images and has no text layer, so its words are pixels.
    /// This is what routes a page to OCR instead of to the text layer.
    pub needs_ocr: bool,
    /// UTF-16 range this page occupies in the document's text view.
    pub text_start: u32,
    pub text_end: u32,
    /// Positioned runs from the PDF content stream. Born-digital text already
    /// has exact geometry, so these are the canvas objects for that page and
    /// must never be replaced by OCR guesses.
    pub items: Vec<TextItem>,
}

/// What reading a PDF yields.
#[derive(Debug, Clone)]
pub struct PdfSummary {
    pub pages: Vec<PdfPage>,
    /// The cross-reference table was unusable and the objects were recovered by
    /// scanning. The file opened, but it is damaged.
    pub recovered: bool,
    /// Titan wrote this file, so its text can be edited.
    pub editable: bool,
}

impl PdfSummary {
    pub fn to_text(&self) -> String {
        self.pages
            .iter()
            .map(|page| page.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// Pages whose text can only come from OCR.
    pub fn scanned_pages(&self) -> Vec<usize> {
        self.pages
            .iter()
            .filter(|page| page.needs_ocr)
            .map(|page| page.index)
            .collect()
    }

    /// The page containing a UTF-16 offset in the text view.
    pub fn page_at(&self, offset: u32) -> Option<&PdfPage> {
        self.pages
            .iter()
            .find(|page| offset >= page.text_start && offset <= page.text_end)
    }
}

/// Read a PDF: its pages, their text, and their geometry.
pub fn read_pdf(bytes: &[u8]) -> Result<PdfSummary> {
    read_pdf_with_password(bytes, "")
}

/// Read a password-protected PDF after authenticating its user password.
pub fn read_pdf_with_password(bytes: &[u8], password: &str) -> Result<PdfSummary> {
    let document = PdfDocument::parse_with_password(bytes, password)?;
    Ok(summarise(&document))
}

/// Decode a PDF for the shared document model while retaining every source
/// byte for the later incremental save.
pub(crate) fn decode_with_password(bytes: &[u8], password: &str) -> Result<Decoded> {
    let summary = read_pdf_with_password(bytes, password)?;
    Ok(Decoded {
        text: summary.to_text(),
        encoding: EncodingInfo::utf8(),
        line_ending: LineEnding::Lf,
        residue: residue_of(bytes),
    })
}

/// Whether these bytes are a PDF Titan authored.
///
/// Such a file is plain text on a page and fully modelled, so a save
/// regenerates it whole, which is what lets lines be added and removed, and
/// what lets the text be re-drawn through a different font. Anything else is
/// patched append-only and must never be regenerated.
pub fn is_titan_authored(bytes: &[u8]) -> bool {
    read_pdf(bytes).is_ok_and(|summary| summary.editable)
}

fn summarise(document: &PdfDocument) -> PdfSummary {
    let editable = !document.recovered
        && document
            .catalog()
            .and_then(|catalog| catalog.get(TITAN_MARKER))
            .map(|value| matches!(value, Object::Boolean(true)))
            .unwrap_or(false);

    let mut out = Vec::new();
    let mut cursor: u32 = 0;

    for page in pages(document) {
        let extracted = extract_page_text(document, &page);
        let text = extracted.to_text();
        let (width, height) = page.display_size();
        let length = utf16_len(&text);

        out.push(PdfPage {
            index: page.index,
            width,
            height,
            rotate: page.rotate,
            needs_ocr: extracted.needs_ocr(),
            text,
            text_start: cursor,
            text_end: cursor + length,
            items: extracted.items,
        });
        // +1 for the newline that joins this page to the next.
        cursor += length + 1;
    }

    PdfSummary {
        pages: out,
        recovered: document.recovered,
        editable,
    }
}

pub struct PdfCodec;

impl Codec for PdfCodec {
    fn id(&self) -> FormatId {
        FormatId::Pdf
    }

    fn blank(&self) -> Result<Decoded> {
        let bytes = writer::write_text_pdf("")?;
        Ok(Decoded {
            text: String::new(),
            encoding: EncodingInfo::utf8(),
            line_ending: LineEnding::None,
            residue: residue_of(&bytes),
        })
    }

    fn decode(&self, bytes: &[u8]) -> Result<Decoded> {
        // A PDF's own text is stored per-font, not in a document charset; what
        // comes out of extraction is Rust `String`, so UTF-8.
        decode_with_password(bytes, "")
    }

    fn encode(&self, text: &str, _encoding: &EncodingInfo, residue: &Residue) -> Result<Vec<u8>> {
        let original = residue
            .parts
            .iter()
            .find(|part| part.name == ORIGINAL)
            .map(|part| part.bytes.as_slice())
            .ok_or_else(|| {
                CoreError::Encode("cannot write a PDF without its original bytes".to_string())
            })?;

        let summary = read_pdf(original)?;
        if summary.to_text() == text {
            // Unchanged: hand back the file exactly as it arrived. No
            // re-encoding, no re-compression, nothing to lose.
            return Ok(original.to_vec());
        }

        if summary.editable {
            // A document Titan wrote is plain text on a page and fully
            // modelled, so it is regenerated rather than patched, which is
            // what lets lines be added and removed in one.
            return writer::write_text_pdf(text);
        }

        // Anything else is edited in place, as an append-only update.
        edit::edit_text(original, text)
    }
}

fn residue_of(bytes: &[u8]) -> Residue {
    Residue {
        parts: vec![ResiduePart {
            name: ORIGINAL.to_string(),
            bytes: bytes.to_vec(),
        }],
    }
}

pub(crate) fn utf16_len(text: &str) -> u32 {
    text.chars().map(|c| c.len_utf16() as u32).sum()
}
