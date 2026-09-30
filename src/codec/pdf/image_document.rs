//! Turn one or more raster images into PDF pages.
//!
//! This is conversion, not insertion into a foreign document: there is no
//! source residue to preserve. Every input is decoded and every page geometry
//! is validated before the first canvas mutation, so a bad third image cannot
//! leave callers holding a plausible-looking two-page partial result.

use super::canvas::{PdfCanvas, PdfCanvasBounds};
use super::image::decode_canvas_image;
use super::writer::write_blank_page_pdf;
use crate::core::error::{CoreError, Result};

const MAX_IMAGES: usize = 10_000;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PdfImageDocumentOptions {
    /// Source pixels per inch when the page follows each image's natural size.
    pub dpi: f64,
    /// White paper around the image, in points.
    pub margin: f64,
    /// Supplying both fixes every page to this size; supplying neither makes a
    /// page from each image's natural physical size.
    pub page_width: Option<f64>,
    pub page_height: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfImageDocumentResult {
    pub bytes: Vec<u8>,
    pub page_count: u32,
}

pub fn images_to_pdf(
    images: Vec<Vec<u8>>,
    options: PdfImageDocumentOptions,
) -> Result<PdfImageDocumentResult> {
    validate_options(&images, options)?;
    let decoded = images
        .iter()
        .map(|bytes| decode_canvas_image(bytes))
        .collect::<Result<Vec<_>>>()?;
    let layouts = decoded
        .iter()
        .map(|image| {
            // The size the picture *appears* at, not the size it is stored at.
            // A phone photograph taken in portrait is stored landscape with a
            // tag saying to turn it; sizing the page to the stored shape gives
            // a landscape page with a portrait photograph rotated into it.
            let (width, height) = image.orientation.upright_size(image.width, image.height);
            page_layout(width, height, options)
        })
        .collect::<Result<Vec<_>>>()?;

    let mut output = write_blank_page_pdf(layouts[0].0, layouts[0].1)?;
    let mut canvas = PdfCanvas::from_bytes(&output)?;
    for (index, ((page_width, page_height, bounds), bytes)) in
        layouts.into_iter().zip(images).enumerate()
    {
        let page_index = index as u32;
        if index != 0 {
            canvas.add_blank_page(page_index, page_width, page_height)?;
        }
        canvas.add_image_element(page_index, bounds, bytes, 0.0)?;
    }
    output = canvas.encode(&output)?;
    Ok(PdfImageDocumentResult {
        bytes: output,
        page_count: u32::try_from(decoded.len()).unwrap_or(u32::MAX),
    })
}

fn validate_options(images: &[Vec<u8>], options: PdfImageDocumentOptions) -> Result<()> {
    if images.is_empty() || images.len() > MAX_IMAGES {
        return Err(CoreError::Encode(format!(
            "image-to-PDF needs from 1 through {MAX_IMAGES} images"
        )));
    }
    if !options.dpi.is_finite() || !(36.0..=2400.0).contains(&options.dpi) {
        return Err(CoreError::Encode(
            "image-to-PDF resolution must be from 36 through 2400 DPI".to_string(),
        ));
    }
    if !options.margin.is_finite() || !(0.0..=10_000.0).contains(&options.margin) {
        return Err(CoreError::Encode(
            "image-to-PDF margin must be from 0 through 10000 points".to_string(),
        ));
    }
    match (options.page_width, options.page_height) {
        (None, None) => Ok(()),
        (Some(width), Some(height))
            if width.is_finite()
                && height.is_finite()
                && (1.0..=200_000.0).contains(&width)
                && (1.0..=200_000.0).contains(&height) =>
        {
            if width <= options.margin * 2.0 || height <= options.margin * 2.0 {
                Err(CoreError::Encode(
                    "the image-to-PDF margin leaves no drawable area on the requested page"
                        .to_string(),
                ))
            } else {
                Ok(())
            }
        }
        (Some(_), Some(_)) => Err(CoreError::Encode(
            "image-to-PDF page dimensions must be finite values from 1 through 200000 points"
                .to_string(),
        )),
        _ => Err(CoreError::Encode(
            "set both image-to-PDF page dimensions or leave both unset".to_string(),
        )),
    }
}

fn page_layout(
    pixel_width: u32,
    pixel_height: u32,
    options: PdfImageDocumentOptions,
) -> Result<(f64, f64, PdfCanvasBounds)> {
    let natural_width = pixel_width as f64 * 72.0 / options.dpi;
    let natural_height = pixel_height as f64 * 72.0 / options.dpi;
    let (page_width, page_height) = match (options.page_width, options.page_height) {
        (Some(width), Some(height)) => (width, height),
        _ => (
            natural_width + options.margin * 2.0,
            natural_height + options.margin * 2.0,
        ),
    };
    if page_width > 200_000.0 || page_height > 200_000.0 {
        return Err(CoreError::Encode(
            "an image's natural PDF page would exceed 200000 points; choose a higher DPI or a fixed page size"
                .to_string(),
        ));
    }
    let available_width = page_width - options.margin * 2.0;
    let available_height = page_height - options.margin * 2.0;
    let scale = (available_width / natural_width).min(available_height / natural_height);
    let width = natural_width * scale;
    let height = natural_height * scale;
    Ok((
        page_width,
        page_height,
        PdfCanvasBounds {
            left: (page_width - width) / 2.0,
            top: (page_height - height) / 2.0,
            width,
            height,
        },
    ))
}
