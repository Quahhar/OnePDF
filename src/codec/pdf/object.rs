//! The PDF object model, and the lexer that reads it.
//!
//! # PDF is not a markup format
//!
//! DOCX, XLSX and PPTX are ZIPs of XML, so Titan's OOXML layer is a package
//! reader plus a few XML parsers. A PDF is nothing like that: it is a **graph of
//! numbered objects** in a byte file, indexed by a cross-reference table at the
//! end, with the page content stored as a stack-machine program. There is no
//! tree to walk and no text to read until several layers have been peeled off.
//!
//! This module is the bottom layer: the eight object types (§7.3 of the spec)
//! and a parser for them. Everything above — the xref table, page tree, content
//! streams, text extraction — builds on this.
//!
//! # Strings are bytes
//!
//! A PDF string is a *byte* string. What those bytes mean depends on the font
//! that draws them, which may map them through an arbitrary encoding. Decoding
//! them to text at parse time would be a guess, and a wrong one for any
//! subsetted or CID font — so [`Object::String`] keeps the bytes, and the
//! decision is deferred to the text layer where the font is known.

use std::fmt;

/// A PDF object number and generation, which together identify an object.
///
/// The generation is almost always 0, but it is part of the identity: a file
/// that has been edited incrementally can hold several generations of the same
/// object number, and a reference names exactly one of them.
pub type ObjectId = (u32, u16);

/// How a string was written, so a rewrite can reproduce it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StringFormat {
    /// `(parenthesised)`, with backslash escapes.
    Literal,
    /// `<48656C6C6F>`.
    Hex,
}

/// One of the eight basic PDF object types.
#[derive(Debug, Clone, PartialEq)]
pub enum Object {
    Null,
    Boolean(bool),
    /// PDF distinguishes integers from reals, and some places (array indices,
    /// object numbers) accept only integers.
    Integer(i64),
    Real(f64),
    String(Vec<u8>, StringFormat),
    /// A `/Name`, with `#xx` escapes already resolved.
    Name(String),
    Array(Vec<Object>),
    Dictionary(Dictionary),
    Stream(Stream),
    /// `12 0 R` — an indirect reference, resolved through the xref table.
    Reference(ObjectId),
}

impl Object {
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Object::Integer(value) => Some(*value),
            // A real used where an integer belongs is common in hand-written
            // files, and rounding it beats refusing the file.
            Object::Real(value) => Some(*value as i64),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Object::Integer(value) => Some(*value as f64),
            Object::Real(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_name(&self) -> Option<&str> {
        match self {
            Object::Name(name) => Some(name),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[Object]> {
        match self {
            Object::Array(items) => Some(items),
            _ => None,
        }
    }

    pub fn as_dict(&self) -> Option<&Dictionary> {
        match self {
            Object::Dictionary(dict) => Some(dict),
            Object::Stream(stream) => Some(&stream.dict),
            _ => None,
        }
    }

    pub fn as_stream(&self) -> Option<&Stream> {
        match self {
            Object::Stream(stream) => Some(stream),
            _ => None,
        }
    }

    pub fn as_reference(&self) -> Option<ObjectId> {
        match self {
            Object::Reference(id) => Some(*id),
            _ => None,
        }
    }

    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Object::String(bytes, _) => Some(bytes),
            _ => None,
        }
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Object::Null)
    }
}

/// A PDF dictionary.
///
/// Backed by a `Vec` rather than a map because dictionaries are tiny — a page
/// dictionary has a handful of keys — and because insertion order is worth
/// keeping for anything that later writes objects back out. Linear lookup on
/// five entries beats hashing them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Dictionary {
    entries: Vec<(String, Object)>,
}

