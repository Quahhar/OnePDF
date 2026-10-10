//! Pages composed from nothing, written as a new PDF.
//!
//! Everything else in this codec edits a document that already exists. This
//! is the other direction: a Word document, a spreadsheet or a slide deck has
//! been laid out by the render core: cosmic-text shaped every line, chose
//! every glyph and every fallback face, and what is left is to put those
//! glyphs, the boxes and rules around them, and the pictures between them on
//! PDF pages.
//!
//! The render core's display list already says *which glyph of which face*
//! goes *where*, so nothing here shapes or measures text. The faces a list
//! names are read back out of the [`FontStack`] that laid it out, and embedded
//! as subsets; glyph numbers therefore mean the same thing on the page as they
//! did in layout, for any script.
//!
//! Coordinates are the display list's: points, from the page's top-left
//! corner, y growing downwards. The one flip into PDF's bottom-up space
//! happens where content is written, nowhere else.

use std::collections::HashMap;
use std::io::Write;
use std::sync::Arc;

use flate2::write::ZlibEncoder;
use flate2::Compression;

use super::edit::canvas_image_objects;
use super::embed::{EmbeddedFont, FontSubset, ShapedGlyph};
use super::image::{decode_canvas_image, CanvasImage};
use super::object::{Dictionary, Object, ObjectId, Stream};
use super::writer::PdfWriter;
use crate::core::error::{CoreError, Result};
use crate::render::display_list::{DisplayList, LayoutLine, TextStrike, TextUnderline};
use crate::render::FontStack;

/// How far a synthesised bold's outline reaches, as a share of the text size.
/// A stroke this wide round each glyph reads as the family's bold would.
const FAUX_BOLD_STROKE: f64 = 0.03;
/// The slant given to text that asked for italics its face does not have:
/// about twelve degrees, which is what italic faces lean at.
const FAUX_ITALIC_SKEW: f64 = 0.21;

/// A colour as the render core carries it: `0xRRGGBBAA`.
pub type Rgba = u32;

/// A rectangle in page points, from the top-left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Area {
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Area {
            x,
            y,
            width,
            height,
        }
    }
}

#[derive(Debug, Clone)]
enum Item {
    Fill {
        points: Vec<(f64, f64)>,
        color: Rgba,
    },
    Stroke {
        points: Vec<(f64, f64)>,
        closed: bool,
        width: f64,
        color: Rgba,
    },
    Picture {
        index: usize,
        area: Area,
        /// Only this part of the page shows the picture: what a cropped
        /// picture looks like, drawn whole and cut to its frame.
        clip: Option<Area>,
    },
    Glyphs(GlyphItem),
}

#[derive(Debug, Clone)]
struct GlyphItem {
    face: String,
    size: f64,
    color: Rgba,
    faux_bold: bool,
    faux_italic: bool,
    horizontal_scale: f64,
    glyphs: Vec<PlacedGlyph>,
}

#[derive(Debug, Clone)]
struct PlacedGlyph {
    id: u16,
    x: f64,
    /// The baseline the glyph stands on, from the page's top.
    y: f64,
    text: String,
}

/// One page being composed.
#[derive(Debug, Clone)]
pub struct ComposedPage {
    pub width: f64,
    pub height: f64,
    items: Vec<Item>,
    /// Clickable areas and the addresses they open: a document's hyperlinks.
    links: Vec<(Area, String)>,
}

impl ComposedPage {
    pub fn new(width: f64, height: f64) -> Self {
        ComposedPage {
            width,
            height,
            items: Vec::new(),
            links: Vec::new(),
        }
    }

    /// An area that opens `uri` when clicked. Two areas on one line that open
    /// the same address and touch become one, so a link set in two faces is
    /// still one link.
    pub fn link(&mut self, area: Area, uri: &str) {
        if area.width <= 0.0 || area.height <= 0.0 || uri.is_empty() {
            return;
        }
        if let Some((last, last_uri)) = self.links.last_mut() {
            let same_line = (last.y - area.y).abs() < 0.5 && (last.height - area.height).abs() < 0.5;
            if last_uri == uri && same_line && area.x <= last.x + last.width + 1.0 && area.x + area.width >= last.x - 1.0 {
                let left = last.x.min(area.x);
                let right = (last.x + last.width).max(area.x + area.width);
                *last = Area::new(left, last.y, right - left, last.height);
                return;
            }
        }
        self.links.push((area, uri.to_string()));
    }

