//! From readings to a page: words with boxes that fit their ink, lines in the
//! order they are read, and blocks: in exactly the shape the engine's
//! `applyPdfOcr` takes.
//!
//! A network reads a line as a sequence of characters, each at a rough place
//! along the line. Word boxes built from those places alone are off by up to
//! half a character, and the engine sizes, covers and keeps scanned words by
//! their boxes, so every edge is moved onto the ink: a word ends where its
//! ink ends and the gap before the next word begins.

use serde::{Deserialize, Serialize};
use unicode_bidi::BidiClass;
use unicode_linebreak::BreakClass;

use crate::geometry::{Point, Rect};
use crate::recognize::{LineCrop, ReadCharacter, Reading};

/// A box as fractions of the page image, as the engine takes it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrBox {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrWord {
    pub text: String,
    pub bounds: OcrBox,
    pub confidence: Option<f64>,
    pub language: Option<String>,
    pub rotation_degrees: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrLine {
    pub text: String,
    pub bounds: OcrBox,
    pub confidence: Option<f64>,
    pub language: Option<String>,
    pub rotation_degrees: Option<f64>,
    /// In reading order, each one's text found in `text` in that order with
    /// only whitespace between.
    pub words: Vec<OcrWord>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrBlock {
    pub bounds: OcrBox,
    pub lines: Vec<OcrLine>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrPageResult {
    pub page_index: u32,
    pub image_width: u32,
    pub image_height: u32,
    pub engine: String,
    pub script: Option<String>,
    pub blocks: Vec<OcrBlock>,
}

/// One recognised line, ready to be laid out.
pub struct LineInput<'a> {
    pub crop: &'a LineCrop,
    pub reading: &'a Reading,
    /// The language to report, when the recognizer knows it.
    pub language: Option<String>,
}

/// Lay out one page.
pub fn page(
    page_index: u32,
    image_width: u32,
    image_height: u32,
    engine: String,
    script: Option<String>,
    lines: &[LineInput<'_>],
) -> OcrPageResult {
    let size = (f64::from(image_width), f64::from(image_height));
    let laid_out: Vec<(Rect, OcrLine)> = lines.iter().filter_map(|input| line(input, size)).collect();
    OcrPageResult {
        page_index,
        image_width,
        image_height,
        engine,
        script,
        blocks: blocks(laid_out, size),
    }
}

/// A word before it is placed: its characters in the order read: the
/// reading's `[from, to)`, and the stretch of the crop they were read across.
struct Token<'a> {
    from: usize,
    to: usize,
    characters: &'a [ReadCharacter],
    start: f64,
    end: f64,
}

impl Token<'_> {
    fn text(&self) -> String {
        self.characters.iter().map(|c| c.text.as_str()).collect()
    }

    fn direction(&self) -> Direction {
        let mut direction = Direction::Neutral;
        for ch in self.characters.iter().flat_map(|c| c.text.chars()) {
            match unicode_bidi::bidi_class(ch) {
                BidiClass::R | BidiClass::AL => return Direction::Rtl,
                BidiClass::L => direction = Direction::Ltr,
                BidiClass::EN | BidiClass::AN if direction == Direction::Neutral => direction = Direction::Number,
                _ => {}
            }
        }
        direction
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Direction {
    /// Holds a left-to-right letter.
    Ltr,
    /// Holds a right-to-left letter.
    Rtl,
    /// Digits, without letters: read left to right, but a run of its own.
    Number,
    /// Neither: punctuation, symbols.
    Neutral,
}

/// Split what was read into words: at whitespace, and around every character
/// a line may break on either side of: ideographs and kana, where each
/// character is a word of its own.
fn tokens<'a>(characters: &'a [ReadCharacter]) -> Vec<Token<'a>> {
    let mut out = Vec::new();
    let mut start = None;
    let close = |out: &mut Vec<Token<'a>>, from: usize, to: usize| {
        if from < to {
            out.push(Token {
                from,
                to,
                characters: &characters[from..to],
                start: characters[from].start,
                end: characters[to - 1].end,
            });
        }
    };
    for (index, character) in characters.iter().enumerate() {
        if character.text.chars().all(char::is_whitespace) {
            if let Some(from) = start.take() {
                close(&mut out, from, index);
            }
            continue;
        }
        if stands_alone(&character.text) {
            if let Some(from) = start.take() {
                close(&mut out, from, index);
            }
            close(&mut out, index, index + 1);
            continue;
        }
        start.get_or_insert(index);
    }
    if let Some(from) = start {
        close(&mut out, from, characters.len());
    }
    out
}