impl Dictionary {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, key: &str) -> Option<&Object> {
        self.entries
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value)
    }

    pub fn set(&mut self, key: impl Into<String>, value: Object) {
        let key = key.into();
        match self.entries.iter_mut().find(|(name, _)| *name == key) {
            Some(entry) => entry.1 = value,
            None => self.entries.push((key, value)),
        }
    }

    /// Drop a key, keeping the order of the rest.
    pub fn remove(&mut self, key: &str) {
        self.entries.retain(|(name, _)| name != key);
    }

    pub fn contains(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &Object)> {
        self.entries
            .iter()
            .map(|(name, value)| (name.as_str(), value))
    }

    /// Walk the values so they can be rewritten in place, keeping both the keys
    /// and the insertion order. Used by decryption, which has to replace every
    /// string in the document without disturbing its structure.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&str, &mut Object)> {
        self.entries
            .iter_mut()
            .map(|(name, value)| (name.as_str(), value))
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// `/Type`, which most dictionaries carry and some omit.
    pub fn type_name(&self) -> Option<&str> {
        self.get("Type").and_then(Object::as_name)
    }
}

/// A stream: a dictionary plus the raw, still-encoded bytes that follow it.
///
/// The bytes are kept **as written**. Decoding happens on demand in
/// [`super::filter`], because a stream may be image data Titan has no reason to
/// inflate, and because keeping the original bytes is what makes writing the
/// file back out losslessly possible.
#[derive(Debug, Clone, PartialEq)]
pub struct Stream {
    pub dict: Dictionary,
    pub raw: Vec<u8>,
}

impl Stream {
    /// The filter names, in application order. A single filter may be written
    /// as a bare name rather than a one-element array.
    pub fn filters(&self) -> Vec<String> {
        match self.dict.get("Filter").or_else(|| self.dict.get("F")) {
            Some(Object::Name(name)) => vec![name.clone()],
            Some(Object::Array(items)) => items
                .iter()
                .filter_map(|item| item.as_name().map(str::to_string))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Per-filter decode parameters, aligned with [`Stream::filters`].
    pub fn decode_parms(&self) -> Vec<Option<Dictionary>> {
        let count = self.filters().len();
        let value = self
            .dict
            .get("DecodeParms")
            .or_else(|| self.dict.get("DP"))
            .or_else(|| self.dict.get("Parms"));

        match value {
            Some(Object::Dictionary(dict)) => {
                let mut out = vec![None; count.max(1)];
                out[0] = Some(dict.clone());
                out
            }
            Some(Object::Array(items)) => {
                let mut out: Vec<Option<Dictionary>> = items
                    .iter()
                    .map(|item| match item {
                        Object::Dictionary(dict) => Some(dict.clone()),
                        _ => None,
                    })
                    .collect();
                out.resize(count, None);
                out
            }
            _ => vec![None; count],
        }
    }
}

// ---------------------------------------------------------------------------
// Lexing
// ---------------------------------------------------------------------------

/// PDF whitespace (§7.2.3). The null byte counts, which trips up parsers that
/// reuse an ASCII whitespace helper.
pub fn is_whitespace(byte: u8) -> bool {
    matches!(byte, b'\0' | b'\t' | b'\n' | b'\x0c' | b'\r' | b' ')
}

/// PDF delimiters (§7.2.3). These end a token without any whitespace between.
pub fn is_delimiter(byte: u8) -> bool {
    matches!(
        byte,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

pub fn is_regular(byte: u8) -> bool {
    !is_whitespace(byte) && !is_delimiter(byte)
}

/// A reader over PDF syntax.
///
/// Deliberately infallible where it can be: a PDF in the wild is often slightly
/// malformed, and every viewer that people rely on recovers rather than
/// refuses. Unrecognised input becomes [`Object::Null`] and parsing continues.
pub struct Lexer<'a> {
    pub data: &'a [u8],
    pub position: usize,
    /// How many containers deep the reader currently is. See [`MAX_NESTING`].
    depth: usize,
}

/// How deeply arrays and dictionaries may nest before the reader stops
/// descending into them.
///
/// `[[[[[…` a hundred thousand deep is a well-formed PDF fragment, and reading
/// it recursively overflows the stack — an abort, which no `catch_unwind` at
/// the codec boundary can turn back into an error message. Past this depth the
/// opening bracket is still consumed, so the reader keeps making progress, but
/// the value it stands for becomes [`Object::Null`] rather than another frame.
///
/// It also bounds every other walk over a parsed object: encryption, cloning
/// and reference rewriting all recurse over this tree, and all of them are safe
/// because nothing built here is deeper than this.
///
/// Real documents nest a handful of levels. This is two orders of magnitude
/// above that.
pub const MAX_NESTING: usize = 256;

/// What a bare token turned out to be, for callers that need to see operators.
#[derive(Debug, Clone, PartialEq)]
pub enum Token {
    Object(Object),
    /// A bare keyword: `obj`, `stream`, `endobj`, or a content-stream operator.
    Keyword(String),
    End,
}

impl<'a> Lexer<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            position: 0,
            depth: 0,
        }
    }

