//! Redacting part of a run of text.
//!
//! A run is one string a page shows, and it is often a whole line: a box drawn
//! over a phone number covers only some of its letters. This takes the covered
//! letters' codes out of the string and puts a `TJ` gap of exactly their
//! width where they were. Every letter left keeps its place, and the covered
//! ones are gone from the file rather than hidden.
//!
//! A letter goes when the box hides a real part of it: at least
//! [`LETTER_WIDTH_SHARE`] of its width and [`LETTER_HEIGHT_SHARE`] of its
//! height. A box drawn over one line always reaches a little into the lines
//! above and below, and producers kern letters into each other's boxes; a
//! letter grazed like that is still there to read, and taking it out would
//! leave a visible hole beside the box. A letter is measured by the canvas's
//! own geometry ([`text_run_bounds`]).

use std::collections::HashMap;

use super::canvas::{text_run_bounds, PdfCanvasBounds};
use super::content::Operation;
use super::edit::{pdf_number, text_advance_for_codes};
use super::font::Font;
use super::object::{write_literal_string, Object};
use super::page::Page;
use super::text::TextItem;
use crate::core::error::{CoreError, Result};

/// How much of a letter's width a box has to cover for the letter to go.
const LETTER_WIDTH_SHARE: f64 = 0.3;

/// How much of a letter's height (ascent and descent) a box has to cover. A
/// box reaching only into the descenders of the line above leaves it.
const LETTER_HEIGHT_SHARE: f64 = 0.4;

/// Whether `region` hides enough of `letter` that the letter has to go.
pub(crate) fn hides(region: PdfCanvasBounds, letter: PdfCanvasBounds) -> bool {
    let across = letter.right().min(region.right()) - letter.left.max(region.left);
    let down = letter.bottom().min(region.bottom()) - letter.top.max(region.top);
    let across_enough = if letter.width < 1e-6 {
        letter.left > region.left && letter.left < region.right()
    } else {
        across >= LETTER_WIDTH_SHARE * letter.width
    };
    let down_enough = if letter.height < 1e-6 {
        letter.top > region.top && letter.top < region.bottom()
    } else {
        down >= LETTER_HEIGHT_SHARE * letter.height
    };
    across > -1e-9 && down > -1e-9 && across_enough && down_enough
}

/// What replaces the string `bytes` of `item`: the letters the regions hide
/// become gaps of their width. `None` when no letter is hidden, or when the
/// run cannot be measured letter by letter.
pub(crate) fn without_hidden_letters(
    page: &Page,
    item: &TextItem,
    font: &Font,
    bytes: &[u8],
    regions: &[PdfCanvasBounds],
) -> Option<Vec<u8>> {
    let advances = advances(item, font, bytes)?;
    let hidden = hidden(page, item, &advances, regions);
    if !hidden.contains(&true) {
        return None;
    }
    let codes = font.codes(bytes);
    Some(gaps_for(item, font, &codes, &advances, &hidden))
}

/// What the letters of `bytes` the regions hide read as, spaces left out.
/// `None` when the run cannot be measured letter by letter.
pub(crate) fn hidden_text(
    page: &Page,
    item: &TextItem,
    font: &Font,
    bytes: &[u8],
    regions: &[PdfCanvasBounds],
) -> Option<String> {
    let advances = advances(item, font, bytes)?;
    let hidden = hidden(page, item, &advances, regions);
    Some(
        font.codes(bytes)
            .iter()
            .zip(hidden)
            .filter(|(_, hidden)| *hidden)
            .map(|(code, _)| font.decode(*code))
            .filter(|letter| !letter.trim().is_empty())
            .collect(),
    )
}

/// For each letter, whether a region hides it.
fn hidden(page: &Page, item: &TextItem, advances: &[f64], regions: &[PdfCanvasBounds]) -> Vec<bool> {
    let total: f64 = advances.iter().sum();
    let mut reached = 0.0;
    advances
        .iter()
        .map(|advance| {
            let from = reached / total;
            reached += advance;
            let letter = text_run_bounds(page, item, from, reached / total);
            regions.iter().any(|region| hides(*region, letter))
        })
        .collect()
}

/// What replaces the string `bytes` of `item` when every letter of it goes:
/// one gap as wide as the run.
pub(crate) fn without_any_letters(item: &TextItem, font: &Font, bytes: &[u8]) -> Option<Vec<u8>> {
    let advances = advances(item, font, bytes)?;
    let codes = font.codes(bytes);
    Some(gaps_for(item, font, &codes, &advances, &vec![true; advances.len()]))
}

/// Whether `item`'s letters can be placed one by one.
pub(crate) fn measurable(item: &TextItem, font: &Font, bytes: &[u8]) -> bool {
    advances(item, font, bytes).is_some()
}

/// Whether `region` could hide any letter of a run in `bounds`: it reaches
/// across some of the run and down enough of it.
pub(crate) fn may_hide_letters(region: PdfCanvasBounds, bounds: PdfCanvasBounds) -> bool {
    let across = bounds.right().min(region.right()) - bounds.left.max(region.left);
    let down = bounds.bottom().min(region.bottom()) - bounds.top.max(region.top);
    across > 0.01 && down >= LETTER_HEIGHT_SHARE * bounds.height.max(1e-6)
}

