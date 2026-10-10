//! Paragraph-level layout: indents, spacing, and stacking paragraphs into a
//! block.
//!
//! [`super::layout`] lays out *one* block of text. A document is a sequence of
//! paragraphs, each with its own margins and spacing, flowing down the page.
//! This module owns that composition: the geometry Word calls Paragraph
//! settings, which cosmic-text has no concept of.

use super::display_list::{DisplayList, FontRef, LayoutLine};
use super::fonts::FontStack;
use super::layout::{
    layout_rich_text, layout_text, LayoutOptions, StyledSpan, TextAlign, TextStyle, WrapMode,
};

/// How baseline-to-baseline distance is derived.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum LineSpacing {
    /// Use the font's natural line height.
    #[default]
    Single,
    /// A multiple of the natural height: 2.0 is double spacing.
    Multiple(f32),
    /// Exactly this many units, even if glyphs are clipped. Word's "Exactly".
    Exact(f32),
    /// At least this many units, growing for tall content. Word's "At least".
    AtLeast(f32),
}

impl LineSpacing {
    /// Resolve against the style's natural line height.
    fn resolve(self, natural: f32) -> f32 {
        match self {
            LineSpacing::Single => natural,
            LineSpacing::Multiple(factor) => natural * factor,
            LineSpacing::Exact(value) => value,
            LineSpacing::AtLeast(value) => natural.max(value),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ParagraphStyle {
    pub align: TextAlign,
    /// Space inset from the left edge of the containing block.
    pub left_indent: f32,
    /// Space inset from the right edge.
    pub right_indent: f32,
    /// Signed offset applied to the first visual line only.
    pub first_line_indent: f32,
    /// Vertical space above the paragraph.
    pub space_before: f32,
    /// Vertical space below it.
    pub space_after: f32,
    pub line_spacing: LineSpacing,
    pub wrap: WrapMode,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParagraphMarker {
    pub text: String,
    pub style: TextStyle,
    /// Distance between the marker's origin and the paragraph text origin.
    pub hanging_indent: f32,
}

/// A paragraph: styled content plus its own geometry.
#[derive(Debug, Clone, PartialEq)]
pub struct Paragraph {
    /// Spans making up the text. A single-element vector is the common case.
    pub spans: Vec<StyledSpan>,
    /// Applied where a span does not override it.
    pub default_style: TextStyle,
    pub style: ParagraphStyle,
    /// Generated numbering/bullet content. It is laid out but consumes no
    /// source offset, so editing and selection remain anchored to body text.
    pub marker: Option<ParagraphMarker>,
}

impl Paragraph {
    /// A paragraph of uniformly styled text.
    pub fn plain(text: impl Into<String>, style: TextStyle) -> Self {
        Self {
            spans: vec![StyledSpan::new(text, style.clone())],
            default_style: style,
            style: ParagraphStyle::default(),
            marker: None,
        }
    }

    pub fn with_style(mut self, style: ParagraphStyle) -> Self {
        self.style = style;
        self
    }

    fn text(&self) -> String {
        self.spans.iter().map(|s| s.text.as_str()).collect()
    }
}

/// Lay out paragraphs stacked vertically within `width`.
///
/// Offsets are continuous across the whole block: paragraph *n*'s offsets
/// continue where paragraph *n−1* ended, plus one unit for the separating
/// newline. That keeps a document's display list addressable with the same
/// UTF-16 offsets `core::document` uses, so selection can span paragraphs.
pub fn layout_paragraphs(
    fonts: &mut FontStack,
    paragraphs: &[Paragraph],
    width: f32,
) -> DisplayList {
    let mut fonts_table: Vec<FontRef> = Vec::new();
    let mut lines: Vec<LayoutLine> = Vec::new();
    let mut y = 0f32;
    let mut offset = 0u32;
    let mut content_width = 0f32;

    for paragraph in paragraphs {
        y += paragraph.style.space_before;

        // Indents shrink the available width; the text is then shifted right by
        // the left indent. Doing it this way means wrapping accounts for the
        // indent, which simply offsetting the result afterwards would not.
        let available =
            (width - paragraph.style.left_indent - paragraph.style.right_indent).max(1.0);

        // The buffer's base metrics must come from the *largest* span, not the
        // paragraph default. A heading is usually a single run whose size the
        // default knows nothing about, and using the default would lay a 24pt
        // heading out with 16pt line height.
        let mut style = paragraph
            .spans
            .iter()
            .max_by(|a, b| {
                a.style
                    .size
                    .partial_cmp(&b.style.size)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|span| span.style.clone())
            .unwrap_or_else(|| paragraph.default_style.clone());
        style.line_height = paragraph.style.line_spacing.resolve(style.line_height);

        let options = LayoutOptions {
            width: Some(available),
            align: paragraph.style.align,
            wrap: paragraph.style.wrap,
        };

        let list = if paragraph.spans.len() == 1 {
            layout_text(fonts, &paragraph.text(), &style, &options)
        } else {
            layout_rich_text(fonts, &paragraph.spans, &style, &options)
        };

        // Fonts are per-layout; merge into one table for the whole block and
        // remap each run's index so the result is self-consistent.
        let base_font_index = fonts_table.len() as u32;
        for font in &list.fonts {
            let mut merged = font.clone();
            merged.index += base_font_index;
            fonts_table.push(merged);
        }

        let paragraph_line_start = lines.len();
        for mut line in list.lines {
            line.index = lines.len() as u32;
            line.top += y;
            line.baseline += y;
            line.start += offset;
            line.end += offset;
            let first_line = lines.len() == paragraph_line_start;
            let line_indent = paragraph.style.left_indent
                + if first_line && paragraph.marker.is_none() {
                    paragraph.style.first_line_indent
                } else {
                    0.0
                };
            for run in &mut line.runs {
                run.font += base_font_index;
                for glyph in &mut run.glyphs {
                    glyph.x += line_indent;
                    glyph.cluster_start += offset;
                    glyph.cluster_end += offset;
                }
            }
            content_width = content_width.max(line_indent + line.width);
            lines.push(line);
        }

        if let (Some(marker), Some(first_line)) =
            (&paragraph.marker, lines.get_mut(paragraph_line_start))
        {
            let marker_options = LayoutOptions {
                width: None,
                align: TextAlign::Start,
                wrap: WrapMode::None,
            };
            let marker_list = layout_text(fonts, &marker.text, &marker.style, &marker_options);
            let marker_font_base = fonts_table.len() as u32;
            for font in &marker_list.fonts {
                let mut merged = font.clone();
                merged.index += marker_font_base;
                fonts_table.push(merged);
            }

            let marker_x = (paragraph.style.left_indent - marker.hanging_indent).max(0.0);
            let mut generated_runs = Vec::new();
            let marker_units: Vec<u16> = marker.text.encode_utf16().collect();
            if let Some(marker_line) = marker_list.lines.first() {
                for mut run in marker_line.runs.clone() {
                    run.font += marker_font_base;
                    run.generated = true;
                    // Each glyph's characters, from its cluster in the
                    // marker's own text, before the clusters are pointed at
                    // the document; the first glyph of a cluster carries it.
                    let mut seen = u32::MAX;
                    run.glyph_text = Some(
                        run.glyphs
                            .iter()
                            .map(|glyph| {
                                if glyph.cluster_start == seen {
                                    return String::new();
                                }
                                seen = glyph.cluster_start;
                                let start = (glyph.cluster_start as usize).min(marker_units.len());
                                let end = (glyph.cluster_end as usize).clamp(start, marker_units.len());
                                String::from_utf16_lossy(&marker_units[start..end])
                            })
                            .collect(),
                    );
                    for glyph in &mut run.glyphs {
                        glyph.x += marker_x;
                        glyph.cluster_start = offset;
                        glyph.cluster_end = offset;
                    }
                    generated_runs.push(run);
                }
                content_width = content_width.max(marker_x + marker_line.width);
            }
            generated_runs.append(&mut first_line.runs);
            first_line.runs = generated_runs;
        }

        y += list.content_height + paragraph.style.space_after;
        // +1 for the newline that separates this paragraph from the next.
        offset += utf16_len(&paragraph.text()) + 1;
    }

    DisplayList {
        layout_width: Some(width),
        content_width,
        content_height: y,
        fonts: fonts_table,
        lines,
    }
}

fn utf16_len(text: &str) -> u32 {
    text.encode_utf16().count() as u32
}
