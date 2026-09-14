//! Write formatted paragraphs out as a PDF.
//!
//! The export path: a Word document, a Markdown file or anything else that can
//! produce [`FormattedParagraph`]s becomes a paginated, laid-out PDF.
//!
//! This is a different job from [`super::writer`], which writes one line of
//! plain text per line at a fixed size. Here every run carries its own weight,
//! slant and size, so lines have to be measured and wrapped rather than
//! counted, and pages break on accumulated height rather than on a line count.
//!
//! The standard-14 fonts remain the default. A caller may explicitly supply an
//! embeddable font for runs WinAnsi cannot draw; Western text still uses the
//! standard faces, so selecting a font does not make an ASCII export grow by a
//! font program. Missing glyphs and restricted embedding licences refuse.

use super::embed::{EmbeddedFont, FontSubset, ShapedGlyph};
use super::font::Font;
use super::writer::{encode_cp1252, PdfWriter};
use crate::codec::ooxml::docx_format::{FormattedParagraph, FormattedRun};
use crate::core::error::Result;

const PAGE_WIDTH: f64 = 612.0;
const PAGE_HEIGHT: f64 = 792.0;
const MARGIN: f64 = 72.0;
const DEFAULT_SIZE: f64 = 11.0;
/// Multiple of the font size used for line height, matching what a word
/// processor calls single spacing.
const LINE_HEIGHT: f64 = 1.2;
/// Blank space after a paragraph, in points, when the paragraph does not say.
const PARAGRAPH_GAP: f64 = 6.0;

/// One of the standard 14 faces, by the two axes a run can vary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Face {
    Regular,
    Bold,
    Italic,
    BoldItalic,
    Mono,
}

impl Face {
    fn of(run: &FormattedRun) -> Face {
        if run
            .format
            .font
            .as_deref()
            .is_some_and(|font| font.starts_with("Courier"))
        {
            return Face::Mono;
        }
        match (run.format.is_bold(), run.format.is_italic()) {
            (true, true) => Face::BoldItalic,
            (true, false) => Face::Bold,
            (false, true) => Face::Italic,
            (false, false) => Face::Regular,
        }
    }

    fn base_font(self) -> &'static str {
        match self {
            Face::Regular => "Helvetica",
            Face::Bold => "Helvetica-Bold",
            Face::Italic => "Helvetica-Oblique",
            Face::BoldItalic => "Helvetica-BoldOblique",
            Face::Mono => "Courier",
        }
    }

    fn resource(self) -> &'static str {
        match self {
            Face::Regular => "F1",
            Face::Bold => "F2",
            Face::Italic => "F3",
            Face::BoldItalic => "F4",
            Face::Mono => "F5",
        }
    }

    const ALL: [Face; 5] = [
        Face::Regular,
        Face::Bold,
        Face::Italic,
        Face::BoldItalic,
        Face::Mono,
    ];
}

/// One run's worth of text on a line, already measured.
#[derive(Debug, Clone)]
struct Piece {
    text: String,
    face: Face,
    size: f64,
    color: Option<u32>,
    advance: f64,
    /// Present when this piece is drawn through the caller-supplied Type0 font.
    /// Keeping the glyphs avoids shaping once for layout and again for output.
    embedded_glyphs: Option<Vec<ShapedGlyph>>,
    /// Those glyphs as a string operand, numbered for the font's subset. Set
    /// once the whole document is laid out, before the subset is written.
    encoded: Option<Vec<u8>>,
}

/// A laid-out line, ready to draw.
#[derive(Debug, Clone, Default)]
struct Line {
    pieces: Vec<Piece>,
    /// Distance from this line's baseline to the next, in points.
    height: f64,
    indent: f64,
}

/// Write these paragraphs as a paginated PDF.
pub fn write_formatted_pdf(paragraphs: &[FormattedParagraph]) -> Result<Vec<u8>> {
    write_formatted_pdf_with(paragraphs, None)
}

