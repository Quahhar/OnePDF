//! The body of a Word document as the blocks a page is built from.
//!
//! [`super::docx_format::parse_formatted`] reads a document as one long list
//! of paragraphs, which is what a text view wants. Putting the document on
//! pages needs more of its shape: which paragraphs sit in which table cell,
//! where a picture is, where the author broke the page, and how big the paper
//! is. This reads that, using the same run and paragraph property parsers as
//! everything else here, so a property means the same thing in every reader.
//!
//! Units are converted once, here: twips and EMU become points.

use quick_xml::events::Event;
use quick_xml::Reader;

use super::docx_format::{
    apply_run_property, attribute_f32, attribute_string, local_name, parse_hex_color,
    FormattedParagraph, FormattedRun, RunFormat,
};
use super::docx_styles::apply_paragraph_property;
use crate::core::error::{CoreError, Result};

/// English Metric Units per point.
pub const EMU_PER_POINT: f32 = 12_700.0;

/// The paper a section is set on, in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageSetup {
    pub width: f32,
    pub height: f32,
    pub margin_top: f32,
    pub margin_right: f32,
    pub margin_bottom: f32,
    pub margin_left: f32,
}

impl Default for PageSetup {
    /// What Word gives a section that says nothing: US Letter, one-inch
    /// margins.
    fn default() -> Self {
        PageSetup {
            width: 612.0,
            height: 792.0,
            margin_top: 72.0,
            margin_right: 72.0,
            margin_bottom: 72.0,
            margin_left: 72.0,
        }
    }
}

/// A stretch of the document on the same paper.
#[derive(Debug, Clone, Default)]
pub struct WordSection {
    pub page: PageSetup,
    pub blocks: Vec<WordBlock>,
}

#[derive(Debug, Clone)]
pub enum WordBlock {
    Paragraph(Box<FormattedParagraph>),
    Picture(WordPicture),
    Table(WordTable),
    PageBreak,
}

/// A picture in the text, by its relationship id.
#[derive(Debug, Clone, PartialEq)]
pub struct WordPicture {
    pub relationship: String,
    /// Points; zero when the document did not say.
    pub width: f32,
    pub height: f32,
    /// The alignment of the paragraph it sat in.
    pub align: Option<crate::render::TextAlign>,
}

#[derive(Debug, Clone, Default)]
pub struct WordTable {
    /// Column widths in points, from `w:tblGrid`.
    pub grid: Vec<f32>,
    pub rows: Vec<WordRow>,
    /// Whether the table draws its grid. Word's own "Table Grid" style and any
    /// visible `w:tblBorders` both do; a layout table with no style does not.
    pub borders: bool,
}

#[derive(Debug, Clone, Default)]
pub struct WordRow {
    pub cells: Vec<WordCell>,
    /// Points; a minimum unless the row is exact.
    pub height: Option<f32>,
    /// Repeated at the top of every page the table runs onto.
    pub header: bool,
}

#[derive(Debug, Clone, Default)]
pub struct WordCell {
    pub blocks: Vec<WordBlock>,
    /// How many grid columns the cell covers.
    pub span: u32,
    /// Continues the cell above it (`w:vMerge` without `restart`).
    pub merged_up: bool,
    pub fill: Option<u32>,
}

/// What the reader met that it could not put on a page, so a conversion can
/// say so.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Omissions {
    pub text_boxes: u32,
    pub charts: u32,
    pub equations: u32,
}

#[derive(Debug, Clone, Default)]
pub struct WordBody {
    pub sections: Vec<WordSection>,
    pub omitted: Omissions,
}

impl WordBody {
    /// Every paragraph in reading order, table cells included.
    pub fn paragraphs_mut(&mut self) -> Vec<&mut FormattedParagraph> {
        fn walk<'a>(blocks: &'a mut [WordBlock], out: &mut Vec<&'a mut FormattedParagraph>) {
            for block in blocks {
                match block {
                    WordBlock::Paragraph(paragraph) => out.push(paragraph),
                    WordBlock::Table(table) => {
                        for row in &mut table.rows {
                            for cell in &mut row.cells {
                                walk(&mut cell.blocks, out);
                            }
                        }
                    }
                    WordBlock::Picture(_) | WordBlock::PageBreak => {}
                }
            }
        }
        let mut out = Vec::new();
        for section in &mut self.sections {
            walk(&mut section.blocks, &mut out);
        }
        out
    }
}

