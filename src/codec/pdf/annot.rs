//! Annotations: highlights, sticky notes, shapes, text boxes and stamps.
//!
//! An annotation is **not** part of a page's drawing program. It is a separate
//! object listed in the page's `/Annots`, carrying its own rectangle, its own
//! picture and the note the reader typed. That separation is the whole point:
//! marking up a page does not rewrite the page. A highlight can therefore go on
//! a scanned contract whose content stream Titan refuses to replace, and a
//! signed document keeps its signature.
//!
//! # Every annotation carries its own picture
//!
//! A viewer is *allowed* to draw an annotation from its properties alone, and
//! they all disagree about what that looks like: some draw nothing at all, and
//! a highlight nobody renders is a highlight the user did not make. So every
//! annotation Titan writes carries an **appearance stream**: a small Form
//! XObject holding the exact marks. What the user saw is what every reader
//! shows.
//!
//! # Coordinates
//!
//! The appearance is drawn in *display-local* space: origin at the box's
//! bottom-left corner as it appears on screen, x right, y up, measured in the
//! same points the canvas uses. A leading `cm` maps that into the page's user
//! space, so a page turned by `/Rotate 90` gets marks that read upright rather
//! than sideways. The form's `/BBox` is then a plain rectangle in user space
//! and needs no `/Matrix`, which keeps the appearance-to-rectangle mapping
//! every viewer implements slightly differently down to a pure translation.

use super::canvas::{PdfCanvasBounds, PdfCanvasColor, PdfCanvasElement, PdfCanvasPoint};
use super::document::PdfDocument;
use super::edit::{display_matrix, inverse, pdf_date_now, pdf_number, rect_object};
use super::embed::EmbeddedFont;
use super::font::Font;
use super::fontset::{FontSet, SaveFonts};
use super::object::{write_literal_string, Dictionary, Object, StringFormat};
use super::page::{Page, Rect};
use super::text::Matrix;
use super::writer::encode_cp1252;
use crate::core::error::{CoreError, Result};

/// Resource name for the standard Helvetica inside an appearance stream. The
/// form has a resource namespace of its own, so a fixed name cannot collide
/// with anything on the page.
pub(crate) const STANDARD_FONT: &str = "TtnH";
/// Resource name for the embedded Unicode font inside an appearance stream.
pub(crate) const EMBEDDED_FONT: &str = "TtnU";
/// Resource name for the transparency state a highlight blends through.
const BLEND_STATE: &str = "TtnB";
/// Longest note or label Titan will store. A `/Contents` string is held in
/// memory, cloned into undo history and written on every save.
const MAX_ANNOTATION_TEXT: usize = 65_536;
/// Most pieces one markup annotation may cover. A selection is one region per
/// line of text; a whole dense page is a few hundred.
const MAX_ANNOTATION_REGIONS: usize = 4_096;

/// What an annotation is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfAnnotationKind {
    Highlight,
    Underline,
    StrikeOut,
    Squiggly,
    /// A sticky note: a small icon that opens the reader's comment.
    Note,
    Square,
    Circle,
    Line,
    Arrow,
    /// A closed run of straight edges.
    Polygon,
    /// The same run of edges, left open.
    PolyLine,
    /// A box of text drawn straight onto the page.
    TextBox,
    Stamp,
    /// A written answer to another mark. Drawn as nothing: it belongs in the
    /// reader's comment list, not on the page, where its icon would sit exactly
    /// on top of the mark it answers.
    Reply,
}

impl PdfAnnotationKind {
    pub(crate) fn subtype(self) -> &'static str {
        match self {
            Self::Highlight => "Highlight",
            Self::Underline => "Underline",
            Self::StrikeOut => "StrikeOut",
            Self::Squiggly => "Squiggly",
            Self::Note => "Text",
            Self::Square => "Square",
            Self::Circle => "Circle",
            // An arrow *is* a line: the head is `/LE`, not a different kind.
            Self::Line | Self::Arrow => "Line",
            Self::Polygon => "Polygon",
            Self::PolyLine => "PolyLine",
            Self::TextBox => "FreeText",
            Self::Stamp => "Stamp",
            // A reply is an ordinary note tied to its parent by `/IRT`.
            Self::Reply => "Text",
        }
    }

    /// The kind a `/Subtype` names, for a mark that came with the file.
    pub(crate) fn from_subtype(subtype: &str, closed_arrow: bool) -> Option<Self> {
        Some(match subtype {
            "Highlight" => Self::Highlight,
            "Underline" => Self::Underline,
            "StrikeOut" => Self::StrikeOut,
            "Squiggly" => Self::Squiggly,
            "Text" => Self::Note,
            "Square" => Self::Square,
            "Circle" => Self::Circle,
            "Line" if closed_arrow => Self::Arrow,
            "Line" => Self::Line,
            "Polygon" => Self::Polygon,
            "PolyLine" => Self::PolyLine,
            "FreeText" => Self::TextBox,
            _ => return None,
        })
    }

    /// Whether this kind draws text of its own, and so needs a font.
    fn draws_text(self) -> bool {
        matches!(self, Self::TextBox | Self::Stamp)
    }
}

/// One piece of an annotation, as fractions of its box.
///
/// Held normalized so that moving, resizing and duplicating an annotation goes
/// through exactly the same code as every other canvas object: the box moves
/// and the parts move with it. The orientation is the canvas's: `0` is the
/// box's left or top edge and `1` its right or bottom, with y counting
/// **down**.
///
/// For a line the pair is a direction rather than a rectangle: `(left, top)` is
/// where the line starts and `(right, bottom)` where it ends, so an arrow drawn
/// up and to the left keeps its head at the end the finger finished on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct AnnotationRegion {
    pub(crate) left: f64,
    pub(crate) top: f64,
    pub(crate) right: f64,
    pub(crate) bottom: f64,
}

/// How an annotation is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PdfAnnotationStyle {
    /// The mark's own colour: the highlighter, the line, the shape's edge, the
    /// note icon, the letters in a text box.
    pub color: PdfCanvasColor,
    /// What fills the inside of a shape or sits behind a text box. `None` draws
    /// nothing, which is what leaves the page readable underneath.
    pub fill: Option<PdfCanvasColor>,
    /// `0.0` invisible to `1.0` solid.
    pub opacity: f64,
    /// Line width in points, for shapes and borders.
    pub border_width: f64,
    /// Point size for a text box or a stamp's label.
    pub font_size: f64,
}

impl PdfAnnotationStyle {
    pub(crate) fn validate(&self) -> Result<()> {
        for component in [
            self.color.red,
            self.color.green,
            self.color.blue,
            self.fill.map_or(0.0, |fill| fill.red),
            self.fill.map_or(0.0, |fill| fill.green),
            self.fill.map_or(0.0, |fill| fill.blue),
        ] {
            if !component.is_finite() || !(0.0..=1.0).contains(&component) {
                return Err(CoreError::Decode(
                    "an annotation colour component must be between 0 and 1".to_string(),
                ));
            }
        }
        if !self.opacity.is_finite() || !(0.0..=1.0).contains(&self.opacity) {
            return Err(CoreError::Decode(
                "an annotation's opacity must be between 0 and 1".to_string(),
            ));
        }
        if !self.border_width.is_finite() || !(0.0..=144.0).contains(&self.border_width) {
            return Err(CoreError::Decode(
                "an annotation's line width must be no wider than two inches".to_string(),
            ));
        }
        if !self.font_size.is_finite() || !(1.0..=1_000.0).contains(&self.font_size) {
            return Err(CoreError::Decode(
                "an annotation's text size must be between 1 and 1000 points".to_string(),
            ));
        }
        Ok(())
    }
}

