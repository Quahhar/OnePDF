//! Spreadsheets to PDF, and PDF to Excel.
//!
//! **In**: `calamine` reads the workbook: `.xlsx`, `.xlsm`, `.xlsb`, the
//! old `.xls`, and OpenDocument `.ods` alike, and each sheet is printed the
//! way a spreadsheet prints: a grid of its used cells, numbers right-aligned,
//! text spilling into the empty cells beside it, turned landscape or scaled
//! down when it is too wide for the paper.
//!
//! **Out**: `rust_xlsxwriter` writes the workbook. Each PDF page becomes a
//! sheet; its words are put into rows by the line they sit on and into
//! columns by where they sit across the page, and anything that reads as a
//! number is stored as a number, so it can be summed.

use std::io::Cursor;

use calamine::{open_workbook_auto_from_rs, Data, Reader};
use rust_xlsxwriter::{Format, FormatAlign, Workbook};

use super::flow::{self, Block, Cell, Row, Section};
use super::reading::{Bounds, Page};
use super::typeset::Typeset;
use crate::codec::ooxml::docx_body::PageSetup;
use crate::codec::pdf::compose::Composition;
use crate::codec::pdf::fontset::{FaceClass, FontSet};
use crate::core::convert::Converted;
use crate::core::error::{CoreError, Result};
use crate::render::{
    layout_text, FontFamily, LayoutOptions, Paragraph, ParagraphStyle, StyledSpan, TextAlign,
    TextStyle, WrapMode,
};

/// Size cells are printed at.
const CELL_SIZE: f32 = 10.0;
/// Space inside a cell, across and down.
const CELL_PADDING: (f32, f32) = (3.0, 1.5);
/// Widest a column is drawn before its text wraps.
const MAX_COLUMN: f32 = 216.0;
const MIN_COLUMN: f32 = 18.0;
/// Scaled down further than this, print is too small to read; a sheet that
/// wide is split across pages instead.
const MIN_SCALE: f32 = 0.55;
const GRID: u32 = 0xBFBF_BFFF;
/// A4, in points, with half-inch margins.
const PAPER: (f32, f32) = (595.28, 841.89);
const MARGIN: f32 = 36.0;

/// Whether an Office 97–2003 compound file is a workbook.
pub fn is_workbook(bytes: &[u8]) -> bool {
    open_workbook_auto_from_rs(Cursor::new(bytes)).is_ok()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Kind {
    #[default]
    Text,
    Number,
    Other,
}

/// A cell's value as Excel shows it in the General format.
fn display(data: &Data) -> (String, Kind) {
    match data {
        Data::Empty => (String::new(), Kind::Text),
        Data::String(text) => (text.clone(), Kind::Text),
        Data::Int(value) => (value.to_string(), Kind::Number),
        Data::Float(value) => (general_number(*value), Kind::Number),
        Data::Bool(value) => ((if *value { "TRUE" } else { "FALSE" }).to_string(), Kind::Other),
        Data::DateTime(value) => {
            if value.is_duration() {
                (general_number(value.as_f64()), Kind::Number)
            } else {
                (serial_date(value.as_f64()), Kind::Number)
            }
        }
        Data::DateTimeIso(text) | Data::DurationIso(text) => (text.clone(), Kind::Number),
        Data::Error(error) => (error.to_string(), Kind::Other),
    }
}

/// Up to eleven significant digits and no trailing zeros, as General does.
fn general_number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        return format!("{}", value as i64);
    }
    let text = format!("{:.*}", 10usize.saturating_sub(value.abs().log10().max(0.0) as usize), value);
    let text = text.trim_end_matches('0').trim_end_matches('.').to_string();
    if text == "-0" {
        "0".to_string()
    } else {
        text
    }
}