/// One piece of a paragraph as it is read: text, a page break inside it, or a
/// picture. A paragraph becomes one block per stretch between the others.
enum Piece {
    Run(FormattedRun),
    PageBreak,
    Picture(WordPicture),
}

enum Container {
    Table(WordTable),
    Row(WordRow),
    Cell(WordCell),
}

#[derive(Default)]
struct PictureInProgress {
    relationship: Option<String>,
    width: f32,
    height: f32,
}

/// Read `word/document.xml`.
/// What a run's `link` starts with while it still names a relationship
/// rather than an address: `rel:rId7`.
pub const HYPERLINK_RELATIONSHIP: &str = "rel:";

pub fn parse_body(document_xml: &[u8]) -> Result<WordBody> {
    let mut reader = Reader::from_reader(document_xml);
    reader.config_mut().trim_text(false);
    let mut buffer = Vec::new();

    let mut body = WordBody::default();
    let mut section = WordSection::default();
    let mut containers: Vec<Container> = Vec::new();

    let mut paragraph: Option<(FormattedParagraph, Vec<Piece>, bool)> = None;
    let mut run_format = RunFormat::default();
    let mut run_text = String::new();
    let mut in_run = false;
    let mut in_text = false;
    let mut in_paragraph_properties = false;
    let mut in_run_properties = false;
    let mut in_cell_properties = false;
    let mut in_table_properties = false;
    let mut in_row_properties = false;
    let mut in_section = false;
    let mut section_page = PageSetup::default();
    let mut section_ends_here = false;
    // Everything inside these is not body text: a text box's paragraphs, the
    // fallback half of an alternate-content pair, a field's instructions.
    let mut skipping = 0usize;
    let mut picture: Option<PictureInProgress> = None;
    // The relationship a `w:hyperlink` around these runs points through, as
    // `rel:<id>`; the converter turns it into the address (word.rs).
    let mut hyperlink: Option<String> = None;

    loop {
        let event = reader.read_event_into(&mut buffer);
        match event {
            Ok(ref event @ (Event::Start(ref element) | Event::Empty(ref element))) => {
                let empty = matches!(event, Event::Empty(_));
                let name = local_name(element.name().as_ref()).to_vec();

                if skipping > 0 {
                    if !empty {
                        skipping += 1;
                    }
                    continue;
                }
                if let Some(picture) = picture.as_mut() {
                    match name.as_slice() {
                        b"extent" => {
                            picture.width = attribute_f32(element, b"cx").unwrap_or(0.0) / EMU_PER_POINT;
                            picture.height = attribute_f32(element, b"cy").unwrap_or(0.0) / EMU_PER_POINT;
                        }
                        b"blip" => {
                            picture.relationship = attribute_string(element, b"embed")
                                .or_else(|| attribute_string(element, b"link"));
                        }
                        b"imagedata" => picture.relationship = attribute_string(element, b"id"),
                        b"shape" | b"rect" => {
                            if let Some((width, height)) =
                                attribute_string(element, b"style").as_deref().and_then(vml_size)
                            {
                                picture.width = width;
                                picture.height = height;
                            }
                        }
                        b"txbxContent" | b"textbox" if !empty => {
                            body.omitted.text_boxes += 1;
                            skipping = 1;
                        }
                        b"graphicData" => {
                            let uri = attribute_string(element, b"uri").unwrap_or_default();
                            if uri.ends_with("/chart") || uri.contains("diagram") {
                                body.omitted.charts += 1;
                            }
                        }
                        _ => {}
                    }
                    continue;
                }

                match name.as_slice() {
                    b"Fallback" | b"instrText" | b"delText" | b"del" if !empty => skipping = 1,
                    b"oMath" | b"oMathPara" if !empty => {
                        body.omitted.equations += 1;
                        skipping = 1;
                    }
                    b"drawing" | b"pict" | b"object" if !empty => {
                        picture = Some(PictureInProgress::default());
                    }

                    b"tbl" if !empty => containers.push(Container::Table(WordTable::default())),
                    b"tblPr" if !empty => in_table_properties = true,
                    b"trPr" if !empty => in_row_properties = true,
                    b"tcPr" if !empty => in_cell_properties = true,
                    b"tr" if !empty => containers.push(Container::Row(WordRow::default())),
                    b"tc" if !empty => containers.push(Container::Cell(WordCell {
                        span: 1,
                        ..Default::default()
                    })),
                    b"gridCol" => {
                        if let Some(Container::Table(table)) = containers.last_mut() {
                            table
                                .grid
                                .push(attribute_f32(element, b"w").unwrap_or(0.0) / 20.0);
                        }
                    }
                    b"tblStyle" if in_table_properties => {
                        if let Some(Container::Table(table)) = containers.last_mut() {
                            let style = attribute_string(element, b"val").unwrap_or_default();
                            if !style.is_empty() && !style.eq_ignore_ascii_case("TableNormal") {
                                table.borders = true;
                            }
                        }
                    }
                    b"top" | b"left" | b"bottom" | b"right" | b"start" | b"end" | b"insideH"
                    | b"insideV"
                        if in_table_properties || in_cell_properties =>
                    {
                        let value = attribute_string(element, b"val").unwrap_or_default();
                        let visible = !matches!(value.as_str(), "nil" | "none" | "");
                        for container in containers.iter_mut().rev() {
                            if let Container::Table(table) = container {
                                table.borders |= visible;
                                break;
                            }
                        }
                    }
                    b"trHeight" if in_row_properties => {
                        if let Some(Container::Row(row)) = containers.last_mut() {
                            row.height = attribute_f32(element, b"val").map(|value| value / 20.0);
                        }
                    }
                    b"tblHeader" if in_row_properties => {
                        if let Some(Container::Row(row)) = containers.last_mut() {
                            row.header = attribute_string(element, b"val")
                                .is_none_or(|value| !matches!(value.as_str(), "0" | "false"));
                        }
                    }
                    b"gridSpan" if in_cell_properties => {
                        if let Some(Container::Cell(cell)) = containers.last_mut() {
                            cell.span = attribute_string(element, b"val")
                                .and_then(|value| value.parse().ok())
                                .unwrap_or(1)
                                .max(1);
                        }
                    }
                    b"vMerge" if in_cell_properties => {
                        if let Some(Container::Cell(cell)) = containers.last_mut() {
                            cell.merged_up = attribute_string(element, b"val")
                                .is_none_or(|value| value != "restart");
                        }
                    }
                    b"shd" if in_cell_properties => {
                        if let Some(Container::Cell(cell)) = containers.last_mut() {
                            cell.fill = attribute_string(element, b"fill")
                                .as_deref()
                                .and_then(parse_hex_color);
                        }
                    }

                    b"p" => {
                        let fresh = (FormattedParagraph::default(), Vec::new(), false);
                        if empty {
                            let (formatted, _, _) = fresh;
                            push_block(
                                &mut containers,
                                &mut section,
                                WordBlock::Paragraph(Box::new(formatted)),
                            );
                        } else {
                            paragraph = Some(fresh);
                        }
                    }
                    b"pPr" if !empty && paragraph.is_some() => in_paragraph_properties = true,
                    b"rPr" if !empty => in_run_properties = true,
                    b"sectPr" if !empty => {
                        in_section = true;
                        section_page = PageSetup::default();
                    }
                    b"pgSz" if in_section => {
                        if let Some(width) = attribute_f32(element, b"w") {
                            section_page.width = width / 20.0;
                        }
                        if let Some(height) = attribute_f32(element, b"h") {
                            section_page.height = height / 20.0;
                        }
                    }
                    b"pgMar" if in_section => {
                        let read = |key: &[u8], fallback: f32| {
                            attribute_f32(element, key).map_or(fallback, |value| value.abs() / 20.0)
                        };
                        section_page.margin_top = read(b"top", section_page.margin_top);
                        section_page.margin_right = read(b"right", section_page.margin_right);
                        section_page.margin_bottom = read(b"bottom", section_page.margin_bottom);
                        section_page.margin_left = read(b"left", section_page.margin_left);
                    }
                    _ if in_section => {}
                    b"pageBreakBefore" if in_paragraph_properties && !in_run_properties => {
                        if let Some((_, _, before)) = paragraph.as_mut() {
                            *before = attribute_string(element, b"val")
                                .is_none_or(|value| !matches!(value.as_str(), "0" | "false"));
                        }
                    }
                    _ if in_paragraph_properties && !in_run_properties => {
                        if let Some((formatted, _, _)) = paragraph.as_mut() {
                            apply_paragraph_property(&mut formatted.format, &name, element);
                        }
                    }
                    _ if in_paragraph_properties => {}
                    b"hyperlink" if !empty => {
                        hyperlink = attribute_string(element, b"id").map(|id| format!("{HYPERLINK_RELATIONSHIP}{id}"));
                    }
                    b"r" if !empty => {
                        in_run = true;
                        run_format = RunFormat {
                            link: hyperlink.clone(),
                            ..RunFormat::default()
                        };
                        run_text.clear();
                    }
                    _ if in_run_properties => apply_run_property(&mut run_format, &name, element),
                    b"t" if !empty && in_run => in_text = true,
                    b"tab" if in_run => run_text.push('\t'),
                    b"cr" if in_run => run_text.push('\n'),
                    b"noBreakHyphen" if in_run => run_text.push('\u{2011}'),
                    b"sym" if in_run => {
                        if let Some(character) = attribute_string(element, b"char")
                            .and_then(|code| u32::from_str_radix(&code, 16).ok())
                            .map(symbol_character)
                        {
                            run_text.push(character);
                        }
                    }
                    b"br" if in_run => {
                        if attribute_string(element, b"type").as_deref() == Some("page") {
                            flush_run(&mut paragraph, &mut run_text, &run_format);
                            if let Some((_, pieces, _)) = paragraph.as_mut() {
                                pieces.push(Piece::PageBreak);
                            }
                        } else {
                            run_text.push('\n');
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::End(element)) => {
                let name = local_name(element.name().as_ref()).to_vec();
                if skipping > 0 {
                    skipping -= 1;
                    continue;
                }
                if picture.is_some() {
                    if matches!(name.as_slice(), b"drawing" | b"pict" | b"object") {
                        let finished = picture.take().unwrap_or_default();
                        if let Some(relationship) = finished.relationship {
                            flush_run(&mut paragraph, &mut run_text, &run_format);
                            if let Some((formatted, pieces, _)) = paragraph.as_mut() {
                                pieces.push(Piece::Picture(WordPicture {
                                    relationship,
                                    width: finished.width,
                                    height: finished.height,
                                    align: formatted.format.align,
                                }));
                            }
                        }
                    }
                    continue;
                }
                match name.as_slice() {
                    b"t" => in_text = false,
                    b"rPr" => in_run_properties = false,
                    b"pPr" => in_paragraph_properties = false,
                    b"tblPr" => in_table_properties = false,
                    b"trPr" => in_row_properties = false,
                    b"tcPr" => in_cell_properties = false,
                    b"r" => {
                        flush_run(&mut paragraph, &mut run_text, &run_format);
                        in_run = false;
                    }
                    b"hyperlink" => hyperlink = None,
                    b"sectPr" => {
                        in_section = false;
                        if paragraph.is_some() {
                            // A section break: this paragraph is the last one
                            // set on the paper just described.
                            section_ends_here = true;
                        } else {
                            section.page = section_page;
                        }
                    }
                    b"p" => {
                        if let Some((formatted, pieces, break_before)) = paragraph.take() {
                            let align = formatted.format.align;
                            if break_before {
                                push_block(&mut containers, &mut section, WordBlock::PageBreak);
                            }
                            let mut current = FormattedParagraph {
                                runs: Vec::new(),
                                format: formatted.format.clone(),
                            };
                            let mut wrote_text = false;
                            let mut had_pieces = false;
                            for piece in pieces {
                                match piece {
                                    Piece::Run(run) => current.runs.push(run),
                                    other => {
                                        had_pieces = true;
                                        if !current.runs.is_empty() {
                                            wrote_text = true;
                                            push_block(
                                                &mut containers,
                                                &mut section,
                                                WordBlock::Paragraph(Box::new(std::mem::replace(
                                                    &mut current,
                                                    FormattedParagraph {
                                                        runs: Vec::new(),
                                                        format: formatted.format.clone(),
                                                    },
                                                ))),
                                            );
                                        }
                                        push_block(
                                            &mut containers,
                                            &mut section,
                                            match other {
                                                Piece::PageBreak => WordBlock::PageBreak,
                                                Piece::Picture(mut picture) => {
                                                    picture.align = picture.align.or(align);
                                                    WordBlock::Picture(picture)
                                                }
                                                Piece::Run(_) => unreachable!(),
                                            },
                                        );
                                    }
                                }
                            }
                            // An empty paragraph still takes a line; one that
                            // held only a picture or a break does not add one.
                            if !current.runs.is_empty() || (!wrote_text && !had_pieces) {
                                push_block(
                                    &mut containers,
                                    &mut section,
                                    WordBlock::Paragraph(Box::new(current)),
                                );
                            }
                        }
                        if section_ends_here {
                            section_ends_here = false;
                            section.page = section_page;
                            body.sections.push(std::mem::take(&mut section));
                        }
                    }
                    b"tc" => {
                        if let Some(Container::Cell(cell)) = containers.pop() {
                            if let Some(Container::Row(row)) = containers.last_mut() {
                                row.cells.push(cell);
                            }
                        }
                    }
                    b"tr" => {
                        if let Some(Container::Row(row)) = containers.pop() {
                            if let Some(Container::Table(table)) = containers.last_mut() {
                                table.rows.push(row);
                            }
                        }
                    }
                    b"tbl" => {
                        if let Some(Container::Table(table)) = containers.pop() {
                            push_block(&mut containers, &mut section, WordBlock::Table(table));
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(content)) if in_text && skipping == 0 && picture.is_none() => {
                let decoded = content
                    .decode()
                    .map_err(|error| CoreError::Decode(format!("bad text in document.xml: {error}")))?;
                run_text.push_str(&decoded);
            }
            Ok(Event::GeneralRef(entity)) if in_text && skipping == 0 && picture.is_none() => {
                if let Ok(Some(character)) = entity.resolve_char_ref() {
                    run_text.push(character);
                } else if let Ok(name) = std::str::from_utf8(entity.as_ref()) {
                    if let Some(resolved) = quick_xml::escape::resolve_predefined_entity(name) {
                        run_text.push_str(resolved);
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(error) => {
                return Err(CoreError::Decode(format!(
                    "malformed document.xml at byte {}: {error}",
                    reader.buffer_position()
                )))
            }
            _ => {}
        }
        buffer.clear();
    }

    if !section.blocks.is_empty() || body.sections.is_empty() {
        body.sections.push(section);
    }
    Ok(body)
}

/// Close the text gathered so far into a run of the paragraph.
fn flush_run(
    paragraph: &mut Option<(FormattedParagraph, Vec<Piece>, bool)>,
    text: &mut String,
    format: &RunFormat,
) {
    if text.is_empty() {
        return;
    }
    if let Some((_, pieces, _)) = paragraph.as_mut() {
        pieces.push(Piece::Run(FormattedRun {
            text: std::mem::take(text),
            format: format.clone(),
        }));
    } else {
        text.clear();
    }
}

fn push_block(containers: &mut [Container], section: &mut WordSection, block: WordBlock) {
    match containers.last_mut() {
        Some(Container::Cell(cell)) => cell.blocks.push(block),
        // Content directly inside a table or a row is malformed; keeping it in
        // the section loses nothing.
        _ => section.blocks.push(block),
    }
}

/// `width:120pt;height:40pt` from a VML shape's style, in points.
fn vml_size(style: &str) -> Option<(f32, f32)> {
    let mut width = None;
    let mut height = None;
    for declaration in style.split(';') {
        let (key, value) = declaration.split_once(':')?;
        let value = value.trim();
        let points = if let Some(number) = value.strip_suffix("pt") {
            number.trim().parse::<f32>().ok()
        } else if let Some(number) = value.strip_suffix("in") {
            number.trim().parse::<f32>().ok().map(|inches| inches * 72.0)
        } else if let Some(number) = value.strip_suffix("px") {
            number.trim().parse::<f32>().ok().map(|pixels| pixels * 0.75)
        } else {
            value.parse::<f32>().ok().map(|pixels| pixels * 0.75)
        };
        match key.trim() {
            "width" => width = points,
            "height" => height = points,
            _ => {}
        }
    }
    Some((width?, height?))
}

/// A `w:sym` character. Symbol fonts put their glyphs in the private-use area
/// at `F000`; the character the author saw is the low byte in that font's own
/// encoding, which for the ASCII range is the character itself.
fn symbol_character(code: u32) -> char {
    let code = if (0xF020..=0xF07E).contains(&code) { code - 0xF000 } else { code };
    char::from_u32(code).unwrap_or('\u{FFFD}')
}