/// The annotation a canvas object carries.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CanvasAnnotation {
    pub(crate) kind: PdfAnnotationKind,
    pub(crate) style: PdfAnnotationStyle,
    pub(crate) regions: Vec<AnnotationRegion>,
    /// A run of points, held in the same fractions-of-the-box form the regions
    /// are: a polygon's corners, or a text box's callout line. Empty for every
    /// other kind.
    pub(crate) points: Vec<PdfCanvasPoint>,
    /// The mark this one answers, by canvas element id. The *object* it becomes
    /// `/IRT` is not known until the save hands out object numbers, so the link
    /// is carried by element id and resolved there.
    pub(crate) reply_to: Option<u32>,
    pub(crate) author: String,
    /// The text a text box or stamp draws. The reader's *comment* lives in the
    /// element's `text` instead, because that is the field every kind has.
    pub(crate) label: String,
    /// When the user made the mark, as a PDF date string. Taken at the gesture
    /// rather than at the save, because that is when it happened.
    pub(crate) created: Vec<u8>,
}

impl CanvasAnnotation {
    /// Roughly how much heap this holds, for the undo budget.
    pub(crate) fn heap_cost(&self) -> usize {
        self.regions.len() * std::mem::size_of::<AnnotationRegion>()
            + self.points.len() * std::mem::size_of::<PdfCanvasPoint>()
            + self.author.len()
            + self.label.len()
            + self.created.len()
    }
}

/// A finished annotation, ready for the save to give object numbers to.
pub(crate) struct PlannedAnnotation {
    /// Everything but `/AP`, which needs the appearance's object number.
    pub(crate) dict: Dictionary,
    pub(crate) appearance: Vec<u8>,
    pub(crate) bbox: Rect,
    pub(crate) resources: Dictionary,
    /// The fallback face the picture's text is drawn in, by key, when it needs
    /// one: `resources` still needs `/Font << /TtnU … >>` filled in with the
    /// object number the save gives that face's subset.
    pub(crate) fallback_font: Option<String>,
    /// Whether the picture blends with what is under it, which a file
    /// declaring an older PDF version is entitled to ignore.
    pub(crate) uses_transparency: bool,
    /// The mark this one answers, by canvas element id, for the save to turn
    /// into `/IRT`.
    pub(crate) reply_to: Option<u32>,
    /// The canvas object this came from, so a reply can be pointed at it once
    /// the save has handed out object numbers, and so a mark being drawn again
    /// can be matched to the entry it already occupies.
    pub(crate) element_id: u32,
}

/// The box an annotation occupies, in all three spaces at once.
struct BoxSpace {
    /// Maps display-local drawing coordinates into the appearance's own space,
    /// which is user space translated so `rect`'s corner sits at the origin.
    transform: Matrix,
    /// The annotation's `/Rect`, in user space.
    rect: Rect,
    /// User space from display space, for the geometry keys that are written
    /// in absolute coordinates rather than drawn.
    from_display: Matrix,
    /// And back again, for reading a mark that came with the file.
    to_display: Matrix,
    bounds: PdfCanvasBounds,
}

impl BoxSpace {
    fn width(&self) -> f64 {
        self.bounds.width
    }

    fn height(&self) -> f64 {
        self.bounds.height
    }

    /// A display point in user space.
    fn user(&self, x: f64, y: f64) -> (f64, f64) {
        self.from_display.apply(x, y)
    }

    /// A user-space point on screen: the direction adoption reads in.
    fn display(&self, x: f64, y: f64) -> (f64, f64) {
        self.to_display.apply(x, y)
    }
}

fn box_space(page: &Page, bounds: PdfCanvasBounds) -> Result<BoxSpace> {
    let to_display = display_matrix(page);
    let from_display = inverse(to_display)?;
    let corners = [
        from_display.apply(bounds.left, bounds.top),
        from_display.apply(bounds.right(), bounds.top),
        from_display.apply(bounds.right(), bounds.bottom()),
        from_display.apply(bounds.left, bounds.bottom()),
    ];
    let rect = Rect {
        x0: corners.iter().map(|point| point.0).fold(f64::MAX, f64::min),
        y0: corners.iter().map(|point| point.1).fold(f64::MAX, f64::min),
        x1: corners.iter().map(|point| point.0).fold(f64::MIN, f64::max),
        y1: corners.iter().map(|point| point.1).fold(f64::MIN, f64::max),
    };
    if !rect.x0.is_finite() || !rect.y0.is_finite() || !rect.x1.is_finite() || !rect.y1.is_finite()
    {
        return Err(CoreError::Encode(
            "an annotation's rectangle does not land on the page".to_string(),
        ));
    }
    // Display-local (0, 0) is the box's bottom-left *on screen*, and its y axis
    // points up while the display's points down.
    let origin = from_display.apply(bounds.left, bounds.bottom());
    let along_x = from_display.apply(bounds.left + 1.0, bounds.bottom());
    let along_y = from_display.apply(bounds.left, bounds.bottom() - 1.0);
    let transform = Matrix {
        a: along_x.0 - origin.0,
        b: along_x.1 - origin.1,
        c: along_y.0 - origin.0,
        d: along_y.1 - origin.1,
        e: origin.0 - rect.x0,
        f: origin.1 - rect.y0,
    };
    Ok(BoxSpace {
        transform,
        rect,
        from_display,
        to_display,
        bounds,
    })
}

/// The `/Rect` a box on the canvas occupies, in page user space.
pub(crate) fn annotation_rect(page: &Page, bounds: PdfCanvasBounds) -> Result<Rect> {
    Ok(box_space(page, bounds)?.rect)
}

