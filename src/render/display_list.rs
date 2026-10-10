//! The renderer-agnostic output of layout.
//!
//! Layout produces a *display list*: where every glyph sits, which font drew
//! it, and, critically, which part of the document it came from. Nothing here
//! knows how pixels eventually appear.
//!
//! That decoupling is deliberate. Whether Flutter ends up painting these via a
//! glyph atlas (`Canvas.drawAtlas`), or Rust rasterises whole pages to images,
//! is a decision for when UI work starts. Both consume this same structure, and
//! so will PDF export later. Committing to a paint strategy now would bake a
//! guess into every format that follows.
//!
//! # Offsets
//!
//! Every offset here is a **UTF-16 code unit into the document**, matching
//! `core::buffer` and Dart. cosmic-text works in byte offsets within a line, so
//! [`super::layout`] translates before anything reaches this module: otherwise
//! caret placement would drift the moment a document contained an emoji.

/// A font actually used by a layout, so runs can reference it by index rather
/// than repeating the metadata per glyph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontRef {
    /// Index into [`DisplayList::fonts`].
    pub index: u32,
    pub family: String,
    pub post_script_name: String,
    pub weight: u16,
    pub italic: bool,
    /// True when this font was chosen by fallback rather than requested ,
    /// useful for diagnosing "why is this CJK text in a different face".
    pub is_fallback: bool,
}

/// One glyph, positioned relative to its line's origin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PositionedGlyph {
    /// Index within the font, *not* a character. Ligatures make these differ.
    pub glyph_id: u16,
    /// Horizontal offset from the line start.
    pub x: f32,
    /// Vertical offset from the baseline (usually 0; non-zero for marks).
    pub y: f32,
    pub advance: f32,
    /// Start of the cluster this glyph belongs to, as a UTF-16 document offset.
    ///
    /// A cluster is the unit a caret can sit either side of. One glyph may
    /// cover several code units (a ligature, an emoji), and several glyphs may
    /// share one cluster (a base plus combining marks), so this is *not* a
    /// bijection with glyphs.
    pub cluster_start: u32,
    /// End of the cluster, exclusive.
    pub cluster_end: u32,
}

/// Underline geometry retained by the display list. The painter may
/// approximate a pattern it cannot draw, but the distinction is never erased
/// at layout time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextUnderline {
    #[default]
    None,
    Single,
    Words,
    Double,
    Thick,
    Dotted,
    DottedHeavy,
    Dash,
    DashedHeavy,
    DashLong,
    DashLongHeavy,
    DotDash,
    DashDotHeavy,
    DotDotDash,
    DashDotDotHeavy,
    Wave,
    WavyHeavy,
    WavyDouble,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextStrike {
    #[default]
    None,
    Single,
    Double,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextCase {
    #[default]
    Normal,
    SmallCaps,
    AllCaps,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VerticalPosition {
    #[default]
    Normal,
    Superscript,
    Subscript,
}

/// A maximal span of glyphs sharing one font and size: the unit a renderer
/// can draw in a single batched call.
#[derive(Debug, Clone, PartialEq)]
pub struct GlyphRun {
    /// Index into [`DisplayList::fonts`].
    pub font: u32,
    pub font_size: f32,
    /// True when this run reads right-to-left.
    pub rtl: bool,
    /// Packed `0xRRGGBBAA` when the source specified a colour; `None` means
    /// "use the renderer's default", so a plain text editor can follow the
    /// app theme instead of being forced to black.
    pub color: Option<u32>,
    /// The weight the text asked for, 100–900, where 400 is regular and 700
    /// bold.
    ///
    /// This is the *requested* weight, not the weight of the face that was
    /// found. The two differ whenever a family has no real bold: the shaper
    /// falls back to the regular face, and a renderer has to synthesize the
    /// bold itself. Without this a run carrying regular glyphs is
    /// indistinguishable from one that should be emboldened, and the text
    /// silently renders too light.
    pub weight: u16,
    /// Whether the text asked to be slanted. Like `weight`, the request and
    /// not the face: a family with no italic resolves to its upright face, and
    /// a renderer that is not told has no way to slant it.
    pub italic: bool,
    pub underline: TextUnderline,
    pub underline_color: Option<u32>,
    pub strike: TextStrike,
    /// Packed `0xRRGGBBAA` behind the glyphs.
    pub background: Option<u32>,
    pub text_case: TextCase,
    pub vertical_position: VerticalPosition,
    /// Additional signed baseline shift in layout units. Positive is up.
    pub baseline_shift: f32,
    /// Tracking in layout units.
    pub letter_spacing: f32,
    /// Horizontal scale where 1.0 is unchanged.
    pub horizontal_scale: f32,
    /// An explicit direction requested by the source, when present.
    pub direction_rtl: Option<bool>,
    /// BCP-47 language tag used for shaping, proofing and hyphenation.
    pub language: Option<String>,
    /// The address the text links to, if it is a link.
    pub link: Option<String>,
    /// For generated content: the characters each glyph draws, in order.
    /// A generated run's clusters point at no document text (they must not
    /// move the document's offsets), so the characters travel here, for a
    /// PDF's text to say "1." where the number is drawn.
    pub glyph_text: Option<Vec<String>>,
    /// Generated visual content such as a list marker. Its glyphs carry the
    /// paragraph's leading offset but do not consume document text.
    pub generated: bool,
    pub glyphs: Vec<PositionedGlyph>,
}

/// One *visual* line: a paragraph that wraps produces several of these.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutLine {
    /// Visual line index, counting wrapped lines.
    pub index: u32,
    /// Logical line (paragraph) this came from, matching `core::buffer` lines.
    pub source_line: u32,
    /// Y of the line's top edge.
    pub top: f32,
    /// Y of the baseline, where glyph `y` is measured from.
    pub baseline: f32,
    pub height: f32,
    /// Width of the inked content, which is not the layout width.
    pub width: f32,
    pub rtl: bool,
    /// UTF-16 document offset of the first character on this visual line.
    pub start: u32,
    /// UTF-16 document offset just past the last character.
    pub end: u32,
    pub runs: Vec<GlyphRun>,
}

impl LayoutLine {
    pub fn bottom(&self) -> f32 {
        self.top + self.height
    }

    pub fn contains_offset(&self, offset: u32) -> bool {
        offset >= self.start && offset < self.end
    }
}

/// A laid-out block of text.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DisplayList {
    /// Width the text was laid out into, if it was constrained.
    pub layout_width: Option<f32>,
    /// Widest inked line: may exceed `layout_width` when wrapping is off.
    pub content_width: f32,
    pub content_height: f32,
    pub fonts: Vec<FontRef>,
    pub lines: Vec<LayoutLine>,
}

