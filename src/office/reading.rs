//! A PDF's pages as the other formats need them: paragraphs with the style of
//! every stretch of their text, pictures with their own bytes, and the filled
//! and stroked shapes around them, each with where it is on the page.
//!
//! Everything comes from the engine's own reading of the document: the text
//! blocks the editor boxes, the canvas elements it draws. A scanned page the
//! engine has recognised this session gives its recognised words, so a scan
//! converts to editable text rather than to a picture of text.

use crate::codec::pdf::blocks::PdfTextAlignment;
use crate::codec::pdf::canvas::{PdfCanvasColor, PdfCanvasElementKind};
use crate::core::document::Document;
use crate::core::error::Result;

/// A picture covering this much of a page is the page itself: a scan.
const SCAN_COVERAGE: f64 = 0.85;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Bounds {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

impl Bounds {
    pub fn right(&self) -> f64 {
        self.left + self.width
    }

    pub fn bottom(&self) -> f64 {
        self.top + self.height
    }

    fn overlaps_vertically(&self, other: &Bounds) -> bool {
        self.top < other.bottom() - 0.5 && other.top < self.bottom() - 0.5
    }

    fn overlaps_horizontally(&self, other: &Bounds) -> bool {
        self.left < other.right() - 0.5 && other.left < self.right() - 0.5
    }

    fn union(&self, other: &Bounds) -> Bounds {
        let left = self.left.min(other.left);
        let top = self.top.min(other.top);
        Bounds {
            left,
            top,
            width: self.right().max(other.right()) - left,
            height: self.bottom().max(other.bottom()) - top,
        }
    }
}

/// `0xRRGGBB`.
pub type Rgb = u32;

#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub text: String,
    pub family: Option<String>,
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
    pub serif: bool,
    pub monospace: bool,
    pub underline: bool,
    pub strike: bool,
    pub color: Rgb,
    /// Points above the baseline; negative is below.
    pub rise: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub bounds: Bounds,
    pub baseline: f64,
    pub text: String,
    /// The pieces the line is drawn in, each with its own box: words, or
    /// runs of words the producer set in one go.
    pub pieces: Vec<(Bounds, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
    Justify,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextBlock {
    pub bounds: Bounds,
    pub text: String,
    pub runs: Vec<Run>,
    pub lines: Vec<Line>,
    pub align: Align,
    /// Baseline to baseline.
    pub line_height: f64,
    pub first_line_indent: f64,
    pub font_size: f64,
    /// The block is only a bullet or a list number.
    pub list_marker: bool,
    /// The bullet or number this block is the item of, when the file drew it
    /// as a block of its own beside the item.
    pub marker: Option<String>,
    /// Where that marker starts, which is where the list item really begins.
    pub marker_left: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub bounds: Bounds,
    pub bytes: Vec<u8>,
    /// `"png"` or `"jpeg"`.
    pub format: String,
    pub width_pixels: u32,
    pub height_pixels: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    pub bounds: Bounds,
    pub points: Vec<(f64, f64)>,
    pub fill: Option<Rgb>,
    pub stroke: Option<Rgb>,
    pub line_width: f64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Page {
    pub index: u32,
    pub width: f64,
    pub height: f64,
    pub blocks: Vec<TextBlock>,
    pub pictures: Vec<Picture>,
    pub shapes: Vec<Shape>,
    /// A picture of text whose words have not been recognised: it converts
    /// as a picture, and the conversion says so.
    pub unrecognised_scan: bool,
    /// Pictures that could not be read back out of the file.
    pub unreadable_pictures: u32,
}

/// Something on a page that takes its place in the reading order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    Block(usize),
    Picture(usize),
}

/// The page's content in reading order: a list of bands down the page, each
/// either one column or several side by side, each column its items top to
/// bottom.
pub type Arrangement = Vec<Vec<Vec<Item>>>;

impl Page {
    fn bounds_of(&self, item: Item) -> Bounds {
        match item {
            Item::Block(index) => self.blocks[index].bounds,
            Item::Picture(index) => self.pictures[index].bounds,
        }
    }

    /// Read the page the way a person does: top to bottom, and where things
    /// sit side by side: two columns, a table's cells, a label beside its
    /// value: one column at a time.
    ///
    /// Items whose heights overlap form a band. A band whose items also have
    /// clear space between them across the page is split into columns at
    /// those gaps; one whose items all overlap across stays one column.
    pub fn arrange(&self) -> Arrangement {
        let mut items: Vec<Item> = (0..self.blocks.len())
            .map(Item::Block)
            .chain((0..self.pictures.len()).map(Item::Picture))
            .collect();
        items.sort_by(|a, b| {
            let (a, b) = (self.bounds_of(*a), self.bounds_of(*b));
            a.top
                .partial_cmp(&b.top)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.left.partial_cmp(&b.left).unwrap_or(std::cmp::Ordering::Equal))
        });

        // Bands: runs of items whose vertical extents chain together.
        let mut bands: Vec<(Bounds, Vec<Item>)> = Vec::new();
        for item in items {
            let bounds = self.bounds_of(item);
            match bands.last_mut() {
                Some((extent, members)) if extent.overlaps_vertically(&bounds) => {
                    *extent = extent.union(&bounds);
                    members.push(item);
                }
                _ => bands.push((bounds, vec![item])),
            }
        }

        bands
            .into_iter()
            .map(|(_, members)| {
                // Columns: runs of members whose horizontal extents chain.
                let mut by_left = members.clone();
                by_left.sort_by(|a, b| {
                    self.bounds_of(*a)
                        .left
                        .partial_cmp(&self.bounds_of(*b).left)
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
                let mut columns: Vec<(Bounds, Vec<Item>)> = Vec::new();
                for item in by_left {
                    let bounds = self.bounds_of(item);
                    match columns.last_mut() {
                        Some((extent, column)) if extent.overlaps_horizontally(&bounds) => {
                            *extent = extent.union(&bounds);
                            column.push(item);
                        }
                        _ => columns.push((bounds, vec![item])),
                    }
                }
                columns
                    .into_iter()
                    .map(|(_, mut column)| {
                        column.sort_by(|a, b| {
                            self.bounds_of(*a)
                                .top
                                .partial_cmp(&self.bounds_of(*b).top)
                                .unwrap_or(std::cmp::Ordering::Equal)
                        });
                        column
                    })
                    .collect()
            })
            .collect()
    }

    /// The body text size: the size most characters on the page are set in.
    pub fn body_size(&self) -> f64 {
        body_size(self.blocks.iter())
    }
}

/// The size most characters across `blocks` are set in.
pub fn body_size<'a>(blocks: impl Iterator<Item = &'a TextBlock>) -> f64 {
    let mut counts: Vec<(i64, usize)> = Vec::new();
    for block in blocks {
        for run in &block.runs {
            let key = (run.size * 2.0).round() as i64;
            let characters = run.text.chars().filter(|c| !c.is_whitespace()).count();
            match counts.iter_mut().find(|(size, _)| *size == key) {
                Some((_, count)) => *count += characters,
                None => counts.push((key, characters)),
            }
        }
    }
    counts
        .into_iter()
        .max_by_key(|(_, count)| *count)
        .map(|(size, _)| size as f64 / 2.0)
        .filter(|size| *size > 0.0)
        .unwrap_or(11.0)
}

fn rgb(color: Option<PdfCanvasColor>) -> Rgb {
    color.map_or(0, |color| {
        let channel = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u32;
        (channel(color.red) << 16) | (channel(color.green) << 8) | channel(color.blue)
    })
}

fn bounds(value: crate::codec::pdf::canvas::PdfCanvasBounds) -> Bounds {
    Bounds {
        left: value.left,
        top: value.top,
        width: value.width.max(0.0),
        height: value.height.max(0.0),
    }
}

/// Read every page of an open PDF.
pub fn read(document: &Document) -> Result<Vec<Page>> {
    let canvas_pages = document.pdf_canvas_pages()?;
    let mut pages = Vec::with_capacity(canvas_pages.len());
    for canvas_page in canvas_pages {
        let index = canvas_page.index;
        let mut page = Page {
            index,
            width: canvas_page.width,
            height: canvas_page.height,
            ..Default::default()
        };

        for block in document.pdf_text_blocks(index)? {
            if block.text.trim().is_empty() {
                continue;
            }
            let units: Vec<u16> = block.text.encode_utf16().collect();
            let runs = block
                .spans
                .iter()
                .filter_map(|span| {
                    let start = (span.start as usize).min(units.len());
                    let end = (span.end as usize).clamp(start, units.len());
                    let text = String::from_utf16_lossy(&units[start..end]);
                    (!text.is_empty()).then(|| Run {
                        text,
                        family: span.font_family.clone(),
                        size: span.font_size,
                        bold: span.font_weight >= 600,
                        italic: span.italic,
                        serif: span.serif,
                        monospace: span.monospace,
                        underline: span.underline,
                        strike: span.strikethrough,
                        color: rgb(span.color),
                        rise: span.rise,
                    })
                })
                .collect::<Vec<_>>();
            let runs = if runs.is_empty() {
                vec![Run {
                    text: block.text.clone(),
                    family: block.font_family.clone(),
                    size: block.font_size,
                    bold: block.bold,
                    italic: block.italic,
                    serif: block.serif,
                    monospace: block.monospace,
                    underline: false,
                    strike: false,
                    color: rgb(block.color),
                    rise: 0.0,
                }]
            } else {
                runs
            };
            let lines = block
                .lines
                .iter()
                .map(|line| Line {
                    bounds: bounds(line.bounds),
                    baseline: line.baseline,
                    text: line.text.clone(),
                    pieces: line
                        .element_ids
                        .iter()
                        .filter_map(|id| {
                            let element = canvas_page.elements.iter().find(|element| element.id == *id)?;
                            let text = element.text.clone()?;
                            Some((bounds(element.bounds), text))
                        })
                        .collect(),
                })
                .collect();
            page.blocks.push(TextBlock {
                bounds: bounds(block.bounds),
                text: block.text.clone(),
                runs,
                lines,
                align: match block.alignment {
                    PdfTextAlignment::Left => Align::Left,
                    PdfTextAlignment::Center => Align::Center,
                    PdfTextAlignment::Right => Align::Right,
                    PdfTextAlignment::Justify => Align::Justify,
                },
                line_height: block.line_height,
                first_line_indent: block.first_line_indent,
                font_size: block.font_size,
                list_marker: block.list_marker,
                marker: None,
                marker_left: None,
            });
        }
        attach_markers(&mut page.blocks);

        let page_area = (page.width * page.height).max(1.0);
        let has_words = !page.blocks.is_empty();
        let scanned = canvas_page.needs_ocr || canvas_page.ocr_complete;
        for element in &canvas_page.elements {
            if element.layer_hidden || element.invisible {
                continue;
            }
            match element.kind {
                PdfCanvasElementKind::Image => {
                    let area = element.bounds.width * element.bounds.height;
                    let is_scan = area / page_area >= SCAN_COVERAGE && (scanned || has_words);
                    // A scan whose words are on the page as text converts as
                    // those words; the picture of them would only repeat them.
                    if is_scan && has_words {
                        continue;
                    }
                    match document.pdf_canvas_image_preview(element.id) {
                        Ok((format, bytes, width_pixels, height_pixels)) => {
                            if is_scan {
                                page.unrecognised_scan = true;
                            }
                            page.pictures.push(Picture {
                                bounds: bounds(element.bounds),
                                bytes,
                                format,
                                width_pixels,
                                height_pixels,
                            });
                        }
                        Err(_) => page.unreadable_pictures += 1,
                    }
                }
                PdfCanvasElementKind::VectorPath => {
                    let Some(paint) = element.path_paint else {
                        continue;
                    };
                    if element.path_points.len() < 2 {
                        continue;
                    }
                    let fill = paint.fill.map(|color| rgb(Some(color)));
                    let stroke = paint.stroke.map(|color| rgb(Some(color)));
                    // White paper painted under everything is the page itself.
                    let area = element.bounds.width * element.bounds.height;
                    if stroke.is_none() && fill == Some(0xFFFFFF) && area / page_area >= SCAN_COVERAGE {
                        continue;
                    }
                    page.shapes.push(Shape {
                        bounds: bounds(element.bounds),
                        points: element.path_points.iter().map(|point| (point.x, point.y)).collect(),
                        fill,
                        stroke,
                        line_width: paint.line_width,
                    });
                }
                _ => {}
            }
        }
        pages.push(page);
    }
    Ok(pages)
}

/// Fold each bullet or list number the file drew as a block of its own into
/// the item beside it, so a list reads as list items rather than as a column
/// of bullets next to a column of text.
fn attach_markers(blocks: &mut Vec<TextBlock>) {
    let mut index = 0;
    while index < blocks.len() {
        if !blocks[index].list_marker {
            index += 1;
            continue;
        }
        let marker = blocks[index].clone();
        let reach = marker.font_size.max(6.0) * 4.0;
        let item = blocks
            .iter()
            .enumerate()
            .filter(|(other, block)| {
                *other != index
                    && !block.list_marker
                    && block.marker.is_none()
                    && block.bounds.left >= marker.bounds.right() - 1.0
                    && block.bounds.left - marker.bounds.right() <= reach
                    && block
                        .lines
                        .first()
                        .map_or(block.bounds, |line| line.bounds)
                        .overlaps_vertically(&marker.bounds)
            })
            .min_by(|(_, a), (_, b)| {
                (a.bounds.left - marker.bounds.right())
                    .partial_cmp(&(b.bounds.left - marker.bounds.right()))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|(found, _)| found);
        match item {
            Some(found) => {
                blocks[found].marker = Some(marker.text.trim().to_string());
                blocks[found].marker_left = Some(marker.bounds.left);
                blocks.remove(index);
            }
            None => index += 1,
        }
    }
}