/// Build the annotation dictionary and the picture that goes with it.
pub(crate) fn plan_annotation(
    page: &Page,
    element: &PdfCanvasElement,
    annotation: &CanvasAnnotation,
    unicode: &SaveFonts<'_>,
) -> Result<PlannedAnnotation> {
    let space = box_space(page, element.bounds)?;
    let kind = annotation.kind;
    let style = annotation.style;

    let mut dict = Dictionary::new();
    dict.set("Type", Object::Name("Annot".to_string()));
    dict.set("Subtype", Object::Name(kind.subtype().to_string()));
    dict.set("Rect", rect_object(space.rect));
    if let Some(group_id) = element.group_id {
        dict.set("TitanGroupId", Object::Integer(group_id as i64));
    }
    // Print. Without it a mark is on screen and missing from the paper, which
    // is not what anyone marking up a document means.
    dict.set("F", Object::Integer(4));
    dict.set(
        "NM",
        Object::String(
            format!("titan-{}", element.id).into_bytes(),
            StringFormat::Literal,
        ),
    );
    dict.set(
        "CreationDate",
        Object::String(annotation.created.clone(), StringFormat::Literal),
    );
    dict.set(
        "M",
        Object::String(
            pdf_date_now().unwrap_or_else(|| annotation.created.clone()),
            StringFormat::Literal,
        ),
    );
    if !annotation.author.is_empty() {
        dict.set("T", text_string(&annotation.author));
    }
    let comment = element.text.clone().unwrap_or_default();
    if !comment.is_empty() {
        dict.set("Contents", text_string(&comment));
    }
    if style.opacity < 1.0 {
        dict.set("CA", Object::Real(style.opacity));
    }

    let mut resources = Dictionary::new();
    let mut content = Content::default();
    let font = if !kind.draws_text() || Font::helvetica_win_ansi().covers(&annotation.label) {
        AppearanceFont::Standard
    } else {
        // Lines are drawn one string each, so the breaks are not characters a
        // face has to have.
        match unicode
            .set()
            .for_text(&annotation.label.replace(['\n', '\r'], ""))
        {
            Some(face) => AppearanceFont::Embedded(face, unicode),
            None => AppearanceFont::Standard,
        }
    };

    content.raw("q\n");
    content.text(&format!(
        "{} {} {} {} {} {} cm\n",
        pdf_number(space.transform.a),
        pdf_number(space.transform.b),
        pdf_number(space.transform.c),
        pdf_number(space.transform.d),
        pdf_number(space.transform.e),
        pdf_number(space.transform.f),
    ));

    match kind {
        PdfAnnotationKind::Highlight
        | PdfAnnotationKind::Underline
        | PdfAnnotationKind::StrikeOut
        | PdfAnnotationKind::Squiggly => {
            draw_text_markup(
                &mut content,
                &mut resources,
                kind,
                style,
                annotation,
                &space,
            );
            dict.set("C", color_array(style.color));
            dict.set("QuadPoints", quad_points(&space, &annotation.regions));
        }
        PdfAnnotationKind::Note => {
            draw_note(&mut content, style, &space);
            dict.set("C", color_array(style.color));
            dict.set("Name", Object::Name("Comment".to_string()));
            dict.set("Open", Object::Boolean(false));
        }
        PdfAnnotationKind::Square | PdfAnnotationKind::Circle => {
            draw_box_shape(&mut content, kind, style, &space);
            dict.set("C", color_array(style.color));
            if let Some(fill) = style.fill {
                dict.set("IC", color_array(fill));
            }
            dict.set("BS", border_style(style.border_width));
            let inset = style.border_width / 2.0;
            dict.set(
                "RD",
                Object::Array(vec![
                    Object::Real(inset),
                    Object::Real(inset),
                    Object::Real(inset),
                    Object::Real(inset),
                ]),
            );
        }
        PdfAnnotationKind::Line | PdfAnnotationKind::Arrow => {
            let region = *annotation.regions.first().ok_or_else(|| {
                CoreError::Encode("a line annotation has no endpoints".to_string())
            })?;
            draw_line(&mut content, kind, style, &space, region);
            dict.set("C", color_array(style.color));
            dict.set("BS", border_style(style.border_width));
            let (start, end) = line_ends(&space, region);
            dict.set(
                "L",
                Object::Array(vec![
                    Object::Real(start.0),
                    Object::Real(start.1),
                    Object::Real(end.0),
                    Object::Real(end.1),
                ]),
            );
            if kind == PdfAnnotationKind::Arrow {
                dict.set(
                    "LE",
                    Object::Array(vec![
                        Object::Name("None".to_string()),
                        Object::Name("ClosedArrow".to_string()),
                    ]),
                );
                dict.set("IC", color_array(style.color));
            }
        }
        PdfAnnotationKind::Polygon | PdfAnnotationKind::PolyLine => {
            draw_polyline(&mut content, kind, style, &space, &annotation.points);
            dict.set("C", color_array(style.color));
            dict.set("BS", border_style(style.border_width));
            if kind == PdfAnnotationKind::Polygon {
                if let Some(fill) = style.fill {
                    dict.set("IC", color_array(fill));
                }
            }
            dict.set("Vertices", user_points(&space, &annotation.points));
        }
        // A reply is drawn as nothing, deliberately: it sits at the same place
        // as the mark it answers, so any icon of its own would land exactly on
        // top of that one. An *empty* picture says so, where leaving `/AP` out
        // would let every reader invent an icon instead.
        PdfAnnotationKind::Reply => {
            dict.set("RT", Object::Name("R".to_string()));
            dict.set("Name", Object::Name("Comment".to_string()));
            dict.set("Open", Object::Boolean(false));
        }
        PdfAnnotationKind::TextBox => {
            draw_text_box(
                &mut content,
                style,
                &space,
                annotation.regions.first().copied(),
                &annotation.label,
                &font,
            )?;
            if let Some(text_area) = annotation.regions.first() {
                draw_callout(&mut content, style, &space, &annotation.points);
                dict.set("CL", user_points(&space, &annotation.points));
                dict.set("IT", Object::Name("FreeTextCallout".to_string()));
                // The first entry is the *start* of the callout, which is the
                // end pointing at whatever the note is about.
                dict.set(
                    "LE",
                    Object::Array(vec![
                        Object::Name("OpenArrow".to_string()),
                        Object::Name("None".to_string()),
                    ]),
                );
                // The rectangle has to hold the callout as well as the words,
                // so `/RD` is what tells a reader where the *text* goes inside
                // it. Without it the words are laid out across the whole shape.
                dict.set("RD", text_box_insets(&space, *text_area));
            }
            // For a `/FreeText` the annotation colour is the *background*; the
            // letters take their colour from `/DA`.
            if let Some(fill) = style.fill {
                dict.set("C", color_array(fill));
            }
            dict.set("DA", default_appearance(style, &font));
            dict.set("Q", Object::Integer(0));
            if style.border_width > 0.0 {
                dict.set("BS", border_style(style.border_width));
            }
        }
        PdfAnnotationKind::Stamp => {
            draw_stamp(&mut content, style, &space, &annotation.label, &font)?;
            dict.set("C", color_array(style.color));
        }
    }
    content.raw("Q\n");

    let mut fallback_font = None;
    if kind.draws_text() {
        let mut fonts = Dictionary::new();
        match &font {
            AppearanceFont::Standard => fonts.set(STANDARD_FONT, standard_font_dict()),
            // Filled in by the save, which knows the face's object number once
            // every subset is complete.
            AppearanceFont::Embedded(face, _) => fallback_font = Some(face.key()),
        }
        resources.set("Font", Object::Dictionary(fonts));
    }

    Ok(PlannedAnnotation {
        dict,
        appearance: content.0,
        // The picture is drawn inside the box, so the box is the bounding box.
        bbox: Rect {
            x0: 0.0,
            y0: 0.0,
            x1: space.rect.width(),
            y1: space.rect.height(),
        },
        resources,
        fallback_font,
        uses_transparency: kind == PdfAnnotationKind::Highlight,
        reply_to: annotation.reply_to,
        element_id: element.id,
    })
}

/// How a mark that came with the file is drawn, read from its own keys.
pub(crate) fn style_of(document: &PdfDocument, dict: &Dictionary) -> PdfAnnotationStyle {
    let color_at = |key: &str| -> Option<PdfCanvasColor> {
        let values: Vec<f64> = document
            .resolve_in(dict, key)
            .and_then(Object::as_array)?
            .iter()
            .map(|value| document.resolve(value).as_f64().unwrap_or(0.0))
            .collect();
        // A PDF colour array is grey, RGB or CMYK by its own length. An empty
        // one means "no colour", which is how a shape says it has no fill.
        Some(match values.len() {
            1 => PdfCanvasColor {
                red: values[0],
                green: values[0],
                blue: values[0],
            },
            3 => PdfCanvasColor {
                red: values[0],
                green: values[1],
                blue: values[2],
            },
            4 => PdfCanvasColor {
                red: (1.0 - values[0]) * (1.0 - values[3]),
                green: (1.0 - values[1]) * (1.0 - values[3]),
                blue: (1.0 - values[2]) * (1.0 - values[3]),
            },
            _ => return None,
        })
    };
    let clamp = |color: PdfCanvasColor| PdfCanvasColor {
        red: color.red.clamp(0.0, 1.0),
        green: color.green.clamp(0.0, 1.0),
        blue: color.blue.clamp(0.0, 1.0),
    };
    let border = document
        .resolve_in(dict, "BS")
        .and_then(Object::as_dict)
        .and_then(|style| document.resolve_in(style, "W"))
        .and_then(|width| width.as_f64())
        // `/Border` is the older spelling, and its third number is the width.
        .or_else(|| {
            document
                .resolve_in(dict, "Border")
                .and_then(Object::as_array)?
                .get(2)
                .and_then(|width| document.resolve(width).as_f64())
        })
        .unwrap_or(1.0);
    PdfAnnotationStyle {
        color: color_at("C").map(clamp).unwrap_or(PdfCanvasColor {
            red: 1.0,
            green: 0.9,
            blue: 0.0,
        }),
        fill: color_at("IC").map(clamp),
        opacity: document
            .resolve_in(dict, "CA")
            .and_then(|value| value.as_f64())
            .unwrap_or(1.0)
            .clamp(0.0, 1.0),
        border_width: border.clamp(0.0, 144.0),
        font_size: 12.0,
    }
}

