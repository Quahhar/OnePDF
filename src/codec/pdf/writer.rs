//! Writing a PDF from text.
//!
//! # Scope, deliberately
//!
//! This writes the kind of PDF Titan *creates* — a plain, paginated text
//! document. It is not a general PDF writer and cannot re-emit a file that came
//! from somewhere else, which is exactly the point: rebuilding a foreign PDF
//! from an extracted text model would throw away its graphics, its fonts, its
//! forms and its annotations. Documents Titan did not author are read-only for
//! now, and the codec says so rather than quietly destroying them.
//!
//! # Round-tripping is a hard requirement, not a nice-to-have
//!
//! Whatever this writes must read back through [`super::text`] as the same
//! string, because "create a document, save it, open it" is the first thing
//! anyone does. Two details carry that:
//!
//! * A **`/ToUnicode` map** is written even though the font is Helvetica with a
//!   standard encoding. Without it, extraction would fall back to guessing from
//!   the encoding name and the CP1252 range 0x80–0x9F would come back wrong.
//! * An **empty line is drawn as a single space**, so it produces a positioned
//!   item. A line with nothing in it draws nothing, and a line that draws
//!   nothing does not exist to a reader — blank lines would silently vanish.
//!
//! # What cannot be written is refused, not mangled
//!
//! The standard-14 fonts cover CP1252 and nothing else. Text outside it is
//! reported as an error rather than substituted, because a save that silently
//! replaces a user's characters with `?` is the one failure an editor must
//! never have.

use super::embed::{EmbeddedFont, FontSubset, ShapedGlyph};
use super::fontset::FontSet;
use super::object::{write_object, Object};
use crate::core::error::{CoreError, Result};

/// Points from the page edge to the text.
const MARGIN: f64 = 72.0;
const FONT_SIZE: f64 = 12.0;
const LEADING: f64 = 14.0;
const PAGE_WIDTH: f64 = 612.0;
const PAGE_HEIGHT: f64 = 792.0;

/// Lines that fit on one page.
fn lines_per_page() -> usize {
    (((PAGE_HEIGHT - 2.0 * MARGIN) / LEADING).floor() as usize).max(1)
}

/// Build a PDF containing `text`, one line per line.
pub fn write_text_pdf(text: &str) -> Result<Vec<u8>> {
    write_text_pdf_with(text, None)
}

/// Build one genuinely empty page at an explicit point size.
///
/// Image-to-PDF starts here rather than from `write_text_pdf("")`: the text
/// writer deliberately draws a space so an empty paragraph survives text
/// round-tripping, but an image page must not acquire a fake text layer that
/// stops OCR routing.
pub(crate) fn write_blank_page_pdf(width: f64, height: f64) -> Result<Vec<u8>> {
    if !width.is_finite()
        || !height.is_finite()
        || !(1.0..=200_000.0).contains(&width)
        || !(1.0..=200_000.0).contains(&height)
    {
        return Err(CoreError::Encode(
            "a PDF page must have finite width and height from 1 through 200000 points".to_string(),
        ));
    }
    let mut file = PdfWriter::new(5);
    file.write_header();
    file.object(1, "<< /Type /Catalog /Pages 2 0 R /TitanSimpleText true >>");
    file.object(2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    file.object(
        3,
        &format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width:.6} {height:.6}] /Resources << >> /Contents 4 0 R >>"
        ),
    );
    file.stream(4, b"");
    file.object(
        5,
        "<< /Producer (Titan) /Creator (Titan) /CreationDate (D:19700101000000Z) >>",
    );
    Ok(file.finish(1, 5))
}

/// Build a PDF containing `text`, drawing it with `font` when the standard
/// Helvetica cannot.
///
/// Text that fits CP1252 produces exactly the bytes it always did, whether or
/// not a font is supplied: a document that only ever holds Western European
/// text never grows an embedded font program, which on a phone is the
/// difference between a few kilobytes and a few megabytes.
pub fn write_text_pdf_with(text: &str, font: Option<&EmbeddedFont>) -> Result<Vec<u8>> {
    write_text_pdf_with_fonts(text, &FontSet::only(font.cloned()))
}

