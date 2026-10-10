//! Word to PDF, and PDF to Word.
//!
//! **In**: the body is read by the engine's own WordprocessingML readers
//! ([`crate::codec::ooxml`]): paragraphs with their styles and list numbers
//! resolved, tables, pictures, page breaks, the paper of every section, and
//! flowed onto pages by [`super::flow`].
//!
//! **Out**: `docx-rs` writes the file. Each PDF page becomes a section of its
//! own size; its paragraphs keep their fonts, sizes, colours, weight, slant,
//! underlines and alignment, and sit where the page had them: indented to
//! their left edge, spaced by the gap above them. Text that sat side by side
//! (columns, a table's cells, a label beside its value) goes into a table
//! without borders, so it stays side by side and stays editable.

use std::collections::HashMap;
use std::io::Cursor;

use docx_rs::{
    AlignmentType, BreakType, Docx, LineSpacing, LineSpacingType, PageMargin, PageSize, Paragraph,
    Pic, Run, RunFonts, SectionProperty, SpecialIndentType, Table, TableCell, TableRow, WidthType,
};
use quick_xml::events::Event;
use quick_xml::Reader;

use super::flow::{self, Block, Cell, Row, Section};
use super::package::{Package, PackageWriter};
use super::reading::{body_size, Align, Item, Page, TextBlock};
use super::typeset::{class_from_name, Typeset};
use crate::codec::ooxml::docx_body::{parse_body, WordBlock, WordCell, WordPicture, WordTable, HYPERLINK_RELATIONSHIP};
use crate::codec::ooxml::docx_format::{resolve_styles, to_render_paragraphs, FormattedParagraph, ParagraphFormat, THEME_FONT_PREFIX};
use crate::codec::ooxml::docx_numbering::{parse_numbering, resolve_numbering, NumberingTable};
use crate::codec::ooxml::docx_styles::{parse_styles, StyleTable};
use crate::codec::pdf::compose::Composition;
use crate::codec::pdf::fontset::{FaceClass, FontSet};
use crate::core::convert::Converted;
use crate::core::error::{CoreError, Result};
use crate::render::{FontFamily, TextAlign, TextStyle};

/// Word's own default when a document states no size at all.
const DEFAULT_SIZE: f32 = 10.0;
/// Single line spacing as a multiple of the size: what Word's common faces
/// come to between ascent, descent and line gap.
const SINGLE_SPACING: f32 = 1.17;
/// Word's default cell margins: 0.08 inch across, none down.
const CELL_PADDING: (f32, f32) = (5.4, 1.0);

// ---------------------------------------------------------------------------
// Word to PDF
// ---------------------------------------------------------------------------

/// Whether a hyperlink's address is one a PDF reader may follow: a web page,
/// an email address or a phone number. Anything else (a file on the
/// author's machine, a script) is left as words.
fn followable(target: &str) -> bool {
    let lower = target.trim_start().to_ascii_lowercase();
    ["http://", "https://", "mailto:", "tel:"].iter().any(|scheme| lower.starts_with(scheme))
}

/// A paragraph's indents, kept aside while its style and list level are
/// layered in the order Word layers them.
#[derive(Clone, Copy)]
struct Indents {
    left: Option<f32>,
    right: Option<f32>,
    first_line: Option<f32>,
    hanging: Option<f32>,
}

impl Indents {
    fn of(format: &ParagraphFormat) -> Self {
        Self {
            left: format.left_indent,
            right: format.right_indent,
            first_line: format.first_line_indent,
            hanging: format.hanging_indent,
        }
    }

    /// These indents exactly, unset where these are unset.
    fn apply(&self, format: &mut ParagraphFormat) {
        format.left_indent = self.left;
        format.right_indent = self.right;
        format.first_line_indent = self.first_line;
        format.hanging_indent = self.hanging;
    }

    /// These indents where `format` has none. A first-line indent and a
    /// hanging one are one setting in Word, so either one already set keeps
    /// both of these out.
    fn fill(&self, format: &mut ParagraphFormat) {
        format.left_indent = format.left_indent.or(self.left);
        format.right_indent = format.right_indent.or(self.right);
        if format.first_line_indent.is_none() && format.hanging_indent.is_none() {
            format.first_line_indent = self.first_line;
            format.hanging_indent = self.hanging;
        }
    }
}

