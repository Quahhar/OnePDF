//! Paragraphs, recovered from the runs a PDF draws.
//!
//! A PDF has no paragraphs. A producer draws glyph runs at positions — one run
//! per line, per word, or per glyph, depending on who wrote the file — and the
//! canvas mirrors that with one object per run. That is the right granularity
//! for the writer, which patches exactly the bytes a run came from, and the
//! wrong one for a person: nobody edits a document one word-fragment at a time,
//! and an editor that boxes every word is unusable on a phone.
//!
//! This module groups a page's runs into the blocks a reader sees — lines
//! first, by shared baseline, then paragraphs, by shared size, line pitch and
//! horizontal extent — so an editor can box, select and rewrite a paragraph as
//! one thing. It only reads. Every decision here is geometry over the canvas,
//! and nothing about the file changes until a block is rewritten through
//! [`super::canvas::PdfCanvas::replace_text_block`].
//!
//! A block Titan has already rewritten is not guessed at again: its runs carry
//! the tag of the [`PdfTextFrame`] they were set in, and are gathered by that.
//!
//! # Why the thresholds are relative
//!
//! Every distance below is measured in the font size of the text involved, and
//! the one distance that varies most between documents — the pitch from one
//! line to the next — is measured from the page itself. Absolute points would
//! merge the lines of a 7pt table and split the lines of an 18pt heading.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use super::canvas::{
    PdfCanvasBounds, PdfCanvasColor, PdfCanvasElement, PdfCanvasElementKind, PdfCanvasPage,
};

/// Where a run's baseline sits inside its box, as a fraction of the font size.
///
/// Matches the ascent the canvas uses to build a run's bounds, so the baseline
/// recovered here is the one the run was drawn on.
pub(crate) const ASCENT: f64 = 0.78;

/// How the lines of a block sit against its edges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfTextAlignment {
    Left,
    Center,
    Right,
    Justify,
}

impl PdfTextAlignment {
    pub(crate) fn pdf_name(self) -> &'static str {
        match self {
            PdfTextAlignment::Left => "Left",
            PdfTextAlignment::Center => "Center",
            PdfTextAlignment::Right => "Right",
            PdfTextAlignment::Justify => "Justify",
        }
    }

    pub(crate) fn from_pdf_name(name: &str) -> Option<Self> {
        match name {
            "Left" => Some(PdfTextAlignment::Left),
            "Center" => Some(PdfTextAlignment::Center),
            "Right" => Some(PdfTextAlignment::Right),
            "Justify" => Some(PdfTextAlignment::Justify),
            _ => None,
        }
    }
}

/// The box a rewritten block was set in.
///
/// A paragraph Titan has rewritten is drawn as new runs, one per word. Its
/// paragraph could be recovered from geometry again, but that would forget the
/// width it was set to — a ragged block's widest line is narrower than its
/// column, so every edit would shrink it — and where the text broke lines on
/// purpose. So the frame is remembered: on the page, and in the saved file.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfTextFrame {
    pub left: f64,
    /// The first line's baseline.
    pub baseline: f64,
    pub width: f64,
    pub line_height: f64,
    pub alignment: PdfTextAlignment,
    pub first_line_indent: f64,
    /// The lines that start a paragraph the text broke explicitly.
    pub hard_breaks: Vec<u32>,
}

/// One line of a block, in display coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfTextBlockLine {
    pub bounds: PdfCanvasBounds,
    pub baseline: f64,
    /// The runs on this line, left to right.
    pub element_ids: Vec<u32>,
    pub text: String,
}

/// A paragraph, heading, list item or table cell, as a reader sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfTextBlock {
    /// The smallest id among the block's runs. Stable for as long as the runs
    /// are, which is until the block is rewritten.
    pub id: u32,
    pub page_index: u32,
    pub bounds: PdfCanvasBounds,
    /// The block's text, with soft line breaks read as spaces.
    pub text: String,
    /// Every run in the block, in reading order.
    pub element_ids: Vec<u32>,
    pub lines: Vec<PdfTextBlockLine>,
    /// The resource name of the font most of the text is drawn with.
    pub font_name: Option<String>,
    pub font_size: f64,
    pub color: Option<PdfCanvasColor>,
    /// Baseline to baseline.
    pub line_height: f64,
    pub alignment: PdfTextAlignment,
    /// How far the first line starts right of the others.
    pub first_line_indent: f64,
    /// The block is only a bullet or a list number.
    pub list_marker: bool,
    /// The style of the font most of the text is drawn with, for an editor
    /// that wants to show the text being typed in something like it.
    pub bold: bool,
    pub italic: bool,
    pub serif: bool,
    pub monospace: bool,
    /// Why this block cannot be rewritten, when it cannot.
    pub refusal: Option<String>,
    /// The run each character of `text` came from, so a rewrite can give every
    /// character it keeps the style it had. A space the layout implied belongs
    /// to the run before it.
    pub(crate) char_elements: Vec<u32>,
}