/// The same, drawing text Helvetica cannot with the first of `fonts` that has
/// every character of it.
pub fn write_text_pdf_with_fonts(text: &str, fonts: &FontSet) -> Result<Vec<u8>> {
    let lines: Vec<&str> = text.split('\n').collect();
    match lines
        .iter()
        .map(|line| encode_cp1252(line))
        .collect::<Result<Vec<Vec<u8>>>>()
    {
        Ok(encoded) => write_standard_pdf(&encoded),
        Err(refusal) => match fonts.for_text(&lines.concat()) {
            Some(font) => write_embedded_pdf(&lines, &font),
            None => Err(refusal),
        },
    }
}

/// The largest object number a file with these pages will use.
///
/// Each page is two objects — the page and its content stream — so the last one
/// is the content stream of the last page. Sizing the xref one slot beyond this
/// declares an object that is not in the file and points it at byte 0, which a
/// strict reader treats as damage. That has happened here before.
fn highest_object(first_page: u32, page_count: usize) -> usize {
    first_page as usize + page_count * 2 - 1
}

/// Split lines into pages, keeping at least one page for an empty document.
fn paginate<T>(lines: &[T]) -> Vec<&[T]> {
    let pages: Vec<&[T]> = lines.chunks(lines_per_page()).collect();
    if pages.is_empty() {
        vec![lines]
    } else {
        pages
    }
}

/// The standard-14 path: no embedded font program at all.
fn write_standard_pdf(encoded: &[Vec<u8>]) -> Result<Vec<u8>> {
    let pages = paginate(encoded);

    // Fixed object numbers, so the page objects can reference them before they
    // are written.
    let catalog = 1u32;
    let page_tree = 2u32;
    let font = 3u32;
    let to_unicode = 4u32;
    let info = 5u32;
    let first_page = 6u32;

    let page_ids: Vec<u32> = (0..pages.len())
        .map(|i| first_page + i as u32 * 2)
        .collect();

    let mut file = PdfWriter::new(highest_object(first_page, pages.len()));
    file.write_header();
    write_catalog_and_tree(&mut file, catalog, page_tree, &page_ids);
    file.object(
        font,
        &format!(
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica \
             /Encoding /WinAnsiEncoding /ToUnicode {to_unicode} 0 R >>"
        ),
    );
    file.stream(to_unicode, TO_UNICODE_CMAP.as_bytes());
    write_info(&mut file, info);

    for (index, page_lines) in pages.iter().enumerate() {
        let page_id = page_ids[index];
        write_page(&mut file, page_id, page_tree, font);
        file.stream(page_id + 1, &content_stream(page_lines));
    }

    Ok(file.finish(catalog, info))
}