/// Write formatted paragraphs, using `font` only where the standard faces
/// cannot represent the text.
pub fn write_formatted_pdf_with(
    paragraphs: &[FormattedParagraph],
    font: Option<&EmbeddedFont>,
) -> Result<Vec<u8>> {
    let mut lines = layout(paragraphs, font)?;
    // A glyph gets its subset number the first time it is encoded, so every
    // piece is encoded before the subset is written.
    let mut subset = font.map(|font| FontSubset::new(std::sync::Arc::new(font.clone())));
    if let Some(subset) = subset.as_mut() {
        for piece in lines.iter_mut().flat_map(|line| line.pieces.iter_mut()) {
            if let Some(glyphs) = &piece.embedded_glyphs {
                piece.encoded = Some(subset.encode(glyphs));
            }
        }
    }
    let pages = paginate(&lines);

    let catalog = 1u32;
    let page_tree = 2u32;
    let info = 3u32;
    // One object per standard face, an optional five-object Type0 font, then
    // the pages. The optional program is allocated only when it is used.
    let first_font = 4u32;
    let mut next = first_font + Face::ALL.len() as u32;
    let embedded = match subset.as_ref().filter(|subset| !subset.is_empty()) {
        Some(subset) => Some(subset.to_pdf_objects(&mut next)?),
        None => None,
    };
    let first_page = next;

    let page_ids: Vec<u32> = (0..pages.len())
        .map(|index| first_page + index as u32 * 2)
        .collect();
    // Each page is its own object plus a content stream, so the last object in
    // the file is the final content stream. Declaring one beyond that points an
    // xref entry at byte zero, which a strict reader reads as damage.
    let highest = first_page as usize + pages.len() * 2 - 1;

    let mut file = PdfWriter::new(highest);
    file.write_header();

    let kids = page_ids
        .iter()
        .map(|id| format!("{id} 0 R"))
        .collect::<Vec<_>>()
        .join(" ");
    file.object(
        catalog,
        &format!("<< /Type /Catalog /Pages {page_tree} 0 R >>"),
    );
    file.object(
        page_tree,
        &format!(
            "<< /Type /Pages /Count {} /Kids [{kids}] /MediaBox [0 0 {PAGE_WIDTH} {PAGE_HEIGHT}] >>",
            page_ids.len()
        ),
    );
    file.object(info, "<< /Producer (Titan) /Creator (Titan) >>");

    for (index, face) in Face::ALL.iter().enumerate() {
        file.object(
            first_font + index as u32,
            &format!(
                "<< /Type /Font /Subtype /Type1 /BaseFont /{} /Encoding /WinAnsiEncoding >>",
                face.base_font()
            ),
        );
    }
    if let Some((_, objects)) = &embedded {
        for (id, object) in objects {
            file.raw_object(id.0, object);
        }
    }

    let mut resources = Face::ALL
        .iter()
        .enumerate()
        .map(|(index, face)| format!("/{} {} 0 R", face.resource(), first_font + index as u32))
        .collect::<Vec<_>>()
        .join(" ");
    if let Some((font_id, _)) = &embedded {
        resources.push_str(&format!(" /FU {} 0 R", font_id.0));
    }

    for (index, page) in pages.iter().enumerate() {
        let page_id = page_ids[index];
        file.object(
            page_id,
            &format!(
                "<< /Type /Page /Parent {page_tree} 0 R /Resources << /Font << {resources} >> >> \
                 /Contents {} 0 R >>",
                page_id + 1
            ),
        );
        file.stream(page_id + 1, &content_stream(page)?);
    }

    Ok(file.finish(catalog, info))
}

/// Break paragraphs into measured lines.
fn layout(paragraphs: &[FormattedParagraph], font: Option<&EmbeddedFont>) -> Result<Vec<Line>> {
    let mut out = Vec::new();
    for paragraph in paragraphs {
        let indent = paragraph.format.left_indent.unwrap_or(0.0) as f64;
        let available = (PAGE_WIDTH - 2.0 * MARGIN - indent).max(24.0);
        let mut line = Line {
            indent,
            ..Default::default()
        };
        let mut width = 0.0;

        for run in &paragraph.runs {
            let face = Face::of(run);
            let size = run.format.size.map(f64::from).unwrap_or(DEFAULT_SIZE);
            for word in split_keeping_spaces(&run.text) {
                let embedded_glyphs = match encode_cp1252(&word) {
                    Ok(_) => None,
                    Err(refusal) => Some(match font {
                        Some(font) => font.map_text(&word)?,
                        None => return Err(refusal),
                    }),
                };
                let advance = match &embedded_glyphs {
                    Some(glyphs) => measure_embedded(glyphs, font.expect("selected above"), size),
                    None => measure(&word, face, size),
                };
                // A word that will not fit anywhere is placed anyway; the
                // alternative is an empty line followed by the same problem.
                if width + advance > available && !line.pieces.is_empty() && !word.trim().is_empty()
                {
                    line.height = line_height(&line);
                    out.push(std::mem::take(&mut line));
                    line.indent = indent;
                    width = 0.0;
                }
                width += advance;
                match line.pieces.last_mut() {
                    Some(last)
                        if last.face == face
                            && last.size == size
                            && last.color == run.format.color
                            && last.embedded_glyphs.is_some() == embedded_glyphs.is_some() =>
                    {
                        last.text.push_str(&word);
                        last.advance += advance;
                        if let (Some(last), Some(glyphs)) =
                            (&mut last.embedded_glyphs, embedded_glyphs)
                        {
                            last.extend(glyphs);
                        }
                    }
                    _ => line.pieces.push(Piece {
                        text: word,
                        face,
                        size,
                        color: run.format.color,
                        advance,
                        embedded_glyphs,
                        encoded: None,
                    }),
                }
            }
        }

        line.height = line_height(&line);
        out.push(line);

        // Space after the paragraph, carried as an empty line of that height so
        // pagination accounts for it without a separate concept.
        let gap = paragraph
            .format
            .space_after
            .map(f64::from)
            .unwrap_or(PARAGRAPH_GAP);
        if gap > 0.0 {
            out.push(Line {
                pieces: Vec::new(),
                height: gap,
                indent: 0.0,
            });
        }
    }
    Ok(out)
}