/// Group the text on one page into blocks, top to bottom.
pub fn detect_text_blocks(page: &PdfCanvasPage) -> Vec<PdfTextBlock> {
    let mut runs = Vec::new();
    let mut rotated = Vec::new();
    let mut framed: BTreeMap<u32, Vec<&PdfCanvasElement>> = BTreeMap::new();
    for element in &page.elements {
        if !is_block_text(element) {
            continue;
        }
        if !is_horizontal(element) {
            rotated.push(element);
            continue;
        }
        // A frame's tag is never a number recognition gave a block, so a
        // recognised word carrying one was kept by the rewrite that set it.
        let tag = element
            .block_index
            .filter(|tag| page.text_frames.contains_key(tag));
        match tag {
            Some(tag) => framed.entry(tag).or_default().push(element),
            None => runs.push(Run::new(element)),
        }
    }

    // Thin paths are the rules and cell borders that separate text a reader
    // would never read as one paragraph, however close the lines sit.
    let rules: Vec<PdfCanvasBounds> = page
        .elements
        .iter()
        .filter(|element| element.kind == PdfCanvasElementKind::VectorPath)
        .map(|element| element.bounds)
        .filter(|bounds| bounds.height <= RULE_THICKNESS || bounds.width <= RULE_THICKNESS)
        .collect();

    let mut blocks = Vec::new();
    // Every horizontal run on the page, rewritten or not. The evidence that
    // decides how the rest group — how far apart lines of a size sit, which
    // lines share a row with another column, where the margin is — is read
    // from all of it. Read from the unrewritten runs alone, every edit changed
    // the evidence, and blocks nobody had touched regrouped between one edit
    // and the next.
    let mut context = runs.clone();
    for (tag, elements) in framed {
        let frame = &page.text_frames[&tag];
        // A frame whose runs no longer sit inside it — the page was resized
        // or turned since — describes nothing, and the text is read by its
        // geometry like any other.
        if frame_fits(frame, &elements) {
            context.extend(elements.iter().map(|element| Run::new(element)));
            blocks.push(framed_block(page.index, frame, &elements));
        } else {
            let loose: Vec<Run<'_>> = elements.into_iter().map(Run::new).collect();
            context.extend(loose.iter().copied());
            runs.extend(loose);
        }
    }

    let context = build_lines(context, &rules);
    let pitches = body_pitches(&context);
    let mut lines = build_lines(runs, &rules);
    mark_shared_rows(&mut lines, &context);
    let drafts = group_lines(lines, &pitches, &rules);
    let mut detected: Vec<PdfTextBlock> = drafts
        .into_iter()
        .map(|draft| finish(page.index, draft, &pitches, &[]))
        .collect();
    let margin = margin_from(page.width, blocks.iter().chain(detected.iter()));
    align_single_lines(page.width, margin, &mut detected);
    align_columns(&mut detected, &blocks);
    blocks.extend(detected);
    blocks.extend(
        rotated
            .into_iter()
            .map(|element| rotated_block(page.index, element)),
    );
    blocks.sort_by(|a, b| {
        compare(a.bounds.top, b.bounds.top).then(compare(a.bounds.left, b.bounds.left))
    });
    blocks
}

/// Thicker than this and a path is a shape, not a rule between lines.
const RULE_THICKNESS: f64 = 3.0;

fn is_block_text(element: &PdfCanvasElement) -> bool {
    // Recognised words are text to edit on a scan too: rewriting them covers
    // the pixels they were read from in the paper around them and sets the new
    // text over the cover. They are invisible by design — the scan is what
    // shows — so, unlike an invisible run of real text, that is no reason to
    // leave them out.
    let recognised = element.kind == PdfCanvasElementKind::OcrText;
    let text_kind = element.kind == PdfCanvasElementKind::Text || recognised;
    text_kind
        && (recognised || !element.invisible)
        && element.decoration_kind.is_none()
        && element.annotation_kind.is_none()
        && element.text.as_deref().is_some_and(|text| !text.is_empty())
}

fn is_horizontal(element: &PdfCanvasElement) -> bool {
    let angle = element.rotation_degrees.rem_euclid(360.0);
    !(0.5..=359.5).contains(&angle)
}

fn compare(a: f64, b: f64) -> Ordering {
    a.partial_cmp(&b).unwrap_or(Ordering::Equal)
}

#[derive(Clone, Copy)]
struct Run<'a> {
    element: &'a PdfCanvasElement,
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
    baseline: f64,
    size: f64,
}

impl<'a> Run<'a> {
    fn new(element: &'a PdfCanvasElement) -> Self {
        let size = run_size(element);
        let bounds = element.bounds;
        Run {
            element,
            left: bounds.left,
            right: bounds.right(),
            top: bounds.top,
            bottom: bounds.bottom(),
            baseline: element_baseline(element),
            size,
        }
    }

    fn text(&self) -> &'a str {
        self.element.text.as_deref().unwrap_or_default()
    }

    /// How much of the line this run is, for deciding what "most of the text"
    /// is drawn with. Spaces carry no weight: a run of three spaces in a bold
    /// face does not make a paragraph bold.
    fn weight(&self) -> usize {
        self.text().chars().filter(|c| !c.is_whitespace()).count()
    }

    fn blank(&self) -> bool {
        self.weight() == 0
    }
}

pub(crate) fn run_size(element: &PdfCanvasElement) -> f64 {
    element
        .font_size
        .filter(|size| size.is_finite() && *size > 0.0)
        .unwrap_or(element.bounds.height)
        .max(0.1)
}

pub(crate) fn element_baseline(element: &PdfCanvasElement) -> f64 {
    element.bounds.top + run_size(element) * ASCENT
}

struct Line<'a> {
    runs: Vec<Run<'a>>,
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
    baseline: f64,
    size: f64,
    /// Only a bullet or a list number.
    marker: bool,
    /// Starts right after a marker on the same row, so it opens a list item.
    after_marker: bool,
    /// Another column of text shares this line's baseline — a label beside
    /// its value, a cell beside the next cell.
    shares_row: bool,
    /// The face and colour the line opens in.
    font: Option<String>,
    color: Option<PdfCanvasColor>,
}

impl<'a> Line<'a> {
    fn new(runs: Vec<Run<'a>>) -> Self {
        let left = runs
            .iter()
            .map(|run| run.left)
            .fold(f64::INFINITY, f64::min);
        let right = runs
            .iter()
            .map(|run| run.right)
            .fold(f64::NEG_INFINITY, f64::max);
        let top = runs.iter().map(|run| run.top).fold(f64::INFINITY, f64::min);
        let bottom = runs
            .iter()
            .map(|run| run.bottom)
            .fold(f64::NEG_INFINITY, f64::max);
        // The face and colour the line opens in, for telling a line of another
        // kind from the next line of the same paragraph. The opening run, not
        // most of the line: "SWIFT: ZEIBNGLA" is mostly a value in a monospaced
        // face, and is still the same kind of line as the label above it.
        let lead = runs.iter().find(|run| !run.blank()).unwrap_or(&runs[0]);
        let font = lead.element.font_name.clone();
        let color = lead.element.color;
        // The line's baseline and size are its dominant run's, so a superscript
        // or a drop of smaller type does not drag the line off its baseline.
        let dominant = runs
            .iter()
            .max_by_key(|run| run.weight())
            .copied()
            .unwrap_or(runs[0]);
        Line {
            runs,
            left,
            right,
            top,
            bottom,
            baseline: dominant.baseline,
            size: dominant.size,
            marker: false,
            after_marker: false,
            shares_row: false,
            font,
            color,
        }
    }