/// The embedded path: one Type0/CIDFontType2 font drawing the whole document.
///
/// Every line goes through the embedded font, including the lines that would
/// have fitted CP1252. Mixing the two per line would save a little space and
/// cost a second resource, a second `Tf` per run and two width models to keep
/// consistent; a document that needs the font at all is going to carry it.
fn write_embedded_pdf(lines: &[&str], font: &EmbeddedFont) -> Result<Vec<u8>> {
    let shaped: Vec<Vec<ShapedGlyph>> = lines
        .iter()
        .map(|line| font.map_text(line))
        .collect::<Result<_>>()?;
    // An empty line still has to draw something or it leaves no trace for a
    // reader to find. Under `Identity-H` a string holds glyph ids, not
    // characters, so the blank is the font's own space glyph — fabricating one
    // would write `.notdef` and map it back to a space in `/ToUnicode`.
    //
    // Asked for only when a line is actually empty. A font is free to have no
    // space glyph, and refusing a document that never needed one would be a
    // refusal invented by this function rather than by the file.
    let blank = if shaped.iter().any(Vec::is_empty) {
        font.map_text(" ")?
    } else {
        Vec::new()
    };
    // A glyph gets its subset number the first time it is encoded, so every
    // line is encoded before the subset is written.
    let mut subset = FontSubset::new(std::sync::Arc::new(font.clone()));
    let blank = subset.encode(&blank);
    let encoded: Vec<Vec<u8>> = shaped
        .iter()
        .map(|line| {
            if line.is_empty() {
                blank.clone()
            } else {
                subset.encode(line)
            }
        })
        .collect();
    let pages = paginate(&encoded);

    let catalog = 1u32;
    let page_tree = 2u32;
    // The font's own objects come next, so their count does not have to be
    // known here — `to_pdf_objects` allocates them and reports what it used.
    let mut next = 3u32;
    let (font_id, font_objects) = subset.to_pdf_objects(&mut next)?;
    let info = next;
    let first_page = next + 1;

    let page_ids: Vec<u32> = (0..pages.len())
        .map(|i| first_page + i as u32 * 2)
        .collect();

    let mut file = PdfWriter::new(highest_object(first_page, pages.len()));
    file.write_header();
    write_catalog_and_tree(&mut file, catalog, page_tree, &page_ids);
    for (id, object) in &font_objects {
        file.raw_object(id.0, object);
    }
    write_info(&mut file, info);

    for (index, page_lines) in pages.iter().enumerate() {
        let page_id = page_ids[index];
        write_page(&mut file, page_id, page_tree, font_id.0);
        file.stream(page_id + 1, &embedded_content_stream(page_lines));
    }

    Ok(file.finish(catalog, info))
}

/// A one-page PDF of single characters in one face, for measuring their ink.
///
/// Character `i` is drawn at `size` with its origin `pitch * i + pitch / 4`
/// from the left and `baseline` up from the bottom of a page `height` tall and
/// `pitch` wide per character. `font` is the face to draw with; `None` is the
/// standard sans, which then has to be able to encode every character.
pub(crate) fn glyph_sample_pdf(
    chars: &[char],
    font: Option<&EmbeddedFont>,
    size: f64,
    pitch: f64,
    height: f64,
    baseline: f64,
) -> Result<Vec<u8>> {
    let width = chars.len().max(1) as f64 * pitch;
    let catalog = 1u32;
    let page_tree = 2u32;
    let mut next = 3u32;
    let (font_id, font_objects, codes) = match font {
        None => {
            let codes = chars
                .iter()
                .map(|character| {
                    let bytes = encode_cp1252(&character.to_string())?;
                    let mut out = vec![b'('];
                    escape_literal(&bytes, &mut out);
                    out.push(b')');
                    Ok(out)
                })
                .collect::<Result<Vec<Vec<u8>>>>()?;
            let id = next;
            next += 1;
            (id, Vec::new(), codes)
        }
        Some(font) => {
            let mut subset = FontSubset::new(std::sync::Arc::new(font.clone()));
            let codes = chars
                .iter()
                .map(|character| Ok(subset.encode(&font.map_text(&character.to_string())?)))
                .collect::<Result<Vec<Vec<u8>>>>()?;
            let (id, objects) = subset.to_pdf_objects(&mut next)?;
            (id.0, objects, codes)
        }
    };
    let info = next;
    let page = next + 1;
    let content = next + 2;

    let mut file = PdfWriter::new(content as usize);
    file.write_header();
    write_catalog_and_tree(&mut file, catalog, page_tree, &[page]);
    if font.is_none() {
        file.object(
            font_id,
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
        );
    }
    for (id, object) in &font_objects {
        file.raw_object(id.0, object);
    }
    write_info(&mut file, info);
    file.object(
        page,
        &format!(
            "<< /Type /Page /Parent {page_tree} 0 R /MediaBox [0 0 {width} {height}] \
             /Resources << /Font << /F1 {font_id} 0 R >> >> /Contents {content} 0 R >>"
        ),
    );
    let mut stream = Vec::new();
    for (index, code) in codes.iter().enumerate() {
        stream.extend_from_slice(
            format!(
                "BT /F1 {size} Tf 1 0 0 1 {} {baseline} Tm ",
                pitch * index as f64 + pitch / 4.0
            )
            .as_bytes(),
        );
        stream.extend_from_slice(code);
        stream.extend_from_slice(b" Tj ET\n");
    }
    file.stream(content, &stream);
    Ok(file.finish(catalog, info))
}

