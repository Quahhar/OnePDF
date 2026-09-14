//! Positioned text extraction.
//!
//! # Why this is not OCR
//!
//! A born-digital PDF already knows where every glyph sits, to the point. That
//! information is in the content stream, and reading it is fast, exact and
//! lossless. Running OCR over such a page would be slow, approximate, and would
//! *replace correct text with a guess*. OCR belongs to scanned pages only, and
//! [`PageText::needs_ocr`] is the routing decision that keeps the two apart.
//!
//! # The text matrix
//!
//! Text is placed by two matrices multiplied together: the text matrix `Tm`,
//! which advances glyph by glyph, and the current transformation matrix `CTM`,
//! which the page may have scaled or rotated. A glyph's position is
//!
//! ```text
//! [ Tfs*Th   0      0 ]
//! [ 0        Tfs    0 ]  ×  Tm  ×  CTM
//! [ 0        Ts     1 ]
//! ```
//!
//! and after drawing, `Tm` is pre-multiplied by a translation of the glyph's
//! advance. Getting the multiplication order backwards produces text that is
//! *almost* right — correct on an unscaled page, mirrored or misplaced on any
//! other — which is why it is spelled out here.
//!
//! # Invisible text is the point, not a bug
//!
//! Render mode 3 draws nothing. Scanned documents that have already been
//! OCR'd store their text exactly that way: an invisible layer positioned over
//! the page image. Skipping it would throw away the searchable text in every
//! scanned PDF that has any, so it is extracted like any other.
//!
//! # Forms are walked, not skipped
//!
//! A `Do` on a Form XObject runs another content stream with its own resources
//! and its own `/Matrix`. Plenty of producers wrap an entire page in one, so
//! treating a Form as opaque would report a perfectly ordinary page as empty —
//! and, worse, miss the image inside it and never route the page to OCR. The
//! interpreter therefore recurses, and what it finds inside is positioned in
//! page space like anything else.
//!
//! Nested text is **read-only**: see [`TextItem::source`].

use std::collections::{HashMap, HashSet};

use super::content::{parse_content, Operation};
use super::document::PdfDocument;
use super::font::{page_fonts, Font};
use super::object::{Dictionary, Object, ObjectId};
use super::page::{page_content, Page};

/// How deep a chain of Form XObjects is followed.
///
/// Forms nest for real reasons — a page draws a header form that draws a logo
/// form — but nothing legitimate goes far. The cap bounds the work a hostile
/// file can demand even where the cycle guard alone would not close the path.
const MAX_FORM_DEPTH: usize = 32;

/// Which stream an operation index addresses, when it can be addressed at all.
#[derive(Debug, Clone, Copy, PartialEq)]
enum SourceStream {
    /// The page's own content stream.
    Page,
    /// A Form XObject drawn exactly once in the document, so rewriting its
    /// stream changes nothing else.
    Form(ObjectId),
    /// A form drawn in more than one place, one written inline with no object
    /// of its own, or one reached past the depth cap. Its bytes are shared or
    /// unaddressable either way, so nothing inside may be rewritten.
    Shared,
}

impl SourceStream {
    fn addressable(self) -> bool {
        !matches!(self, SourceStream::Shared)
    }

    fn id(self) -> Option<ObjectId> {
        match self {
            SourceStream::Form(id) => Some(id),
            _ => None,
        }
    }
}

/// How many times each Form XObject is drawn in the whole document.
///
/// The reason nested text is read-only is that one form can be drawn on several
/// pages, so editing what is inside it would change every other use. That
/// reason does not apply to a form drawn exactly once — and plenty of producers
/// wrap an entire page in a single form, which would otherwise make the whole
/// file uneditable. Counting is what tells the two apart.
///
/// Counted across every page, because "used once on this page" is not the same
/// as "used once in the document", and the difference is another page silently
/// changing.
pub fn form_use_counts(document: &PdfDocument) -> HashMap<ObjectId, usize> {
    let mut counts = HashMap::new();
    for page in super::page::pages(document) {
        let content = page_content(document, &page);
        let mut active = HashSet::new();
        count_form_uses(
            document,
            &page.resources,
            &parse_content(&content),
            &mut active,
            0,
            &mut counts,
        );
    }
    counts
}

