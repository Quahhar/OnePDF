//! Content streams — the program that draws a page.
//!
//! A page's content is postfix: operands first, then the operator. `1 0 0 1 72
//! 720 Tm` sets the text matrix; `(Hello) Tj` shows a string. Parsing is
//! therefore "collect objects until a keyword appears".
//!
//! # Inline images are why this cannot be a plain lexer loop
//!
//! `BI … ID <raw bytes> EI` embeds image data *directly in the content stream*,
//! with no length anywhere. Those bytes are arbitrary binary: they contain
//! parentheses, `<<`, and byte sequences that look exactly like operators. A
//! parser that does not stop at `ID` and skip to `EI` will read them as
//! operands and produce nonsense — usually a burst of invented text — for the
//! rest of the page.

//! # Tolerant to view, strict to rewrite
//!
//! Those two jobs want opposite things. Showing a damaged page should recover
//! whatever it can — every real viewer does, and refusing to display a file the
//! user can see elsewhere is useless. But *rewriting* a program Titan only
//! partly understood is how content disappears: an unterminated `BI` swallows
//! the rest of the page as image data, and replacing that stream would drop
//! every operation it ate. So [`parse_content`] stays forgiving and
//! [`parse_content_strict`] refuses, and every path that replaces a content
//! stream goes through the strict one.

use crate::core::error::{CoreError, Result};

use super::object::{is_whitespace, Lexer, Object, Token};

/// One operator with the operands that preceded it.
#[derive(Debug, Clone, PartialEq)]
pub struct Operation {
    pub operator: String,
    pub operands: Vec<Object>,
    /// Byte span of each *string* operand, in the order they appear — including
    /// the strings inside a `TJ` array.
    ///
    /// This is what makes editing possible without regenerating the page: a
    /// changed word is written back over exactly these bytes and every other
    /// byte of the content stream, every path and image and clip, is left as
    /// the producer wrote it.
    pub string_spans: Vec<(usize, usize)>,
    /// Byte span covering this complete postfix statement. Canvas objects use
    /// it as a stable source location; an incremental writer can replace one
    /// drawing operation without regenerating its neighbours.
    pub span: (usize, usize),
}

impl Operation {
    /// Operand `index`, as a number.
    pub fn number(&self, index: usize) -> Option<f64> {
        self.operands.get(index).and_then(Object::as_f64)
    }

    pub fn name(&self, index: usize) -> Option<&str> {
        self.operands.get(index).and_then(Object::as_name)
    }
}

/// The most operands one operator may carry before the stream is treated as
/// damaged. `d0`/`d1` and the shading operators are the widest legitimate
/// cases, and none come close.
const MAX_OPERANDS: usize = 64;

/// Parse a content stream into its operations, recovering what it can.
pub fn parse_content(data: &[u8]) -> Vec<Operation> {
    parse_program(data).operations
}

/// Parse a content stream, refusing anything Titan cannot prove it understood.
///
/// Used by every path that *replaces* a content stream. The failures it reports
/// are the ones where rewriting would silently drop drawing operations that the
/// tolerant parser folded into something else.
pub fn parse_content_strict(data: &[u8]) -> Result<Vec<Operation>> {
    let program = parse_program(data);
    match program.integrity {
        Some(problem) => Err(CoreError::Encode(format!(
            "this page's drawing program {problem}, so Titan will not rewrite it — the parts it could not read would be lost from the new revision"
        ))),
        None => Ok(program.operations),
    }
}

/// A parsed program, and why it cannot be safely rewritten.
struct ContentProgram {
    operations: Vec<Operation>,
    integrity: Option<String>,
}