/// A face to draw sample words in.
pub(crate) enum SampleFace<'a> {
    /// A standard face every reader supplies, by its base font name.
    Standard(&'a str),
    /// A face embedded in the sample, subset to the words.
    Embedded(std::sync::Arc<EmbeddedFont>),
}

/// A one-page PDF of words in one face, for measuring their ink.
///
/// Word `i` is drawn at `size`, its origin `size` in from the left edge and its
/// baseline `pitch * (i + 1)` down from the top of a page `width` wide and
/// `pitch * (words + 1)` tall. A standard face has to be able to encode every
/// word, and an embedded face to map it.
pub(crate) fn text_sample_pdf(
    words: &[&str],
    face: SampleFace<'_>,
    size: f64,
    width: f64,
    pitch: f64,
) -> Result<Vec<u8>> {
    let height = pitch * (words.len() + 1) as f64;
    let catalog = 1u32;
    let page_tree = 2u32;
    let mut next = 3u32;
    let (font_id, font_objects, codes) = match &face {
        SampleFace::Standard(_) => {
            let codes = words
                .iter()
                .map(|word| {
                    let bytes = encode_cp1252(word)?;
                    let mut out = vec![b'('];
                    escape_literal(&bytes, &mut out);
                    out.push(b')');
                    Ok(out)
                })
                .collect::<Result<Vec<Vec<u8>>>>()?;
            let id = next;
            next += 1;
            (id, Vec::new(), codes)
        }
        SampleFace::Embedded(font) => {
            let mut subset = FontSubset::new(font.clone());
            let codes = words
                .iter()
                .map(|word| Ok(subset.encode(&font.map_text(word)?)))
                .collect::<Result<Vec<Vec<u8>>>>()?;
            let (id, objects) = subset.to_pdf_objects(&mut next)?;
            (id.0, objects, codes)
        }
    };
    let info = next;
    let page = next + 1;
    let content = next + 2;

    let mut file = PdfWriter::new(content as usize);
    file.write_header();
    write_catalog_and_tree(&mut file, catalog, page_tree, &[page]);
    if let SampleFace::Standard(base_font) = face {
        file.object(
            font_id,
            &format!(
                "<< /Type /Font /Subtype /Type1 /BaseFont /{base_font} /Encoding /WinAnsiEncoding >>"
            ),
        );
    }
    for (id, object) in &font_objects {
        file.raw_object(id.0, object);
    }
    write_info(&mut file, info);
    file.object(
        page,
        &format!(
            "<< /Type /Page /Parent {page_tree} 0 R /MediaBox [0 0 {width} {height}] \
             /Resources << /Font << /F1 {font_id} 0 R >> >> /Contents {content} 0 R >>"
        ),
    );
    let mut stream = Vec::new();
    for (index, code) in codes.iter().enumerate() {
        let baseline = height - pitch * (index + 1) as f64;
        stream.extend_from_slice(
            format!("BT /F1 {size} Tf 1 0 0 1 {size} {baseline} Tm ").as_bytes(),
        );
        stream.extend_from_slice(code);
        stream.extend_from_slice(b" Tj ET\n");
    }
    file.stream(content, &stream);
    Ok(file.finish(catalog, info))
}

fn write_catalog_and_tree(file: &mut PdfWriter, catalog: u32, page_tree: u32, page_ids: &[u32]) {
    let kids = page_ids
        .iter()
        .map(|id| format!("{id} 0 R"))
        .collect::<Vec<_>>()
        .join(" ");
    file.object(
        catalog,
        &format!(
            "<< /Type /Catalog /Pages {page_tree} 0 R /{} true >>",
            super::TITAN_MARKER
        ),
    );
    file.object(
        page_tree,
        &format!(
            "<< /Type /Pages /Count {} /Kids [{kids}] >>",
            page_ids.len()
        ),
    );
}

fn write_info(file: &mut PdfWriter, info: u32) {
    file.object(
        info,
        "<< /Producer (Titan) /Creator (Titan by TensorActivity) >>",
    );
}