    pub fn at(data: &'a [u8], position: usize) -> Self {
        Self {
            data,
            position,
            depth: 0,
        }
    }

    /// Read one container, or refuse to descend into it past [`MAX_NESTING`].
    fn nested(&mut self, body: impl FnOnce(&mut Self) -> Object) -> Object {
        if self.depth >= MAX_NESTING {
            return Object::Null;
        }
        self.depth += 1;
        let object = body(self);
        self.depth -= 1;
        object
    }

    pub fn peek_byte(&self) -> Option<u8> {
        self.data.get(self.position).copied()
    }

    pub fn is_eof(&self) -> bool {
        self.position >= self.data.len()
    }

    /// Skip whitespace and `%` comments.
    pub fn skip_space(&mut self) {
        while self.position < self.data.len() {
            let byte = self.data[self.position];
            if is_whitespace(byte) {
                self.position += 1;
            } else if byte == b'%' {
                while self.position < self.data.len()
                    && !matches!(self.data[self.position], b'\r' | b'\n')
                {
                    self.position += 1;
                }
            } else {
                break;
            }
        }
    }

    /// Read the next token, resolving `N G R` into a reference.
    pub fn next_token(&mut self) -> Token {
        self.skip_space();
        let Some(byte) = self.peek_byte() else {
            return Token::End;
        };

        match byte {
            b'/' => Token::Object(Object::Name(self.read_name())),
            b'(' => {
                let bytes = self.read_literal_string();
                Token::Object(Object::String(bytes, StringFormat::Literal))
            }
            b'<' => {
                if self.data.get(self.position + 1) == Some(&b'<') {
                    self.position += 2;
                    Token::Object(self.nested(Self::read_dictionary_body))
                } else {
                    let bytes = self.read_hex_string();
                    Token::Object(Object::String(bytes, StringFormat::Hex))
                }
            }
            b'[' => {
                self.position += 1;
                Token::Object(self.nested(|lexer| Object::Array(lexer.read_array_body())))
            }
            b']' | b'>' | b')' | b'}' => {
                // A stray closer. Consume it so the caller cannot loop forever.
                self.position += 1;
                Token::Keyword(String::from_utf8_lossy(&[byte]).into_owned())
            }
            b'{' => {
                self.position += 1;
                Token::Keyword("{".to_string())
            }
            b'+' | b'-' | b'.' | b'0'..=b'9' => Token::Object(self.read_numeric()),
            _ => {
                let word = self.read_keyword();
                match word.as_str() {
                    "true" => Token::Object(Object::Boolean(true)),
                    "false" => Token::Object(Object::Boolean(false)),
                    "null" => Token::Object(Object::Null),
                    "" => {
                        // Not whitespace, not a delimiter, not regular: the only
                        // way here is a byte we cannot classify. Skip it.
                        self.position += 1;
                        Token::Keyword(String::new())
                    }
                    _ => Token::Keyword(word),
                }
            }
        }
    }