fn count_form_uses(
    document: &PdfDocument,
    resources: &Dictionary,
    operations: &[Operation],
    active: &mut HashSet<ObjectId>,
    depth: usize,
    counts: &mut HashMap<ObjectId, usize>,
) {
    if depth >= MAX_FORM_DEPTH {
        return;
    }
    for operation in operations {
        if operation.operator != "Do" {
            continue;
        }
        let Some(name) = operation.name(0) else {
            continue;
        };
        let Some(entry) = document
            .resolve_in(resources, "XObject")
            .and_then(Object::as_dict)
            .and_then(|xobjects| xobjects.get(name))
        else {
            continue;
        };
        if xobject_subtype(document, entry) != Some("Form") {
            continue;
        }
        // A form reached through a reference is the only kind that can be
        // shared; one written inline belongs to its single caller. Without an
        // id there is nothing to count and nothing to collide with.
        let Some(id) = entry.as_reference() else {
            continue;
        };
        *counts.entry(id).or_insert(0) += 1;

        // Descend to count what *it* draws, guarding the active path so a
        // cyclic form cannot spin here. The guard stops the walk, not the
        // count: the `Do` above has already been counted, so a form the cycle
        // re-enters is correctly seen as drawn more than once. A form that
        // merely sits *on* a cycle without being re-entered still counts one,
        // which is right — it is drawn from one place.
        if !active.insert(id) {
            continue;
        }
        if let Some(data) = document.stream_data(entry) {
            if let Some(dict) = document.resolve(entry).as_dict() {
                let nested = document
                    .resolve_in(dict, "Resources")
                    .and_then(Object::as_dict)
                    .unwrap_or(resources);
                count_form_uses(
                    document,
                    nested,
                    &parse_content(&data),
                    active,
                    depth + 1,
                    counts,
                );
            }
        }
        active.remove(&id);
    }
}

/// A 2D affine transform, laid out as PDF writes it: `[a b c d e f]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Matrix {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub e: f64,
    pub f: f64,
}

impl Matrix {
    pub const IDENTITY: Matrix = Matrix {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: 0.0,
        f: 0.0,
    };

    pub fn translate(x: f64, y: f64) -> Matrix {
        Matrix {
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: 1.0,
            e: x,
            f: y,
        }
    }

    /// `self × other`, in PDF's row-vector convention: applying the result is
    /// applying `self` first, then `other`.
    pub fn then(self, other: Matrix) -> Matrix {
        Matrix {
            a: self.a * other.a + self.b * other.c,
            b: self.a * other.b + self.b * other.d,
            c: self.c * other.a + self.d * other.c,
            d: self.c * other.b + self.d * other.d,
            e: self.e * other.a + self.f * other.c + other.e,
            f: self.e * other.b + self.f * other.d + other.f,
        }
    }

    pub fn apply(self, x: f64, y: f64) -> (f64, f64) {
        (
            self.a * x + self.c * y + self.e,
            self.b * x + self.d * y + self.f,
        )
    }

    /// The scale this matrix applies to a vertical unit — the effective font
    /// size once the page transform is taken into account.
    pub fn vertical_scale(self) -> f64 {
        (self.c * self.c + self.d * self.d).sqrt()
    }

    /// The uniform scale this matrix applies to a length.
    ///
    /// A line width is one number but the CTM can scale x and y differently,
    /// so there is no exactly right answer. PDF viewers use the square root of
    /// the determinant — the scale that preserves area — which is exact for a
    /// uniform matrix and the usual compromise otherwise.
    pub fn scale(self) -> f64 {
        (self.a * self.d - self.b * self.c).abs().sqrt()
    }
}

