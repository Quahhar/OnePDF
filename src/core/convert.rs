//! Turning a PDF into something else.
//!
//! Every conversion loses something, because formats do not model the same
//! things. That is the difference between this and the codec layer: opening
//! and saving a file must never lose data and refuses when it would, but a
//! conversion that refused whenever a target could not hold everything would
//! refuse almost always. So conversion is allowed to drop what the target
//! cannot express — and says so. Silence would be the bug.
//!
//! Out of a PDF is the direction that works. A page is a description of ink on
//! paper, so drawing it, or keeping some pages and discarding the rest, asks
//! nothing about structure the file does not record. Turning a page back into
//! an editable document is the hard direction, and is not attempted here.

use crate::codec::pdf::raster;
use crate::codec::FormatId;
use crate::core::error::{CoreError, Result};

/// Export a PDF's pages as PNG images, one per page.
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

/// Keep only `pages` of a PDF and return the new file.
///
/// Built on the canvas's own page deletion rather than on a new code path, so
/// it inherits every refusal that already guards a structural change — a
/// catalogue whose destinations may point at a removed page, page labels that
/// would renumber, a page tree with a direct child. Extracting from a document
/// that refuses deletion refuses here too, with the same sentence. Selection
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
            document.delete_pdf_canvas_page(index)?;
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