fn stands_alone(text: &str) -> bool {
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(ch), None) => matches!(
            unicode_linebreak::break_property(ch as u32),
            BreakClass::Ideographic | BreakClass::ConditionalJapaneseStarter
        ),
        _ => false,
    }
}

/// Which pixels of a crop are ink.
struct Ink {
    width: usize,
    height: usize,
    ink: Vec<bool>,
}

impl Ink {
    /// Otsu's threshold on luma, with the paper taken to be whichever side the
    /// crop's border mostly falls on, so light text on a dark band reads too.
    fn of(crop: &LineCrop) -> Option<Ink> {
        let image = &crop.image;
        let (width, height) = (image.width as usize, image.height as usize);
        if width == 0 || height == 0 {
            return None;
        }
        let luma = image.luma();
        let threshold = otsu(&luma)?;
        let mut border_dark = 0usize;
        let mut border = 0usize;
        for y in 0..height {
            for x in 0..width {
                if y == 0 || x == 0 || y + 1 == height || x + 1 == width {
                    border += 1;
                    border_dark += usize::from(luma[y * width + x] <= threshold);
                }
            }
        }
        let paper_is_dark = border_dark * 2 > border;
        let ink = luma.iter().map(|&value| (value <= threshold) != paper_is_dark).collect();
        Some(Ink { width, height, ink })
    }

    fn at(&self, x: usize, y: usize) -> bool {
        self.ink[y * self.width + x]
    }

    /// The rows of the line's own type.
    ///
    /// Its body is the band of dense rows nearest the crop's middle: a
    /// detected line sits centred in its box, while the edges can catch the
    /// lines above and below. The band is widened over rows that carry ink,
    /// across gaps no taller than half the band: a dot, an accent or a mark
    /// below stays with its letters; a neighbouring line, further off, does
    /// not.
    fn text_rows(&self) -> Option<(usize, usize)> {
        let counts: Vec<usize> = (0..self.height)
            .map(|y| (0..self.width).filter(|&x| self.at(x, y)).count())
            .collect();
        let peak = counts.iter().copied().max()?;
        if peak == 0 {
            return None;
        }
        // Dense: at least a tenth of the densest row's ink.
        let dense = |row: usize| counts[row] * 10 >= peak;
        let mut bands: Vec<(usize, usize)> = Vec::new();
        for row in 0..self.height {
            if !dense(row) {
                continue;
            }
            match bands.last_mut() {
                Some((_, bottom)) if *bottom + 1 == row => *bottom = row,
                _ => bands.push((row, row)),
            }
        }
        let middle = self.height as f64 / 2.0;
        let (top, bottom) = bands.into_iter().min_by(|a, b| {
            let distance = |(top, bottom): (usize, usize)| ((top + bottom + 1) as f64 / 2.0 - middle).abs();
            distance(*a).total_cmp(&distance(*b))
        })?;
        let bridge = (bottom - top + 1).div_ceil(2);
        let widen = |mut edge: usize, step: isize| {
            let mut gap = 0usize;
            let mut row = edge as isize + step;
            while row >= 0 && (row as usize) < self.height && gap <= bridge {
                if counts[row as usize] > 0 {
                    edge = row as usize;
                    gap = 0;
                } else {
                    gap += 1;
                }
                row += step;
            }
            edge
        };
        Some((widen(top, -1), widen(bottom, 1)))
    }
}