/// One run of text, positioned on the page.
#[derive(Debug, Clone, PartialEq)]
pub struct TextItem {
    pub text: String,
    /// Baseline start, in PDF user space: origin bottom left, y upward.
    pub x: f64,
    pub y: f64,
    /// Advance width of the run, in the same space.
    pub width: f64,
    /// The complete baseline advance. `width` remains the horizontal component
    /// used by reading-order reconstruction; these two components retain the
    /// geometry of rotated or skewed text for the editable canvas.
    pub advance_x: f64,
    pub advance_y: f64,
    /// Advance in text space before `Tm`/CTM, plus the scale a `TJ` numeric
    /// adjustment uses. The canvas writer needs both to hide a relocated run
    /// while preserving the placement of every run that follows it.
    pub text_advance: f64,
    pub adjustment_scale: f64,
    pub font_size: f64,
    pub horizontal_scale: f64,
    pub character_spacing: f64,
    pub word_spacing: f64,
    /// Font size after the page and text transforms.
    pub size: f64,
    /// The resource name of the font, e.g. `F1`.
    pub font: String,
    /// Render mode 3 or 7: drawn invisibly, which is how an OCR layer over a
    /// scanned page is stored.
    pub invisible: bool,
    /// How far the glyphs lean, as the tangent of the slant.
    ///
    /// Not every italic in a PDF is an italic font. A producer with no italic
    /// face — LibreOffice among them — draws upright glyphs through a sheared
    /// text matrix instead, and a rewrite that reads only the font would set
    /// that sentence upright. Zero for ordinary text.
    pub skew: f64,
    /// The colour the run is filled with, as RGB from 0 to 1 — read in the
    /// stream that drew it, so text inside a Form XObject has one too.
    ///
    /// `None` when it was set in a space whose numbers are not a colour by
    /// themselves, such as a spot colour, which a rewrite must not mistake for
    /// black or white.
    pub fill: Option<[f64; 3]>,
    /// Which content-stream string drew this run: the index of the operation,
    /// and which of that operation's string operands it was. Editing rewrites
    /// exactly those bytes and nothing else.
    ///
    /// `None` means the run cannot be addressed at all — see [`Self::source_stream`].
    pub source: Option<(usize, usize)>,
    /// Which stream `source` indexes into.
    ///
    /// `None` is the page's own content stream. `Some(id)` is a Form XObject
    /// **drawn exactly once in the document**, whose stream can be rewritten
    /// without touching anything else — patching a form drawn in several places
    /// would change every other use, which is why the count decides this and
    /// not the fact of being nested.
    pub source_stream: Option<ObjectId>,
}

impl TextItem {
    pub fn end_x(&self) -> f64 {
        self.x + self.width
    }
}

/// Everything readable on one page.
#[derive(Debug, Clone, Default)]
pub struct PageText {
    pub items: Vec<TextItem>,
    /// The page draws at least one image, so it may be a scan.
    pub has_images: bool,
}

impl PageText {
    /// Whether this page has a usable text layer.
    ///
    /// "Usable" deliberately means *some* real characters, not merely some text
    /// operators: a scanned page often carries a stray label or page number
    /// while the body is pixels, and a producer can emit `Tj` with nothing
    /// mapping to a character at all.
    pub fn has_text_layer(&self) -> bool {
        self.items
            .iter()
            .any(|item| item.text.chars().any(|c| !c.is_whitespace()))
    }

    /// Whether this page must be read by OCR instead.
    ///
    /// This is the decision the whole PDF pipeline hinges on. Getting it wrong
    /// in one direction costs speed and accuracy on documents that were already
    /// perfect; in the other it silently reports a scanned page as empty.
    pub fn needs_ocr(&self) -> bool {
        !self.has_text_layer() && self.has_images
    }

    /// The page's text in reading order, one line per line of the page.
    pub fn to_text(&self) -> String {
        self.layout()
            .into_iter()
            .map(|line| line.text)
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The same lines, with the map back to the runs that drew them.
    ///
    /// A page with nothing on it is **one empty line**, not zero lines: its
    /// text is `""`, which splits into one element, and an editor that
    /// disagreed with its own text about how many lines a page has would
    /// mis-attribute every edit after that page.
    pub fn layout(&self) -> Vec<Line<'_>> {
        let out: Vec<Line<'_>> = lines(&self.items).into_iter().map(build_line).collect();
        if out.is_empty() {
            return vec![Line {
                text: String::new(),
                segments: Vec::new(),
            }];
        }
        out
    }
}

/// One line of the page, and where each part of it came from.
#[derive(Debug, Clone)]
pub struct Line<'a> {
    pub text: String,
    pub segments: Vec<Segment<'a>>,
}