/// Take a mark that came with the file into Titan's own model, so it can be
/// redrawn.
///
/// This is what restyling needs and what it costs. A mark's colour lives in its
/// dictionary *and* in a picture Titan did not draw, so changing one without
/// the other leaves the two disagreeing, and every reader shows the picture.
/// Adopting means reading the shape back out of the keys that describe it and
/// drawing it again, which is only honest for the kinds Titan can draw. A
/// `/Stamp` is the clear case for refusing: its picture is a picture, and
/// nothing in the dictionary says what it was.
#[allow(clippy::too_many_arguments)]
pub(crate) fn adopt_from_page(
    document: &PdfDocument,
    dict: &Dictionary,
    page: &Page,
    bounds: PdfCanvasBounds,
    _element_id: u32,
    reply_to: Option<u32>,
    contents: Option<String>,
    style: PdfAnnotationStyle,
) -> Option<CanvasAnnotation> {
    adopt(document, dict, page, bounds, reply_to, contents, style).ok()
}

fn adopt(
    document: &PdfDocument,
    dict: &Dictionary,
    page: &Page,
    bounds: PdfCanvasBounds,
    reply_to: Option<u32>,
    contents: Option<String>,
    style: PdfAnnotationStyle,
) -> Result<CanvasAnnotation> {
    let subtype = dict
        .get("Subtype")
        .and_then(Object::as_name)
        .unwrap_or_default();
    let closed_arrow = document
        .resolve_in(dict, "LE")
        .and_then(Object::as_array)
        .is_some_and(|ends| {
            ends.iter()
                .filter_map(Object::as_name)
                .any(|end| end.contains("Arrow"))
        });
    let kind = PdfAnnotationKind::from_subtype(subtype, closed_arrow).ok_or_else(|| {
        CoreError::Encode(format!(
            "a /{subtype} annotation cannot be restyled, because its appearance is a picture Titan did not draw and cannot draw again"
        ))
    })?;
    let space = box_space(page, bounds)?;
    let to_display = |x: f64, y: f64| -> PdfCanvasPoint {
        let (dx, dy) = space.display(x, y);
        PdfCanvasPoint {
            x: (dx - bounds.left) / bounds.width,
            y: (dy - bounds.top) / bounds.height,
        }
    };
    let numbers = |key: &str| -> Vec<f64> {
        document
            .resolve_in(dict, key)
            .and_then(Object::as_array)
            .map(|values| {
                values
                    .iter()
                    .filter_map(|value| document.resolve(value).as_f64())
                    .collect()
            })
            .unwrap_or_default()
    };

    let mut regions = Vec::new();
    let mut points = Vec::new();
    match kind {
        PdfAnnotationKind::Highlight
        | PdfAnnotationKind::Underline
        | PdfAnnotationKind::StrikeOut
        | PdfAnnotationKind::Squiggly => {
            let quads = numbers("QuadPoints");
            for quad in quads.chunks_exact(8) {
                let corners: Vec<PdfCanvasPoint> = quad
                    .chunks_exact(2)
                    .map(|pair| to_display(pair[0], pair[1]))
                    .collect();
                let left = corners.iter().map(|point| point.x).fold(f64::MAX, f64::min);
                let right = corners.iter().map(|point| point.x).fold(f64::MIN, f64::max);
                let top = corners.iter().map(|point| point.y).fold(f64::MAX, f64::min);
                let bottom = corners.iter().map(|point| point.y).fold(f64::MIN, f64::max);
                regions.push(AnnotationRegion {
                    left,
                    top,
                    right,
                    bottom,
                });
            }
            // A markup with no quads covers its whole rectangle, which is what
            // a reader that ignores `/QuadPoints` draws anyway.
            if regions.is_empty() {
                regions.push(AnnotationRegion {
                    left: 0.0,
                    top: 0.0,
                    right: 1.0,
                    bottom: 1.0,
                });
            }
        }
        PdfAnnotationKind::Line | PdfAnnotationKind::Arrow => {
            let ends = numbers("L");
            if ends.len() < 4 {
                return Err(CoreError::Encode(
                    "that line annotation does not say where its ends are, so it cannot be drawn again"
                        .to_string(),
                ));
            }
            let start = to_display(ends[0], ends[1]);
            let end = to_display(ends[2], ends[3]);
            regions.push(AnnotationRegion {
                left: start.x,
                top: start.y,
                right: end.x,
                bottom: end.y,
            });
        }
        PdfAnnotationKind::Polygon | PdfAnnotationKind::PolyLine => {
            let vertices = numbers("Vertices");
            if vertices.len() < 4 {
                return Err(CoreError::Encode(
                    "that shape does not say where its corners are, so it cannot be drawn again"
                        .to_string(),
                ));
            }
            points = vertices
                .chunks_exact(2)
                .map(|pair| to_display(pair[0], pair[1]))
                .collect();
        }
        // A note's icon and a text box's frame are both drawn from the
        // rectangle alone.
        _ => {}
    }

    let label = match kind {
        // For a `/FreeText` the words *are* `/Contents`, which is the one case
        // where the comment and the drawn text are the same thing.
        PdfAnnotationKind::TextBox => contents.clone().unwrap_or_default(),
        _ => String::new(),
    };
    Ok(CanvasAnnotation {
        kind,
        style,
        regions,
        points,
        reply_to,
        author: dict
            .get("T")
            .and_then(|value| document.resolve(value).as_bytes())
            .and_then(read_text_string)
            .unwrap_or_default(),
        label,
        created: dict
            .get("CreationDate")
            .and_then(|value| document.resolve(value).as_bytes())
            .map(<[u8]>::to_vec)
            .or_else(pdf_date_now)
            .unwrap_or_else(|| b"D:19700101000000Z".to_vec()),
    })
}

/// Check what a caller handed in, before an element id is taken.
pub(crate) fn validate_annotation_text(text: &str, what: &str) -> Result<()> {
    if text.contains('\0') {
        return Err(CoreError::Decode(format!(
            "an annotation's {what} cannot contain a null character"
        )));
    }
    if text.len() > MAX_ANNOTATION_TEXT {
        return Err(CoreError::Decode(format!(
            "an annotation's {what} cannot be longer than {MAX_ANNOTATION_TEXT} bytes"
        )));
    }
    Ok(())
}

pub(crate) fn validate_region_count(count: usize) -> Result<()> {
    if count == 0 {
        return Err(CoreError::Decode(
            "a markup annotation needs at least one region to cover".to_string(),
        ));
    }
    if count > MAX_ANNOTATION_REGIONS {
        return Err(CoreError::Decode(format!(
            "a single annotation cannot cover more than {MAX_ANNOTATION_REGIONS} regions"
        )));
    }
    Ok(())
}

/// Text a text box or stamp will draw, checked against the fonts available.
///
/// Refused rather than written as `?`: the point of a stamp is to be read.
pub(crate) fn validate_drawn_text(text: &str, fonts: &FontSet) -> Result<()> {
    if Font::helvetica_win_ansi().covers(text) {
        return Ok(());
    }
    match fonts.for_text(&text.replace(['\n', '\r'], "")) {
        Some(_) => Ok(()),
        None => Err(CoreError::Encode(format!(
            "the text {text:?} needs a font that covers it; an annotation is drawn with the standard PDF font, which is Western European only, so register a font before adding it"
        ))),
    }
}

// ---------------------------------------------------------------- appearances

#[derive(Default)]
pub(crate) struct Content(Vec<u8>);

impl Content {
    /// The drawing program written so far.
    pub(crate) fn into_bytes(self) -> Vec<u8> {
        self.0
    }

    pub(crate) fn raw(&mut self, text: &str) {
        self.0.extend_from_slice(text.as_bytes());
    }

    pub(crate) fn text(&mut self, text: &str) {
        self.0.extend_from_slice(text.as_bytes());
    }

    pub(crate) fn string(&mut self, bytes: &[u8]) {
        write_literal_string(bytes, &mut self.0);
    }

    pub(crate) fn fill_color(&mut self, color: PdfCanvasColor) {
        self.text(&format!(
            "{} {} {} rg\n",
            pdf_number(color.red),
            pdf_number(color.green),
            pdf_number(color.blue)
        ));
    }

