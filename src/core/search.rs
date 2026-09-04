//! Find and replace.
//!
//! Both literal and regex searching go through the `regex` crate — literal
//! patterns are simply escaped first. That keeps one code path for
//! case-insensitivity, whole-word matching and offset mapping, and inherits the
//! crate's linear-time guarantee: a user cannot hang the editor by typing a
//! pathological pattern like `(a+)+b`, which a backtracking engine would choke
//! on.
//!
//! All offsets in and out are UTF-16 code units, as everywhere on this
//! boundary. `regex` reports byte offsets, so [`Utf16Mapper`] converts — in a
//! single forward pass over the text rather than re-scanning per match.

use regex::Regex;

use super::error::{CoreError, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchQuery {
    pub pattern: String,
    /// Treat `pattern` as a regular expression rather than literal text.
    pub regex: bool,
    pub case_sensitive: bool,
    /// Require word boundaries either side of the match.
    pub whole_word: bool,
}

impl SearchQuery {
    pub fn literal(pattern: impl Into<String>) -> Self {
        Self {
            pattern: pattern.into(),
            regex: false,
            case_sensitive: true,
            whole_word: false,
        }
    }

    /// Build the compiled matcher this query describes.
    pub fn compile(&self) -> Result<Regex> {
        if self.pattern.is_empty() {
            return Err(CoreError::BadPattern("pattern is empty".to_string()));
        }

        let body = if self.regex {
            self.pattern.clone()
        } else {
            regex::escape(&self.pattern)
        };

        // Wrap *after* escaping so a literal search for "cat" does not match
        // inside "concatenate" when whole-word is on.
        let body = if self.whole_word {
            format!(r"\b(?:{body})\b")
        } else {
            body
        };

        let full = if self.case_sensitive {
            body
        } else {
            format!("(?i){body}")
        };

        Regex::new(&full).map_err(|e| CoreError::BadPattern(e.to_string()))
    }
}

/// A match, in UTF-16 code units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Match {
    pub start: usize,
    pub end: usize,
}

/// Converts ascending byte offsets to UTF-16 offsets in one pass.
///
/// Matches arrive in order, so the cursor only ever moves forward; converting
/// each offset independently would make find-all quadratic on large documents.
struct Utf16Mapper<'a> {
    text: &'a str,
    byte_cursor: usize,
    utf16_cursor: usize,
}

impl<'a> Utf16Mapper<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            text,
            byte_cursor: 0,
            utf16_cursor: 0,
        }
    }

    fn map(&mut self, byte_idx: usize) -> usize {
        debug_assert!(byte_idx >= self.byte_cursor, "offsets must ascend");
        let advanced = self.text[self.byte_cursor..byte_idx].encode_utf16().count();
        self.byte_cursor = byte_idx;
        self.utf16_cursor += advanced;
        self.utf16_cursor
    }
}

/// Every match, in document order.
///
/// `limit` caps the result set — a find-all over a huge log with a broad pattern
/// should not allocate millions of ranges before the UI can show the first.
pub fn find_all(text: &str, query: &SearchQuery, limit: Option<usize>) -> Result<Vec<Match>> {
    let re = query.compile()?;
    let mut mapper = Utf16Mapper::new(text);
    let mut out = Vec::new();

    for m in re.find_iter(text) {
        let start = mapper.map(m.start());
        let end = mapper.map(m.end());
        out.push(Match { start, end });
        if let Some(limit) = limit {
            if out.len() >= limit {
                break;
            }
        }
    }
    Ok(out)
}

pub fn count_matches(text: &str, query: &SearchQuery) -> Result<usize> {
    let re = query.compile()?;
    Ok(re.find_iter(text).count())
}

/// First match at or after `from`, optionally wrapping to the start.
pub fn find_next(
    text: &str,
    query: &SearchQuery,
    from_utf16: usize,
    wrap: bool,
) -> Result<Option<Match>> {
    let matches = find_all(text, query, None)?;
    if let Some(m) = matches.iter().find(|m| m.start >= from_utf16) {
        return Ok(Some(*m));
    }
    if wrap {
        return Ok(matches.first().copied());
    }
    Ok(None)
}

/// Last match ending at or before `before`, optionally wrapping to the end.
pub fn find_prev(
    text: &str,
    query: &SearchQuery,
    before_utf16: usize,
    wrap: bool,
) -> Result<Option<Match>> {
    let matches = find_all(text, query, None)?;
    if let Some(m) = matches.iter().rev().find(|m| m.end <= before_utf16) {
        return Ok(Some(*m));
    }
    if wrap {
        return Ok(matches.last().copied());
    }
    Ok(None)
}

/// A single replacement to apply: the range to remove and the text to put there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replacement {
    pub start: usize,
    pub end: usize,
    pub text: String,
}

/// Compute every replacement for `query`, resolving capture groups.
///
/// In regex mode `replacement` supports `$1` / `${name}` expansion, so
/// "swap these two columns" is one operation rather than a manual edit per line.
/// In literal mode the replacement is inserted verbatim — a user replacing
/// `cost` with `$5` means the characters `$5`.
///
/// Returned in **document order**; callers applying them to a buffer must work
/// backwards so earlier offsets stay valid.
pub fn compute_replacements(
    text: &str,
    query: &SearchQuery,
    replacement: &str,
) -> Result<Vec<Replacement>> {
    let re = query.compile()?;
    let mut mapper = Utf16Mapper::new(text);
    let mut out = Vec::new();

    for caps in re.captures_iter(text) {
        let m = caps.get(0).expect("capture group 0 always exists");
        let start = mapper.map(m.start());
        let end = mapper.map(m.end());

        let text_out = if query.regex {
            let mut expanded = String::new();
            caps.expand(replacement, &mut expanded);
            expanded
        } else {
            replacement.to_string()
        };

        out.push(Replacement {
            start,
            end,
            text: text_out,
        });
    }
    Ok(out)
}
