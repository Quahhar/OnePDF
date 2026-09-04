//! Line and text transformations — the editor's Edit menu, as pure functions.
//!
//! Everything here takes text and returns text. Nothing touches a document, a
//! buffer or an undo stack, which means each transform is exhaustively testable
//! on its own and the document layer only has to decide *which range* to feed
//! in. That separation is why `document.rs` can express "sort the selected
//! lines" as one compound edit without re-implementing sorting.

/// Line ordering options for [`sort_lines`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SortOptions {
    pub ascending: bool,
    pub case_sensitive: bool,
    /// Drop repeated lines, keeping the first occurrence.
    pub dedupe: bool,
    /// Compare embedded numbers by value, so `item9` sorts before `item10`.
    pub numeric: bool,
}

impl Default for SortOptions {
    fn default() -> Self {
        Self {
            ascending: true,
            case_sensitive: true,
            dedupe: false,
            numeric: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaseTransform {
    Upper,
    Lower,
    /// Capitalise the first letter of every word.
    Title,
    /// Capitalise the first letter of every sentence.
    Sentence,
    /// Invert the case of each letter.
    Toggle,
}

pub fn sort_lines(lines: &[String], options: SortOptions) -> Vec<String> {
    let mut out: Vec<String> = lines.to_vec();

    out.sort_by(|a, b| {
        let ordering = if options.numeric {
            natural_cmp(a, b, options.case_sensitive)
        } else if options.case_sensitive {
            a.cmp(b)
        } else {
            a.to_lowercase().cmp(&b.to_lowercase())
        };
        if options.ascending {
            ordering
        } else {
            ordering.reverse()
        }
    });

    if options.dedupe {
        let mut seen = Vec::with_capacity(out.len());
        out.retain(|line| {
            let key = if options.case_sensitive {
                line.clone()
            } else {
                line.to_lowercase()
            };
            if seen.contains(&key) {
                false
            } else {
                seen.push(key);
                true
            }
        });
    }

    out
}

/// Compare so that digit runs order by value rather than lexically —
/// `file2` before `file10`, which plain string comparison gets backwards.
fn natural_cmp(a: &str, b: &str, case_sensitive: bool) -> std::cmp::Ordering {
    let (lhs, rhs);
    let (a, b) = if case_sensitive {
        (a, b)
    } else {
        lhs = a.to_lowercase();
        rhs = b.to_lowercase();
        (lhs.as_str(), rhs.as_str())
    };

    let mut ai = a.chars().peekable();
    let mut bi = b.chars().peekable();

    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(ac), Some(bc)) => {
                if ac.is_ascii_digit() && bc.is_ascii_digit() {
                    let an = take_number(&mut ai);
                    let bn = take_number(&mut bi);
                    match an.cmp(&bn) {
                        std::cmp::Ordering::Equal => continue,
                        other => return other,
                    }
                } else {
                    ai.next();
                    bi.next();
                    match ac.cmp(&bc) {
                        std::cmp::Ordering::Equal => continue,
                        other => return other,
                    }
                }
            }
        }
    }
}

fn take_number(iter: &mut std::iter::Peekable<std::str::Chars<'_>>) -> u128 {
    let mut value: u128 = 0;
    while let Some(c) = iter.peek().copied() {
        if !c.is_ascii_digit() {
            break;
        }
        // Saturate rather than overflow on absurdly long digit runs.
        value = value
            .saturating_mul(10)
            .saturating_add(c.to_digit(10).unwrap_or(0) as u128);
        iter.next();
    }
    value
}

