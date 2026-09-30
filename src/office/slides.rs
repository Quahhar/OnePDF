//! PowerPoint to PDF, and PDF to PowerPoint.
//!
//! No pure-Rust library reads or writes PresentationML well enough to build
//! on, so this module does its XML itself: `roxmltree` to read, plain strings
//! to write, `zip` for the package.
//!
//! **In**: every visible slide becomes a page of the slide's size. A slide's
//! shapes inherit from its layout and the layout's master, where a
//! placeholder sits, how its text is set, the bullets, the background, and
//! colours and fonts come from the theme, so the reading follows that chain.
//! Text is set by the render core, like everything else.
//!
//! **Out**: every PDF page becomes a slide. Its paragraphs become text boxes
//! where they were, in their fonts, sizes and colours; its pictures stay
//! pictures; its rectangles and rules become shapes. All of it is editable.

use std::collections::HashMap;

use roxmltree::{Document as Xml, Node};

use super::flow::lay_paragraph;
use super::package::{escape, Package, PackageWriter, Relationship};
use super::reading::{Align, Page};
use super::typeset::{class_from_name, Typeset};
use crate::codec::pdf::compose::{Area, ComposedPage, Composition, Rgba};
use crate::codec::pdf::fontset::{FaceClass, FontSet};
use crate::core::convert::Converted;
use crate::core::error::{CoreError, Result};
use crate::render::{
    LineSpacing, Paragraph, ParagraphMarker, ParagraphStyle, StyledSpan, TextAlign, TextStrike,
    TextStyle, TextUnderline, WrapMode, TextCase,
};

const EMU_PER_POINT: f64 = 12_700.0;
/// PowerPoint's default when nothing in the chain gives a size.
const DEFAULT_SIZE: f32 = 18.0;
/// "Single" line spacing in PowerPoint, as a multiple of the size.
const SINGLE_SPACING: f32 = 1.2;

fn points(emu: f64) -> f64 {
    emu / EMU_PER_POINT
}

// ---------------------------------------------------------------------------
// Small tree helpers. Namespaces differ between transitional and strict files;
// local names do not, so everything is matched by local name.
// ---------------------------------------------------------------------------

fn kids<'a, 'i>(node: Node<'a, 'i>, name: &'a str) -> impl Iterator<Item = Node<'a, 'i>> + 'a {
    node.children()
        .filter(move |child| child.is_element() && child.tag_name().name() == name)
}

fn kid<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    node.children()
        .find(|child| child.is_element() && child.tag_name().name() == name)
}

fn path<'a, 'i>(node: Node<'a, 'i>, names: &[&str]) -> Option<Node<'a, 'i>> {
    names.iter().try_fold(node, |node, name| kid(node, name))
}

fn attr<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.attributes()
        .find(|attribute| attribute.name() == name)
        .map(|attribute| attribute.value())
}

fn attr_f64(node: Node, name: &str) -> Option<f64> {
    attr(node, name).and_then(|value| value.parse().ok())
}

fn flag(node: Node, name: &str) -> Option<bool> {
    attr(node, name).map(|value| matches!(value, "1" | "true"))
}

// ---------------------------------------------------------------------------
// Colour
// ---------------------------------------------------------------------------

/// `0xRRGGBB`.
type Rgb = u32;

fn rgba(color: Rgb) -> Rgba {
    (color << 8) | 0xFF
}

#[derive(Default, Clone)]
struct Theme {
    colors: HashMap<String, Rgb>,
    /// The heading and body faces, and what kind each is.
    major: Option<(String, Option<FaceClass>)>,
    minor: Option<(String, Option<FaceClass>)>,
}

fn read_theme(xml: &str) -> Theme {
    let mut theme = Theme::default();
    let Ok(document) = Xml::parse(xml) else {
        return theme;
    };
    let root = document.root_element();
    if let Some(scheme) = path(root, &["themeElements", "clrScheme"]) {
        for slot in scheme.children().filter(Node::is_element) {
            let value = kid(slot, "srgbClr")
                .and_then(|color| attr(color, "val"))
                .or_else(|| kid(slot, "sysClr").and_then(|color| attr(color, "lastClr")))
                .and_then(|hex| u32::from_str_radix(hex, 16).ok());
            if let Some(value) = value {
                theme.colors.insert(slot.tag_name().name().to_string(), value);
            }
        }
    }
    if let Some(fonts) = path(root, &["themeElements", "fontScheme"]) {
        let read = |name: &str| {
            let latin = path(fonts, &[name, "latin"])?;
            let face = attr(latin, "typeface")?.to_string();
            let class = attr(latin, "panose").and_then(super::panose_class);
            Some((face, class))
        };
        theme.major = read("majorFont");
        theme.minor = read("minorFont");
    }
    theme
}

/// How a master maps the abstract colours text asks for (`tx1`, `bg1`) onto
/// the theme's (`dk1`, `lt1`).
fn read_color_map(node: Option<Node>) -> HashMap<String, String> {
    let mut map: HashMap<String, String> = [
        ("bg1", "lt1"),
        ("tx1", "dk1"),
        ("bg2", "lt2"),
        ("tx2", "dk2"),
    ]
    .into_iter()
    .map(|(a, b)| (a.to_string(), b.to_string()))
    .collect();
    if let Some(node) = node {
        for attribute in node.attributes() {
            map.insert(attribute.name().to_string(), attribute.value().to_string());
        }
    }
    map
}

struct Palette<'a> {
    theme: &'a Theme,
    map: &'a HashMap<String, String>,
}

impl Palette<'_> {
    fn scheme(&self, name: &str, placeholder: Option<Rgb>) -> Option<Rgb> {
        if name == "phClr" {
            return placeholder.or_else(|| self.scheme("tx1", None));
        }
        let slot = self.map.get(name).map(String::as_str).unwrap_or(name);
        self.theme.colors.get(slot).copied()
    }

    /// The colour a fill, a line or a run names, with its tints and shades.
    fn color(&self, holder: Node, placeholder: Option<Rgb>) -> Option<Rgb> {
        for node in holder.children().filter(Node::is_element) {
            let base = match node.tag_name().name() {
                "srgbClr" => attr(node, "val").and_then(|hex| u32::from_str_radix(hex, 16).ok()),
                "schemeClr" => attr(node, "val").and_then(|name| self.scheme(name, placeholder)),
                "sysClr" => attr(node, "lastClr").and_then(|hex| u32::from_str_radix(hex, 16).ok()),
                "prstClr" => attr(node, "val").and_then(preset_color),
                "scrgbClr" => {
                    let channel = |name| ((attr_f64(node, name).unwrap_or(0.0) / 100_000.0).clamp(0.0, 1.0) * 255.0).round() as u32;
                    Some((channel("r") << 16) | (channel("g") << 8) | channel("b"))
                }
                _ => continue,
            };
            return base.map(|color| modify(color, node));
        }
        None
    }
}

/// The handful of preset colour names DrawingML defines and files actually
/// use; anything else reads as the text colour.
fn preset_color(name: &str) -> Option<Rgb> {
    Some(match name {
        "black" => 0x000000,
        "white" => 0xFFFFFF,
        "red" => 0xFF0000,
        "green" => 0x008000,
        "blue" => 0x0000FF,
        "yellow" => 0xFFFF00,
        "gray" | "grey" => 0x808080,
        _ => return None,
    })
}

/// Apply a colour's `lumMod`, `lumOff`, `tint` and `shade`.
fn modify(color: Rgb, node: Node) -> Rgb {
    let mut rgb = [
        ((color >> 16) & 0xFF) as f64 / 255.0,
        ((color >> 8) & 0xFF) as f64 / 255.0,
        (color & 0xFF) as f64 / 255.0,
    ];
    for modifier in node.children().filter(Node::is_element) {
        let value = attr_f64(modifier, "val").unwrap_or(100_000.0) / 100_000.0;
        match modifier.tag_name().name() {
            "tint" => rgb = rgb.map(|c| c * value + (1.0 - value)),
            "shade" => rgb = rgb.map(|c| c * value),
            "lumMod" | "lumOff" => {
                let (h, s, l) = to_hsl(rgb);
                let l = if modifier.tag_name().name() == "lumMod" { l * value } else { l + value };
                rgb = from_hsl(h, s, l.clamp(0.0, 1.0));
            }
            _ => {}
        }
    }
    let channel = |c: f64| (c.clamp(0.0, 1.0) * 255.0).round() as u32;
    (channel(rgb[0]) << 16) | (channel(rgb[1]) << 8) | channel(rgb[2])
}

fn to_hsl([r, g, b]: [f64; 3]) -> (f64, f64, f64) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if (max - min).abs() < f64::EPSILON {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } / 6.0;
    (h, s, l)
}

