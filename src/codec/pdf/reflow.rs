//! Setting text in a frame, the way a word processor does.
//!
//! A PDF stores every glyph at a fixed position, so once text is written there
//! is nothing to re-wrap. Rewriting a paragraph therefore means laying its new
//! text out from scratch: breaking it into lines that fit the frame, and
//! placing every word on those lines. This module does that and nothing else.
//! It learns widths only through the callback it is handed, so it neither
//! knows nor cares which font a character will be drawn in.
//!
//! Words are placed one by one rather than as whole lines. That is what makes
//! justification exact: the stretch goes between words, never into the
//! glyphs, and it means a space is never drawn at all, so a subset font that
//! holds no space glyph needs no stand-in for one.

use super::blocks::PdfTextAlignment;

/// Where and how a block's lines are set, in display coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Frame {
    pub left: f64,
    /// The first line's baseline. Later lines step down by `line_height`.
    pub baseline: f64,
    pub width: f64,
    pub line_height: f64,
    pub alignment: PdfTextAlignment,
    pub first_line_indent: f64,
}

/// A word, or the part of a word drawn in one style, at its place on a line.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Piece {
    pub x: f64,
    pub width: f64,
    pub text: String,
    pub style: usize,
    /// The spaces typed between this piece's word and the next word on its
    /// line, when this piece ends the word; empty otherwise. A space is never
    /// drawn, so this is the only record of how many there were.
    pub spaces_after: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LaidLine {
    pub baseline: f64,
    /// The line starts a paragraph the text broke explicitly, rather than
    /// continuing one that wrapped. Never set on the first line.
    pub hard_break: bool,
    pub pieces: Vec<Piece>,
}

/// Lay `chars`, each with the index of its style, out in `frame`.
///
/// `advance(style, character)` is the character's advance in points. A line
/// break in the text starts a new paragraph; a paragraph with no words still
/// takes a line, so blank lines survive.
#[cfg(test)]
pub(crate) fn lay_out(
    chars: &[(char, usize)],
    frame: Frame,
    advance: &dyn Fn(usize, char) -> f64,
) -> Vec<LaidLine> {
    lay_out_with(chars, frame, advance, &|_| 0.0)
}

/// [`lay_out`], for type set with space after every letter.
///
/// `trailing(style)` is how much of a character's advance in that style is
/// space after its glyph: letter spacing. After the last letter of a line
/// that space is not ink, so a line is measured without it: a centred title
/// stays centred on its letters, and a line that fits without it fits.
pub(crate) fn lay_out_with(
    chars: &[(char, usize)],
    frame: Frame,
    advance: &dyn Fn(usize, char) -> f64,
    trailing: &dyn Fn(usize) -> f64,
) -> Vec<LaidLine> {
    let mut out = Vec::new();
    for (paragraph_index, paragraph) in chars.split(|(character, _)| *character == '\n').enumerate()
    {
        let words = words(paragraph, advance, trailing);
        let rows = break_rows(&words, frame);
        if rows.is_empty() {
            out.push(LaidLine {
                baseline: frame.baseline + out.len() as f64 * frame.line_height,
                hard_break: paragraph_index > 0,
                pieces: Vec::new(),
            });
            continue;
        }
        let last_row = rows.len() - 1;
        for (row_index, row) in rows.into_iter().enumerate() {
            let pieces = place(&words[row], frame, row_index == 0, row_index == last_row);
            out.push(LaidLine {
                baseline: frame.baseline + out.len() as f64 * frame.line_height,
                hard_break: paragraph_index > 0 && row_index == 0,
                pieces,
            });
        }
    }
    out
}

#[derive(Debug)]
struct Word {
    /// The spaces before this word, as a width and as typed.
    space_before: f64,
    space_text: String,
    width: f64,
    /// The part of `width` that is space after the word's last glyph.
    trailing: f64,
    pieces: Vec<Piece>,
}

fn words(
    chars: &[(char, usize)],
    advance: &dyn Fn(usize, char) -> f64,
    trailing: &dyn Fn(usize) -> f64,
) -> Vec<Word> {
    let mut out: Vec<Word> = Vec::new();
    let mut current: Option<Word> = None;
    let mut pending_space = 0.0;
    let mut pending_text = String::new();
    for &(character, style) in chars {
        if character.is_whitespace() {
            if let Some(word) = current.take() {
                out.push(word);
            }
            let space = advance(style, ' ');
            pending_space += if character == '\t' {
                space * 4.0
            } else {
                space
            };
            pending_text.push(character);
            continue;
        }
        if current.is_none() {
            current = Some(Word {
                space_before: pending_space,
                space_text: std::mem::take(&mut pending_text),
                width: 0.0,
                trailing: 0.0,
                pieces: Vec::new(),
            });
            pending_space = 0.0;
        }
        let word = current.as_mut().expect("a word was just started");
        let width = advance(style, character);
        word.trailing = trailing(style).clamp(0.0, width.max(0.0));
        match word.pieces.last_mut() {
            Some(piece) if piece.style == style => {
                piece.text.push(character);
                piece.width += width;
            }
            _ => word.pieces.push(Piece {
                x: 0.0,
                width,
                text: character.to_string(),
                style,
                spaces_after: String::new(),
            }),
        }
        word.width += width;
    }
    if let Some(word) = current.take() {
        out.push(word);
    }
    out
}