/// One run's contribution to a line.
///
/// `start`/`end` are UTF-16 offsets *within the line*, and they need not cover
/// it: the spaces reconstructed between runs belong to no run at all, so a gap
/// between two segments is text that exists on screen but nowhere in the file.
/// An edit landing in such a gap has to be attached to a neighbour.
#[derive(Debug, Clone)]
pub struct Segment<'a> {
    pub item: &'a TextItem,
    pub start: u32,
    pub end: u32,
}

/// Group items into lines, top to bottom then left to right.
///
/// PDF imposes no order at all on drawing operations: a two-column page is
/// commonly emitted column by column, and some producers emit a page's text
/// backwards. Sorting by position is the only way to recover reading order.
pub fn lines(items: &[TextItem]) -> Vec<Vec<&TextItem>> {
    let mut sorted: Vec<&TextItem> = items.iter().filter(|item| !item.text.is_empty()).collect();
    if sorted.is_empty() {
        return Vec::new();
    }
    // Descending y: PDF's origin is at the bottom, so larger y is higher up.
    sorted.sort_by(|a, b| {
        b.y.partial_cmp(&a.y)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal))
    });

    let mut out: Vec<Vec<&TextItem>> = Vec::new();
    let mut current: Vec<&TextItem> = vec![sorted[0]];

    for item in &sorted[1..] {
        let previous = current[current.len() - 1];
        // Two runs are on the same line when their baselines are within a
        // fraction of the font size — enough to absorb subscripts and the
        // rounding in a producer's coordinates, not enough to merge rows.
        let tolerance = (previous.size.max(item.size) * 0.3).max(0.75);
        if (previous.y - item.y).abs() <= tolerance {
            current.push(item);
        } else {
            current.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));
            out.push(std::mem::take(&mut current));
            current = vec![item];
        }
    }
    current.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));
    out.push(current);
    out
}

/// Join one line's runs, inserting the spaces the PDF only implies.
///
/// A PDF need not contain space characters at all: a producer can draw each
/// word at an explicit position and never emit `0x20`. So a gap wider than a
/// fraction of the font size *is* the space, and reconstructing it is the
/// difference between "Hello world" and "Helloworld".
fn build_line<'a>(line: Vec<&'a TextItem>) -> Line<'a> {
    let mut out = String::new();
    let mut segments = Vec::with_capacity(line.len());
    let mut previous_end: Option<(f64, f64)> = None;
    let mut offset = 0u32;

    for item in line {
        if let Some((end, size)) = previous_end {
            let gap = item.x - end;
            let threshold = size.max(item.size) * 0.2;
            let ends_with_space = out.ends_with(' ');
            let starts_with_space = item.text.starts_with(' ');
            if gap > threshold && !ends_with_space && !starts_with_space {
                out.push(' ');
                offset += 1;
            }
        }
        out.push_str(&item.text);
        let length = item.text.encode_utf16().count() as u32;
        segments.push(Segment {
            item,
            start: offset,
            end: offset + length,
        });
        offset += length;
        previous_end = Some((item.end_x(), item.size));
    }

    // Trailing whitespace on a line is not observable on the page and is
    // usually an artefact of how the producer split its runs. Trimming it keeps
    // the text clean, so the segment map has to be trimmed with it.
    let trimmed = out.trim_end();
    if trimmed.len() != out.len() {
        let limit = trimmed.encode_utf16().count() as u32;
        segments.retain(|segment| segment.start < limit);
        for segment in &mut segments {
            segment.end = segment.end.min(limit);
        }
        out.truncate(trimmed.len());
    }

    Line {
        text: out,
        segments,
    }
}

/// Graphics and text state, as far as text placement needs it.
#[derive(Debug, Clone)]
struct State {
    ctm: Matrix,
    font: String,
    size: f64,
    char_spacing: f64,
    word_spacing: f64,
    /// `Tz`, as a multiplier rather than the percentage the operator takes.
    horizontal_scale: f64,
    leading: f64,
    rise: f64,
    render_mode: i64,
    /// The colour text is filled with, as RGB. `None` when it was set in a
    /// space whose numbers are not a colour by themselves — a spot colour's
    /// tint, an index into a palette, a pattern — so that nothing downstream
    /// mistakes a tint of 1.0 for white.
    fill: Option<[f64; 3]>,
    /// How many numbers set a colour in the current fill space, when they are
    /// the colour.
    fill_components: Option<usize>,
}