    /// Whether anything has been put on the page.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// A filled rectangle: a cell's shading, a slide's background.
    pub fn fill(&mut self, area: Area, color: Rgba) {
        if area.width <= 0.0 || area.height <= 0.0 || alpha(color) == 0 {
            return;
        }
        self.fill_polygon(
            vec![
                (area.x, area.y),
                (area.x + area.width, area.y),
                (area.x + area.width, area.y + area.height),
                (area.x, area.y + area.height),
            ],
            color,
        );
    }

    /// A filled closed shape through `points`.
    pub fn fill_polygon(&mut self, points: Vec<(f64, f64)>, color: Rgba) {
        if points.len() < 3 || alpha(color) == 0 {
            return;
        }
        self.items.push(Item::Fill { points, color });
    }

    /// A straight line: a table rule, an underline, a connector.
    pub fn line(&mut self, from: (f64, f64), to: (f64, f64), width: f64, color: Rgba) {
        self.stroke(vec![from, to], false, width, color);
    }

    /// An outline through `points`, closed back to the first when `closed`.
    pub fn stroke(&mut self, points: Vec<(f64, f64)>, closed: bool, width: f64, color: Rgba) {
        if points.len() < 2 || width <= 0.0 || alpha(color) == 0 {
            return;
        }
        self.items.push(Item::Stroke {
            points,
            closed,
            width,
            color,
        });
    }

    /// A picture stretched over `area`. `index` is from [`Composition::picture`].
    pub fn picture(&mut self, index: usize, area: Area) {
        if area.width <= 0.0 || area.height <= 0.0 {
            return;
        }
        self.items.push(Item::Picture {
            index,
            area,
            clip: None,
        });
    }

    /// A picture drawn over `area` but seen only through `clip`.
    pub fn picture_clipped(&mut self, index: usize, area: Area, clip: Area) {
        if area.width <= 0.0 || area.height <= 0.0 || clip.width <= 0.0 || clip.height <= 0.0 {
            return;
        }
        self.items.push(Item::Picture {
            index,
            area,
            clip: Some(clip),
        });
    }

