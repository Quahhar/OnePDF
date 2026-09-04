//! Rasterisation to an RGBA buffer.
//!
//! Turns text into pixels entirely in Rust. This is the path for page
//! thumbnails, print/PDF export, and any surface where handing Flutter a
//! finished image beats streaming a glyph atlas.
//!
//! It is deliberately *not* the only path. [`super::display_list`] stays the
//! primary output, because an interactive editor wants glyph positions — for
//! selection, carets and crisp rescaling — not a bitmap. Both are supported;
//! neither is imposed.

use cosmic_text::{
    Attrs, Buffer, Color, FeatureTag, FontFeatures, Metrics, Shaping, SwashCache,
    UnderlineStyle as CosmicUnderline,
};

use super::display_list::{TextCase, TextStrike, TextUnderline};
use super::fonts::FontStack;
use super::layout::{LayoutOptions, StyledSpan, TextStyle};

/// An 8-bit RGBA image, rows top to bottom, no padding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    /// `width * height * 4` bytes.
    pub pixels: Vec<u8>,
}

impl RgbaImage {
    pub fn new(width: u32, height: u32, background: u32) -> Self {
        let [r, g, b, a] = background.to_be_bytes();
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..(width * height) {
            pixels.extend_from_slice(&[r, g, b, a]);
        }
        Self {
            width,
            height,
            pixels,
        }
    }

    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let i = ((y * self.width + x) * 4) as usize;
        Some([
            self.pixels[i],
            self.pixels[i + 1],
            self.pixels[i + 2],
            self.pixels[i + 3],
        ])
    }

    /// Whether anything was drawn — useful as a smoke test that rendering
    /// actually produced ink rather than silently emitting a blank page.
    pub fn is_blank(&self) -> bool {
        if self.pixels.len() < 4 {
            return true;
        }
        let first = &self.pixels[0..4];
        self.pixels.chunks_exact(4).all(|p| p == first)
    }

    /// Source-over alpha blend of one pixel. Out-of-bounds coordinates are
    /// clipped, so callers never have to bounds-check before drawing.
    pub fn blend_pixel(&mut self, x: i32, y: i32, color: [u8; 4]) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let alpha = color[3] as u32;
        if alpha == 0 {
            return;
        }
        let i = ((y as u32 * self.width + x as u32) * 4) as usize;
        if alpha == 255 {
            self.pixels[i..i + 4].copy_from_slice(&color);
            return;
        }
        let inverse = 255 - alpha;
        for (channel, source) in color.iter().take(3).enumerate() {
            let src = *source as u32 * alpha;
            let dst = self.pixels[i + channel] as u32 * inverse;
            self.pixels[i + channel] = ((src + dst) / 255) as u8;
        }
        let dst_alpha = self.pixels[i + 3] as u32;
        self.pixels[i + 3] = (alpha + dst_alpha * inverse / 255).min(255) as u8;
    }
}

/// What to draw and how big to make the canvas.
#[derive(Debug, Clone)]
pub struct RasterOptions {
    pub width: u32,
    pub height: u32,
    /// Packed `0xRRGGBBAA`.
    pub background: u32,
    /// Used for any run that does not carry its own colour.
    pub default_color: u32,
    /// Where the text block starts within the canvas.
    pub origin: (f32, f32),
}

impl Default for RasterOptions {
    fn default() -> Self {
        Self {
            width: 512,
            height: 256,
            background: 0xFFFF_FFFF,
            default_color: 0x0000_00FF,
            origin: (0.0, 0.0),
        }
    }
}

fn rgba_to_color(rgba: u32) -> Color {
    let [r, g, b, a] = rgba.to_be_bytes();
    Color::rgba(r, g, b, a)
}

/// Render uniformly styled text to an image.
pub fn rasterize_text(
    fonts: &mut FontStack,
    text: &str,
    style: &TextStyle,
    layout: &LayoutOptions,
    options: &RasterOptions,
) -> RgbaImage {
    let rendered = display_text(text, style.text_case);
    rasterize(
        fonts,
        options,
        |fonts, buffer| {
            let attrs = attrs_of(style);
            buffer.set_text(&rendered, &attrs, Shaping::Advanced, Some(align_of(layout)));
            buffer.shape_until_scroll(fonts.system_mut(), false);
        },
        style,
        layout,
    )
}