impl Default for State {
    fn default() -> Self {
        State {
            ctm: Matrix::IDENTITY,
            font: String::new(),
            size: 0.0,
            char_spacing: 0.0,
            word_spacing: 0.0,
            horizontal_scale: 1.0,
            leading: 0.0,
            rise: 0.0,
            render_mode: 0,
            // Every page starts in DeviceGray, filled black.
            fill: Some([0.0; 3]),
            fill_components: Some(1),
        }
    }
}

/// Set the fill colour from an operation's numbers, read in a space of
/// `components` channels. Numbers that do not fit the space — a pattern name,
/// a tint — leave the colour unknown rather than misread.
fn set_fill(state: &mut State, operation: &Operation, components: Option<usize>) {
    let mut values = Vec::with_capacity(4);
    while let Some(value) = operation.number(values.len()) {
        values.push(value.clamp(0.0, 1.0));
        if values.len() > 4 {
            break;
        }
    }
    state.fill_components = components;
    state.fill = match (components, values.as_slice()) {
        (Some(1), &[gray]) => Some([gray; 3]),
        (Some(3), &[red, green, blue]) => Some([red, green, blue]),
        (Some(4), &[cyan, magenta, yellow, black]) => Some([
            (1.0 - cyan) * (1.0 - black),
            (1.0 - magenta) * (1.0 - black),
            (1.0 - yellow) * (1.0 - black),
        ]),
        _ => None,
    };
}

/// How many numbers set a colour in the named space — for the spaces whose
/// numbers *are* the colour: device gray, RGB and CMYK, and their calibrated
/// and ICC-based forms. `None` for everything else.
fn color_space_components(
    document: &PdfDocument,
    resources: &Dictionary,
    name: &str,
) -> Option<usize> {
    fn family(name: &str) -> Option<usize> {
        match name {
            "DeviceGray" | "G" | "CalGray" => Some(1),
            "DeviceRGB" | "RGB" | "CalRGB" => Some(3),
            "DeviceCMYK" | "CMYK" => Some(4),
            _ => None,
        }
    }
    if let Some(components) = family(name) {
        return Some(components);
    }
    let entry = document
        .resolve_in(resources, "ColorSpace")
        .and_then(Object::as_dict)?
        .get(name)?;
    let space = document.resolve(entry);
    if let Some(device) = space.as_name() {
        return family(device);
    }
    let parts = space.as_array()?;
    let kind = document.resolve(parts.first()?).as_name()?;
    if kind == "ICCBased" {
        let count = document
            .resolve(parts.get(1)?)
            .as_dict()?
            .get("N")
            .and_then(|count| document.resolve(count).as_f64())?;
        return [1usize, 3, 4].into_iter().find(|n| *n as f64 == count);
    }
    match kind {
        "CalGray" | "CalRGB" => family(kind),
        _ => None,
    }
}

/// Read one page's text, treating every Form XObject as shared.
///
/// The safe reading for a caller that does not care which runs are editable.
/// Deciding otherwise costs a walk of the whole document, so it is asked for
/// explicitly by [`extract_page_text_with_forms`].
pub fn extract_page_text(document: &PdfDocument, page: &Page) -> PageText {
    extract_page_text_with_forms(document, page, &HashMap::new())
}

/// Read one page's text, with `counts` deciding which forms are editable.
///
/// Get `counts` from [`form_use_counts`] once per document. A form missing from
/// the map, or present with a count other than one, is treated as shared.
pub fn extract_page_text_with_forms(
    document: &PdfDocument,
    page: &Page,
    counts: &HashMap<ObjectId, usize>,
) -> PageText {
    let content = page_content(document, page);
    let operations = parse_content(&content);
    let mut out = PageText::default();
    let mut active = HashSet::new();
    run(
        document,
        &page.resources,
        &operations,
        State::default(),
        SourceStream::Page,
        counts,
        &mut active,
        0,
        &mut out,
    );
    out
}

