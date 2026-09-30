//! Rasterising a PDF page to pixels.
//!
//! The one thing Titan's own PDF stack does not do. Reading, editing and
//! writing a PDF means understanding its *structure*; drawing one means
//! implementing the whole imaging model: path filling and stroking, clipping,
//! blend modes, shadings, tiling patterns, transparency groups, soft masks, and
//! every font format a PDF may embed. That is a renderer, not a feature, and
//! writing one badly produces pages that look almost right, which is worse than
//! having none.
//!
//! So this wraps [`hayro`]: pure Rust, Apache-2.0/MIT. Pure Rust matters here:
//! the alternative, binding Google's PDFium, is a C++ blob of roughly ten
//! megabytes *per architecture*, which on a three-ABI Android build is most of
//! an app's budget spent on one feature.
//!
//! It was chosen by measurement, not reputation. Every fixture in the tree
//! renders, including the deliberately damaged one, the encrypted one, the one
//! whose `/Resources` are inherited, and the one whose inline image contains
//! its own `EI` marker: the last two being exactly where the other candidate
//! failed. See `AGENTS.md` §4b.
//!
//! # This does not replace anything
//!
//! `hayro` reads a PDF to draw it. Titan still owns parsing, editing and
//! writing, because a renderer has no reason to preserve the bytes it did not
//! understand and every reason to discard them. Nothing here is on the save
//! path.

use crate::core::error::{CoreError, Result};

/// One rendered page, as 8-bit RGBA, rows top to bottom, no padding.
///
/// The same shape [`crate::render::raster::RgbaImage`] uses, so a caller does
/// not care whether a page came from a PDF or from Titan's own layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedPage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// The largest page Titan will rasterise, in pixels.
///
/// A PDF may declare a page many metres across, and `scale` is caller-supplied.
/// Without a cap, one document can ask for an allocation that fails on a phone
/// long before anything is drawn.
const MAX_PIXELS: u64 = 64_000_000;

/// Draw one page at `scale`, where 1.0 is 72 pixels per inch.
///
/// `page_index` is zero-based, matching every other page API in Titan;
/// `hayro` counts from zero internally too but exposes pages as an iterator.
/// One rectangle of a rendered page, in pixels at the requested scale, with the
/// origin at the page's top-left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PdfRenderRegion {
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
}

/// Draw one rectangle of a page: a viewport tile.
///
/// # Why this renders the whole page first
///
/// `hayro::render` builds its transform as `scale × page.initial_transform()`
/// and `RenderSettings` carries no origin, so the only region its public API
/// can produce is the page's top-left. Getting an arbitrary tile out of it
/// needs a `Device`, and hayro's own `Renderer` is private to that crate ,
/// implementing one means reproducing ~1100 lines of rasterisation.
///
/// So this draws the page and takes the rectangle out of it. **That bounds
/// what it is good for**: the render costs the same as a whole page, and the
/// `MAX_PIXELS` ceiling still applies to the *page*, not the tile. What it does
/// save is the bridge payload, which is the larger cost in practice: a 512×512
/// tile is a megabyte where the page behind it at 8× is over a hundred.
///
/// The fix upstream is small: add `x_offset`/`y_offset` to
/// `hayro::RenderSettings` and pre-multiply `Affine::translate((-x, -y))` into
/// `initial_transform`. This function's signature is already the one that
/// change would serve, so callers will not move when it lands.
pub fn render_page_region(
    bytes: &[u8],
    password: &str,
    page_index: u32,
    scale: f32,
    region: PdfRenderRegion,
) -> Result<RenderedPage> {
    if region.width == 0 || region.height == 0 {
        return Err(CoreError::Decode(
            "a page region must be at least one pixel wide and one pixel tall".to_string(),
        ));
    }
    let page = render_page_with_password(bytes, password, page_index, scale)?;
    if region.left >= page.width || region.top >= page.height {
        return Err(CoreError::Decode(format!(
            "that region starts outside page {}, which is {} by {} pixels at this scale",
            page_index + 1,
            page.width,
            page.height
        )));
    }
    // Clamp rather than refuse: the tile at the right or bottom edge of a page
    // is legitimately smaller than the ones before it, and making a caller
    // compute that is how off-by-one gaps appear between tiles.
    let width = region.width.min(page.width - region.left);
    let height = region.height.min(page.height - region.top);

    let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
    for row in 0..height {
        let start = (((region.top + row) * page.width + region.left) * 4) as usize;
        pixels.extend_from_slice(&page.pixels[start..start + width as usize * 4]);
    }
    Ok(RenderedPage {
        width,
        height,
        pixels,
    })
}

pub fn render_page(bytes: &[u8], page_index: u32, scale: f32) -> Result<RenderedPage> {
    render_page_with_password(bytes, "", page_index, scale)
}

