//! Shaping and line layout.
//!
//! Turns text plus a style into a [`DisplayList`]. Complex-script shaping,
//! bidi reordering and font fallback come from cosmic-text; what this module
//! owns is the part specific to Titan: **translating cosmic-text's byte offsets
//! into the UTF-16 document offsets everything else speaks**.
//!
//! # The offset trap
//!
//! cosmic-text reports each glyph's cluster as a byte range *within its logical
//! line*. Titan addresses documents in UTF-16 code units from the start of the
//! document. Three separate conversions are therefore needed: line-relative to
//! document-relative, and bytes to UTF-16, and getting any of them wrong moves
//! the caret silently, only on documents containing non-ASCII text.
//!
//! [`PreparedText`] therefore tracks cosmic-text's own line splitting rather
//! than reusing `core::buffer`'s. The two happen to agree today, but they are
//! not coupled: `run.line_i` indexes cosmic-text's lines, so if that ever
//! diverges, every caret after the first newline would land in the wrong place.

use std::collections::HashMap;

use cosmic_text::{
    fontdb, Align, Attrs, Buffer, Color, FeatureTag, FontFeatures, Metrics, Shaping, Style,
    UnderlineStyle as CosmicUnderline, Wrap,
};

use super::display_list::{
    DisplayList, FontRef, GlyphRun, LayoutLine, PositionedGlyph, TextCase, TextStrike,
    TextUnderline, VerticalPosition,
};
use super::fonts::{FontFamily, FontStack};