/// Interpret one content stream, appending what it draws to `out`.
///
/// `stream` says which stream an operation index refers to, and so whether an
/// edit could rewrite it. It is [`SourceStream::Page`] for the page's own
/// stream, a [`SourceStream::Form`] for a form drawn exactly once, and
/// [`SourceStream::Shared`] for anything whose bytes serve more than one place.
#[allow(clippy::too_many_arguments)]
fn run(
    document: &PdfDocument,
    resources: &Dictionary,
    operations: &[Operation],
    initial: State,
    stream: SourceStream,
    counts: &HashMap<ObjectId, usize>,
    active: &mut HashSet<ObjectId>,
    depth: usize,
    out: &mut PageText,
) {
    let fonts = page_fonts(document, resources);
    let mut stack: Vec<State> = Vec::new();
    let mut state = initial;
    let mut text_matrix = Matrix::IDENTITY;
    let mut line_matrix = Matrix::IDENTITY;
    let fallback = Font::fallback();

    for (index, operation) in operations.iter().enumerate() {
        match operation.operator.as_str() {
            "q" => stack.push(state.clone()),
            "Q" => {
                if let Some(previous) = stack.pop() {
                    state = previous;
                }
            }
            "cm" => {
                if let Some(matrix) = matrix_from(operation, 0) {
                    state.ctm = matrix.then(state.ctm);
                }
            }
            "g" => set_fill(&mut state, operation, Some(1)),
            "rg" => set_fill(&mut state, operation, Some(3)),
            "k" => set_fill(&mut state, operation, Some(4)),
            "cs" => {
                state.fill_components = operation
                    .name(0)
                    .and_then(|name| color_space_components(document, resources, name));
                // Choosing a space resets the colour to that space's initial
                // one, which is black for every space read as a colour here.
                state.fill = state.fill_components.map(|_| [0.0; 3]);
            }
            "sc" | "scn" => {
                let components = state.fill_components;
                set_fill(&mut state, operation, components);
            }
            "BT" => {
                text_matrix = Matrix::IDENTITY;
                line_matrix = Matrix::IDENTITY;
            }
            "ET" => {}
            "Tf" => {
                if let Some(name) = operation.name(0) {
                    state.font = name.to_string();
                }
                state.size = operation.number(1).unwrap_or(state.size);
            }
            "Tc" => state.char_spacing = operation.number(0).unwrap_or(0.0),
            "Tw" => state.word_spacing = operation.number(0).unwrap_or(0.0),
            "Tz" => state.horizontal_scale = operation.number(0).unwrap_or(100.0) / 100.0,
            "TL" => state.leading = operation.number(0).unwrap_or(0.0),
            "Ts" => state.rise = operation.number(0).unwrap_or(0.0),
            "Tr" => state.render_mode = operation.number(0).unwrap_or(0.0) as i64,
            "Td" => {
                let (x, y) = (
                    operation.number(0).unwrap_or(0.0),
                    operation.number(1).unwrap_or(0.0),
                );
                line_matrix = Matrix::translate(x, y).then(line_matrix);
                text_matrix = line_matrix;
            }
            "TD" => {
                let (x, y) = (
                    operation.number(0).unwrap_or(0.0),
                    operation.number(1).unwrap_or(0.0),
                );
                state.leading = -y;
                line_matrix = Matrix::translate(x, y).then(line_matrix);
                text_matrix = line_matrix;
            }
            "Tm" => {
                if let Some(matrix) = matrix_from(operation, 0) {
                    line_matrix = matrix;
                    text_matrix = matrix;
                }
            }
            "T*" => {
                line_matrix = Matrix::translate(0.0, -state.leading).then(line_matrix);
                text_matrix = line_matrix;
            }
            "Tj" | "'" | "\"" => {
                if operation.operator != "Tj" {
                    if operation.operator == "\"" {
                        state.word_spacing = operation.number(0).unwrap_or(state.word_spacing);
                        state.char_spacing = operation.number(1).unwrap_or(state.char_spacing);
                    }
                    line_matrix = Matrix::translate(0.0, -state.leading).then(line_matrix);
                    text_matrix = line_matrix;
                }
                let font = fonts.get(&state.font).unwrap_or(&fallback);
                if let Some(bytes) = operation.operands.last().and_then(Object::as_bytes) {
                    let source = stream.addressable().then_some((index, 0));
                    show(
                        &state,
                        font,
                        bytes,
                        source,
                        stream.id(),
                        &mut text_matrix,
                        out,
                    );
                }
            }
            "TJ" => {
                let font = fonts.get(&state.font).unwrap_or(&fallback);
                let Some(items) = operation.operands.first().and_then(Object::as_array) else {
                    continue;
                };
                let mut string_index = 0usize;
                for item in items {
                    match item {
                        Object::String(bytes, _) => {
                            let source = stream.addressable().then_some((index, string_index));
                            show(
                                &state,
                                font,
                                bytes,
                                source,
                                stream.id(),
                                &mut text_matrix,
                                out,
                            );
                            string_index += 1;
                        }
                        // A number moves the pen backwards by thousandths of an
                        // em — which is how kerning *and* inter-word gaps are
                        // usually expressed.
                        _ => {
                            if let Some(adjust) = item.as_f64() {
                                let shift = -adjust / 1000.0 * state.size * state.horizontal_scale;
                                text_matrix = Matrix::translate(shift, 0.0).then(text_matrix);
                            }
                        }
                    }
                }
            }
            // An image is what distinguishes "no text here" from "this page is
            // a scan" — including an image nested inside a Form, which is how
            // plenty of scanners wrap their page bitmap.
            "Do" => {
                let Some(name) = operation.name(0) else {
                    continue;
                };
                let Some(entry) = document
                    .resolve_in(resources, "XObject")
                    .and_then(Object::as_dict)
                    .and_then(|xobjects| xobjects.get(name))
                else {
                    continue;
                };
                match xobject_subtype(document, entry) {
                    Some("Image") => out.has_images = true,
                    Some("Form") => draw_form(
                        document, resources, entry, &state, counts, active, depth, out,
                    ),
                    _ => {}
                }
            }
            "BI" => out.has_images = true,
            _ => {}
        }
    }
}