fn from_hsl(h: f64, s: f64, l: f64) -> [f64; 3] {
    if s == 0.0 {
        return [l, l, l];
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let hue = |mut t: f64| {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    [hue(h + 1.0 / 3.0), hue(h), hue(h - 1.0 / 3.0)]
}

// ---------------------------------------------------------------------------
// Text properties and their inheritance
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
struct RunProps {
    size: Option<f32>,
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
    strike: Option<bool>,
    caps: Option<bool>,
    /// Percent of the size the baseline is raised; negative lowers it.
    baseline: Option<f32>,
    color: Option<Rgb>,
    font: Option<String>,
}

impl RunProps {
    fn over(&self, base: &RunProps) -> RunProps {
        RunProps {
            size: self.size.or(base.size),
            bold: self.bold.or(base.bold),
            italic: self.italic.or(base.italic),
            underline: self.underline.or(base.underline),
            strike: self.strike.or(base.strike),
            caps: self.caps.or(base.caps),
            baseline: self.baseline.or(base.baseline),
            color: self.color.or(base.color),
            font: self.font.clone().or_else(|| base.font.clone()),
        }
    }
}

#[derive(Debug, Clone)]
enum Bullet {
    None,
    Char(String),
    Number { scheme: String, start: i32 },
}

#[derive(Debug, Clone, Copy)]
enum Spacing {
    Points(f32),
    Percent(f32),
}

#[derive(Debug, Clone, Default)]
struct ParaProps {
    align: Option<TextAlign>,
    margin_left: Option<f32>,
    indent: Option<f32>,
    bullet: Option<Bullet>,
    bullet_color: Option<Rgb>,
    bullet_size: Option<f32>,
    before: Option<Spacing>,
    after: Option<Spacing>,
    line: Option<Spacing>,
    run: RunProps,
}

impl ParaProps {
    fn over(&self, base: &ParaProps) -> ParaProps {
        ParaProps {
            align: self.align.or(base.align),
            margin_left: self.margin_left.or(base.margin_left),
            indent: self.indent.or(base.indent),
            bullet: self.bullet.clone().or_else(|| base.bullet.clone()),
            bullet_color: self.bullet_color.or(base.bullet_color),
            bullet_size: self.bullet_size.or(base.bullet_size),
            before: self.before.or(base.before),
            after: self.after.or(base.after),
            line: self.line.or(base.line),
            run: self.run.over(&base.run),
        }
    }
}

/// Nine levels of paragraph properties: a list style.
#[derive(Debug, Clone, Default)]
struct Levels([ParaProps; 9]);

impl Levels {
    fn over(&self, base: &Levels) -> Levels {
        let mut out = Levels::default();
        for level in 0..9 {
            out.0[level] = self.0[level].over(&base.0[level]);
        }
        out
    }
}

fn read_run_props(node: Node, palette: &Palette) -> RunProps {
    RunProps {
        size: attr_f64(node, "sz").map(|size| (size / 100.0) as f32),
        bold: flag(node, "b"),
        italic: flag(node, "i"),
        underline: attr(node, "u").map(|value| value != "none"),
        strike: attr(node, "strike").map(|value| value != "noStrike"),
        caps: attr(node, "cap").map(|value| value == "all"),
        baseline: attr_f64(node, "baseline").map(|value| (value / 1000.0) as f32),
        color: kid(node, "solidFill").and_then(|fill| palette.color(fill, None)),
        font: kid(node, "latin").and_then(|latin| attr(latin, "typeface")).map(str::to_string),
    }
}

fn read_spacing(node: Option<Node>) -> Option<Spacing> {
    let node = node?;
    if let Some(points) = kid(node, "spcPts").and_then(|value| attr_f64(value, "val")) {
        return Some(Spacing::Points((points / 100.0) as f32));
    }
    kid(node, "spcPct")
        .and_then(|value| attr_f64(value, "val"))
        .map(|percent| Spacing::Percent((percent / 1000.0) as f32))
}

fn read_para_props(node: Node, palette: &Palette) -> ParaProps {
    let bullet = if kid(node, "buNone").is_some() {
        Some(Bullet::None)
    } else if let Some(character) = kid(node, "buChar") {
        attr(character, "char").map(|value| Bullet::Char(value.to_string()))
    } else {
        kid(node, "buAutoNum").map(|number| Bullet::Number {
            scheme: attr(number, "type").unwrap_or("arabicPeriod").to_string(),
            start: attr(number, "startAt").and_then(|value| value.parse().ok()).unwrap_or(1),
        })
    };
    ParaProps {
        align: attr(node, "algn").map(|value| match value {
            "ctr" => TextAlign::Center,
            "r" => TextAlign::End,
            "just" | "dist" | "justLow" | "thaiDist" => TextAlign::Justified,
            _ => TextAlign::Start,
        }),
        margin_left: attr_f64(node, "marL").map(|value| points(value) as f32),
        indent: attr_f64(node, "indent").map(|value| points(value) as f32),
        bullet,
        bullet_color: kid(node, "buClr").and_then(|color| palette.color(color, None)),
        bullet_size: kid(node, "buSzPct").and_then(|size| attr_f64(size, "val")).map(|value| (value / 100_000.0) as f32),
        before: read_spacing(kid(node, "spcBef")),
        after: read_spacing(kid(node, "spcAft")),
        line: read_spacing(kid(node, "lnSpc")),
        run: kid(node, "defRPr").map(|run| read_run_props(run, palette)).unwrap_or_default(),
    }
}

fn read_levels(node: Option<Node>, palette: &Palette) -> Levels {
    let mut levels = Levels::default();
    if let Some(node) = node {
        for (level, props) in levels.0.iter_mut().enumerate() {
            if let Some(lvl) = kid(node, &format!("lvl{}pPr", level + 1)) {
                *props = read_para_props(lvl, palette);
            }
        }
    }
    levels
}

// ---------------------------------------------------------------------------
// Shapes
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Default)]
struct Frame {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    rotation: f64,
}

fn read_frame(node: Option<Node>) -> Option<Frame> {
    let node = node?;
    let offset = kid(node, "off")?;
    let extent = kid(node, "ext")?;
    Some(Frame {
        x: points(attr_f64(offset, "x").unwrap_or(0.0)),
        y: points(attr_f64(offset, "y").unwrap_or(0.0)),
        width: points(attr_f64(extent, "cx").unwrap_or(0.0)),
        height: points(attr_f64(extent, "cy").unwrap_or(0.0)),
        rotation: attr_f64(node, "rot").unwrap_or(0.0) / 60_000.0,
    })
}

/// A group's mapping from its children's space to its own.
#[derive(Debug, Clone, Copy)]
struct Transform {
    scale_x: f64,
    scale_y: f64,
    dx: f64,
    dy: f64,
}

impl Transform {
    const IDENTITY: Transform = Transform {
        scale_x: 1.0,
        scale_y: 1.0,
        dx: 0.0,
        dy: 0.0,
    };

    fn apply(&self, frame: Frame) -> Frame {
        Frame {
            x: frame.x * self.scale_x + self.dx,
            y: frame.y * self.scale_y + self.dy,
            width: frame.width * self.scale_x,
            height: frame.height * self.scale_y,
            rotation: frame.rotation,
        }
    }

    fn then(&self, inner: Transform) -> Transform {
        Transform {
            scale_x: self.scale_x * inner.scale_x,
            scale_y: self.scale_y * inner.scale_y,
            dx: self.dx + inner.dx * self.scale_x,
            dy: self.dy + inner.dy * self.scale_y,
        }
    }
}

/// A placeholder's identity: its type (`title`, `body`…) and index.
#[derive(Debug, Clone, PartialEq)]
struct Placeholder {
    kind: String,
    index: Option<u32>,
}

fn placeholder_of(shape: Node) -> Option<Placeholder> {
    let properties = shape
        .children()
        .find(|child| child.is_element() && child.tag_name().name().starts_with("nv"))?;
    let ph = path(properties, &["nvPr", "ph"])?;
    Some(Placeholder {
        kind: attr(ph, "type").unwrap_or("body").to_string(),
        index: attr(ph, "idx").and_then(|value| value.parse().ok()),
    })
}

/// A master or layout: its placeholders by identity, the shapes it draws
/// itself, and its background.
struct Template<'x, 'i> {
    placeholders: Vec<(Placeholder, Node<'x, 'i>)>,
    tree: Option<Node<'x, 'i>>,
    background: Option<Node<'x, 'i>>,
    show_master_shapes: bool,
}

fn read_template<'x, 'i>(root: Node<'x, 'i>) -> Template<'x, 'i> {
    let tree = path(root, &["cSld", "spTree"]);
    let placeholders = tree
        .map(|tree| {
            tree.children()
                .filter(|child| child.is_element())
                .filter_map(|shape| placeholder_of(shape).map(|placeholder| (placeholder, shape)))
                .collect()
        })
        .unwrap_or_default();
    Template {
        placeholders,
        tree,
        background: path(root, &["cSld", "bg"]),
        show_master_shapes: flag(root, "showMasterSp").unwrap_or(true),
    }
}

impl<'x, 'i> Template<'x, 'i> {
    /// The placeholder a slide's placeholder takes after: the same index,
    /// otherwise the same type (a `body` with no type matching any `body`).
    fn matching(&self, wanted: &Placeholder) -> Option<Node<'x, 'i>> {
        let same_kind = |kind: &str| {
            kind == wanted.kind
                || (matches!(kind, "body" | "obj") && matches!(wanted.kind.as_str(), "body" | "obj"))
                || (matches!(kind, "title" | "ctrTitle") && matches!(wanted.kind.as_str(), "title" | "ctrTitle"))
        };
        wanted
            .index
            .and_then(|index| {
                self.placeholders
                    .iter()
                    .find(|(placeholder, _)| placeholder.index == Some(index))
            })
            .or_else(|| self.placeholders.iter().find(|(placeholder, _)| same_kind(&placeholder.kind)))
            .map(|(_, node)| *node)
    }
}

/// Everything a slide's drawing depends on.
struct Scene<'a, 'x, 'i> {
    palette: Palette<'a>,
    theme: &'a Theme,
    layout: &'a Template<'x, 'i>,
    master: &'a Template<'x, 'i>,
    /// The master's title, body and other text styles, and the presentation's
    /// default.
    title_style: Levels,
    body_style: Levels,
    other_style: Levels,
    default_style: Levels,
}

struct Counters {
    rotated_text: u32,
    charts: u32,
    unsupported_pictures: u32,
    unknown_shapes: u32,
}

struct Painter<'p, 'q> {
    package: &'p mut Package<'q>,
    composition: &'p mut Composition,
    typeset: &'p mut Typeset,
    counters: Counters,
}

