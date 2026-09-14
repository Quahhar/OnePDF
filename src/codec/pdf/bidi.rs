//! Right-to-left text, where the PDF side meets it.
//!
//! Hebrew, Arabic and the other right-to-left scripts are typed and stored in
//! logical order — the first letter first — and read from the right. A page
//! puts glyphs down from left to right, so text is turned into visual order
//! where it is drawn, and back into the order it was typed where a page is
//! read. The rules are the Unicode Bidirectional Algorithm's, from
//! `unicode-bidi`; nothing here names a script.

use std::borrow::Cow;

use unicode_bidi::{Level, ParagraphBidiInfo};

/// Whether anything in `text` runs right to left.
pub(crate) fn has_rtl(text: &str) -> bool {
    ParagraphBidiInfo::new(text, None).has_rtl()
}

/// Whether a paragraph of `text` runs right to left: it does when its first
/// strong character does.
pub(crate) fn paragraph_is_rtl(text: &str) -> bool {
    ParagraphBidiInfo::new(text, None).paragraph_level.is_rtl()
}

/// Each character's embedding level in a line of `text`, set in a paragraph
/// running right to left when `rtl`. An odd level runs right to left.
pub(crate) fn line_levels(text: &str, rtl: bool) -> Vec<u8> {
    let paragraph = if rtl { Level::rtl() } else { Level::ltr() };
    ParagraphBidiInfo::new(text, Some(paragraph))
        .reordered_levels_per_char(0..text.len())
        .into_iter()
        .map(|level| level.number())
        .collect()
}

/// `text` with its characters in the order a line shows them, left to right.
///
/// For text in one direction — which is what one run of a rewritten line holds
/// — this is its own inverse, so the same call takes a run read off a page
/// back into the order it was typed.
pub(crate) fn visual(text: &str) -> Cow<'_, str> {
    let info = ParagraphBidiInfo::new(text, None);
    if !info.has_rtl() {
        return Cow::Borrowed(text);
    }
    let levels = info.reordered_levels_per_char(0..text.len());
    let chars: Vec<char> = text.chars().collect();
    Cow::Owned(
        ParagraphBidiInfo::reorder_visual(&levels)
            .into_iter()
            .map(|index| chars[index])
            .collect(),
    )
}

/// Where each piece of one line goes once the line is put in the order it
/// reads.
///
/// `pieces` are `(x, width, level)` in the order they were typed, laid out
/// from the left in that order. Every maximal stretch at or above each odd
/// level, from the highest down, is mirrored in place — rule L2 of the
/// algorithm, applied to positions rather than to characters. The new `x` of
/// each piece is returned in the same order.
pub(crate) fn mirror_runs(pieces: &[(f64, f64, u8)]) -> Vec<f64> {
    let mut xs: Vec<f64> = pieces.iter().map(|(x, _, _)| *x).collect();
    let Some(highest) = pieces.iter().map(|(_, _, level)| *level).max() else {
        return xs;
    };
    let Some(lowest_odd) = pieces
        .iter()
        .map(|(_, _, level)| *level)
        .filter(|level| level % 2 == 1)
        .min()
    else {
        return xs;
    };
    for level in (lowest_odd..=highest).rev() {
        let mut start = 0;
        while start < pieces.len() {
            if pieces[start].2 < level {
                start += 1;
                continue;
            }
            let mut end = start;
            while end < pieces.len() && pieces[end].2 >= level {
                end += 1;
            }
            let left = (start..end).map(|i| xs[i]).fold(f64::INFINITY, f64::min);
            let right = (start..end)
                .map(|i| xs[i] + pieces[i].1)
                .fold(f64::NEG_INFINITY, f64::max);
            for i in start..end {
                xs[i] = left + right - (xs[i] + pieces[i].1);
            }
            start = end;
        }
    }
    xs
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALEF: char = '\u{05D0}';
    const BET: char = '\u{05D1}';
    const GIMEL: char = '\u{05D2}';

    #[test]
    fn left_to_right_text_is_left_alone() {
        assert!(!has_rtl("Total 500"));
        assert!(matches!(visual("Total 500"), Cow::Borrowed("Total 500")));
    }

    #[test]
    fn a_right_to_left_word_is_shown_last_letter_first() {
        let typed: String = [ALEF, BET, GIMEL].iter().collect();
        let shown: String = [GIMEL, BET, ALEF].iter().collect();
        assert_eq!(visual(&typed), shown);
        // And a run read off a page comes back as it was typed.
        assert_eq!(visual(&shown), typed);
    }

    #[test]
    fn a_paragraph_takes_its_direction_from_its_first_strong_letter() {
        assert!(!paragraph_is_rtl("500 Total"));
        assert!(paragraph_is_rtl(&format!("500 {ALEF}{BET}")));
    }

    #[test]
    fn levels_are_per_character() {
        let text = format!("A {ALEF}{BET}");
        let levels = line_levels(&text, false);
        assert_eq!(levels.len(), text.chars().count());
        assert_eq!(levels[0], 0);
        assert_eq!(levels[2] % 2, 1);
    }

    #[test]
    fn a_right_to_left_stretch_is_mirrored_in_place() {
        // Three abutting pieces 10 wide from x = 0; the last two run right to
        // left, so they swap places and the first stays put.
        let xs = mirror_runs(&[(0.0, 10.0, 0), (10.0, 10.0, 1), (20.0, 10.0, 1)]);
        assert_eq!(xs, vec![0.0, 20.0, 10.0]);
    }

    #[test]
    fn a_number_inside_right_to_left_text_keeps_its_own_order() {
        // Right-to-left paragraph: a word (level 1), a space (1), a number (2).
        // The whole line mirrors, then the number mirrors back within itself,
        // so the number ends on the left and the word on the right.
        let xs = mirror_runs(&[(0.0, 30.0, 1), (30.0, 5.0, 1), (35.0, 30.0, 2)]);
        assert_eq!(xs, vec![35.0, 30.0, 0.0]);
    }
}