/// Otsu's threshold, or `None` for an image of one shade.
fn otsu(luma: &[u8]) -> Option<u8> {
    let mut histogram = [0u64; 256];
    for &value in luma {
        histogram[value as usize] += 1;
    }
    let total = luma.len() as f64;
    let sum: f64 = histogram.iter().enumerate().map(|(value, &count)| value as f64 * count as f64).sum();
    let (mut below, mut below_sum) = (0.0f64, 0.0f64);
    let mut best: Option<(f64, u8)> = None;
    for (value, &count) in histogram.iter().enumerate() {
        below += count as f64;
        if below == 0.0 {
            continue;
        }
        let above = total - below;
        if above == 0.0 {
            break;
        }
        below_sum += value as f64 * count as f64;
        let mean_below = below_sum / below;
        let mean_above = (sum - below_sum) / above;
        let between = below * above * (mean_below - mean_above).powi(2);
        if best.is_none_or(|(score, _)| between > score) {
            best = Some((between, value as u8));
        }
    }
    best.map(|(_, value)| value)
}

/// A word's place in the crop, in crop pixels: columns `[left, right)`,
/// rows `[top, bottom)`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Span {
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
}

/// Where each token's ink is.
fn place(tokens: &[Token<'_>], ink: Option<&Ink>, crop_width: f64, crop_height: f64, step: f64) -> Vec<Span> {
    let fallback = |token: &Token<'_>| Span {
        left: token.start,
        right: token.end.max(token.start + 1.0).min(crop_width),
        top: 0.0,
        bottom: crop_height,
    };
    let Some(ink) = ink else {
        return tokens.iter().map(fallback).collect();
    };
    let Some((band_top, band_bottom)) = ink.text_rows() else {
        return tokens.iter().map(fallback).collect();
    };
    let column_ink: Vec<bool> = (0..ink.width)
        .map(|x| (band_top..=band_bottom).any(|y| ink.at(x, y)))
        .collect();
    let width = ink.width;
    let to_column = |value: f64| (value.round().max(0.0) as usize).min(width);

    // Boundaries between neighbours: the widest clean run of columns between
    // them (looking a step either side of where each was read), or the middle
    // of the two readings when the letters touch.
    let mut cuts: Vec<(usize, usize)> = Vec::with_capacity(tokens.len().saturating_sub(1));
    for pair in tokens.windows(2) {
        let from = to_column((pair[0].end - step).min(pair[1].start));
        let to = to_column((pair[1].start + step).max(pair[0].end));
        // Columns `[from, end)`; a clean run still open at `end` ends there.
        let end = (to + 1).min(width);
        let mut best: Option<(usize, usize)> = None;
        let mut widest = |start: usize, stop: usize| {
            if best.is_none_or(|(a, b)| stop - start > b - a) {
                best = Some((start, stop));
            }
        };
        let mut run_start = None;
        for (x, &inked) in column_ink.iter().enumerate().take(end).skip(from) {
            match (inked, run_start) {
                (false, None) => run_start = Some(x),
                (true, Some(start)) => {
                    widest(start, x);
                    run_start = None;
                }
                _ => {}
            }
        }
        if let Some(start) = run_start {
            widest(start, end);
        }
        let cut = best.unwrap_or_else(|| {
            let middle = to_column((pair[0].end + pair[1].start) / 2.0);
            (middle, middle)
        });
        cuts.push(cut);
    }

    tokens
        .iter()
        .enumerate()
        .map(|(index, token)| {
            let left_limit = match index {
                0 => to_column(token.start - step),
                _ => cuts[index - 1].1,
            };
            let right_limit = match cuts.get(index) {
                Some(cut) => cut.0,
                None => to_column(token.end + step),
            };
            let mut columns = (left_limit..right_limit).filter(|&x| column_ink[x]);
            let Some(mut left) = columns.next() else {
                return fallback(token);
            };
            let mut right = columns.next_back().unwrap_or(left);
            // A letter is read nearer its middle than its edge, so the line's
            // outer edges follow the ink on past the reading while it lasts:
            // a wide last letter is not cut off at its middle.
            if index == 0 {
                while left > 0 && column_ink[left - 1] {
                    left -= 1;
                }
            }
            if index + 1 == tokens.len() {
                while right + 1 < width && column_ink[right + 1] {
                    right += 1;
                }
            }
            let mut rows = (band_top..=band_bottom).filter(|&y| (left..=right).any(|x| ink.at(x, y)));
            let (top, bottom) = match rows.next() {
                Some(top) => (top, rows.next_back().unwrap_or(top)),
                None => (band_top, band_bottom),
            };
            Span {
                left: left as f64,
                right: (right + 1) as f64,
                top: top as f64,
                bottom: (bottom + 1) as f64,
            }
        })
        .collect()
}