    /// Put laid-out lines on the page.
    ///
    /// `lines` are drawn with their own tops and baselines moved by
    /// (`dx`, `dy`); `text` is the UTF-16 text the list was laid out from, so
    /// every glyph can say which characters it draws and the page can be
    /// searched and copied from.
    pub fn text(
        &mut self,
        list: &DisplayList,
        lines: &[LayoutLine],
        text: &[u16],
        dx: f64,
        dy: f64,
    ) {
        for line in lines {
            for run in &line.runs {
                let Some(font) = list.fonts.get(run.font as usize) else {
                    continue;
                };
                let color = run.color.unwrap_or(0x0000_00FF);
                let size = run.font_size as f64;
                let baseline = dy + line.baseline as f64;

                if let Some(background) = run.background {
                    if let (Some(first), Some(last)) = (
                        run.glyphs.iter().map(|g| g.x).reduce(f32::min),
                        run.glyphs.iter().map(|g| g.x + g.advance).reduce(f32::max),
                    ) {
                        self.fill(
                            Area::new(
                                dx + first as f64,
                                dy + line.top as f64,
                                (last - first) as f64,
                                line.height as f64,
                            ),
                            background,
                        );
                    }
                }

                let mut seen_cluster = u32::MAX;
                let glyphs: Vec<PlacedGlyph> = run
                    .glyphs
                    .iter()
                    .enumerate()
                    .map(|(index, glyph)| {
                        // The first glyph of a cluster carries its characters;
                        // the marks and pieces after it carry nothing, so a
                        // copied word does not repeat its letters. Generated
                        // content (a list's number) brings its own.
                        let text = if let Some(texts) = &run.glyph_text {
                            texts.get(index).cloned().unwrap_or_default()
                        } else if glyph.cluster_start != seen_cluster {
                            seen_cluster = glyph.cluster_start;
                            let start = (glyph.cluster_start as usize).min(text.len());
                            let end = (glyph.cluster_end as usize).clamp(start, text.len());
                            String::from_utf16_lossy(&text[start..end])
                        } else {
                            String::new()
                        };
                        PlacedGlyph {
                            id: glyph.glyph_id,
                            x: dx + glyph.x as f64,
                            y: baseline + glyph.y as f64,
                            text,
                        }
                    })
                    .collect();
                if glyphs.is_empty() {
                    continue;
                }

                let left = glyphs.iter().map(|g| g.x).fold(f64::INFINITY, f64::min);
                let right = run
                    .glyphs
                    .iter()
                    .map(|g| dx + (g.x + g.advance) as f64)
                    .fold(f64::NEG_INFINITY, f64::max);
                if let Some(uri) = &run.link {
                    self.link(Area::new(left, dy + line.top as f64, right - left, line.height as f64), uri);
                }

                self.items.push(Item::Glyphs(GlyphItem {
                    face: font.post_script_name.clone(),
                    size,
                    color,
                    faux_bold: run.weight >= 600 && font.weight < 600,
                    faux_italic: run.italic && !font.italic,
                    horizontal_scale: run.horizontal_scale.max(0.01) as f64,
                    glyphs,
                }));

                let thickness = (size * 0.06).max(0.4);
                let underline_color = run.underline_color.unwrap_or(color);
                match run.underline {
                    TextUnderline::None => {}
                    TextUnderline::Double | TextUnderline::WavyDouble => {
                        let y = baseline + size * 0.11;
                        self.line((left, y), (right, y), thickness * 0.7, underline_color);
                        let y = y + thickness * 1.6;
                        self.line((left, y), (right, y), thickness * 0.7, underline_color);
                    }
                    TextUnderline::Thick
                    | TextUnderline::DottedHeavy
                    | TextUnderline::DashedHeavy
                    | TextUnderline::DashLongHeavy
                    | TextUnderline::DashDotHeavy
                    | TextUnderline::DashDotDotHeavy
                    | TextUnderline::WavyHeavy => {
                        let y = baseline + size * 0.12;
                        self.line((left, y), (right, y), thickness * 1.8, underline_color);
                    }
                    _ => {
                        let y = baseline + size * 0.12;
                        self.line((left, y), (right, y), thickness, underline_color);
                    }
                }
                match run.strike {
                    TextStrike::None => {}
                    TextStrike::Single => {
                        let y = baseline - size * 0.28;
                        self.line((left, y), (right, y), thickness, color);
                    }
                    TextStrike::Double => {
                        let y = baseline - size * 0.22;
                        self.line((left, y), (right, y), thickness * 0.7, color);
                        let y = baseline - size * 0.34;
                        self.line((left, y), (right, y), thickness * 0.7, color);
                    }
                }
            }
        }
    }
}

/// A document being composed: its pages, and the pictures they share.
pub struct Composition {
    pub pages: Vec<ComposedPage>,
    pictures: Vec<CanvasImage>,
    picture_index: HashMap<[u8; 32], usize>,
    title: Option<String>,
}

impl Default for Composition {
    fn default() -> Self {
        Self::new()
    }
}

impl Composition {
    pub fn new() -> Self {
        Composition {
            pages: Vec::new(),
            pictures: Vec::new(),
            picture_index: HashMap::new(),
            title: None,
        }
    }

    pub fn set_title(&mut self, title: impl Into<String>) {
        let title = title.into();
        if !title.trim().is_empty() {
            self.title = Some(title);
        }
    }

    /// Decode a JPEG or PNG once for however many pages show it, and say how
    /// to refer to it. A picture the engine cannot embed faithfully is refused
    /// here, with the engine's own reason.
    pub fn picture(&mut self, bytes: &[u8]) -> Result<usize> {
        let key = crate::core::hash::sha256_bytes(bytes);
        if let Some(&index) = self.picture_index.get(&key) {
            return Ok(index);
        }
        let image = decode_canvas_image(bytes)?;
        self.pictures.push(image);
        let index = self.pictures.len() - 1;
        self.picture_index.insert(key, index);
        Ok(index)
    }

    /// The size a picture is to be shown at, turned the way it was taken.
    pub fn picture_size(&self, index: usize) -> Option<(u32, u32)> {
        self.pictures
            .get(index)
            .map(|image| image.orientation.upright_size(image.width, image.height))
    }