impl Painter<'_, '_> {
    fn picture(&mut self, relationships: &[Relationship], id: &str) -> Option<usize> {
        let target = relationships
            .iter()
            .find(|relationship| relationship.id == id && !relationship.external)?
            .target
            .clone();
        let bytes = self.package.read(&target).ok()??;
        match self.composition.picture(&bytes) {
            Ok(index) => Some(index),
            Err(_) => {
                self.counters.unsupported_pictures += 1;
                None
            }
        }
    }
}

/// The fill a shape's properties give: a colour, explicitly none, or
/// nothing said.
enum Fill {
    Unsaid,
    None,
    Color(Rgb),
    Picture(String),
}

fn read_fill(properties: Option<Node>, palette: &Palette) -> Fill {
    let Some(properties) = properties else {
        return Fill::Unsaid;
    };
    for node in properties.children().filter(Node::is_element) {
        match node.tag_name().name() {
            "noFill" => return Fill::None,
            "solidFill" => {
                return palette.color(node, None).map_or(Fill::Unsaid, Fill::Color);
            }
            "gradFill" => {
                // A gradient is drawn as its first stop: the closest one
                // colour comes to it.
                let stop = path(node, &["gsLst", "gs"]);
                return stop.and_then(|stop| palette.color(stop, None)).map_or(Fill::Unsaid, Fill::Color);
            }
            "blipFill" => {
                if let Some(id) = kid(node, "blip").and_then(|blip| attr(blip, "embed")) {
                    return Fill::Picture(id.to_string());
                }
            }
            _ => {}
        }
    }
    Fill::Unsaid
}

/// A line's colour and width, or `None` for no line.
fn read_line(properties: Option<Node>, style: Option<Node>, palette: &Palette) -> Option<(Rgb, f64)> {
    let line = properties.and_then(|properties| kid(properties, "ln"));
    if let Some(line) = line {
        if kid(line, "noFill").is_some() {
            return None;
        }
        let width = attr_f64(line, "w").map_or(0.75, points);
        if let Some(color) = kid(line, "solidFill").and_then(|fill| palette.color(fill, None)) {
            return Some((color, width));
        }
    }
    // The shape's style reference: the theme's line of that index, in the
    // colour the reference names.
    let reference = style.and_then(|style| kid(style, "lnRef"))?;
    let index = attr_f64(reference, "idx").unwrap_or(0.0);
    if index <= 0.0 {
        return None;
    }
    let color = palette.color(reference, None)?;
    let width = line.and_then(|line| attr_f64(line, "w")).map_or(0.75 * index, points);
    Some((color, width))
}

/// The outline of a preset shape inside its frame, or `None` for a preset
/// this does not know.
fn preset_outline(preset: &str, frame: &Frame, adjust: Option<f64>) -> Option<(Vec<(f64, f64)>, bool)> {
    let (x, y, w, h) = (frame.x, frame.y, frame.width, frame.height);
    Some(match preset {
        "rect" | "flowChartProcess" | "snip1Rect" => (vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)], true),
        "line" | "straightConnector1" | "bentConnector2" | "bentConnector3" => (vec![(x, y), (x + w, y + h)], false),
        "ellipse" | "flowChartConnector" => {
            let steps = 64;
            ((0..steps)
                .map(|step| {
                    let angle = step as f64 / steps as f64 * std::f64::consts::TAU;
                    (x + w / 2.0 * (1.0 + angle.cos()), y + h / 2.0 * (1.0 + angle.sin()))
                })
                .collect(), true)
        }
        "roundRect" | "flowChartAlternateProcess" => {
            let radius = w.min(h) * adjust.unwrap_or(16_667.0) / 100_000.0;
            let mut points = Vec::new();
            let corners = [
                (x + w - radius, y + radius, -90.0),
                (x + w - radius, y + h - radius, 0.0),
                (x + radius, y + h - radius, 90.0),
                (x + radius, y + radius, 180.0),
            ];
            for (cx, cy, start) in corners {
                for step in 0..=8 {
                    let angle = (start + step as f64 * 90.0 / 8.0_f64).to_radians();
                    points.push((cx + radius * angle.cos(), cy + radius * angle.sin()));
                }
            }
            (points, true)
        }
        "triangle" | "flowChartExtract" => (vec![(x + w / 2.0, y), (x + w, y + h), (x, y + h)], true),
        "rtTriangle" => (vec![(x, y), (x + w, y + h), (x, y + h)], true),
        "diamond" | "flowChartDecision" => (vec![(x + w / 2.0, y), (x + w, y + h / 2.0), (x + w / 2.0, y + h), (x, y + h / 2.0)], true),
        "parallelogram" => {
            let offset = w * 0.25;
            (vec![(x + offset, y), (x + w, y), (x + w - offset, y + h), (x, y + h)], true)
        }
        "homePlate" => {
            let tip = w.min(h * 0.5);
            (vec![(x, y), (x + w - tip, y), (x + w, y + h / 2.0), (x + w - tip, y + h), (x, y + h)], true)
        }
        "chevron" => {
            let tip = w.min(h * 0.5);
            (vec![(x, y), (x + w - tip, y), (x + w, y + h / 2.0), (x + w - tip, y + h), (x, y + h), (x + tip, y + h / 2.0)], true)
        }
        "rightArrow" => {
            let head = w.min(h);
            let shaft = h * 0.25;
            (vec![(x, y + shaft), (x + w - head / 2.0, y + shaft), (x + w - head / 2.0, y), (x + w, y + h / 2.0), (x + w - head / 2.0, y + h), (x + w - head / 2.0, y + h - shaft), (x, y + h - shaft)], true)
        }
        _ => return None,
    })
}

/// The subpaths of a custom geometry, curves flattened, in page points.
fn custom_outline(geometry: Node, frame: &Frame) -> Vec<(Vec<(f64, f64)>, bool)> {
    let mut out = Vec::new();
    let Some(list) = kid(geometry, "pathLst") else {
        return out;
    };
    for shape_path in kids(list, "path") {
        let width = attr_f64(shape_path, "w").filter(|w| *w > 0.0).unwrap_or(frame.width * EMU_PER_POINT);
        let height = attr_f64(shape_path, "h").filter(|h| *h > 0.0).unwrap_or(frame.height * EMU_PER_POINT);
        let place = |point: Node| {
            let x = attr_f64(point, "x").unwrap_or(0.0);
            let y = attr_f64(point, "y").unwrap_or(0.0);
            (frame.x + x / width * frame.width, frame.y + y / height * frame.height)
        };
        let mut current: Vec<(f64, f64)> = Vec::new();
        for step in shape_path.children().filter(Node::is_element) {
            let pts: Vec<(f64, f64)> = kids(step, "pt").map(place).collect();
            match step.tag_name().name() {
                "moveTo" => {
                    if current.len() > 1 {
                        out.push((std::mem::take(&mut current), false));
                    }
                    current = pts;
                }
                "lnTo" => current.extend(pts),
                "cubicBezTo" | "quadBezTo" => {
                    let Some(&start) = current.last() else {
                        continue;
                    };
                    for segment in 1..=12 {
                        let t = segment as f64 / 12.0;
                        let point = if pts.len() == 3 {
                            let u = 1.0 - t;
                            (
                                u * u * u * start.0 + 3.0 * u * u * t * pts[0].0 + 3.0 * u * t * t * pts[1].0 + t * t * t * pts[2].0,
                                u * u * u * start.1 + 3.0 * u * u * t * pts[0].1 + 3.0 * u * t * t * pts[1].1 + t * t * t * pts[2].1,
                            )
                        } else if pts.len() == 2 {
                            let u = 1.0 - t;
                            (
                                u * u * start.0 + 2.0 * u * t * pts[0].0 + t * t * pts[1].0,
                                u * u * start.1 + 2.0 * u * t * pts[0].1 + t * t * pts[1].1,
                            )
                        } else {
                            continue;
                        };
                        current.push(point);
                    }
                }
                "close" => {
                    if current.len() > 1 {
                        out.push((std::mem::take(&mut current), true));
                    }
                }
                _ => {}
            }
        }
        if current.len() > 1 {
            out.push((current, false));
        }
    }
    out
}

fn rotate(points: &mut [(f64, f64)], frame: &Frame) {
    if frame.rotation.abs() < 0.01 {
        return;
    }
    let (cx, cy) = (frame.x + frame.width / 2.0, frame.y + frame.height / 2.0);
    let (sin, cos) = frame.rotation.to_radians().sin_cos();
    for point in points.iter_mut() {
        let (dx, dy) = (point.0 - cx, point.1 - cy);
        *point = (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos);
    }
}

/// Numbering in the style PowerPoint's `buAutoNum` names.
fn number_marker(scheme: &str, number: i32) -> String {
    let alpha = |upper: bool| {
        let mut n = number.max(1) as u32;
        let mut out = String::new();
        while n > 0 {
            n -= 1;
            let letter = (b'a' + (n % 26) as u8) as char;
            out.insert(0, if upper { letter.to_ascii_uppercase() } else { letter });
            n /= 26;
        }
        out
    };
    let roman = |upper: bool| {
        let mut n = number.max(1);
        let mut out = String::new();
        for (value, digits) in [(1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"), (50, "l"), (40, "xl"), (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i")] {
            while n >= value {
                out.push_str(digits);
                n -= value;
            }
        }
        if upper {
            out.to_uppercase()
        } else {
            out
        }
    };
    let body = if scheme.starts_with("alphaLc") {
        alpha(false)
    } else if scheme.starts_with("alphaUc") {
        alpha(true)
    } else if scheme.starts_with("romanLc") {
        roman(false)
    } else if scheme.starts_with("romanUc") {
        roman(true)
    } else {
        number.to_string()
    };
    if scheme.ends_with("ParenBoth") {
        format!("({body})")
    } else if scheme.ends_with("ParenR") {
        format!("{body})")
    } else if scheme.ends_with("Plain") {
        body
    } else {
        format!("{body}.")
    }
}