/// Draw a protected or unprotected page using its user/owner password.
///
/// The password enters the outside renderer independently of Titan's parser;
/// successful rendering therefore also checks that an encrypted rewrite is a
/// real PDF another implementation can decrypt.
pub fn render_page_with_password(
    bytes: &[u8],
    password: &str,
    page_index: u32,
    scale: f32,
) -> Result<RenderedPage> {
    if !scale.is_finite() || scale <= 0.0 || scale > 100.0 {
        return Err(CoreError::Decode(
            "a page can only be drawn at a positive, finite scale".to_string(),
        ));
    }

    let pdf = hayro::hayro_syntax::Pdf::new_with_password(
        std::sync::Arc::new(bytes.to_vec()),
        password,
    )
    .map_err(
        |error| match error {
            hayro::hayro_syntax::LoadPdfError::Decryption(_) => CoreError::Decode(
                "this PDF is protected by a password, which has to be supplied before its pages can be drawn"
                    .to_string(),
            ),
            other => CoreError::Decode(format!("this PDF cannot be drawn: {other:?}")),
        },
    )?;

    let pages = pdf.pages();
    let page = pages
        .get(page_index as usize)
        .ok_or_else(|| CoreError::Decode(format!("this PDF has no page {}", page_index + 1)))?;

    let (width, height) = page.render_dimensions();
    let pixels =
        (width as f64 * scale as f64).ceil() as u64 * (height as f64 * scale as f64).ceil() as u64;
    if pixels > MAX_PIXELS {
        return Err(CoreError::Decode(format!(
            "drawing page {} at this scale would need {pixels} pixels, more than Titan will allocate at once; ask for a smaller scale",
            page_index + 1
        )));
    }

    let cache = hayro::RenderCache::new();
    let pixmap = hayro::render(
        page,
        &cache,
        &hayro::hayro_interpret::InterpreterSettings::default(),
        &hayro::RenderSettings {
            x_scale: scale,
            y_scale: scale,
            // White, not transparent: a page is paper. A transparent background
            // makes black text invisible on any dark surface it is shown on.
            bg_color: hayro::vello_cpu::color::palette::css::WHITE,
            ..Default::default()
        },
    );

    // `hayro` returns premultiplied alpha; the buffer that crosses the bridge is
    // straight RGBA, because that is what every image API on the other side
    // expects and premultiplied values look wrong there.
    let pixels = pixmap
        .data()
        .iter()
        .flat_map(|pixel| {
            let alpha = pixel.a;
            let unmultiply = |channel: u8| -> u8 {
                if alpha == 0 || alpha == 255 {
                    channel
                } else {
                    ((channel as u32 * 255) / alpha as u32).min(255) as u8
                }
            };
            [
                unmultiply(pixel.r),
                unmultiply(pixel.g),
                unmultiply(pixel.b),
                alpha,
            ]
        })
        .collect();

    Ok(RenderedPage {
        width: pixmap.width() as u32,
        height: pixmap.height() as u32,
        pixels,
    })
}

/// How many pages this PDF has, without decoding any of them.
///
/// Cheap enough to call before deciding what to draw.
pub fn page_count(bytes: &[u8]) -> Result<u32> {
    page_count_with_password(bytes, "")
}

pub fn page_count_with_password(bytes: &[u8], password: &str) -> Result<u32> {
    let pdf =
        hayro::hayro_syntax::Pdf::new_with_password(std::sync::Arc::new(bytes.to_vec()), password)
            .map_err(|error| CoreError::Decode(format!("this PDF cannot be drawn: {error:?}")))?;
    Ok(pdf.pages().iter().count() as u32)
}

/// Encode a rendered page as a PNG.
///
/// Kept here rather than in the caller because "give me the page as a file" is
/// the shape most of this is used in: an export, a thumbnail cache, a share
/// sheet, and every caller writing its own encoder is how they drift.
pub fn to_png(page: &RenderedPage) -> Result<Vec<u8>> {
    use std::io::Write;

    let mut raw = Vec::with_capacity((page.width as usize + 1) * page.height as usize * 3);
    for y in 0..page.height {
        // Each row is prefixed with its filter type; 0 means "none", which
        // keeps this simple and lets Deflate do the work.
        raw.push(0);
        for x in 0..page.width {
            let index = ((y * page.width + x) * 4) as usize;
            raw.extend_from_slice(&page.pixels[index..index + 3]);
        }
    }

    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    encoder
        .write_all(&raw)
        .map_err(|error| CoreError::Encode(format!("cannot compress the page image: {error}")))?;
    let compressed = encoder
        .finish()
        .map_err(|error| CoreError::Encode(format!("cannot compress the page image: {error}")))?;

    let chunk = |tag: &[u8], data: &[u8]| -> Vec<u8> {
        let mut out = (data.len() as u32).to_be_bytes().to_vec();
        out.extend_from_slice(tag);
        out.extend_from_slice(data);
        let mut crc = flate2::Crc::new();
        crc.update(tag);
        crc.update(data);
        out.extend_from_slice(&crc.sum().to_be_bytes());
        out
    };

    let mut header = page.width.to_be_bytes().to_vec();
    header.extend_from_slice(&page.height.to_be_bytes());
    // 8 bits per channel, colour type 2 (truecolour), no interlacing.
    header.extend_from_slice(&[8, 2, 0, 0, 0]);

    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend(chunk(b"IHDR", &header));
    png.extend(chunk(b"IDAT", &compressed));
    png.extend(chunk(b"IEND", b""));
    Ok(png)
}

/// Encode a rendered page as a JPEG at `quality` (1–100).
///
/// A JPEG has no transparency, so anything the page left see-through is laid
/// on white paper first: the colour a printed page would show there.
pub fn to_jpeg(page: &RenderedPage, quality: u8) -> Result<Vec<u8>> {
    let mut rgb = Vec::with_capacity(page.width as usize * page.height as usize * 3);
    for pixel in page.pixels.chunks_exact(4) {
        let alpha = pixel[3] as u32;
        for channel in &pixel[..3] {
            rgb.push(((*channel as u32 * alpha + 255 * (255 - alpha)) / 255) as u8);
        }
    }
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality.clamp(1, 100))
        .encode(&rgb, page.width, page.height, image::ExtendedColorType::Rgb8)
        .map_err(|error| CoreError::Encode(format!("cannot encode the page as a JPEG: {error}")))?;
    Ok(out)
}
