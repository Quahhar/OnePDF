//! Bridge surface for search, line operations, analysis and windowed reads.
//!
//! Split out from [`super::document`] purely for readability: the same rules
//! apply: no logic here, offsets are UTF-16 code units, and everything narrows
//! to 32-bit so Dart sees `int` rather than `BigInt`.

use flutter_rust_bridge_macros::frb;

use crate::core::document;
use crate::core::encoding::{Charset, LineEnding as CoreLineEnding};
use crate::core::operations::{CaseTransform as CoreCase, SortOptions as CoreSortOptions};
use crate::core::search::SearchQuery as CoreQuery;

use super::document::TitanLineEnding;

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TitanSearchQuery {
    pub pattern: String,
    /// Interpret `pattern` as a regular expression.
    pub regex: bool,
    pub case_sensitive: bool,
    pub whole_word: bool,
}

impl From<TitanSearchQuery> for CoreQuery {
    fn from(q: TitanSearchQuery) -> Self {
        CoreQuery {
            pattern: q.pattern,
            regex: q.regex,
            case_sensitive: q.case_sensitive,
            whole_word: q.whole_word,
        }
    }
}

/// A match, as UTF-16 offsets: directly usable as a Dart `TextSelection`.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub struct TitanMatch {
    pub start: u32,
    pub end: u32,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub struct TitanSortOptions {
    pub ascending: bool,
    pub case_sensitive: bool,
    pub dedupe: bool,
    /// Order embedded numbers by value, so `file2` precedes `file10`.
    pub numeric: bool,
}