impl<'a, 'x, 'i> Scene<'a, 'x, 'i> {
    fn style_for(&self, placeholder: Option<&Placeholder>) -> &Levels {
        match placeholder.map(|placeholder| placeholder.kind.as_str()) {
            Some("title" | "ctrTitle") => &self.title_style,
            Some("body" | "obj" | "subTitle") => &self.body_style,
            Some(_) => &self.other_style,
            None => &self.default_style,
        }
    }

    /// A font name as the theme resolves it (`+mn-lt` is the body face), and
    /// the class it is.
    fn font(&self, name: Option<&str>) -> (Option<String>, FaceClass) {
        let (face, class) = match name {
            Some(value) if value.starts_with("+mj") => self.theme.major.clone().map_or((None, None), |(face, class)| (Some(face), class)),
            Some(value) if value.starts_with("+mn") => self.theme.minor.clone().map_or((None, None), |(face, class)| (Some(face), class)),
            Some(value) => (Some(value.to_string()), None),
            None => self.theme.minor.clone().map_or((None, None), |(face, class)| (Some(face), class)),
        };
        let class = class
            .or_else(|| face.as_deref().and_then(class_from_name))
            .unwrap_or_default();
        (face, class)
    }
}

/// Draw one shape tree's children onto a page.
#[allow(clippy::too_many_arguments)]
fn draw_tree(
    painter: &mut Painter,
    scene: &Scene,
    tree: Node,
    relationships: &[Relationship],
    transform: Transform,
    page: &mut ComposedPage,
    include_placeholders: bool,
) {
    for shape in tree.children().filter(Node::is_element) {
        let placeholder = placeholder_of(shape);
        if placeholder.is_some() && !include_placeholders {
            continue;
        }
        match shape.tag_name().name() {
            "sp" | "cxnSp" => draw_shape(painter, scene, shape, placeholder.as_ref(), relationships, transform, page),
            "pic" => draw_picture(painter, scene, shape, placeholder.as_ref(), relationships, transform, page),
            "grpSp" => {
                let group = path(shape, &["grpSpPr", "xfrm"]);
                let inner = group.and_then(|xfrm| {
                    let offset = read_frame(Some(xfrm))?;
                    let child_offset = kid(xfrm, "chOff")?;
                    let child_extent = kid(xfrm, "chExt")?;
                    let child_width = points(attr_f64(child_extent, "cx")?);
                    let child_height = points(attr_f64(child_extent, "cy")?);
                    let scale_x = if child_width > 0.0 { offset.width / child_width } else { 1.0 };
                    let scale_y = if child_height > 0.0 { offset.height / child_height } else { 1.0 };
                    Some(Transform {
                        scale_x,
                        scale_y,
                        dx: offset.x - points(attr_f64(child_offset, "x").unwrap_or(0.0)) * scale_x,
                        dy: offset.y - points(attr_f64(child_offset, "y").unwrap_or(0.0)) * scale_y,
                    })
                });
                draw_tree(
                    painter,
                    scene,
                    shape,
                    relationships,
                    transform.then(inner.unwrap_or(Transform::IDENTITY)),
                    page,
                    true,
                );
            }
            "graphicFrame" => draw_frame(painter, scene, shape, relationships, transform, page),
            "AlternateContent" => {
                if let Some(choice) = kid(shape, "Choice").or_else(|| kid(shape, "Fallback")) {
                    draw_tree(painter, scene, choice, relationships, transform, page, include_placeholders);
                }
            }
            _ => {}
        }
    }
}

/// A shape's frame: its own, or the placeholder it takes after.
fn frame_of(scene: &Scene, shape: Node, placeholder: Option<&Placeholder>, properties_name: &str) -> Option<Frame> {
    read_frame(path(shape, &[properties_name, "xfrm"])).or_else(|| {
        let placeholder = placeholder?;
        let inherited = scene
            .layout
            .matching(placeholder)
            .and_then(|node| read_frame(path(node, &[properties_name, "xfrm"])).or_else(|| read_frame(path(node, &["spPr", "xfrm"]))))
            .or_else(|| {
                scene
                    .master
                    .matching(placeholder)
                    .and_then(|node| read_frame(path(node, &["spPr", "xfrm"])))
            });
        inherited
    })
}

fn draw_shape(
    painter: &mut Painter,
    scene: &Scene,
    shape: Node,
    placeholder: Option<&Placeholder>,
    relationships: &[Relationship],
    transform: Transform,
    page: &mut ComposedPage,
) {
    let Some(frame) = frame_of(scene, shape, placeholder, "spPr") else {
        return;
    };
    let frame = transform.apply(frame);
    let properties = kid(shape, "spPr");
    let style = kid(shape, "style");

    // Fill and line, from the shape, else its style reference.
    let fill = match read_fill(properties, &scene.palette) {
        Fill::Unsaid => style
            .and_then(|style| kid(style, "fillRef"))
            .filter(|reference| attr_f64(*reference, "idx").unwrap_or(0.0) > 0.0)
            .and_then(|reference| scene.palette.color(reference, None))
            .map_or(Fill::None, Fill::Color),
        other => other,
    };
    let line = read_line(properties, style, &scene.palette);
    let geometry = properties.and_then(|properties| kid(properties, "prstGeom"));
    let preset = geometry.and_then(|geometry| attr(geometry, "prst"));
    let adjust = geometry
        .and_then(|geometry| path(geometry, &["avLst", "gd"]))
        .and_then(|guide| attr(guide, "fmla"))
        .and_then(|formula| formula.strip_prefix("val ").and_then(|value| value.trim().parse().ok()));
    let outlines: Vec<(Vec<(f64, f64)>, bool)> = match (preset, properties.and_then(|properties| kid(properties, "custGeom"))) {
        (Some(preset), _) => match preset_outline(preset, &frame, adjust) {
            Some(outline) => vec![outline],
            None => {
                if !matches!(fill, Fill::None) || line.is_some() {
                    painter.counters.unknown_shapes += 1;
                }
                Vec::new()
            }
        },
        (None, Some(custom)) => custom_outline(custom, &frame),
        _ if placeholder.is_some() => Vec::new(),
        _ => preset_outline("rect", &frame, None).into_iter().collect(),
    };
    for (mut points, closed) in outlines {
        rotate(&mut points, &frame);
        match &fill {
            Fill::Color(color) if closed => page.fill_polygon(points.clone(), rgba(*color)),
            Fill::Picture(id) if closed => {
                if let Some(index) = painter.picture(relationships, id) {
                    page.picture(index, Area::new(frame.x, frame.y, frame.width, frame.height));
                }
            }
            _ => {}
        }
        if let Some((color, width)) = line {
            page.stroke(points, closed, width, rgba(color));
        }
    }

    if let Some(body) = kid(shape, "txBody") {
        if frame.rotation.abs() > 0.5 && body.descendants().any(|node| node.tag_name().name() == "t") {
            painter.counters.rotated_text += 1;
        }
        let font_color = style
            .and_then(|style| kid(style, "fontRef"))
            .and_then(|reference| scene.palette.color(reference, None));
        draw_text(painter, scene, body, placeholder, &frame, font_color, page);
    }
}

fn draw_picture(
    painter: &mut Painter,
    scene: &Scene,
    shape: Node,
    placeholder: Option<&Placeholder>,
    relationships: &[Relationship],
    transform: Transform,
    page: &mut ComposedPage,
) {
    let Some(frame) = frame_of(scene, shape, placeholder, "spPr") else {
        return;
    };
    let frame = transform.apply(frame);
    let Some(fill) = kid(shape, "blipFill") else {
        return;
    };
    let Some(id) = kid(fill, "blip").and_then(|blip| attr(blip, "embed")) else {
        return;
    };
    let Some(index) = painter.picture(relationships, id) else {
        return;
    };
    let area = Area::new(frame.x, frame.y, frame.width, frame.height);
    // A crop says how far past the frame the whole picture reaches.
    match kid(fill, "srcRect") {
        Some(crop) => {
            let share = |name| attr_f64(crop, name).unwrap_or(0.0) / 100_000.0;
            let (left, top, right, bottom) = (share("l"), share("t"), share("r"), share("b"));
            let visible_w = (1.0 - left - right).max(0.01);
            let visible_h = (1.0 - top - bottom).max(0.01);
            let full_w = frame.width / visible_w;
            let full_h = frame.height / visible_h;
            page.picture_clipped(index, Area::new(frame.x - left * full_w, frame.y - top * full_h, full_w, full_h), area);
        }
        None => page.picture(index, area),
    }
}