fn parse_program(data: &[u8]) -> ContentProgram {
    let mut lexer = Lexer::new(data);
    let mut out = Vec::new();
    let mut operands: Vec<Object> = Vec::new();
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut statement_start: Option<usize> = None;
    let mut integrity: Option<String> = None;
    let mut note = |problem: &str| {
        if integrity.is_none() {
            integrity = Some(problem.to_string());
        }
    };

    loop {
        lexer.skip_space();
        let before = lexer.position;

        // Arrays are opened by hand rather than left to `next_token`, because
        // the strings *inside* a `TJ` array are the ones an edit rewrites and
        // their spans are lost once the array is parsed as a single token.
        if lexer.peek_byte() == Some(b'[') {
            statement_start.get_or_insert(before);
            lexer.position += 1;
            let elements = lexer.read_array_spanned();
            let mut items = Vec::with_capacity(elements.len());
            for (object, span) in elements {
                if matches!(object, Object::String(_, _)) {
                    spans.push(span);
                }
                items.push(object);
            }
            // An array that ran to the end of the stream never closed, so the
            // operator that owned it is missing along with everything after.
            if data.get(lexer.position.wrapping_sub(1)) != Some(&b']') {
                note("contains an array that is never closed");
            }
            if operands.len() < MAX_OPERANDS {
                operands.push(Object::Array(items));
            } else {
                note("piles up more operands than any operator takes");
            }
            continue;
        }

        match lexer.next_token() {
            Token::End => break,
            Token::Object(object) => {
                statement_start.get_or_insert(before);
                if matches!(object, Object::String(_, _)) {
                    spans.push((before, lexer.position));
                    // A string closed by the end of the stream rather than by
                    // its delimiter has eaten whatever followed it.
                    if lexer.position >= data.len()
                        && !matches!(data.last(), Some(b')') | Some(b'>'))
                    {
                        note("contains a string that is never closed");
                    }
                }
                // A runaway operand list means the stream is damaged; capping
                // it stops one bad byte from eating all available memory.
                if operands.len() < MAX_OPERANDS {
                    operands.push(object);
                } else {
                    note("piles up more operands than any operator takes");
                }
            }
            Token::Keyword(keyword) => match keyword.as_str() {
                "" => {}
                "BI" => {
                    let start = statement_start.unwrap_or(before);
                    lexer.position = match skip_inline_image(data, lexer.position) {
                        Some(end) => end,
                        None => {
                            // Without a delimited `EI` there is no way to know
                            // where the pixels stop and drawing resumes. The
                            // tolerant read takes the rest of the stream as
                            // image data; rewriting on that basis would delete
                            // every operation it swallowed.
                            note("has an inline image that never ends");
                            data.len()
                        }
                    };
                    out.push(Operation {
                        operator: "BI".to_string(),
                        operands: std::mem::take(&mut operands),
                        string_spans: std::mem::take(&mut spans),
                        span: (start, lexer.position),
                    });
                    operands.clear();
                    spans.clear();
                    statement_start = None;
                }
                _ => {
                    out.push(Operation {
                        operator: keyword,
                        operands: std::mem::take(&mut operands),
                        string_spans: std::mem::take(&mut spans),
                        span: (statement_start.take().unwrap_or(before), lexer.position),
                    });
                }
            },
        }
        // The lexer could not make a token out of this byte. Skipping it keeps
        // viewing alive, but it means part of the program was never understood.
        if lexer.position == before {
            note("contains bytes that are not valid content-stream syntax");
            lexer.position += 1;
        }
    }

    // Operands with no operator after them are a statement cut in half — most
    // often a stream truncated mid-write.
    if !operands.is_empty() {
        note("ends part-way through a drawing operation");
    }

    ContentProgram {
        operations: out,
        integrity,
    }
}

/// Skip past an inline image, from just after `BI` to just after `EI`.
///
/// The end is `EI` delimited by whitespace, but the image data can contain that
/// sequence by chance. The check that makes this reliable in practice is that
/// what follows a real `EI` is more content-stream syntax — so a candidate is
/// only accepted when the bytes after it are plausible operators rather than
/// more binary.
///
/// `None` means no end was found. The caller decides what that costs: viewing
/// treats the remainder as image data, rewriting refuses.
fn skip_inline_image(data: &[u8], from: usize) -> Option<usize> {
    // First find `ID`, after which everything is image data.
    let mut index = from;
    let mut found_id = false;
    while index + 1 < data.len() {
        if &data[index..index + 2] == b"ID"
            && data.get(index + 2).is_some_and(|b| is_whitespace(*b))
        {
            index += 3; // `ID` plus exactly one whitespace byte
            found_id = true;
            break;
        }
        // An image with no data at all is legal, and `EI` ends it directly.
        if &data[index..index + 2] == b"EI" {
            return Some(index + 2);
        }
        index += 1;
    }
    if !found_id {
        return None;
    }

    while index + 1 < data.len() {
        let preceded_by_space = index > 0 && is_whitespace(data[index - 1]);
        if preceded_by_space && &data[index..index + 2] == b"EI" {
            let after = index + 2;
            let ends_token = data
                .get(after)
                .is_none_or(|b| !super::object::is_regular(*b));
            if ends_token && looks_like_content(&data[after..]) {
                return Some(after);
            }
        }
        index += 1;
    }

    None
}

/// Whether what follows looks like content-stream syntax rather than more
/// binary — the test that tells a real `EI` from one inside pixel data.
fn looks_like_content(rest: &[u8]) -> bool {
    let window = &rest[..rest.len().min(16)];
    if window.is_empty() {
        return true;
    }
    window
        .iter()
        .all(|byte| byte.is_ascii_graphic() || is_whitespace(*byte))
}
