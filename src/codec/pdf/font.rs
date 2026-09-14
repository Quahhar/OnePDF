//! Fonts, only as far as text extraction needs them: what a byte *means*, and
//! how wide it is.
//!
//! # A PDF string is not text
//!
//! `(Hello) Tj` draws five bytes through whatever font is selected. If that
//! font is a subset — and almost every font in a modern PDF is — the byte `0x03`
//! might be "H". Reading the bytes as ASCII gives gibberish for exactly the
//! documents people care most about.
//!
//! Three sources answer "what character is this byte", in decreasing order of
//! reliability:
//!
//! 1. **`/ToUnicode`** — a CMap the producer wrote *for this purpose*. When it
//!    exists it is authoritative, and it is the only thing that works for a
//!    subsetted font with meaningless codes.
//! 2. **`/Encoding` differences** — glyph *names* per code (`/quotedblleft`),
//!    which map to characters through the Adobe glyph list.
//! 3. **A base encoding** — WinAnsi, MacRoman or Standard, i.e. a fixed table.
//!
//! # Widths matter even without rendering
//!
//! Extraction has to decide where one word ends and the next begins, and
//! whether two runs are on the same line. That needs an advance width per
//! glyph, which is `/Widths` for simple fonts and the `/W` array of the
//! descendant font for composite ones — in glyph space, thousandths of the font
//! size.

use std::collections::HashMap;

use super::document::PdfDocument;
use super::object::{Dictionary, Lexer, Object, Token};

/// What a text-showing operator needs to know about the current font.
#[derive(Debug, Clone)]
pub struct Font {
    pub name: String,
    pub subtype: String,
    /// Codes are two bytes, as for a Type0 font with an Identity or UCS-2 CMap.
    pub two_byte: bool,
    to_unicode: HashMap<u32, String>,
    /// Glyph name per code, from `/Differences` and the base encoding.
    glyph_names: HashMap<u32, String>,
    base_encoding: BaseEncoding,
    widths: HashMap<u32, f64>,
    default_width: f64,
    /// A symbolic font's built-in encoding is inside the font program, which
    /// Titan does not parse — so a byte means whatever `/ToUnicode` says and
    /// nothing else.
    symbolic: bool,
    /// `/BaseFont` without its six-letter subset tag: `LiberationSans-Bold`
    /// rather than `BAAAAA+LiberationSans-Bold`.
    pub base_font: String,
    /// The descriptor's `/Flags`, or 0 when the font has no descriptor.
    pub flags: i64,
    /// The descriptor's `/FontWeight`, when it states one.
    pub weight: Option<f64>,
    /// The descriptor's `/ItalicAngle`, 0 when absent.
    pub italic_angle: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BaseEncoding {
    Standard,
    WinAnsi,
    MacRoman,
    /// No usable base: a symbolic font, or a composite one.
    None,
}

impl Font {
    /// A font that is not in the resources, so text still comes out readable.
    pub fn fallback() -> Self {
        Font {
            name: String::new(),
            subtype: String::new(),
            two_byte: false,
            to_unicode: HashMap::new(),
            glyph_names: HashMap::new(),
            base_encoding: BaseEncoding::Standard,
            widths: HashMap::new(),
            default_width: 500.0,
            symbolic: false,
            base_font: String::new(),
            flags: 0,
            weight: None,
            italic_angle: 0.0,
        }
    }

    /// Whether the face is bold, from its name or its descriptor.
    ///
    /// Both, because neither is reliable alone: plenty of producers write a
    /// descriptor with no `/FontWeight` and flags of 32, and plenty of subset
    /// names are opaque. Either saying bold is enough.
    pub fn is_bold(&self) -> bool {
        const FORCE_BOLD: i64 = 1 << 18;
        let name = self.base_font.to_ascii_lowercase();
        self.weight.is_some_and(|weight| weight >= 600.0)
            || self.flags & FORCE_BOLD != 0
            || ["bold", "black", "heavy", "semibold", "demi"]
                .iter()
                .any(|marker| name.contains(marker))
    }

    /// Whether the face slants.
    pub fn is_italic(&self) -> bool {
        const ITALIC: i64 = 1 << 6;
        let name = self.base_font.to_ascii_lowercase();
        self.flags & ITALIC != 0
            || self.italic_angle.abs() > 0.5
            || name.contains("italic")
            || name.contains("oblique")
    }

    /// Whether every glyph has the same advance.
    pub fn is_fixed_pitch(&self) -> bool {
        const FIXED_PITCH: i64 = 1;
        let name = self.base_font.to_ascii_lowercase();
        self.flags & FIXED_PITCH != 0
            || ["courier", "mono", "consol", "typewriter"]
                .iter()
                .any(|marker| name.contains(marker))
    }