    /// Read one complete object, treating keywords as `Null`.
    pub fn read_object(&mut self) -> Object {
        match self.next_token() {
            Token::Object(object) => object,
            _ => Object::Null,
        }
    }

    /// A number, or a `N G R` reference when the lookahead says so.
    fn read_numeric(&mut self) -> Object {
        let start = self.position;
        let number = self.read_number();

        // `12 0 R` only makes sense when the first number is a non-negative
        // integer. Anything else is just a number followed by other objects.
        let Object::Integer(value) = number else {
            return number;
        };
        if value < 0 {
            return number;
        }

        let save = self.position;
        self.skip_space();
        let generation_start = self.position;
        if !matches!(self.peek_byte(), Some(b'0'..=b'9')) {
            self.position = save;
            return number;
        }
        let Object::Integer(generation) = self.read_number() else {
            self.position = save;
            return number;
        };
        if generation < 0 || generation > u16::MAX as i64 {
            self.position = save;
            return number;
        }
        let _ = generation_start;

        self.skip_space();
        if self.peek_byte() == Some(b'R')
            && self
                .data
                .get(self.position + 1)
                .is_none_or(|b| !is_regular(*b))
        {
            self.position += 1;
            return Object::Reference((value as u32, generation as u16));
        }

        self.position = save;
        let _ = start;
        number
    }

    /// A number literal. PDF allows `4.`, `.5`, `-.002` and even `--5`.
    fn read_number(&mut self) -> Object {
        let start = self.position;
        if matches!(self.peek_byte(), Some(b'+') | Some(b'-')) {
            self.position += 1;
        }
        // Tolerate repeated signs, which real files contain.
        while matches!(self.peek_byte(), Some(b'+') | Some(b'-')) {
            self.position += 1;
        }

        let mut is_real = false;
        while let Some(byte) = self.peek_byte() {
            match byte {
                b'0'..=b'9' => self.position += 1,
                b'.' => {
                    is_real = true;
                    self.position += 1;
                }
                // Exponents are not legal PDF, but occur; consuming them keeps
                // the token boundary right even though the value is a guess.
                b'e' | b'E' => {
                    is_real = true;
                    self.position += 1;
                }
                _ => break,
            }
        }

        let text = String::from_utf8_lossy(&self.data[start..self.position]);
        let cleaned = normalise_number(&text);
        if is_real {
            Object::Real(cleaned.parse().unwrap_or(0.0))
        } else {
            match cleaned.parse::<i64>() {
                Ok(value) => Object::Integer(value),
                // Overflow: keep the magnitude rather than dropping the object.
                Err(_) => Object::Real(cleaned.parse().unwrap_or(0.0)),
            }
        }
    }