    /// A line of a paragraph rather than a label, a figure, an address line or
    /// a cell: long, and made of words. An address line runs to twelve ems or
    /// so; running text in even a narrow column runs past twenty.
    fn is_running_text(&self) -> bool {
        self.width() >= 20.0 * self.size && self.text().split_whitespace().count() >= 5
    }

    fn width(&self) -> f64 {
        (self.right - self.left).max(0.0)
    }

    fn text(&self) -> String {
        self.styled_text().0
    }

    /// The line's text, and the run every character of it came from.
    /// The runs in the order the line reads.
    ///
    /// Left to right, except on a line holding right-to-left text whose runs
    /// all come from one line a block rewrite set: those sit on the page in the
    /// order they read, and each carries its place in the order it was typed.
    fn reading_order(&self) -> Vec<Run<'_>> {
        let mut runs = self.runs.clone();
        let Some(first) = runs.first().map(|run| run.element) else {
            return runs;
        };
        let typed = runs.iter().any(|run| super::bidi::has_rtl(run.text()))
            && runs.iter().all(|run| {
                run.element.word_index.is_some()
                    && run.element.block_index.is_some()
                    && run.element.block_index == first.block_index
                    && run.element.line_index == first.line_index
            });
        if typed {
            runs.sort_by_key(|run| run.element.word_index);
        }
        runs
    }

    fn styled_text(&self) -> (String, Vec<u32>) {
        let mut out = String::new();
        let mut ids = Vec::new();
        let mut previous: Option<Run<'_>> = None;
        for run in self.reading_order() {
            let text = run.text();
            if let Some(prior) = previous {
                // The space between two runs, whichever side of the other each
                // sits: a line read right to left continues to the left.
                let gap = (run.left - prior.right).max(prior.left - run.right);
                // Recognition keeps the space between two words outside both
                // their boxes, in the text around them; the gap between the
                // boxes can be narrower than a space looks.
                let recognised_space = prior.element.text_suffix.contains(char::is_whitespace)
                    || run.element.text_prefix.contains(char::is_whitespace);
                if (gap > prior.size.max(run.size) * 0.2 || recognised_space)
                    && !out.ends_with(char::is_whitespace)
                    && !text.starts_with(char::is_whitespace)
                {
                    out.push(' ');
                    ids.push(prior.element.id);
                }
            }
            out.push_str(text);
            ids.extend(std::iter::repeat_n(run.element.id, text.chars().count()));
            previous = Some(run);
        }
        (out, ids)
    }

    fn bounds(&self) -> PdfCanvasBounds {
        PdfCanvasBounds {
            left: self.left,
            top: self.top,
            width: self.width(),
            height: (self.bottom - self.top).max(0.0),
        }
    }
}

/// A bullet or dash on its own: a list marker wherever it stands, unlike `a.`,
/// which is just as often the last word of a wrapped line.
fn is_bullet_symbol(text: &str) -> bool {
    let text = text.trim();
    text.chars().count() == 1 && is_list_marker(text)
}

/// A bullet, a dash, or a list number such as `3.`, `b)` or `iv.`.
pub(crate) fn is_list_marker(text: &str) -> bool {
    let text = text.trim();
    let count = text.chars().count();
    if count == 0 || count > 5 {
        return false;
    }
    if count == 1 {
        return matches!(
            text.chars().next(),
            Some(
                '\u{2022}'
                    | '\u{25e6}'
                    | '\u{25aa}'
                    | '\u{25ab}'
                    | '\u{25a0}'
                    | '\u{25a1}'
                    | '\u{25cf}'
                    | '\u{25cb}'
                    | '\u{2023}'
                    | '\u{2043}'
                    | '\u{2013}'
                    | '\u{2014}'
                    | '\u{00b7}'
                    | '\u{f0b7}'
                    | '-'
                    | '*'
            )
        );
    }
    let Some(stem) = text.strip_suffix(['.', ')']) else {
        return false;
    };
    let stem = stem.strip_prefix('(').unwrap_or(stem);
    if stem.is_empty() {
        return false;
    }
    stem.chars().all(|c| c.is_ascii_digit())
        || (stem.chars().count() == 1 && stem.chars().all(|c| c.is_ascii_alphabetic()))
        || stem
            .chars()
            .all(|c| matches!(c, 'i' | 'v' | 'x' | 'I' | 'V' | 'X'))
}