    /// Whether the face has serifs.
    ///
    /// The name is checked for "sans" first: `LiberationSans` and
    /// `DejaVuSans` would otherwise match nothing and still carry a serif flag
    /// some producers set indiscriminately.
    pub fn is_serif(&self) -> bool {
        const SERIF: i64 = 1 << 1;
        let name = self.base_font.to_ascii_lowercase();
        if name.contains("sans") || name.contains("arial") || name.contains("helvetica") {
            return false;
        }
        self.flags & SERIF != 0
            || [
                "times",
                "serif",
                "roman",
                "georgia",
                "garamond",
                "cambria",
                "palatino",
                "bookman",
                "century",
                "baskerville",
            ]
            .iter()
            .any(|marker| name.contains(marker))
    }

    /// The exact encoding and advances installed for Titan-created canvas
    /// text. Keeping this paired with the emitted font dictionary prevents a
    /// byte selected through StandardEncoding from being interpreted through
    /// WinAnsiEncoding by the viewer.
    pub fn helvetica_win_ansi() -> Self {
        let mut font = Font::fallback();
        font.name = "TitanCanvas".to_string();
        font.subtype = "Type1".to_string();
        font.base_encoding = BaseEncoding::WinAnsi;
        font.default_width = 556.0;
        font.widths = (32u32..=255)
            .map(|code| (code, Self::helvetica_width(code)))
            .collect();
        font
    }

    /// The encoding and advances for text Titan draws in a standard face.
    ///
    /// Helvetica is exactly [`Self::helvetica_win_ansi`]: that pairing is what
    /// every document edited so far was written with, and it has to keep
    /// reading back the same.
    pub fn standard(face: super::standard::StandardFace) -> Self {
        if face == super::standard::StandardFace::Helvetica {
            return Self::helvetica_win_ansi();
        }
        let mut font = Font::fallback();
        font.name = face.resource_stem().to_string();
        font.subtype = "Type1".to_string();
        font.base_encoding = BaseEncoding::WinAnsi;
        font.base_font = face.base_font().to_string();
        font.default_width = face.width(32);
        font.widths = (32u32..=255)
            .filter(|code| face.width(*code) > 0.0)
            .map(|code| (code, face.width(code)))
            .collect();
        font
    }

    /// Whether every character of `text` has a code in this font's encoding.
    ///
    /// The caller uses this to choose between the standard-14 path and an
    /// embedded Unicode font *before* writing anything, so a document that only
    /// holds Western European text never grows an embedded font program.
    pub fn covers(&self, text: &str) -> bool {
        let map = self.reverse_map();
        text.chars()
            .all(|character| character == '\n' || map.contains_key(&character.to_string()))
    }

    /// Standard Helvetica advance in thousandths of an em. The same values
    /// are written to `/Widths`, so layout, extraction, and a PDF viewer all
    /// advance the inserted bytes identically.
    pub fn helvetica_width(code: u32) -> f64 {
        match code {
            32 | 160 => 278.0,
            33 | 91 | 93 | 124 | 161 => 278.0,
            34 => 355.0,
            35
            | 36
            | 48..=57
            | 61
            | 97
            | 98
            | 100
            | 101
            | 103
            | 104
            | 110
            | 111
            | 112
            | 113
            | 117 => 556.0,
            37 => 889.0,
            38
            | 65
            | 66
            | 69
            | 75
            | 80
            | 82
            | 83
            | 86
            | 88
            | 89
            | 192..=198
            | 200..=203
            | 205
            | 206
            | 207
            | 221 => 667.0,
            39 => 191.0,
            40 | 41 | 96 | 123 | 125 | 168 | 180 => 333.0,
            42 => 389.0,
            43 | 60 | 62 => 584.0,
            44 | 46 | 47 | 58 | 59 | 73 | 105 | 106 | 108 => 278.0,
            45 => 333.0,
            63 => 556.0,
            64 => 1015.0,
            67 | 68 | 72 | 78 | 85 | 90 | 199 | 208 | 209 | 210..=214 | 216 | 217..=220 => 722.0,
            70 | 76 | 84 | 233 | 234 | 235 => 611.0,
            71 | 79 | 81 => 778.0,
            74 => 500.0,
            77 => 833.0,
            87 => 944.0,
            92 => 278.0,
            94 => 469.0,
            95 => 556.0,
            99 | 107 | 115 | 118 | 120 | 121 | 122 => 500.0,
            102 | 116 => 278.0,
            109 => 833.0,
            114 => 333.0,
            119 => 722.0,
            126 => 584.0,
            128 | 162 | 163 | 164 | 165 | 167 | 169 | 174 | 176 | 177 | 181 | 182 | 215 | 247 => {
                556.0
            }
            130 | 145 | 146 | 184 => 222.0,
            131 => 556.0,
            132 | 147 | 148 | 139 | 155 => 333.0,
            133 => 1000.0,
            134 | 135 => 556.0,
            136 => 333.0,
            137 => 1000.0,
            138 => 667.0,
            140 => 1000.0,
            142 => 611.0,
            149 => 350.0,
            150 => 556.0,
            151 => 1000.0,
            152 => 333.0,
            153 => 1000.0,
            154 => 500.0,
            156 => 944.0,
            158 => 500.0,
            159 => 667.0,
            166 => 260.0,
            170 | 186 => 370.0,
            171 | 187 => 556.0,
            172 => 584.0,
            173 => 333.0,
            175 => 333.0,
            178 | 179 | 185 => 333.0,
            183 => 278.0,
            188..=190 => 834.0,
            191 => 611.0,
            204 => 278.0,
            222 => 667.0,
            223 => 611.0,
            224..=232 | 236..=239 | 241 | 242..=246 | 248 | 249..=252 | 255 => 556.0,
            240 => 556.0,
            253 | 254 => 556.0,
            _ => 556.0,
        }
    }