fn write_page(file: &mut PdfWriter, page_id: u32, page_tree: u32, font: u32) {
    let content_id = page_id + 1;
    file.object(
        page_id,
        &format!(
            "<< /Type /Page /Parent {page_tree} 0 R \
             /MediaBox [0 0 {PAGE_WIDTH} {PAGE_HEIGHT}] \
             /Resources << /Font << /F1 {font} 0 R >> >> \
             /Contents {content_id} 0 R >>"
        ),
    );
}

/// The drawing program for one page.
fn content_stream(lines: &[Vec<u8>]) -> Vec<u8> {
    let mut out = begin_text();
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            out.extend_from_slice(b"T*\n");
        }
        out.push(b'(');
        // An empty line still has to draw something, or it leaves no trace for
        // a reader to find. A space is invisible and extracts as nothing.
        if line.is_empty() {
            out.push(b' ');
        } else {
            escape_literal(line, &mut out);
        }
        out.extend_from_slice(b") Tj\n");
    }
    out.extend_from_slice(b"ET\n");
    out
}

/// The same program, drawn through an `Identity-H` font.
///
/// Strings are glyph ids, not characters, so an empty line cannot be a literal
/// space — it is the space *glyph*, looked up in the font like any other.
fn embedded_content_stream(lines: &[Vec<u8>]) -> Vec<u8> {
    let mut out = begin_text();
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            out.extend_from_slice(b"T*\n");
        }
        out.extend_from_slice(line);
        out.extend_from_slice(b" Tj\n");
    }
    out.extend_from_slice(b"ET\n");
    out
}

fn begin_text() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"BT\n");
    out.extend_from_slice(format!("/F1 {FONT_SIZE} Tf\n{LEADING} TL\n").as_bytes());
    out.extend_from_slice(format!("{MARGIN} {} Td\n", PAGE_HEIGHT - MARGIN - FONT_SIZE).as_bytes());
    out
}

/// Escape a byte string for a PDF literal string.
fn escape_literal(bytes: &[u8], out: &mut Vec<u8>) {
    for &byte in bytes {
        match byte {
            b'(' | b')' | b'\\' => {
                out.push(b'\\');
                out.push(byte);
            }
            b'\r' => out.extend_from_slice(b"\\r"),
            b'\n' => out.extend_from_slice(b"\\n"),
            b'\t' => out.extend_from_slice(b"\\t"),
            _ => out.push(byte),
        }
    }
}

/// Encode to CP1252, refusing anything it cannot represent.
pub(crate) fn encode_cp1252(text: &str) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len());
    for ch in text.chars() {
        let byte = match ch {
            '\u{0000}'..='\u{00ff}' => ch as u32 as u8,
            _ => match CP1252_HIGH.iter().position(|c| *c == ch) {
                Some(index) => 0x80 + index as u8,
                None => {
                    return Err(CoreError::Encode(format!(
                        "Titan's PDF writer cannot encode {ch:?}: a created PDF uses the \
                         standard Helvetica font, which covers Western European text only"
                    )))
                }
            },
        };
        out.push(byte);
    }
    Ok(out)
}

/// CP1252's 0x80–0x9F, where it differs from Latin-1.
const CP1252_HIGH: [char; 32] = [
    '\u{20ac}', '\u{fffd}', '\u{201a}', '\u{0192}', '\u{201e}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{02c6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{fffd}', '\u{017d}', '\u{fffd}',
    '\u{fffd}', '\u{2018}', '\u{2019}', '\u{201c}', '\u{201d}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{02dc}', '\u{2122}', '\u{0161}', '\u{203a}', '\u{0153}', '\u{fffd}', '\u{017e}', '\u{0178}',
];