/// Runs into lines: one row per baseline, split where the gap is a column.
fn build_lines<'a>(mut runs: Vec<Run<'a>>, rules: &[PdfCanvasBounds]) -> Vec<Line<'a>> {
    runs.sort_by(|a, b| compare(a.baseline, b.baseline).then(compare(a.left, b.left)));
    let mut rows: Vec<Vec<Run<'a>>> = Vec::new();
    for run in runs {
        if let Some(row) = rows.last_mut() {
            let anchor = row[0];
            // Within a third of an em: enough for a producer's rounding and a
            // superscript, not enough to merge two lines of tight type.
            if (run.baseline - anchor.baseline).abs() <= 0.35 * anchor.size.max(run.size) {
                row.push(run);
                continue;
            }
        }
        rows.push(vec![run]);
    }

    let mut lines = Vec::new();
    for mut row in rows {
        row.sort_by(|a, b| compare(a.left, b.left));
        // Each fragment carries whether it was split off as the marker of the
        // list item that follows it on the same row.
        let mut fragments: Vec<(Vec<Run<'a>>, bool)> = Vec::new();
        let mut current: Vec<Run<'a>> = Vec::new();
        for run in row {
            let Some(previous) = current.last().copied() else {
                current.push(run);
                continue;
            };
            let size = previous.size.max(run.size);
            let gap = run.left - previous.right;
            let ruled = rules.iter().any(|rule| {
                rule.width <= RULE_THICKNESS
                    && rule.left >= previous.right - 0.5
                    && rule.right() <= run.left + 0.5
                    && rule.top <= run.baseline
                    && rule.bottom() >= run.baseline - 0.5 * size
            });
            let leading_marker = !run.blank()
                && current
                    .iter()
                    .all(|prior| prior.blank() || is_list_marker(prior.text()))
                && is_list_marker(&current.iter().map(|prior| prior.text()).collect::<String>())
                && gap > 0.3 * size;
            // Type of very different sizes side by side, with a gap between, is
            // two things set next to each other — a logo's initials beside an
            // address — not one line. A superscript touches its word.
            let different_type = size >= 1.6 * previous.size.min(run.size) && gap > 0.25 * size;
            // Wider than this is a column or a cell, not a word space. Justified
            // text in a narrow column stretches spaces to about an em; table
            // cells are almost always further apart than that.
            if gap > 1.8 * size || ruled || leading_marker || different_type {
                fragments.push((std::mem::take(&mut current), leading_marker));
            }
            current.push(run);
        }
        if !current.is_empty() {
            fragments.push((current, false));
        }

        // A fragment that is only spaces belongs to its neighbour. On its own it
        // would be a block with no text in it, boxed on the page for nothing.
        let mut kept: Vec<(Vec<Run<'a>>, bool)> = Vec::new();
        let mut orphans: Vec<Run<'a>> = Vec::new();
        for (fragment, marker) in fragments {
            if fragment.iter().all(Run::blank) {
                match kept.last_mut() {
                    Some((previous, _)) => previous.extend(fragment),
                    None => orphans.extend(fragment),
                }
            } else {
                kept.push((orphans.drain(..).chain(fragment).collect(), marker));
            }
        }

        let mut row = Vec::with_capacity(kept.len());
        let mut after_marker = false;
        for (fragment, marker) in kept {
            let mut line = Line::new(fragment);
            line.marker = marker || is_bullet_symbol(&line.text());
            line.after_marker = after_marker;
            after_marker = line.marker;
            row.push(line);
        }
        // A bullet beside its item is one column, not two.
        let columns = row.iter().filter(|line| !line.marker).count();
        for mut line in row {
            line.shares_row = columns > 1;
            lines.push(line);
        }
    }
    lines
}

/// Whether each line shares its baseline with another column of text, judged
/// against every line on the page — rewritten ones included.
fn mark_shared_rows(lines: &mut [Line<'_>], context: &[Line<'_>]) {
    for line in lines.iter_mut() {
        line.shares_row = context.iter().any(|other| {
            !other.marker
                && (other.baseline - line.baseline).abs() <= 0.35 * line.size.max(other.size)
                && (other.right < line.left - 0.5 || other.left > line.right + 0.5)
        });
    }
}

/// Baseline to baseline, per em, that running text is set at — single spaced
/// through one and a half.
const LINE_PITCH: f64 = 1.9;

/// The same for double-spaced running text.
const DOUBLE_SPACED_PITCH: f64 = 2.6;

/// Whether `below` can be the next line of the paragraph `above` is in, by
/// how far apart they are and what they are.
///
/// Regular spacing alone does not make a paragraph. The rows of a table or of
/// a receipt's labels and values stack at a pitch just as even as a
/// paragraph's, and taking them for one merged a column of labels into a
/// "paragraph" — which a rewrite then re-flowed into a sentence, destroying
/// the table. So a step wider than running text is set at is a line break only
/// after a line that is itself running text, as in a double-spaced document;
/// and two lines that each sit beside another column are cells, not lines of
/// one paragraph, however close they are.
fn continues_paragraph(above: &Line<'_>, below: &Line<'_>, size: f64, step: f64) -> bool {
    if above.shares_row && below.shares_row && !above.is_running_text() {
        return false;
    }
    // A whole line in another colour, or in another face after a line that is
    // not running text, starts something else: the grey italic note under an
    // item's name, a bold heading over its body. Inside a paragraph a change of
    // style is a word or two, never the whole of a line.
    if above.color != below.color || (above.font != below.font && !above.is_running_text()) {
        return false;
    }
    step <= LINE_PITCH * size || (step <= DOUBLE_SPACED_PITCH * size && above.is_running_text())
}

/// The usual distance from one line to the next, per font size, measured from
/// the page.
///
/// This is what separates a paragraph break from a line break without guessing
/// a document's spacing: whatever pitch most lines of a size are set at is that
/// size's line pitch, and a larger step is a new paragraph.
fn body_pitches(lines: &[Line<'_>]) -> Vec<(f64, f64)> {
    let mut samples: Vec<(f64, f64)> = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        // Only lines of running text say what a line break looks like. Chart
        // labels and table numbers stacked two ems apart would otherwise vote
        // that pitch in and merge every stack of them into one "paragraph".
        if line.marker || line.width() < 4.0 * line.size {
            continue;
        }
        let next = lines[index + 1..]
            .iter()
            .filter(|other| !other.marker && other.width() >= 2.0 * other.size)
            .filter(|other| {
                let ratio = other.size / line.size;
                (0.9..=1.11).contains(&ratio)
                    && other.baseline > line.baseline + 0.5 * line.size
                    && overlaps(line.left, line.right, other.left, other.right, line.size)
            })
            .min_by(|a, b| compare(a.baseline, b.baseline));
        if let Some(next) = next {
            let step = next.baseline - line.baseline;
            // Rows of a table vote for nothing: their pitch is not a line break.
            if step >= 0.8 * line.size && continues_paragraph(line, next, line.size, step) {
                samples.push(((line.size * 2.0).round() / 2.0, step));
            }
        }
    }

    let mut sizes: Vec<f64> = samples.iter().map(|(size, _)| *size).collect();
    sizes.sort_by(|a, b| compare(*a, *b));
    sizes.dedup();
    let mut out = Vec::new();
    for size in sizes {
        let mut buckets: Vec<(i64, usize)> = Vec::new();
        for (_, step) in samples.iter().filter(|(sample, _)| *sample == size) {
            let key = (step * 4.0).round() as i64;
            match buckets.iter_mut().find(|(bucket, _)| *bucket == key) {
                Some((_, count)) => *count += 1,
                None => buckets.push((key, 1)),
            }
        }
        // The most common step, and the tighter one on a tie: a page with as
        // many paragraph breaks as line breaks is a list, and its lines are the
        // tighter of the two.
        let best = buckets
            .into_iter()
            .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)));
        if let Some((key, count)) = best {
            if count >= 2 {
                out.push((size, key as f64 / 4.0));
            }
        }
    }
    out
}

fn pitch_for(pitches: &[(f64, f64)], size: f64) -> Option<f64> {
    pitches
        .iter()
        .filter(|(sample, _)| (sample - size).abs() <= 0.6)
        .min_by(|a, b| compare((a.0 - size).abs(), (b.0 - size).abs()))
        .map(|(_, pitch)| *pitch)
}