    /// Write every page as a PDF. `fonts` must be the stack the text on these
    /// pages was laid out with: the faces are read back out of it.
    pub fn finish(self, fonts: &FontStack) -> Result<Vec<u8>> {
        let mut pages = self.pages;
        if pages.is_empty() {
            pages.push(ComposedPage::new(612.0, 792.0));
        }

        // Content first: encoding the glyphs is what decides each subset.
        let mut faces: Vec<(String, FontSubset)> = Vec::new();
        let mut face_of: HashMap<String, usize> = HashMap::new();
        let mut contents: Vec<(Vec<u8>, Vec<usize>, Vec<usize>)> = Vec::new();
        for page in &pages {
            let mut used_faces = Vec::new();
            let mut used_pictures = Vec::new();
            let mut out = Vec::new();
            for item in &page.items {
                match item {
                    Item::Fill { points, color } => {
                        write_color(&mut out, *color, false);
                        write_path(&mut out, points, page.height, true);
                        out.extend_from_slice(b"f\n");
                    }
                    Item::Stroke {
                        points,
                        closed,
                        width,
                        color,
                    } => {
                        write_color(&mut out, *color, true);
                        out.extend_from_slice(format!("{} w\n", number(*width)).as_bytes());
                        write_path(&mut out, points, page.height, *closed);
                        out.extend_from_slice(b"S\n");
                    }
                    Item::Picture { index, area, clip } => {
                        let Some(image) = self.pictures.get(*index) else {
                            continue;
                        };
                        if !used_pictures.contains(index) {
                            used_pictures.push(*index);
                        }
                        let [a, b, c, d, e, f] = image.orientation.matrix();
                        let bottom = page.height - area.y - area.height;
                        out.extend_from_slice(b"q\n");
                        if let Some(clip) = clip {
                            out.extend_from_slice(
                                format!(
                                    "{} {} {} {} re W n\n",
                                    number(clip.x),
                                    number(page.height - clip.y - clip.height),
                                    number(clip.width),
                                    number(clip.height)
                                )
                                .as_bytes(),
                            );
                        }
                        out.extend_from_slice(
                            format!(
                                "{} 0 0 {} {} {} cm\n{} {} {} {} {} {} cm\n/Im{} Do\nQ\n",
                                number(area.width),
                                number(area.height),
                                number(area.x),
                                number(bottom),
                                number(a),
                                number(b),
                                number(c),
                                number(d),
                                number(e),
                                number(f),
                                index
                            )
                            .as_bytes(),
                        );
                    }
                    Item::Glyphs(item) => {
                        let slot = match face_of.get(&item.face) {
                            Some(&slot) => slot,
                            None => {
                                let (program, index) =
                                    fonts.face_program(&item.face).ok_or_else(|| {
                                        CoreError::Encode(format!(
                                            "the face {} laid this text out but cannot be read back to embed it",
                                            item.face
                                        ))
                                    })?;
                                let font = EmbeddedFont::parse_face(program, index)?;
                                faces.push((item.face.clone(), FontSubset::new(Arc::new(font))));
                                face_of.insert(item.face.clone(), faces.len() - 1);
                                faces.len() - 1
                            }
                        };
                        if !used_faces.contains(&slot) {
                            used_faces.push(slot);
                        }
                        write_glyphs(&mut out, item, slot, &mut faces[slot].1, page.height);
                    }
                }
            }
            contents.push((out, used_faces, used_pictures));
        }

        // Then the objects, numbered in the order they are written.
        let catalog = 1u32;
        let page_tree = 2u32;
        let info = 3u32;
        let mut next = 4u32;
        let mut objects: Vec<(ObjectId, Object)> = Vec::new();

        let mut face_ids = Vec::with_capacity(faces.len());
        for (_, subset) in &faces {
            let (id, written) = subset.to_pdf_objects(&mut next)?;
            face_ids.push(id);
            objects.extend(written);
        }
        let mut picture_ids: HashMap<usize, ObjectId> = HashMap::new();
        for (index, image) in self.pictures.iter().enumerate() {
            if contents.iter().any(|(_, _, used)| used.contains(&index)) {
                let id = canvas_image_objects(image, &mut next, &mut objects)?;
                picture_ids.insert(index, id);
            }
        }

        let mut kids = Vec::new();
        for (page, (content, used_faces, used_pictures)) in pages.iter().zip(contents) {
            let content_id = (next, 0);
            next += 1;
            let page_id = (next, 0);
            next += 1;
            kids.push(Object::Reference(page_id));

            let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
            encoder
                .write_all(&content)
                .map_err(|error| CoreError::Encode(format!("cannot compress a page: {error}")))?;
            let compressed = encoder
                .finish()
                .map_err(|error| CoreError::Encode(format!("cannot compress a page: {error}")))?;
            let mut stream_dict = Dictionary::new();
            stream_dict.set("Length", Object::Integer(compressed.len() as i64));
            stream_dict.set("Filter", Object::Name("FlateDecode".to_string()));
            objects.push((
                content_id,
                Object::Stream(Stream {
                    dict: stream_dict,
                    raw: compressed,
                }),
            ));

            let mut font_dict = Dictionary::new();
            for slot in used_faces {
                font_dict.set(&format!("F{slot}"), Object::Reference(face_ids[slot]));
            }
            let mut xobjects = Dictionary::new();
            for index in used_pictures {
                if let Some(id) = picture_ids.get(&index) {
                    xobjects.set(&format!("Im{index}"), Object::Reference(*id));
                }
            }
            let mut resources = Dictionary::new();
            resources.set("Font", Object::Dictionary(font_dict));
            resources.set("XObject", Object::Dictionary(xobjects));

            let mut page_dict = Dictionary::new();
            page_dict.set("Type", Object::Name("Page".to_string()));
            page_dict.set("Parent", Object::Reference((page_tree, 0)));
            page_dict.set(
                "MediaBox",
                Object::Array(vec![
                    Object::Integer(0),
                    Object::Integer(0),
                    Object::Real(page.width),
                    Object::Real(page.height),
                ]),
            );
            page_dict.set("Resources", Object::Dictionary(resources));
            page_dict.set("Contents", Object::Reference(content_id));
            if !page.links.is_empty() {
                let mut annotations = Vec::with_capacity(page.links.len());
                for (area, uri) in &page.links {
                    let id = (next, 0);
                    next += 1;
                    objects.push((id, link_annotation(area, uri, page.height, page_id)));
                    annotations.push(Object::Reference(id));
                }
                page_dict.set("Annots", Object::Array(annotations));
            }
            objects.push((page_id, Object::Dictionary(page_dict)));
        }

        let mut writer = PdfWriter::new(next as usize - 1);
        writer.write_header();
        writer.object(
            catalog,
            &format!("<< /Type /Catalog /Pages {page_tree} 0 R >>"),
        );
        let mut tree = Dictionary::new();
        tree.set("Type", Object::Name("Pages".to_string()));
        tree.set("Count", Object::Integer(kids.len() as i64));
        tree.set("Kids", Object::Array(kids));
        writer.raw_object(page_tree, &Object::Dictionary(tree));
        let mut info_dict = Dictionary::new();
        info_dict.set("Producer", text_object("OnePDF"));
        info_dict.set("Creator", text_object("OnePDF"));
        if let Some(title) = &self.title {
            info_dict.set("Title", text_object(title));
        }
        writer.raw_object(info, &Object::Dictionary(info_dict));
        objects.sort_by_key(|(id, _)| id.0);
        for (id, object) in &objects {
            writer.raw_object(id.0, object);
        }
        Ok(writer.finish(catalog, info))
    }
}