    pub(crate) fn stroke_color(&mut self, color: PdfCanvasColor) {
        self.text(&format!(
            "{} {} {} RG\n",
            pdf_number(color.red),
            pdf_number(color.green),
            pdf_number(color.blue)
        ));
    }

    pub(crate) fn rectangle(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        self.text(&format!(
            "{} {} {} {} re\n",
            pdf_number(x0),
            pdf_number(y0),
            pdf_number(x1 - x0),
            pdf_number(y1 - y0)
        ));
    }

    pub(crate) fn move_to(&mut self, x: f64, y: f64) {
        self.text(&format!("{} {} m\n", pdf_number(x), pdf_number(y)));
    }

    pub(crate) fn line_to(&mut self, x: f64, y: f64) {
        self.text(&format!("{} {} l\n", pdf_number(x), pdf_number(y)));
    }

    pub(crate) fn curve_to(&mut self, points: [(f64, f64); 3]) {
        self.text(&format!(
            "{} {} {} {} {} {} c\n",
            pdf_number(points[0].0),
            pdf_number(points[0].1),
            pdf_number(points[1].0),
            pdf_number(points[1].1),
            pdf_number(points[2].0),
            pdf_number(points[2].1),
        ));
    }
}

fn draw_text_markup(
    content: &mut Content,
    resources: &mut Dictionary,
    kind: PdfAnnotationKind,
    style: PdfAnnotationStyle,
    annotation: &CanvasAnnotation,
    space: &BoxSpace,
) {
    let (width, height) = (space.width(), space.height());
    if kind == PdfAnnotationKind::Highlight {
        // A highlighter darkens what is under it rather than covering it. Drawn
        // opaque, the words disappear, which is the difference between marking
        // a page and redacting it.
        let mut state = Dictionary::new();
        state.set("Type", Object::Name("ExtGState".to_string()));
        state.set("BM", Object::Name("Multiply".to_string()));
        let mut states = Dictionary::new();
        states.set(BLEND_STATE, Object::Dictionary(state));
        resources.set("ExtGState", Object::Dictionary(states));
        content.text(&format!("/{BLEND_STATE} gs\n"));
    }
    content.fill_color(style.color);
    content.stroke_color(style.color);

    for region in &annotation.regions {
        let (x0, y0, x1, y1) = region_box(*region, width, height);
        let tall = (y1 - y0).max(0.1);
        match kind {
            PdfAnnotationKind::Highlight => {
                content.rectangle(x0, y0, x1, y1);
                content.raw("f\n");
            }
            PdfAnnotationKind::Underline => {
                let thickness = (tall * 0.07).clamp(0.5, 3.0);
                let base = y0 + tall * 0.06;
                content.rectangle(x0, base, x1, base + thickness);
                content.raw("f\n");
            }
            PdfAnnotationKind::StrikeOut => {
                let thickness = (tall * 0.07).clamp(0.5, 3.0);
                let base = y0 + tall * 0.42;
                content.rectangle(x0, base, x1, base + thickness);
                content.raw("f\n");
            }
            PdfAnnotationKind::Squiggly => {
                let amplitude = (tall * 0.08).clamp(0.7, 2.5);
                content.text(&format!("{} w\n1 J\n1 j\n", pdf_number(amplitude * 0.7)));
                let base = y0 + amplitude;
                content.move_to(x0, base);
                let mut x = x0;
                let mut up = true;
                while x < x1 {
                    x = (x + amplitude * 2.0).min(x1);
                    content.line_to(x, if up { base + amplitude } else { base });
                    up = !up;
                }
                content.raw("S\n");
            }
            _ => {}
        }
    }
}

fn draw_note(content: &mut Content, style: PdfAnnotationStyle, space: &BoxSpace) {
    let (width, height) = (space.width(), space.height());
    let radius = width.min(height) * 0.18;
    let bubble_bottom = height * 0.28;
    let inset = 0.75;

    content.fill_color(style.color);
    rounded_rect(
        content,
        inset,
        bubble_bottom,
        width - inset,
        height - inset,
        radius,
    );
    content.raw("f\n");

    // The tail, which is what makes it read as a comment rather than a label.
    content.move_to(width * 0.28, bubble_bottom + 0.2);
    content.line_to(width * 0.24, inset);
    content.line_to(width * 0.5, bubble_bottom + 0.2);
    content.raw("f\n");

    content.stroke_color(PdfCanvasColor {
        red: 0.25,
        green: 0.25,
        blue: 0.25,
    });
    content.text(&format!(
        "{} w\n",
        pdf_number((width * 0.05).clamp(0.4, 1.2))
    ));
    rounded_rect(
        content,
        inset,
        bubble_bottom,
        width - inset,
        height - inset,
        radius,
    );
    content.raw("S\n");

    let left = width * 0.25;
    let right = width * 0.75;
    for step in 0..3 {
        let y = bubble_bottom + (height - bubble_bottom - inset) * (0.25 + 0.25 * step as f64);
        content.move_to(left, y);
        content.line_to(right, y);
    }
    content.raw("S\n");
}

fn draw_box_shape(
    content: &mut Content,
    kind: PdfAnnotationKind,
    style: PdfAnnotationStyle,
    space: &BoxSpace,
) {
    let inset = style.border_width / 2.0;
    let (x0, y0) = (inset, inset);
    let (x1, y1) = (
        (space.width() - inset).max(inset),
        (space.height() - inset).max(inset),
    );
    if let Some(fill) = style.fill {
        content.fill_color(fill);
    }
    content.stroke_color(style.color);
    content.text(&format!("{} w\n", pdf_number(style.border_width)));

    if kind == PdfAnnotationKind::Circle {
        ellipse(content, x0, y0, x1, y1);
    } else {
        content.rectangle(x0, y0, x1, y1);
    }
    content.raw(paint_operator(style));
}

fn draw_line(
    content: &mut Content,
    kind: PdfAnnotationKind,
    style: PdfAnnotationStyle,
    space: &BoxSpace,
    region: AnnotationRegion,
) {
    let (width, height) = (space.width(), space.height());
    let start = (region.left * width, (1.0 - region.top) * height);
    let end = (region.right * width, (1.0 - region.bottom) * height);
    let (dx, dy) = (end.0 - start.0, end.1 - start.1);
    let length = dx.hypot(dy).max(1e-9);
    let direction = (dx / length, dy / length);

    content.stroke_color(style.color);
    content.fill_color(style.color);
    content.text(&format!("{} w\n1 J\n1 j\n", pdf_number(style.border_width)));

    if kind == PdfAnnotationKind::Arrow {
        let head = (style.border_width * 4.0).max(6.0).min(length * 0.6);
        let half = head * 0.4;
        let base = (end.0 - direction.0 * head, end.1 - direction.1 * head);
        let perpendicular = (-direction.1, direction.0);
        content.move_to(start.0, start.1);
        content.line_to(base.0, base.1);
        content.raw("S\n");
        content.move_to(end.0, end.1);
        content.line_to(
            base.0 + perpendicular.0 * half,
            base.1 + perpendicular.1 * half,
        );
        content.line_to(
            base.0 - perpendicular.0 * half,
            base.1 - perpendicular.1 * half,
        );
        content.raw("f\n");
    } else {
        content.move_to(start.0, start.1);
        content.line_to(end.0, end.1);
        content.raw("S\n");
    }
}