/// Whether two horizontal extents are the same column of text.
fn overlaps(left_a: f64, right_a: f64, left_b: f64, right_b: f64, size: f64) -> bool {
    let overlap = right_a.min(right_b) - left_a.max(left_b);
    let narrower = (right_a - left_a).min(right_b - left_b).max(0.1);
    overlap >= 0.4 * narrower || (left_a - left_b).abs() <= 1.2 * size
}

struct Draft<'a> {
    lines: Vec<Line<'a>>,
    marker: bool,
}

impl Draft<'_> {
    fn left(&self) -> f64 {
        self.lines
            .iter()
            .map(|line| line.left)
            .fold(f64::INFINITY, f64::min)
    }

    fn right(&self) -> f64 {
        self.lines
            .iter()
            .map(|line| line.right)
            .fold(f64::NEG_INFINITY, f64::max)
    }

    fn size(&self) -> f64 {
        dominant_size(self.lines.iter().flat_map(|line| line.runs.iter()))
    }

    /// The median step between this draft's own lines.
    fn pitch(&self) -> Option<f64> {
        let mut steps: Vec<f64> = self
            .lines
            .windows(2)
            .map(|pair| pair[1].baseline - pair[0].baseline)
            .collect();
        if steps.is_empty() {
            return None;
        }
        steps.sort_by(|a, b| compare(*a, *b));
        Some(steps[steps.len() / 2])
    }
}

fn dominant_size<'a, 'b: 'a>(runs: impl Iterator<Item = &'a Run<'b>>) -> f64 {
    let mut weights: Vec<(f64, usize)> = Vec::new();
    for run in runs {
        let size = (run.size * 10.0).round() / 10.0;
        let weight = run.weight().max(1);
        match weights.iter_mut().find(|(known, _)| *known == size) {
            Some((_, total)) => *total += weight,
            None => weights.push((size, weight)),
        }
    }
    weights
        .into_iter()
        .max_by(|a, b| a.1.cmp(&b.1))
        .map(|(size, _)| size)
        .unwrap_or(1.0)
}

/// Lines into paragraphs.
fn group_lines<'a>(
    lines: Vec<Line<'a>>,
    pitches: &[(f64, f64)],
    rules: &[PdfCanvasBounds],
) -> Vec<Draft<'a>> {
    let mut drafts: Vec<Draft<'a>> = Vec::new();
    for line in lines {
        if line.marker {
            drafts.push(Draft {
                lines: vec![line],
                marker: true,
            });
            continue;
        }
        // A line that follows a bullet opens a new list item, even when the
        // items are set as tightly as the lines inside them.
        let mut best: Option<(usize, f64)> = None;
        if !line.after_marker {
            for (index, draft) in drafts.iter().enumerate() {
                if draft.marker {
                    continue;
                }
                let last = draft.lines.last().expect("a draft always has a line");
                let size = draft.size();
                let step = line.baseline - last.baseline;
                if step < 0.75 * size.min(line.size) {
                    continue;
                }
                if !continues_paragraph(last, &line, size, step) {
                    continue;
                }
                let ratio = line.size / size;
                if !(0.85..=1.18).contains(&ratio) {
                    continue;
                }
                match draft.pitch() {
                    // A paragraph's own spacing is the best evidence of what a
                    // line break inside it looks like.
                    Some(pitch) => {
                        if (step - pitch).abs() > 0.2 * size {
                            continue;
                        }
                    }
                    None => {
                        let pitch = pitch_for(pitches, size).unwrap_or(1.2 * size);
                        if step > pitch * 1.12 + 0.5 {
                            continue;
                        }
                    }
                }
                let (left, right) = (draft.left(), draft.right());
                if !overlaps(line.left, line.right, left, right, size) {
                    continue;
                }
                let column = right.max(line.right) - left.min(line.left);
                let separated = rules.iter().any(|rule| {
                    let between = rule.height <= RULE_THICKNESS
                        && rule.top >= last.baseline
                        && rule.bottom() <= line.top + 0.3 * size
                        && rule.right() > left.max(line.left)
                        && rule.left < right.min(line.right);
                    // An underline sits just under the baseline and runs only
                    // as far as the words it marks. A rule between paragraphs
                    // or a cell border stands clear of the text, or spans the
                    // whole column.
                    between
                        && (rule.top > last.baseline + 0.35 * size || rule.width >= 0.9 * column)
                });
                if separated {
                    continue;
                }
                if best.is_none_or(|(_, closest)| step < closest) {
                    best = Some((index, step));
                }
            }
        }
        match best {
            Some((index, _)) => drafts[index].lines.push(line),
            None => drafts.push(Draft {
                lines: vec![line],
                marker: false,
            }),
        }
    }
    drafts
}