/// A link annotation over `area` that opens `uri` (ISO 32000-1 §12.5.6.5,
/// §12.6.4.7), drawn with no border: the text already looks like a link.
fn link_annotation(area: &Area, uri: &str, page_height: f64, page: ObjectId) -> Object {
    let mut action = Dictionary::new();
    action.set("S", Object::Name("URI".to_string()));
    action.set("URI", Object::String(ascii_uri(uri).into_bytes(), super::object::StringFormat::Literal));
    let mut annotation = Dictionary::new();
    annotation.set("Type", Object::Name("Annot".to_string()));
    annotation.set("Subtype", Object::Name("Link".to_string()));
    annotation.set(
        "Rect",
        Object::Array(vec![
            Object::Real(area.x),
            Object::Real(page_height - area.y - area.height),
            Object::Real(area.x + area.width),
            Object::Real(page_height - area.y),
        ]),
    );
    annotation.set("Border", Object::Array(vec![Object::Integer(0), Object::Integer(0), Object::Integer(0)]));
    annotation.set("P", Object::Reference(page));
    annotation.set("A", Object::Dictionary(action));
    Object::Dictionary(annotation)
}

/// A URI as a PDF holds one: seven-bit ASCII (§12.6.4.7), so anything else,
/// a name in Yoruba or Chinese, is percent-encoded as UTF-8, the way a browser
/// sends it.
fn ascii_uri(uri: &str) -> String {
    let mut out = String::with_capacity(uri.len());
    for byte in uri.trim().bytes() {
        if byte.is_ascii_graphic() {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// A text string for the document information dictionary, in UTF-16 with a
/// byte-order mark so any title survives.
fn text_object(text: &str) -> Object {
    let mut bytes = vec![0xFE, 0xFF];
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_be_bytes());
    }
    Object::String(bytes, super::object::StringFormat::Hex)
}

fn alpha(color: Rgba) -> u8 {
    (color & 0xFF) as u8
}

fn write_color(out: &mut Vec<u8>, color: Rgba, stroke: bool) {
    let channel = |shift: u32| number(((color >> shift) & 0xFF) as f64 / 255.0);
    out.extend_from_slice(
        format!(
            "{} {} {} {}\n",
            channel(24),
            channel(16),
            channel(8),
            if stroke { "RG" } else { "rg" }
        )
        .as_bytes(),
    );
}

fn write_path(out: &mut Vec<u8>, points: &[(f64, f64)], height: f64, closed: bool) {
    for (index, (x, y)) in points.iter().enumerate() {
        out.extend_from_slice(
            format!(
                "{} {} {}\n",
                number(*x),
                number(height - y),
                if index == 0 { "m" } else { "l" }
            )
            .as_bytes(),
        );
    }
    if closed {
        out.extend_from_slice(b"h\n");
    }
}

/// Draw one run of glyphs.
///
/// Glyphs are grouped into stretches the pen reaches by itself, each glyph
/// starting where the one before it ends, and each stretch gets one text
/// matrix. Latin text is one stretch per run; a mark a shaper raised, or a
/// justified gap, starts a new one. Positions are therefore exactly the
/// layout's, without a matrix per glyph.
fn write_glyphs(
    out: &mut Vec<u8>,
    item: &GlyphItem,
    slot: usize,
    subset: &mut FontSubset,
    height: f64,
) {
    let font = subset.font().clone();
    let scale = item.horizontal_scale;
    let skew = if item.faux_italic { FAUX_ITALIC_SKEW } else { 0.0 };

    out.extend_from_slice(b"q\n");
    write_color(out, item.color, false);
    if item.faux_bold {
        write_color(out, item.color, true);
        out.extend_from_slice(
            format!("{} w 2 Tr\n", number(item.size * FAUX_BOLD_STROKE)).as_bytes(),
        );
    }
    out.extend_from_slice(format!("BT\n/F{slot} {} Tf\n", number(item.size)).as_bytes());
    if item.faux_bold {
        out.extend_from_slice(b"2 Tr\n");
    }

    let mut index = 0;
    while index < item.glyphs.len() {
        let start = &item.glyphs[index];
        let mut stretch = vec![ShapedGlyph {
            glyph_id: start.id,
            text: start.text.clone(),
        }];
        let mut pen = start.x + font.advance(start.id) * item.size / 1000.0 * scale;
        let mut end = index + 1;
        while end < item.glyphs.len() {
            let glyph = &item.glyphs[end];
            if (glyph.x - pen).abs() > 0.01 || (glyph.y - start.y).abs() > 0.01 {
                break;
            }
            stretch.push(ShapedGlyph {
                glyph_id: glyph.id,
                text: glyph.text.clone(),
            });
            pen += font.advance(glyph.id) * item.size / 1000.0 * scale;
            end += 1;
        }
        let operand = subset.encode(&stretch);
        out.extend_from_slice(
            format!(
                "{} 0 {} 1 {} {} Tm\n",
                number(scale),
                number(skew),
                number(start.x),
                number(height - start.y)
            )
            .as_bytes(),
        );
        out.extend_from_slice(&operand);
        out.extend_from_slice(b" Tj\n");
        index = end;
    }
    out.extend_from_slice(b"ET\nQ\n");
}

fn number(value: f64) -> String {
    if !value.is_finite() {
        return "0".to_string();
    }
    let text = format!("{value:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text.is_empty() || text == "-" || text == "-0" {
        "0".to_string()
    } else {
        text.to_string()
    }
}