impl DisplayList {
    pub fn glyph_count(&self) -> usize {
        self.lines
            .iter()
            .flat_map(|l| l.runs.iter())
            .map(|r| r.glyphs.len())
            .sum()
    }

    /// The visual line containing a UTF-16 offset.
    ///
    /// At a wrap point one offset belongs to two lines; this returns the
    /// earlier, which is where a caret is conventionally drawn.
    pub fn line_at_offset(&self, offset: u32) -> Option<&LayoutLine> {
        self.lines
            .iter()
            .find(|l| l.contains_offset(offset))
            .or_else(|| self.lines.last().filter(|l| offset >= l.start))
    }

    /// Caret position for an offset: `(x, top, height)` relative to the block.
    ///
    /// The caret sits on a *cluster* boundary, so an offset inside a ligature
    /// or surrogate pair snaps to the cluster's leading edge rather than
    /// landing in the middle of a glyph.
    pub fn caret_at_offset(&self, offset: u32) -> Option<(f32, f32, f32)> {
        let line = self.line_at_offset(offset)?;

        for run in &line.runs {
            if run.generated {
                continue;
            }
            for glyph in &run.glyphs {
                if offset >= glyph.cluster_start && offset < glyph.cluster_end {
                    // Leading edge, which is the right edge in RTL.
                    let x = if run.rtl {
                        glyph.x + glyph.advance
                    } else {
                        glyph.x
                    };
                    return Some((x, line.top, line.height));
                }
            }
        }

        // Past the last cluster: caret goes at the line's trailing edge.
        let x = if line.rtl { 0.0 } else { line.width };
        Some((x, line.top, line.height))
    }

    /// The UTF-16 offset nearest a point: the hit-test a tap performs.
    pub fn offset_at_point(&self, x: f32, y: f32) -> u32 {
        let Some(line) = self
            .lines
            .iter()
            .find(|l| y >= l.top && y < l.bottom())
            .or_else(|| {
                if self.lines.first().is_some_and(|l| y < l.top) {
                    self.lines.first()
                } else {
                    self.lines.last()
                }
            })
        else {
            return 0;
        };

        let mut best = line.start;
        let mut best_distance = f32::MAX;

        for run in &line.runs {
            if run.generated {
                continue;
            }
            for glyph in &run.glyphs {
                // Both edges are candidates, so tapping the right half of a
                // character puts the caret after it, as users expect.
                for (edge_x, offset) in [
                    (glyph.x, glyph.cluster_start),
                    (glyph.x + glyph.advance, glyph.cluster_end),
                ] {
                    let distance = (edge_x - x).abs();
                    if distance < best_distance {
                        best_distance = distance;
                        best = offset;
                    }
                }
            }
        }

        if (line.width - x).abs() < best_distance {
            best = line.end;
        }
        best
    }
}