    /// Split a shown string into character codes.
    pub fn codes(&self, bytes: &[u8]) -> Vec<u32> {
        if self.two_byte {
            bytes
                .chunks(2)
                .map(|pair| match pair {
                    [high, low] => ((*high as u32) << 8) | *low as u32,
                    [only] => (*only as u32) << 8,
                    _ => 0,
                })
                .collect()
        } else {
            bytes.iter().map(|byte| *byte as u32).collect()
        }
    }

    /// The text a code stands for.
    pub fn decode(&self, code: u32) -> String {
        if let Some(text) = self.to_unicode.get(&code) {
            return text.clone();
        }
        if let Some(name) = self.glyph_names.get(&code) {
            if let Some(text) = glyph_name_to_text(name) {
                return text;
            }
        }
        if self.two_byte {
            // An Identity CMap with no /ToUnicode leaves the code meaningless:
            // it is a glyph index into a subset font. Emitting the raw number
            // as a character would be worse than nothing.
            return String::new();
        }
        if self.symbolic && self.base_encoding == BaseEncoding::None {
            return String::new();
        }
        match self.base_encoding {
            BaseEncoding::WinAnsi => win_ansi(code as u8),
            BaseEncoding::MacRoman => mac_roman(code as u8),
            BaseEncoding::Standard | BaseEncoding::None => standard(code as u8),
        }
    }

    /// Text back to codes, for writing an edit into this font.
    ///
    /// Every code the font can draw is inverted, so `encode` is the exact
    /// inverse of [`Font::decode`] wherever a character is drawable at all.
    /// Values can be several characters long — a ligature code standing for
    /// "ffi" — so the caller must match longest-first.
    ///
    /// A subset font can draw only the glyphs it was subsetted with. Text
    /// outside that set has no code, and the honest answer is to refuse the
    /// edit rather than write a code that renders as a blank box.
    pub fn reverse_map(&self) -> HashMap<String, u32> {
        let mut out: HashMap<String, u32> = HashMap::new();

        // Lowest priority first, so the more authoritative source wins.
        if !self.two_byte {
            for code in 0u32..=255 {
                let text = match self.base_encoding {
                    BaseEncoding::WinAnsi => win_ansi(code as u8),
                    BaseEncoding::MacRoman => mac_roman(code as u8),
                    BaseEncoding::Standard => standard(code as u8),
                    BaseEncoding::None => String::new(),
                };
                if !text.is_empty() && text != "\u{fffd}" {
                    out.entry(text).or_insert(code);
                }
            }
        }
        for (code, name) in &self.glyph_names {
            if let Some(text) = glyph_name_to_text(name) {
                if !text.is_empty() {
                    out.insert(text, *code);
                }
            }
        }
        for (code, text) in &self.to_unicode {
            if !text.is_empty() {
                out.insert(text.clone(), *code);
            }
        }

        out
    }

    /// Advance width in glyph space (1/1000 of the font size).
    pub fn width(&self, code: u32) -> f64 {
        self.widths
            .get(&code)
            .copied()
            .unwrap_or(self.default_width)
    }