/// What a document's fonts are, from its own font table and theme.
#[derive(Default)]
struct FontFacts {
    classes: HashMap<String, FaceClass>,
    /// `minorHAnsi` → `Calibri`, and so on.
    theme: HashMap<String, String>,
}

impl FontFacts {
    fn resolve(&self, name: &str) -> String {
        match name.strip_prefix(THEME_FONT_PREFIX) {
            Some(slot) => {
                let kind = if slot.starts_with("major") { "major" } else { "minor" };
                self.theme.get(kind).cloned().unwrap_or_default()
            }
            None => name.to_string(),
        }
    }

    fn class(&self, name: &str) -> FaceClass {
        self.classes
            .get(name)
            .copied()
            .or_else(|| class_from_name(name))
            .unwrap_or_default()
    }
}

fn read_font_table(xml: &[u8], facts: &mut FontFacts) {
    let mut reader = Reader::from_reader(xml);
    let mut buffer = Vec::new();
    let mut current: Option<String> = None;
    let mut family: Option<String> = None;
    let mut fixed = false;
    let mut panose: Option<FaceClass> = None;
    loop {
        match reader.read_event_into(&mut buffer) {
            Ok(Event::Start(element) | Event::Empty(element)) => {
                let value = |key: &[u8]| {
                    element.attributes().flatten().find_map(|attribute| {
                        (attribute.key.local_name().as_ref() == key)
                            .then(|| String::from_utf8_lossy(&attribute.value).into_owned())
                    })
                };
                match element.local_name().as_ref() {
                    b"font" => {
                        current = value(b"name");
                        family = None;
                        fixed = false;
                        panose = None;
                    }
                    b"family" => family = value(b"val"),
                    b"pitch" => fixed = value(b"val").as_deref() == Some("fixed"),
                    b"panose1" => panose = value(b"val").as_deref().and_then(super::panose_class),
                    _ => {}
                }
            }
            Ok(Event::End(element)) if element.local_name().as_ref() == b"font" => {
                if let Some(name) = current.take() {
                    let class = if fixed {
                        Some(FaceClass::Monospace)
                    } else {
                        panose.or(match family.as_deref() {
                            Some("roman") => Some(FaceClass::Serif),
                            Some("swiss") => Some(FaceClass::SansSerif),
                            Some("modern") => Some(FaceClass::Monospace),
                            _ => None,
                        })
                    };
                    if let Some(class) = class {
                        facts.classes.insert(name, class);
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buffer.clear();
    }
}

/// The theme's heading and body faces, and the class their panose gives.
fn read_theme_fonts(xml: &[u8], facts: &mut FontFacts) {
    let mut reader = Reader::from_reader(xml);
    let mut buffer = Vec::new();
    let mut slot: Option<&str> = None;
    loop {
        match reader.read_event_into(&mut buffer) {
            Ok(Event::Start(element)) => match element.local_name().as_ref() {
                b"majorFont" => slot = Some("major"),
                b"minorFont" => slot = Some("minor"),
                _ => {}
            },
            Ok(Event::Empty(element)) if element.local_name().as_ref() == b"latin" => {
                if let Some(kind) = slot.take() {
                    let value = |key: &[u8]| {
                        element.attributes().flatten().find_map(|attribute| {
                            (attribute.key.local_name().as_ref() == key)
                                .then(|| String::from_utf8_lossy(&attribute.value).into_owned())
                        })
                    };
                    if let Some(face) = value(b"typeface").filter(|face| !face.is_empty()) {
                        if let Some(class) = value(b"panose").as_deref().and_then(super::panose_class) {
                            facts.classes.entry(face.clone()).or_insert(class);
                        }
                        facts.theme.insert(kind.to_string(), face);
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buffer.clear();
    }
}

pub fn to_pdf(bytes: &[u8], fonts: FontSet) -> Result<Converted> {
    let mut package = Package::open(bytes)?;
    let main = package
        .main_part("officeDocument")?
        .unwrap_or_else(|| "word/document.xml".to_string());
    let xml = package
        .read(&main)?
        .ok_or_else(|| CoreError::Decode("this Word file has no document body".to_string()))?;
    let mut body = parse_body(&xml)?;
    let relationships = package.relationships(&main)?;
    // A hyperlink names its address through a relationship; a link to a
    // bookmark in the document, or to a relationship that is not an outside
    // address, stays words (a reader could not follow it from the PDF).
    for paragraph in body.paragraphs_mut() {
        for run in &mut paragraph.runs {
            if let Some(id) = run.format.link.as_deref().and_then(|link| link.strip_prefix(HYPERLINK_RELATIONSHIP)) {
                run.format.link = relationships
                    .iter()
                    .find(|relationship| relationship.id == id && relationship.external && relationship.kind == "hyperlink")
                    .map(|relationship| relationship.target.clone())
                    .filter(|target| followable(target));
            }
        }
    }
    let mut part = |kind: &str| -> Result<Option<Vec<u8>>> {
        match relationships.iter().find(|relationship| relationship.kind == kind && !relationship.external) {
            Some(relationship) => package.read(&relationship.target),
            None => Ok(None),
        }
    };
    let styles: StyleTable = part("styles")?
        .and_then(|xml| parse_styles(&xml).ok())
        .unwrap_or_default();
    let numbering: NumberingTable = part("numbering")?
        .and_then(|xml| parse_numbering(&xml).ok())
        .unwrap_or_default();
    let mut facts = FontFacts::default();
    if let Some(xml) = part("fontTable")? {
        read_font_table(&xml, &mut facts);
    }
    if let Some(xml) = part("theme")? {
        read_theme_fonts(&xml, &mut facts);
    }
    let has_headers = relationships
        .iter()
        .any(|relationship| matches!(relationship.kind.as_str(), "header" | "footer"));

    // Styles, then list numbers in reading order across every table cell.
    //
    // Word ranks a list item's indents: the paragraph's own first, then its
    // list level's, then its style's. The level's indents are what nest a
    // list, and List Paragraph, the style every list item carries, has an
    // indent of its own that must not flatten every level to the same one. So
    // the paragraph's own indents are kept aside before its style is merged
    // in, a numbered paragraph gets its list level's over its style's, and the
    // style fills only what neither said. (Until 2026-10-03 the level's
    // indents were worked out on a copy and never copied back, so every marker
    // was drawn on top of its paragraph's first letters, at the margin.)
    let own: Vec<Indents> = body.paragraphs_mut().iter().map(|p| Indents::of(&p.format)).collect();
    for paragraph in body.paragraphs_mut() {
        resolve_styles(std::slice::from_mut(paragraph), &styles);
    }
    let styled: Vec<Indents> = body.paragraphs_mut().iter().map(|p| Indents::of(&p.format)).collect();
    let mut flat: Vec<FormattedParagraph> = body.paragraphs_mut().iter().map(|p| (**p).clone()).collect();
    for (paragraph, own) in flat.iter_mut().zip(&own) {
        let numbered = paragraph.format.numbering.as_ref().and_then(|n| n.num_id).is_some_and(|id| id != 0);
        if numbered {
            own.apply(&mut paragraph.format);
        }
    }
    resolve_numbering(&mut flat, &numbering);
    for ((paragraph, mut resolved), styled) in body.paragraphs_mut().into_iter().zip(flat).zip(&styled) {
        if resolved.format.resolved_numbering.is_some() {
            styled.fill(&mut resolved.format);
        } else {
            styled.apply(&mut resolved.format);
        }
        paragraph.format = resolved.format;
    }

    let (default_run, _) = styles.resolve(None);
    let default_font = default_run
        .font
        .as_deref()
        .map(|font| facts.resolve(font))
        .unwrap_or_default();
    let size = default_run.size.unwrap_or(DEFAULT_SIZE);
    let base = TextStyle {
        family: FontFamily::Named(default_font.clone()),
        size,
        line_height: size * SINGLE_SPACING,
        color: Some(0x0000_00FF),
        ..TextStyle::default()
    };

    // Which faces the text asks for, and all of its characters.
    let mut wanted = Vec::new();
    let mut text = String::new();
    let mut requested = Vec::new();
    for paragraph in body.paragraphs_mut() {
        for run in &paragraph.runs {
            let name = run.format.font.as_deref().map(|font| facts.resolve(font)).unwrap_or_else(|| default_font.clone());
            wanted.push((facts.class(&name), run.format.is_bold(), run.format.is_italic()));
            text.push_str(&run.text);
            if !name.is_empty() && !requested.contains(&name) {
                requested.push(name);
            }
        }
        if let Some(numbering) = &paragraph.format.resolved_numbering {
            text.push_str(&numbering.display_text());
        }
    }
    let mut typeset = Typeset::new(fonts);
    typeset.prepare(&wanted, &text);
    if !typeset.has_faces() {
        return Err(CoreError::UnsupportedFormat(
            "no fonts are available to set this document's text in".to_string(),
        ));
    }

    let mut composition = Composition::new();
    let mut context = WordContext {
        package: &mut package,
        relationships: &relationships,
        facts: &facts,
        typeset: &typeset,
        base: &base,
        composition: &mut composition,
        unsupported_pictures: 0,
    };
    let sections: Vec<Section> = body
        .sections
        .iter()
        .map(|section| Section {
            page: section.page,
            blocks: context.blocks(&section.blocks),
        })
        .collect();
    let unsupported_pictures = context.unsupported_pictures;

    flow::lay_out(&sections, &mut typeset.fonts, &mut composition);
    let pdf = composition.finish(&typeset.fonts)?;

    let mut notes = Vec::new();
    let missing: Vec<String> = requested
        .into_iter()
        .filter(|name| !typeset.fonts.has_family(name))
        .collect();
    if !missing.is_empty() {
        notes.push(format!(
            "{} {} not on this device, so the nearest kind of face was used for {}.",
            super::name_list(&missing, 4),
            if missing.len() == 1 { "is" } else { "are" },
            if missing.len() == 1 { "it" } else { "them" }
        ));
    }
    if has_headers {
        notes.push("Page headers and footers are not included.".to_string());
    }
    if body.omitted.text_boxes > 0 {
        notes.push(format!("{} text box{} left out.", body.omitted.text_boxes, if body.omitted.text_boxes == 1 { " was" } else { "es were" }));
    }
    if body.omitted.charts > 0 {
        notes.push(format!("{} chart{} or diagram{} left out.", body.omitted.charts, plural(body.omitted.charts), if body.omitted.charts == 1 { " was" } else { "s were" }));
    }
    if body.omitted.equations > 0 {
        notes.push(format!("{} equation{} left out.", body.omitted.equations, if body.omitted.equations == 1 { " was" } else { "s were" }));
    }
    if unsupported_pictures > 0 {
        notes.push(format!(
            "{} picture{} in a format other than JPEG or PNG {} left out.",
            unsupported_pictures,
            plural(unsupported_pictures),
            if unsupported_pictures == 1 { "was" } else { "were" }
        ));
    }
    Ok(Converted { bytes: pdf, notes })
}

fn plural(count: u32) -> &'static str {
    if count == 1 {
        ""
    } else {
        "s"
    }
}

struct WordContext<'a, 'p> {
    package: &'a mut Package<'p>,
    relationships: &'a [super::package::Relationship],
    facts: &'a FontFacts,
    typeset: &'a Typeset,
    base: &'a TextStyle,
    composition: &'a mut Composition,
    unsupported_pictures: u32,
}

impl WordContext<'_, '_> {
    fn blocks(&mut self, blocks: &[WordBlock]) -> Vec<Block> {
        blocks
            .iter()
            .filter_map(|block| match block {
                WordBlock::PageBreak => Some(Block::PageBreak),
                WordBlock::Paragraph(paragraph) => Some(Block::Paragraph(self.paragraph(paragraph))),
                WordBlock::Picture(picture) => self.picture(picture),
                WordBlock::Table(table) => Some(Block::Table(self.table(table))),
            })
            .collect()
    }

    fn paragraph(&self, paragraph: &FormattedParagraph) -> crate::render::Paragraph {
        let mut rendered = to_render_paragraphs(std::slice::from_ref(paragraph), self.base)
            .pop()
            .unwrap_or_else(|| crate::render::Paragraph::plain("", self.base.clone()));
        let family = |family: &FontFamily| match family {
            FontFamily::Named(name) => {
                let name = self.facts.resolve(name);
                self.typeset.family(Some(&name), self.facts.class(&name))
            }
            other => other.clone(),
        };
        for span in &mut rendered.spans {
            span.style.family = family(&span.style.family);
        }
        rendered.default_style.family = family(&rendered.default_style.family);
        if let Some(marker) = rendered.marker.as_mut() {
            marker.style.family = family(&marker.style.family);
        }
        rendered
    }

    fn picture(&mut self, picture: &WordPicture) -> Option<Block> {
        let target = self
            .relationships
            .iter()
            .find(|relationship| relationship.id == picture.relationship && !relationship.external)?
            .target
            .clone();
        let bytes = self.package.read(&target).ok()??;
        let Ok(index) = self.composition.picture(&bytes) else {
            self.unsupported_pictures += 1;
            return None;
        };
        let (width, height) = if picture.width > 0.0 && picture.height > 0.0 {
            (picture.width, picture.height)
        } else {
            // No size given: the picture's own, at the 96 pixels an inch
            // Word assumes.
            let (w, h) = self.composition.picture_size(index)?;
            (w as f32 * 0.75, h as f32 * 0.75)
        };
        Some(Block::Picture {
            index,
            width,
            height,
            align: picture.align.unwrap_or(TextAlign::Start),
        })
    }

    fn table(&mut self, table: &WordTable) -> flow::Table {
        let header_rows = table.rows.iter().take_while(|row| row.header).count();
        let rows = table
            .rows
            .iter()
            .map(|row| Row {
                min_height: row.height.unwrap_or(0.0),
                cells: row.cells.iter().map(|cell| self.cell(cell)).collect(),
            })
            .collect();
        flow::Table {
            columns: table.grid.clone(),
            rows,
            grid: table.borders.then_some(0x0000_00FF),
            header_rows,
            padding: CELL_PADDING,
        }
    }

    fn cell(&mut self, cell: &WordCell) -> Cell {
        Cell {
            // The rest of a merged cell is drawn empty below where it starts.
            blocks: if cell.merged_up { Vec::new() } else { self.blocks(&cell.blocks) },
            span: cell.span as usize,
            fill: cell.fill,
        }
    }
}

// ---------------------------------------------------------------------------
// PDF to Word
// ---------------------------------------------------------------------------

const TWIPS_PER_POINT: f64 = 20.0;
const EMU_PER_POINT: f64 = 12_700.0;

fn twips(points: f64) -> i32 {
    (points * TWIPS_PER_POINT).round() as i32
}

/// Margins read off the page: where its content starts and stops, kept
/// within the range a word processor would accept.
fn margins(page: &Page) -> (f64, f64, f64, f64) {
    let lefts = page
        .blocks
        .iter()
        .map(|block| block.marker_left.unwrap_or(block.bounds.left))
        .chain(page.pictures.iter().map(|picture| picture.bounds.left));
    let left = lefts.fold(f64::INFINITY, f64::min);
    let right = page
        .blocks
        .iter()
        .map(|block| block.bounds.right())
        .chain(page.pictures.iter().map(|picture| picture.bounds.right()))
        .fold(f64::NEG_INFINITY, f64::max);
    let top = page
        .blocks
        .iter()
        .map(|block| block.bounds.top)
        .chain(page.pictures.iter().map(|picture| picture.bounds.top))
        .fold(f64::INFINITY, f64::min);
    let clamp = |value: f64| if value.is_finite() { value.clamp(18.0, 72.0) } else { 72.0 };
    let left = clamp(left);
    let right = clamp(page.width - right);
    let top = clamp(top);
    (top, right, 36.0_f64.min(top), left)
}

fn run_of(run: &super::reading::Run, body: f64) -> Vec<Run> {
    let _ = body;
    let mut pieces = Vec::new();
    for (index, part) in run.text.split('\n').enumerate() {
        let mut word_run = Run::new()
            .size(((run.size * 2.0).round() as usize).max(2))
            .color(format!("{:06X}", run.color));
        if index > 0 {
            word_run = word_run.add_break(BreakType::TextWrapping);
        }
        for (tab_index, stretch) in part.split('\t').enumerate() {
            if tab_index > 0 {
                word_run = word_run.add_tab();
            }
            if !stretch.is_empty() {
                word_run = word_run.add_text(stretch);
            }
        }
        if let Some(family) = run.family.as_deref().filter(|family| !family.is_empty()) {
            word_run = word_run.fonts(
                RunFonts::new()
                    .ascii(family)
                    .hi_ansi(family)
                    .east_asia(family)
                    .cs(family),
            );
        }
        if run.bold {
            word_run = word_run.bold();
        }
        if run.italic {
            word_run = word_run.italic();
        }
        if run.underline {
            word_run = word_run.underline("single");
        }
        if run.strike {
            word_run = word_run.strike();
        }
        pieces.push(word_run);
    }
    pieces
}

fn word_paragraph(block: &TextBlock, indent: f64, space_before: f64, body: f64) -> Paragraph {
    let mut paragraph = Paragraph::new().align(match block.align {
        Align::Left => AlignmentType::Left,
        Align::Center => AlignmentType::Center,
        Align::Right => AlignmentType::Right,
        Align::Justify => AlignmentType::Both,
    });
    let mut spacing = LineSpacing::new().before(twips(space_before.max(0.0)) as u32).after(0);
    if block.lines.len() > 1 && block.line_height > 0.0 {
        spacing = spacing
            .line(twips(block.line_height))
            .line_rule(LineSpacingType::AtLeast);
    }
    paragraph = paragraph.line_spacing(spacing);

    let (left, special) = match (block.marker.as_ref(), block.marker_left) {
        (Some(_), Some(marker_left)) => {
            let hanging = (block.bounds.left - marker_left).max(0.0);
            (indent + hanging, Some(SpecialIndentType::Hanging(twips(hanging))))
        }
        _ if block.first_line_indent.abs() > 0.5 => {
            let first = block.first_line_indent;
            if first > 0.0 {
                (indent, Some(SpecialIndentType::FirstLine(twips(first))))
            } else {
                (indent - first, Some(SpecialIndentType::Hanging(twips(-first))))
            }
        }
        _ => (indent, None),
    };
    if left > 0.5 || special.is_some() {
        paragraph = paragraph.indent(Some(twips(left.max(0.0))), special, None, None);
    }
    if let Some(marker) = &block.marker {
        let style = block.runs.first();
        let mut run = Run::new().add_text(marker.clone()).add_tab();
        if let Some(style) = style {
            run = run
                .size(((style.size * 2.0).round() as usize).max(2))
                .color(format!("{:06X}", style.color));
        }
        paragraph = paragraph.add_run(run);
    }
    for run in &block.runs {
        for piece in run_of(run, body) {
            paragraph = paragraph.add_run(piece);
        }
    }
    paragraph
}

fn picture_paragraph(picture: &super::reading::Picture, indent: f64, space_before: f64) -> Paragraph {
    let pic = Pic::new_with_dimensions(picture.bytes.clone(), picture.width_pixels, picture.height_pixels).size(
        (picture.bounds.width * EMU_PER_POINT).round() as u32,
        (picture.bounds.height * EMU_PER_POINT).round() as u32,
    );
    let mut paragraph = Paragraph::new()
        .add_run(Run::new().add_image(pic))
        .line_spacing(LineSpacing::new().before(twips(space_before.max(0.0)) as u32).after(0));
    if indent > 0.5 {
        paragraph = paragraph.indent(Some(twips(indent)), None, None, None);
    }
    paragraph
}

enum Child {
    Paragraph(Paragraph),
    Table(Table),
}

pub fn from_pdf(pages: &[Page]) -> Result<Converted> {
    let body = body_size(pages.iter().flat_map(|page| page.blocks.iter()));
    let mut docx = Docx::new();
    let mut shapes = 0usize;
    let mut unreadable = 0u32;
    let mut scans = Vec::new();

    for (number, page) in pages.iter().enumerate() {
        shapes += page.shapes.len();
        unreadable += page.unreadable_pictures;
        if page.unrecognised_scan {
            scans.push((page.index + 1).to_string());
        }
        let (top, right, bottom, left) = margins(page);
        let mut children: Vec<Child> = Vec::new();
        let mut previous_bottom = top;
        for band in page.arrange() {
            let band_top = band
                .iter()
                .flatten()
                .map(|item| item_bounds(page, *item).top)
                .fold(f64::INFINITY, f64::min);
            let band_bottom = band
                .iter()
                .flatten()
                .map(|item| item_bounds(page, *item).bottom())
                .fold(f64::NEG_INFINITY, f64::max);
            if band.len() == 1 {
                for item in &band[0] {
                    let bounds = item_bounds(page, *item);
                    let space = bounds.top - previous_bottom;
                    match item {
                        Item::Block(index) => {
                            let block = &page.blocks[*index];
                            let start = block.marker_left.unwrap_or(block.bounds.left);
                            children.push(Child::Paragraph(word_paragraph(block, start - left, space, body)));
                        }
                        Item::Picture(index) => {
                            children.push(Child::Paragraph(picture_paragraph(&page.pictures[*index], bounds.left - left, space)));
                        }
                    }
                    previous_bottom = bounds.bottom();
                }
            } else {
                // Side by side: one row of a borderless table, a cell per
                // column, each as wide as the room its column had.
                let lefts: Vec<f64> = band
                    .iter()
                    .map(|column| {
                        column
                            .iter()
                            .map(|item| item_bounds(page, *item).left)
                            .fold(f64::INFINITY, f64::min)
                    })
                    .collect();
                let mut widths = Vec::new();
                for (index, start) in lefts.iter().enumerate() {
                    let end = lefts.get(index + 1).copied().unwrap_or(page.width - right);
                    widths.push((end - start).max(18.0));
                }
                let space = band_top - previous_bottom;
                if space > 1.0 {
                    children.push(Child::Paragraph(
                        Paragraph::new().line_spacing(LineSpacing::new().before(0).after(0).line(twips(space)).line_rule(LineSpacingType::Exact)),
                    ));
                }
                let cells: Vec<TableCell> = band
                    .iter()
                    .zip(&widths)
                    .map(|(column, width)| {
                        let mut cell = TableCell::new().width(twips(*width) as usize, WidthType::Dxa);
                        let column_left = column
                            .iter()
                            .map(|item| item_bounds(page, *item).left)
                            .fold(f64::INFINITY, f64::min);
                        let mut above = band_top;
                        for item in column {
                            let bounds = item_bounds(page, *item);
                            let space = bounds.top - above;
                            let paragraph = match item {
                                Item::Block(index) => {
                                    let block = &page.blocks[*index];
                                    word_paragraph(block, block.marker_left.unwrap_or(block.bounds.left) - column_left, space, body)
                                }
                                Item::Picture(index) => picture_paragraph(&page.pictures[*index], bounds.left - column_left, space),
                            };
                            cell = cell.add_paragraph(paragraph);
                            above = bounds.bottom();
                        }
                        cell
                    })
                    .collect();
                let grid: Vec<usize> = widths.iter().map(|width| twips(*width) as usize).collect();
                let table = Table::without_borders(vec![TableRow::new(cells)])
                    .set_grid(grid)
                    .indent(twips((lefts[0] - left).max(0.0)))
                    .margins(docx_rs::TableCellMargins::new().margin(0, 0, 0, 0));
                children.push(Child::Table(table));
                previous_bottom = band_bottom;
            }
        }

        let section = SectionProperty::new()
            .page_size(PageSize::new().size(twips(page.width) as u32, twips(page.height) as u32))
            .page_margin(PageMargin {
                top: twips(top),
                left: twips(left),
                bottom: twips(bottom),
                right: twips(right),
                header: twips(top / 2.0),
                footer: twips(bottom / 2.0),
                gutter: 0,
            });
        let last_page = number + 1 == pages.len();
        if children.is_empty() || matches!(children.last(), Some(Child::Table(_))) {
            children.push(Child::Paragraph(Paragraph::new()));
        }
        let count = children.len();
        for (index, child) in children.into_iter().enumerate() {
            docx = match child {
                Child::Paragraph(paragraph) if index + 1 == count && !last_page => {
                    // A section ends with the paragraph that carries it: this
                    // page's paper, before the next page's.
                    docx.add_paragraph(paragraph.section_property(section.clone()))
                }
                Child::Paragraph(paragraph) => docx.add_paragraph(paragraph),
                Child::Table(table) => docx.add_table(table),
            };
        }
        if last_page {
            docx = docx
                .page_size(twips(page.width) as u32, twips(page.height) as u32)
                .page_margin(PageMargin {
                    top: twips(top),
                    left: twips(left),
                    bottom: twips(bottom),
                    right: twips(right),
                    header: twips(top / 2.0),
                    footer: twips(bottom / 2.0),
                    gutter: 0,
                });
        }
    }

    let mut packed = Cursor::new(Vec::new());
    docx.build()
        .pack(&mut packed)
        .map_err(|error| CoreError::Encode(format!("the Word file could not be written: {error}")))?;
    let bytes = name_media_by_content(&packed.into_inner())?;

    let mut notes = vec![
        "Every page is its own section, with the page's size. Text keeps its fonts, sizes, colours and alignment; text that sat side by side is in tables without borders."
            .to_string(),
    ];
    if shapes > 0 {
        notes.push("Lines, boxes and other shapes drawn on the pages are not included.".to_string());
    }
    if unreadable > 0 {
        notes.push(format!("{unreadable} picture{} could not be read out of the PDF and {} left out.", plural(unreadable), if unreadable == 1 { "was" } else { "were" }));
    }
    if !scans.is_empty() {
        notes.push(format!(
            "{} {} scanned and {} no recognised words, so {} in as {}. Run OCR first to get editable text.",
            if scans.len() == 1 { "Page" } else { "Pages" },
            super::name_list(&scans, 8),
            if scans.len() == 1 { "has" } else { "have" },
            if scans.len() == 1 { "it went" } else { "they went" },
            if scans.len() == 1 { "a picture" } else { "pictures" }
        ));
    }
    Ok(Converted { bytes, notes })
}

fn item_bounds(page: &Page, item: Item) -> super::reading::Bounds {
    match item {
        Item::Block(index) => {
            let block = &page.blocks[index];
            let mut bounds = block.bounds;
            if let Some(marker_left) = block.marker_left {
                bounds.width += bounds.left - marker_left;
                bounds.left = marker_left;
            }
            bounds
        }
        Item::Picture(index) => page.pictures[index].bounds,
    }
}

/// `docx-rs` files every picture as `media/*.png`, whatever it is. Word reads
/// a picture by the type its name declares, so a JPEG is renamed `.jpeg`, its
/// relationship follows it, and the package declares the type.
fn name_media_by_content(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut package = Package::open(bytes)?;
    let names: Vec<String> = {
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes))
            .map_err(|error| CoreError::Encode(format!("the Word file could not be reread: {error}")))?;
        (0..archive.len())
            .filter_map(|index| archive.by_index(index).ok().map(|file| file.name().to_string()))
            .collect()
    };
    let mut renamed: Vec<(String, String)> = Vec::new();
    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();
    for name in &names {
        let data = package.read(name)?.unwrap_or_default();
        if name.starts_with("word/media/") && name.ends_with(".png") && data.starts_with(&[0xFF, 0xD8]) {
            let new_name = format!("{}.jpeg", name.trim_end_matches(".png"));
            renamed.push((
                name.trim_start_matches("word/").to_string(),
                new_name.trim_start_matches("word/").to_string(),
            ));
            parts.push((new_name, data));
        } else {
            parts.push((name.clone(), data));
        }
    }
    if renamed.is_empty() {
        return Ok(bytes.to_vec());
    }
    let mut writer = PackageWriter::new();
    for (name, data) in parts {
        let data = if name == "word/_rels/document.xml.rels" {
            let mut text = String::from_utf8_lossy(&data).into_owned();
            for (old, new) in &renamed {
                text = text.replace(&format!("\"{old}\""), &format!("\"{new}\""));
            }
            text.into_bytes()
        } else if name == "[Content_Types].xml" {
            let text = String::from_utf8_lossy(&data).into_owned();
            if text.contains("Extension=\"jpeg\"") {
                text.into_bytes()
            } else {
                text.replacen(
                    "<Default ",
                    "<Default Extension=\"jpeg\" ContentType=\"image/jpeg\"/><Default ",
                    1,
                )
                .into_bytes()
            }
        } else {
            data
        };
        writer.add(&name, &data)?;
    }
    writer.finish()
}