    /// `/Name`, with `#41` escapes.
    fn read_name(&mut self) -> String {
        self.position += 1; // the '/'
        let mut out = Vec::new();
        while let Some(byte) = self.peek_byte() {
            if !is_regular(byte) {
                break;
            }
            if byte == b'#' {
                let high = self.data.get(self.position + 1).copied();
                let low = self.data.get(self.position + 2).copied();
                if let (Some(high), Some(low)) = (high, low) {
                    if let (Some(high), Some(low)) = (hex_value(high), hex_value(low)) {
                        out.push(high * 16 + low);
                        self.position += 3;
                        continue;
                    }
                }
            }
            out.push(byte);
            self.position += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    /// `(a string)`, with balanced parentheses and backslash escapes.
    fn read_literal_string(&mut self) -> Vec<u8> {
        self.position += 1; // the '('
        let mut out = Vec::new();
        let mut depth = 1usize;

        while let Some(byte) = self.peek_byte() {
            self.position += 1;
            match byte {
                b'\\' => {
                    let Some(escaped) = self.peek_byte() else {
                        break;
                    };
                    self.position += 1;
                    match escaped {
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'(' => out.push(b'('),
                        b')' => out.push(b')'),
                        b'\\' => out.push(b'\\'),
                        // A backslash before a newline is a line continuation:
                        // it contributes nothing to the string.
                        b'\n' => {}
                        b'\r' => {
                            if self.peek_byte() == Some(b'\n') {
                                self.position += 1;
                            }
                        }
                        b'0'..=b'7' => {
                            let mut value = (escaped - b'0') as u16;
                            for _ in 0..2 {
                                match self.peek_byte() {
                                    Some(digit @ b'0'..=b'7') => {
                                        value = value * 8 + (digit - b'0') as u16;
                                        self.position += 1;
                                    }
                                    _ => break,
                                }
                            }
                            out.push(value as u8);
                        }
                        // Any other escaped character stands for itself.
                        other => out.push(other),
                    }
                }
                b'(' => {
                    depth += 1;
                    out.push(byte);
                }
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                    out.push(byte);
                }
                _ => out.push(byte),
            }
        }
        out
    }

    /// `<48656C6C6F>`. An odd final digit is padded with zero, per the spec.
    fn read_hex_string(&mut self) -> Vec<u8> {
        self.position += 1; // the '<'
        let mut out = Vec::new();
        let mut high: Option<u8> = None;

        while let Some(byte) = self.peek_byte() {
            self.position += 1;
            if byte == b'>' {
                break;
            }
            let Some(value) = hex_value(byte) else {
                continue;
            };
            match high.take() {
                Some(first) => out.push(first * 16 + value),
                None => high = Some(value),
            }
        }
        if let Some(first) = high {
            out.push(first * 16);
        }
        out
    }

    /// Read an array's elements, reporting where each one sat in the source.
    ///
    /// The `[` must already be consumed. Callers that need to rewrite an
    /// element in place — a `TJ` array's strings — need the spans, and parsing
    /// the array as one token throws them away.
    pub fn read_array_spanned(&mut self) -> Vec<(Object, (usize, usize))> {
        let mut out = Vec::new();
        loop {
            self.skip_space();
            match self.peek_byte() {
                None => break,
                Some(b']') => {
                    self.position += 1;
                    break;
                }
                _ => {}
            }
            let start = self.position;
            match self.next_token() {
                Token::Object(object) => out.push((object, (start, self.position))),
                Token::End => break,
                Token::Keyword(_) => {}
            }
            if self.position == start {
                self.position += 1;
            }
        }
        out
    }

    fn read_array_body(&mut self) -> Vec<Object> {
        let mut out = Vec::new();
        loop {
            self.skip_space();
            match self.peek_byte() {
                None => break,
                Some(b']') => {
                    self.position += 1;
                    break;
                }
                _ => {}
            }
            let before = self.position;
            match self.next_token() {
                Token::Object(object) => out.push(object),
                Token::End => break,
                // A keyword inside an array is malformed; skip it rather than
                // abandoning the array.
                Token::Keyword(_) => {}
            }
            if self.position == before {
                self.position += 1;
            }
        }
        out
    }

    /// The body of a `<< … >>`, and the stream that may follow it.
    fn read_dictionary_body(&mut self) -> Object {
        let mut dict = Dictionary::new();

        loop {
            self.skip_space();
            match self.peek_byte() {
                None => break,
                Some(b'>') => {
                    self.position += 1;
                    if self.peek_byte() == Some(b'>') {
                        self.position += 1;
                    }
                    break;
                }
                Some(b'/') => {}
                _ => {
                    // A value with no key. Consume one token so we make
                    // progress, and keep reading the dictionary.
                    let before = self.position;
                    let _ = self.next_token();
                    if self.position == before {
                        self.position += 1;
                    }
                    continue;
                }
            }

            let key = self.read_name();
            self.skip_space();
            let before = self.position;
            let value = match self.next_token() {
                Token::Object(object) => object,
                Token::End => break,
                Token::Keyword(_) => Object::Null,
            };
            if self.position == before {
                self.position += 1;
            }
            dict.set(key, value);
        }

        // `stream` may follow, in which case this is a stream object. Its data
        // is read by the caller, which knows how to resolve an indirect
        // `/Length`; here we only report where it starts.
        Object::Dictionary(dict)
    }

    /// A bare keyword made of regular characters.
    pub fn read_keyword(&mut self) -> String {
        let start = self.position;
        while let Some(byte) = self.peek_byte() {
            if !is_regular(byte) {
                break;
            }
            self.position += 1;
        }
        String::from_utf8_lossy(&self.data[start..self.position]).into_owned()
    }

    /// Whether `keyword` follows at the current position, consuming it if so.
    pub fn eat_keyword(&mut self, keyword: &str) -> bool {
        let save = self.position;
        self.skip_space();
        if self.data[self.position..].starts_with(keyword.as_bytes()) {
            let after = self.position + keyword.len();
            if self.data.get(after).is_none_or(|b| !is_regular(*b)) {
                self.position = after;
                return true;
            }
        }
        self.position = save;
        false
    }

    /// Skip the end-of-line that must follow the `stream` keyword.
    ///
    /// The spec allows CRLF or a bare LF but *not* a bare CR. Files that use a
    /// bare CR exist; accepting it costs nothing and reading one byte too few
    /// would corrupt every stream in such a file.
    pub fn skip_stream_eol(&mut self) {
        if self.peek_byte() == Some(b'\r') {
            self.position += 1;
        }
        if self.peek_byte() == Some(b'\n') {
            self.position += 1;
        }
    }
}

/// Turn a tolerated numeric literal into one Rust will parse.
fn normalise_number(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    let mut negative = false;
    let mut body = text;

    // Collapse leading signs: `--5` is 5, `-+3` is -3.
    while let Some(rest) = body.strip_prefix(['+', '-']) {
        if body.starts_with('-') {
            negative = !negative;
        }
        body = rest;
    }
    if negative {
        out.push('-');
    }
    if body.starts_with('.') {
        out.push('0');
    }
    out.push_str(body);
    if out.ends_with('.') {
        out.push('0');
    }
    if out.is_empty() || out == "-" {
        out = "0".to_string();
    }
    out
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Writing
// ---------------------------------------------------------------------------

/// Serialise an object back to PDF syntax.
///
/// Only needed for objects an edit *replaces* — a rewritten page dictionary,
/// a new content stream. Everything else in the file is copied byte for byte,
/// which is what keeps an edit from disturbing anything it did not touch.
pub fn write_object(object: &Object, out: &mut Vec<u8>) {
    match object {
        Object::Null => out.extend_from_slice(b"null"),
        Object::Boolean(true) => out.extend_from_slice(b"true"),
        Object::Boolean(false) => out.extend_from_slice(b"false"),
        Object::Integer(value) => out.extend_from_slice(value.to_string().as_bytes()),
        Object::Real(value) => {
            // PDF has no exponent notation, so `1e-7` would be read as a
            // number followed by garbage. Fixed notation always.
            let text = format!("{value:.6}");
            let trimmed = text.trim_end_matches('0').trim_end_matches('.');
            out.extend_from_slice(if trimmed.is_empty() { "0" } else { trimmed }.as_bytes());
        }
        Object::String(bytes, StringFormat::Hex) => {
            out.push(b'<');
            for byte in bytes {
                out.extend_from_slice(format!("{byte:02X}").as_bytes());
            }
            out.push(b'>');
        }
        Object::String(bytes, StringFormat::Literal) => write_literal_string(bytes, out),
        Object::Name(name) => {
            out.push(b'/');
            for byte in name.as_bytes() {
                if is_regular(*byte) && *byte > b' ' && *byte != b'#' {
                    out.push(*byte);
                } else {
                    out.extend_from_slice(format!("#{byte:02X}").as_bytes());
                }
            }
        }
        Object::Array(items) => {
            out.push(b'[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(b' ');
                }
                write_object(item, out);
            }
            out.push(b']');
        }
        Object::Dictionary(dict) => write_dictionary(dict, out),
        Object::Stream(stream) => {
            write_dictionary(&stream.dict, out);
            out.extend_from_slice(b"\nstream\n");
            out.extend_from_slice(&stream.raw);
            out.extend_from_slice(b"\nendstream");
        }
        Object::Reference((number, generation)) => {
            out.extend_from_slice(format!("{number} {generation} R").as_bytes());
        }
    }
}

/// Whether two objects mean the same thing to a PDF reader.
///
/// Deliberately not `PartialEq`. PDF does not distinguish an integer from a
/// real with no fractional part, and the writer above trims `278.0` to `278`,
/// so an object written to the file and parsed back is `Integer` where it was
/// built as `Real`. Anything comparing a freshly built object against one read
/// out of the file — which is how an incremental edit recognises a resource it
/// installed on an *earlier* save, rather than installing a second identical
/// copy — has to compare by meaning.
///
/// Key order is not meaningful in a dictionary either, so that is compared by
/// key rather than position.
pub fn equivalent(left: &Object, right: &Object) -> bool {
    match (left, right) {
        (Object::Integer(_) | Object::Real(_), Object::Integer(_) | Object::Real(_)) => {
            left.as_f64() == right.as_f64()
        }
        (Object::Array(left), Object::Array(right)) => {
            left.len() == right.len() && left.iter().zip(right).all(|(a, b)| equivalent(a, b))
        }
        (Object::Dictionary(left), Object::Dictionary(right)) => {
            dictionaries_equivalent(left, right)
        }
        (Object::Stream(left), Object::Stream(right)) => {
            left.raw == right.raw && dictionaries_equivalent(&left.dict, &right.dict)
        }
        _ => left == right,
    }
}

/// [`equivalent`] for two dictionaries.
pub fn dictionaries_equivalent(left: &Dictionary, right: &Dictionary) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .all(|(key, value)| right.get(key).is_some_and(|other| equivalent(value, other)))
}