/// Each code's advance, or `None` when they cannot place letters: a run
/// with no width, or whose widths do not add up to what the page drew.
fn advances(item: &TextItem, font: &Font, bytes: &[u8]) -> Option<Vec<f64>> {
    if item.adjustment_scale.abs() < f64::EPSILON {
        return None;
    }
    let advances: Vec<f64> = font
        .codes(bytes)
        .iter()
        .map(|code| text_advance_for_codes(font, item, &[*code]))
        .collect();
    let total: f64 = advances.iter().sum();
    (total > 0.0 && (total - item.text_advance).abs() <= 0.005 * total.abs().max(1.0)).then_some(advances)
}

/// Runs of kept letters as strings, runs of hidden ones as one gap each.
fn gaps_for(item: &TextItem, font: &Font, codes: &[u32], advances: &[f64], hidden: &[bool]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut index = 0;
    while index < codes.len() {
        let gone = hidden[index];
        let start = index;
        while index < codes.len() && hidden[index] == gone {
            index += 1;
        }
        if !out.is_empty() {
            out.push(b' ');
        }
        if gone {
            let width: f64 = advances[start..index].iter().sum();
            out.extend_from_slice(pdf_number(-width / item.adjustment_scale * 1000.0).as_bytes());
        } else {
            write_codes(font, &codes[start..index], &mut out);
        }
    }
    out
}

/// Codes written back as the string the font reads them from.
fn write_codes(font: &Font, codes: &[u32], out: &mut Vec<u8>) {
    if font.two_byte {
        out.push(b'<');
        for code in codes {
            out.extend_from_slice(format!("{:04X}", code & 0xFFFF).as_bytes());
        }
        out.push(b'>');
    } else {
        let bytes: Vec<u8> = codes.iter().map(|code| *code as u8).collect();
        write_literal_string(&bytes, out);
    }
}

/// The bytes of an operation's `index`th string, counting those inside a `TJ` array.
pub(crate) fn string_operand(operation: &Operation, index: usize) -> Option<Vec<u8>> {
    let mut strings = Vec::new();
    for operand in &operation.operands {
        match operand {
            Object::String(bytes, _) => strings.push(bytes),
            Object::Array(items) => {
                for item in items {
                    if let Object::String(bytes, _) = item {
                        strings.push(bytes);
                    }
                }
            }
            _ => {}
        }
    }
    strings.get(index).map(|bytes| bytes.to_vec())
}

/// The byte patches that write each listed string's replacement.
///
/// Inside a `TJ` array a replacement's strings and gaps are array items
/// already. The other three show one string, which cannot hold a gap, so they
/// become the `TJ` that draws the same thing: `'` moves to the next line first
/// and `"` sets its word and letter spacing first, as they did themselves.
pub(crate) fn string_patches(
    operations: &[Operation],
    strings: &HashMap<usize, HashMap<usize, Vec<u8>>>,
) -> Result<Vec<(usize, usize, Vec<u8>)>> {
    let mut patches = Vec::new();
    for (operation_index, replaced) in strings {
        let operation = operations.get(*operation_index).ok_or_else(|| {
            CoreError::Encode("a redacted string points outside its content stream".to_string())
        })?;
        if operation.operator == "TJ" {
            for (string_index, replacement) in replaced {
                let span = operation.string_spans.get(*string_index).ok_or_else(|| {
                    CoreError::Encode("a redacted string has no place in its array".to_string())
                })?;
                patches.push((span.0, span.1, replacement.clone()));
            }
            continue;
        }
        let replacement = replaced.get(&0).filter(|_| replaced.len() == 1).ok_or_else(|| {
            CoreError::Encode("a redacted string has no place in its operation".to_string())
        })?;
        let mut statement = match operation.operator.as_str() {
            "Tj" => Vec::new(),
            "'" => b"T* ".to_vec(),
            "\"" => {
                let (Some(word), Some(letter)) = (operation.number(0), operation.number(1)) else {
                    return Err(CoreError::Encode(
                        "a \" operation without its two spacings cannot be redacted".to_string(),
                    ));
                };
                format!("{} Tw {} Tc T* ", pdf_number(word), pdf_number(letter)).into_bytes()
            }
            other => {
                return Err(CoreError::Encode(format!(
                    "a redacted string resolved to a {other} operation, which does not show text"
                )))
            }
        };
        statement.push(b'[');
        statement.extend_from_slice(replacement);
        statement.extend_from_slice(b"] TJ");
        patches.push((operation.span.0, operation.span.1, statement));
    }
    Ok(patches)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(left: f64, top: f64, width: f64, height: f64) -> PdfCanvasBounds {
        PdfCanvasBounds { left, top, width, height }
    }

    #[test]
    fn a_letter_grazed_by_a_box_stays() {
        // Kerned into the next letter's box by 0.05 pt.
        assert!(!hides(bounds(62.28, 88.0, 31.4, 10.56), bounds(59.4, 88.0, 2.94, 10.56)));
        // Only the descenders of the line above are under the box.
        assert!(!hides(bounds(58.0, 84.0, 40.0, 18.0), bounds(58.0, 75.9, 4.0, 10.56)));
    }

    #[test]
    fn a_letter_mostly_under_a_box_goes() {
        assert!(hides(bounds(60.0, 88.0, 30.0, 10.56), bounds(58.0, 88.0, 4.0, 10.56)));
        assert!(hides(bounds(0.0, 0.0, 100.0, 100.0), bounds(10.0, 10.0, 0.0, 10.0)));
    }
}
