//! Converting a document from one format to another.
//!
//! Every conversion loses something, because formats do not model the same
//! things. That is the difference between this and the rest of the codec
//! layer: opening and saving a file must never lose data and refuses when it
//! would, but a conversion that refused whenever a format could not hold
//! everything would refuse almost always. So conversion is allowed to drop what
//! the target cannot express, and **says what it dropped**, in
//! [`Converted::notes`]. Silence would be the bug.
//!
//! Two levels of fidelity, chosen automatically:
//!
//! * **Model**: the two formats share a document model, so structure survives.
//!   A Markdown heading keeps its weight and size on the page.
//! * **Text**: no shared model, so the words survive and the formatting does
//!   not. Always available, which is what makes any pair convertible at all.
//!
//! Out of a PDF is a different problem: a page is a description of ink on
//! paper, and recovering a document from it means reading the page: its
//! paragraphs, their styles, where they sit. That is done from an open
//! document by [`crate::office`], which writes Word, Excel, PowerPoint, plain
//! text and Markdown.

use crate::codec::markdown;
use crate::codec::ooxml::docx_format::FormattedParagraph;
use crate::codec::pdf::embed::EmbeddedFont;
use crate::codec::pdf::export::write_formatted_pdf_with;
use crate::codec::pdf::raster;
use crate::codec::{codec_for, FormatId};
use crate::core::error::{CoreError, Result};

/// A converted document, and what the conversion could not carry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Converted {
    pub bytes: Vec<u8>,
    /// What was lost, in words a user can act on. Empty when nothing was.
    pub notes: Vec<String>,
}

/// Which document model a format speaks.
///
/// Conversion within a family keeps structure; across families it cannot, and
/// this is what decides which happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    WordProcessing,
    FixedLayout,
    PlainText,
}

fn family(format: FormatId) -> Family {
    match format {
        FormatId::Markdown => Family::WordProcessing,
        FormatId::Pdf => Family::FixedLayout,
        FormatId::PlainText => Family::PlainText,
    }
}

/// Convert `bytes` from one format to another.
pub fn convert(bytes: &[u8], from: FormatId, to: FormatId) -> Result<Converted> {
    convert_with_pdf_font(bytes, from, to, None)
}

/// Convert with an explicitly selected font for non-WinAnsi PDF text.
pub fn convert_with_pdf_font(
    bytes: &[u8],
    from: FormatId,
    to: FormatId,
    pdf_font: Option<&[u8]>,
) -> Result<Converted> {
    if from == to {
        return Ok(Converted {
            bytes: bytes.to_vec(),
            notes: Vec::new(),
        });
    }

    if from == FormatId::Pdf {
        if pdf_font.is_some() {
            return Err(CoreError::Encode(
                "a PDF export font is only meaningful when the target format is PDF".to_string(),
            ));
        }
        // A PDF is read into another format from an open document, where
        // its pages have been read: see `crate::office::from_pdf`. Falling
        // through to a text conversion here would silently discard every
        // position on the page.
        return Err(CoreError::UnsupportedFormat(
            "a PDF is converted to another format from an open document, whose pages have been read (office::from_pdf)"
                .to_string(),
        ));
    }
    if to == FormatId::Pdf {
        return to_pdf(bytes, from, pdf_font);
    }
    if pdf_font.is_some() {
        return Err(CoreError::Encode(
            "a PDF export font was supplied, but the target format is not PDF".to_string(),
        ));
    }

    text_conversion(bytes, from, to)
}

/// Export a PDF's pages as PNG images, one per page.
///
/// The direction out of a PDF that *is* possible: a page is a description of
/// ink on paper, and drawing it asks nothing about structure that the file does
/// not record. Turning one back into an editable document is the hard direction
/// and is refused: see [`convert`].
///
/// `scale` is 1.0 for 72 pixels per inch; 2.0 is a reasonable screen thumbnail,
/// 4.0 approaches print.
pub fn pdf_to_images(bytes: &[u8], scale: f32) -> Result<Vec<Vec<u8>>> {
    let count = raster::page_count(bytes)?;
    let mut out = Vec::with_capacity(count as usize);
    for index in 0..count {
        out.push(raster::to_png(&raster::render_page(bytes, index, scale)?)?);
    }
    Ok(out)
}

/// Export a PDF's pages as JPEG pictures, one per page: smaller than PNG for
/// pages that are mostly photographs or scans, and what most people mean by
/// "a picture of the page".
pub fn pdf_to_jpegs(bytes: &[u8], scale: f32, quality: u8) -> Result<Vec<Vec<u8>>> {
    let count = raster::page_count(bytes)?;
    let mut out = Vec::with_capacity(count as usize);
    for index in 0..count {
        out.push(raster::to_jpeg(&raster::render_page(bytes, index, scale)?, quality)?);
    }
    Ok(out)
}