/// A draft into a block. `hard_breaks[i]` is how many explicit line breaks
/// come before line `i`; zero means the line continues the one above.
fn finish(
    page_index: u32,
    draft: Draft<'_>,
    pitches: &[(f64, f64)],
    hard_breaks: &[usize],
) -> PdfTextBlock {
    let runs: Vec<Run<'_>> = draft
        .lines
        .iter()
        .flat_map(|line| line.runs.iter().copied())
        .collect();
    let font_size = draft.size();
    let line_height = draft
        .pitch()
        .or_else(|| pitch_for(pitches, font_size))
        .unwrap_or(font_size * 1.2);
    let (alignment, first_line_indent) = alignment(&draft.lines, font_size);
    // Which joins between the lines were broken on purpose. Only a block read
    // from geometry needs deciding: a frame remembers its own breaks.
    let deliberate = if hard_breaks.is_empty() {
        deliberate_breaks(&draft.lines, alignment, draft.left(), draft.right())
    } else {
        Vec::new()
    };

    let mut text = String::new();
    let mut ids: Vec<u32> = Vec::new();
    let mut lines = Vec::with_capacity(draft.lines.len());
    for (index, line) in draft.lines.iter().enumerate() {
        let (line_text, line_ids) = line.styled_text();
        let kept = line_text.trim_end().chars().count();
        let trimmed: String = line_text.chars().take(kept).collect();
        if !text.is_empty() {
            let breaks = hard_breaks.get(index).copied().unwrap_or(0);
            let joiner = ids.last().copied().unwrap_or_default();
            if breaks > 0 {
                for _ in 0..breaks {
                    text.push('\n');
                    ids.push(joiner);
                }
            } else if deliberate.get(index).copied().unwrap_or(false) {
                text.push('\n');
                ids.push(joiner);
            } else {
                // A line ending in a hyphen before a lowercase letter was broken
                // inside a word; everything else was broken at a space.
                let hyphenated = text.ends_with('-')
                    && !text.ends_with(" -")
                    && trimmed.chars().next().is_some_and(char::is_lowercase);
                if !hyphenated
                    && !text.ends_with(char::is_whitespace)
                    && !trimmed.starts_with(char::is_whitespace)
                {
                    text.push(' ');
                    ids.push(joiner);
                }
            }
        }
        text.push_str(&trimmed);
        ids.extend_from_slice(&line_ids[..kept]);
        lines.push(PdfTextBlockLine {
            bounds: line.bounds(),
            baseline: line.baseline,
            element_ids: line.runs.iter().map(|run| run.element.id).collect(),
            text: trimmed,
        });
    }
    let leading = text
        .chars()
        .take_while(|c| c.is_whitespace() && *c != '\n')
        .count();
    let total = text.chars().count();
    let trailing = text
        .chars()
        .rev()
        .take_while(|c| c.is_whitespace() && *c != '\n')
        .count();
    let length = total.saturating_sub(leading + trailing);
    let text: String = text.chars().skip(leading).take(length).collect();
    let char_elements = ids
        .get(leading..leading + length)
        .map(<[u32]>::to_vec)
        .unwrap_or_default();

    let left = draft.left();
    let right = draft.right();
    let top = draft
        .lines
        .iter()
        .map(|line| line.top)
        .fold(f64::INFINITY, f64::min);
    let bottom = draft
        .lines
        .iter()
        .map(|line| line.bottom)
        .fold(f64::NEG_INFINITY, f64::max);

    let refusal = runs.iter().any(|run| run.element.locked).then(|| {
        "some of this text is drawn inside a form used in more than one place, so rewriting it here would change every other copy"
            .to_string()
    });

    PdfTextBlock {
        id: runs.iter().map(|run| run.element.id).min().unwrap_or(0),
        page_index,
        bounds: PdfCanvasBounds {
            left,
            top,
            width: (right - left).max(0.0),
            height: (bottom - top).max(0.0),
        },
        text,
        element_ids: runs.iter().map(|run| run.element.id).collect(),
        lines,
        font_name: dominant(
            runs.iter()
                .map(|run| (run.element.font_name.clone(), run.weight())),
        ),
        font_size,
        color: dominant(runs.iter().map(|run| (run.element.color, run.weight()))),
        line_height,
        alignment,
        first_line_indent,
        list_marker: draft.marker,
        bold: false,
        italic: false,
        serif: false,
        monospace: false,
        refusal,
        char_elements,
    }
}