fn xobject_subtype<'a>(document: &'a PdfDocument, entry: &'a Object) -> Option<&'a str> {
    document
        .resolve(entry)
        .as_dict()?
        .get("Subtype")
        .and_then(Object::as_name)
}

/// Run a Form XObject's stream in the space its invocation puts it in.
#[allow(clippy::too_many_arguments)]
fn draw_form(
    document: &PdfDocument,
    caller_resources: &Dictionary,
    entry: &Object,
    state: &State,
    counts: &HashMap<ObjectId, usize>,
    active: &mut HashSet<ObjectId>,
    depth: usize,
    out: &mut PageText,
) {
    if depth >= MAX_FORM_DEPTH {
        return;
    }
    // Guard the *active* path only. A form that reaches itself would recurse
    // forever, but a form invoked twice side by side is ordinary — a logo drawn
    // in two corners — and refusing its second use would drop real content.
    let id = entry.as_reference();
    if let Some(id) = id {
        if !active.insert(id) {
            return;
        }
    }

    if let Some(data) = document.stream_data(entry) {
        if let Some(dict) = document.resolve(entry).as_dict() {
            let matrix = document
                .resolve_in(dict, "Matrix")
                .and_then(Object::as_array)
                .and_then(matrix_from_array)
                .unwrap_or(Matrix::IDENTITY);
            // A form without its own resources inherits the caller's, and a
            // `/Resources null` resolves to no dictionary rather than an empty
            // one — either way its names still have to resolve somewhere.
            let resources = document
                .resolve_in(dict, "Resources")
                .and_then(Object::as_dict)
                .unwrap_or(caller_resources);

            // The form inherits the graphics state at the `Do`, with its own
            // `/Matrix` applied first.
            let mut nested = state.clone();
            nested.ctm = matrix.then(state.ctm);

            let operations = parse_content(&data);
            // A form drawn exactly once owns its bytes: rewriting them
            // changes only this use. Anything else — drawn twice, written
            // inline with no object of its own — is shared, and what is inside
            // it stays read-only.
            let nested_stream = match id {
                Some(id) if counts.get(&id) == Some(&1) => SourceStream::Form(id),
                _ => SourceStream::Shared,
            };
            run(
                document,
                resources,
                &operations,
                nested,
                nested_stream,
                counts,
                active,
                depth + 1,
                out,
            );
        }
    }

    if let Some(id) = id {
        active.remove(&id);
    }
}

