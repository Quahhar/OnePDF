//! Flowing content onto pages: what a word processor does when it prints.
//!
//! A Word document or a spreadsheet does not say where anything is on a page;
//! it says what comes after what, and how wide the paper is. This lays that
//! out: paragraphs through the render core (so wrapping, shaping and every
//! script are cosmic-text's), tables row by row, pictures scaled to fit, and a
//! new page whenever the next line does not fit on this one.

use crate::codec::ooxml::docx_body::PageSetup;
use crate::codec::pdf::compose::{Area, ComposedPage, Composition, Rgba};
use crate::render::display_list::DisplayList;
use crate::render::{layout_paragraphs, FontStack, Paragraph, TextAlign};

/// Something that flows down a page.
#[derive(Debug, Clone)]
pub enum Block {
    Paragraph(Paragraph),
    /// A picture from [`Composition::picture`], at its size in points.
    Picture {
        index: usize,
        width: f32,
        height: f32,
        align: TextAlign,
    },
    Table(Table),
    PageBreak,
}

#[derive(Debug, Clone, Default)]
pub struct Table {
    /// Column widths in points. Scaled down together if they are wider than
    /// the page.
    pub columns: Vec<f32>,
    pub rows: Vec<Row>,
    /// The colour of the grid, or `None` for a table drawn without one.
    pub grid: Option<Rgba>,
    /// Rows at the top repeated on every page the table runs onto.
    pub header_rows: usize,
    /// Space inside each cell, across and down.
    pub padding: (f32, f32),
}

#[derive(Debug, Clone, Default)]
pub struct Row {
    pub cells: Vec<Cell>,
    pub min_height: f32,
}

#[derive(Debug, Clone, Default)]
pub struct Cell {
    pub blocks: Vec<Block>,
    /// Grid columns covered.
    pub span: usize,
    pub fill: Option<Rgba>,
}

/// A run of blocks on the same paper.
#[derive(Debug, Clone)]
pub struct Section {
    pub page: PageSetup,
    pub blocks: Vec<Block>,
}

/// Where the next thing goes.
struct Pager<'c> {
    composition: &'c mut Composition,
    page: PageSetup,
    /// The page being filled, as an index into the composition, once one is
    /// open.
    current: Option<usize>,
    y: f64,
}

impl Pager<'_> {
    fn top(&self) -> f64 {
        self.page.margin_top as f64
    }

    fn bottom(&self) -> f64 {
        (self.page.height - self.page.margin_bottom) as f64
    }

    fn left(&self) -> f64 {
        self.page.margin_left as f64
    }

    fn width(&self) -> f64 {
        ((self.page.width - self.page.margin_left - self.page.margin_right) as f64).max(36.0)
    }

    fn page(&mut self) -> &mut ComposedPage {
        if self.current.is_none() {
            self.new_page();
        }
        let index = self.current.unwrap_or(0);
        &mut self.composition.pages[index]
    }

    fn new_page(&mut self) {
        self.composition
            .pages
            .push(ComposedPage::new(self.page.width as f64, self.page.height as f64));
        self.current = Some(self.composition.pages.len() - 1);
        self.y = self.top();
    }

    /// Whether anything has been put on the page being filled.
    fn page_has_content(&self) -> bool {
        self.y > self.top() + 0.01
    }

    /// Room for `height` more points, starting a page if this one is full.
    fn make_room(&mut self, height: f64) {
        if self.current.is_none() {
            self.new_page();
        }
        if self.y + height > self.bottom() && self.page_has_content() {
            self.new_page();
        }
    }
}

/// Lay every section out, onto the composition's pages.
pub fn lay_out(sections: &[Section], fonts: &mut FontStack, composition: &mut Composition) {
    for section in sections {
        let mut pager = Pager {
            composition,
            page: section.page,
            current: None,
            y: 0.0,
        };
        pager.new_page();
        for block in &section.blocks {
            place_block(&mut pager, block, fonts);
        }
    }
}

fn place_block(pager: &mut Pager, block: &Block, fonts: &mut FontStack) {
    match block {
        Block::PageBreak => pager.new_page(),
        Block::Paragraph(paragraph) => place_paragraph(pager, paragraph, fonts),
        Block::Picture {
            index,
            width,
            height,
            align,
        } => place_picture(pager, *index, *width as f64, *height as f64, *align),
        Block::Table(table) => place_table(pager, table, fonts),
    }
}