/// A table on a slide, drawn cell by cell. Charts, diagrams and media in a
/// frame are counted and left out.
fn draw_frame(
    painter: &mut Painter,
    scene: &Scene,
    shape: Node,
    relationships: &[Relationship],
    transform: Transform,
    page: &mut ComposedPage,
) {
    let _ = relationships;
    let Some(frame) = read_frame(kid(shape, "xfrm")) else {
        return;
    };
    let frame = transform.apply(frame);
    let Some(table) = path(shape, &["graphic", "graphicData", "tbl"]) else {
        painter.counters.charts += 1;
        return;
    };
    let columns: Vec<f64> = path(table, &["tblGrid"])
        .map(|grid| kids(grid, "gridCol").map(|column| points(attr_f64(column, "w").unwrap_or(0.0))).collect())
        .unwrap_or_default();
    let properties = kid(table, "tblPr");
    let first_row = properties.and_then(|p| flag(p, "firstRow")).unwrap_or(false);
    let banded = properties.and_then(|p| flag(p, "bandRow")).unwrap_or(false);
    let accent = scene.palette.scheme("accent1", None).unwrap_or(0x4472C4);
    let mut y = frame.y;
    for (row_index, row) in kids(table, "tr").enumerate() {
        let height = points(attr_f64(row, "h").unwrap_or(0.0));
        let mut x = frame.x;
        let mut column = 0usize;
        let mut row_height = height;
        let mut cells = Vec::new();
        for cell in kids(row, "tc") {
            let span = attr(cell, "gridSpan").and_then(|value| value.parse().ok()).unwrap_or(1usize);
            let width: f64 = columns.iter().skip(column).take(span).sum();
            column += span;
            if flag(cell, "hMerge").unwrap_or(false) || flag(cell, "vMerge").unwrap_or(false) {
                x += width;
                continue;
            }
            cells.push((cell, x, width));
            x += width;
        }
        // Rows grow to their text; measure first.
        for (cell, _, width) in &cells {
            if let Some(body) = kid(*cell, "txBody") {
                let cell_frame = Frame { x: 0.0, y: 0.0, width: *width, height: 0.0, rotation: 0.0 };
                row_height = row_height.max(measure_text(painter, scene, body, &cell_frame) + 7.2);
            }
        }
        for (cell, cell_x, width) in cells {
            let area = Area::new(cell_x, y, width, row_height);
            let cell_properties = kid(cell, "tcPr");
            let header = first_row && row_index == 0;
            let default_fill = if header {
                Some(accent)
            } else if banded {
                Some(modify_tint(accent, if (row_index + usize::from(!first_row)) % 2 == 1 { 0.2 } else { 0.4 }))
            } else {
                None
            };
            match read_fill(cell_properties, &scene.palette) {
                Fill::Color(color) => page.fill(area, rgba(color)),
                Fill::None => {}
                _ => {
                    if let Some(color) = default_fill {
                        page.fill(area, rgba(color));
                    }
                }
            }
            page.stroke(
                vec![(area.x, area.y), (area.x + area.width, area.y), (area.x + area.width, area.y + area.height), (area.x, area.y + area.height)],
                true,
                0.75,
                if default_fill.is_some() { 0xFFFF_FFFF } else { 0x7F7F_7FFF },
            );
            if let Some(body) = kid(cell, "txBody") {
                let cell_frame = Frame {
                    x: cell_x,
                    y,
                    width,
                    height: row_height,
                    rotation: 0.0,
                };
                draw_text(painter, scene, body, None, &cell_frame, header.then_some(0xFFFFFF), page);
            }
        }
        y += row_height;
    }
}

/// A lighter version of a colour: `share` of it over white.
fn modify_tint(color: Rgb, share: f64) -> Rgb {
    let channel = |shift: u32| {
        let value = ((color >> shift) & 0xFF) as f64 / 255.0;
        ((value * share + (1.0 - share)) * 255.0).round() as u32
    };
    (channel(16) << 16) | (channel(8) << 8) | channel(0)
}

/// The paragraphs of a text body, styled through the whole chain.
fn text_paragraphs(
    scene: &Scene,
    body: Node,
    placeholder: Option<&Placeholder>,
    font_color: Option<Rgb>,
    typeset: &Typeset,
) -> Vec<Paragraph> {
    let palette = &scene.palette;
    let mut levels = scene.style_for(placeholder).clone();
    if let Some(placeholder) = placeholder {
        if let Some(node) = scene.master.matching(placeholder) {
            levels = read_levels(path(node, &["txBody", "lstStyle"]), palette).over(&levels);
        }
        if let Some(node) = scene.layout.matching(placeholder) {
            levels = read_levels(path(node, &["txBody", "lstStyle"]), palette).over(&levels);
        }
    }
    levels = read_levels(kid(body, "lstStyle"), palette).over(&levels);

    let fit = path(body, &["bodyPr", "normAutofit"]);
    let font_scale = fit.and_then(|fit| attr_f64(fit, "fontScale")).map_or(1.0, |value| value / 100_000.0) as f32;
    let spacing_cut = fit.and_then(|fit| attr_f64(fit, "lnSpcReduction")).map_or(0.0, |value| value / 100_000.0) as f32;

    let mut counters = [0i32; 9];
    let mut paragraphs = Vec::new();
    for paragraph in kids(body, "p") {
        let own = kid(paragraph, "pPr").map(|node| read_para_props(node, palette)).unwrap_or_default();
        let level = kid(paragraph, "pPr")
            .and_then(|node| attr(node, "lvl"))
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(0)
            .min(8);
        let props = own.over(&levels.0[level]);
        let mut base_run = props.run.clone();
        if base_run.color.is_none() {
            base_run.color = font_color.or_else(|| palette.scheme("tx1", None));
        }

        let style_of = |run: &RunProps| {
            let (face, class) = scene.font(run.font.as_deref());
            let mut size = run.size.unwrap_or(DEFAULT_SIZE) * font_scale;
            let mut shift = 0.0;
            if let Some(baseline) = run.baseline.filter(|baseline| baseline.abs() > 0.1) {
                shift = size * baseline / 100.0;
                size *= 0.7;
            }
            TextStyle {
                family: typeset.family(face.as_deref(), class),
                size,
                line_height: size * SINGLE_SPACING,
                weight: if run.bold.unwrap_or(false) { 700 } else { 400 },
                italic: run.italic.unwrap_or(false),
                color: Some(rgba(run.color.unwrap_or(0))),
                underline: if run.underline.unwrap_or(false) { TextUnderline::Single } else { TextUnderline::None },
                strike: if run.strike.unwrap_or(false) { TextStrike::Single } else { TextStrike::None },
                text_case: if run.caps.unwrap_or(false) { TextCase::AllCaps } else { TextCase::Normal },
                baseline_shift: shift,
                ..TextStyle::default()
            }
        };

        let mut spans = Vec::new();
        for piece in paragraph.children().filter(Node::is_element) {
            match piece.tag_name().name() {
                "r" | "fld" => {
                    let run = kid(piece, "rPr").map(|node| read_run_props(node, palette)).unwrap_or_default().over(&base_run);
                    let text: String = kids(piece, "t").filter_map(|t| t.text()).collect();
                    if !text.is_empty() {
                        spans.push(StyledSpan::new(text, style_of(&run)));
                    }
                }
                "br" => {
                    let run = kid(piece, "rPr").map(|node| read_run_props(node, palette)).unwrap_or_default().over(&base_run);
                    spans.push(StyledSpan::new("\n", style_of(&run)));
                }
                _ => {}
            }
        }
        let end = kid(paragraph, "endParaRPr").map(|node| read_run_props(node, palette)).unwrap_or_default().over(&base_run);
        let default_style = style_of(if spans.is_empty() { &end } else { &base_run });
        let has_text = spans.iter().any(|span| !span.text.trim().is_empty());
        if spans.is_empty() {
            spans.push(StyledSpan::new("", default_style.clone()));
        }

        // Numbering restarts whenever a shallower level interrupts it.
        for deeper in counters.iter_mut().skip(level + 1) {
            *deeper = 0;
        }
        let marker = match props.bullet.as_ref().filter(|_| has_text) {
            Some(Bullet::Char(character)) => Some(character.clone()),
            Some(Bullet::Number { scheme, start }) => {
                counters[level] = if counters[level] == 0 { *start } else { counters[level] + 1 };
                Some(number_marker(scheme, counters[level]))
            }
            _ => None,
        };
        let size = spans.first().map_or(default_style.size, |span| span.style.size);
        let line_height = size * SINGLE_SPACING;
        let spacing = |value: Option<Spacing>| match value {
            Some(Spacing::Points(points)) => points,
            Some(Spacing::Percent(percent)) => line_height * percent / 100.0,
            None => 0.0,
        };
        let margin = props.margin_left.unwrap_or(0.0);
        let indent = props.indent.unwrap_or(0.0);
        paragraphs.push(Paragraph {
            marker: marker.map(|text| {
                let mut style = default_style.clone();
                if let Some(color) = props.bullet_color {
                    style.color = Some(rgba(color));
                }
                if let Some(share) = props.bullet_size {
                    style.size *= share;
                }
                ParagraphMarker {
                    text,
                    style,
                    hanging_indent: (-indent).max(0.0),
                }
            }),
            spans,
            default_style,
            style: ParagraphStyle {
                align: props.align.unwrap_or(TextAlign::Start),
                left_indent: margin,
                right_indent: 0.0,
                first_line_indent: indent,
                space_before: spacing(props.before),
                space_after: spacing(props.after),
                line_spacing: match props.line {
                    Some(Spacing::Percent(percent)) => LineSpacing::Multiple((percent / 100.0 - spacing_cut).max(0.5)),
                    Some(Spacing::Points(points)) => LineSpacing::Exact(points),
                    None if spacing_cut > 0.0 => LineSpacing::Multiple(1.0 - spacing_cut),
                    None => LineSpacing::Single,
                },
                wrap: if path(body, &["bodyPr"]).and_then(|node| attr(node, "wrap")) == Some("none") {
                    WrapMode::None
                } else {
                    WrapMode::Word
                },
            },
        });
    }
    paragraphs
}

fn insets(body: Node) -> (f64, f64, f64, f64) {
    let properties = kid(body, "bodyPr");
    let read = |name, fallback: f64| properties.and_then(|p| attr_f64(p, name)).map_or(fallback, points);
    (read("lIns", 7.2), read("tIns", 3.6), read("rIns", 7.2), read("bIns", 3.6))
}

fn measure_text(painter: &mut Painter, scene: &Scene, body: Node, frame: &Frame) -> f64 {
    let (left, top, right, bottom) = insets(body);
    let width = (frame.width - left - right).max(4.0);
    let paragraphs = text_paragraphs(scene, body, None, None, painter.typeset);
    paragraphs
        .iter()
        .map(|paragraph| lay_paragraph(paragraph, width, &mut painter.typeset.fonts).list.content_height as f64)
        .sum::<f64>()
        + top
        + bottom
}

