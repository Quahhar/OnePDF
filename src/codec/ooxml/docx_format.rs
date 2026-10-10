//! Reading DOCX formatting, so a Word document renders as it actually looks.
//!
//! Separate from the offset-mapping parser in [`super::docx`] on purpose: that
//! one exists to make *editing* safe and must track byte positions precisely;
//! this one exists to make *viewing* faithful and cares about properties. Two
//! small focused passes beat one that does both badly.
//!
//! # Units
//!
//! WordprocessingML measures in units that are easy to get wrong:
//!
//! * `w:sz`: font size in **half-points**, so `24` means 12 pt
//! * `w:ind`, `w:spacing`: **twips**, twentieths of a point, so `720` is 36 pt
//! * `w:spacing/@w:line`: 240ths of a line when `lineRule` is `auto`
//!
//! Every conversion happens here, once, rather than at each call site.

use quick_xml::events::Event;
use quick_xml::Reader;

use super::docx_numbering::{NumberingProperties, ResolvedNumbering};
use crate::core::error::{CoreError, Result};
use crate::render::{
    FontFamily, LineSpacing, Paragraph, ParagraphStyle, StyledSpan, TextAlign, TextCase,
    TextStrike, TextStyle, TextUnderline, VerticalPosition, WrapMode,
};

/// Every underline value admitted by ECMA-376's `ST_Underline`, plus a
/// forward-compatible escape hatch. Keeping the exact kind matters even while
/// the renderer has to approximate a rare pattern: an editor must not turn a
/// wavy underline into a single line merely because the run was inspected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnderlineStyle {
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
    Unknown(String),
}

impl UnderlineStyle {
    fn from_ooxml(value: &str) -> Self {
        match value {
            "none" => Self::None,
            "single" => Self::Single,
            "words" => Self::Words,
            "double" => Self::Double,
            "thick" => Self::Thick,
            "dotted" => Self::Dotted,
            "dottedHeavy" => Self::DottedHeavy,
            "dash" => Self::Dash,
            "dashedHeavy" => Self::DashedHeavy,
            "dashLong" => Self::DashLong,
            "dashLongHeavy" => Self::DashLongHeavy,
            "dotDash" => Self::DotDash,
            "dashDotHeavy" => Self::DashDotHeavy,
            "dotDotDash" => Self::DotDotDash,
            "dashDotDotHeavy" => Self::DashDotDotHeavy,
            "wave" => Self::Wave,
            "wavyHeavy" => Self::WavyHeavy,
            "wavyDouble" => Self::WavyDouble,
            other => Self::Unknown(other.to_string()),
        }
    }

    pub fn as_ooxml(&self) -> &str {
        match self {
            Self::None => "none",
            Self::Single => "single",
            Self::Words => "words",
            Self::Double => "double",
            Self::Thick => "thick",
            Self::Dotted => "dotted",
            Self::DottedHeavy => "dottedHeavy",
            Self::Dash => "dash",
            Self::DashedHeavy => "dashedHeavy",
            Self::DashLong => "dashLong",
            Self::DashLongHeavy => "dashLongHeavy",
            Self::DotDash => "dotDash",
            Self::DashDotHeavy => "dashDotHeavy",
            Self::DotDotDash => "dotDotDash",
            Self::DashDotDotHeavy => "dashDotDotHeavy",
            Self::Wave => "wave",
            Self::WavyHeavy => "wavyHeavy",
            Self::WavyDouble => "wavyDouble",
            Self::Unknown(value) => value,
        }
    }