/// Greedy line breaking: as many words as fit, then the next line.
///
/// A word wider than the whole frame gets a line to itself and overflows it,
/// rather than being split mid-word into letters nobody asked to separate.
fn break_rows(words: &[Word], frame: Frame) -> Vec<std::ops::Range<usize>> {
    let mut rows = Vec::new();
    let mut start = 0usize;
    let mut used = 0.0;
    for (index, word) in words.iter().enumerate() {
        let first_row = rows.is_empty();
        // A negative indent hangs the first line out to the left, which makes
        // it wider than the rest rather than narrower. Only a caller can ask
        // for one: an indent read off a page is a positive step in or nothing.
        let available = frame.width
            - if first_row {
                frame.first_line_indent
            } else {
                0.0
            };
        // Spaces carried over a break vanish; a paragraph's own leading
        // spaces are the user's and stay.
        let gap = if index == start && !first_row {
            0.0
        } else {
            word.space_before
        };
        if index > start && used + gap + word.width - word.trailing > available + 0.01 {
            rows.push(start..index);
            start = index;
            used = word.width;
        } else {
            used += gap + word.width;
        }
    }
    if start < words.len() {
        rows.push(start..words.len());
    }
    rows
}

fn place(words: &[Word], frame: Frame, first_row: bool, last_row: bool) -> Vec<Piece> {
    let indent = if first_row {
        frame.first_line_indent
    } else {
        0.0
    };
    let gaps: Vec<f64> = words
        .iter()
        .enumerate()
        .map(|(index, word)| match index {
            0 if first_row => word.space_before,
            0 => 0.0,
            _ => word.space_before,
        })
        .collect();
    let content = words.iter().map(|word| word.width).sum::<f64>() + gaps.iter().sum::<f64>()
        - words.last().map_or(0.0, |word| word.trailing);
    let available = frame.width - indent;
    let slack = (available - content).max(0.0);
    // Justification widens every space typed between the words, as a
    // typesetter does: a double space opens twice as far as a single one.
    let spaces: Vec<f64> = words
        .iter()
        .enumerate()
        .map(|(index, word)| match index {
            0 => 0.0,
            _ => word.space_text.chars().count().max(1) as f64,
        })
        .collect();
    let space_count: f64 = spaces.iter().sum();
    let (start, stretch) = match frame.alignment {
        PdfTextAlignment::Left => (indent, 0.0),
        PdfTextAlignment::Right => (indent + slack, 0.0),
        PdfTextAlignment::Center => (indent + slack / 2.0, 0.0),
        // The last line of a justified paragraph is set ragged, as every
        // typesetter does; stretching it would open huge gaps in a short line.
        PdfTextAlignment::Justify if last_row || words.len() < 2 => (indent, 0.0),
        PdfTextAlignment::Justify => (indent, slack / space_count.max(1.0)),
    };

    let mut out = Vec::new();
    let mut x = frame.left + start;
    for (index, word) in words.iter().enumerate() {
        x += gaps[index] + stretch * spaces[index];
        let last = word.pieces.len().saturating_sub(1);
        for (at, piece) in word.pieces.iter().enumerate() {
            out.push(Piece {
                x,
                width: piece.width,
                text: piece.text.clone(),
                style: piece.style,
                spaces_after: match words.get(index + 1) {
                    Some(next) if at == last => next.space_text.clone(),
                    _ => String::new(),
                },
            });
            x += piece.width;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{lay_out, lay_out_with, Frame};
    use crate::codec::pdf::blocks::PdfTextAlignment;

    fn chars(text: &str) -> Vec<(char, usize)> {
        text.chars().map(|character| (character, 0)).collect()
    }

    /// Every character ten points wide, spaces included.
    fn fixed(_: usize, _: char) -> f64 {
        10.0
    }

    fn frame(alignment: PdfTextAlignment) -> Frame {
        Frame {
            left: 50.0,
            baseline: 100.0,
            width: 100.0,
            line_height: 12.0,
            alignment,
            first_line_indent: 0.0,
        }
    }

    fn words_of(line: &super::LaidLine) -> Vec<(f64, &str)> {
        line.pieces
            .iter()
            .map(|piece| (piece.x, piece.text.as_str()))
            .collect()
    }

    #[test]
    fn text_wraps_at_the_frame_edge() {
        let lines = lay_out(
            &chars("aaaa bbbb cccc"),
            frame(PdfTextAlignment::Left),
            &fixed,
        );
        assert_eq!(lines.len(), 2);
        assert_eq!(words_of(&lines[0]), vec![(50.0, "aaaa"), (100.0, "bbbb")]);
        assert_eq!(words_of(&lines[1]), vec![(50.0, "cccc")]);
        assert_eq!(lines[1].baseline, 112.0);
        assert!(!lines[1].hard_break);
    }

    #[test]
    fn justified_lines_stretch_between_words_but_the_last_line_does_not() {
        let lines = lay_out(
            &chars("aaaa bbbb cccc"),
            frame(PdfTextAlignment::Justify),
            &fixed,
        );
        // 90 points of content in 100: the ten left over go into the one gap.
        assert_eq!(words_of(&lines[0]), vec![(50.0, "aaaa"), (110.0, "bbbb")]);
        assert_eq!(words_of(&lines[1]), vec![(50.0, "cccc")]);
    }

    #[test]
    fn justification_widens_a_double_space_twice_as_much() {
        let mut wide = frame(PdfTextAlignment::Justify);
        wide.width = 111.0;
        let lines = lay_out(&chars("aa bb  cc dd"), wide, &fixed);
        // 90 points of content in 111: twenty-one over three typed spaces.
        assert_eq!(
            words_of(&lines[0]),
            vec![(50.0, "aa"), (87.0, "bb"), (141.0, "cc")]
        );
        assert_eq!(words_of(&lines[1]), vec![(50.0, "dd")]);
    }

    #[test]
    fn letter_spacing_after_a_line_is_not_measured_with_it() {
        // Each letter ten wide, four of it space after the glyph: "ab"
        // centred measures sixteen, not twenty.
        let centred = lay_out_with(
            &chars("ab"),
            frame(PdfTextAlignment::Center),
            &fixed,
            &|_| 4.0,
        );
        assert_eq!(words_of(&centred[0]), vec![(92.0, "ab")]);
        // And a word that fits but for that space still fits.
        let mut narrow = frame(PdfTextAlignment::Left);
        narrow.width = 36.0;
        let fits = lay_out_with(&chars("ab c"), narrow, &fixed, &|_| 4.0);
        assert_eq!(fits.len(), 1, "{fits:?}");
    }

    #[test]
    fn centred_and_right_aligned_lines_share_out_the_slack() {
        let centred = lay_out(&chars("ab"), frame(PdfTextAlignment::Center), &fixed);
        assert_eq!(words_of(&centred[0]), vec![(90.0, "ab")]);
        let right = lay_out(&chars("ab"), frame(PdfTextAlignment::Right), &fixed);
        assert_eq!(words_of(&right[0]), vec![(130.0, "ab")]);
    }

    #[test]
    fn a_line_break_starts_a_paragraph_and_a_blank_line_is_kept() {
        let lines = lay_out(&chars("one\n\ntwo"), frame(PdfTextAlignment::Left), &fixed);
        assert_eq!(lines.len(), 3);
        assert!(lines[1].pieces.is_empty());
        assert!(lines[1].hard_break && lines[2].hard_break);
        assert_eq!(lines[2].baseline, 124.0);
    }

    #[test]
    fn a_style_change_inside_a_word_splits_it_into_pieces_that_abut() {
        let styled = vec![('a', 0), ('b', 1), (' ', 1), ('c', 1)];
        let lines = lay_out(&styled, frame(PdfTextAlignment::Left), &fixed);
        assert_eq!(
            lines[0]
                .pieces
                .iter()
                .map(|piece| (piece.x, piece.text.as_str(), piece.style))
                .collect::<Vec<_>>(),
            vec![(50.0, "a", 0), (60.0, "b", 1), (80.0, "c", 1)]
        );
    }

    #[test]
    fn a_first_line_indent_narrows_only_the_first_line() {
        let mut indented = frame(PdfTextAlignment::Left);
        indented.first_line_indent = 20.0;
        let lines = lay_out(&chars("aaaa bbbb cccc"), indented, &fixed);
        assert_eq!(words_of(&lines[0]), vec![(70.0, "aaaa")]);
        assert_eq!(words_of(&lines[1]), vec![(50.0, "bbbb"), (100.0, "cccc")]);
    }

    #[test]
    fn a_negative_indent_hangs_the_first_line_out_to_the_left() {
        let plain = frame(PdfTextAlignment::Left);
        let mut hanging = plain;
        hanging.first_line_indent = -20.0;
        let lines = lay_out(&chars("aaaa bbbb cccc"), hanging, &fixed);
        // The first line starts left of the frame and has that much more room,
        // the way a list item's marker hangs beside its text.
        assert_eq!(words_of(&lines[0])[0].0, plain.left - 20.0);
        assert!(
            words_of(&lines[0]).len()
                >= words_of(&lay_out(&chars("aaaa bbbb cccc"), plain, &fixed)[0]).len(),
            "a wider first line fits at least as much: {:?}",
            words_of(&lines[0])
        );
        // Every line after it sits at the frame's own edge.
        for line in &lines[1..] {
            assert_eq!(words_of(line)[0].0, plain.left);
        }
    }
}
