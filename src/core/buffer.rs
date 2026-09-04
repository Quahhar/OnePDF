//! The text buffer.
//!
//! # Why offsets are UTF-16 code units
//!
//! Dart strings — and therefore every offset Flutter hands us out of a
//! `TextEditingValue` — are indexed in UTF-16 code units. Rust indexes by byte,
//! and `ropey` by `char` (Unicode scalar). Those three disagree the moment a
//! document contains an emoji, a CJK character, or anything outside the BMP.
//!
//! Rather than convert ad hoc at each call site and get it wrong somewhere, the
//! rule is: **every offset on this type's public surface is a UTF-16 code unit**,
//! matching Dart exactly. Conversion to `char` indices happens here and nowhere
//! else.

use ropey::Rope;

use super::error::{CoreError, Result};

#[derive(Debug, Clone, Default)]
pub struct TextBuffer {
    rope: Rope,
}

impl TextBuffer {
    pub fn from_text(text: &str) -> Self {
        Self {
            rope: Rope::from_str(text),
        }
    }

    /// Document length in UTF-16 code units (i.e. what Dart's `String.length`
    /// would report for the same text).
    pub fn len_utf16(&self) -> usize {
        self.rope.len_utf16_cu()
    }

    pub fn len_chars(&self) -> usize {
        self.rope.len_chars()
    }

    pub fn len_bytes(&self) -> usize {
        self.rope.len_bytes()
    }

    /// Number of lines. `ropey` counts a trailing break as opening a final
    /// empty line, which matches how editors display files.
    pub fn len_lines(&self) -> usize {
        self.rope.len_lines()
    }

    pub fn is_empty(&self) -> bool {
        self.rope.len_bytes() == 0
    }

    fn to_char_idx(&self, utf16_idx: usize) -> Result<usize> {
        let len = self.len_utf16();
        if utf16_idx > len {
            return Err(CoreError::OutOfBounds {
                start: utf16_idx,
                end: utf16_idx,
                len,
            });
        }
        Ok(self.rope.utf16_cu_to_char(utf16_idx))
    }

    fn check_range(&self, start: usize, end: usize) -> Result<(usize, usize)> {
        if start > end {
            return Err(CoreError::InvertedRange { start, end });
        }
        let len = self.len_utf16();
        if end > len {
            return Err(CoreError::OutOfBounds { start, end, len });
        }
        Ok((self.to_char_idx(start)?, self.to_char_idx(end)?))
    }

    /// Insert `text` at a UTF-16 offset.
    pub fn insert(&mut self, at_utf16: usize, text: &str) -> Result<()> {
        let at = self.to_char_idx(at_utf16)?;
        self.rope.insert(at, text);
        Ok(())
    }

    /// Remove a UTF-16 range, returning what was removed (needed for undo).
    pub fn remove(&mut self, start_utf16: usize, end_utf16: usize) -> Result<String> {
        let (start, end) = self.check_range(start_utf16, end_utf16)?;
        let removed = self.rope.slice(start..end).to_string();
        self.rope.remove(start..end);
        Ok(removed)
    }

    /// Read a UTF-16 range without modifying anything.
    pub fn slice(&self, start_utf16: usize, end_utf16: usize) -> Result<String> {
        let (start, end) = self.check_range(start_utf16, end_utf16)?;
        Ok(self.rope.slice(start..end).to_string())
    }

    /// Convert a char offset to UTF-16, for reporting edit positions back to Dart.
    pub fn char_to_utf16(&self, char_idx: usize) -> usize {
        self.rope.char_to_utf16_cu(char_idx)
    }

    pub fn text(&self) -> String {
        self.rope.to_string()
    }

    // -----------------------------------------------------------------------
    // Line addressing
    //
    // Everything line-oriented — go-to-line, sorting, windowed reads for the
    // Milestone-2 renderer — routes through these, so the "lines are 0-based,
    // offsets are UTF-16" convention is stated once.
    // -----------------------------------------------------------------------

    fn check_line(&self, line: usize) -> Result<()> {
        let count = self.len_lines();
        if line >= count {
            return Err(CoreError::NoSuchLine { line, count });
        }
        Ok(())
    }

    /// 0-based line containing a UTF-16 offset.
    pub fn utf16_to_line(&self, utf16_idx: usize) -> Result<usize> {
        let char_idx = self.to_char_idx(utf16_idx)?;
        Ok(self.rope.char_to_line(char_idx))
    }

    /// UTF-16 offset of the first character of `line`.
    pub fn line_start(&self, line: usize) -> Result<usize> {
        self.check_line(line)?;
        Ok(self.rope.char_to_utf16_cu(self.rope.line_to_char(line)))
    }

    /// UTF-16 offset of the end of `line`.
    ///
    /// With `include_break`, this is the start of the next line; without, it
    /// stops before the line terminator. The distinction matters constantly:
    /// deleting a line wants the break, transforming its text does not.
    pub fn line_end(&self, line: usize, include_break: bool) -> Result<usize> {
        self.check_line(line)?;
        let end_char = self.rope.line_to_char(line) + self.rope.line(line).len_chars();
        let mut end = self.rope.char_to_utf16_cu(end_char);
        if !include_break {
            let text = self.rope.line(line).to_string();
            let trimmed = text.trim_end_matches('\n').trim_end_matches('\r');
            let break_len = text.encode_utf16().count() - trimmed.encode_utf16().count();
            end -= break_len;
        }
        Ok(end)
    }

    /// Text of a single line, without its terminator.
    pub fn line_text(&self, line: usize) -> Result<String> {
        let start = self.line_start(line)?;
        let end = self.line_end(line, false)?;
        self.slice(start, end)
    }

    /// Read a half-open range of lines `[from, to)`.
    ///
    /// This is what makes large documents viable: the renderer asks for the
    /// visible window instead of pulling the whole document across the bridge.
    pub fn lines_text(&self, from: usize, to: usize) -> Result<String> {
        if from > to {
            return Err(CoreError::InvertedRange {
                start: from,
                end: to,
            });
        }
        let count = self.len_lines();
        if from >= count {
            return Ok(String::new());
        }
        let last = to.min(count) - 1;
        let start = self.line_start(from)?;
        // Include the final break only if the window does not end the document,
        // so a windowed read concatenates back into the original text.
        let end = self.line_end(last, last + 1 < count)?;
        self.slice(start, end)
    }
}

impl std::fmt::Display for TextBuffer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.rope)
    }
}