impl From<TitanSortOptions> for CoreSortOptions {
    fn from(o: TitanSortOptions) -> Self {
        CoreSortOptions {
            ascending: o.ascending,
            case_sensitive: o.case_sensitive,
            dedupe: o.dedupe,
            numeric: o.numeric,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub enum TitanCase {
    Upper,
    Lower,
    Title,
    Sentence,
    Toggle,
}

impl From<TitanCase> for CoreCase {
    fn from(c: TitanCase) -> Self {
        match c {
            TitanCase::Upper => CoreCase::Upper,
            TitanCase::Lower => CoreCase::Lower,
            TitanCase::Title => CoreCase::Title,
            TitanCase::Sentence => CoreCase::Sentence,
            TitanCase::Toggle => CoreCase::Toggle,
        }
    }
}

/// Charsets Titan can save as.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub enum TitanCharset {
    Utf8,
    Utf16Le,
    Utf16Be,
}

impl From<TitanCharset> for Charset {
    fn from(c: TitanCharset) -> Self {
        match c {
            TitanCharset::Utf8 => Charset::Utf8,
            TitanCharset::Utf16Le => Charset::Utf16Le,
            TitanCharset::Utf16Be => Charset::Utf16Be,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub struct TitanStatistics {
    pub words: u32,
    pub characters: u32,
    pub characters_no_spaces: u32,
    pub lines: u32,
    pub paragraphs: u32,
    pub sentences: u32,
    pub reading_minutes: u32,
}

/// UTF-16 offsets bounding a line, excluding its terminator.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub struct TitanLineBounds {
    pub start: u32,
    pub end: u32,
}

fn clamp32(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

// ---------------------------------------------------------------------------
// Search
// ---------------------------------------------------------------------------

/// Every match in document order. `limit` caps the result set so a broad
/// pattern over a large log cannot allocate millions of ranges.
#[frb(sync)]
pub fn find_all(
    id: u32,
    query: TitanSearchQuery,
    limit: Option<u32>,
) -> Result<Vec<TitanMatch>, String> {
    let q: CoreQuery = query.into();
    document::with_document(id, |d| d.find_all(&q, limit.map(|l| l as usize)))
        .map_err(|e| e.to_string())?
        .map(|hits| {
            hits.into_iter()
                .map(|m| TitanMatch {
                    start: clamp32(m.start),
                    end: clamp32(m.end),
                })
                .collect()
        })
        .map_err(|e| e.to_string())
}

#[frb(sync)]
pub fn count_matches(id: u32, query: TitanSearchQuery) -> Result<u32, String> {
    let q: CoreQuery = query.into();
    document::with_document(id, |d| d.count_matches(&q))
        .map_err(|e| e.to_string())?
        .map(clamp32)
        .map_err(|e| e.to_string())
}

#[frb(sync)]
pub fn find_next(
    id: u32,
    query: TitanSearchQuery,
    from: u32,
    wrap: bool,
) -> Result<Option<TitanMatch>, String> {
    let q: CoreQuery = query.into();
    document::with_document(id, |d| d.find_next(&q, from as usize, wrap))
        .map_err(|e| e.to_string())?
        .map(|hit| {
            hit.map(|m| TitanMatch {
                start: clamp32(m.start),
                end: clamp32(m.end),
            })
        })
        .map_err(|e| e.to_string())
}

#[frb(sync)]
pub fn find_prev(
    id: u32,
    query: TitanSearchQuery,
    before: u32,
    wrap: bool,
) -> Result<Option<TitanMatch>, String> {
    let q: CoreQuery = query.into();
    document::with_document(id, |d| d.find_prev(&q, before as usize, wrap))
        .map_err(|e| e.to_string())?
        .map(|hit| {
            hit.map(|m| TitanMatch {
                start: clamp32(m.start),
                end: clamp32(m.end),
            })
        })
        .map_err(|e| e.to_string())
}

/// Replace every match as a single undoable step. Returns how many were
/// replaced. In regex mode the replacement supports `$1` / `${name}`.
pub fn replace_all(id: u32, query: TitanSearchQuery, replacement: String) -> Result<u32, String> {
    let q: CoreQuery = query.into();
    document::with_document_mut(id, |d| d.replace_all(&q, &replacement))
        .map_err(|e| e.to_string())?
        .map(clamp32)
        .map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Line operations: line indices are 0-based, ranges half-open `[from, to)`
// ---------------------------------------------------------------------------

macro_rules! line_op {
    ($name:ident, $method:ident) => {
        #[frb(sync)]
        pub fn $name(id: u32, from: u32, to: u32) -> Result<u32, String> {
            document::with_document_mut(id, |d| d.$method(from as usize, to as usize))
                .map_err(|e| e.to_string())?
                .map(|o| o.revision as u32)
                .map_err(|e| e.to_string())
        }
    };
}

line_op!(duplicate_lines, duplicate_lines);
line_op!(delete_lines, delete_lines);

#[frb(sync)]
pub fn sort_lines(id: u32, from: u32, to: u32, options: TitanSortOptions) -> Result<u32, String> {
    let opts: CoreSortOptions = options.into();
    document::with_document_mut(id, |d| d.sort_lines(from as usize, to as usize, opts))
        .map_err(|e| e.to_string())?
        .map(|o| o.revision as u32)
        .map_err(|e| e.to_string())
}

/// Move lines `[from, to)` by `delta` lines. Out-of-range moves are a no-op
/// rather than a clamp: doing something other than what was asked is worse
/// than doing nothing.
#[frb(sync)]
pub fn move_lines(id: u32, from: u32, to: u32, delta: i32) -> Result<u32, String> {
    document::with_document_mut(id, |d| {
        d.move_lines(from as usize, to as usize, delta as isize)
    })
    .map_err(|e| e.to_string())?
    .map(|o| o.revision as u32)
    .map_err(|e| e.to_string())
}

#[frb(sync)]
pub fn join_lines(id: u32, from: u32, to: u32, separator: String) -> Result<u32, String> {
    document::with_document_mut(id, |d| d.join_lines(from as usize, to as usize, &separator))
        .map_err(|e| e.to_string())?
        .map(|o| o.revision as u32)
        .map_err(|e| e.to_string())
}

#[frb(sync)]
pub fn indent_lines(id: u32, from: u32, to: u32, unit: String) -> Result<u32, String> {
    document::with_document_mut(id, |d| d.indent_lines(from as usize, to as usize, &unit))
        .map_err(|e| e.to_string())?
        .map(|o| o.revision as u32)
        .map_err(|e| e.to_string())
}

#[frb(sync)]
pub fn outdent_lines(id: u32, from: u32, to: u32, unit: String) -> Result<u32, String> {
    document::with_document_mut(id, |d| d.outdent_lines(from as usize, to as usize, &unit))
        .map_err(|e| e.to_string())?
        .map(|o| o.revision as u32)
        .map_err(|e| e.to_string())
}

#[frb(sync)]
pub fn trim_trailing_whitespace(id: u32) -> Result<u32, String> {
    document::with_document_mut(id, |d| d.trim_trailing_whitespace())
        .map_err(|e| e.to_string())?
        .map(|o| o.revision as u32)
        .map_err(|e| e.to_string())
}

#[frb(sync)]
pub fn transform_case_range(id: u32, start: u32, end: u32, kind: TitanCase) -> Result<u32, String> {
    let k: CoreCase = kind.into();
    document::with_document_mut(id, |d| {
        d.transform_case_range(start as usize, end as usize, k)
    })
    .map_err(|e| e.to_string())?
    .map(|o| o.revision as u32)
    .map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Conversion
// ---------------------------------------------------------------------------

/// Rewrite every line terminator. Explicit and undoable: Titan never
/// normalises silently on save.
#[frb(sync)]
pub fn normalize_line_endings(id: u32, target: TitanLineEnding) -> Result<u32, String> {
    let core = match target {
        TitanLineEnding::Lf => CoreLineEnding::Lf,
        TitanLineEnding::CrLf => CoreLineEnding::CrLf,
        TitanLineEnding::Cr => CoreLineEnding::Cr,
        // "Mixed"/"None" are observations, not targets; treat as LF.
        TitanLineEnding::Mixed | TitanLineEnding::None => CoreLineEnding::Lf,
    };
    document::with_document_mut(id, |d| d.normalize_line_endings(core))
        .map_err(|e| e.to_string())?
        .map(|o| o.revision as u32)
        .map_err(|e| e.to_string())
}

/// Change the charset used on the next save (the "Save as UTF-8" action).
#[frb(sync)]
pub fn set_encoding(id: u32, charset: TitanCharset, bom: bool) -> Result<(), String> {
    document::with_document_mut(id, |d| d.set_encoding(charset.into(), bom))
        .map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Reads and analysis
// ---------------------------------------------------------------------------

/// Read lines `[from, to)`. This is the call a viewport renderer uses instead
/// of `fullText`, and what keeps large documents affordable.
#[frb(sync)]
pub fn lines_text(id: u32, from: u32, to: u32) -> Result<String, String> {
    document::with_document(id, |d| d.lines_text(from as usize, to as usize))
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[frb(sync)]
pub fn line_text(id: u32, line: u32) -> Result<String, String> {
    document::with_document(id, |d| d.line_text(line as usize))
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// Offsets bounding a line: the basis of go-to-line.
#[frb(sync)]
pub fn line_bounds(id: u32, line: u32) -> Result<TitanLineBounds, String> {
    document::with_document(id, |d| d.line_bounds(line as usize))
        .map_err(|e| e.to_string())?
        .map(|(start, end)| TitanLineBounds {
            start: clamp32(start),
            end: clamp32(end),
        })
        .map_err(|e| e.to_string())
}

#[frb(sync)]
pub fn line_of_offset(id: u32, offset: u32) -> Result<u32, String> {
    document::with_document(id, |d| d.line_of_offset(offset as usize))
        .map_err(|e| e.to_string())?
        .map(clamp32)
        .map_err(|e| e.to_string())
}

#[frb(sync)]
pub fn line_count(id: u32) -> Result<u32, String> {
    document::with_document(id, |d| clamp32(d.line_count())).map_err(|e| e.to_string())
}

#[frb(sync)]
pub fn statistics(id: u32) -> Result<TitanStatistics, String> {
    document::with_document(id, |d| {
        let s = d.statistics();
        TitanStatistics {
            words: clamp32(s.words),
            characters: clamp32(s.characters),
            characters_no_spaces: clamp32(s.characters_no_spaces),
            lines: clamp32(s.lines),
            paragraphs: clamp32(s.paragraphs),
            sentences: clamp32(s.sentences),
            reading_minutes: clamp32(s.reading_minutes),
        }
    })
    .map_err(|e| e.to_string())
}