/// Draw a string, advancing the text matrix as PDF does.
#[allow(clippy::too_many_arguments)]
fn show(
    state: &State,
    font: &Font,
    bytes: &[u8],
    source: Option<(usize, usize)>,
    source_stream: Option<ObjectId>,
    text_matrix: &mut Matrix,
    out: &mut PageText,
) {
    let codes = font.codes(bytes);
    if codes.is_empty() {
        return;
    }

    let start = *text_matrix;
    let mut text = String::new();
    let mut advance = 0.0f64;

    for code in codes {
        text.push_str(&font.decode(code));

        let glyph_width = font.width(code) / 1000.0 * state.size;
        // Word spacing applies to the single byte 32 only — never to a
        // two-byte code that happens to contain 0x20, which is why applying it
        // to CID fonts spreads their text out wrongly.
        let word = if !font.two_byte && code == 32 {
            state.word_spacing
        } else {
            0.0
        };
        advance += (glyph_width + state.char_spacing + word) * state.horizontal_scale;
        *text_matrix = Matrix::translate(
            (glyph_width + state.char_spacing + word) * state.horizontal_scale,
            0.0,
        )
        .then(*text_matrix);
    }

    if text.is_empty() {
        return;
    }

    let placement = Matrix {
        a: state.size * state.horizontal_scale,
        b: 0.0,
        c: 0.0,
        d: state.size,
        e: 0.0,
        f: state.rise,
    }
    .then(start)
    .then(state.ctm);
    let (x, y) = placement.apply(0.0, 0.0);
    let (end_x, end_y) = start.then(state.ctm).apply(advance, 0.0);
    let (origin_x, origin_y) = start.then(state.ctm).apply(0.0, 0.0);

    out.items.push(TextItem {
        text,
        x,
        y,
        width: end_x - origin_x,
        advance_x: end_x - origin_x,
        advance_y: end_y - origin_y,
        text_advance: advance,
        adjustment_scale: state.size * state.horizontal_scale,
        font_size: state.size,
        horizontal_scale: state.horizontal_scale,
        character_spacing: state.char_spacing,
        word_spacing: state.word_spacing,
        size: placement.vertical_scale().abs(),
        font: state.font.clone(),
        invisible: matches!(state.render_mode, 3 | 7),
        skew: matrix_skew(placement),
        fill: state.fill,
        source,
        source_stream,
    });
}

/// How far a text matrix leans its glyphs, as the tangent of the slant.
///
/// The baseline direction is `(a, b)`; the glyphs' upright direction is
/// `(c, d)`. In an unsheared matrix the second is perpendicular to the first,
/// however the text is rotated or scaled, so whatever part of it lies *along*
/// the baseline is the lean — measured against the perpendicular part, which
/// makes the result the tangent of the angle and independent of the size.
fn matrix_skew(matrix: Matrix) -> f64 {
    let length = matrix.a.hypot(matrix.b);
    if length < f64::EPSILON {
        return 0.0;
    }
    let (unit_x, unit_y) = (matrix.a / length, matrix.b / length);
    let along = matrix.c * unit_x + matrix.d * unit_y;
    let across = unit_x * matrix.d - unit_y * matrix.c;
    if across.abs() < f64::EPSILON {
        return 0.0;
    }
    let skew = along / across;
    // Anything past this is not a lean but a matrix doing something else, and
    // re-emitting it as one would be a guess.
    if skew.abs() > 2.0 || !skew.is_finite() {
        0.0
    } else {
        skew
    }
}

fn matrix_from(operation: &Operation, at: usize) -> Option<Matrix> {
    let values: Vec<f64> = (at..at + 6).filter_map(|i| operation.number(i)).collect();
    matrix_from_values(&values)
}

fn matrix_from_array(values: &[Object]) -> Option<Matrix> {
    let values: Vec<f64> = values.iter().filter_map(Object::as_f64).collect();
    matrix_from_values(&values)
}

fn matrix_from_values(values: &[f64]) -> Option<Matrix> {
    (values.len() == 6).then(|| Matrix {
        a: values[0],
        b: values[1],
        c: values[2],
        d: values[3],
        e: values[4],
        f: values[5],
    })
}