fn draw_text_box(
    content: &mut Content,
    style: PdfAnnotationStyle,
    space: &BoxSpace,
    text_area: Option<AnnotationRegion>,
    label: &str,
    font: &AppearanceFont,
) -> Result<()> {
    // With a callout the whole shape also holds the pointing line, so the words
    // and their frame belong to the smaller rectangle inside it.
    let (x0, y0, x1, y1) = match text_area {
        Some(area) => region_box(area, space.width(), space.height()),
        None => (0.0, 0.0, space.width(), space.height()),
    };
    let inset = style.border_width / 2.0;
    if style.fill.is_some() || style.border_width > 0.0 {
        if let Some(fill) = style.fill {
            content.fill_color(fill);
        }
        content.stroke_color(style.color);
        content.text(&format!("{} w\n", pdf_number(style.border_width)));
        content.rectangle(
            x0 + inset,
            y0 + inset,
            (x1 - inset).max(x0 + inset),
            (y1 - inset).max(y0 + inset),
        );
        content.raw(match (style.fill.is_some(), style.border_width > 0.0) {
            (true, true) => "B\n",
            (true, false) => "f\n",
            _ => "S\n",
        });
    }

    let padding = style.border_width + 2.0;
    let available = (x1 - x0 - padding * 2.0).max(1.0);
    let lines = wrap(font, label, style.font_size, available)?;
    let leading = style.font_size * 1.18;

    content.fill_color(style.color);
    content.raw("BT\n");
    content.text(&format!(
        "/{} {} Tf\n{} TL\n",
        font.resource(),
        pdf_number(style.font_size),
        pdf_number(leading)
    ));
    let mut baseline = y1 - padding - style.font_size * 0.85;
    for line in &lines {
        // Text that runs past the bottom is dropped rather than drawn over the
        // page below it, which is what the user sized the box to say.
        if baseline < y0 - style.font_size {
            break;
        }
        content.text(&format!(
            "1 0 0 1 {} {} Tm\n",
            pdf_number(x0 + padding),
            pdf_number(baseline)
        ));
        content.string(&font.encode(line)?);
        content.raw(" Tj\n");
        baseline -= leading;
    }
    content.raw("ET\n");
    Ok(())
}

/// A run of straight edges, closed for a polygon and open for a polyline.
fn draw_polyline(
    content: &mut Content,
    kind: PdfAnnotationKind,
    style: PdfAnnotationStyle,
    space: &BoxSpace,
    points: &[PdfCanvasPoint],
) {
    let Some(first) = points.first() else {
        return;
    };
    if let Some(fill) = style.fill {
        content.fill_color(fill);
    }
    content.stroke_color(style.color);
    content.text(&format!("{} w\n1 J\n1 j\n", pdf_number(style.border_width)));
    let at = |point: &PdfCanvasPoint| -> (f64, f64) {
        (point.x * space.width(), (1.0 - point.y) * space.height())
    };
    let start = at(first);
    content.move_to(start.0, start.1);
    for point in &points[1..] {
        let point = at(point);
        content.line_to(point.0, point.1);
    }
    if kind == PdfAnnotationKind::Polygon {
        content.raw("h\n");
        content.raw(paint_operator(style));
    } else {
        // A polyline is a line, so it is stroked whatever the fill says: a
        // shape that is not closed has no inside to fill.
        content.raw("S\n");
    }
}

/// The line from a text box to whatever it is about, with a head at the tip.
fn draw_callout(
    content: &mut Content,
    style: PdfAnnotationStyle,
    space: &BoxSpace,
    points: &[PdfCanvasPoint],
) {
    if points.len() < 2 {
        return;
    }
    let width = style.border_width.max(0.75);
    let at = |point: &PdfCanvasPoint| -> (f64, f64) {
        (point.x * space.width(), (1.0 - point.y) * space.height())
    };
    content.stroke_color(style.color);
    content.fill_color(style.color);
    content.text(&format!("{width} w\n1 J\n1 j\n"));
    let start = at(&points[0]);
    content.move_to(start.0, start.1);
    for point in &points[1..] {
        let point = at(point);
        content.line_to(point.0, point.1);
    }
    content.raw("S\n");

    // An open head at the tip, pointing back along the first segment.
    let next = at(&points[1]);
    let (dx, dy) = (next.0 - start.0, next.1 - start.1);
    let length = dx.hypot(dy);
    if length < 1e-6 {
        return;
    }
    let direction = (dx / length, dy / length);
    let perpendicular = (-direction.1, direction.0);
    let head = (width * 5.0).min(length * 0.8);
    let half = head * 0.35;
    let base = (start.0 + direction.0 * head, start.1 + direction.1 * head);
    content.move_to(
        base.0 + perpendicular.0 * half,
        base.1 + perpendicular.1 * half,
    );
    content.line_to(start.0, start.1);
    content.line_to(
        base.0 - perpendicular.0 * half,
        base.1 - perpendicular.1 * half,
    );
    content.raw("S\n");
}

/// A run of points in user space, for `/Vertices` and `/CL`.
fn user_points(space: &BoxSpace, points: &[PdfCanvasPoint]) -> Object {
    let bounds = space.bounds;
    let mut out = Vec::with_capacity(points.len() * 2);
    for point in points {
        let (x, y) = space.user(
            bounds.left + point.x * bounds.width,
            bounds.top + point.y * bounds.height,
        );
        out.push(Object::Real(x));
        out.push(Object::Real(y));
    }
    Object::Array(out)
}

/// `/RD`: how far the text rectangle sits inside the annotation's rectangle,
/// as `[left, top, right, bottom]` in user space.
///
/// Worked out in user space rather than on screen because those two disagree on
/// which side is "left" as soon as the page carries a `/Rotate`.
fn text_box_insets(space: &BoxSpace, area: AnnotationRegion) -> Object {
    let bounds = space.bounds;
    let corners = [
        space.user(
            bounds.left + area.left * bounds.width,
            bounds.top + area.top * bounds.height,
        ),
        space.user(
            bounds.left + area.right * bounds.width,
            bounds.top + area.bottom * bounds.height,
        ),
    ];
    let text = Rect {
        x0: corners[0].0.min(corners[1].0),
        y0: corners[0].1.min(corners[1].1),
        x1: corners[0].0.max(corners[1].0),
        y1: corners[0].1.max(corners[1].1),
    };
    Object::Array(vec![
        Object::Real((text.x0 - space.rect.x0).max(0.0)),
        Object::Real((space.rect.y1 - text.y1).max(0.0)),
        Object::Real((space.rect.x1 - text.x1).max(0.0)),
        Object::Real((text.y0 - space.rect.y0).max(0.0)),
    ])
}

fn draw_stamp(
    content: &mut Content,
    style: PdfAnnotationStyle,
    space: &BoxSpace,
    label: &str,
    font: &AppearanceFont,
) -> Result<()> {
    let (width, height) = (space.width(), space.height());
    let border = style.border_width.max(1.0) * 2.0;
    let inset = border / 2.0;
    if let Some(fill) = style.fill {
        content.fill_color(fill);
    }
    content.stroke_color(style.color);
    content.text(&format!("{} w\n", pdf_number(border)));
    rounded_rect(
        content,
        inset,
        inset,
        (width - inset).max(inset),
        (height - inset).max(inset),
        (height * 0.22).min(width * 0.22),
    );
    content.raw(paint_operator(style));

    if label.is_empty() {
        return Ok(());
    }
    // Sized to the box rather than to a requested point size: a stamp is a
    // fixed phrase in a fixed frame, and one that overflows its border reads as
    // a mistake.
    let unit = font.width(label, 1.0)?.max(1e-6);
    let padding = border + width * 0.06;
    let size = ((width - padding * 2.0).max(1.0) / unit)
        .min(height * 0.5)
        .min(style.font_size)
        .max(1.0);
    let drawn = font.width(label, size)?;
    content.fill_color(style.color);
    content.raw("BT\n");
    content.text(&format!(
        "/{} {} Tf\n1 0 0 1 {} {} Tm\n",
        font.resource(),
        pdf_number(size),
        pdf_number((width - drawn) / 2.0),
        pdf_number(height / 2.0 - size * 0.36),
    ));
    content.string(&font.encode(label)?);
    content.raw(" Tj\nET\n");
    Ok(())
}

fn paint_operator(style: PdfAnnotationStyle) -> &'static str {
    match (style.fill.is_some(), style.border_width > 0.0) {
        (true, true) => "B\n",
        (true, false) => "f\n",
        (false, _) => "S\n",
    }
}