fn draw_text(
    painter: &mut Painter,
    scene: &Scene,
    body: Node,
    placeholder: Option<&Placeholder>,
    frame: &Frame,
    font_color: Option<Rgb>,
    page: &mut ComposedPage,
) {
    let paragraphs = text_paragraphs(scene, body, placeholder, font_color, painter.typeset);
    if paragraphs.iter().all(|paragraph| paragraph.spans.iter().all(|span| span.text.trim().is_empty())) {
        return;
    }
    let (left, top, right, bottom) = insets(body);
    let width = (frame.width - left - right).max(4.0);
    let laid: Vec<_> = paragraphs
        .iter()
        .map(|paragraph| lay_paragraph(paragraph, width, &mut painter.typeset.fonts))
        .collect();
    let height: f64 = laid.iter().map(|laid| laid.list.content_height as f64).sum();
    let room = frame.height - top - bottom;
    let anchor = path(body, &["bodyPr"]).and_then(|node| attr(node, "anchor")).unwrap_or(match placeholder.map(|p| p.kind.as_str()) {
        Some("title" | "ctrTitle") => "ctr",
        _ => "t",
    });
    let mut y = frame.y
        + top
        + match anchor {
            "ctr" => (room - height) / 2.0,
            "b" => room - height,
            _ => 0.0,
        };
    for laid in &laid {
        page.text(&laid.list, &laid.list.lines, &laid.text, frame.x + left, y);
        y += laid.list.content_height as f64;
    }
}

fn draw_background(painter: &mut Painter, scene: &Scene, nodes: &[Option<Node>], relationships: &[&[Relationship]], page: &mut ComposedPage) {
    for (node, relationships) in nodes.iter().zip(relationships) {
        let Some(background) = node else {
            continue;
        };
        let area = Area::new(0.0, 0.0, page.width, page.height);
        if let Some(properties) = kid(*background, "bgPr") {
            match read_fill(Some(properties), &scene.palette) {
                Fill::Color(color) => page.fill(area, rgba(color)),
                Fill::Picture(id) => {
                    if let Some(index) = painter.picture(relationships, &id) {
                        page.picture(index, area);
                    }
                }
                _ => {}
            }
            return;
        }
        if let Some(reference) = kid(*background, "bgRef") {
            if let Some(color) = scene.palette.color(reference, None) {
                page.fill(area, rgba(color));
            }
            return;
        }
    }
}