pub fn transform_case(text: &str, kind: CaseTransform) -> String {
    match kind {
        CaseTransform::Upper => text.to_uppercase(),
        CaseTransform::Lower => text.to_lowercase(),
        CaseTransform::Toggle => text
            .chars()
            .map(|c| {
                if c.is_uppercase() {
                    c.to_lowercase().to_string()
                } else if c.is_lowercase() {
                    c.to_uppercase().to_string()
                } else {
                    c.to_string()
                }
            })
            .collect(),
        CaseTransform::Title => {
            let mut out = String::with_capacity(text.len());
            let mut at_word_start = true;
            for c in text.chars() {
                if c.is_alphanumeric() {
                    if at_word_start {
                        out.extend(c.to_uppercase());
                    } else {
                        out.extend(c.to_lowercase());
                    }
                    at_word_start = false;
                } else {
                    out.push(c);
                    at_word_start = true;
                }
            }
            out
        }
        CaseTransform::Sentence => {
            let mut out = String::with_capacity(text.len());
            let mut at_sentence_start = true;
            for c in text.chars() {
                if c.is_alphabetic() {
                    if at_sentence_start {
                        out.extend(c.to_uppercase());
                        at_sentence_start = false;
                    } else {
                        out.extend(c.to_lowercase());
                    }
                } else {
                    out.push(c);
                    if matches!(c, '.' | '!' | '?' | '\n') {
                        at_sentence_start = true;
                    }
                }
            }
            out
        }
    }
}

/// Strip spaces and tabs from the end of every line. Line content is otherwise
/// untouched, and line count never changes.
pub fn trim_trailing_whitespace(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .map(|l| l.trim_end_matches([' ', '\t']).to_string())
        .collect()
}

/// Prefix each line with `unit`.
///
/// Blank lines are left alone: indenting them would insert whitespace the user
/// cannot see and would immediately be removed again by trim-trailing.
pub fn indent(lines: &[String], unit: &str) -> Vec<String> {
    lines
        .iter()
        .map(|l| {
            if l.trim().is_empty() {
                l.clone()
            } else {
                format!("{unit}{l}")
            }
        })
        .collect()
}

/// Remove up to one `unit` of leading whitespace from each line.
///
/// Tolerates mixed indentation: a line indented with a tab still outdents when
/// `unit` is four spaces, and vice versa, because a strict prefix match would
/// silently do nothing on exactly the files that need fixing.
pub fn outdent(lines: &[String], unit: &str) -> Vec<String> {
    let width = unit.chars().count().max(1);
    lines
        .iter()
        .map(|line| {
            if let Some(rest) = line.strip_prefix(unit) {
                return rest.to_string();
            }
            if let Some(rest) = line.strip_prefix('\t') {
                return rest.to_string();
            }
            let removable = line.chars().take(width).take_while(|c| *c == ' ').count();
            line[removable..].to_string()
        })
        .collect()
}

/// Join lines with `separator`, trimming the whitespace that would otherwise be
/// stranded mid-sentence at each join point.
pub fn join_lines(lines: &[String], separator: &str) -> String {
    lines
        .iter()
        .enumerate()
        .map(|(i, l)| {
            if i == 0 {
                l.trim_end().to_string()
            } else {
                l.trim().to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(separator)
}

/// Move the block `[from, to)` by `delta` lines, returning the rewritten region
/// and the line index it now starts at.
///
/// Returns `None` when the move would run off either end, so the caller can
/// treat it as a no-op instead of clamping — silently doing nothing is better
/// than silently doing something different from what was asked.
pub fn move_lines(
    lines: &[String],
    from: usize,
    to: usize,
    delta: isize,
) -> Option<(usize, Vec<String>)> {
    if from >= to || to > lines.len() || delta == 0 {
        return None;
    }
    let new_start = from as isize + delta;
    if new_start < 0 || (to as isize + delta) > lines.len() as isize {
        return None;
    }

    let (region_start, region_end) = if delta < 0 {
        (new_start as usize, to)
    } else {
        (from, (to as isize + delta) as usize)
    };

    let block: Vec<String> = lines[from..to].to_vec();
    let mut rest: Vec<String> = Vec::new();
    for (i, line) in lines[region_start..region_end].iter().enumerate() {
        let absolute = region_start + i;
        if absolute < from || absolute >= to {
            rest.push(line.clone());
        }
    }

    let offset_in_region = new_start as usize - region_start;
    let mut out = Vec::with_capacity(region_end - region_start);
    out.extend_from_slice(&rest[..offset_in_region]);
    out.extend_from_slice(&block);
    out.extend_from_slice(&rest[offset_in_region..]);

    Some((region_start, out))
}