fn write_dictionary(dict: &Dictionary, out: &mut Vec<u8>) {
    out.extend_from_slice(b"<<");
    for (key, value) in dict.iter() {
        write_object(&Object::Name(key.to_string()), out);
        out.push(b' ');
        write_object(value, out);
    }
    out.extend_from_slice(b">>");
}

/// A literal string, escaping only what must be escaped.
pub fn write_literal_string(bytes: &[u8], out: &mut Vec<u8>) {
    out.push(b'(');
    for &byte in bytes {
        match byte {
            b'(' | b')' | b'\\' => {
                out.push(b'\\');
                out.push(byte);
            }
            b'\r' => out.extend_from_slice(b"\\r"),
            // A raw newline inside a literal string is legal but makes the file
            // harder to inspect and can be mangled by tools that "fix" line
            // endings in transit.
            b'\n' => out.extend_from_slice(b"\\n"),
            _ => out.push(byte),
        }
    }
    out.push(b')');
}

impl fmt::Display for Object {
    /// A compact rendering, for error messages and debugging — not a writer.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Object::Null => write!(f, "null"),
            Object::Boolean(value) => write!(f, "{value}"),
            Object::Integer(value) => write!(f, "{value}"),
            Object::Real(value) => write!(f, "{value}"),
            Object::String(bytes, _) => write!(f, "({} bytes)", bytes.len()),
            Object::Name(name) => write!(f, "/{name}"),
            Object::Array(items) => write!(f, "[{} items]", items.len()),
            Object::Dictionary(dict) => write!(f, "<<{} keys>>", dict.len()),
            Object::Stream(stream) => write!(f, "stream({} bytes)", stream.raw.len()),
            Object::Reference((number, generation)) => write!(f, "{number} {generation} R"),
        }
    }
}