pub fn to_pdf(bytes: &[u8], fonts: FontSet) -> Result<Converted> {
    let mut package = Package::open(bytes)?;
    let main = package
        .main_part("officeDocument")?
        .unwrap_or_else(|| "ppt/presentation.xml".to_string());
    let presentation_xml = read_text(&mut package, &main)?
        .ok_or_else(|| CoreError::Decode("this PowerPoint file has no presentation part".to_string()))?;
    let presentation = Xml::parse(&presentation_xml)
        .map_err(|error| CoreError::Decode(format!("the presentation part is malformed: {error}")))?;
    let root = presentation.root_element();
    let size = kid(root, "sldSz");
    let slide_width = size.and_then(|size| attr_f64(size, "cx")).map_or(720.0, points);
    let slide_height = size.and_then(|size| attr_f64(size, "cy")).map_or(540.0, points);
    let presentation_rels = package.relationships(&main)?;
    let slide_paths: Vec<String> = kid(root, "sldIdLst")
        .map(|list| {
            kids(list, "sldId")
                // The relationship id is the `id` in the relationships namespace;
                // the bare `id` beside it is the slide number PowerPoint keeps.
                .filter_map(|slide| {
                    slide
                        .attributes()
                        .find(|attribute| attribute.name() == "id" && attribute.namespace().is_some())
                        .map(|attribute| attribute.value().to_string())
                })
                .filter_map(|id| presentation_rels.iter().find(|relationship| relationship.id == id).map(|relationship| relationship.target.clone()))
                .collect()
        })
        .unwrap_or_default();

    // Every part a slide depends on, read once and kept for the tree walks.
    struct SlideParts {
        slide: String,
        slide_rels: Vec<Relationship>,
        layout: String,
        layout_rels: Vec<Relationship>,
        master: String,
        master_rels: Vec<Relationship>,
        theme: String,
    }
    let mut parts = Vec::new();
    let mut texts: HashMap<String, String> = HashMap::new();
    for slide_path in &slide_paths {
        let Some(slide) = read_text(&mut package, slide_path)? else {
            continue;
        };
        let slide_rels = package.relationships(slide_path)?;
        let layout = slide_rels.iter().find(|r| r.kind == "slideLayout").map(|r| r.target.clone()).unwrap_or_default();
        let layout_rels = package.relationships(&layout)?;
        let master = layout_rels.iter().find(|r| r.kind == "slideMaster").map(|r| r.target.clone()).unwrap_or_default();
        let master_rels = package.relationships(&master)?;
        let theme = master_rels.iter().find(|r| r.kind == "theme").map(|r| r.target.clone()).unwrap_or_default();
        texts.insert(slide_path.clone(), slide);
        for name in [&layout, &master, &theme] {
            if !name.is_empty() && !texts.contains_key(name) {
                if let Some(text) = read_text(&mut package, name)? {
                    texts.insert(name.clone(), text);
                }
            }
        }
        parts.push(SlideParts {
            slide: slide_path.clone(),
            slide_rels,
            layout,
            layout_rels,
            master,
            master_rels,
            theme,
        });
    }
    let documents: HashMap<&String, Xml> = texts
        .iter()
        .filter_map(|(name, text)| Xml::parse(text).ok().map(|document| (name, document)))
        .collect();
    let themes: HashMap<&String, Theme> = parts
        .iter()
        .filter_map(|part| texts.get(&part.theme).map(|text| (&part.theme, read_theme(text))))
        .collect();

    // Faces: every run's, and every character.
    let mut wanted = vec![(FaceClass::SansSerif, false, false)];
    let mut all_text = String::new();
    for part in &parts {
        let theme = themes.get(&part.theme).cloned().unwrap_or_default();
        for (_, class) in [theme.major.clone(), theme.minor.clone()].into_iter().flatten() {
            wanted.push((class.unwrap_or_default(), false, false));
            wanted.push((class.unwrap_or_default(), true, false));
        }
        if let Some(document) = documents.get(&part.slide) {
            for node in document.descendants() {
                match node.tag_name().name() {
                    "t" => all_text.push_str(node.text().unwrap_or_default()),
                    "rPr" | "defRPr" => {
                        let bold = flag(node, "b").unwrap_or(false);
                        let italic = flag(node, "i").unwrap_or(false);
                        let class = kid(node, "latin")
                            .and_then(|latin| attr(latin, "typeface"))
                            .and_then(class_from_name)
                            .unwrap_or_else(|| theme.minor.as_ref().and_then(|(_, class)| *class).unwrap_or_default());
                        wanted.push((class, bold, italic));
                    }
                    "buChar" => all_text.push_str(attr(node, "char").unwrap_or_default()),
                    _ => {}
                }
            }
        }
    }
    let mut typeset = Typeset::new(fonts);
    typeset.prepare(&wanted, &all_text);
    if !typeset.has_faces() {
        return Err(CoreError::UnsupportedFormat(
            "no fonts are available to set this presentation's text in".to_string(),
        ));
    }
    let default_style = {
        let empty = HashMap::new();
        let theme = Theme::default();
        let palette = Palette { theme: &theme, map: &empty };
        read_levels(kid(root, "defaultTextStyle"), &palette)
    };

    let mut composition = Composition::new();
    let mut hidden = 0u32;
    let mut painter = Painter {
        package: &mut package,
        composition: &mut composition,
        typeset: &mut typeset,
        counters: Counters {
            rotated_text: 0,
            charts: 0,
            unsupported_pictures: 0,
            unknown_shapes: 0,
        },
    };
    let mut pages = Vec::new();
    for part in &parts {
        let (Some(slide), Some(layout), Some(master)) = (documents.get(&part.slide), documents.get(&part.layout), documents.get(&part.master)) else {
            continue;
        };
        let slide_root = slide.root_element();
        if flag(slide_root, "show") == Some(false) {
            hidden += 1;
            continue;
        }
        let theme = themes.get(&part.theme).cloned().unwrap_or_default();
        let master_root = master.root_element();
        let mut map = read_color_map(kid(master_root, "clrMap"));
        if let Some(over) = path(slide_root, &["clrMapOvr", "overrideClrMapping"]) {
            map = read_color_map(Some(over));
        }
        let palette = Palette { theme: &theme, map: &map };
        let styles = kid(master_root, "txStyles");
        let layout_template = read_template(layout.root_element());
        let master_template = read_template(master_root);
        let scene = Scene {
            title_style: read_levels(styles.and_then(|s| kid(s, "titleStyle")), &palette),
            body_style: read_levels(styles.and_then(|s| kid(s, "bodyStyle")), &palette),
            other_style: read_levels(styles.and_then(|s| kid(s, "otherStyle")), &palette),
            default_style: default_style.clone(),
            palette,
            theme: &theme,
            layout: &layout_template,
            master: &master_template,
        };

        let mut page = ComposedPage::new(slide_width, slide_height);
        let slide_template = read_template(slide_root);
        draw_background(
            &mut painter,
            &scene,
            &[slide_template.background, layout_template.background, master_template.background],
            &[&part.slide_rels, &part.layout_rels, &part.master_rels],
            &mut page,
        );
        if slide_template.show_master_shapes && layout_template.show_master_shapes {
            if let Some(tree) = master_template.tree {
                draw_tree(&mut painter, &scene, tree, &part.master_rels, Transform::IDENTITY, &mut page, false);
            }
        }
        if slide_template.show_master_shapes {
            if let Some(tree) = layout_template.tree {
                draw_tree(&mut painter, &scene, tree, &part.layout_rels, Transform::IDENTITY, &mut page, false);
            }
        }
        if let Some(tree) = slide_template.tree {
            draw_tree(&mut painter, &scene, tree, &part.slide_rels, Transform::IDENTITY, &mut page, true);
        }
        pages.push(page);
    }
    let counters = painter.counters;
    composition.pages = pages;
    if composition.pages.is_empty() {
        composition.pages.push(ComposedPage::new(slide_width, slide_height));
    }
    let pdf = composition.finish(&typeset.fonts)?;

    let mut notes = vec!["Speaker notes, animations and transitions are not part of a PDF.".to_string()];
    if hidden > 0 {
        notes.push(format!("{hidden} hidden slide{} left out, as PowerPoint does when it prints.", if hidden == 1 { " was" } else { "s were" }));
    }
    if counters.charts > 0 {
        notes.push(format!("{} chart{}, diagram{} or video{} left out.", counters.charts, plural(counters.charts), plural(counters.charts), if counters.charts == 1 { " was" } else { "s were" }));
    }
    if counters.unsupported_pictures > 0 {
        notes.push(format!("{} picture{} in a format other than JPEG or PNG {} left out.", counters.unsupported_pictures, plural(counters.unsupported_pictures), if counters.unsupported_pictures == 1 { "was" } else { "were" }));
    }
    if counters.unknown_shapes > 0 {
        notes.push(format!("{} shape{} of a kind this cannot draw {} left out; any text in {} is kept.", counters.unknown_shapes, plural(counters.unknown_shapes), if counters.unknown_shapes == 1 { "was" } else { "were" }, if counters.unknown_shapes == 1 { "it" } else { "them" }));
    }
    if counters.rotated_text > 0 {
        notes.push(format!("Text in {} turned shape{} is set level.", counters.rotated_text, plural(counters.rotated_text)));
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

fn read_text(package: &mut Package, name: &str) -> Result<Option<String>> {
    Ok(package.read(name)?.map(|bytes| String::from_utf8_lossy(&bytes).into_owned()))
}

// ---------------------------------------------------------------------------
// PDF to PowerPoint
// ---------------------------------------------------------------------------

/// PowerPoint accepts slides from one inch to fifty-six inches a side.
const MIN_SLIDE: f64 = 72.0;
const MAX_SLIDE: f64 = 56.0 * 72.0;

fn emu(value: f64) -> i64 {
    (value * EMU_PER_POINT).round() as i64
}

fn run_xml(run: &super::reading::Run, scale: f64) -> String {
    let mut out = format!(
        "<a:rPr lang=\"en-US\" sz=\"{}\"{}{}{}{} dirty=\"0\"><a:solidFill><a:srgbClr val=\"{:06X}\"/></a:solidFill>",
        ((run.size * scale * 100.0).round() as i64).clamp(100, 400_000),
        if run.bold { " b=\"1\"" } else { "" },
        if run.italic { " i=\"1\"" } else { "" },
        if run.underline { " u=\"sng\"" } else { "" },
        if run.strike { " strike=\"sngStrike\"" } else { "" },
        run.color
    );
    if let Some(family) = run.family.as_deref().filter(|family| !family.is_empty()) {
        let family = escape(family);
        out.push_str(&format!("<a:latin typeface=\"{family}\"/><a:ea typeface=\"{family}\"/><a:cs typeface=\"{family}\"/>"));
    }
    out.push_str("</a:rPr>");
    out
}

pub fn from_pdf(pages: &[Page]) -> Result<Converted> {
    let first = pages.first().map_or((720.0, 540.0), |page| (page.width, page.height));
    let slide_width = first.0.clamp(MIN_SLIDE, MAX_SLIDE);
    let slide_height = first.1.clamp(MIN_SLIDE, MAX_SLIDE);
    let mut writer = PackageWriter::new();
    let mut slide_entries = String::new();
    let mut presentation_rels = String::from(
        "<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster\" Target=\"slideMasters/slideMaster1.xml\"/>\
         <Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme\" Target=\"theme/theme1.xml\"/>\
         <Relationship Id=\"rId3\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/presProps\" Target=\"presProps.xml\"/>\
         <Relationship Id=\"rId4\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/viewProps\" Target=\"viewProps.xml\"/>\
         <Relationship Id=\"rId5\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/tableStyles\" Target=\"tableStyles.xml\"/>",
    );
    let mut overrides = String::new();
    let mut media = 0usize;
    let mut skipped_shapes = 0usize;
    let mut resized = 0usize;
    let mut scans = Vec::new();

    for (number, page) in pages.iter().enumerate() {
        let slide = number + 1;
        if page.unrecognised_scan {
            scans.push(slide.to_string());
        }
        // A page of another size is scaled to fit the deck's slide and
        // centred, since a deck has one slide size.
        let scale = (slide_width / page.width.max(1.0)).min(slide_height / page.height.max(1.0));
        if (scale - 1.0).abs() > 0.01 {
            resized += 1;
        }
        let dx = (slide_width - page.width * scale) / 2.0;
        let dy = (slide_height - page.height * scale) / 2.0;
        let place = |x: f64, y: f64| (dx + x * scale, dy + y * scale);

        let mut shapes = String::new();
        let mut rels = String::from(
            "<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout\" Target=\"../slideLayouts/slideLayout1.xml\"/>",
        );
        let mut id = 2usize;

        // Rectangles and rules first, so everything else sits on them.
        for shape in &page.shapes {
            let points = &shape.points;
            let xs: Vec<f64> = points.iter().map(|p| p.0).collect();
            let ys: Vec<f64> = points.iter().map(|p| p.1).collect();
            let axis_aligned = points.windows(2).all(|pair| (pair[0].0 - pair[1].0).abs() < 0.5 || (pair[0].1 - pair[1].1).abs() < 0.5);
            let (min_x, max_x) = (xs.iter().copied().fold(f64::INFINITY, f64::min), xs.iter().copied().fold(f64::NEG_INFINITY, f64::max));
            let (min_y, max_y) = (ys.iter().copied().fold(f64::INFINITY, f64::min), ys.iter().copied().fold(f64::NEG_INFINITY, f64::max));
            let rectangle = axis_aligned && (4..=5).contains(&points.len());
            let rule = points.len() == 2;
            if !rectangle && !rule {
                skipped_shapes += 1;
                continue;
            }
            let (x, y) = place(min_x, min_y);
            let (w, h) = ((max_x - min_x) * scale, (max_y - min_y) * scale);
            let fill = match shape.fill.filter(|_| rectangle) {
                Some(color) => format!("<a:solidFill><a:srgbClr val=\"{color:06X}\"/></a:solidFill>"),
                None => "<a:noFill/>".to_string(),
            };
            let line = match shape.stroke {
                Some(color) => format!(
                    "<a:ln w=\"{}\"><a:solidFill><a:srgbClr val=\"{color:06X}\"/></a:solidFill></a:ln>",
                    emu((shape.line_width * scale).max(0.25))
                ),
                None => "<a:ln><a:noFill/></a:ln>".to_string(),
            };
            let (flip, geometry) = if rule {
                let flip_v = (points[0].0 < points[1].0) != (points[0].1 < points[1].1) && w > 0.5 && h > 0.5;
                (if flip_v { " flipV=\"1\"" } else { "" }, "line")
            } else {
                ("", "rect")
            };
            shapes.push_str(&format!(
                "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"Shape {id}\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>\
                 <p:spPr><a:xfrm{flip}><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm><a:prstGeom prst=\"{geometry}\"><a:avLst/></a:prstGeom>{fill}{line}</p:spPr></p:sp>",
                emu(x), emu(y), emu(w), emu(h)
            ));
            id += 1;
        }

        for picture in &page.pictures {
            media += 1;
            let extension = if picture.format == "jpeg" { "jpeg" } else { "png" };
            let name = format!("image{media}.{extension}");
            writer.add(&format!("ppt/media/{name}"), &picture.bytes)?;
            let rel = format!("rId{}", id + 100);
            rels.push_str(&format!(
                "<Relationship Id=\"{rel}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"../media/{name}\"/>"
            ));
            let (x, y) = place(picture.bounds.left, picture.bounds.top);
            shapes.push_str(&format!(
                "<p:pic><p:nvPicPr><p:cNvPr id=\"{id}\" name=\"Picture {id}\"/><p:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></p:cNvPicPr><p:nvPr/></p:nvPicPr>\
                 <p:blipFill><a:blip r:embed=\"{rel}\"/><a:stretch><a:fillRect/></a:stretch></p:blipFill>\
                 <p:spPr><a:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:pic>",
                emu(x), emu(y), emu(picture.bounds.width * scale), emu(picture.bounds.height * scale)
            ));
            id += 1;
        }

        for block in &page.blocks {
            let left = block.marker_left.unwrap_or(block.bounds.left);
            let (x, y) = place(left, block.bounds.top);
            // A little more room than the page gave, so a face that sets a
            // touch wider than the original does not wrap a line early.
            let width = (block.bounds.right() - left) * scale * 1.06 + 2.0;
            let height = block.bounds.height * scale;
            let align = match block.align {
                Align::Left => "l",
                Align::Center => "ctr",
                Align::Right => "r",
                Align::Justify => "just",
            };
            let line = if block.lines.len() > 1 && block.line_height > 0.0 {
                format!("<a:lnSpc><a:spcPts val=\"{}\"/></a:lnSpc>", ((block.line_height * scale * 100.0).round() as i64).max(100))
            } else {
                String::new()
            };
            let (margin, indent) = match block.marker_left {
                Some(marker_left) => {
                    let hanging = (block.bounds.left - marker_left) * scale;
                    (hanging, -hanging)
                }
                None => (0.0, block.first_line_indent * scale),
            };
            let bullet = match &block.marker {
                Some(marker) => format!("<a:buFontTx/><a:buChar char=\"{}\"/>", escape(marker)),
                None => "<a:buNone/>".to_string(),
            };
            let mut paragraphs = String::new();
            // Explicit breaks become paragraphs; the rest wraps as it did.
            let mut current = String::new();
            let mut first_paragraph = true;
            let open = |first: bool| {
                format!(
                    "<a:p><a:pPr marL=\"{}\" indent=\"{}\" algn=\"{align}\">{line}{}</a:pPr>",
                    emu(margin),
                    emu(if first { indent } else { 0.0 }),
                    if first { bullet.clone() } else { "<a:buNone/>".to_string() }
                )
            };
            current.push_str(&open(true));
            for run in &block.runs {
                for (index, part) in run.text.split('\n').enumerate() {
                    if index > 0 {
                        current.push_str("</a:p>");
                        paragraphs.push_str(&current);
                        current = open(false);
                        first_paragraph = false;
                    }
                    if !part.is_empty() {
                        current.push_str(&format!("<a:r>{}<a:t>{}</a:t></a:r>", run_xml(run, scale), escape(part)));
                    }
                }
            }
            let _ = first_paragraph;
            current.push_str("</a:p>");
            paragraphs.push_str(&current);
            shapes.push_str(&format!(
                "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"Text {id}\"/><p:cNvSpPr txBox=\"1\"/><p:nvPr/></p:nvSpPr>\
                 <p:spPr><a:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/></p:spPr>\
                 <p:txBody><a:bodyPr wrap=\"square\" lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\" rtlCol=\"0\" anchor=\"t\"><a:noAutofit/></a:bodyPr><a:lstStyle/>{paragraphs}</p:txBody></p:sp>",
                emu(x), emu(y), emu(width), emu(height)
            ));
            id += 1;
        }

        let slide_xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
             <p:sld xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\">\
             <p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>\
             <p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>{shapes}</p:spTree></p:cSld>\
             <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"
        );
        writer.add(&format!("ppt/slides/slide{slide}.xml"), slide_xml.as_bytes())?;
        writer.add(
            &format!("ppt/slides/_rels/slide{slide}.xml.rels"),
            format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{rels}</Relationships>").as_bytes(),
        )?;
        slide_entries.push_str(&format!("<p:sldId id=\"{}\" r:id=\"rId{}\"/>", 255 + slide, 5 + slide));
        presentation_rels.push_str(&format!(
            "<Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide\" Target=\"slides/slide{slide}.xml\"/>",
            5 + slide
        ));
        overrides.push_str(&format!(
            "<Override PartName=\"/ppt/slides/slide{slide}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.slide+xml\"/>"
        ));
    }

    let (cx, cy) = (emu(slide_width), emu(slide_height));
    writer.add(
        "[Content_Types].xml",
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
             <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/>\
             <Default Extension=\"png\" ContentType=\"image/png\"/><Default Extension=\"jpeg\" ContentType=\"image/jpeg\"/>\
             <Override PartName=\"/ppt/presentation.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml\"/>\
             <Override PartName=\"/ppt/slideMasters/slideMaster1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml\"/>\
             <Override PartName=\"/ppt/slideLayouts/slideLayout1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml\"/>\
             <Override PartName=\"/ppt/theme/theme1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.theme+xml\"/>\
             <Override PartName=\"/ppt/presProps.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.presProps+xml\"/>\
             <Override PartName=\"/ppt/viewProps.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.viewProps+xml\"/>\
             <Override PartName=\"/ppt/tableStyles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.tableStyles+xml\"/>\
             <Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/>\
             <Override PartName=\"/docProps/app.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.extended-properties+xml\"/>{overrides}</Types>"
        )
        .as_bytes(),
    )?;
    writer.add(
        "_rels/.rels",
        b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
          <Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"ppt/presentation.xml\"/>\
          <Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/>\
          <Relationship Id=\"rId3\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties\" Target=\"docProps/app.xml\"/></Relationships>",
    )?;
    writer.add(
        "docProps/core.xml",
        b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:creator>OnePDF</dc:creator></cp:coreProperties>",
    )?;
    writer.add(
        "docProps/app.xml",
        format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\"><Application>OnePDF</Application><Slides>{}</Slides></Properties>", pages.len()).as_bytes(),
    )?;
    writer.add(
        "ppt/presentation.xml",
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
             <p:presentation xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\" saveSubsetFonts=\"1\">\
             <p:sldMasterIdLst><p:sldMasterId id=\"2147483648\" r:id=\"rId1\"/></p:sldMasterIdLst><p:sldIdLst>{slide_entries}</p:sldIdLst>\
             <p:sldSz cx=\"{cx}\" cy=\"{cy}\"/><p:notesSz cx=\"6858000\" cy=\"9144000\"/></p:presentation>"
        )
        .as_bytes(),
    )?;
    writer.add(
        "ppt/_rels/presentation.xml.rels",
        format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{presentation_rels}</Relationships>").as_bytes(),
    )?;
    let empty_tree = "<p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr></p:spTree></p:cSld>";
    let namespaces = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"";
    writer.add(
        "ppt/slideMasters/slideMaster1.xml",
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><p:sldMaster {namespaces}>{}\
             <p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/>\
             <p:sldLayoutIdLst><p:sldLayoutId id=\"2147483649\" r:id=\"rId1\"/></p:sldLayoutIdLst></p:sldMaster>",
            empty_tree.replace("<p:cSld>", "<p:cSld><p:bg><p:bgRef idx=\"1001\"><a:schemeClr val=\"bg1\"/></p:bgRef></p:bg>")
        )
        .as_bytes(),
    )?;
    writer.add(
        "ppt/slideMasters/_rels/slideMaster1.xml.rels",
        b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
          <Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout\" Target=\"../slideLayouts/slideLayout1.xml\"/>\
          <Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme\" Target=\"../theme/theme1.xml\"/></Relationships>",
    )?;
    writer.add(
        "ppt/slideLayouts/slideLayout1.xml",
        format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><p:sldLayout {namespaces} type=\"blank\" preserve=\"1\">{}<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>", empty_tree.replace("<p:cSld>", "<p:cSld name=\"Blank\">")).as_bytes(),
    )?;
    writer.add(
        "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
        b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
          <Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster\" Target=\"../slideMasters/slideMaster1.xml\"/></Relationships>",
    )?;
    writer.add("ppt/theme/theme1.xml", THEME.as_bytes())?;
    writer.add(
        "ppt/presProps.xml",
        format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><p:presentationPr {namespaces}/>").as_bytes(),
    )?;
    writer.add(
        "ppt/viewProps.xml",
        format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><p:viewPr {namespaces}><p:normalViewPr><p:restoredLeft sz=\"15620\"/><p:restoredTop sz=\"94660\"/></p:normalViewPr><p:gridSpacing cx=\"76200\" cy=\"76200\"/></p:viewPr>").as_bytes(),
    )?;
    writer.add(
        "ppt/tableStyles.xml",
        b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><a:tblStyleLst xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" def=\"{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}\"/>",
    )?;
    let bytes = writer.finish()?;

    let mut notes = vec!["Every page is a slide. Paragraphs are text boxes where the page had them, in their own fonts, sizes and colours.".to_string()];
    if resized > 0 {
        notes.push(format!("{resized} page{} of a different size {} scaled to fit the slide, which a presentation has one size of.", if resized == 1 { "" } else { "s" }, if resized == 1 { "was" } else { "were" }));
    }
    if skipped_shapes > 0 {
        notes.push("Curved and freehand drawings on the pages are not included; rectangles and straight lines are.".to_string());
    }
    if !scans.is_empty() {
        notes.push(format!(
            "{} {} scanned with no recognised words, so {} a picture. Run OCR first to get editable text.",
            if scans.len() == 1 { "Page" } else { "Pages" },
            super::name_list(&scans, 8),
            if scans.len() == 1 { "its slide is" } else { "their slides are" }
        ));
    }
    Ok(Converted { bytes, notes })
}