/// For each line, whether the line before it was ended on purpose.
///
/// Text wraps when the next word will not fit, so a line that stops short of
/// the column with room enough for the next line's first word was broken
/// deliberately — an address, bank details, a name over a title. The widest
/// line leaves no room to judge by, so a block whose other breaks are mostly
/// deliberate is taken to be a list of lines throughout: rewriting it must not
/// run its lines together.
fn deliberate_breaks(
    lines: &[Line<'_>],
    alignment: PdfTextAlignment,
    left: f64,
    right: f64,
) -> Vec<bool> {
    let mut breaks = vec![false; lines.len()];
    if lines.len() < 2 {
        return breaks;
    }
    // Text set against the right margin is set a line at a time — a name over
    // a second name, an account over a bank, a total over its tax. Nobody
    // wraps a paragraph ragged on the left, so every line of it stands alone,
    // and rewriting one must not pull a word up onto the line above.
    if alignment == PdfTextAlignment::Right {
        breaks.iter_mut().skip(1).for_each(|broken| *broken = true);
        return breaks;
    }
    for index in 1..lines.len() {
        let above = &lines[index - 1];
        let below = &lines[index];
        let room = match alignment {
            PdfTextAlignment::Right => above.left - left,
            PdfTextAlignment::Center => (right - left) - above.width(),
            PdfTextAlignment::Left | PdfTextAlignment::Justify => right - above.right,
        };
        let size = above.size.max(below.size);
        breaks[index] = first_word_width(below) + 0.25 * size < room - 0.1 * size
            || starts_with_label(&below.text());
    }
    let joins = lines.len() - 1;
    let deliberate = breaks.iter().filter(|broken| **broken).count();
    if deliberate * 2 >= joins {
        breaks.iter_mut().skip(1).for_each(|broken| *broken = true);
    }
    breaks
}

/// Whether a line opens with a short label — "Account no:", "Sort code:",
/// "SWIFT:" — which starts the next fact of a list, and is not how a wrapped
/// sentence carries on. Lines of nearly one length leave no room to judge a
/// break by; the label still says it.
fn starts_with_label(text: &str) -> bool {
    let words: Vec<&str> = text.split_whitespace().take(3).collect();
    let Some(at) = words
        .iter()
        .position(|word| word.ends_with(':') && word.chars().count() > 1)
    else {
        return false;
    };
    words[..=at]
        .iter()
        .map(|word| word.chars().count() + 1)
        .sum::<usize>()
        <= 24
}

/// How wide the first word of a line is.
fn first_word_width(line: &Line<'_>) -> f64 {
    let mut end = line.left;
    let mut previous: Option<Run<'_>> = None;
    for run in &line.runs {
        if let Some(prior) = previous {
            if run.left - prior.right > prior.size.max(run.size) * 0.2 {
                break;
            }
        }
        let text = run.text();
        let leading = text.chars().take_while(|c| c.is_whitespace()).count();
        let rest: String = text.chars().skip(leading).collect();
        if rest.is_empty() {
            if previous.is_some() {
                break;
            }
            continue;
        }
        if let Some(word) = rest.split_whitespace().next() {
            if word.chars().count() < rest.chars().count() {
                // The word ends inside this run: take its share of the run.
                let glyphs = text.chars().count().max(1) as f64;
                let share = (leading + word.chars().count()) as f64 / glyphs;
                end = run.left + (run.right - run.left) * share;
                break;
            }
        }
        end = run.right;
        previous = Some(*run);
    }
    (end - line.left).max(0.0)
}

/// The value most of the text carries.
fn dominant<T: PartialEq>(values: impl Iterator<Item = (Option<T>, usize)>) -> Option<T> {
    let mut totals: Vec<(Option<T>, usize)> = Vec::new();
    for (value, weight) in values {
        let weight = weight.max(1);
        match totals.iter_mut().find(|(known, _)| *known == value) {
            Some((_, total)) => *total += weight,
            None => totals.push((value, weight)),
        }
    }
    totals
        .into_iter()
        .max_by(|a, b| a.1.cmp(&b.1))
        .and_then(|(value, _)| value)
}

fn alignment(lines: &[Line<'_>], size: f64) -> (PdfTextAlignment, f64) {
    if lines.len() < 2 {
        return (PdfTextAlignment::Left, 0.0);
    }
    let tolerance = 0.6 * size;
    let left = lines
        .iter()
        .map(|line| line.left)
        .fold(f64::INFINITY, f64::min);
    let right = lines
        .iter()
        .map(|line| line.right)
        .fold(f64::NEG_INFINITY, f64::max);
    // Every line ending at one edge while they start in different places is
    // right-aligned text, not a first-line indent: a name over an account
    // number set against the right reads as both otherwise.
    let all_right = lines
        .iter()
        .all(|line| (right - line.right).abs() <= tolerance);
    let all_left = lines
        .iter()
        .all(|line| (line.left - left).abs() <= tolerance);
    if all_right && !all_left {
        return (PdfTextAlignment::Right, 0.0);
    }
    // Centred lines read the same way: a name under a signature's caption is a
    // shorter first line and a longer second, which is also what an indent
    // looks like.
    let centres = lines.iter().map(|line| (line.left + line.right) / 2.0);
    let centre_spread =
        centres.clone().fold(f64::NEG_INFINITY, f64::max) - centres.fold(f64::INFINITY, f64::min);
    if centre_spread <= tolerance && !all_left && !all_right {
        return (PdfTextAlignment::Center, 0.0);
    }
    let body_left = lines[1..]
        .iter()
        .all(|line| (line.left - left).abs() <= tolerance);
    let indent = lines[0].left - left;
    let left_aligned = body_left && indent <= 8.0 * size;
    let indent = if left_aligned && indent > tolerance {
        indent
    } else {
        0.0
    };

    // The last line of a justified paragraph is set ragged, so it proves
    // nothing; and with fewer than two full lines, a ragged paragraph whose
    // first line happens to be its longest would pass for justified.
    let full = &lines[..lines.len() - 1];
    // Short stacked labels — a chart legend, a column of amounts — share both
    // edges without being justified. Justification is a property of running
    // text, so the lines have to be long enough to have been stretched.
    let justified = full.len() >= 2
        && full
            .iter()
            .all(|line| (right - line.right).abs() <= tolerance && line.width() >= 12.0 * size);
    if left_aligned && justified {
        return (PdfTextAlignment::Justify, indent);
    }
    if left_aligned {
        return (PdfTextAlignment::Left, indent);
    }
    if lines
        .iter()
        .all(|line| (right - line.right).abs() <= tolerance)
    {
        return (PdfTextAlignment::Right, 0.0);
    }
    let centers: Vec<f64> = lines
        .iter()
        .map(|line| (line.left + line.right) / 2.0)
        .collect();
    let spread = centers.iter().copied().fold(f64::NEG_INFINITY, f64::max)
        - centers.iter().copied().fold(f64::INFINITY, f64::min);
    if spread <= tolerance {
        return (PdfTextAlignment::Center, 0.0);
    }
    (PdfTextAlignment::Left, 0.0)
}

/// The left margin running text keeps on this page.
/// Where the page's left margin is, read off the text that sits against it.
///
/// Only text set to the left says anything about it. A centred title and a
/// right-aligned date start wherever their own length put them, so reading a
/// margin off one of those is circular: on a page whose only text *is* the
/// title, it reports that title's own left edge and then refuses to let the
/// title grow past it. A page with no left-aligned text to go on gets the
/// conventional inch instead of a number derived from the thing being asked
/// about.
pub(crate) fn page_margin(page_width: f64, blocks: &[PdfTextBlock]) -> f64 {
    margin_from(page_width, blocks.iter())
}

/// [`page_margin`] over any set of blocks: on a page being read, the blocks
/// already rewritten as well as the ones just detected.
fn margin_from<'b>(page_width: f64, blocks: impl Iterator<Item = &'b PdfTextBlock>) -> f64 {
    const CONVENTIONAL_MARGIN: f64 = 72.0;
    let evidence = blocks
        .filter(|block| !block.list_marker)
        .filter(|block| {
            matches!(
                block.alignment,
                PdfTextAlignment::Left | PdfTextAlignment::Justify
            )
        })
        .map(|block| block.bounds.left)
        .fold(f64::INFINITY, f64::min);
    let margin = if evidence.is_finite() {
        evidence
    } else {
        CONVENTIONAL_MARGIN
    };
    margin.clamp(18.0, (page_width / 4.0).max(18.0))
}

/// Decide how a one-line block is aligned, which its own lines cannot say.
///
/// A title centred on the page and a date set against the right margin both
/// look like one left-aligned line. Treating them as left-aligned is what makes
/// a retyped title slide off-centre, so the page decides instead: centred on
/// the page and clear of the margin is centred; ending at the right margin and
/// starting past the middle is right-aligned.
fn align_single_lines(page_width: f64, margin: f64, blocks: &mut [PdfTextBlock]) {
    for block in blocks.iter_mut() {
        if block.lines.len() != 1 || block.list_marker || block.alignment != PdfTextAlignment::Left
        {
            continue;
        }
        let size = block.font_size;
        let center = block.bounds.left + block.bounds.width / 2.0;
        let right = block.bounds.right();
        if (center - page_width / 2.0).abs() <= page_width * 0.02
            && block.bounds.left > margin + size
        {
            block.alignment = PdfTextAlignment::Center;
        } else if (right - (page_width - margin)).abs() <= size
            && block.bounds.left > page_width / 2.0
        {
            block.alignment = PdfTextAlignment::Right;
        }
    }
}

/// Decide how one-line cells in a column are aligned, from the cells above
/// and below them.
///
/// One line cannot say how it is aligned, and against the page it only says
/// so at the margins. Inside a table the column says it: prices whose right
/// edges line up are right-aligned whatever their lengths, and quantities that
/// share a centre are centred. Left as left-aligned, a longer price retyped
/// into a right-aligned column grows into the column beside it.
///
/// Blocks a rewrite has already set — `settled` — are cells of the column as
/// much as any other, and count as evidence; their own alignment is their
/// frame's and is not decided here. Left out, retyping one cell changed how
/// the untouched cell above it was aligned.
fn align_columns(blocks: &mut [PdfTextBlock], settled: &[PdfTextBlock]) {
    let decisions: Vec<Option<PdfTextAlignment>> = blocks
        .iter()
        .enumerate()
        .map(|(index, block)| {
            if block.lines.len() != 1 || block.list_marker || block.refusal.is_some() {
                return None;
            }
            let tolerance = (0.08 * block.font_size).max(0.75);
            let (left, right) = (block.bounds.left, block.bounds.right());
            let centre = (left + right) / 2.0;
            let (mut lefts, mut rights, mut centres) = (0usize, 0usize, 0usize);
            let others = blocks
                .iter()
                .enumerate()
                .filter(|(other_index, _)| *other_index != index)
                .map(|(_, other)| other)
                .chain(settled);
            for other in others {
                if other.lines.len() != 1 || other.list_marker {
                    continue;
                }
                let ratio = other.font_size / block.font_size.max(0.1);
                // Same column: overlapping across, same kind of type, another row.
                if !(0.8..=1.25).contains(&ratio)
                    || (other.bounds.top - block.bounds.top).abs() < 0.5 * block.font_size
                    || other.bounds.right() < left
                    || other.bounds.left > right
                {
                    continue;
                }
                let same_left = (other.bounds.left - left).abs() <= tolerance;
                let same_right = (other.bounds.right() - right).abs() <= tolerance;
                let other_centre = (other.bounds.left + other.bounds.right()) / 2.0;
                // The same extent says nothing about alignment.
                if same_left && same_right {
                    continue;
                }
                if same_left {
                    lefts += 1;
                } else if same_right {
                    rights += 1;
                } else if (other_centre - centre).abs() <= tolerance {
                    centres += 1;
                }
            }
            if rights > lefts && rights >= centres && rights > 0 {
                Some(PdfTextAlignment::Right)
            } else if centres > lefts && centres > rights {
                Some(PdfTextAlignment::Center)
            } else if lefts > rights && lefts > centres {
                Some(PdfTextAlignment::Left)
            } else {
                None
            }
        })
        .collect();
    for (block, decision) in blocks.iter_mut().zip(decisions) {
        if let Some(alignment) = decision {
            block.alignment = alignment;
        }
    }
}

/// Whether a stored frame still describes the runs that name it.
fn frame_fits(frame: &PdfTextFrame, elements: &[&PdfCanvasElement]) -> bool {
    let slack = elements
        .iter()
        .map(|element| run_size(element))
        .fold(0.0, f64::max)
        + 1.0;
    frame.width > 0.0
        && frame.line_height > 0.0
        && elements.iter().all(|element| {
            element.bounds.left >= frame.left - slack
                && element.bounds.right() <= frame.left + frame.width + slack
                && element_baseline(element) >= frame.baseline - slack
        })
}

/// A block Titan rewrote, gathered by its frame rather than by geometry.
fn framed_block(
    page_index: u32,
    frame: &PdfTextFrame,
    elements: &[&PdfCanvasElement],
) -> PdfTextBlock {
    let mut by_line: BTreeMap<u32, Vec<Run<'_>>> = BTreeMap::new();
    for element in elements {
        by_line
            .entry(element.line_index.unwrap_or(0))
            .or_default()
            .push(Run::new(element));
    }
    let mut hard_breaks = Vec::with_capacity(by_line.len());
    let mut lines = Vec::with_capacity(by_line.len());
    let mut previous: Option<u32> = None;
    for (number, mut runs) in by_line {
        // Explicit breaks between the last line that has runs and this one —
        // counting blank lines, which have no runs of their own.
        let breaks = frame
            .hard_breaks
            .iter()
            .filter(|line| previous.is_none_or(|before| **line > before) && **line <= number)
            .count();
        hard_breaks.push(if previous.is_none() { 0 } else { breaks });
        previous = Some(number);
        runs.sort_by(|a, b| compare(a.left, b.left));
        lines.push(Line::new(runs));
    }
    let draft = Draft {
        lines,
        marker: false,
    };
    let mut block = finish(page_index, draft, &[], &hard_breaks);
    let left = frame.left.min(block.bounds.left);
    let right = (frame.left + frame.width).max(block.bounds.right());
    block.bounds.left = left;
    block.bounds.width = right - left;
    block.alignment = frame.alignment;
    block.first_line_indent = frame.first_line_indent;
    block.line_height = frame.line_height;
    block
}

fn rotated_block(page_index: u32, element: &PdfCanvasElement) -> PdfTextBlock {
    let size = run_size(element);
    let text = element.text.clone().unwrap_or_default();
    PdfTextBlock {
        id: element.id,
        page_index,
        bounds: element.bounds,
        text: text.clone(),
        element_ids: vec![element.id],
        lines: vec![PdfTextBlockLine {
            bounds: element.bounds,
            baseline: element_baseline(element),
            element_ids: vec![element.id],
            text: text.clone(),
        }],
        font_name: element.font_name.clone(),
        font_size: size,
        color: element.color,
        line_height: size * 1.2,
        alignment: PdfTextAlignment::Left,
        first_line_indent: 0.0,
        list_marker: false,
        bold: false,
        italic: false,
        serif: false,
        monospace: false,
        refusal: Some(
            "rotated text is not laid out in lines across the page, so it is edited one run at a time"
                .to_string(),
        ),
        char_elements: std::iter::repeat_n(element.id, text.chars().count()).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::is_list_marker;

    #[test]
    fn list_markers_are_told_apart_from_short_words() {
        for marker in ["\u{2022}", "-", "1.", "12)", "(a)", "b.", "iv.", "\u{2013}"] {
            assert!(is_list_marker(marker), "{marker:?} is a list marker");
        }
        for word in ["a", "Hi.", "word", "1", "2026", "ok)", "..."] {
            assert!(!is_list_marker(word), "{word:?} is not a list marker");
        }
    }
}