/// Reading order for a line read left to right: as is, unless it holds
/// right-to-left text. Then the line reads from the right, and each
/// left-to-right run inside it keeps its own order. Words with letters form a
/// run together, and so does a neutral word between two of them; a number is
/// a run of its own, since numbers count as right-to-left when deciding where
/// what lies between them belongs (bidi rule N1).
fn reading_order(directions: &[Direction]) -> Vec<usize> {
    if !directions.contains(&Direction::Rtl) {
        return (0..directions.len()).collect();
    }
    let letters_on_both_sides = |i: usize| {
        let before = directions[..i].iter().rev().find(|d| **d != Direction::Neutral);
        let after = directions[i + 1..].iter().find(|d| **d != Direction::Neutral);
        before == Some(&Direction::Ltr) && after == Some(&Direction::Ltr)
    };
    let in_letter_run: Vec<bool> = (0..directions.len())
        .map(|i| match directions[i] {
            Direction::Ltr => true,
            Direction::Neutral => letters_on_both_sides(i),
            Direction::Rtl | Direction::Number => false,
        })
        .collect();
    let mut segments: Vec<Vec<usize>> = Vec::new();
    for index in 0..directions.len() {
        let joins = index > 0 && in_letter_run[index] && in_letter_run[index - 1];
        match segments.last_mut() {
            Some(segment) if joins => segment.push(index),
            _ => segments.push(vec![index]),
        }
    }
    segments.into_iter().rev().flatten().collect()
}

/// A right-to-left word's text in the order it is typed: its characters were
/// read left to right, so they are reversed, each bracket-like character
/// swapped for its mirror.
fn typed_text(token: &Token<'_>) -> String {
    token
        .characters
        .iter()
        .rev()
        .flat_map(|c| c.text.chars().rev())
        .map(|ch| unicode_bidi_mirroring::get_mirrored(ch).unwrap_or(ch))
        .collect()
}

fn normalized(rect: Rect, (width, height): (f64, f64)) -> Option<OcrBox> {
    let bounds = OcrBox {
        left: (rect.left / width).clamp(0.0, 1.0),
        top: (rect.top / height).clamp(0.0, 1.0),
        right: (rect.right / width).clamp(0.0, 1.0),
        bottom: (rect.bottom / height).clamp(0.0, 1.0),
    };
    (bounds.left < bounds.right && bounds.top < bounds.bottom).then_some(bounds)
}