/// An Excel date serial (days since 1899-12-30) as `YYYY-MM-DD`, with the
/// time when there is one.
fn serial_date(serial: f64) -> String {
    let days = serial.floor() as i64;
    // Civil-from-days (Howard Hinnant's algorithm), from 1970-01-01.
    let z = days - 25_569 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let day_of_year = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let seconds = ((serial - serial.floor()) * 86_400.0).round() as i64;
    if seconds == 0 {
        format!("{year:04}-{month:02}-{day:02}")
    } else {
        format!(
            "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    }
}

pub fn to_pdf(bytes: &[u8], fonts: FontSet) -> Result<Converted> {
    let mut workbook = open_workbook_auto_from_rs(Cursor::new(bytes))
        .map_err(|error| CoreError::Decode(format!("this spreadsheet cannot be read: {error}")))?;
    let names = workbook.sheet_names().to_vec();
    let mut sheets: Vec<(String, Vec<Vec<(String, Kind)>>)> = Vec::new();
    let mut unreadable = Vec::new();
    for name in &names {
        match workbook.worksheet_range(name) {
            Ok(range) => {
                let rows: Vec<Vec<(String, Kind)>> =
                    range.rows().map(|row| row.iter().map(display).collect()).collect();
                if rows.iter().flatten().any(|(text, _)| !text.is_empty()) {
                    sheets.push((name.clone(), rows));
                }
            }
            Err(_) => unreadable.push(name.clone()),
        }
    }

    let text: String = sheets
        .iter()
        .flat_map(|(name, rows)| std::iter::once(name.as_str()).chain(rows.iter().flatten().map(|(text, _)| text.as_str())))
        .collect::<Vec<_>>()
        .join(" ");
    let mut typeset = Typeset::new(fonts);
    typeset.prepare(&[(FaceClass::SansSerif, false, false), (FaceClass::SansSerif, true, false)], &text);
    if !typeset.has_faces() {
        return Err(CoreError::UnsupportedFormat(
            "no fonts are available to set this spreadsheet's text in".to_string(),
        ));
    }
    let family = typeset.family(None, FaceClass::SansSerif);

    let mut sections = Vec::new();
    let mut split_sheets = Vec::new();
    for (name, rows) in &sheets {
        let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
        let style = |size: f32, bold: bool| TextStyle {
            family: family.clone(),
            size,
            line_height: size * 1.2,
            weight: if bold { 700 } else { 400 },
            color: Some(0x0000_00FF),
            ..TextStyle::default()
        };
        // Natural widths, measured in the face the cells will be set in.
        let mut widths = vec![MIN_COLUMN; columns];
        for row in rows {
            for (column, (text, _)) in row.iter().enumerate() {
                if text.is_empty() {
                    continue;
                }
                let longest = text.lines().max_by_key(|line| line.chars().count()).unwrap_or("");
                let measured = layout_text(
                    &mut typeset.fonts,
                    longest,
                    &style(CELL_SIZE, false),
                    &LayoutOptions {
                        width: None,
                        align: TextAlign::Start,
                        wrap: WrapMode::None,
                    },
                )
                .content_width;
                widths[column] = widths[column].max((measured + 2.0 * CELL_PADDING.0 + 1.0).min(MAX_COLUMN));
            }
        }
        let total: f32 = widths.iter().sum();
        let portrait = PAPER.0 - 2.0 * MARGIN;
        let landscape = PAPER.1 - 2.0 * MARGIN;
        let (page, room) = if total <= portrait {
            (paper(false), portrait)
        } else {
            (paper(true), landscape)
        };
        let scale = (room / total).clamp(MIN_SCALE, 1.0);
        // Columns in bands that each fit across the page at that scale.
        let mut bands: Vec<std::ops::Range<usize>> = Vec::new();
        let mut start = 0;
        let mut used = 0.0;
        for (column, width) in widths.iter().enumerate() {
            if used + width * scale > room && column > start {
                bands.push(start..column);
                start = column;
                used = 0.0;
            }
            used += width * scale;
        }
        bands.push(start..columns);
        if bands.len() > 1 {
            split_sheets.push(name.clone());
        }

        for band in bands {
            let mut blocks = Vec::new();
            if sheets.len() > 1 {
                blocks.push(Block::Paragraph(Paragraph {
                    spans: vec![StyledSpan::new(name.clone(), style(12.0, true))],
                    default_style: style(12.0, true),
                    style: ParagraphStyle {
                        space_after: 6.0,
                        ..ParagraphStyle::default()
                    },
                    marker: None,
                }));
            }
            let table_rows: Vec<Row> = rows
                .iter()
                .map(|row| {
                    let mut cells = Vec::new();
                    let mut column = band.start;
                    while column < band.end {
                        let (text, kind) = row.get(column).cloned().unwrap_or_default();
                        // Text spills into the empty cells to its right, as
                        // Excel draws it.
                        let mut span = 1;
                        if kind == Kind::Text && !text.is_empty() {
                            while column + span < band.end
                                && row.get(column + span).is_none_or(|(next, _)| next.is_empty())
                            {
                                span += 1;
                            }
                        }
                        let align = match kind {
                            Kind::Number => TextAlign::End,
                            Kind::Other => TextAlign::Center,
                            Kind::Text => TextAlign::Start,
                        };
                        let cell_style = style(CELL_SIZE * scale, false);
                        cells.push(Cell {
                            blocks: if text.is_empty() {
                                Vec::new()
                            } else {
                                vec![Block::Paragraph(Paragraph {
                                    spans: vec![StyledSpan::new(text, cell_style.clone())],
                                    default_style: cell_style,
                                    style: ParagraphStyle {
                                        align,
                                        ..ParagraphStyle::default()
                                    },
                                    marker: None,
                                })]
                            },
                            span,
                            fill: None,
                        });
                        column += span;
                    }
                    Row {
                        cells,
                        min_height: CELL_SIZE * scale * 1.2 + 2.0 * CELL_PADDING.1,
                    }
                })
                .collect();
            blocks.push(Block::Table(flow::Table {
                columns: widths[band.clone()].iter().map(|width| width * scale).collect(),
                rows: table_rows,
                grid: Some(GRID),
                header_rows: 0,
                padding: CELL_PADDING,
            }));
            sections.push(Section { page, blocks });
        }
    }
    if sections.is_empty() {
        sections.push(Section {
            page: paper(false),
            blocks: Vec::new(),
        });
    }

    let mut composition = Composition::new();
    flow::lay_out(&sections, &mut typeset.fonts, &mut composition);
    let pdf = composition.finish(&typeset.fonts)?;

    let mut notes = vec![
        "Values are shown as Excel's General format shows them; cell colours, fonts, borders, number formats, charts and pictures are not carried."
            .to_string(),
    ];
    if sheets.is_empty() {
        notes.push("Every sheet in this workbook is empty.".to_string());
    }
    if !split_sheets.is_empty() {
        notes.push(format!(
            "{} {} too wide for one page even scaled down, so {} columns continue on the pages after.",
            super::name_list(&split_sheets, 4),
            if split_sheets.len() == 1 { "is" } else { "are" },
            if split_sheets.len() == 1 { "its" } else { "their" }
        ));
    }
    if !unreadable.is_empty() {
        notes.push(format!(
            "{} could not be read and {} left out.",
            super::name_list(&unreadable, 4),
            if unreadable.len() == 1 { "was" } else { "were" }
        ));
    }
    let _ = FontFamily::SansSerif;
    Ok(Converted { bytes: pdf, notes })
}

fn paper(landscape: bool) -> PageSetup {
    let (width, height) = if landscape { (PAPER.1, PAPER.0) } else { PAPER };
    PageSetup {
        width,
        height,
        margin_top: MARGIN,
        margin_right: MARGIN,
        margin_bottom: MARGIN,
        margin_left: MARGIN,
    }
}

// ---------------------------------------------------------------------------
// PDF to Excel
// ---------------------------------------------------------------------------

/// A line of text on a page, broken into the cells it reads as.
struct SheetLine {
    baseline: f64,
    size: f64,
    bold: bool,
    cells: Vec<(Bounds, String)>,
}

/// A number as a spreadsheet stores it, and the format that shows it the way
/// the page did: `1,234.50` is 1234.5 shown with a separator and two places,
/// `(12)` is minus twelve, `45%` is 0.45.
fn as_number(text: &str) -> Option<(f64, String)> {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.len() > 32 {
        return None;
    }
    let (negative, body) = if let Some(inner) = trimmed.strip_prefix('(').and_then(|rest| rest.strip_suffix(')')) {
        (true, inner.trim())
    } else if let Some(rest) = trimmed.strip_prefix('-').or_else(|| trimmed.strip_prefix('\u{2212}')) {
        (true, rest.trim())
    } else {
        (false, trimmed.strip_prefix('+').unwrap_or(trimmed))
    };
    let (percent, body) = match body.strip_suffix('%') {
        Some(rest) => (true, rest.trim()),
        None => (false, body),
    };
    if body.is_empty() || !body.chars().next()?.is_ascii_digit() {
        return None;
    }
    let (whole, fraction) = match body.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (body, None),
    };
    if fraction.is_some_and(|fraction| fraction.is_empty() || !fraction.chars().all(|c| c.is_ascii_digit())) {
        return None;
    }
    let grouped = whole.contains(',');
    if grouped {
        let groups: Vec<&str> = whole.split(',').collect();
        let well_formed = !groups[0].is_empty()
            && groups[0].len() <= 3
            && groups[1..].iter().all(|group| group.len() == 3)
            && groups.iter().all(|group| group.chars().all(|c| c.is_ascii_digit()));
        if !well_formed {
            return None;
        }
    } else if !whole.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    // A code with a leading zero is an identifier, not a quantity.
    if !grouped && whole.len() > 1 && whole.starts_with('0') && fraction.is_none() {
        return None;
    }
    let digits: String = whole.chars().filter(char::is_ascii_digit).collect();
    let mut value: f64 = format!("{digits}.{}", fraction.unwrap_or("0")).parse().ok()?;
    if negative {
        value = -value;
    }
    let places = fraction.map_or(0, str::len);
    let mut format = if grouped { "#,##0".to_string() } else { "0".to_string() };
    if places > 0 {
        format.push('.');
        format.push_str(&"0".repeat(places));
    }
    if percent {
        value /= 100.0;
        format.push('%');
    }
    if trimmed.starts_with('(') {
        format = format!("{format};({format})");
    }
    Some((value, format))
}

fn page_lines(page: &Page) -> Vec<SheetLine> {
    let mut lines = Vec::new();
    for block in &page.blocks {
        let bold = block.runs.iter().all(|run| run.bold || run.text.trim().is_empty());
        for line in &block.lines {
            let mut pieces = line.pieces.clone();
            if pieces.is_empty() {
                pieces.push((line.bounds, line.text.clone()));
            }
            pieces.sort_by(|a, b| a.0.left.partial_cmp(&b.0.left).unwrap_or(std::cmp::Ordering::Equal));
            // Pieces closer than a wide space are one cell; further apart,
            // the page left a column's gap between them.
            let gap = block.font_size.max(4.0) * 0.8;
            let mut cells: Vec<(Bounds, String)> = Vec::new();
            for (bounds, text) in pieces {
                match cells.last_mut() {
                    Some((cell, cell_text)) if bounds.left - cell.right() < gap => {
                        if bounds.left - cell.right() > block.font_size * 0.1
                            && !cell_text.ends_with(' ')
                            && !text.starts_with(' ')
                        {
                            cell_text.push(' ');
                        }
                        cell_text.push_str(&text);
                        let right = cell.right().max(bounds.right());
                        cell.width = right - cell.left;
                    }
                    _ => cells.push((bounds, text)),
                }
            }
            let mut cells: Vec<(Bounds, String)> = cells
                .into_iter()
                .map(|(bounds, text)| (bounds, text.trim().to_string()))
                .filter(|(_, text)| !text.is_empty())
                .collect();
            if let (Some(marker), Some(first)) = (&block.marker, cells.first_mut()) {
                if std::ptr::eq(line, &block.lines[0]) {
                    first.1 = format!("{marker} {}", first.1);
                }
            }
            lines.push(SheetLine {
                baseline: line.baseline,
                size: block.font_size,
                bold,
                cells,
            });
        }
    }
    lines.sort_by(|a, b| a.baseline.partial_cmp(&b.baseline).unwrap_or(std::cmp::Ordering::Equal));
    lines
}

/// Column boundaries across the page: the spans the cells occupy, merged
/// where they overlap. A cell wider than a column could be: a line of a
/// paragraph: does not get a say.
fn column_spans(lines: &[SheetLine], page_width: f64) -> Vec<(f64, f64)> {
    let mut spans: Vec<(f64, f64)> = lines
        .iter()
        .flat_map(|line| line.cells.iter())
        .filter(|(bounds, _)| bounds.width < page_width * 0.45)
        .map(|(bounds, _)| (bounds.left, bounds.right()))
        .collect();
    spans.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut merged: Vec<(f64, f64)> = Vec::new();
    for (left, right) in spans {
        match merged.last_mut() {
            Some(last) if left <= last.1 + 1.0 => last.1 = last.1.max(right),
            _ => merged.push((left, right)),
        }
    }
    if merged.is_empty() {
        merged.push((0.0, page_width));
    }
    merged
}

fn column_of(bounds: &Bounds, spans: &[(f64, f64)]) -> usize {
    spans
        .iter()
        .enumerate()
        .map(|(index, (left, right))| {
            let overlap = bounds.right().min(*right) - bounds.left.max(*left);
            (index, overlap, (bounds.left - left).abs())
        })
        .max_by(|a, b| {
            a.1.partial_cmp(&b.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal))
        })
        .map_or(0, |(index, _, _)| index)
}