#[derive(Debug, Clone, PartialEq)]
pub struct TextStyle {
    pub family: FontFamily,
    pub size: f32,
    /// Baseline-to-baseline distance. Word calls this "exactly" line spacing.
    pub line_height: f32,
    /// CSS-style numeric weight: 400 regular, 700 bold.
    pub weight: u16,
    pub italic: bool,
    /// Packed `0xRRGGBBAA`. `None` leaves the choice to the renderer, which is
    /// what a plain text editor wants (it follows the app theme); documents
    /// carrying explicit colours set it.
    pub color: Option<u32>,
    pub underline: TextUnderline,
    pub underline_color: Option<u32>,
    pub strike: TextStrike,
    /// Packed `0xRRGGBBAA` behind the text.
    pub background: Option<u32>,
    pub text_case: TextCase,
    pub vertical_position: VerticalPosition,
    /// Signed layout units. Positive raises the glyphs.
    pub baseline_shift: f32,
    /// Extra advance between characters, in layout units.
    pub letter_spacing: f32,
    /// Horizontal character scale where 1.0 is unchanged.
    pub horizontal_scale: f32,
    /// Apply kerning at or above this font size. `None` uses the font default.
    pub kerning_threshold: Option<f32>,
    /// An explicit source direction. Bidi still determines each glyph's
    /// visual direction; this records the run-level request for weak text.
    pub direction_rtl: Option<bool>,
    pub language: Option<String>,
    /// An address this text links to: what a document's hyperlink becomes
    /// when it is set as a PDF, a clickable area over these glyphs.
    pub link: Option<String>,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            family: FontFamily::SansSerif,
            size: 16.0,
            line_height: 20.0,
            weight: 400,
            italic: false,
            color: None,
            underline: TextUnderline::None,
            underline_color: None,
            strike: TextStrike::None,
            background: None,
            text_case: TextCase::Normal,
            vertical_position: VerticalPosition::Normal,
            baseline_shift: 0.0,
            letter_spacing: 0.0,
            horizontal_scale: 1.0,
            kerning_threshold: None,
            direction_rtl: None,
            language: None,
            link: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextAlign {
    /// Left in LTR, right in RTL.
    #[default]
    Start,
    Center,
    End,
    Justified,
}

impl TextAlign {
    fn as_cosmic(self) -> Align {
        match self {
            TextAlign::Start => Align::Left,
            TextAlign::Center => Align::Center,
            TextAlign::End => Align::End,
            TextAlign::Justified => Align::Justified,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WrapMode {
    /// No wrapping: lines run past the layout width. What a spreadsheet cell
    /// or a `nowrap` run needs.
    None,
    /// Break at word boundaries, falling back to mid-word only when a single
    /// word cannot fit. This is what a document editor wants.
    #[default]
    Word,
    /// Break anywhere, for CJK and for hard-constrained columns.
    Glyph,
}

impl WrapMode {
    fn as_cosmic(self) -> Wrap {
        match self {
            WrapMode::None => Wrap::None,
            WrapMode::Word => Wrap::WordOrGlyph,
            WrapMode::Glyph => Wrap::Glyph,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct LayoutOptions {
    /// Width to wrap into. `None` lays out on a single unbounded line.
    pub width: Option<f32>,
    pub align: TextAlign,
    pub wrap: WrapMode,
}

/// Text as shaped, plus the map back to the source's UTF-16 offsets.
///
/// Most styles leave the characters unchanged. Word's all-caps property is a
/// display transform, however, and Unicode uppercasing can expand one scalar
/// into several. Shaping the uppercase text and then counting *its* UTF-16
/// units would move every caret after such a character. This table keeps the
/// renderer visually correct without changing the document coordinate space.
struct PreparedText {
    segments: Vec<String>,
    full: String,
    /// Indexed by byte offset in `full`.
    source_utf16_at_byte: Vec<u32>,
    /// Byte offset in `full` at which each cosmic-text logical line starts.
    line_byte_starts: Vec<usize>,
}

impl PreparedText {
    fn new<'a>(segments: impl IntoIterator<Item = (&'a str, TextCase)>) -> Self {
        let mut rendered_segments = Vec::new();
        let mut full = String::new();
        let mut source_utf16_at_byte = vec![0u32];
        let mut source_utf16 = 0u32;

        for (source, text_case) in segments {
            let mut rendered = String::new();
            for character in source.chars() {
                let transformed = match text_case {
                    TextCase::AllCaps => character.to_uppercase().collect::<String>(),
                    TextCase::Normal | TextCase::SmallCaps => character.to_string(),
                };
                let source_start = source_utf16;
                source_utf16 += character.len_utf16() as u32;

                rendered.push_str(&transformed);
                full.push_str(&transformed);
                // Interior byte boundaries map to the source character's
                // leading edge. The final boundary maps to its trailing edge.
                // An uppercase expansion is therefore one caret cluster even
                // if the shaper emits several glyphs for it.
                source_utf16_at_byte.extend(std::iter::repeat_n(source_start, transformed.len()));
                if let Some(last) = source_utf16_at_byte.last_mut() {
                    *last = source_utf16;
                }
            }
            rendered_segments.push(rendered);
        }

        let line_byte_starts = line_byte_starts(&full);
        Self {
            segments: rendered_segments,
            full,
            source_utf16_at_byte,
            line_byte_starts,
        }
    }

    fn source_utf16(&self, byte_offset: usize) -> u32 {
        self.source_utf16_at_byte
            .get(byte_offset)
            .copied()
            .unwrap_or_else(|| self.source_utf16_at_byte.last().copied().unwrap_or(0))
    }
}

fn line_byte_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0usize];
    let mut start = 0usize;
    while start < text.len() {
        let Some(relative) = text[start..].find(['\r', '\n']) else {
            break;
        };
        let end = start + relative;
        let after = &text[end..];
        let terminator_len = if after.starts_with("\r\n") || after.starts_with("\n\r") {
            2
        } else {
            1
        };
        start = end + terminator_len;
        starts.push(start);
    }
    starts
}

/// One styled span of a rich-text block.
///
/// A DOCX paragraph is a sequence of these: same paragraph, different fonts,
/// sizes, weights and colours per run.
#[derive(Debug, Clone, PartialEq)]
pub struct StyledSpan {
    pub text: String,
    pub style: TextStyle,
}

impl StyledSpan {
    pub fn new(text: impl Into<String>, style: TextStyle) -> Self {
        Self {
            text: text.into(),
            style,
        }
    }
}

/// Build the cosmic-text attributes a style describes.
fn attrs_for(style: &TextStyle) -> Attrs<'_> {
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
        .weight(fontdb::Weight(style.weight))
        .style(if style.italic {
            Style::Italic
        } else {
            Style::Normal
        })
        .metrics(Metrics::new(style.size, style.line_height))
        .font_features(features);

    if style.letter_spacing != 0.0 && style.size != 0.0 {
        // cosmic-text expresses tracking in em; Titan's public render model is
        // in points/layout units, matching Word's conversion at the codec edge.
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

fn rgba_to_color(rgba: u32) -> Color {
    let [r, g, b, a] = rgba.to_be_bytes();
    Color::rgba(r, g, b, a)
}

fn color_to_rgba(color: Color) -> u32 {
    u32::from_be_bytes([color.r(), color.g(), color.b(), color.a()])
}

/// True when no font can draw anything, so callers can bail before cosmic-text
/// panics with "no default font found" on an empty database: a panic there
/// would unwind across the FFI boundary and take the app down.
fn no_fonts(fonts: &FontStack, options: &LayoutOptions) -> Option<DisplayList> {
    (fonts.face_count() == 0).then(|| DisplayList {
        layout_width: options.width,
        ..DisplayList::default()
    })
}

fn new_buffer(fonts: &mut FontStack, style: &TextStyle, options: &LayoutOptions) -> Buffer {
    let metrics = Metrics::new(style.size, style.line_height);
    let mut buffer = Buffer::new(fonts.system_mut(), metrics);
    buffer.set_size(options.width, None);
    buffer.set_wrap(options.wrap.as_cosmic());
    buffer
}

/// Lay out uniformly styled text.
pub fn layout_text(
    fonts: &mut FontStack,
    text: &str,
    style: &TextStyle,
    options: &LayoutOptions,
) -> DisplayList {
    if let Some(empty) = no_fonts(fonts, options) {
        return empty;
    }

    let prepared = PreparedText::new([(text, style.text_case)]);
    let mut buffer = new_buffer(fonts, style, options);
    let attrs = attrs_for(style);
    buffer.set_text(
        &prepared.full,
        &attrs,
        Shaping::Advanced,
        Some(options.align.as_cosmic()),
    );
    buffer.shape_until_scroll(fonts.system_mut(), false);

    build_display_list(fonts, &buffer, &prepared, options, &[style])
}

/// Lay out a run of differently styled spans as one continuous block.
///
/// Wrapping and bidi are resolved across the *whole* block, not per span ,
/// which is the point: a bold word mid-sentence must not force a line break,
/// and offsets must stay continuous across the span boundary.
pub fn layout_rich_text(
    fonts: &mut FontStack,
    spans: &[StyledSpan],
    default_style: &TextStyle,
    options: &LayoutOptions,
) -> DisplayList {
    if let Some(empty) = no_fonts(fonts, options) {
        return empty;
    }

    let prepared = PreparedText::new(
        spans
            .iter()
            .map(|span| (span.text.as_str(), span.style.text_case)),
    );
    let mut buffer = new_buffer(fonts, default_style, options);

    let default_attrs = attrs_for(default_style);
    let pairs: Vec<(&str, Attrs<'_>)> = spans
        .iter()
        .enumerate()
        .map(|(index, span)| {
            (
                prepared.segments[index].as_str(),
                attrs_for(&span.style).metadata(index + 1),
            )
        })
        .collect();

    buffer.set_rich_text(
        pairs,
        &default_attrs,
        Shaping::Advanced,
        Some(options.align.as_cosmic()),
    );
    buffer.shape_until_scroll(fonts.system_mut(), false);

    let mut style_lookup: Vec<&TextStyle> = Vec::with_capacity(spans.len() + 1);
    style_lookup.push(default_style);
    style_lookup.extend(spans.iter().map(|span| &span.style));
    build_display_list(fonts, &buffer, &prepared, options, &style_lookup)
}

/// Convert a shaped buffer into a [`DisplayList`], mapping offsets as it goes.
fn build_display_list(
    fonts: &FontStack,
    buffer: &Buffer,
    text: &PreparedText,
    options: &LayoutOptions,
    styles: &[&TextStyle],
) -> DisplayList {
    // Assign each face a stable index so runs reference it cheaply.
    let mut font_indices: HashMap<fontdb::ID, u32> = HashMap::new();
    let mut font_ids: Vec<fontdb::ID> = Vec::new();

    let mut lines: Vec<LayoutLine> = Vec::new();
    let mut content_width = 0f32;
    let mut content_height = 0f32;

    for (visual_index, run) in buffer.layout_runs().enumerate() {
        let line_byte_start = text.line_byte_starts.get(run.line_i).copied().unwrap_or(0);

        let mut runs: Vec<GlyphRun> = Vec::new();
        let mut line_start = u32::MAX;
        let mut line_end = 0u32;

        for glyph in run.glyphs {
            let font_index = *font_indices.entry(glyph.font_id).or_insert_with(|| {
                font_ids.push(glyph.font_id);
                (font_ids.len() - 1) as u32
            });

            let cluster_start = text.source_utf16(line_byte_start + glyph.start);
            let cluster_end = text.source_utf16(line_byte_start + glyph.end);
            line_start = line_start.min(cluster_start);
            line_end = line_end.max(cluster_end);

            let rtl = glyph.level.is_rtl();
            let color = glyph.color_opt.map(color_to_rgba);
            let style = styles
                .get(glyph.metadata)
                .copied()
                .unwrap_or_else(|| styles[0]);
            // `physical()` shows the render position is x + size*x_offset and
            // y - size*y_offset; fold that in so callers never re-derive it.
            let positioned = PositionedGlyph {
                glyph_id: glyph.glyph_id,
                x: glyph.x + glyph.font_size * glyph.x_offset,
                y: glyph.y - glyph.font_size * glyph.y_offset - style.baseline_shift,
                advance: glyph.w,
                cluster_start,
                cluster_end,
            };

            // Extend the current run when font, size, direction, colour and
            // weight all match; otherwise start a new one. Runs are the
            // batching unit for drawing.
            //
            // Weight belongs in this key even though the face id is here too.
            // A family with no real bold resolves both weights to the same
            // face, so splitting on the face alone merges a bold span into the
            // regular text around it and the renderer never learns it has to
            // synthesize the bold. That made this depend on which fonts a
            // machine happened to have installed: the same document split into
            // two runs on one platform and one on another.
            let weight = glyph.font_weight.0;
            match runs.last_mut() {
                Some(last)
                    if last.font == font_index
                        && last.font_size == glyph.font_size
                        && last.rtl == rtl
                        && last.color == color
                        && last.weight == weight
                        && last.italic == style.italic
                        && last.underline == style.underline
                        && last.underline_color == style.underline_color
                        && last.strike == style.strike
                        && last.background == style.background
                        && last.text_case == style.text_case
                        && last.vertical_position == style.vertical_position
                        && last.baseline_shift == style.baseline_shift
                        && last.letter_spacing == style.letter_spacing
                        && last.horizontal_scale == style.horizontal_scale
                        && last.direction_rtl == style.direction_rtl
                        && last.language == style.language
                        && last.link == style.link =>
                {
                    last.glyphs.push(positioned);
                }
                _ => runs.push(GlyphRun {
                    font: font_index,
                    font_size: glyph.font_size,
                    rtl,
                    color,
                    weight,
                    italic: style.italic,
                    underline: style.underline,
                    underline_color: style.underline_color,
                    strike: style.strike,
                    background: style.background,
                    text_case: style.text_case,
                    vertical_position: style.vertical_position,
                    baseline_shift: style.baseline_shift,
                    letter_spacing: style.letter_spacing,
                    horizontal_scale: style.horizontal_scale,
                    direction_rtl: style.direction_rtl,
                    language: style.language.clone(),
                    link: style.link.clone(),
                    glyph_text: None,
                    generated: false,
                    glyphs: vec![positioned],
                }),
            }
        }

        if line_start == u32::MAX {
            // A blank line still occupies space and can hold the caret.
            let source_start = text.source_utf16(line_byte_start);
            line_start = source_start;
            line_end = source_start;
        }

        content_width = content_width.max(run.line_w);
        content_height = content_height.max(run.line_top + run.line_height);

        lines.push(LayoutLine {
            index: visual_index as u32,
            source_line: run.line_i as u32,
            top: run.line_top,
            baseline: run.line_y,
            height: run.line_height,
            width: run.line_w,
            rtl: run.rtl,
            start: line_start,
            end: line_end,
            runs,
        });
    }

    let font_table = font_ids
        .iter()
        .enumerate()
        .map(|(index, id)| {
            let (family, post_script_name, weight, italic) = fonts
                .describe(*id)
                .unwrap_or_else(|| ("unknown".into(), "unknown".into(), 400, false));
            FontRef {
                index: index as u32,
                family,
                post_script_name,
                weight,
                italic,
                // The first face is the requested one; anything else was
                // substituted by fallback for characters it could not cover.
                is_fallback: index > 0,
            }
        })
        .collect();

    DisplayList {
        layout_width: options.width,
        content_width,
        content_height,
        fonts: font_table,
        lines,
    }
}