/// A rectangle with rounded corners, as four lines and four curves.
fn rounded_rect(content: &mut Content, x0: f64, y0: f64, x1: f64, y1: f64, radius: f64) {
    // Distance from a corner to its Bézier control point for a circular arc.
    const KAPPA: f64 = 0.552_284_749_8;
    let radius = radius.min((x1 - x0) / 2.0).min((y1 - y0) / 2.0).max(0.0);
    let pull = radius * KAPPA;
    content.move_to(x0 + radius, y0);
    content.line_to(x1 - radius, y0);
    content.curve_to([
        (x1 - radius + pull, y0),
        (x1, y0 + radius - pull),
        (x1, y0 + radius),
    ]);
    content.line_to(x1, y1 - radius);
    content.curve_to([
        (x1, y1 - radius + pull),
        (x1 - radius + pull, y1),
        (x1 - radius, y1),
    ]);
    content.line_to(x0 + radius, y1);
    content.curve_to([
        (x0 + radius - pull, y1),
        (x0, y1 - radius + pull),
        (x0, y1 - radius),
    ]);
    content.line_to(x0, y0 + radius);
    content.curve_to([
        (x0, y0 + radius - pull),
        (x0 + radius - pull, y0),
        (x0 + radius, y0),
    ]);
    content.raw("h\n");
}

fn ellipse(content: &mut Content, x0: f64, y0: f64, x1: f64, y1: f64) {
    const KAPPA: f64 = 0.552_284_749_8;
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let (rx, ry) = ((x1 - x0) / 2.0, (y1 - y0) / 2.0);
    let (px, py) = (rx * KAPPA, ry * KAPPA);
    content.move_to(cx - rx, cy);
    content.curve_to([(cx - rx, cy + py), (cx - px, cy + ry), (cx, cy + ry)]);
    content.curve_to([(cx + px, cy + ry), (cx + rx, cy + py), (cx + rx, cy)]);
    content.curve_to([(cx + rx, cy - py), (cx + px, cy - ry), (cx, cy - ry)]);
    content.curve_to([(cx - px, cy - ry), (cx - rx, cy - py), (cx - rx, cy)]);
    content.raw("h\n");
}

/// One region as a rectangle in display-local drawing coordinates.
fn region_box(region: AnnotationRegion, width: f64, height: f64) -> (f64, f64, f64, f64) {
    let x0 = region.left.min(region.right) * width;
    let x1 = region.left.max(region.right) * width;
    // Display y counts down from the top; the appearance draws with y up.
    let y0 = (1.0 - region.top.max(region.bottom)) * height;
    let y1 = (1.0 - region.top.min(region.bottom)) * height;
    (x0, y0, x1, y1)
}

/// `/QuadPoints`: four corners per covered region, in user space.
///
/// The spec's order is upper-left, upper-right, lower-left, lower-right, not
/// the way round a path is drawn, and getting it wrong makes a highlight vanish
/// in the readers that regenerate their own appearance.
fn quad_points(space: &BoxSpace, regions: &[AnnotationRegion]) -> Object {
    let mut out = Vec::with_capacity(regions.len() * 8);
    for region in regions {
        let bounds = space.bounds;
        let left = bounds.left + region.left.min(region.right) * bounds.width;
        let right = bounds.left + region.left.max(region.right) * bounds.width;
        let top = bounds.top + region.top.min(region.bottom) * bounds.height;
        let bottom = bounds.top + region.top.max(region.bottom) * bounds.height;
        for (x, y) in [(left, top), (right, top), (left, bottom), (right, bottom)] {
            let point = space.user(x, y);
            out.push(Object::Real(point.0));
            out.push(Object::Real(point.1));
        }
    }
    Object::Array(out)
}

/// A line annotation's two endpoints in user space.
fn line_ends(space: &BoxSpace, region: AnnotationRegion) -> ((f64, f64), (f64, f64)) {
    let bounds = space.bounds;
    let start = space.user(
        bounds.left + region.left * bounds.width,
        bounds.top + region.top * bounds.height,
    );
    let end = space.user(
        bounds.left + region.right * bounds.width,
        bounds.top + region.bottom * bounds.height,
    );
    (start, end)
}

fn border_style(width: f64) -> Object {
    let mut style = Dictionary::new();
    style.set("Type", Object::Name("Border".to_string()));
    style.set("W", Object::Real(width));
    style.set("S", Object::Name("S".to_string()));
    Object::Dictionary(style)
}

fn color_array(color: PdfCanvasColor) -> Object {
    Object::Array(vec![
        Object::Real(color.red),
        Object::Real(color.green),
        Object::Real(color.blue),
    ])
}

pub(crate) fn standard_font_dict() -> Object {
    let mut font = Dictionary::new();
    font.set("Type", Object::Name("Font".to_string()));
    font.set("Subtype", Object::Name("Type1".to_string()));
    font.set("BaseFont", Object::Name("Helvetica".to_string()));
    font.set("Encoding", Object::Name("WinAnsiEncoding".to_string()));
    Object::Dictionary(font)
}

/// `/DA`: what a viewer that rebuilds the appearance should use.
fn default_appearance(style: PdfAnnotationStyle, font: &AppearanceFont) -> Object {
    Object::String(
        format!(
            "{} {} {} rg /{} {} Tf",
            pdf_number(style.color.red),
            pdf_number(style.color.green),
            pdf_number(style.color.blue),
            font.resource(),
            pdf_number(style.font_size),
        )
        .into_bytes(),
        StringFormat::Literal,
    )
}

/// A PDF text string: ASCII where it can be read as such, UTF-16 otherwise.
///
/// PDFDocEncoding and UTF-16BE are the only two a text string may use, and the
/// byte-order mark is what tells them apart. Writing a note in Arabic or
/// Japanese as raw bytes would come back as mojibake in every other reader.
pub(crate) fn text_string(text: &str) -> Object {
    if text
        .chars()
        .all(|character| matches!(character, ' '..='~' | '\n' | '\r' | '\t'))
    {
        return Object::String(text.as_bytes().to_vec(), StringFormat::Literal);
    }
    let mut bytes = vec![0xFE, 0xFF];
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_be_bytes());
    }
    Object::String(bytes, StringFormat::Hex)
}

/// Read back a text string written either way.
pub(crate) fn read_text_string(bytes: &[u8]) -> Option<String> {
    if let [0xFE, 0xFF, rest @ ..] = bytes {
        let units: Vec<u16> = rest
            .chunks_exact(2)
            .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
            .collect();
        return String::from_utf16(&units).ok();
    }
    // PDF 2.0 added a UTF-8 text string, marked by its own byte-order mark.
    if let [0xEF, 0xBB, 0xBF, rest @ ..] = bytes {
        return String::from_utf8(rest.to_vec()).ok();
    }
    // Anything else is PDFDocEncoding, which is what the specification says a
    // text string is when it carries no mark.
    //
    // Valid UTF-8 is preferred where the two disagree, because a producer that
    // writes raw UTF-8 without the mark is a real and common kind of wrong,
    // while a PDFDocEncoded string that is *also* well-formed multi-byte UTF-8
    // is close to impossible. `é` written as `C3 A9` is read as `é` rather
    // than as `Ã©`; written PDFDocEncoded as `E9` it is not valid UTF-8 at all
    // and is read through the table below.
    if bytes.iter().any(|byte| *byte >= 0x80) {
        if let Ok(text) = core::str::from_utf8(bytes) {
            return Some(text.to_string());
        }
    }
    Some(decode_pdf_doc(bytes))
}