/// A paragraph laid out at `width`, and its text as the glyphs' clusters
/// index it.
pub struct LaidParagraph {
    pub list: DisplayList,
    pub text: Vec<u16>,
}

pub fn lay_paragraph(paragraph: &Paragraph, width: f64, fonts: &mut FontStack) -> LaidParagraph {
    let list = layout_paragraphs(fonts, std::slice::from_ref(paragraph), width as f32);
    let text: String = paragraph.spans.iter().map(|span| span.text.as_str()).collect();
    LaidParagraph {
        list,
        text: text.encode_utf16().collect(),
    }
}

fn place_paragraph(pager: &mut Pager, paragraph: &Paragraph, fonts: &mut FontStack) {
    let laid = lay_paragraph(paragraph, pager.width(), fonts);
    if laid.list.lines.is_empty() {
        pager.make_room(laid.list.content_height as f64);
        pager.y += laid.list.content_height as f64;
        return;
    }
    if pager.current.is_none() {
        pager.new_page();
    }
    // Where the list's own y = 0 falls on the page being filled.
    let mut origin = pager.y;
    let mut first = 0;
    let left = pager.left();
    for (index, line) in laid.list.lines.iter().enumerate() {
        let bottom = origin + (line.top + line.height) as f64;
        if bottom > pager.bottom() && (index > first || pager.page_has_content()) {
            // What fits goes on this page; this line starts the next.
            let lines = &laid.list.lines[first..index];
            if !lines.is_empty() {
                pager.page().text(&laid.list, lines, &laid.text, left, origin);
            }
            pager.new_page();
            origin = pager.y - line.top as f64;
            first = index;
        }
    }
    let lines = &laid.list.lines[first..];
    pager.page().text(&laid.list, lines, &laid.text, left, origin);
    pager.y = origin + laid.list.content_height as f64;
}

fn place_picture(pager: &mut Pager, index: usize, width: f64, height: f64, align: TextAlign) {
    if width <= 0.0 || height <= 0.0 {
        return;
    }
    // Never wider than the text, never taller than a page; the picture keeps
    // its own proportions either way.
    let full_height = pager.bottom() - pager.top();
    let scale = (pager.width() / width).min(full_height / height).min(1.0);
    let (width, height) = (width * scale, height * scale);
    pager.make_room(height);
    let x = pager.left()
        + match align {
            TextAlign::Center => (pager.width() - width) / 2.0,
            TextAlign::End => pager.width() - width,
            TextAlign::Start | TextAlign::Justified => 0.0,
        };
    let y = pager.y;
    pager.page().picture(index, Area::new(x, y, width, height));
    pager.y += height;
}

/// A cell's content, laid out and ready to draw at an offset.
enum CellItem {
    Text { laid: LaidParagraph, y: f64 },
    Picture { index: usize, x: f64, y: f64, width: f64, height: f64 },
}

struct LaidRow {
    height: f64,
    /// Per cell: its left edge, width, fill and content.
    cells: Vec<(f64, f64, Option<Rgba>, Vec<CellItem>)>,
}

fn lay_row(row: &Row, columns: &[f64], padding: (f64, f64), fonts: &mut FontStack) -> LaidRow {
    let mut cells = Vec::new();
    let mut column = 0usize;
    let mut content_height = 0f64;
    for cell in &row.cells {
        let span = cell.span.max(1);
        let x: f64 = columns.iter().take(column).sum();
        let width: f64 = columns.iter().skip(column).take(span).sum();
        column += span;
        if width <= 0.0 {
            continue;
        }
        let inner = (width - 2.0 * padding.0).max(4.0);
        let mut items = Vec::new();
        let mut y = padding.1;
        lay_cell_blocks(&cell.blocks, inner, padding.0, &mut y, &mut items, fonts);
        content_height = content_height.max(y + padding.1);
        cells.push((x, width, cell.fill, items));
    }
    LaidRow {
        height: content_height.max(row.min_height as f64),
        cells,
    }
}