fn line(input: &LineInput<'_>, size: (f64, f64)) -> Option<(Rect, OcrLine)> {
    let reading = input.reading;
    let tokens = tokens(&reading.characters);
    if tokens.is_empty() {
        return None;
    }
    let crop = input.crop;
    let (crop_width, crop_height) = (f64::from(crop.image.width), f64::from(crop.image.height));
    let ink = Ink::of(crop);
    let step = reading.pixels_per_step;
    let spans = place(&tokens, ink.as_ref(), crop_width, crop_height, step);

    // The line's slant, from its top edge in page pixels; clockwise is
    // positive, as on the phone.
    let origin = crop.page_point(0.0, 0.0);
    let along = crop.page_point(crop_width, 0.0);
    let rotation = (along.y - origin.y).atan2(along.x - origin.x).to_degrees();

    let directions: Vec<Direction> = tokens.iter().map(Token::direction).collect();
    let order = reading_order(&directions);

    let mut words = Vec::with_capacity(tokens.len());
    let mut text = String::new();
    let mut line_rect: Option<Rect> = None;
    let mut previous: Option<usize> = None;
    for index in order {
        let token = &tokens[index];
        let span = spans[index];
        let corners: Vec<Point> = [
            (span.left, span.top),
            (span.right, span.top),
            (span.right, span.bottom),
            (span.left, span.bottom),
        ]
        .iter()
        .map(|&(x, y)| crop.page_point(x, y))
        .collect();
        let rect = Rect::around(&corners);
        let Some(bounds) = normalized(rect, size) else { continue };
        let word_text = if directions[index] == Direction::Rtl {
            typed_text(token)
        } else {
            token.text()
        };
        // Words that were apart in the reading are apart in the text; a word
        // that stands alone (an ideograph) follows its neighbour directly.
        if let Some(previous) = previous {
            let (a, b) = (previous.min(index), previous.max(index));
            let spaced = reading.characters[tokens[a].to..tokens[b].from]
                .iter()
                .any(|c| c.text.chars().all(char::is_whitespace));
            if spaced {
                text.push(' ');
            }
        }
        text.push_str(&word_text);
        let confidence = token.characters.iter().map(|c| f64::from(c.probability)).sum::<f64>() / token.characters.len() as f64;
        words.push(OcrWord {
            text: word_text,
            bounds,
            confidence: Some(confidence),
            language: input.language.clone(),
            rotation_degrees: Some(rotation),
        });
        line_rect = Some(line_rect.map_or(rect, |r| r.union(rect)));
        previous = Some(index);
    }
    let line_rect = line_rect?;
    let bounds = normalized(line_rect, size)?;
    Some((
        line_rect,
        OcrLine {
            text,
            bounds,
            confidence: Some(f64::from(reading.score)),
            language: input.language.clone(),
            rotation_degrees: Some(rotation),
            words,
        },
    ))
}

/// Group lines into blocks: a line joins the block above it when it starts
/// close below that block's last line, overlaps it across, and is set at a
/// similar size.
fn blocks(mut lines: Vec<(Rect, OcrLine)>, size: (f64, f64)) -> Vec<OcrBlock> {
    lines.sort_by(|a, b| {
        let (ay, by) = ((a.0.top + a.0.bottom) / 2.0, (b.0.top + b.0.bottom) / 2.0);
        ay.total_cmp(&by).then(a.0.left.total_cmp(&b.0.left))
    });
    let mut groups: Vec<(Rect, Vec<(Rect, OcrLine)>)> = Vec::new();
    for (rect, line) in lines {
        let joins = groups.iter_mut().rev().find(|(_, members)| {
            let last = members.last().expect("a block has lines").0;
            let height = rect.height().min(last.height());
            let similar = rect.height().max(last.height()) <= 1.5 * height;
            let gap = rect.top - last.bottom;
            let overlap = rect.right.min(last.right) - rect.left.max(last.left);
            similar && gap >= -height / 2.0 && gap <= height && overlap > 0.5 * rect.width().min(last.width())
        });
        match joins {
            Some((bounds, members)) => {
                *bounds = bounds.union(rect);
                members.push((rect, line));
            }
            None => groups.push((rect, vec![(rect, line)])),
        }
    }
    groups.sort_by(|a, b| a.0.top.total_cmp(&b.0.top).then(a.0.left.total_cmp(&b.0.left)));
    groups
        .into_iter()
        .filter_map(|(rect, members)| {
            Some(OcrBlock {
                bounds: normalized(rect, size)?,
                lines: members.into_iter().map(|(_, line)| line).collect(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests;