/// Render styled spans to an image.
pub fn rasterize_rich_text(
    fonts: &mut FontStack,
    spans: &[StyledSpan],
    default_style: &TextStyle,
    layout: &LayoutOptions,
    options: &RasterOptions,
) -> RgbaImage {
    let rendered: Vec<String> = spans
        .iter()
        .map(|span| display_text(&span.text, span.style.text_case))
        .collect();
    rasterize(
        fonts,
        options,
        |fonts, buffer| {
            let default_attrs = attrs_of(default_style);
            let pairs: Vec<(&str, Attrs<'_>)> = spans
                .iter()
                .enumerate()
                .map(|(index, span)| (rendered[index].as_str(), attrs_of(&span.style)))
                .collect();
            buffer.set_rich_text(
                pairs,
                &default_attrs,
                Shaping::Advanced,
                Some(align_of(layout)),
            );
            buffer.shape_until_scroll(fonts.system_mut(), false);
        },
        default_style,
        layout,
    )
}

fn display_text(text: &str, text_case: TextCase) -> String {
    match text_case {
        TextCase::AllCaps => text.chars().flat_map(char::to_uppercase).collect(),
        TextCase::Normal | TextCase::SmallCaps => text.to_string(),
    }
}

fn rasterize(
    fonts: &mut FontStack,
    options: &RasterOptions,
    fill: impl FnOnce(&mut FontStack, &mut Buffer),
    style: &TextStyle,
    layout: &LayoutOptions,
) -> RgbaImage {
    let mut image = RgbaImage::new(options.width, options.height, options.background);

    // Same guard as layout: cosmic-text panics on an empty font database, and a
    // panic across FFI kills the app. A blank canvas is the honest result.
    if fonts.face_count() == 0 {
        return image;
    }

    let metrics = Metrics::new(style.size, style.line_height);
    let mut buffer = Buffer::new(fonts.system_mut(), metrics);
    buffer.set_size(
        layout.width.or(Some(options.width as f32)),
        Some(options.height as f32),
    );
    buffer.set_wrap(wrap_of(layout));
    fill(fonts, &mut buffer);

    let mut cache = SwashCache::new();
    let (origin_x, origin_y) = options.origin;
    let default = rgba_to_color(options.default_color);

    // `draw` hands back solid rectangles of colour — for glyphs these are
    // single coverage-blended pixels. Blending here rather than overwriting is
    // what makes antialiased edges look right over a coloured background.
    buffer.draw(
        fonts.system_mut(),
        &mut cache,
        default,
        |x, y, w, h, color| {
            let rgba = [color.r(), color.g(), color.b(), color.a()];
            for dy in 0..h as i32 {
                for dx in 0..w as i32 {
                    image.blend_pixel(x + dx + origin_x as i32, y + dy + origin_y as i32, rgba);
                }
            }
        },
    );

    image
}

fn attrs_of(style: &TextStyle) -> Attrs<'_> {
    let mut features = FontFeatures::new();
    if style.text_case == TextCase::SmallCaps {
        features.enable(FeatureTag::SMALL_CAPS);
    }
    if style
        .kerning_threshold
        .is_some_and(|threshold| style.size < threshold)
    {
        features.disable(FeatureTag::KERNING);
    }
    let mut attrs = Attrs::new()
        .family(style.family.as_cosmic())
        .weight(cosmic_text::fontdb::Weight(style.weight))
        .style(if style.italic {
            cosmic_text::Style::Italic
        } else {
            cosmic_text::Style::Normal
        })
        .metrics(Metrics::new(style.size, style.line_height))
        .font_features(features);
    if style.letter_spacing != 0.0 && style.size != 0.0 {
        attrs = attrs.letter_spacing(style.letter_spacing / style.size);
    }
    attrs = match style.underline {
        TextUnderline::None => attrs,
        TextUnderline::Double | TextUnderline::WavyDouble => {
            attrs.underline(CosmicUnderline::Double)
        }
        _ => attrs.underline(CosmicUnderline::Single),
    };
    if let Some(color) = style.underline_color {
        attrs = attrs.underline_color(rgba_to_color(color));
    }
    if style.strike != TextStrike::None {
        attrs = attrs.strikethrough();
    }
    match style.color {
        Some(rgba) => attrs.color(rgba_to_color(rgba)),
        None => attrs,
    }
}

fn align_of(layout: &LayoutOptions) -> cosmic_text::Align {
    match layout.align {
        super::layout::TextAlign::Start => cosmic_text::Align::Left,
        super::layout::TextAlign::Center => cosmic_text::Align::Center,
        super::layout::TextAlign::End => cosmic_text::Align::End,
        super::layout::TextAlign::Justified => cosmic_text::Align::Justified,
    }
}

fn wrap_of(layout: &LayoutOptions) -> cosmic_text::Wrap {
    match layout.wrap {
        super::layout::WrapMode::None => cosmic_text::Wrap::None,
        super::layout::WrapMode::Word => cosmic_text::Wrap::WordOrGlyph,
        super::layout::WrapMode::Glyph => cosmic_text::Wrap::Glyph,
    }
}