/// Codes to characters, so extraction is exact rather than inferred.
const TO_UNICODE_CMAP: &str = r#"/CIDInit /ProcSet findresource begin
12 dict begin
begincmap
/CMapName /Titan-WinAnsi def
/CMapType 2 def
1 begincodespacerange
<00> <FF>
endcodespacerange
2 beginbfrange
<00> <7F> <0000>
<A0> <FF> <00A0>
endbfrange
32 beginbfchar
<80> <20AC>
<81> <FFFD>
<82> <201A>
<83> <0192>
<84> <201E>
<85> <2026>
<86> <2020>
<87> <2021>
<88> <02C6>
<89> <2030>
<8A> <0160>
<8B> <2039>
<8C> <0152>
<8D> <FFFD>
<8E> <017D>
<8F> <FFFD>
<90> <FFFD>
<91> <2018>
<92> <2019>
<93> <201C>
<94> <201D>
<95> <2022>
<96> <2013>
<97> <2014>
<98> <02DC>
<99> <2122>
<9A> <0161>
<9B> <203A>
<9C> <0153>
<9D> <FFFD>
<9E> <017E>
<9F> <0178>
endbfchar
endcmap
CMapName currentdict /CMap defineresource pop
end
end"#;

/// Assembles the file and its cross-reference table.
pub(crate) struct PdfWriter {
    bytes: Vec<u8>,
    /// Byte offset of each object, indexed by object number.
    offsets: Vec<usize>,
}

impl PdfWriter {
    /// `highest` is the largest object number the file will use.
    ///
    /// The table length is that plus one, for the free entry at 0. Every slot
    /// is emitted as an in-use xref entry, so one spare slot would declare an
    /// object that is not in the file and point it at byte 0 — which a strict
    /// reader treats as damage, and which once stopped Titan from editing its
    /// own files.
    pub(crate) fn new(highest: usize) -> Self {
        PdfWriter {
            bytes: Vec::new(),
            offsets: vec![0; highest + 1],
        }
    }

    pub(crate) fn write_header(&mut self) {
        self.bytes.extend_from_slice(b"%PDF-1.7\n");
        // A comment of high bytes marks the file as binary, so tools that
        // transfer it do not "helpfully" translate its line endings.
        self.bytes.extend_from_slice(b"%\xE2\xE3\xCF\xD3\n");
    }

    pub(crate) fn object(&mut self, number: u32, body: &str) {
        self.begin(number);
        self.bytes.extend_from_slice(body.as_bytes());
        self.bytes.extend_from_slice(b"\nendobj\n");
    }

    /// Write an already-built object, for the parts of the file that come from
    /// the shared object model rather than from a format string here.
    pub(crate) fn raw_object(&mut self, number: u32, object: &Object) {
        self.begin(number);
        write_object(object, &mut self.bytes);
        self.bytes.extend_from_slice(b"\nendobj\n");
    }

    pub(crate) fn stream(&mut self, number: u32, data: &[u8]) {
        self.begin(number);
        self.bytes
            .extend_from_slice(format!("<< /Length {} >>\nstream\n", data.len()).as_bytes());
        self.bytes.extend_from_slice(data);
        self.bytes.extend_from_slice(b"\nendstream\nendobj\n");
    }

    fn begin(&mut self, number: u32) {
        if (number as usize) < self.offsets.len() {
            self.offsets[number as usize] = self.bytes.len();
        }
        self.bytes
            .extend_from_slice(format!("{number} 0 obj\n").as_bytes());
    }

    pub(crate) fn finish(mut self, catalog: u32, info: u32) -> Vec<u8> {
        let xref_offset = self.bytes.len();
        let count = self.offsets.len();

        self.bytes
            .extend_from_slice(format!("xref\n0 {count}\n").as_bytes());
        // Entries are exactly 20 bytes, including the two-byte terminator —
        // readers seek into this table by multiplication, so the padding is
        // load-bearing rather than cosmetic.
        self.bytes.extend_from_slice(b"0000000000 65535 f \n");
        for offset in self.offsets.iter().skip(1) {
            self.bytes
                .extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }

        self.bytes.extend_from_slice(
            format!(
                "trailer\n<< /Size {count} /Root {catalog} 0 R /Info {info} 0 R >>\n\
                 startxref\n{xref_offset}\n%%EOF\n"
            )
            .as_bytes(),
        );
        self.bytes
    }
}