pub fn from_pdf(pages: &[Page]) -> Result<Converted> {
    let mut workbook = Workbook::new();
    let bold = Format::new().set_bold();
    let mut empty_pages = Vec::new();
    let mut pictures = 0usize;
    for page in pages {
        pictures += page.pictures.len();
        let sheet = workbook.add_worksheet();
        sheet
            .set_name(format!("Page {}", page.index + 1))
            .map_err(|error| CoreError::Encode(format!("a sheet could not be named: {error}")))?;
        let lines = page_lines(page);
        if lines.iter().all(|line| line.cells.is_empty()) {
            empty_pages.push((page.index + 1).to_string());
            continue;
        }
        let spans = column_spans(&lines, page.width);
        let mut widths = vec![8.43f64; spans.len()];

        // Lines whose baselines are within a fraction of a line of each other
        // are one row: a table's cells are rarely set on exactly one baseline.
        let mut rows: Vec<Vec<&SheetLine>> = Vec::new();
        for line in &lines {
            match rows.last_mut() {
                Some(row) if (row[0].baseline - line.baseline).abs() <= row[0].size.min(line.size) * 0.4 => row.push(line),
                _ => rows.push(vec![line]),
            }
        }
        let mut sheet_row: u32 = 0;
        let mut previous: Option<(f64, f64)> = None;
        for row in rows {
            let baseline = row[0].baseline;
            let size = row.iter().map(|line| line.size).fold(0.0, f64::max);
            // A gap of more than a line and a half is a break between
            // paragraphs or tables: kept as an empty row.
            if let Some((last, last_size)) = previous {
                if baseline - last > 2.2 * last_size.max(size) {
                    sheet_row += 1;
                }
            }
            previous = Some((baseline, size));
            let mut cells: Vec<(usize, String, bool)> = Vec::new();
            for line in &row {
                for (bounds, text) in &line.cells {
                    let column = column_of(bounds, &spans);
                    match cells.iter_mut().find(|(existing, _, _)| *existing == column) {
                        Some((_, existing, _)) => {
                            existing.push(' ');
                            existing.push_str(text);
                        }
                        None => cells.push((column, text.clone(), line.bold)),
                    }
                }
            }
            for (column, text, is_bold) in cells {
                let col = u16::try_from(column).unwrap_or(u16::MAX);
                widths[column] = widths[column].max((text.chars().count() as f64 * 1.1 + 1.0).min(60.0));
                let result = match as_number(&text) {
                    Some((value, number_format)) => {
                        let mut format = Format::new().set_num_format(number_format).set_align(FormatAlign::Right);
                        if is_bold {
                            format = format.set_bold();
                        }
                        sheet.write_number_with_format(sheet_row, col, value, &format).map(|_| ())
                    }
                    None if is_bold => sheet.write_string_with_format(sheet_row, col, &text, &bold).map(|_| ()),
                    None => sheet.write_string(sheet_row, col, &text).map(|_| ()),
                };
                result.map_err(|error| CoreError::Encode(format!("a cell could not be written: {error}")))?;
            }
            sheet_row += 1;
        }
        for (column, width) in widths.iter().enumerate() {
            sheet
                .set_column_width(u16::try_from(column).unwrap_or(u16::MAX), *width)
                .map_err(|error| CoreError::Encode(format!("a column could not be sized: {error}")))?;
        }
    }
    let bytes = workbook
        .save_to_buffer()
        .map_err(|error| CoreError::Encode(format!("the workbook could not be written: {error}")))?;

    let mut notes = vec![
        "Each page is a sheet. Words are put in rows by the line they sit on and in columns by where they sit across the page; numbers are stored as numbers."
            .to_string(),
    ];
    if pictures > 0 {
        notes.push(format!("{pictures} picture{} left out.", if pictures == 1 { " was" } else { "s were" }));
    }
    if !empty_pages.is_empty() {
        notes.push(format!(
            "{} {} no text, so {} empty. A scanned page needs OCR first.",
            if empty_pages.len() == 1 { "Page" } else { "Pages" },
            if empty_pages.len() == 1 { format!("{} has", empty_pages[0]) } else { format!("{} have", super::name_list(&empty_pages, 8)) },
            if empty_pages.len() == 1 { "its sheet is" } else { "their sheets are" }
        ));
    }
    Ok(Converted { bytes, notes })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_the_way_the_page_wrote_them() {
        assert_eq!(as_number("1,234.50"), Some((1234.5, "#,##0.00".to_string())));
        assert_eq!(as_number("(12)"), Some((-12.0, "0;(0)".to_string())));
        assert_eq!(as_number("45%"), Some((0.45, "0%".to_string())));
        assert_eq!(as_number("-3.5"), Some((-3.5, "0.0".to_string())));
        assert_eq!(as_number("007"), None, "a code with a leading zero stays text");
        assert_eq!(as_number("12,34"), None, "a malformed group is not a number");
        assert_eq!(as_number("₦1,200"), None, "a currency sign keeps it as the page wrote it");
        assert_eq!(as_number("Total"), None);
    }

    #[test]
    fn dates_come_out_as_the_calendar_has_them() {
        assert_eq!(serial_date(45_000.0), "2023-03-15");
        assert_eq!(serial_date(1.0), "1899-12-31");
        assert_eq!(serial_date(45_000.5), "2023-03-15 12:00:00");
    }

    #[test]
    fn general_numbers_drop_trailing_zeros() {
        assert_eq!(general_number(3.0), "3");
        assert_eq!(general_number(0.1 + 0.2), "0.3");
        assert_eq!(general_number(-12.25), "-12.25");
    }
}