/// PDFDocEncoding to text (PDF 32000-1 Annex D.2).
///
/// # Why this exists
///
/// Without it, every text string holding a character outside ASCII that was
/// not written as UTF-16 failed to decode, and failing to decode meant the
/// feature around it was refused outright. A CV exported by Canva carried the
/// bookmark title `2021 – 2026`, whose en dash is the single byte `0x85`; that
/// one byte made the engine report the document's whole outline as unreadable
/// and refuse to add a bookmark to it. The same byte in a form field's name,
/// an annotation's text, a signature's reason or the document's title did the
/// same thing there.
///
/// Every byte maps to something, so this cannot fail. The two codes the
/// specification leaves undefined are passed through as themselves rather than
/// dropped: losing a character silently is worse than carrying an odd one.
fn decode_pdf_doc(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| match byte {
            // Accents, which PDFDocEncoding puts where ASCII has controls.
            0x18 => '\u{02D8}',
            0x19 => '\u{02C7}',
            0x1A => '\u{02C6}',
            0x1B => '\u{02D9}',
            0x1C => '\u{02DD}',
            0x1D => '\u{02DB}',
            0x1E => '\u{02DA}',
            0x1F => '\u{02DC}',
            // Punctuation, symbols and ligatures.
            0x80 => '\u{2022}',
            0x81 => '\u{2020}',
            0x82 => '\u{2021}',
            0x83 => '\u{2026}',
            0x84 => '\u{2014}',
            0x85 => '\u{2013}',
            0x86 => '\u{0192}',
            0x87 => '\u{2044}',
            0x88 => '\u{2039}',
            0x89 => '\u{203A}',
            0x8A => '\u{2212}',
            0x8B => '\u{2030}',
            0x8C => '\u{201E}',
            0x8D => '\u{201C}',
            0x8E => '\u{201D}',
            0x8F => '\u{2018}',
            0x90 => '\u{2019}',
            0x91 => '\u{201A}',
            0x92 => '\u{2122}',
            0x93 => '\u{FB01}',
            0x94 => '\u{FB02}',
            0x95 => '\u{0141}',
            0x96 => '\u{0152}',
            0x97 => '\u{0160}',
            0x98 => '\u{0178}',
            0x99 => '\u{017D}',
            0x9A => '\u{0131}',
            0x9B => '\u{0142}',
            0x9C => '\u{0153}',
            0x9D => '\u{0161}',
            0x9E => '\u{017E}',
            0xA0 => '\u{20AC}',
            // The rest is Latin-1, where the code and the character agree.
            other => char::from(*other),
        })
        .collect()
}

// ---------------------------------------------------------------------- fonts

/// Which font an appearance stream draws through.
pub(crate) enum AppearanceFont<'a> {
    /// Helvetica, which every reader already has. Regular rather than bold even
    /// for a stamp: only Helvetica's own widths are known here, and text
    /// measured with one face and drawn with another overflows its frame.
    Standard,
    /// A face from the fonts the document falls back on, encoded for the
    /// save's subset of it.
    Embedded(std::sync::Arc<EmbeddedFont>, &'a SaveFonts<'a>),
}

impl AppearanceFont<'_> {
    pub(crate) fn resource(&self) -> &'static str {
        match self {
            Self::Standard => STANDARD_FONT,
            Self::Embedded(..) => EMBEDDED_FONT,
        }
    }

    pub(crate) fn width(&self, text: &str, size: f64) -> Result<f64> {
        match self {
            Self::Standard => Ok(encode_cp1252(text)?
                .iter()
                .map(|byte| Font::helvetica_width(*byte as u32))
                .sum::<f64>()
                * size
                / 1000.0),
            Self::Embedded(font, _) => Ok(font
                .map_text(text)?
                .iter()
                .map(|glyph| font.advance(glyph.glyph_id))
                .sum::<f64>()
                * size
                / 1000.0),
        }
    }

    pub(crate) fn encode(&self, text: &str) -> Result<Vec<u8>> {
        match self {
            Self::Standard => encode_cp1252(text),
            Self::Embedded(font, save) => Ok(save.encode(font, &font.map_text(text)?)),
        }
    }
}

/// Break text into lines that fit, breaking on spaces and on newlines.
pub(crate) fn wrap(
    font: &AppearanceFont,
    text: &str,
    size: f64,
    available: f64,
) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        for word in paragraph.split_inclusive(' ') {
            let candidate = format!("{line}{word}");
            if !line.is_empty() && font.width(candidate.trim_end(), size)? > available {
                out.push(line.trim_end().to_string());
                line = word.to_string();
            } else {
                line = candidate;
            }
        }
        out.push(line.trim_end().to_string());
    }
    Ok(out)
}

#[cfg(test)]
mod text_string_tests {
    use super::{read_text_string, text_string};
    use crate::codec::pdf::object::Object;

    #[test]
    fn plain_ascii_reads_as_itself() {
        assert_eq!(read_text_string(b"ABOUT ME").as_deref(), Some("ABOUT ME"));
        assert_eq!(read_text_string(b"").as_deref(), Some(""));
    }

    #[test]
    fn a_utf16_string_is_read_through_its_mark() {
        // FE FF, then "Hi" in UTF-16BE.
        let bytes = [0xFE, 0xFF, 0x00, b'H', 0x00, b'i'];
        assert_eq!(read_text_string(&bytes).as_deref(), Some("Hi"));
    }

    #[test]
    fn an_en_dash_in_pdfdocencoding_is_an_en_dash() {
        // The exact bytes from a CV exported by Canva: `2021 – 2026`, where
        // the dash is the single byte 0x85. Before PDFDocEncoding was
        // implemented this returned `None`, and one unreadable title made the
        // engine report the document's whole outline as unreadable and refuse
        // to add a bookmark to it.
        let bytes = b"2021 \x85 2026";
        assert_eq!(read_text_string(bytes).as_deref(), Some("2021 \u{2013} 2026"));
    }

    #[test]
    fn the_punctuation_a_word_processor_produces_survives() {
        // Curly quotes, an em dash, an ellipsis and a bullet: the characters a
        // title picks up simply by being typed in a word processor.
        assert_eq!(
            read_text_string(b"\x8dHe said\x8e \x84 well\x83 \x80 done").as_deref(),
            Some("\u{201C}He said\u{201D} \u{2014} well\u{2026} \u{2022} done"),
        );
    }

    #[test]
    fn a_latin_1_letter_reads_as_that_letter() {
        // `é` is 0xE9 in PDFDocEncoding, which is not valid UTF-8 on its own.
        assert_eq!(read_text_string(b"caf\xe9").as_deref(), Some("caf\u{e9}"));
        assert_eq!(read_text_string(b"\xdcber").as_deref(), Some("\u{dc}ber"));
    }

    #[test]
    fn a_producer_that_wrote_raw_utf8_is_still_understood() {
        // Not what the specification says, and common all the same. `é` as
        // C3 A9 reads as `é` rather than as `Ã©`.
        assert_eq!(read_text_string("café".as_bytes()).as_deref(), Some("café"));
        assert_eq!(read_text_string("naïve ✓".as_bytes()).as_deref(), Some("naïve ✓"));
    }

    #[test]
    fn a_utf8_mark_is_honoured() {
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice("café".as_bytes());
        assert_eq!(read_text_string(&bytes).as_deref(), Some("café"));
    }

    #[test]
    fn nothing_a_text_string_can_hold_fails_to_read() {
        // Every byte maps to something, so a title can never be unreadable,
        // which is what made a single odd byte disable a whole feature.
        for byte in 0u8..=255 {
            let bytes = [b'a', byte, b'z'];
            assert!(
                read_text_string(&bytes).is_some(),
                "byte {byte:#04x} made a text string unreadable",
            );
        }
    }

    #[test]
    fn what_is_written_reads_back_as_what_was_written() {
        // The writer and the reader are a pair, and a round trip is the only
        // check that keeps them one.
        for original in [
            "ABOUT ME",
            "2021 \u{2013} 2026",
            "caf\u{e9}",
            "\u{201C}quoted\u{201D}",
            "\u{4f60}\u{597d}",
            "Ayokunle Alayande",
            "",
        ] {
            let written = text_string(original);
            let bytes = match &written {
                Object::String(bytes, _) => bytes.clone(),
                other => panic!("a text string was written as {other:?}"),
            };
            assert_eq!(
                read_text_string(&bytes).as_deref(),
                Some(original),
                "round trip failed for {original:?}",
            );
        }
    }
}