    /// Load a font from a page's `/Resources /Font` entry.
    pub fn load(document: &PdfDocument, dict: &Dictionary, name: &str) -> Font {
        let subtype = dict
            .get("Subtype")
            .and_then(Object::as_name)
            .unwrap_or("")
            .to_string();

        let mut font = Font::fallback();
        font.name = name.to_string();
        font.two_byte = subtype == "Type0";
        font.subtype = subtype;

        if let Some(to_unicode) = dict.get("ToUnicode") {
            if let Some(data) = document.stream_data(to_unicode) {
                font.to_unicode = parse_to_unicode(&data);
            }
        }

        let descriptor = document
            .resolve_in(dict, "FontDescriptor")
            .and_then(Object::as_dict)
            .cloned();
        font.symbolic = descriptor
            .as_ref()
            .and_then(|d| d.get("Flags"))
            .and_then(Object::as_i64)
            // Bit 3 (value 4) is the symbolic flag; bit 6 (32) is nonsymbolic.
            .map(|flags| flags & 4 != 0 && flags & 32 == 0)
            .unwrap_or(false);

        // The face, for choosing a stand-in when a subset lacks a glyph. A
        // composite font keeps its descriptor on the descendant, so look there
        // too — but only for these fields, not for `symbolic` above, whose
        // meaning for a composite font is settled elsewhere.
        let base = dict
            .get("BaseFont")
            .and_then(Object::as_name)
            .unwrap_or_default();
        font.base_font = match base.split_once('+') {
            Some((tag, rest)) if tag.len() == 6 && tag.chars().all(|c| c.is_ascii_uppercase()) => {
                rest.to_string()
            }
            _ => base.to_string(),
        };
        let style_descriptor = descriptor.clone().or_else(|| {
            document
                .resolve_in(dict, "DescendantFonts")
                .and_then(Object::as_array)
                .and_then(|fonts| fonts.first())
                .and_then(|first| document.resolve(first).as_dict())
                .and_then(|descendant| document.resolve_in(descendant, "FontDescriptor"))
                .and_then(Object::as_dict)
                .cloned()
        });
        if let Some(style) = style_descriptor.as_ref() {
            font.flags = style.get("Flags").and_then(Object::as_i64).unwrap_or(0);
            font.weight = style.get("FontWeight").and_then(Object::as_f64);
            font.italic_angle = style
                .get("ItalicAngle")
                .and_then(Object::as_f64)
                .unwrap_or(0.0);
        }

        if font.two_byte {
            font.load_composite(document, dict);
        } else {
            font.load_simple(document, dict, descriptor.as_ref());
        }

        font
    }

    fn load_simple(
        &mut self,
        document: &PdfDocument,
        dict: &Dictionary,
        descriptor: Option<&Dictionary>,
    ) {
        // A Type3 font's glyphs are content streams and its space is its own;
        // extraction still works through /Encoding and /Widths.
        self.base_encoding = if self.symbolic {
            BaseEncoding::None
        } else {
            BaseEncoding::Standard
        };

        match document.resolve_in(dict, "Encoding") {
            Some(Object::Name(name)) => self.base_encoding = base_encoding_by_name(name),
            Some(Object::Dictionary(encoding)) => {
                if let Some(base) = encoding.get("BaseEncoding").and_then(Object::as_name) {
                    self.base_encoding = base_encoding_by_name(base);
                }
                if let Some(items) = document
                    .resolve_in(encoding, "Differences")
                    .and_then(Object::as_array)
                {
                    // `[1 /A /B 5 /C]`: a number resets the code, names follow.
                    let mut code = 0u32;
                    for item in items {
                        match document.resolve(item) {
                            Object::Integer(value) if *value >= 0 => code = *value as u32,
                            Object::Real(value) if *value >= 0.0 => code = *value as u32,
                            Object::Name(name) => {
                                self.glyph_names.insert(code, name.clone());
                                code = code.wrapping_add(1);
                            }
                            _ => {}
                        }
                    }
                }
            }
            _ => {}
        }

        let first = document
            .resolve_in(dict, "FirstChar")
            .and_then(Object::as_i64)
            .unwrap_or(0)
            .max(0) as u32;
        if let Some(widths) = document
            .resolve_in(dict, "Widths")
            .and_then(Object::as_array)
        {
            for (index, width) in widths.iter().enumerate() {
                if let Some(value) = document.resolve(width).as_f64() {
                    self.widths.insert(first + index as u32, value);
                }
            }
        }

        self.default_width = descriptor
            .and_then(|d| d.get("MissingWidth"))
            .and_then(Object::as_f64)
            // Without /Widths at all — a standard-14 font — nothing in the file
            // states the metrics. Half an em is the conventional stand-in and
            // keeps word spacing plausible.
            .unwrap_or(if self.widths.is_empty() { 500.0 } else { 0.0 });
    }