    fn to_render(&self) -> TextUnderline {
        match self {
            Self::None => TextUnderline::None,
            Self::Single => TextUnderline::Single,
            Self::Words => TextUnderline::Words,
            Self::Double => TextUnderline::Double,
            Self::Thick => TextUnderline::Thick,
            Self::Dotted => TextUnderline::Dotted,
            Self::DottedHeavy => TextUnderline::DottedHeavy,
            Self::Dash => TextUnderline::Dash,
            Self::DashedHeavy => TextUnderline::DashedHeavy,
            Self::DashLong => TextUnderline::DashLong,
            Self::DashLongHeavy => TextUnderline::DashLongHeavy,
            Self::DotDash => TextUnderline::DotDash,
            Self::DashDotHeavy => TextUnderline::DashDotHeavy,
            Self::DotDotDash => TextUnderline::DotDotDash,
            Self::DashDotDotHeavy => TextUnderline::DashDotDotHeavy,
            Self::Wave => TextUnderline::Wave,
            Self::WavyHeavy => TextUnderline::WavyHeavy,
            Self::WavyDouble => TextUnderline::WavyDouble,
            // Unknown future values remain preserved in the DOCX model. A
            // single line is the least surprising visible fallback.
            Self::Unknown(_) => TextUnderline::Single,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnderlineFormat {
    pub style: UnderlineStyle,
    /// Packed `0xRRGGBBAA`; `None` is Word's automatic colour.
    pub color: Option<u32>,
}

/// Word's fixed highlight palette. It is distinct from arbitrary run shading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HighlightColor {
    Black,
    Blue,
    Cyan,
    Green,
    Magenta,
    Red,
    Yellow,
    White,
    DarkBlue,
    DarkCyan,
    DarkGreen,
    DarkMagenta,
    DarkRed,
    DarkYellow,
    DarkGray,
    LightGray,
    None,
    Unknown(String),
}

impl HighlightColor {
    fn from_ooxml(value: &str) -> Self {
        match value {
            "black" => Self::Black,
            "blue" => Self::Blue,
            "cyan" => Self::Cyan,
            "green" => Self::Green,
            "magenta" => Self::Magenta,
            "red" => Self::Red,
            "yellow" => Self::Yellow,
            "white" => Self::White,
            "darkBlue" => Self::DarkBlue,
            "darkCyan" => Self::DarkCyan,
            "darkGreen" => Self::DarkGreen,
            "darkMagenta" => Self::DarkMagenta,
            "darkRed" => Self::DarkRed,
            "darkYellow" => Self::DarkYellow,
            "darkGray" => Self::DarkGray,
            "lightGray" => Self::LightGray,
            "none" => Self::None,
            other => Self::Unknown(other.to_string()),
        }
    }

    pub fn as_ooxml(&self) -> &str {
        match self {
            Self::Black => "black",
            Self::Blue => "blue",
            Self::Cyan => "cyan",
            Self::Green => "green",
            Self::Magenta => "magenta",
            Self::Red => "red",
            Self::Yellow => "yellow",
            Self::White => "white",
            Self::DarkBlue => "darkBlue",
            Self::DarkCyan => "darkCyan",
            Self::DarkGreen => "darkGreen",
            Self::DarkMagenta => "darkMagenta",
            Self::DarkRed => "darkRed",
            Self::DarkYellow => "darkYellow",
            Self::DarkGray => "darkGray",
            Self::LightGray => "lightGray",
            Self::None => "none",
            Self::Unknown(value) => value,
        }
    }

    fn rgba(&self) -> Option<u32> {
        let rgb = match self {
            Self::Black => 0x000000,
            Self::Blue => 0x0000FF,
            Self::Cyan => 0x00FFFF,
            Self::Green => 0x00FF00,
            Self::Magenta => 0xFF00FF,
            Self::Red => 0xFF0000,
            Self::Yellow => 0xFFFF00,
            Self::White => 0xFFFFFF,
            Self::DarkBlue => 0x000080,
            Self::DarkCyan => 0x008080,
            Self::DarkGreen => 0x008000,
            Self::DarkMagenta => 0x800080,
            Self::DarkRed => 0x800000,
            Self::DarkYellow => 0x808000,
            Self::DarkGray => 0x808080,
            Self::LightGray => 0xC0C0C0,
            Self::None | Self::Unknown(_) => return None,
        };
        Some((rgb << 8) | 0xFF)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunVerticalAlign {
    Baseline,
    Superscript,
    Subscript,
}

impl RunVerticalAlign {
    fn from_ooxml(value: &str) -> Option<Self> {
        match value {
            "baseline" => Some(Self::Baseline),
            "superscript" => Some(Self::Superscript),
            "subscript" => Some(Self::Subscript),
            _ => None,
        }
    }

    pub fn as_ooxml(self) -> &'static str {
        match self {
            Self::Baseline => "baseline",
            Self::Superscript => "superscript",
            Self::Subscript => "subscript",
        }
    }
}

/// `w:shd` is not limited to solid fills. The pattern name is retained
/// verbatim so every schema value, and values introduced by a later Office
/// version, remain representable without coupling the codec to a paint API.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunShading {
    pub pattern: Option<String>,
    pub foreground: Option<u32>,
    pub fill: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunLanguage {
    pub primary: Option<String>,
    pub east_asia: Option<String>,
    pub bidi: Option<String>,
}

impl RunLanguage {
    fn over(&self, base: &Self) -> Self {
        Self {
            primary: self.primary.clone().or_else(|| base.primary.clone()),
            east_asia: self.east_asia.clone().or_else(|| base.east_asia.clone()),
            bidi: self.bidi.clone().or_else(|| base.bidi.clone()),
        }
    }
}

/// A run's direct formatting, as read from `w:rPr`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RunFormat {
    /// `None` means the run says nothing, so an inherited value applies.
    /// `Some(false)` is an explicit "not bold", which *overrides* inheritance.
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    /// Points.
    pub size: Option<f32>,
    pub font: Option<String>,
    /// Packed `0xRRGGBBAA`.
    pub color: Option<u32>,
    /// `None` means inherit; `Some(UnderlineStyle::None)` explicitly removes
    /// an inherited underline.
    pub underline: Option<UnderlineFormat>,
    pub strike: Option<bool>,
    pub double_strike: Option<bool>,
    /// `Baseline` is meaningful: it explicitly cancels inherited super/subscript.
    pub vertical_align: Option<RunVerticalAlign>,
    pub highlight: Option<HighlightColor>,
    pub shading: Option<RunShading>,
    pub small_caps: Option<bool>,
    pub caps: Option<bool>,
    /// Character tracking in points (`w:spacing` is twentieths of a point).
    pub letter_spacing: Option<f32>,
    /// Horizontal character scale, where 100 is unchanged.
    pub width_percent: Option<f32>,
    /// Kerning threshold in points (`w:kern` is half-points).
    pub kerning: Option<f32>,
    /// Baseline raise/lower in points (`w:position` is signed half-points).
    pub position: Option<f32>,
    pub rtl: Option<bool>,
    pub language: Option<RunLanguage>,
    /// The target of a hyperlink this run is part of.
    ///
    /// Not read from `w:rPr`: Word carries a link on the enclosing
    /// `w:hyperlink`, not on the run, but part of the run model because the
    /// formats that *do* spell a link inline, Markdown among them, have nowhere
    /// else to put it.
    pub link: Option<String>,
}

impl RunFormat {
    /// Layer `self` over `base`: anything `self` specifies wins, anything it
    /// leaves unset is inherited.
    pub fn over(&self, base: &RunFormat) -> RunFormat {
        RunFormat {
            bold: self.bold.or(base.bold),
            italic: self.italic.or(base.italic),
            size: self.size.or(base.size),
            font: self.font.clone().or_else(|| base.font.clone()),
            color: self.color.or(base.color),
            underline: self.underline.clone().or_else(|| base.underline.clone()),
            strike: self.strike.or(base.strike),
            double_strike: self.double_strike.or(base.double_strike),
            vertical_align: self.vertical_align.or(base.vertical_align),
            highlight: self.highlight.clone().or_else(|| base.highlight.clone()),
            shading: self.shading.clone().or_else(|| base.shading.clone()),
            small_caps: self.small_caps.or(base.small_caps),
            caps: self.caps.or(base.caps),
            letter_spacing: self.letter_spacing.or(base.letter_spacing),
            width_percent: self.width_percent.or(base.width_percent),
            kerning: self.kerning.or(base.kerning),
            position: self.position.or(base.position),
            rtl: self.rtl.or(base.rtl),
            language: match (&self.language, &base.language) {
                (Some(own), Some(parent)) => Some(own.over(parent)),
                (Some(own), None) => Some(own.clone()),
                (None, Some(parent)) => Some(parent.clone()),
                (None, None) => None,
            },
            link: self.link.clone().or_else(|| base.link.clone()),
        }
    }

    pub fn is_bold(&self) -> bool {
        self.bold.unwrap_or(false)
    }

    pub fn is_italic(&self) -> bool {
        self.italic.unwrap_or(false)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct FormattedRun {
    pub text: String,
    pub format: RunFormat,
}

/// A paragraph's direct formatting, as read from `w:pPr`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParagraphFormat {
    pub align: Option<TextAlign>,
    /// Points. `None` means unset, so an inherited value applies.
    pub left_indent: Option<f32>,
    pub right_indent: Option<f32>,
    /// Signed first-line offset from `left_indent`, in points.
    pub first_line_indent: Option<f32>,
    /// Points pulled back from `left_indent` for a hanging first line.
    pub hanging_indent: Option<f32>,
    pub space_before: Option<f32>,
    pub space_after: Option<f32>,
    /// Multiplier when `w:spacing/@w:lineRule` is `auto`.
    pub line_multiple: Option<f32>,
    /// Exact line height in points, for `atLeast`/`exact`.
    pub line_exact: Option<f32>,
    /// The named style this paragraph references, e.g. `Heading1`. Kept for
    /// diagnostics and for style resolution once styles.xml is parsed.
    pub style_id: Option<String>,
    /// The unresolved `w:numPr` reference. Its fields merge independently
    /// because a style may supply `numId` while direct formatting supplies
    /// only `ilvl`.
    pub numbering: Option<NumberingProperties>,
    /// Filled by [`super::docx_numbering::resolve_numbering`] in body order.
    pub resolved_numbering: Option<ResolvedNumbering>,
}

impl ParagraphFormat {
    /// Layer `self` over `base`, as [`RunFormat::over`].
    pub fn over(&self, base: &ParagraphFormat) -> ParagraphFormat {
        ParagraphFormat {
            align: self.align.or(base.align),
            left_indent: self.left_indent.or(base.left_indent),
            right_indent: self.right_indent.or(base.right_indent),
            first_line_indent: self.first_line_indent.or(base.first_line_indent),
            hanging_indent: self.hanging_indent.or(base.hanging_indent),
            space_before: self.space_before.or(base.space_before),
            space_after: self.space_after.or(base.space_after),
            line_multiple: self.line_multiple.or(base.line_multiple),
            line_exact: self.line_exact.or(base.line_exact),
            // A style reference is not inherited: it is what caused the lookup.
            style_id: self.style_id.clone(),
            numbering: match (&self.numbering, &base.numbering) {
                (Some(own), Some(parent)) => Some(own.over(parent)),
                (Some(own), None) => Some(own.clone()),
                (None, Some(parent)) => Some(parent.clone()),
                (None, None) => None,
            },
            resolved_numbering: self.resolved_numbering.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct FormattedParagraph {
    pub runs: Vec<FormattedRun>,
    pub format: ParagraphFormat,
}

impl FormattedParagraph {
    pub fn text(&self) -> String {
        self.runs.iter().map(|r| r.text.as_str()).collect()
    }
}

/// How a run that names only a theme font spells it in [`RunFormat::font`]:
/// `theme:minorHAnsi`. The theme lives in another part of the package, so the
/// reader that has it resolves the slot to a family.
pub const THEME_FONT_PREFIX: &str = "theme:";

fn half_points_to_points(value: f32) -> f32 {
    value / 2.0
}

fn twips_to_points(value: f32) -> f32 {
    value / 20.0
}

/// Parse `word/document.xml` into paragraphs carrying their direct formatting.
///
/// Only *direct* formatting is read: properties written on the run or
/// paragraph itself. Inheritance from `styles.xml` (a `w:pStyle` pointing at
/// "Heading 1", document defaults, theme fonts) is **not** resolved yet, so a
/// document that relies on named styles renders with default appearance rather
/// than wrong appearance. `style_id` is captured so that resolution can be
/// added without re-parsing.
pub fn parse_formatted(document_xml: &[u8]) -> Result<Vec<FormattedParagraph>> {
    let mut reader = Reader::from_reader(document_xml);
    reader.config_mut().trim_text(false);

    let mut paragraphs: Vec<FormattedParagraph> = Vec::new();
    let mut buffer = Vec::new();

    let mut current: Option<FormattedParagraph> = None;
    let mut run_format = RunFormat::default();
    let mut run_text = String::new();
    let mut in_run_properties = false;
    let mut in_paragraph_properties = false;
    let mut in_text = false;
    let mut skipping = 0usize;

    loop {
        let event = reader.read_event_into(&mut buffer);
        match event {
            Ok(ref event @ (Event::Start(ref element) | Event::Empty(ref element))) => {
                // A self-closing element has no matching End, so container
                // elements must not leave state switched on.
                let self_closing = matches!(event, Event::Empty(_));
                let name = local_name(element.name().as_ref()).to_vec();
                match name.as_slice() {
                    // `<w:p/>` is a valid empty paragraph and still occupies a line.
                    b"p" if self_closing => paragraphs.push(FormattedParagraph::default()),
                    b"p" => current = Some(FormattedParagraph::default()),
                    b"pPr" if !self_closing => in_paragraph_properties = true,
                    b"rPr" if !self_closing && !in_paragraph_properties => in_run_properties = true,
                    b"r" if !self_closing => {
                        run_format = RunFormat::default();
                        run_text.clear();
                    }
                    b"t" if skipping == 0 && !self_closing => in_text = true,
                    b"instrText" | b"delText" => skipping += 1,
                    b"br" | b"cr" if skipping == 0 => run_text.push('\n'),
                    b"tab" if skipping == 0 && !in_paragraph_properties => run_text.push('\t'),

                    // ---- run properties ----
                    _ if in_run_properties => {
                        apply_run_property(&mut run_format, &name, element);
                    }

                    // ---- paragraph properties ----
                    b"pStyle" if in_paragraph_properties => {
                        if let Some(paragraph) = current.as_mut() {
                            paragraph.format.style_id = attribute_string(element, b"val");
                        }
                    }
                    b"jc" if in_paragraph_properties => {
                        if let Some(paragraph) = current.as_mut() {
                            paragraph.format.align =
                                attribute_string(element, b"val").and_then(|v| match v.as_str() {
                                    "center" => Some(TextAlign::Center),
                                    "right" | "end" => Some(TextAlign::End),
                                    "both" | "distribute" => Some(TextAlign::Justified),
                                    "left" | "start" => Some(TextAlign::Start),
                                    _ => None,
                                });
                        }
                    }
                    b"ind" if in_paragraph_properties => {
                        if let Some(paragraph) = current.as_mut() {
                            if let Some(v) = attribute_f32(element, b"left")
                                .or_else(|| attribute_f32(element, b"start"))
                            {
                                paragraph.format.left_indent = Some(twips_to_points(v));
                            }
                            if let Some(v) = attribute_f32(element, b"right")
                                .or_else(|| attribute_f32(element, b"end"))
                            {
                                paragraph.format.right_indent = Some(twips_to_points(v));
                            }
                            if let Some(v) = attribute_f32(element, b"firstLine") {
                                paragraph.format.first_line_indent = Some(twips_to_points(v));
                            }
                            if let Some(v) = attribute_f32(element, b"hanging") {
                                paragraph.format.hanging_indent = Some(twips_to_points(v));
                            }
                        }
                    }
                    b"ilvl" if in_paragraph_properties => {
                        if let Some(paragraph) = current.as_mut() {
                            let numbering = paragraph.format.numbering.get_or_insert_default();
                            numbering.level = attribute_string(element, b"val")
                                .and_then(|value| value.parse::<u8>().ok());
                        }
                    }
                    b"numId" if in_paragraph_properties => {
                        if let Some(paragraph) = current.as_mut() {
                            let numbering = paragraph.format.numbering.get_or_insert_default();
                            numbering.num_id = attribute_string(element, b"val")
                                .and_then(|value| value.parse::<i64>().ok());
                        }
                    }
                    b"spacing" if in_paragraph_properties => {
                        if let Some(paragraph) = current.as_mut() {
                            if let Some(v) = attribute_f32(element, b"before") {
                                paragraph.format.space_before = Some(twips_to_points(v));
                            }
                            if let Some(v) = attribute_f32(element, b"after") {
                                paragraph.format.space_after = Some(twips_to_points(v));
                            }
                            if let Some(line) = attribute_f32(element, b"line") {
                                let rule = attribute_string(element, b"lineRule")
                                    .unwrap_or_else(|| "auto".to_string());
                                if rule == "auto" {
                                    // 240ths of a line.
                                    paragraph.format.line_multiple = Some(line / 240.0);
                                } else {
                                    paragraph.format.line_exact = Some(twips_to_points(line));
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::End(element)) => match local_name(element.name().as_ref()) {
                b"p" => {
                    if let Some(paragraph) = current.take() {
                        paragraphs.push(paragraph);
                    }
                }
                b"pPr" => in_paragraph_properties = false,
                b"rPr" => in_run_properties = false,
                b"r" => {
                    if !run_text.is_empty() {
                        if let Some(paragraph) = current.as_mut() {
                            paragraph.runs.push(FormattedRun {
                                text: std::mem::take(&mut run_text),
                                format: run_format.clone(),
                            });
                        }
                    }
                    run_text.clear();
                }
                b"t" => in_text = false,
                b"instrText" | b"delText" => skipping = skipping.saturating_sub(1),
                _ => {}
            },
            Ok(Event::Text(content)) if in_text && skipping == 0 => {
                let decoded = content
                    .decode()
                    .map_err(|e| CoreError::Decode(format!("bad text in document.xml: {e}")))?;
                run_text.push_str(&decoded);
            }
            Ok(Event::GeneralRef(entity)) if in_text && skipping == 0 => {
                if let Ok(Some(ch)) = entity.resolve_char_ref() {
                    run_text.push(ch);
                } else if let Ok(name) = std::str::from_utf8(entity.as_ref()) {
                    if let Some(resolved) = quick_xml::escape::resolve_predefined_entity(name) {
                        run_text.push_str(resolved);
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(CoreError::Decode(format!(
                    "malformed document.xml at byte {}: {e}",
                    reader.buffer_position()
                )))
            }
            _ => {}
        }
        buffer.clear();
    }

    Ok(paragraphs)
}

/// Apply named-style and document-default inheritance to parsed paragraphs.
///
/// Direct formatting already on a paragraph or run wins; anything it leaves
/// unset comes from the style chain. Call this between [`parse_formatted`] and
/// [`to_render_paragraphs`], without it, a document that uses Heading styles
/// renders as flat body text.
pub fn resolve_styles(
    paragraphs: &mut [FormattedParagraph],
    table: &super::docx_styles::StyleTable,
) {
    for paragraph in paragraphs {
        let (inherited_run, inherited_paragraph) =
            table.resolve(paragraph.format.style_id.as_deref());
        paragraph.format = paragraph.format.over(&inherited_paragraph);
        for run in &mut paragraph.runs {
            run.format = run.format.over(&inherited_run);
        }
    }
}

/// Convert parsed DOCX paragraphs into renderable ones.
///
/// `base` supplies whatever the document does not specify: the app's default
/// font and size. Direct formatting overrides it per run.
pub fn to_render_paragraphs(paragraphs: &[FormattedParagraph], base: &TextStyle) -> Vec<Paragraph> {
    paragraphs
        .iter()
        .map(|paragraph| {
            let spans: Vec<StyledSpan> = paragraph
                .runs
                .iter()
                .map(|run| {
                    let mut style = base.clone();
                    apply_run_format_to_text_style(&run.format, &mut style, base);
                    StyledSpan::new(run.text.clone(), style)
                })
                .collect();

            let format = &paragraph.format;
            let line_spacing = match (format.line_exact, format.line_multiple) {
                (Some(exact), _) => LineSpacing::AtLeast(exact),
                (None, Some(multiple)) => LineSpacing::Multiple(multiple),
                _ => LineSpacing::Single,
            };

            // An empty paragraph still occupies a line, so give it one empty
            // span rather than no spans at all.
            let spans = if spans.is_empty() {
                vec![StyledSpan::new(String::new(), base.clone())]
            } else {
                spans
            };

            Paragraph {
                spans,
                default_style: base.clone(),
                style: ParagraphStyle {
                    align: format.align.unwrap_or_default(),
                    left_indent: format.left_indent.unwrap_or(0.0),
                    right_indent: format.right_indent.unwrap_or(0.0),
                    first_line_indent: format.first_line_indent.unwrap_or(0.0)
                        - format.hanging_indent.unwrap_or(0.0),
                    space_before: format.space_before.unwrap_or(0.0),
                    space_after: format.space_after.unwrap_or(0.0),
                    line_spacing,
                    wrap: WrapMode::Word,
                },
                marker: format.resolved_numbering.as_ref().map(|numbering| {
                    let mut style = base.clone();
                    apply_run_format_to_text_style(&numbering.format, &mut style, base);
                    let symbol_font = numbering.format.font.as_deref().and_then(SymbolFont::named);
                    let text = unicode_bullets(&numbering.display_text(), symbol_font);
                    // Its Unicode look-alike is in an ordinary face, not in
                    // Symbol or Wingdings, which no device here has anyway.
                    if symbol_font.is_some() {
                        style.family = base.family.clone();
                    }
                    crate::render::ParagraphMarker {
                        text,
                        style,
                        hanging_indent: format.hanging_indent.unwrap_or(18.0),
                    }
                }),
            }
        })
        .collect()
}

/// The two symbol fonts Word draws its bullets in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymbolFont {
    Symbol,
    Wingdings,
}

impl SymbolFont {
    pub fn named(name: &str) -> Option<Self> {
        let name = name.trim().to_ascii_lowercase();
        if name == "symbol" {
            Some(Self::Symbol)
        } else if name.starts_with("wingdings") {
            Some(Self::Wingdings)
        } else {
            None
        }
    }
}

/// A list marker with Word's symbol-font bullets given the Unicode characters
/// they look like.
///
/// Word writes a bullet as a code in Symbol or Wingdings, usually mapped into
/// the Private Use Area (U+F000 plus the font's own code), sometimes as the
/// bare code. No face OnePDF has draws either, and the PDF showed an empty box
/// for the most common bullet in Word, Symbol's U+F0B7. These are the bullets
/// Word's own bullet library offers.
pub fn unicode_bullets(text: &str, font: Option<SymbolFont>) -> String {
    text.chars()
        .map(|c| {
            let code = match c as u32 {
                private @ 0xF020..=0xF0FF => Some((private - 0xF000) as u8),
                bare @ 0x20..=0xFF if font.is_some() => Some(bare as u8),
                _ => None,
            };
            let Some(code) = code else { return c };
            let symbol = match (font, code) {
                // Symbol's bullet; also what a private-use B7 is with no font named.
                (Some(SymbolFont::Symbol) | None, 0xB7) => '\u{2022}',
                (Some(SymbolFont::Symbol), 0x2D) => '\u{2212}',
                (Some(SymbolFont::Wingdings) | None, 0xA7) => '\u{25AA}',
                (Some(SymbolFont::Wingdings), 0x6C) => '\u{25CF}',
                (Some(SymbolFont::Wingdings), 0x6E) => '\u{25A0}',
                (Some(SymbolFont::Wingdings), 0x71) => '\u{2751}',
                (Some(SymbolFont::Wingdings), 0x75) => '\u{25C6}',
                (Some(SymbolFont::Wingdings) | None, 0x76) => '\u{2756}',
                (Some(SymbolFont::Wingdings) | None, 0xD8) => '\u{27A2}',
                (Some(SymbolFont::Wingdings) | None, 0xFC) => '\u{2714}',
                // Any other private-use code would draw as an empty box: a
                // plain bullet says "list item", which is what it was.
                _ if (c as u32) >= 0xF000 => '\u{2022}',
                _ => c,
            };
            symbol
        })
        .collect()
}

fn apply_run_format_to_text_style(format: &RunFormat, style: &mut TextStyle, base: &TextStyle) {
    if format.is_bold() {
        style.weight = 700;
    }
    style.italic = format.is_italic();
    if let Some(size) = format.size {
        style.size = size;
        // Keep the default's ratio of line height to size, so a larger run
        // still gets proportionate leading.
        style.line_height = size * (base.line_height / base.size);
    }
    if let Some(font) = &format.font {
        style.family = FontFamily::Named(font.clone());
    }
    if format.color.is_some() {
        style.color = format.color;
    }
    style.link = format.link.clone();
    if let Some(underline) = &format.underline {
        style.underline = underline.style.to_render();
        style.underline_color = underline.color;
    }
    style.strike = if format.double_strike.unwrap_or(false) {
        TextStrike::Double
    } else if format.strike.unwrap_or(false) {
        TextStrike::Single
    } else {
        TextStrike::None
    };
    style.background = format
        .highlight
        .as_ref()
        .and_then(HighlightColor::rgba)
        .or_else(|| {
            format.shading.as_ref().and_then(|shading| {
                // `clear` paints the background (`fill`), while `solid` paints
                // the foreground. Other patterns use the dominant colour as a
                // visible fallback while retaining their exact name in model.
                match shading.pattern.as_deref() {
                    Some("solid") => shading.foreground.or(shading.fill),
                    Some("nil") => None,
                    _ => shading.fill.or(shading.foreground),
                }
            })
        });
    style.text_case = if format.caps.unwrap_or(false) {
        TextCase::AllCaps
    } else if format.small_caps.unwrap_or(false) {
        TextCase::SmallCaps
    } else {
        TextCase::Normal
    };
    style.letter_spacing = format.letter_spacing.unwrap_or(0.0);
    style.horizontal_scale = format
        .width_percent
        .map(|percent| (percent / 100.0).clamp(0.01, 6.0))
        .unwrap_or(1.0);
    style.kerning_threshold = format.kerning;
    style.direction_rtl = format.rtl;
    style.language = format.language.as_ref().and_then(|language| {
        if format.rtl.unwrap_or(false) {
            language.bidi.clone().or_else(|| language.primary.clone())
        } else {
            language
                .primary
                .clone()
                .or_else(|| language.east_asia.clone())
        }
    });

    let unscaled_size = style.size;
    match format.vertical_align {
        Some(RunVerticalAlign::Superscript) => {
            style.vertical_position = VerticalPosition::Superscript;
            style.size *= 0.65;
            style.baseline_shift += unscaled_size * 0.35;
        }
        Some(RunVerticalAlign::Subscript) => {
            style.vertical_position = VerticalPosition::Subscript;
            style.size *= 0.65;
            style.baseline_shift -= unscaled_size * 0.15;
        }
        Some(RunVerticalAlign::Baseline) | None => {}
    }
    style.baseline_shift += format.position.unwrap_or(0.0);
}

/// A toggle property like `<w:b/>` is on unless it says `w:val="0"` or
/// `"false"`: the absence of a value means true, which is easy to get backwards.
fn toggle_is_on(element: &quick_xml::events::BytesStart<'_>) -> bool {
    match attribute_string(element, b"val") {
        Some(value) => !matches!(value.as_str(), "0" | "false" | "off"),
        None => true,
    }
}

/// Apply one child of `w:rPr`. Styles and direct formatting deliberately call
/// the same function: having two nearly identical switch statements is how a
/// property works directly but disappears when supplied by a named style.
pub(super) fn apply_run_property(
    run: &mut RunFormat,
    name: &[u8],
    element: &quick_xml::events::BytesStart<'_>,
) {
    match name {
        b"b" => run.bold = Some(toggle_is_on(element)),
        b"i" => run.italic = Some(toggle_is_on(element)),
        b"sz" => {
            if let Some(value) = attribute_f32(element, b"val") {
                run.size = Some(half_points_to_points(value));
            }
        }
        b"color" => {
            if let Some(value) = attribute_string(element, b"val") {
                run.color = parse_hex_color(&value);
            }
        }
        b"rFonts" => {
            // A named face wins; failing that, the theme's (`minorHAnsi`,
            // `majorHAnsi`…), kept as `theme:<slot>` for whoever holds the
            // theme to resolve. Most documents Word writes name only the theme.
            run.font = attribute_string(element, b"ascii")
                .or_else(|| attribute_string(element, b"hAnsi"))
                .or_else(|| {
                    attribute_string(element, b"asciiTheme")
                        .or_else(|| attribute_string(element, b"hAnsiTheme"))
                        .map(|slot| format!("{THEME_FONT_PREFIX}{slot}"))
                })
                .or_else(|| run.font.take());
        }
        b"u" => {
            let style = attribute_string(element, b"val")
                .map(|value| UnderlineStyle::from_ooxml(&value))
                .unwrap_or(UnderlineStyle::Single);
            let color = attribute_string(element, b"color")
                .as_deref()
                .and_then(parse_hex_color);
            run.underline = Some(UnderlineFormat { style, color });
        }
        b"strike" => run.strike = Some(toggle_is_on(element)),
        b"dstrike" => run.double_strike = Some(toggle_is_on(element)),
        b"vertAlign" => {
            run.vertical_align = attribute_string(element, b"val")
                .as_deref()
                .and_then(RunVerticalAlign::from_ooxml);
        }
        b"highlight" => {
            run.highlight =
                attribute_string(element, b"val").map(|value| HighlightColor::from_ooxml(&value));
        }
        b"shd" => {
            run.shading = Some(RunShading {
                pattern: attribute_string(element, b"val"),
                foreground: attribute_string(element, b"color")
                    .as_deref()
                    .and_then(parse_hex_color),
                fill: attribute_string(element, b"fill")
                    .as_deref()
                    .and_then(parse_hex_color),
            });
        }
        b"smallCaps" => run.small_caps = Some(toggle_is_on(element)),
        b"caps" => run.caps = Some(toggle_is_on(element)),
        b"spacing" => {
            if let Some(value) = attribute_f32(element, b"val") {
                run.letter_spacing = Some(twips_to_points(value));
            }
        }
        b"w" => {
            if let Some(value) = attribute_f32(element, b"val") {
                run.width_percent = Some(value);
            }
        }
        b"kern" => {
            if let Some(value) = attribute_f32(element, b"val") {
                run.kerning = Some(half_points_to_points(value));
            }
        }
        b"position" => {
            if let Some(value) = attribute_f32(element, b"val") {
                run.position = Some(half_points_to_points(value));
            }
        }
        b"rtl" => run.rtl = Some(toggle_is_on(element)),
        b"lang" => {
            run.language = Some(RunLanguage {
                primary: attribute_string(element, b"val"),
                east_asia: attribute_string(element, b"eastAsia"),
                bidi: attribute_string(element, b"bidi"),
            });
        }
        _ => {}
    }
}

pub(super) fn attribute_string(element: &quick_xml::events::BytesStart<'_>, name: &[u8]) -> Option<String> {
    element.attributes().flatten().find_map(|attribute| {
        (local_name(attribute.key.as_ref()) == name)
            .then(|| String::from_utf8_lossy(&attribute.value).into_owned())
    })
}

pub(super) fn attribute_f32(element: &quick_xml::events::BytesStart<'_>, name: &[u8]) -> Option<f32> {
    attribute_string(element, name).and_then(|v| v.parse().ok())
}

/// `RRGGBB` hex to packed `0xRRGGBBAA`. `auto` means "let the renderer decide".
pub(super) fn parse_hex_color(value: &str) -> Option<u32> {
    if value.eq_ignore_ascii_case("auto") || value.len() != 6 {
        return None;
    }
    u32::from_str_radix(value, 16)
        .ok()
        .map(|rgb| (rgb << 8) | 0xFF)
}

pub(super) fn local_name(qualified: &[u8]) -> &[u8] {
    match qualified.iter().position(|b| *b == b':') {
        Some(i) => &qualified[i + 1..],
        None => qualified,
    }
}