/// A complete Office theme: colours, fonts and the format scheme PowerPoint
/// insists every theme carry, with Office's own defaults.
const THEME: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Office Theme"><a:themeElements>
<a:clrScheme name="Office"><a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1><a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1><a:dk2><a:srgbClr val="44546A"/></a:dk2><a:lt2><a:srgbClr val="E7E6E6"/></a:lt2><a:accent1><a:srgbClr val="4472C4"/></a:accent1><a:accent2><a:srgbClr val="ED7D31"/></a:accent2><a:accent3><a:srgbClr val="A5A5A5"/></a:accent3><a:accent4><a:srgbClr val="FFC000"/></a:accent4><a:accent5><a:srgbClr val="5B9BD5"/></a:accent5><a:accent6><a:srgbClr val="70AD47"/></a:accent6><a:hlink><a:srgbClr val="0563C1"/></a:hlink><a:folHlink><a:srgbClr val="954F72"/></a:folHlink></a:clrScheme>
<a:fontScheme name="Office"><a:majorFont><a:latin typeface="Calibri Light"/><a:ea typeface=""/><a:cs typeface=""/></a:majorFont><a:minorFont><a:latin typeface="Calibri"/><a:ea typeface=""/><a:cs typeface=""/></a:minorFont></a:fontScheme>
<a:fmtScheme name="Office"><a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:fillStyleLst>
<a:lnStyleLst><a:ln w="6350"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln><a:ln w="12700"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln><a:ln w="19050"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln></a:lnStyleLst>
<a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst>
<a:bgFillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:bgFillStyleLst></a:fmtScheme>
</a:themeElements><a:objectDefaults/><a:extraClrSchemeLst/></a:theme>"#;