    fn load_composite(&mut self, document: &PdfDocument, dict: &Dictionary) {
        self.base_encoding = BaseEncoding::None;

        let Some(descendants) = document
            .resolve_in(dict, "DescendantFonts")
            .and_then(Object::as_array)
        else {
            self.default_width = 1000.0;
            return;
        };
        let Some(descendant) = descendants.first().map(|first| document.resolve(first)) else {
            self.default_width = 1000.0;
            return;
        };
        let Some(descendant) = descendant.as_dict() else {
            self.default_width = 1000.0;
            return;
        };

        self.default_width = document
            .resolve_in(descendant, "DW")
            .and_then(Object::as_f64)
            .unwrap_or(1000.0);

        // `/W` is `[ c [w w w] cFirst cLast w ]`, mixing two forms in one array.
        if let Some(items) = document
            .resolve_in(descendant, "W")
            .and_then(Object::as_array)
        {
            let items: Vec<&Object> = items.iter().map(|item| document.resolve(item)).collect();
            let mut index = 0usize;
            while index < items.len() {
                let Some(first) = items[index].as_i64() else {
                    index += 1;
                    continue;
                };
                match items.get(index + 1) {
                    Some(Object::Array(widths)) => {
                        for (offset, width) in widths.iter().enumerate() {
                            if let Some(value) = document.resolve(width).as_f64() {
                                self.widths.insert(first as u32 + offset as u32, value);
                            }
                        }
                        index += 2;
                    }
                    Some(last) => {
                        let last = last.as_i64().unwrap_or(first);
                        let width = items.get(index + 2).and_then(|w| w.as_f64());
                        if let Some(width) = width {
                            // A damaged range could span the whole code space.
                            let end = last.min(first + 65_535);
                            for code in first..=end.max(first) {
                                self.widths.insert(code as u32, width);
                            }
                        }
                        index += 3;
                    }
                    None => break,
                }
            }
        }

        // Every CMap in practical use with a Type0 font — Identity-H and -V,
        // and the UCS-2 families — is two-byte, so that stays as set. The
        // general case is a CMap with its own codespace ranges, which would
        // need parsing; it is vanishingly rare and guessing one-byte for it
        // would break every ordinary CID font.
    }
}

/// Every font in a page's resources, by resource name.
pub fn page_fonts(document: &PdfDocument, resources: &Dictionary) -> HashMap<String, Font> {
    let mut out = HashMap::new();
    let Some(fonts) = document
        .resolve_in(resources, "Font")
        .and_then(Object::as_dict)
    else {
        return out;
    };

    for (name, value) in fonts.iter() {
        if let Some(dict) = document.resolve(value).as_dict() {
            out.insert(name.to_string(), Font::load(document, dict, name));
        }
    }
    out
}

fn base_encoding_by_name(name: &str) -> BaseEncoding {
    match name {
        "WinAnsiEncoding" => BaseEncoding::WinAnsi,
        "MacRomanEncoding" => BaseEncoding::MacRoman,
        _ => BaseEncoding::Standard,
    }
}

// ---------------------------------------------------------------------------
// ToUnicode CMaps
// ---------------------------------------------------------------------------

/// Parse the `bfchar` and `bfrange` sections of a `/ToUnicode` CMap.
///
/// Values are UTF-16BE, and a single code can map to several characters — a
/// ligature code mapping to "ffi" is exactly why the map holds `String` rather
/// than `char`.
fn parse_to_unicode(data: &[u8]) -> HashMap<u32, String> {
    let mut out = HashMap::new();
    let mut lexer = Lexer::new(data);
    let mut pending: Vec<Object> = Vec::new();

    loop {
        let before = lexer.position;
        match lexer.next_token() {
            Token::End => break,
            Token::Object(object) => {
                if pending.len() < 512 {
                    pending.push(object);
                }
            }
            Token::Keyword(keyword) => {
                match keyword.as_str() {
                    "endbfchar" => {
                        for pair in pending.chunks(2) {
                            if let [Object::String(code, _), Object::String(value, _)] = pair {
                                out.insert(be_code(code), utf16be(value));
                            }
                        }
                    }
                    "endbfrange" => {
                        for triple in pending.chunks(3) {
                            match triple {
                                [Object::String(low, _), Object::String(high, _), Object::String(value, _)] =>
                                {
                                    let (low, high) = (be_code(low), be_code(high));
                                    let base = utf16be(value);
                                    for code in low..=high.min(low + 65_535) {
                                        out.insert(code, shift_last(&base, code - low));
                                    }
                                }
                                [Object::String(low, _), Object::String(_, _), Object::Array(values)] =>
                                {
                                    let low = be_code(low);
                                    for (offset, value) in values.iter().enumerate() {
                                        if let Object::String(bytes, _) = value {
                                            out.insert(low + offset as u32, utf16be(bytes));
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
                pending.clear();
            }
        }
        if lexer.position == before {
            lexer.position += 1;
        }
    }

    out
}

/// A big-endian code of one to four bytes.
fn be_code(bytes: &[u8]) -> u32 {
    bytes
        .iter()
        .take(4)
        .fold(0u32, |value, byte| (value << 8) | *byte as u32)
}

/// UTF-16BE, which is what CMap destinations always are.
fn utf16be(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks(2)
        .map(|pair| match pair {
            [high, low] => ((*high as u16) << 8) | *low as u16,
            [only] => *only as u16,
            _ => 0,
        })
        .collect();
    String::from_utf16_lossy(&units)
}

/// `bfrange` advances the *last* unit of the destination across the range.
fn shift_last(base: &str, offset: u32) -> String {
    if offset == 0 {
        return base.to_string();
    }
    let mut units: Vec<u16> = base.encode_utf16().collect();
    if let Some(last) = units.last_mut() {
        *last = last.wrapping_add(offset as u16);
    }
    String::from_utf16_lossy(&units)
}

// ---------------------------------------------------------------------------
// Glyph names and base encodings
// ---------------------------------------------------------------------------

/// A glyph name to the text it stands for.
///
/// The full Adobe glyph list has some 4000 entries; carrying it would be mostly
/// dead weight, because `/Differences` in real files draws from a small set of
/// Latin names, and everything else arrives as `uniXXXX`, which is computable.
fn glyph_name_to_text(name: &str) -> Option<String> {
    if let Some(hex) = name.strip_prefix("uni") {
        // `uni0041` and, rarely, several concatenated code points.
        if hex.len() >= 4 && hex.len() % 4 == 0 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
            let text: String = hex
                .as_bytes()
                .chunks(4)
                .filter_map(|chunk| {
                    let value = u32::from_str_radix(std::str::from_utf8(chunk).ok()?, 16).ok()?;
                    char::from_u32(value)
                })
                .collect();
            if !text.is_empty() {
                return Some(text);
            }
        }
    }
    if let Some(hex) = name.strip_prefix('u') {
        if (4..=6).contains(&hex.len()) && hex.chars().all(|c| c.is_ascii_hexdigit()) {
            if let Some(ch) = u32::from_str_radix(hex, 16).ok().and_then(char::from_u32) {
                return Some(ch.to_string());
            }
        }
    }
    // `g12`, `cid7`, `index42`: a glyph index, which carries no meaning without
    // the font program. Better to yield nothing than an invented character.
    if name
        .strip_prefix("g")
        .or_else(|| name.strip_prefix("cid"))
        .or_else(|| name.strip_prefix("index"))
        .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()))
    {
        return Some(String::new());
    }

    // A name with a suffix — `a.sc`, `one.oldstyle` — means the base glyph.
    let base = name.split('.').next().unwrap_or(name);
    AGL.iter()
        .find(|(glyph, _)| *glyph == base)
        .map(|(_, text)| (*text).to_string())
}

/// The Latin part of the Adobe glyph list — the names `/Differences` actually
/// uses.
const AGL: &[(&str, &str)] = &[
    ("space", " "),
    ("exclam", "!"),
    ("quotedbl", "\""),
    ("numbersign", "#"),
    ("dollar", "$"),
    ("percent", "%"),
    ("ampersand", "&"),
    ("quotesingle", "'"),
    ("quoteright", "\u{2019}"),
    ("quoteleft", "\u{2018}"),
    ("parenleft", "("),
    ("parenright", ")"),
    ("asterisk", "*"),
    ("plus", "+"),
    ("comma", ","),
    ("hyphen", "-"),
    ("period", "."),
    ("slash", "/"),
    ("zero", "0"),
    ("one", "1"),
    ("two", "2"),
    ("three", "3"),
    ("four", "4"),
    ("five", "5"),
    ("six", "6"),
    ("seven", "7"),
    ("eight", "8"),
    ("nine", "9"),
    ("colon", ":"),
    ("semicolon", ";"),
    ("less", "<"),
    ("equal", "="),
    ("greater", ">"),
    ("question", "?"),
    ("at", "@"),
    ("bracketleft", "["),
    ("backslash", "\\"),
    ("bracketright", "]"),
    ("asciicircum", "^"),
    ("underscore", "_"),
    ("grave", "`"),
    ("braceleft", "{"),
    ("bar", "|"),
    ("braceright", "}"),
    ("asciitilde", "~"),
    ("quotedblleft", "\u{201c}"),
    ("quotedblright", "\u{201d}"),
    ("quotedblbase", "\u{201e}"),
    ("quotesinglbase", "\u{201a}"),
    ("endash", "\u{2013}"),
    ("emdash", "\u{2014}"),
    ("bullet", "\u{2022}"),
    ("ellipsis", "\u{2026}"),
    ("dagger", "\u{2020}"),
    ("daggerdbl", "\u{2021}"),
    ("perthousand", "\u{2030}"),
    ("guilsinglleft", "\u{2039}"),
    ("guilsinglright", "\u{203a}"),
    ("guillemotleft", "\u{00ab}"),
    ("guillemotright", "\u{00bb}"),
    ("fi", "\u{fb01}"),
    ("fl", "\u{fb02}"),
    ("ff", "\u{fb00}"),
    ("ffi", "\u{fb03}"),
    ("ffl", "\u{fb04}"),
    ("nbspace", "\u{00a0}"),
    ("exclamdown", "\u{00a1}"),
    ("cent", "\u{00a2}"),
    ("sterling", "\u{00a3}"),
    ("currency", "\u{00a4}"),
    ("yen", "\u{00a5}"),
    ("brokenbar", "\u{00a6}"),
    ("section", "\u{00a7}"),
    ("dieresis", "\u{00a8}"),
    ("copyright", "\u{00a9}"),
    ("ordfeminine", "\u{00aa}"),
    ("logicalnot", "\u{00ac}"),
    ("registered", "\u{00ae}"),
    ("macron", "\u{00af}"),
    ("degree", "\u{00b0}"),
    ("plusminus", "\u{00b1}"),
    ("acute", "\u{00b4}"),
    ("mu", "\u{00b5}"),
    ("paragraph", "\u{00b6}"),
    ("periodcentered", "\u{00b7}"),
    ("cedilla", "\u{00b8}"),
    ("ordmasculine", "\u{00ba}"),
    ("onequarter", "\u{00bc}"),
    ("onehalf", "\u{00bd}"),
    ("threequarters", "\u{00be}"),
    ("questiondown", "\u{00bf}"),
    ("Agrave", "\u{00c0}"),
    ("Aacute", "\u{00c1}"),
    ("Acircumflex", "\u{00c2}"),
    ("Atilde", "\u{00c3}"),
    ("Adieresis", "\u{00c4}"),
    ("Aring", "\u{00c5}"),
    ("AE", "\u{00c6}"),
    ("Ccedilla", "\u{00c7}"),
    ("Egrave", "\u{00c8}"),
    ("Eacute", "\u{00c9}"),
    ("Ecircumflex", "\u{00ca}"),
    ("Edieresis", "\u{00cb}"),
    ("Igrave", "\u{00cc}"),
    ("Iacute", "\u{00cd}"),
    ("Icircumflex", "\u{00ce}"),
    ("Idieresis", "\u{00cf}"),
    ("Eth", "\u{00d0}"),
    ("Ntilde", "\u{00d1}"),
    ("Ograve", "\u{00d2}"),
    ("Oacute", "\u{00d3}"),
    ("Ocircumflex", "\u{00d4}"),
    ("Otilde", "\u{00d5}"),
    ("Odieresis", "\u{00d6}"),
    ("multiply", "\u{00d7}"),
    ("Oslash", "\u{00d8}"),
    ("Ugrave", "\u{00d9}"),
    ("Uacute", "\u{00da}"),
    ("Ucircumflex", "\u{00db}"),
    ("Udieresis", "\u{00dc}"),
    ("Yacute", "\u{00dd}"),
    ("Thorn", "\u{00de}"),
    ("germandbls", "\u{00df}"),
    ("agrave", "\u{00e0}"),
    ("aacute", "\u{00e1}"),
    ("acircumflex", "\u{00e2}"),
    ("atilde", "\u{00e3}"),
    ("adieresis", "\u{00e4}"),
    ("aring", "\u{00e5}"),
    ("ae", "\u{00e6}"),
    ("ccedilla", "\u{00e7}"),
    ("egrave", "\u{00e8}"),
    ("eacute", "\u{00e9}"),
    ("ecircumflex", "\u{00ea}"),
    ("edieresis", "\u{00eb}"),
    ("igrave", "\u{00ec}"),
    ("iacute", "\u{00ed}"),
    ("icircumflex", "\u{00ee}"),
    ("idieresis", "\u{00ef}"),
    ("eth", "\u{00f0}"),
    ("ntilde", "\u{00f1}"),
    ("ograve", "\u{00f2}"),
    ("oacute", "\u{00f3}"),
    ("ocircumflex", "\u{00f4}"),
    ("otilde", "\u{00f5}"),
    ("odieresis", "\u{00f6}"),
    ("divide", "\u{00f7}"),
    ("oslash", "\u{00f8}"),
    ("ugrave", "\u{00f9}"),
    ("uacute", "\u{00fa}"),
    ("ucircumflex", "\u{00fb}"),
    ("udieresis", "\u{00fc}"),
    ("yacute", "\u{00fd}"),
    ("thorn", "\u{00fe}"),
    ("ydieresis", "\u{00ff}"),
    ("Euro", "\u{20ac}"),
    ("trademark", "\u{2122}"),
    ("minus", "\u{2212}"),
    ("fraction", "\u{2044}"),
    ("florin", "\u{0192}"),
    ("OE", "\u{0152}"),
    ("oe", "\u{0153}"),
    ("Scaron", "\u{0160}"),
    ("scaron", "\u{0161}"),
    ("Ydieresis", "\u{0178}"),
    ("Zcaron", "\u{017d}"),
    ("zcaron", "\u{017e}"),
    ("circumflex", "\u{02c6}"),
    ("tilde", "\u{02dc}"),
];

/// WinAnsiEncoding, which is CP1252: Latin-1 apart from 0x80–0x9F.
fn win_ansi(code: u8) -> String {
    const HIGH: [char; 32] = [
        '\u{20ac}', '\u{fffd}', '\u{201a}', '\u{0192}', '\u{201e}', '\u{2026}', '\u{2020}',
        '\u{2021}', '\u{02c6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{fffd}',
        '\u{017d}', '\u{fffd}', '\u{fffd}', '\u{2018}', '\u{2019}', '\u{201c}', '\u{201d}',
        '\u{2022}', '\u{2013}', '\u{2014}', '\u{02dc}', '\u{2122}', '\u{0161}', '\u{203a}',
        '\u{0153}', '\u{fffd}', '\u{017e}', '\u{0178}',
    ];
    match code {
        0x80..=0x9f => HIGH[(code - 0x80) as usize].to_string(),
        _ => (code as char).to_string(),
    }
}

/// MacRomanEncoding above 0x7F.
fn mac_roman(code: u8) -> String {
    const HIGH: [char; 128] = [
        'Ä', 'Å', 'Ç', 'É', 'Ñ', 'Ö', 'Ü', 'á', 'à', 'â', 'ä', 'ã', 'å', 'ç', 'é', 'è', 'ê', 'ë',
        'í', 'ì', 'î', 'ï', 'ñ', 'ó', 'ò', 'ô', 'ö', 'õ', 'ú', 'ù', 'û', 'ü', '†', '°', '¢', '£',
        '§', '•', '¶', 'ß', '®', '©', '™', '´', '¨', '≠', 'Æ', 'Ø', '∞', '±', '≤', '≥', '¥', 'µ',
        '∂', '∑', '∏', 'π', '∫', 'ª', 'º', 'Ω', 'æ', 'ø', '¿', '¡', '¬', '√', 'ƒ', '≈', '∆', '«',
        '»', '…', '\u{00a0}', 'À', 'Ã', 'Õ', 'Œ', 'œ', '–', '—', '“', '”', '‘', '’', '÷', '◊', 'ÿ',
        'Ÿ', '⁄', '€', '‹', '›', 'ﬁ', 'ﬂ', '‡', '·', '‚', '„', '‰', 'Â', 'Ê', 'Á', 'Ë', 'È', 'Í',
        'Î', 'Ï', 'Ì', 'Ó', 'Ô', '\u{f8ff}', 'Ò', 'Ú', 'Û', 'Ù', 'ı', 'ˆ', '˜', '¯', '˘', '˙', '˚',
        '¸', '˝', '˛', 'ˇ',
    ];
    if code < 0x80 {
        (code as char).to_string()
    } else {
        HIGH[(code - 0x80) as usize].to_string()
    }
}

/// StandardEncoding — ASCII below 0x80 apart from the quotes, and typographic
/// punctuation above it.
fn standard(code: u8) -> String {
    match code {
        0x27 => "\u{2019}".to_string(), // quoteright, not apostrophe
        0x60 => "\u{2018}".to_string(), // quoteleft, not grave
        0x00..=0x7e => (code as char).to_string(),
        0xa1 => "\u{00a1}".to_string(),
        0xa2 => "\u{00a2}".to_string(),
        0xa3 => "\u{00a3}".to_string(),
        0xa4 => "\u{2044}".to_string(),
        0xa5 => "\u{00a5}".to_string(),
        0xa7 => "\u{00a7}".to_string(),
        0xa8 => "\u{00a4}".to_string(),
        0xa9 => "'".to_string(),
        0xaa => "\u{201c}".to_string(),
        0xab => "\u{00ab}".to_string(),
        0xac => "\u{2039}".to_string(),
        0xad => "\u{203a}".to_string(),
        0xae => "\u{fb01}".to_string(),
        0xaf => "\u{fb02}".to_string(),
        0xb1 => "\u{2013}".to_string(),
        0xb2 => "\u{2020}".to_string(),
        0xb3 => "\u{2021}".to_string(),
        0xb4 => "\u{00b7}".to_string(),
        0xb6 => "\u{00b6}".to_string(),
        0xb7 => "\u{2022}".to_string(),
        0xba => "\u{201d}".to_string(),
        0xbb => "\u{00bb}".to_string(),
        0xbc => "\u{2026}".to_string(),
        0xbd => "\u{2030}".to_string(),
        0xd0 => "\u{2014}".to_string(),
        0xe1 => "\u{00c6}".to_string(),
        0xe9 => "\u{00d8}".to_string(),
        0xf1 => "\u{00e6}".to_string(),
        0xf9 => "\u{00f8}".to_string(),
        _ => String::new(),
    }
}