/// Keep only `pages` of a PDF and return the new file.
///
/// Built on the canvas's own page deletion rather than on a new code path, so
/// it inherits every refusal that already guards a structural change: page
/// labels that would renumber, a page tree with a direct child, a form whose
/// fields sit on the pages. Extracting from a document that refuses deletion
/// refuses here too, with the same sentence. Links, bookmarks and named
/// destinations into pages left out go, since they cannot come along. Selection
/// is set-like: pages remain in source order and duplicate indices are kept
/// once. Reordering and duplication are separate, explicit page operations;
/// silently folding those meanings into extraction made the old contract say
/// something the implementation could not preserve faithfully.
pub fn extract_pdf_pages(bytes: &[u8], pages: &[u32]) -> Result<Vec<u8>> {
    if pages.is_empty() {
        return Err(CoreError::Encode(
            "a PDF must keep at least one page, so the list of pages to extract cannot be empty"
                .to_string(),
        ));
    }
    let mut document = crate::core::document::Document::open(bytes, FormatId::Pdf)?;
    let total = document.pdf_canvas_pages()?.len() as u32;
    for page in pages {
        if *page >= total {
            return Err(CoreError::Encode(format!(
                "this PDF has {total} pages, so page {} cannot be extracted",
                page + 1
            )));
        }
    }

    // Delete from the back, so the indices of the pages still to be considered
    // do not move underneath the loop.
    let keep: std::collections::HashSet<u32> = pages.iter().copied().collect();
    for index in (0..total).rev() {
        if !keep.contains(&index) {
            document.delete_pdf_canvas_page_for_extraction(index)?;
        }
    }
    document.encode()
}

/// Split a PDF into one file per page.
pub fn split_pdf_pages(bytes: &[u8]) -> Result<Vec<Vec<u8>>> {
    let count = raster::page_count(bytes)?;
    (0..count)
        .map(|index| extract_pdf_pages(bytes, &[index]))
        .collect()
}

/// Write a document out as a PDF page.
///
/// A PDF is a description of ink on paper, so this is the one direction where
/// nothing is preserved for later editing: what comes out is what the page
/// looks like. Formats with a formatted reading get their headings, weights and
/// sizes; the rest contribute their text.
fn to_pdf(bytes: &[u8], from: FormatId, pdf_font: Option<&[u8]>) -> Result<Converted> {
    let font = pdf_font
        .map(|bytes| EmbeddedFont::parse(bytes.to_vec()))
        .transpose()?;
    let mut notes = Vec::new();
    let paragraphs = match from {
        FormatId::Markdown => {
            let (text, _) = crate::core::encoding::decode(bytes)?;
            markdown::to_paragraphs(&text)
        }
        other => {
            // No formatted reading exists for this format yet, so the text is
            // laid out as unstyled paragraphs.
            let decoded = crate::codec::decode_guarded(other, bytes)?;
            if family(other) != Family::PlainText {
                notes.push(format!(
                    "{} has no formatted reading yet, so the PDF holds its text without its styling.",
                    other.name()
                ));
            }
            decoded
                .text
                .split('\n')
                .map(|line| FormattedParagraph {
                    runs: vec![crate::codec::ooxml::docx_format::FormattedRun {
                        text: line.to_string(),
                        format: Default::default(),
                    }],
                    format: Default::default(),
                })
                .collect()
        }
    };

    notes.push(
        "A PDF records the finished page, so the result is not editable as a document.".to_string(),
    );
    Ok(Converted {
        bytes: write_formatted_pdf_with(&paragraphs, font.as_ref())?,
        notes,
    })
}

/// The words, without the formatting. Available for every pair.
fn text_conversion(bytes: &[u8], from: FormatId, to: FormatId) -> Result<Converted> {
    let decoded = crate::codec::decode_guarded(from, bytes)?;
    let target = codec_for(to);
    let blank = target.blank()?;
    let out = target.encode(&decoded.text, &blank.encoding, &blank.residue)?;

    let mut notes = Vec::new();
    if family(from) != family(to) {
        notes.push(format!(
            "{} and {} do not describe the same kind of document, so only the text was carried across.",
            from.name(),
            to.name()
        ));
    } else if from != FormatId::PlainText && to != FormatId::PlainText {
        notes.push(format!(
            "Formatting was not carried: converting {} to {} keeps the text and the layout of the values, not their styling.",
            from.name(),
            to.name()
        ));
    }
    Ok(Converted { bytes: out, notes })
}