fn line_height(line: &Line) -> f64 {
    let largest = line
        .pieces
        .iter()
        .map(|piece| piece.size)
        .fold(DEFAULT_SIZE, f64::max);
    largest * LINE_HEIGHT
}

/// Split text into words, keeping the spaces attached to the word before them.
///
/// Keeping them attached is what makes a line break fall *between* words
/// without losing the space that separated them.
fn split_keeping_spaces(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    for character in text.chars() {
        current.push(character);
        if character == ' ' {
            out.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

fn measure(text: &str, face: Face, size: f64) -> f64 {
    let width: f64 = text
        .chars()
        .map(|character| match face {
            // Courier is monospaced at 600 units for every glyph.
            Face::Mono => 600.0,
            _ => Font::helvetica_width(character as u32),
        })
        .sum();
    width * size / 1000.0
}

fn measure_embedded(glyphs: &[ShapedGlyph], font: &EmbeddedFont, size: f64) -> f64 {
    glyphs
        .iter()
        .map(|glyph| font.advance(glyph.glyph_id))
        .sum::<f64>()
        * size
        / 1000.0
}

/// Group lines into pages by accumulated height.
fn paginate(lines: &[Line]) -> Vec<Vec<&Line>> {
    let usable = PAGE_HEIGHT - 2.0 * MARGIN;
    let mut pages = Vec::new();
    let mut page: Vec<&Line> = Vec::new();
    let mut used = 0.0;

    for line in lines {
        if used + line.height > usable && !page.is_empty() {
            pages.push(std::mem::take(&mut page));
            used = 0.0;
        }
        used += line.height;
        page.push(line);
    }
    if !page.is_empty() {
        pages.push(page);
    }
    if pages.is_empty() {
        pages.push(Vec::new());
    }
    pages
}

fn content_stream(page: &[&Line]) -> Result<Vec<u8>> {
    let mut out = String::from("BT\n");
    let mut y = PAGE_HEIGHT - MARGIN;
    let mut current_color: Option<u32> = None;

    for line in page {
        y -= line.height;
        if line.pieces.is_empty() {
            continue;
        }
        let mut x = MARGIN + line.indent;
        for piece in &line.pieces {
            if piece.color != current_color {
                let color = piece.color.unwrap_or(0);
                out.push_str(&format!(
                    "{} {} {} rg\n",
                    channel(color, 24),
                    channel(color, 16),
                    channel(color, 8)
                ));
                current_color = piece.color;
            }
            match &piece.encoded {
                Some(code) => out.push_str(&format!(
                    "/FU {} Tf\n1 0 0 1 {} {} Tm\n{} Tj\n",
                    trim_number(piece.size),
                    trim_number(x),
                    trim_number(y),
                    String::from_utf8_lossy(code)
                )),
                None => out.push_str(&format!(
                    "/{} {} Tf\n1 0 0 1 {} {} Tm\n({}) Tj\n",
                    piece.face.resource(),
                    trim_number(piece.size),
                    trim_number(x),
                    trim_number(y),
                    escape(&encode_cp1252(&piece.text)?)
                )),
            }
            x += piece.advance;
        }
    }
    out.push_str("ET\n");
    Ok(out.into_bytes())
}

/// One channel of a packed `0xRRGGBBAA` colour, as a PDF number.
fn channel(color: u32, shift: u32) -> String {
    trim_number(((color >> shift) & 0xFF) as f64 / 255.0)
}

fn trim_number(value: f64) -> String {
    let text = format!("{value:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text.is_empty() || text == "-" {
        "0".to_string()
    } else {
        text.to_string()
    }
}

/// Escape the three characters a PDF literal string cannot hold raw.
fn escape(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for byte in bytes {
        match byte {
            b'(' => out.push_str("\\("),
            b')' => out.push_str("\\)"),
            b'\\' => out.push_str("\\\\"),
            byte => out.push(*byte as char),
        }
    }
    out
}