fn lay_cell_blocks(
    blocks: &[Block],
    width: f64,
    x: f64,
    y: &mut f64,
    items: &mut Vec<CellItem>,
    fonts: &mut FontStack,
) {
    for block in blocks {
        match block {
            Block::Paragraph(paragraph) => {
                let laid = lay_paragraph(paragraph, width, fonts);
                let height = laid.list.content_height as f64;
                items.push(CellItem::Text { laid, y: *y });
                *y += height;
            }
            Block::Picture {
                index,
                width: picture_width,
                height: picture_height,
                align,
            } => {
                let scale = (width / *picture_width as f64).min(1.0);
                let (w, h) = (*picture_width as f64 * scale, *picture_height as f64 * scale);
                let offset = match align {
                    TextAlign::Center => (width - w) / 2.0,
                    TextAlign::End => width - w,
                    _ => 0.0,
                };
                items.push(CellItem::Picture {
                    index: *index,
                    x: x + offset,
                    y: *y,
                    width: w,
                    height: h,
                });
                *y += h;
            }
            // A table inside a cell is read as its cells' contents in order:
            // the words and pictures survive, the inner grid does not.
            Block::Table(table) => {
                for row in &table.rows {
                    for cell in &row.cells {
                        lay_cell_blocks(&cell.blocks, width, x, y, items, fonts);
                    }
                }
            }
            Block::PageBreak => {}
        }
    }
}

fn draw_row(pager: &mut Pager, laid: &LaidRow, table: &Table, left: f64, padding_x: f64) {
    let y = pager.y;
    let page = pager.page();
    for (x, width, fill, items) in &laid.cells {
        let x = left + x;
        if let Some(fill) = fill {
            page.fill(Area::new(x, y, *width, laid.height), *fill);
        }
        for item in items {
            match item {
                CellItem::Text { laid: text, y: offset } => {
                    page.text(&text.list, &text.list.lines, &text.text, x + padding_x, y + offset);
                }
                CellItem::Picture {
                    index,
                    x: offset_x,
                    y: offset_y,
                    width,
                    height,
                } => page.picture(*index, Area::new(x + offset_x, y + offset_y, *width, *height)),
            }
        }
        if let Some(grid) = table.grid {
            page.stroke(
                vec![
                    (x, y),
                    (x + width, y),
                    (x + width, y + laid.height),
                    (x, y + laid.height),
                ],
                true,
                0.5,
                grid,
            );
        }
    }
    pager.y += laid.height;
}

fn place_table(pager: &mut Pager, table: &Table, fonts: &mut FontStack) {
    let available = pager.width();
    let count = table
        .rows
        .iter()
        .map(|row| row.cells.iter().map(|cell| cell.span.max(1)).sum::<usize>())
        .max()
        .unwrap_or(0)
        .max(table.columns.len());
    if count == 0 {
        return;
    }
    let mut columns: Vec<f64> = (0..count)
        .map(|index| table.columns.get(index).copied().unwrap_or(0.0) as f64)
        .collect();
    // Columns the file gave no width share what the others leave.
    let given: f64 = columns.iter().sum();
    let missing = columns.iter().filter(|width| **width <= 0.0).count();
    if missing > 0 {
        let share = ((available - given).max(available * 0.1)) / missing as f64;
        for width in columns.iter_mut().filter(|width| **width <= 0.0) {
            *width = share;
        }
    }
    let total: f64 = columns.iter().sum();
    if total > available {
        let scale = available / total;
        for width in &mut columns {
            *width *= scale;
        }
    }
    let padding = (table.padding.0 as f64, table.padding.1 as f64);
    let left = pager.left();

    let header: Vec<LaidRow> = table
        .rows
        .iter()
        .take(table.header_rows)
        .map(|row| lay_row(row, &columns, padding, fonts))
        .collect();
    for (index, row) in table.rows.iter().enumerate() {
        let laid = if index < header.len() {
            None
        } else {
            Some(lay_row(row, &columns, padding, fonts))
        };
        let laid_ref = laid.as_ref().unwrap_or_else(|| &header[index]);
        if pager.current.is_none() {
            pager.new_page();
        }
        if pager.y + laid_ref.height > pager.bottom() && pager.page_has_content() {
            pager.new_page();
            if index >= header.len() {
                for header_row in &header {
                    draw_row(pager, header_row, table, left, padding.0);
                }
            }
        }
        draw_row(pager, laid_ref, table, left, padding.0);
    }
}
