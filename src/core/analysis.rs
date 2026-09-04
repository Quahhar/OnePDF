//! Document statistics — the word-count panel.

/// Counts a user would recognise from Word's status bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TextStatistics {
    pub words: usize,
    pub characters: usize,
    pub characters_no_spaces: usize,
    pub lines: usize,
    /// Blocks separated by one or more blank lines.
    pub paragraphs: usize,
    pub sentences: usize,
    /// Estimated reading time at 200 words per minute, rounded up.
    pub reading_minutes: usize,
}

/// Average adult silent-reading speed for prose. A round number chosen for
/// predictability rather than false precision.
const WORDS_PER_MINUTE: usize = 200;

pub fn analyze(text: &str) -> TextStatistics {
    if text.is_empty() {
        return TextStatistics {
            lines: 1,
            ..Default::default()
        };
    }

    let characters = text.chars().count();
    let characters_no_spaces = text.chars().filter(|c| !c.is_whitespace()).count();

    // Whitespace splitting. This is right for Latin scripts and wrong for
    // Chinese/Japanese/Thai, which do not space-separate words — those need
    // dictionary segmentation, which belongs with the CJK work, not here.
    let words = text.split_whitespace().filter(|w| !w.is_empty()).count();

    let lines = text.lines().count().max(1);

    let paragraphs = text
        .split("\n\n")
        .filter(|block| !block.trim().is_empty())
        .count();

    let sentences = text
        .split(['.', '!', '?'])
        .filter(|s| !s.trim().is_empty())
        .count();

    let reading_minutes = words.div_ceil(WORDS_PER_MINUTE);

    TextStatistics {
        words,
        characters,
        characters_no_spaces,
        lines,
        paragraphs,
        sentences,
        reading_minutes,
    }
}
