//! Rust-owned fixed-layout model for PDF editing.
//!
//! PDF coordinates are not suitable for an editor boundary: their origin is
//! bottom-left, the crop box may not start at zero, and `/Rotate` changes which
//! dimension is horizontal. Canvas coordinates are therefore always display
//! points with a top-left origin. Android, iOS and Dart all use this one space.
//!
//! Born-digital text comes from the content stream together with its exact
//! placement. OCR is admitted only for pages that draw images and have no
//! usable text layer. That division matters: OCR is an estimate and must never
//! displace geometry the PDF already states exactly.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use super::annot::{
    read_text_string, validate_annotation_text, validate_drawn_text, validate_region_count,
    AnnotationRegion, CanvasAnnotation, PdfAnnotationKind, PdfAnnotationStyle,
};
use super::content::{parse_content, Operation};
use super::document::PdfDocument;
use super::embed::EmbeddedFont;
use super::fontset::{FontSet, Hint};
use super::image::{decode_canvas_image, solid_color_image, CanvasImage};
use super::navigation::{PdfBookmark, PdfNamedDestination, PdfNavigation};
use super::object::{Dictionary, Object, ObjectId};
use super::page::{page_content, pages, Page, Rect};
use super::structure::{layer_index, property_source, PdfLayer};
use super::text::{extract_page_text_with_forms, form_use_counts, Matrix, PageText, TextItem};
use crate::core::error::{CoreError, Result};

const MAX_OCR_BLOCKS_PER_PAGE: usize = 20_000;
const MAX_OCR_LINES_PER_PAGE: usize = 100_000;
const MAX_OCR_WORDS_PER_PAGE: usize = 500_000;
const MAX_OCR_TEXT_UTF16_PER_PAGE: usize = 8_000_000;
const ASPECT_TOLERANCE: f64 = 0.025;
const GEOMETRY_EPSILON: f64 = 0.000_001;
const MAX_CANVAS_HISTORY: usize = 1_000;

/// How much heap the undo stack may hold before its oldest entries are dropped.
///
/// The entry count alone is not a bound on memory. A structural change stores
/// the page list before *and* after it, so on a scanned document carrying
/// hundreds of thousands of recognised words a single entry can be tens of
/// megabytes, and a thousand of them is an out-of-memory kill on a phone with
/// less than 2 GB. Losing the oldest undo steps is the better failure.
const MAX_CANVAS_HISTORY_BYTES: usize = 32 * 1024 * 1024;
const MAX_ELEMENT_TEXT_UTF16: usize = 2_000_000;
/// Points in one freehand drawing. A signature is tens of points and a careful
/// one is hundreds; this is far above that and still small enough that the
/// element stays cheap to clone into undo history on every later edit.
const MAX_INK_POINTS: usize = 50_000;

/// A point in displayed page space: points from the top-left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PdfCanvasPoint {
    pub x: f64,
    pub y: f64,
}

/// A colour to draw with, as three components in `0.0..=1.0`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PdfCanvasColor {
    pub red: f64,
    pub green: f64,
    pub blue: f64,
}

/// How a vector path is painted.
///
/// A path can be filled, stroked, or both, and which of those happened is
/// decided by the operator that ended it rather than by the colours in force:
/// a page sets a fill colour it never uses all the time. `None` on either side
/// therefore means *this path is not filled/stroked*, not *the colour is
/// unknown*.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PdfCanvasPathPaint {
    pub fill: Option<PdfCanvasColor>,
    pub stroke: Option<PdfCanvasColor>,
    /// Line width in display units, already through the CTM's scale. Zero is
    /// legal in PDF and means "the thinnest line the device can draw".
    pub line_width: f64,
}

/// Freehand strokes: a signature, an annotation scribble, a tick.
///
/// The points are stored **normalized into the element's box**, in the same
/// unit-square convention an image uses: `(0, 0)` is the bottom-left corner and
/// `(1, 1)` the top-right. Storing them this way is what makes a drawing move,
/// resize and duplicate through exactly the same code as every other object,
/// rather than needing transform rules of its own.
///
/// `width` is a stroke width in points and does *not* scale with the box. A
/// signature enlarged to twice the size should stay a signature, not become a
/// marker drawing.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CanvasInk {
    pub(crate) strokes: Vec<Vec<PdfCanvasPoint>>,
    pub(crate) width: f64,
    pub(crate) color: PdfCanvasColor,
}

/// An axis-aligned selection box in displayed page space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PdfCanvasBounds {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

impl PdfCanvasBounds {
    pub fn right(self) -> f64 {
        self.left + self.width
    }

    pub fn bottom(self) -> f64 {
        self.top + self.height
    }

    pub fn contains(self, point: PdfCanvasPoint) -> bool {
        point.x >= self.left
            && point.x <= self.right()
            && point.y >= self.top
            && point.y <= self.bottom()
    }

    /// Whether two rectangles overlap at all.
    ///
    /// Touching edges count: an object exactly on the viewport boundary is
    /// partly on screen, and dropping it would leave a visible gap at the seam
    /// between two windows.
    pub fn intersects(self, other: Self) -> bool {
        self.left <= other.right()
            && other.left <= self.right()
            && self.top <= other.bottom()
            && other.top <= self.bottom()
    }

    pub(crate) fn from_points(points: &[PdfCanvasPoint]) -> Option<Self> {
        let first = *points.first()?;
        if !finite_point(first) {
            return None;
        }
        let (mut left, mut right, mut top, mut bottom) = (first.x, first.x, first.y, first.y);
        for point in &points[1..] {
            if !finite_point(*point) {
                return None;
            }
            left = left.min(point.x);
            right = right.max(point.x);
            top = top.min(point.y);
            bottom = bottom.max(point.y);
        }
        Some(Self {
            left,
            top,
            width: (right - left).max(GEOMETRY_EPSILON),
            height: (bottom - top).max(GEOMETRY_EPSILON),
        })
    }
}

/// What a selectable page object represents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfCanvasElementKind {
    Text,
    OcrText,
    Image,
    VectorPath,
    Form,
    Shading,
    Annotation,
    Unknown,
}

/// Where an editable object came from. Source locations stay internal to Rust
/// but the category lets callers explain why some edits may need refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfCanvasElementOrigin {
    PdfContent,
    Ocr,
    Annotation,
    User,
}

/// Whether the latest page revision retains its source drawing program or is
/// deliberately reconstructed from positioned objects on a blank page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfCanvasPageMode {
    Original,
    EditableBlank,
}

/// A source window inside an image, normalized from its displayed top-left.
///
/// Keeping this independent from pixel dimensions means replacing an image can
/// retain the same crop without rounding through the old image's resolution.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PdfCanvasImageCrop {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

/// The clipping shape applied after an image's source crop is fitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfCanvasImageMask {
    Rectangle,
    RoundedRectangle,
    Ellipse,
}

/// PDF blend modes supported by an isolated canvas object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfCanvasBlendMode {
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfCanvasAlignment {
    Left,
    HorizontalCenter,
    Right,
    Top,
    VerticalCenter,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfCanvasDistribution {
    Horizontal,
    Vertical,
}

/// A document-wide object Titan can identify again after save and reopen.
///
/// PDF has no standard semantic marker for these features: a watermark is
/// ultimately just text or an image in a page program. Titan stores an
/// ignorable marked-content tag beside the real drawing operation so a later
/// session can still offer "remove every watermark" rather than making the
/// user hunt page by page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfDocumentDecorationKind {
    Watermark,
    Header,
    Footer,
    PageNumber,
    BatesNumber,
    Background,
    /// Recognized text written over a scan as invisible glyphs.
    ///
    /// Marked like any other decoration so that reopening the file can find the
    /// layer again: to report it, to replace it on a re-run, or to remove it.
    /// Without the marker a second OCR pass would silently stack a duplicate
    /// text layer on top of the first.
    OcrLayer,
}

/// One of the nine conventional positions for a page label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfPageTextPosition {
    TopLeft,
    TopCenter,
    TopRight,
    CenterLeft,
    Center,
    CenterRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PdfTextWatermarkOptions {
    pub page_indices: Vec<u32>,
    pub text: String,
    pub font_name: Option<String>,
    pub font_size: f64,
    pub color: PdfCanvasColor,
    pub opacity: f64,
    pub rotation_degrees: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PdfImageWatermarkOptions {
    pub page_indices: Vec<u32>,
    pub bytes: Vec<u8>,
    /// Fraction of the displayed page width occupied before aspect fitting.
    pub width_fraction: f64,
    pub opacity: f64,
    pub rotation_degrees: f64,
}

/// Three independently aligned fields in a header or footer row.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PdfHeaderFooterRow {
    pub left: Option<String>,
    pub center: Option<String>,
    pub right: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PdfHeaderFooterOptions {
    pub page_indices: Vec<u32>,
    pub header: PdfHeaderFooterRow,
    pub footer: PdfHeaderFooterRow,
    pub font_name: Option<String>,
    pub font_size: f64,
    pub color: PdfCanvasColor,
    pub opacity: f64,
    pub margin: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PdfPageNumberOptions {
    pub page_indices: Vec<u32>,
    pub start_number: u64,
    pub prefix: String,
    pub suffix: String,
    /// Zero means ordinary page numbers. A positive value produces a
    /// zero-padded Bates sequence and must be wide enough for every number.
    pub zero_pad: u32,
    pub position: PdfPageTextPosition,
    pub font_name: Option<String>,
    pub font_size: f64,
    pub color: PdfCanvasColor,
    pub opacity: f64,
    pub margin: f64,
}

impl PdfCanvasBlendMode {
    pub(crate) fn pdf_name(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Multiply => "Multiply",
            Self::Screen => "Screen",
            Self::Overlay => "Overlay",
            Self::Darken => "Darken",
            Self::Lighten => "Lighten",
            Self::ColorDodge => "ColorDodge",
            Self::ColorBurn => "ColorBurn",
            Self::HardLight => "HardLight",
            Self::SoftLight => "SoftLight",
            Self::Difference => "Difference",
            Self::Exclusion => "Exclusion",
            Self::Hue => "Hue",
            Self::Saturation => "Saturation",
            Self::Color => "Color",
            Self::Luminosity => "Luminosity",
        }
    }

    fn from_pdf_name(name: &str) -> Option<Self> {
        Some(match name {
            "Normal" | "Compatible" => Self::Normal,
            "Multiply" => Self::Multiply,
            "Screen" => Self::Screen,
            "Overlay" => Self::Overlay,
            "Darken" => Self::Darken,
            "Lighten" => Self::Lighten,
            "ColorDodge" => Self::ColorDodge,
            "ColorBurn" => Self::ColorBurn,
            "HardLight" => Self::HardLight,
            "SoftLight" => Self::SoftLight,
            "Difference" => Self::Difference,
            "Exclusion" => Self::Exclusion,
            "Hue" => Self::Hue,
            "Saturation" => Self::Saturation,
            "Color" => Self::Color,
            "Luminosity" => Self::Luminosity,
            _ => return None,
        })
    }
}

/// Where selecting a PDF link goes.
///
/// A page target is kept by page index inside the canvas. Page operations
/// update those indices together with the page list, so a link continues to
/// name the same page after an insertion or reorder rather than silently
/// jumping somewhere else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PdfCanvasLinkTarget {
    Url(String),
    Page {
        page_index: u32,
    },
    /// A destination stored in the document catalogue rather than directly in
    /// the annotation. Named destinations are modelled by the navigation layer
    /// and links may point at them without expanding them into a page array.
    Named(String),
}

/// One object on a fixed-layout page.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfCanvasElement {
    pub id: u32,
    pub page_index: u32,
    pub kind: PdfCanvasElementKind,
    pub origin: PdfCanvasElementOrigin,
    pub bounds: PdfCanvasBounds,
    /// Clockwise degrees in display space.
    pub rotation_degrees: f64,
    pub z_index: i32,
    pub locked: bool,
    /// Editor group membership. PDF has no native movable group primitive, so
    /// Titan persists this as ignorable marked-content/annotation metadata.
    pub group_id: Option<u32>,
    /// Document-wide role retained as ignorable marked-content metadata.
    pub decoration_kind: Option<PdfDocumentDecorationKind>,
    /// True for a background that must be emitted before the source page
    /// program, rather than in the ordinary overlay additions.
    pub underlay: bool,
    pub text: Option<String>,
    /// Exact OCR separators stay out of the visual word box. This preserves
    /// punctuation/spacing in the searchable model without squeezing a
    /// trailing space into the preceding word's fitted bounds.
    pub(crate) text_prefix: String,
    pub(crate) text_suffix: String,
    pub font_name: Option<String>,
    pub font_size: Option<f64>,
    /// Explicit non-stroking colour for text and the source colour of a solid
    /// page background. `None` means the ordinary black text default.
    pub color: Option<PdfCanvasColor>,
    pub invisible: bool,
    pub confidence: Option<f64>,
    pub language: Option<String>,
    pub block_index: Option<u32>,
    pub line_index: Option<u32>,
    pub word_index: Option<u32>,
    pub resource_name: Option<String>,
    pub annotation_kind: Option<String>,
    /// The action carried by a `/Link` annotation. `None` for non-links and
    /// for a foreign link action Titan does not understand; the latter still
    /// moves and deletes without its opaque action being disturbed.
    pub link_target: Option<PdfCanvasLinkTarget>,
    /// True only after the user explicitly replaces the action. Page-list
    /// edits remap the exposed index without setting this, so a foreign `/XYZ`
    /// destination retains its zoom and coordinates when its page moves.
    pub(crate) link_target_modified: bool,
    /// The mark itself, for an annotation Titan made. `None` for every other
    /// kind of object, and for an annotation read from the file: that one is
    /// already written and is edited in place rather than redrawn.
    pub(crate) annotation: Option<CanvasAnnotation>,
    /// Where an annotation read from the file sits in its page's `/Annots`, so
    /// a move or a deletion can find the entry to rewrite.
    pub(crate) annotation_index: Option<u32>,
    /// The mark this one answers, by element id. What makes a comment thread a
    /// thread rather than a pile of notes in the same place.
    pub reply_to: Option<u32>,
    /// How a mark that came with the file is drawn, read from its own keys.
    ///
    /// Held so a UI can show the colour of a highlight it did not make, and so
    /// restyling one starts from what it already is rather than from nothing.
    /// `None` for everything that is not an annotation; Titan's own marks carry
    /// their style inside `annotation` instead: read both through
    /// [`Self::annotation_style`].
    pub(crate) source_style: Option<PdfAnnotationStyle>,
    /// The same mark read back into Titan's own model, when its kind is one
    /// Titan can draw.
    ///
    /// Restyling needs this: a mark's colour lives in its dictionary *and* in a
    /// picture Titan did not draw, and every reader shows the picture, so
    /// changing the colour means drawing the mark again, which means knowing
    /// its shape. Worked out once when the file opens rather than by reparsing
    /// the document later, because the alternative is keeping a second copy of
    /// every byte of the file for a session against the chance that one
    /// highlight is recoloured. `None` for a kind whose picture cannot be
    /// redrawn: a stamp's picture is a picture, and nothing in the dictionary
    /// says what it was.
    pub(crate) source_annotation: Option<Box<CanvasAnnotation>>,
    pub(crate) image: Option<CanvasImage>,
    /// Source window and clipping retained as editor metadata in the content
    /// stream, so a save/reopen does not turn a crop back into an oversized
    /// selection around the hidden pixels.
    pub image_crop: Option<PdfCanvasImageCrop>,
    pub image_mask: Option<PdfCanvasImageMask>,
    /// Non-stroking alpha and blend used when this object is drawn. These are
    /// currently editable for images; exposing them on the element also gives
    /// the renderer the exact state it needs without a second parse.
    pub opacity: f64,
    pub blend_mode: PdfCanvasBlendMode,
    /// The optional-content groups that decide whether this element is painted,
    /// taken from the innermost `/OC` marked-content scope enclosing it.
    ///
    /// Empty when the page draws the element unconditionally, which is the
    /// common case. The ids are the ones the structure editor's `layers()`
    /// reports, so a canvas can join an element straight to the layer a UI
    /// lists: the layer *membership* ids cannot be joined this way, because
    /// they address structure-editor sessions rather than canvas elements.
    ///
    /// More than one id means the scope names an `/OCMD` that gathers several
    /// groups under one visibility policy.
    pub layer_ids: Vec<u32>,
    /// The innermost enclosing scope's layer name, for a UI that labels an
    /// element with the layer it belongs to. `None` when nothing encloses it,
    /// and when an `/OCMD` gathers groups that do not share a single name.
    pub layer_name: Option<String>,
    /// True when the file's default configuration does not paint this element.
    ///
    /// A renderer that ignores this draws content the document says to hide.
    /// It is an OR over every enclosing scope, not just the innermost one:
    /// nesting hides content as soon as any one level is off.
    pub layer_hidden: bool,
    /// The path this element draws, in display coordinates and drawing order.
    ///
    /// Empty for everything that is not a `VectorPath`. `bounds` is only the
    /// box around these points, which is enough to select a shape and not
    /// enough to draw one: a canvas that has only the box can render a
    /// rectangle where a diagonal line belongs.
    ///
    /// Curve operators (`c`, `v`, `y`) contribute their control points as
    /// vertices rather than real cubic segments. That is exact for a bounding
    /// box and an approximation for drawing: a curve renders as the polyline
    /// through its control points. Emitting true segments needs a segment type
    /// on each point, which is a wider change than this row.
    pub path_points: Vec<PdfCanvasPoint>,
    /// How the path is painted, when this element is a `VectorPath`.
    pub path_paint: Option<PdfCanvasPathPaint>,
    /// The innermost clipping path in force when this element was drawn, in
    /// display coordinates. Empty when nothing clips it.
    ///
    /// PDF *intersects* nested clips, and this reports only the innermost
    /// shape, so a renderer that honours this alone can show content an outer
    /// clip would have removed. `clip_bounds` is the true intersection of every
    /// clip in force, which makes the common rectangular case exact and gives
    /// a correct culling box in every case.
    pub clip_points: Vec<PdfCanvasPoint>,
    /// The intersection of every clipping path in force, as a box. `None` when
    /// the element is unclipped.
    pub clip_bounds: Option<PdfCanvasBounds>,
    /// Freehand strokes, for an object the user drew rather than placed.
    pub(crate) ink: Option<CanvasInk>,
    /// The literal `BI … ID … EI` bytes, for an image written *inline* in the
    /// page's drawing program rather than stored as a reusable object.
    ///
    /// Such an image has no resource to point a second `Do` at, which is why
    /// copying one used to be refused. Keeping the original run lets a copy be
    /// drawn by re-emitting it under a new placement: byte-for-byte the same
    /// picture, with no decoding step to get wrong. Shared rather than cloned:
    /// elements are cloned into undo history on every edit, and an inline image
    /// is pixels.
    pub(crate) inline_image: Option<Arc<Vec<u8>>>,
    /// Axis-aligned source geometry can be reconstructed from `bounds`.
    /// Rotated/sheared XObjects need their full affine quad before safe
    /// duplication or selection-box transforms are possible.
    pub(crate) source_axis_aligned: bool,
    /// The object's four corners in display space, in drawing order.
    ///
    /// `bounds` is the axis-aligned box around this, which is all a rectangular
    /// object needs, but a rotated or sheared image is not its bounding box,
    /// and reconstructing one from the box plus an angle cannot express shear
    /// at all. Kept so a selection can be drawn on the real shape, and so the
    /// transform work has the geometry it needs rather than having to re-derive
    /// it from the content stream.
    ///
    /// `None` for objects whose geometry is already fully described by
    /// `bounds`, such as text runs and annotations.
    pub source_quad: Option<Vec<PdfCanvasPoint>>,
    /// Content-stream source for append-only editing. OCR/user objects have no
    /// source because they are emitted as new drawing operations.
    pub source_operation: Option<u32>,
    pub source_string: Option<u32>,
    /// Which stream `source_operation` indexes into: `None` for the page's own
    /// content, `Some(id)` for a Form XObject drawn exactly once in the
    /// document. A form drawn in several places has no addressable source at
    /// all, because rewriting its bytes would change every other use.
    pub(crate) source_stream: Option<ObjectId>,
    /// How far this run's glyphs lean, as the tangent of the slant.
    ///
    /// A producer with no italic face slants an upright one instead, so this
    /// is the only record that a sentence was italic. Rewriting a block keeps
    /// it, and everything Titan draws itself leaves it at zero.
    pub(crate) skew: f64,
    /// How much heavier than its face this run is drawn: the width, in points,
    /// of a stroke in the fill's colour round its glyphs. Set only to match
    /// type printed heavier than any face at hand; everything else is zero.
    pub(crate) embolden: f64,
    /// Everything else about how a run of text is drawn. Default for every
    /// other kind of object.
    pub text_style: PdfTextRunStyle,
}

/// How a run of text is drawn beyond its font, size, fill, lean and weight:
/// what a rewrite has to give anything typed in its place, or the new text
/// comes out looking like different type.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfTextRunStyle {
    /// The font's name across the whole document: see
    /// [`super::text::font_key`]. A resource name is only a name inside one
    /// stream, and text in a form names its fonts in the form's resources.
    pub font_key: Option<String>,
    /// Extra space after every glyph, in points: `Tc`, or the even gap a
    /// producer placed each letter with.
    pub letter_spacing: f64,
    /// Extra space after every space, in points (`Tw`).
    pub word_spacing: f64,
    /// How much wider than its font draws it the run is set (`Tz`): 1 is as
    /// drawn, below 1 condensed.
    pub horizontal_scale: f64,
    /// How far above the line's baseline the run sits, in points; negative is
    /// below. A superscript or a subscript.
    pub rise: f64,
    /// The text render mode (`Tr`): 0 fill, 1 outline, 2 fill and outline,
    /// 3 nothing; 4–7 are the same and also clip.
    pub render_mode: u8,
    /// The colour and width, in points, an outlining render mode strokes with.
    pub stroke_color: Option<PdfCanvasColor>,
    pub stroke_width: f64,
    /// A line drawn under the run, and one struck through it.
    pub underline: Option<PdfTextLine>,
    pub strikethrough: Option<PdfTextLine>,
    /// The tagged-document element the run belongs to; see
    /// [`super::text::TextItem::structure`].
    pub(crate) structure: Option<String>,
    /// The run starts a line at its text box's own origin; see
    /// [`super::text::TextItem::anchored`].
    pub(crate) anchored: bool,
}

impl Default for PdfTextRunStyle {
    fn default() -> Self {
        PdfTextRunStyle {
            font_key: None,
            letter_spacing: 0.0,
            word_spacing: 0.0,
            horizontal_scale: 1.0,
            rise: 0.0,
            render_mode: 0,
            stroke_color: None,
            stroke_width: 0.0,
            underline: None,
            strikethrough: None,
            structure: None,
            anchored: false,
        }
    }
}

/// What a face says about itself, as a rewrite and an editor need it.
#[derive(Debug, Clone, PartialEq)]
struct FaceFacts {
    key: Option<String>,
    family: Option<String>,
    weight: u16,
    italic: bool,
    serif: bool,
    monospace: bool,
}

/// A family name as two fonts of one family both spell it: `Open Sans`,
/// `OpenSans` and `open sans` are one family.
fn normalized_family(family: &str) -> String {
    family
        .chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Where a face an editor can set text in comes from.
///
/// Ordered as a font list should read: the document's own fonts first, because
/// text set in one of them matches the page it is on, then the faces every
/// reader supplies, then whatever the host registered, then the open font
/// library's families.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PdfFontSource {
    Document,
    Standard,
    Registered,
    /// A family of the open font library ([`super::library`]): fetched the
    /// first time text is set in it.
    Library,
}

/// A family text can be set in: see [`PdfCanvas::available_fonts`].
#[derive(Debug, Clone, PartialEq)]
pub struct PdfFontChoice {
    /// The name to pass as [`super::blocks::PdfTextFormat::font_family`].
    pub family: String,
    pub source: PdfFontSource,
    /// Whether the family has a real bold or italic face here. Where it does
    /// not, asking for one still works: the weight or the slant is drawn on.
    pub has_bold: bool,
    pub has_italic: bool,
    /// The kind of face, for a library family: "Sans Serif", "Serif",
    /// "Display", "Handwriting" or "Monospace".
    pub category: Option<String>,
    /// A library family none of whose faces has been fetched yet: setting text
    /// in it fetches one first.
    pub needs_download: bool,
}

/// A font program a document embeds, as [`PdfCanvas::document_font_program`]
/// gives it.
#[derive(Debug, Clone, PartialEq)]
pub struct DocumentFontProgram {
    pub bytes: Vec<u8>,
    pub family: Option<String>,
    pub weight: u16,
    pub italic: bool,
}

/// A line drawn with a run of text: an underline, or a line through it.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfTextLine {
    /// How far the line's centre sits below the baseline, in points; negative
    /// is above it, as a line through the text is.
    pub offset: f64,
    /// How thick the line is, in points.
    pub thickness: f64,
    /// Its colour; `None` when it is drawn in a colour that is not RGB.
    pub color: Option<PdfCanvasColor>,
}

/// One page in the editable canvas.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfCanvasPage {
    pub index: u32,
    pub width: f64,
    pub height: f64,
    pub rotate: i32,
    pub needs_ocr: bool,
    pub ocr_complete: bool,
    pub mode: PdfCanvasPageMode,
    /// UTF-16 range occupied by the page in the document text view.
    pub text_start: u32,
    pub text_end: u32,
    pub elements: Vec<PdfCanvasElement>,
    text: String,
    pub(crate) source_id: Option<ObjectId>,
    /// Point lookup, built on first use. See [`ElementIndexCache`].
    element_index: ElementIndexCache,
    /// Why this page's content cannot be replaced at all, worked out once when
    /// the file opened.
    ///
    /// A page written *directly* into `/Kids` has no object of its own, so
    /// there is nothing for an incremental update to replace. Deciding at open
    /// time lets every edit on such a page be refused as the user makes it,
    /// rather than accepted and then rejected by the save.
    pub(crate) content_refusal: Option<String>,
    /// Whether this page carries entries that may address another page, which
    /// is what stops a *different* page being deleted while this one survives.
    pub(crate) may_target_other_pages: bool,
    /// Why this page cannot be resized, worked out once when the file opened.
    ///
    /// A resize depends on things outside the page: the catalogue's
    /// destinations, other pages' annotations, which the canvas does not
    /// carry. Deciding at open time lets the resize be refused as the user asks
    /// for it, instead of being accepted and then rejected by the save.
    pub(crate) resize_refusal: Option<String>,
    /// Why nothing at all can be written to this page, if nothing can.
    ///
    /// Separate from `content_refusal` because marking a page up does not touch
    /// its drawing program: an annotation only needs the page *dictionary* to
    /// be replaceable, which is why a page carrying `/PieceInfo` can still be
    /// highlighted.
    pub(crate) annotation_refusal: Option<String>,
    /// The frames of the text blocks Titan has rewritten on this page, keyed
    /// by the `block_index` their runs carry. See
    /// [`super::blocks::PdfTextFrame`].
    pub(crate) text_frames: BTreeMap<u32, super::blocks::PdfTextFrame>,
}

impl PdfCanvasPage {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn hit_test(&self, point: PdfCanvasPoint) -> Vec<&PdfCanvasElement> {
        let mut hits: Vec<&PdfCanvasElement> = self
            .candidates(point)
            .into_iter()
            .filter(|element| element.bounds.contains(point))
            .collect();
        hits.sort_by_key(|element| std::cmp::Reverse(element.z_index));
        hits
    }

    /// The objects worth testing at a point, through the index when it pays.
    ///
    /// Below the threshold a scan beats building and consulting a grid, and the
    /// index is never built at all: most pages are born-digital and small.
    fn candidates(&self, point: PdfCanvasPoint) -> Vec<&PdfCanvasElement> {
        const INDEX_THRESHOLD: usize = 512;
        if self.elements.len() < INDEX_THRESHOLD {
            return self.elements.iter().collect();
        }
        let mut cache = self.element_index.0.borrow_mut();
        let index = cache.get_or_insert_with(|| {
            ElementIndex::build(&self.elements, self.width.max(1.0), self.height.max(1.0))
        });
        index
            .candidates(point)
            .into_iter()
            .filter_map(|position| self.elements.get(position as usize))
            .collect()
    }

    /// Drop the index because this page's objects changed in place.
    ///
    /// Only needed for mutation *within* a page. Anything that replaces, moves
    /// or restores whole pages goes through `Clone`, which starts a fresh empty
    /// cache on its own.
    fn invalidate_index(&mut self) {
        self.element_index.0.replace(None);
    }

    /// This page with other objects on it and other frames, `width` by
    /// `height`: a view of it, such as the one text set at an angle is read
    /// in, without copying every object only to replace it.
    pub(crate) fn view_of(
        &self,
        width: f64,
        height: f64,
        elements: Vec<PdfCanvasElement>,
        text_frames: BTreeMap<u32, super::blocks::PdfTextFrame>,
    ) -> PdfCanvasPage {
        PdfCanvasPage {
            index: self.index,
            width,
            height,
            rotate: self.rotate,
            needs_ocr: self.needs_ocr,
            ocr_complete: self.ocr_complete,
            mode: self.mode,
            text_start: self.text_start,
            text_end: self.text_end,
            elements,
            text: self.text.clone(),
            source_id: self.source_id,
            element_index: ElementIndexCache::default(),
            content_refusal: self.content_refusal.clone(),
            may_target_other_pages: self.may_target_other_pages,
            resize_refusal: self.resize_refusal.clone(),
            annotation_refusal: self.annotation_refusal.clone(),
            text_frames,
        }
    }

    /// The objects overlapping `viewport`, one window at a time.
    ///
    /// A scanned page can carry hundreds of thousands of recognised words, and
    /// handing all of them across the bridge to draw one screenful is both a
    /// large copy and a large allocation on the Dart side. The caller asks for
    /// the region it is about to paint and pages through the result.
    ///
    /// Ordered by `z_index` so a caller drawing them in sequence gets the same
    /// stacking the page has, and so successive windows do not interleave.
    pub fn elements_in(
        &self,
        viewport: PdfCanvasBounds,
        offset: u32,
        limit: u32,
    ) -> Vec<&PdfCanvasElement> {
        let mut visible: Vec<&PdfCanvasElement> = self
            .elements
            .iter()
            .filter(|element| element.bounds.intersects(viewport))
            .collect();
        visible.sort_by_key(|element| (element.z_index, element.id));
        visible
            .into_iter()
            .skip(offset as usize)
            .take(limit as usize)
            .collect()
    }

    /// How many objects overlap `viewport`, so a caller can size its paging.
    pub fn count_elements_in(&self, viewport: PdfCanvasBounds) -> u32 {
        self.elements
            .iter()
            .filter(|element| element.bounds.intersects(viewport))
            .count()
            .try_into()
            .unwrap_or(u32::MAX)
    }

    /// As [`Self::file_local_eq`], but blind to a turn.
    ///
    /// A quarter turn also swaps the page's width and height, so those are
    /// compared as a pair either way round. Used to tell "only turned" from
    /// "turned *and* something else", because the first needs no content
    /// rewrite and the second does.
    pub(crate) fn file_local_eq_ignoring_rotation(&self, other: &Self) -> bool {
        let same_shape = (self.width == other.width && self.height == other.height)
            || (self.width == other.height && self.height == other.width);
        let mut probe = other.clone();
        probe.width = self.width;
        probe.height = self.height;
        probe.rotate = self.rotate;
        same_shape && self.file_local_eq(&probe)
    }

    pub(crate) fn file_local_eq(&self, other: &Self) -> bool {
        self.page_shape_eq(other)
            && self.elements.len() == other.elements.len()
            && self
                .elements
                .iter()
                .zip(&other.elements)
                .all(|(left, right)| element_file_eq(left, right))
    }

    /// As [`Self::file_local_eq`], but blind to the marks on the page.
    ///
    /// An annotation is a separate object in `/Annots`, not part of the page's
    /// drawing program. Telling "only marked up" from "marked up *and* edited"
    /// is what lets the first skip the content rewrite, and so happen on a
    /// page whose content Titan refuses to replace.
    pub(crate) fn file_local_eq_ignoring_annotations(&self, other: &Self) -> bool {
        if !self.page_shape_eq(other) {
            return false;
        }
        fn drawn(page: &PdfCanvasPage) -> Vec<&PdfCanvasElement> {
            page.elements
                .iter()
                .filter(|element| element.kind != PdfCanvasElementKind::Annotation)
                .collect()
        }
        let (left, right) = (drawn(self), drawn(other));
        left.len() == right.len()
            && left
                .iter()
                .zip(&right)
                .all(|(left, right)| element_file_eq(left, right))
    }

    fn page_shape_eq(&self, other: &Self) -> bool {
        self.width == other.width
            && self.height == other.height
            && self.rotate == other.rotate
            && self.mode == other.mode
            && self.source_id == other.source_id
    }
}

/// Whether two objects would be written to the file identically.
///
/// The fields left out are the ones that live only in the session: which page
/// the object is on is recomputed, `locked` is a UI state, and OCR's confidence
/// and language never reach the page.
fn element_file_eq(left: &PdfCanvasElement, right: &PdfCanvasElement) -> bool {
    let mut left = left.clone();
    let mut right = right.clone();
    if !left.link_target_modified && !right.link_target_modified {
        // A page-list edit remaps the UI-facing index while the source
        // destination continues to point at the same page object. Treating
        // that as an annotation edit would normalize a foreign `/XYZ` view to
        // `/Fit` and throw away its coordinates.
        right.link_target = left.link_target.clone();
    }
    left.page_index = 0;
    right.page_index = 0;
    left.locked = false;
    right.locked = false;
    left.confidence = None;
    right.confidence = None;
    left.language = None;
    right.language = None;
    left == right
}

/// OCR work Rust has authorized for one page.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfOcrPagePlan {
    pub page_index: u32,
    pub width_points: f64,
    pub height_points: f64,
    pub rotate: i32,
}

/// A plan is tied to a document revision so a slow native result cannot land
/// on a page the user changed while recognition was running.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfOcrPlan {
    pub document_revision: u64,
    pub source_fingerprint: String,
    pub pages: Vec<PdfOcrPagePlan>,
}

/// A box normalized to the rendered page, with a top-left origin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PdfOcrBox {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PdfOcrWord {
    pub text: String,
    pub bounds: PdfOcrBox,
    pub confidence: Option<f64>,
    pub language: Option<String>,
    pub rotation_degrees: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PdfOcrLine {
    pub text: String,
    pub bounds: PdfOcrBox,
    pub confidence: Option<f64>,
    pub language: Option<String>,
    pub rotation_degrees: Option<f64>,
    pub words: Vec<PdfOcrWord>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PdfOcrBlock {
    pub bounds: PdfOcrBox,
    pub lines: Vec<PdfOcrLine>,
}

/// Recognition for one rendered page. Pixel dimensions are validated against
/// the PDF page aspect ratio before any coordinates enter the model.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfOcrPageResult {
    pub page_index: u32,
    pub image_width: u32,
    pub image_height: u32,
    pub engine: String,
    pub script: Option<String>,
    pub blocks: Vec<PdfOcrBlock>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PdfOcrApplyOutcome {
    pub pages_applied: u32,
    pub words_added: u32,
    pub remaining_pages: u32,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PdfCanvasEditOutcome {
    pub element: Option<PdfCanvasElement>,
    pub page_index: u32,
    /// How the document's text changed, as a UTF-16 splice.
    ///
    /// `None` means the caller has to re-read the text: the change was
    /// structural, a page added, removed or reordered, and every offset after
    /// it moved. That is the rare case; the common one is a keystroke, and
    /// sending the whole document back for each of those copies the entire
    /// text on the synchronous path that §2.6 exists to keep fast.
    pub text_patch: Option<PdfCanvasTextPatch>,
    pub can_undo: bool,
    pub can_redo: bool,
}

/// One atomic operation over several selected objects.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfCanvasBatchEditOutcome {
    pub elements: Vec<PdfCanvasElement>,
    pub page_index: u32,
    pub text_patch: Option<PdfCanvasTextPatch>,
    pub can_undo: bool,
    pub can_redo: bool,
    /// Actual translation after snapping. Zero for non-snap operations.
    pub applied_delta_x: f64,
    pub applied_delta_y: f64,
    /// The page/object guide selected for each axis, when one was close enough.
    pub vertical_guide: Option<f64>,
    pub horizontal_guide: Option<f64>,
}

/// One atomic edit whose affected objects may span several pages.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfDocumentEditOutcome {
    pub elements: Vec<PdfCanvasElement>,
    pub page_indices: Vec<u32>,
    pub text_patch: Option<PdfCanvasTextPatch>,
    pub can_undo: bool,
    pub can_redo: bool,
}

/// Replace `[start, end)` of the document text with `replacement`.
///
/// Offsets are UTF-16 code units, like every offset that crosses the bridge.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfCanvasTextPatch {
    pub start: u32,
    pub end: u32,
    pub replacement: String,
}

/// The editable, positioned representation associated with one open PDF.
#[derive(Debug, Clone)]
pub struct PdfCanvas {
    pages: Vec<PdfCanvasPage>,
    base_pages: Vec<PdfCanvasPage>,
    navigation: PdfNavigation,
    base_navigation: PdfNavigation,
    next_element_id: u32,
    next_group_id: u32,
    undo: Vec<CanvasHistoryEntry>,
    redo: Vec<CanvasHistoryEntry>,
    mutation_epoch: u64,
    file_epoch: u64,
    file_change_depth: u64,
    source_fingerprint: String,
    /// The fonts for text neither the document's own fonts nor the standard-14
    /// faces can draw: any registered with this document, then the device's.
    ///
    /// Held per document because a font registered for one document belongs
    /// to it: its licence travels inside that file, not every file.
    fonts: FontSet,
    /// Every font the document's text is drawn with, by font key: see
    /// [`super::text::font_key`], whether the page draws it or a form does.
    ///
    /// A run drawn with the document's own font is drawn with *that* font, and
    /// PDF fonts are usually subsets holding only the characters the document
    /// already used. Without this the canvas cannot tell whether a typed
    /// character can be drawn, so it accepts the edit and the save refuses it
    /// afterwards; nor what the face is, so a rewrite could not keep it.
    /// Held on the canvas rather than the page because pages are cloned into
    /// undo history and this is not part of a page's identity.
    source_fonts: HashMap<String, super::font::Font>,
    /// Why no edit to this file can be saved, if none can. Worked out once when
    /// the file opened; see `edit::document_edit_refusal`.
    document_refusal: Option<String>,
    /// Why the page tree cannot be added to, deleted from or reordered.
    restructure_refusal: Option<String>,
    /// Why no page can be deleted, from the catalogue alone. The rest of the
    /// deletion rule depends on which page goes, so it lives on the pages.
    delete_refusal: Option<String>,
    /// What the document is to say about itself once saved: title, author and
    /// the rest, as every change asked for so far, merged; `None` when
    /// nothing was asked. Part of the canvas state, so undo takes it back.
    metadata: Option<super::metadata::PdfInfoEdit>,
}

/// `later` over `earlier`, field by field: a field the later change leaves
/// alone keeps what the earlier one asked for. A custom key set twice keeps
/// its later value; the modification date is stamped if either asked.
fn merge_metadata(
    earlier: super::metadata::PdfInfoEdit,
    later: super::metadata::PdfInfoEdit,
) -> super::metadata::PdfInfoEdit {
    let mut custom: Vec<(String, String)> = earlier
        .custom
        .into_iter()
        .filter(|(key, _)| !later.custom.iter().any(|(again, _)| again == key))
        .collect();
    custom.extend(later.custom);
    super::metadata::PdfInfoEdit {
        title: later.title.or(earlier.title),
        author: later.author.or(earlier.author),
        subject: later.subject.or(earlier.subject),
        keywords: later.keywords.or(earlier.keywords),
        creator: later.creator.or(earlier.creator),
        producer: later.producer.or(earlier.producer),
        custom,
        touch_modified: earlier.touch_modified || later.touch_modified,
    }
}

/// A lazily built lookup from a point to the objects under it.
///
/// A scanned page can carry hundreds of thousands of recognised words, and a
/// tap should not scan all of them. Objects are bucketed into a uniform grid;
/// a query looks in one cell.
///
/// Anything covering a large part of the page: a full-page background image:
/// goes in `oversized` instead of being written into every cell it touches,
/// which would cost more memory than the scan it replaces.
#[derive(Debug)]
struct ElementIndex {
    cell: f64,
    columns: usize,
    rows: usize,
    cells: Vec<Vec<u32>>,
    oversized: Vec<u32>,
}

/// The most cells one object may occupy before it is treated as oversized.
const MAX_CELLS_PER_ELEMENT: usize = 16;

impl ElementIndex {
    fn build(elements: &[PdfCanvasElement], width: f64, height: f64) -> Self {
        // Aim for a few elements per cell, bounded so a huge page does not
        // allocate a huge grid and a tiny one does not allocate a pointless one.
        let target = (elements.len() as f64).sqrt().max(1.0);
        let cell = (width.max(height) / target).clamp(4.0, 512.0);
        let columns = ((width / cell).ceil() as usize).clamp(1, 4096);
        let rows = ((height / cell).ceil() as usize).clamp(1, 4096);

        let mut index = ElementIndex {
            cell,
            columns,
            rows,
            cells: vec![Vec::new(); columns * rows],
            oversized: Vec::new(),
        };
        for (position, element) in elements.iter().enumerate() {
            let position = position as u32;
            let Some((left, top, right, bottom)) = index.span(element.bounds) else {
                index.oversized.push(position);
                continue;
            };
            let covered = (right - left + 1) * (bottom - top + 1);
            if covered > MAX_CELLS_PER_ELEMENT {
                index.oversized.push(position);
                continue;
            }
            for row in top..=bottom {
                for column in left..=right {
                    index.cells[row * index.columns + column].push(position);
                }
            }
        }
        index
    }

    /// The grid cells a rectangle covers, clamped to the page.
    fn span(&self, bounds: PdfCanvasBounds) -> Option<(usize, usize, usize, usize)> {
        if !bounds.left.is_finite()
            || !bounds.top.is_finite()
            || !bounds.width.is_finite()
            || !bounds.height.is_finite()
        {
            return None;
        }
        let clamp_column = |value: f64| {
            (value / self.cell)
                .floor()
                .clamp(0.0, self.columns as f64 - 1.0) as usize
        };
        let clamp_row = |value: f64| {
            (value / self.cell)
                .floor()
                .clamp(0.0, self.rows as f64 - 1.0) as usize
        };
        Some((
            clamp_column(bounds.left),
            clamp_row(bounds.top),
            clamp_column(bounds.right()),
            clamp_row(bounds.bottom()),
        ))
    }

    /// Candidate element positions at a point. Still needs an exact test: a
    /// cell is a bucket, not a hit.
    fn candidates(&self, point: PdfCanvasPoint) -> Vec<u32> {
        let mut out = self.oversized.clone();
        if point.x.is_finite() && point.y.is_finite() {
            let column = (point.x / self.cell).floor();
            let row = (point.y / self.cell).floor();
            if column >= 0.0
                && row >= 0.0
                && (column as usize) < self.columns
                && (row as usize) < self.rows
            {
                out.extend_from_slice(&self.cells[row as usize * self.columns + column as usize]);
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }
}

/// The index, held so it survives between queries but never between pages.
///
/// `Clone` deliberately produces an *empty* cache rather than copying: pages
/// are cloned wholesale into undo history and into checkpoints, and an index
/// carried along with one of those copies could outlive the geometry it
/// describes. Starting empty makes every page-list operation: insert, remove,
/// reorder, restore: correct without any invalidation call.
#[derive(Default)]
struct ElementIndexCache(std::cell::RefCell<Option<ElementIndex>>);

impl Clone for ElementIndexCache {
    fn clone(&self) -> Self {
        Self::default()
    }
}

/// Not part of a page's identity: two pages with the same objects are equal
/// whether or not either has happened to build its index.
impl PartialEq for ElementIndexCache {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl std::fmt::Debug for ElementIndexCache {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("ElementIndexCache")
    }
}

/// Canvas state captured before a fallible operation.
///
/// The undo and redo stacks are held as *depths* rather than copies: a stack of
/// up to a thousand entries cloned on every keystroke would be its own problem
/// on a phone, and rolling back only ever needs to drop what was added.
pub(crate) struct CanvasCheckpoint {
    pages: Vec<PdfCanvasPage>,
    navigation: PdfNavigation,
    metadata: Option<super::metadata::PdfInfoEdit>,
    next_element_id: u32,
    next_group_id: u32,
    undo_depth: usize,
    redo_depth: usize,
    mutation_epoch: u64,
    file_epoch: u64,
    file_change_depth: u64,
}

impl CanvasCheckpoint {
    /// The pages as they were before the operation, for computing what changed.
    pub(crate) fn pages(&self) -> &[PdfCanvasPage] {
        &self.pages
    }
}

/// Which font a piece of added text will be drawn with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TextFontChoice {
    /// Standard-14 Helvetica, WinAnsi encoded. No font program is embedded.
    Standard,
    /// A registered or installed font, embedded as a subset and glyph-indexed.
    Embedded,
}

#[derive(Debug, Clone)]
enum CanvasChange {
    Element {
        page_index: u32,
        before: Box<Option<(usize, PdfCanvasElement)>>,
        after: Box<Option<(usize, PdfCanvasElement)>>,
    },
    State {
        before: Box<CanvasState>,
        after: Box<CanvasState>,
    },
}

#[derive(Debug, Clone, PartialEq)]
struct CanvasState {
    pages: Vec<PdfCanvasPage>,
    navigation: PdfNavigation,
    metadata: Option<super::metadata::PdfInfoEdit>,
}

#[derive(Debug, Clone)]
struct CanvasHistoryEntry {
    change: CanvasChange,
    affects_file: bool,
    /// Roughly how much heap this entry holds, so the stack can be bounded by
    /// memory rather than only by entry count. Measured once at record time:
    /// the change is immutable afterwards, and re-walking it on every push
    /// would make recording cost more than the edit.
    cost: usize,
}

impl CanvasChange {
    /// A rough heap footprint, in bytes.
    ///
    /// Deliberately an estimate. It only has to be proportional to the real
    /// cost so that a few huge structural entries are evicted before a great
    /// many small ones: being exact would mean walking every string twice.
    fn heap_cost(&self) -> usize {
        fn element_cost(element: &PdfCanvasElement) -> usize {
            std::mem::size_of::<PdfCanvasElement>()
                + element.text.as_ref().map_or(0, String::len)
                + element.text_prefix.len()
                + element.text_suffix.len()
                + element.font_name.as_ref().map_or(0, String::len)
                + element.resource_name.as_ref().map_or(0, String::len)
                + element.link_target.as_ref().map_or(0, |target| match target {
                    PdfCanvasLinkTarget::Url(value) | PdfCanvasLinkTarget::Named(value) => {
                        value.len()
                    }
                    PdfCanvasLinkTarget::Page { .. } => 0,
                })
                + element.image.as_ref().map_or(0, |image| {
                    image.data.len() + image.alpha.as_ref().map_or(0, |a| a.len())
                })
                // A page's worth of finger-painting is tens of thousands of
                // points. Left uncounted, a stack of drawings passes the entry
                // budget while holding megabytes.
                + element.ink.as_ref().map_or(0, |ink| {
                    ink.strokes.iter().map(Vec::len).sum::<usize>()
                        * std::mem::size_of::<PdfCanvasPoint>()
                })
                + element
                    .annotation
                    .as_ref()
                    .map_or(0, CanvasAnnotation::heap_cost)
                + element.adopted_cost()
        }
        fn page_cost(page: &PdfCanvasPage) -> usize {
            std::mem::size_of::<PdfCanvasPage>()
                + page.text.len()
                + page.elements.iter().map(element_cost).sum::<usize>()
        }
        fn pages_cost(pages: &[PdfCanvasPage]) -> usize {
            pages.iter().map(page_cost).sum()
        }
        fn navigation_cost(navigation: &PdfNavigation) -> usize {
            navigation
                .bookmarks
                .iter()
                .map(|bookmark| {
                    std::mem::size_of::<PdfBookmark>()
                        + bookmark.title.len()
                        + bookmark.target.as_ref().map_or(0, |target| match target {
                            PdfCanvasLinkTarget::Url(value) | PdfCanvasLinkTarget::Named(value) => {
                                value.len()
                            }
                            PdfCanvasLinkTarget::Page { .. } => 0,
                        })
                })
                .sum::<usize>()
                + navigation
                    .named_destinations
                    .iter()
                    .map(|destination| {
                        std::mem::size_of::<PdfNamedDestination>() + destination.name.len()
                    })
                    .sum::<usize>()
        }

        match self {
            CanvasChange::Element { before, after, .. } => {
                let one = |slot: &Option<(usize, PdfCanvasElement)>| {
                    slot.as_ref()
                        .map_or(0, |(_, element)| element_cost(element))
                };
                one(before) + one(after)
            }
            // Both sides are whole page lists, which is what makes these the
            // entries worth evicting first.
            CanvasChange::State { before, after } => {
                pages_cost(&before.pages)
                    + pages_cost(&after.pages)
                    + navigation_cost(&before.navigation)
                    + navigation_cost(&after.navigation)
            }
        }
    }
}

impl PdfCanvas {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        Self::from_bytes_with_password(bytes, "")
    }

    /// Whether the file is damaged and was opened by scanning for its objects,
    /// so nothing can be written back to it until it is repaired
    /// ([`super::optimize::repair_pdf`]).
    pub fn needs_repair(&self) -> bool {
        self.document_refusal.is_some()
    }

    pub fn from_bytes_with_password(bytes: &[u8], password: &str) -> Result<Self> {
        let document = PdfDocument::parse_with_password(bytes, password)?;
        let mut next_element_id = 1u32;
        let mut canvas_pages = Vec::new();
        let mut source_fonts: HashMap<String, super::font::Font> = HashMap::new();
        // Once for the document, not once per page: deciding which forms are
        // shared means walking every page, and doing that per page is
        // quadratic on exactly the long documents that need it least.
        let form_counts = form_use_counts(&document);
        let parsed_pages = pages(&document);
        let page_indices: HashMap<ObjectId, u32> = parsed_pages
            .iter()
            .filter_map(|page| page.id.map(|id| (id, page.index as u32)))
            .collect();
        let navigation = PdfNavigation::read(&document);
        // Also once for the document: /OCProperties is a catalogue key, and
        // every page's `/OC` scopes resolve against the same one.
        let layers = layer_index(&document);

        for page in parsed_pages {
            let extracted = extract_page_text_with_forms(&document, &page, &form_counts);
            let text = extracted.to_text();
            let (elements, text_frames) = page_elements(
                &document,
                &page,
                &extracted,
                &page_indices,
                &layers,
                &mut next_element_id,
            );
            let (width, height) = page.display_size();
            canvas_pages.push(PdfCanvasPage {
                index: page.index as u32,
                width,
                height,
                rotate: page.rotate,
                needs_ocr: extracted.needs_ocr(),
                ocr_complete: false,
                mode: PdfCanvasPageMode::Original,
                text_start: 0,
                text_end: 0,
                elements,
                text,
                source_id: page.id,
                element_index: ElementIndexCache::default(),
                content_refusal: super::edit::page_content_refusal(&page),
                may_target_other_pages: super::edit::page_may_target_other_pages(&document, &page),
                resize_refusal: super::edit::page_resize_refusal(&document, &page),
                annotation_refusal: super::edit::page_dictionary_refusal(&page),
                text_frames,
            });
            for (key, font) in extracted.fonts {
                source_fonts.entry(key).or_insert(font);
            }
        }

        let next_group_id = canvas_pages
            .iter()
            .flat_map(|page| &page.elements)
            .filter_map(|element| element.group_id)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let mut out = Self {
            base_pages: canvas_pages.clone(),
            pages: canvas_pages,
            base_navigation: navigation.clone(),
            navigation,
            next_element_id,
            next_group_id,
            undo: Vec::new(),
            redo: Vec::new(),
            mutation_epoch: 0,
            file_epoch: 0,
            file_change_depth: 0,
            source_fingerprint: crate::core::hash::sha256_hex(bytes),
            fonts: FontSet::new(),
            source_fonts,
            document_refusal: super::edit::document_edit_refusal(&document),
            restructure_refusal: super::edit::page_restructure_refusal(&document),
            delete_refusal: super::edit::page_delete_refusal(&document),
            metadata: None,
        };
        out.recompute_text_ranges()?;
        out.base_pages = out.pages.clone();
        Ok(out)
    }

    pub fn pages(&self) -> &[PdfCanvasPage] {
        &self.pages
    }

    pub fn bookmarks(&self) -> &[PdfBookmark] {
        &self.navigation.bookmarks
    }

    pub fn named_destinations(&self) -> &[PdfNamedDestination] {
        &self.navigation.named_destinations
    }

    pub fn add_bookmark(
        &mut self,
        parent_id: Option<u32>,
        sibling_index: u32,
        title: String,
        target: PdfCanvasLinkTarget,
        open: bool,
    ) -> Result<PdfBookmark> {
        self.validate_navigation_target(&target)?;
        let before = self.state();
        let bookmark =
            self.navigation
                .add_bookmark(parent_id, sibling_index, title, target, open)?;
        self.record_state(before, true);
        Ok(bookmark)
    }

    pub fn rename_bookmark(&mut self, id: u32, title: String) -> Result<PdfBookmark> {
        let before = self.state();
        let bookmark = self.navigation.rename_bookmark(id, title)?;
        if before.navigation.bookmarks == self.navigation.bookmarks {
            return Ok(bookmark);
        }
        self.record_state(before, true);
        Ok(bookmark)
    }

    pub fn set_bookmark_target(
        &mut self,
        id: u32,
        target: PdfCanvasLinkTarget,
    ) -> Result<PdfBookmark> {
        self.validate_navigation_target(&target)?;
        let before = self.state();
        let bookmark = self.navigation.set_bookmark_target(id, target)?;
        if before.navigation.bookmarks == self.navigation.bookmarks {
            return Ok(bookmark);
        }
        self.record_state(before, true);
        Ok(bookmark)
    }

    pub fn set_bookmark_open(&mut self, id: u32, open: bool) -> Result<PdfBookmark> {
        let before = self.state();
        let bookmark = self.navigation.set_bookmark_open(id, open)?;
        if before.navigation.bookmarks == self.navigation.bookmarks {
            return Ok(bookmark);
        }
        self.record_state(before, true);
        Ok(bookmark)
    }

    pub fn reorder_bookmark(
        &mut self,
        id: u32,
        parent_id: Option<u32>,
        sibling_index: u32,
    ) -> Result<PdfBookmark> {
        let before = self.state();
        let bookmark = self
            .navigation
            .reorder_bookmark(id, parent_id, sibling_index)?;
        if before.navigation.bookmarks == self.navigation.bookmarks {
            return Ok(bookmark);
        }
        self.record_state(before, true);
        Ok(bookmark)
    }

    pub fn delete_bookmark(&mut self, id: u32) -> Result<()> {
        let before = self.state();
        self.navigation.delete_bookmark(id)?;
        self.record_state(before, true);
        Ok(())
    }

    pub fn add_named_destination(
        &mut self,
        name: String,
        page_index: u32,
    ) -> Result<PdfNamedDestination> {
        self.validate_navigation_page_target(page_index)?;
        let before = self.state();
        let destination = self.navigation.add_named_destination(name, page_index)?;
        self.record_state(before, true);
        Ok(destination)
    }

    pub fn rename_named_destination(
        &mut self,
        old_name: &str,
        new_name: String,
    ) -> Result<PdfNamedDestination> {
        let before = self.state();
        let destination = self
            .navigation
            .rename_named_destination(old_name, new_name.clone())?;
        for element in self.pages.iter_mut().flat_map(|page| &mut page.elements) {
            if matches!(
                &element.link_target,
                Some(PdfCanvasLinkTarget::Named(target)) if target == old_name
            ) {
                element.link_target = Some(PdfCanvasLinkTarget::Named(new_name.clone()));
                element.link_target_modified = true;
            }
        }
        for bookmark in &mut self.navigation.bookmarks {
            if matches!(
                &bookmark.target,
                Some(PdfCanvasLinkTarget::Named(target)) if target == old_name
            ) {
                bookmark.target = Some(PdfCanvasLinkTarget::Named(new_name.clone()));
                bookmark.target_modified = true;
            }
        }
        if before.navigation.named_destinations == self.navigation.named_destinations {
            return Ok(destination);
        }
        self.record_state(before, true);
        Ok(destination)
    }

    pub fn set_named_destination_page(
        &mut self,
        name: &str,
        page_index: u32,
    ) -> Result<PdfNamedDestination> {
        self.validate_navigation_page_target(page_index)?;
        let before = self.state();
        let destination = self
            .navigation
            .set_named_destination_page(name, page_index)?;
        if before.navigation.named_destinations == self.navigation.named_destinations {
            return Ok(destination);
        }
        self.record_state(before, true);
        Ok(destination)
    }

    pub fn delete_named_destination(&mut self, name: &str) -> Result<()> {
        if self
            .pages
            .iter()
            .flat_map(|page| &page.elements)
            .any(|element| {
                matches!(
                    &element.link_target,
                    Some(PdfCanvasLinkTarget::Named(target)) if target == name
                )
            })
            || self.navigation.bookmarks.iter().any(|bookmark| {
                matches!(
                    &bookmark.target,
                    Some(PdfCanvasLinkTarget::Named(target)) if target == name
                )
            })
        {
            return Err(CoreError::Encode(
                "that named destination is still used by a link or bookmark; retarget those before deleting it"
                    .to_string(),
            ));
        }
        let before = self.state();
        self.navigation.delete_named_destination(name)?;
        self.record_state(before, true);
        Ok(())
    }

    fn validate_navigation_target(&self, target: &PdfCanvasLinkTarget) -> Result<()> {
        match target {
            PdfCanvasLinkTarget::Url(url) => validate_link_url(url),
            PdfCanvasLinkTarget::Page { page_index } => {
                self.validate_navigation_page_target(*page_index)
            }
            PdfCanvasLinkTarget::Named(name) => {
                validate_destination_name(name)?;
                if self
                    .navigation
                    .named_destinations
                    .iter()
                    .any(|destination| destination.name == *name)
                {
                    Ok(())
                } else {
                    Err(CoreError::Encode(format!(
                        "PDF has no named destination called {name:?}"
                    )))
                }
            }
        }
    }

    fn validate_navigation_page_target(&self, page_index: u32) -> Result<()> {
        let page = self.page(page_index)?;
        if page.source_id.is_none()
            && (page.content_refusal.is_some() || page.annotation_refusal.is_some())
        {
            return Err(CoreError::Encode(format!(
                "page {} has no PDF object of its own, so a link, bookmark or named destination cannot point at it safely",
                page_index + 1
            )));
        }
        Ok(())
    }

    /// Register a font for text the standard-14 Helvetica cannot draw.
    ///
    /// Validated on the way in, structure and embedding licence both, so a
    /// font that cannot legally travel inside the document is refused now,
    /// while the user is choosing it, rather than at save time when they have
    /// already typed the text.
    pub fn register_font(&mut self, bytes: Vec<u8>) -> Result<()> {
        self.fonts.register(EmbeddedFont::parse(bytes)?);
        Ok(())
    }

    pub fn fonts(&self) -> &FontSet {
        &self.fonts
    }

    /// Everything a refused operation has to put back.
    ///
    /// Several canvas operations mutate a page and only then reach work that
    /// can fail. Without this, a refusal leaves the page changed with nothing
    /// in history describing it: visibly edited, and impossible to undo.
    pub(crate) fn checkpoint(&self) -> CanvasCheckpoint {
        CanvasCheckpoint {
            pages: self.pages.clone(),
            navigation: self.navigation.clone(),
            metadata: self.metadata.clone(),
            next_element_id: self.next_element_id,
            next_group_id: self.next_group_id,
            undo_depth: self.undo.len(),
            redo_depth: self.redo.len(),
            mutation_epoch: self.mutation_epoch,
            file_epoch: self.file_epoch,
            file_change_depth: self.file_change_depth,
        }
    }

    /// Put the canvas back exactly as [`checkpoint`](Self::checkpoint) found it.
    pub(crate) fn restore(&mut self, checkpoint: CanvasCheckpoint) {
        self.pages = checkpoint.pages;
        self.navigation = checkpoint.navigation;
        self.metadata = checkpoint.metadata;
        self.next_element_id = checkpoint.next_element_id;
        self.next_group_id = checkpoint.next_group_id;
        // A failed operation may have recorded before failing. Only entries
        // added since the checkpoint are dropped; the history below it is the
        // user's and is never touched.
        self.undo.truncate(checkpoint.undo_depth);
        self.redo.truncate(checkpoint.redo_depth);
        self.mutation_epoch = checkpoint.mutation_epoch;
        self.file_epoch = checkpoint.file_epoch;
        self.file_change_depth = checkpoint.file_change_depth;
    }

    /// Whether this text can be written at all, and through which font.
    ///
    /// Callers use this to refuse *before* recording an edit rather than
    /// failing at save, which is the difference between "this needs a font" and
    /// losing what the user typed.
    pub fn can_write_text(&self, text: &str) -> bool {
        self.text_font_choice(text).is_some()
    }

    /// Refuse text now if the writer already knows it could never draw it.
    ///
    /// Recording an edit that the save is certain to reject is the worst of
    /// both: the user types, the canvas accepts, and the failure arrives later
    /// attached to a save they cannot complete.
    ///
    /// An object drawn with one of the document's own fonts is judged against
    /// *that* font, whose coverage the canvas now carries. PDF fonts are
    /// usually subsets holding only the characters the document already used,
    /// so this is the common case rather than an exotic one: typing a `Z` into
    /// a run whose font never drew a `Z` cannot be written, and the user should
    /// learn that at the keystroke rather than at the save.
    fn preflight_text(&self, text: &str, font_name: Option<&str>) -> Result<()> {
        if self.can_write_text(text) {
            return Ok(());
        }
        if font_name.is_some() {
            // Drawn with a document font this canvas could not resolve. The
            // writer will judge it; guessing here would refuse text that saves
            // perfectly well.
            return Ok(());
        }
        Err(CoreError::Encode(format!(
            "the text {text:?} needs a font that covers it; the standard PDF font is Western European only, so register a font before typing this"
        )))
    }

    /// Refuse text the source PDF's own font has no glyph for.
    ///
    /// Separate from [`Self::preflight_text`] because it needs the page the
    /// object sits on, and because it applies to a *replacement* rather than to
    /// newly added text.
    fn preflight_source_font(
        &self,
        page_position: usize,
        element_id: u32,
        text: &str,
    ) -> Result<()> {
        if self.pages[page_position].source_id.is_none() {
            return Ok(());
        }
        let element = self.element(element_id)?;
        if element.origin != PdfCanvasElementOrigin::PdfContent {
            return Ok(());
        }
        let Some(name) = element.font_name.as_deref() else {
            return Ok(());
        };
        let Some(font) = element
            .text_style
            .font_key
            .as_deref()
            .and_then(|key| self.source_fonts.get(key))
        else {
            return Ok(());
        };
        let missing: Vec<char> = text
            .chars()
            .filter(|character| !font.covers(&character.to_string()))
            .collect();
        if missing.is_empty() {
            return Ok(());
        }
        Err(CoreError::Encode(format!(
            "the font /{name} that draws this text has no glyph for {missing:?}. PDF fonts are usually subsets holding only the characters the document already used, so those characters cannot be drawn there"
        )))
    }

    /// Which font would draw `text`: the standard one, or the embedded one.
    pub(crate) fn text_font_choice(&self, text: &str) -> Option<TextFontChoice> {
        // The standard-14 path stays first. It needs no embedded program, so a
        // document that only ever holds Western European text keeps producing
        // exactly the bytes it did before this path existed.
        if super::font::Font::helvetica_win_ansi().covers(text) {
            return Some(TextFontChoice::Standard);
        }
        self.fonts.for_text(text).map(|_| TextFontChoice::Embedded)
    }

    /// How wide `text` draws at `font_size`, in the face this canvas would
    /// write it with.
    ///
    /// The same width model the writer measures with when it decides how far
    /// to stretch a run (`edit::fit_text_scale`), so a box set to this draws
    /// at a scale of exactly 100%: the glyphs' own shapes, neither stretched
    /// nor squashed. `None` when the face cannot be resolved here, in which
    /// case the caller must leave the box as it was and let the writer judge.
    ///
    /// Spacing set between letters or words is not included: the writer adds
    /// it outside the glyphs, and every caller here is placing new text, which
    /// has none.
    pub(crate) fn drawn_text_width(&self, text: &str, font_size: f64) -> Option<f64> {
        if text.is_empty() || !font_size.is_finite() || font_size <= 0.0 {
            return None;
        }
        let standard = super::font::Font::helvetica_win_ansi();
        if standard.covers(text) {
            let map = standard.reverse_map();
            let mut width = 0.0;
            for character in text.chars() {
                let code = map.get(&character.to_string())?;
                width += standard.drawing_width(*code) / 1000.0 * font_size;
            }
            return Some(width);
        }
        let face = self.fonts.for_text(text)?;
        let mut width = 0.0;
        for character in text.chars() {
            let glyph = face.glyph_for(character as u32)?;
            width += face.advance(glyph) / 1000.0 * font_size;
        }
        Some(width)
    }

    /// Where a line of new text actually sits, and the size it is drawn at.
    ///
    /// Anchored at the given box's top left, as wide as the text measures and
    /// as tall as one line of it. The size shrinks only to keep the line on
    /// the page: text running off the right edge is text nobody can read, and
    /// a box drawn near the margin should not be able to produce one.
    ///
    /// A face this canvas cannot measure keeps the box it was given, which is
    /// what happened to every piece of added text before.
    fn measured_text_bounds(
        &self,
        page_index: u32,
        bounds: PdfCanvasBounds,
        text: &str,
        font_size: f64,
    ) -> Result<(PdfCanvasBounds, f64)> {
        let Some(width) = self.drawn_text_width(text, font_size) else {
            return Ok((bounds, font_size));
        };
        if !(width.is_finite() && width > 0.0) {
            return Ok((bounds, font_size));
        }
        let page = self.page(page_index)?;
        let room = (page.width - bounds.left).max(1.0);
        // One size for the whole line: shrinking it is what keeps the letters'
        // proportions, where narrowing the box would squash them.
        let scale = if width > room { room / width } else { 1.0 };
        let font_size = (font_size * scale).max(0.1);
        Ok((
            PdfCanvasBounds {
                left: bounds.left,
                top: bounds.top,
                width: (width * scale).max(0.01),
                height: font_size,
            },
            font_size,
        ))
    }

    pub fn page(&self, page_index: u32) -> Result<&PdfCanvasPage> {
        self.pages
            .iter()
            .find(|page| page.index == page_index)
            .ok_or_else(|| CoreError::Decode(format!("PDF has no page {}", page_index + 1)))
    }

    pub fn page_mut(&mut self, page_index: u32) -> Result<&mut PdfCanvasPage> {
        self.pages
            .iter_mut()
            .find(|page| page.index == page_index)
            .ok_or_else(|| CoreError::Decode(format!("PDF has no page {}", page_index + 1)))
    }

    pub fn text(&self) -> String {
        self.pages
            .iter()
            .map(|page| page.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn has_ocr_text(&self) -> bool {
        self.pages.iter().any(|page| page.ocr_complete)
    }

    pub fn has_user_edits(&self) -> bool {
        self.file_change_depth != 0
    }

    /// Monotonic session-local state version. Unlike the document revision,
    /// this also notices editor-only changes such as locking an object. It lets
    /// the document boundary distinguish a successful no-op from a mutation
    /// without exposing canvas history across the bridge.
    pub fn mutation_epoch(&self) -> u64 {
        self.mutation_epoch
    }

    /// Monotonic session-local version for mutations that affect saved bytes.
    pub fn file_epoch(&self) -> u64 {
        self.file_epoch
    }

    pub fn encode(&self, original: &[u8]) -> Result<Vec<u8>> {
        self.encode_with_password(original, "")
    }

    pub fn encode_with_password(&self, original: &[u8], password: &str) -> Result<Vec<u8>> {
        if !self.has_user_edits() {
            return Ok(original.to_vec());
        }
        let edited = super::edit::edit_canvas_with_password(
            original,
            password,
            &self.base_pages,
            &self.pages,
            &self.base_navigation,
            &self.navigation,
            &self.fonts,
        )?;
        // What the document says about itself goes in an update of its own
        // after the pages', written by the same code that edits a file's
        // metadata on its own: XMP and `/Info` together.
        match &self.metadata {
            Some(edit) => super::metadata::write_pdf_info(&edited, password, edit),
            None => Ok(edited),
        }
    }

    /// Change what the document says about itself: its title, author,
    /// subject, keywords and the rest.
    ///
    /// An edit like any other: undone by undo, and written with the next
    /// save, rather than a rewrite of the file's bytes, which an editor could
    /// only adopt by reopening them and losing everything that could be undone.
    /// Successive changes merge, the later winning field by field; a change
    /// that alters nothing records nothing.
    pub fn set_metadata(&mut self, edit: super::metadata::PdfInfoEdit) -> Result<()> {
        let merged = merge_metadata(self.metadata.clone().unwrap_or_default(), edit);
        if self.metadata.as_ref() == Some(&merged) {
            return Ok(());
        }
        let before = self.state();
        self.metadata = Some(merged);
        self.record_state(before, true);
        Ok(())
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// The embedded picture behind an image element, ready to decode.
    ///
    /// Returns the format name, the bytes, and the natural pixel size. This is
    /// the image the *file* holds, not a rasterisation of the page: a canvas
    /// showing a thumbnail strip does not have to render whole pages to get
    /// one, and the bytes are the originals rather than a re-encode.
    pub fn element_image_preview(&self, element_id: u32) -> Result<(String, Vec<u8>, u32, u32)> {
        let element = self.element(element_id)?;
        let image = element.image.as_ref().ok_or_else(|| {
            CoreError::UnsupportedFormat(
                "this element is not an image, so it has no picture to preview".to_string(),
            )
        })?;
        let (format, bytes) = super::image::preview_bytes(image)?;
        Ok((format.to_string(), bytes, image.width, image.height))
    }

    pub fn element(&self, element_id: u32) -> Result<&PdfCanvasElement> {
        self.pages
            .iter()
            .flat_map(|page| page.elements.iter())
            .find(|element| element.id == element_id)
            .ok_or(CoreError::OutOfBounds {
                start: element_id as usize,
                end: element_id as usize,
                len: self.next_element_id as usize,
            })
    }

    pub fn hit_test(
        &self,
        page_index: u32,
        point: PdfCanvasPoint,
    ) -> Result<Vec<&PdfCanvasElement>> {
        if !finite_point(point) {
            return Err(CoreError::Decode(
                "PDF canvas hit-test point is not finite".to_string(),
            ));
        }
        Ok(self.page(page_index)?.hit_test(point))
    }

    /// The text blocks on a page: paragraphs, headings, list items and table
    /// cells, as a reader sees them.
    ///
    /// This is what an editor boxes and selects. Each block names the runs it
    /// is made of; rewriting or moving it goes through
    /// [`Self::replace_text_block`] and [`Self::move_text_block`] with exactly
    /// those ids.
    pub fn text_blocks(&self, page_index: u32) -> Result<Vec<super::blocks::PdfTextBlock>> {
        let page = self.page(page_index)?;
        let mut blocks = self.described_blocks(page, super::blocks::detect_level_blocks(page));
        // Text set at an angle is read in its own frame, where it runs level,
        // and described there, since that is where its runs line up; then set
        // back on the page at its angle.
        for turned in super::blocks::turned_text(page) {
            let level = super::blocks::detect_level_blocks(&turned.page);
            blocks.extend(
                self.described_blocks(&turned.page, level)
                    .into_iter()
                    .map(|block| turned.turn.place(block)),
            );
        }
        blocks.sort_by(|a, b| {
            a.bounds
                .top
                .total_cmp(&b.bounds.top)
                .then(a.bounds.left.total_cmp(&b.bounds.left))
        });
        Ok(blocks)
    }

    /// Blocks read from `page` with what the fonts drawing them say about
    /// their style, how each stretch of their text is drawn, and why they
    /// cannot be rewritten, when they cannot.
    fn described_blocks(
        &self,
        page: &PdfCanvasPage,
        mut blocks: Vec<super::blocks::PdfTextBlock>,
    ) -> Vec<super::blocks::PdfTextBlock> {
        use super::standard::StandardFace;

        let page_refusal = self
            .document_refusal
            .clone()
            .or_else(|| page.content_refusal.clone());
        for block in &mut blocks {
            if let Some(reason) = &page_refusal {
                block.refusal.get_or_insert_with(|| reason.clone());
            }
            if let Some(font) = self.block_font(block) {
                block.bold = font.is_bold();
                block.italic = font.is_italic();
                block.serif = font.is_serif();
                block.monospace = font.is_fixed_pitch();
                block.font_family = Some(font.family());
                block.font_weight = font.weight_class();
            } else if let Some(face) = block
                .font_name
                .as_deref()
                .and_then(|name| name.strip_prefix('@'))
                .and_then(StandardFace::from_base_font)
            {
                let font = super::font::Font::standard(face);
                block.bold = face.is_bold();
                block.italic = face.is_italic();
                block.serif = face.is_serif();
                block.monospace = face.is_fixed_pitch();
                block.font_family = Some(font.family());
                block.font_weight = font.weight_class();
            }
            block.spans = self.block_spans(page, block);
        }
        blocks
    }

    /// What the face a font name draws with says about itself: its key, when
    /// it is the document's; its family, weight, slant, serifs and pitch.
    fn named_face(&self, name: Option<&str>, key: Option<&str>) -> FaceFacts {
        use super::standard::StandardFace;

        let key = key.or_else(|| name.and_then(|name| name.strip_prefix('=')));
        if let Some((key, font)) = key.and_then(|key| self.source_fonts.get_key_value(key)) {
            return FaceFacts {
                key: Some(key.clone()),
                family: Some(font.family()),
                weight: font.weight_class(),
                italic: font.is_italic(),
                serif: font.is_serif(),
                monospace: font.is_fixed_pitch(),
            };
        }
        if let Some(face) = name
            .and_then(|name| name.strip_prefix('@'))
            .and_then(StandardFace::from_base_font)
        {
            let font = super::font::Font::standard(face);
            return FaceFacts {
                key: None,
                family: Some(font.family()),
                weight: font.weight_class(),
                italic: face.is_italic(),
                serif: face.is_serif(),
                monospace: face.is_fixed_pitch(),
            };
        }
        if let Some(font) = name
            .and_then(|name| name.strip_prefix('+'))
            .and_then(|key| self.fonts.by_key(key))
        {
            let style = super::face::program_style(super::face::ProgramKind::Sfnt, &font.data)
                .or(super::face::name_style(&font.postscript_name));
            return FaceFacts {
                key: None,
                family: style.family,
                weight: style.weight.unwrap_or(400),
                italic: style.italic.unwrap_or(false),
                serif: style.serif.unwrap_or(false),
                monospace: style.fixed_pitch.unwrap_or(false),
            };
        }
        // Unnamed text is set in the standard sans.
        let font = super::font::Font::standard(StandardFace::Helvetica);
        FaceFacts {
            key: None,
            family: Some(font.family()),
            weight: 400,
            italic: false,
            serif: false,
            monospace: false,
        }
    }

    /// Whether a style draws bold and italic type: in its face, or by
    /// thickening or slanting the face.
    fn style_looks(&self, style: &BlockStyle) -> (bool, bool) {
        let face = self.named_face(style.font_name.as_deref(), None);
        (
            face.weight >= 600 || style.embolden > 0.0,
            face.italic || style.skew.abs() > 0.05,
        )
    }

    /// The document font of `family` closest to `weight` and `italic`, when
    /// the document has one of exactly that slant and on that side of bold.
    fn document_sibling(&self, family: &str, weight: u16, italic: bool) -> Option<String> {
        let wanted = normalized_family(family);
        let bold = weight >= 600;
        self.source_fonts
            .iter()
            .filter(|(_, font)| font.program.is_some() || font.face.family.is_some())
            .filter(|(_, font)| {
                normalized_family(&font.family()) == wanted
                    && font.is_bold() == bold
                    && font.is_italic() == italic
            })
            .min_by_key(|(key, font)| {
                (
                    (font.weight_class() as i32 - weight as i32).abs(),
                    // Stable when two fonts are equally close.
                    (*key).clone(),
                )
            })
            .map(|(key, _)| format!("={key}"))
    }

    /// `style` with bold and italic as asked: the document's own face of that
    /// weight and slant in the same family where it has one; the same face
    /// thickened or slanted where it does not; a standard face otherwise:
    /// the only way to take away weight or slant a face is drawn with.
    fn restyled(&self, style: &BlockStyle, bold: bool, italic: bool) -> BlockStyle {
        use super::standard::StandardFace;

        let mut out = style.clone();
        let (looks_bold, looks_italic) = self.style_looks(style);
        if looks_bold == bold && looks_italic == italic {
            return out;
        }
        let face = self.named_face(style.font_name.as_deref(), None);
        // Synthetic weight and slant first come off: what is left is the face.
        out.embolden = 0.0;
        out.skew = 0.0;
        let (face_bold, face_italic) = (face.weight >= 600, face.italic);
        if face_bold == bold && face_italic == italic {
            return out;
        }
        if let Some(sibling) = face
            .family
            .as_deref()
            .and_then(|family| self.document_sibling(family, if bold { 700 } else { 400 }, italic))
        {
            out.font_name = Some(sibling);
            return out;
        }
        // The same family's real bold or italic from the open font library,
        // once fetched, rather than the face thickened or slanted.
        if let Some(sibling) = face
            .family
            .as_deref()
            .and_then(|family| self.library_sibling(family, bold, italic))
        {
            out.font_name = Some(sibling);
            return out;
        }
        if let Some(standard) = style
            .font_name
            .as_deref()
            .and_then(|name| name.strip_prefix('@'))
            .and_then(StandardFace::from_base_font)
        {
            out.font_name = Some(format!(
                "@{}",
                standard.with_style(bold, italic).base_font()
            ));
            return out;
        }
        // The face stays; what it lacks is drawn on.
        let can_thicken = !face_bold || bold;
        let can_upright = !face_italic || italic;
        if can_thicken && can_upright {
            if bold && !face_bold {
                out.embolden = (out.size * 0.035 * 100.0).round() / 100.0;
            }
            if italic && !face_italic {
                out.skew = 0.212;
            }
            return out;
        }
        // Lighter or more upright than the face is drawn: a standard face
        // of the same design.
        let resembling = match face
            .key
            .as_deref()
            .and_then(|key| self.source_fonts.get(key))
        {
            Some(font) => StandardFace::resembling(font),
            None => StandardFace::for_style(face.serif, face.monospace, false, false),
        };
        out.font_name = Some(format!(
            "@{}",
            resembling.with_style(bold, italic).base_font()
        ));
        out
    }

    /// Give the characters of new text the formatting asked for over them.
    ///
    /// Every property of a [`super::blocks::PdfTextFormat`] is optional, and
    /// one left out is one this never touches: a stretch told only to go bold
    /// keeps its face, size, colour, spacing and everything else.
    fn apply_formats(
        &self,
        styled: &mut [(char, usize)],
        styles: &mut Vec<BlockStyle>,
        formats: &[super::blocks::PdfTextFormat],
    ) {
        if formats.is_empty() {
            return;
        }
        let mut offset = 0u32;
        for (character, style) in styled.iter_mut() {
            let units = character.len_utf16() as u32;
            let at = offset;
            offset += units;
            let Some(format) = formats
                .iter()
                .rev()
                .find(|format| format.start <= at && at < format.end)
            else {
                continue;
            };
            let current = styles[*style].clone();
            let (was_bold, was_italic) = self.style_looks(&current);
            let bold = format.bold.unwrap_or(was_bold);
            let italic = format.italic.unwrap_or(was_italic);
            // The family first: the face asked for is the one the weight and
            // the slant are then taken from, so switching to Times and going
            // bold in one move lands in the document's own Times Bold rather
            // than in a thickened Times Roman.
            let mut next = match format
                .font_family
                .as_deref()
                .and_then(|family| self.face_for_family(family, bold, italic))
            {
                Some(font_name) => {
                    let mut moved = current.clone();
                    moved.font_name = Some(font_name);
                    // Weight and slant that were drawn onto the old face
                    // belong to that face, not to this one.
                    moved.embolden = 0.0;
                    moved.skew = 0.0;
                    self.restyled(&moved, bold, italic)
                }
                None => self.restyled(&current, bold, italic),
            };
            if let Some(size) = format
                .font_size
                .filter(|size| size.is_finite() && *size > 0.0)
            {
                next.size = (size.clamp(0.5, 1440.0) * 100.0).round() / 100.0;
            }
            if let Some(color) = format.color {
                next.color = Some(color);
            }
            if let Some(spacing) = format.letter_spacing.filter(|value| value.is_finite()) {
                next.text.letter_spacing = (spacing * 1000.0).round() / 1000.0;
            }
            if let Some(scale) = format
                .horizontal_scale
                .filter(|value| value.is_finite() && *value > 0.0)
            {
                next.stretch = (scale.clamp(0.05, 10.0) * 1000.0).round() / 1000.0;
            }
            if let Some(rise) = format.rise.filter(|value| value.is_finite()) {
                next.text.rise = (rise * 100.0).round() / 100.0;
            }
            if let Some(opacity) = format.opacity.filter(|value| value.is_finite()) {
                next.opacity = (opacity.clamp(0.0, 1.0) * 1000.0).round() / 1000.0;
            }
            // An outline is a stroke round the glyphs, which a PDF draws by
            // filling and stroking the same text (render mode 2). Asking for
            // no width takes it away and leaves the text filled.
            if let Some(width) = format.outline_width.filter(|value| value.is_finite()) {
                let width = width.clamp(0.0, 100.0);
                if width > 0.0 {
                    next.text.render_mode = 2;
                    next.text.stroke_width = (width * 100.0).round() / 100.0;
                    next.text.stroke_color = format.outline_color.or(next.text.stroke_color);
                } else if next.text.render_mode == 2 {
                    next.text.render_mode = 0;
                    next.text.stroke_width = 0.0;
                    next.text.stroke_color = None;
                }
            } else if let Some(color) = format.outline_color {
                if next.text.render_mode == 2 {
                    next.text.stroke_color = Some(color);
                }
            }
            // Drawn at the size and in the colour the text now has, rather
            // than the ones it had before this format reached it.
            let line = |offset: f64| PdfTextLine {
                offset: (offset * next.size * 100.0).round() / 100.0,
                thickness: ((next.size * 0.05).max(0.5) * 100.0).round() / 100.0,
                color: next.color,
            };
            match format.underline {
                Some(true) if next.text.underline.is_none() => {
                    next.text.underline = Some(line(0.1));
                }
                Some(false) => next.text.underline = None,
                _ => {}
            }
            match format.strikethrough {
                Some(true) if next.text.strikethrough.is_none() => {
                    next.text.strikethrough = Some(line(-0.28));
                }
                Some(false) => next.text.strikethrough = None,
                _ => {}
            }
            if next == current {
                continue;
            }
            *style = match styles.iter().position(|known| *known == next) {
                Some(index) => index,
                None => {
                    styles.push(next);
                    styles.len() - 1
                }
            };
        }
    }

    /// The face to set text in for a family an editor named: the document's
    /// own font of that family in the weight and slant wanted, a font
    /// registered with the document, or a standard PDF face.
    ///
    /// `None` when nothing here is that family, so text asked for a face that
    /// does not exist stays in the one it has rather than being moved into a
    /// face that cannot draw it.
    fn face_for_family(&self, family: &str, bold: bool, italic: bool) -> Option<String> {
        self.face_in_hand(family, bold, italic).or_else(|| {
            // A family of the open font library, once a face of it is
            // fetched: [`Self::fonts_wanted`] tells a host which to fetch.
            self.fonts
                .library()
                .and_then(|library| library.family_named(family))
                .and_then(|family| family.installed_face_for(bold, italic))
                .and_then(|face| face.font())
                .map(|font| format!("+{}", font.key()))
        })
    }

    /// [`Self::face_for_family`] without the open font library: the
    /// document's own fonts, the standard faces and registered fonts.
    fn face_in_hand(&self, family: &str, bold: bool, italic: bool) -> Option<String> {
        use super::standard::StandardFace;

        let wanted = normalized_family(family);
        if wanted.is_empty() {
            return None;
        }
        // The document's own font of that family in the style asked for; then
        // its nearest style, since a real face of the right family beats a
        // slant drawn onto the wrong one.
        if let Some(name) = self.document_sibling(family, if bold { 700 } else { 400 }, italic) {
            return Some(name);
        }
        if let Some(key) = self
            .source_fonts
            .iter()
            .filter(|(_, font)| font.program.is_some() || font.face.family.is_some())
            .filter(|(_, font)| normalized_family(&font.family()) == wanted)
            .min_by_key(|(key, font)| {
                (
                    u8::from(font.is_bold() != bold) + u8::from(font.is_italic() != italic),
                    (*key).clone(),
                )
            })
            .map(|(key, _)| key.clone())
        {
            return Some(format!("={key}"));
        }
        // A standard face, by the family it belongs to rather than by the name
        // of one of its four styles, so "Helvetica" can reach Helvetica-Bold.
        if let Some(face) = StandardFace::family_named(&wanted) {
            return Some(format!("@{}", face.with_style(bold, italic).base_font()));
        }
        // A font registered with the document, which is how a host offers the
        // faces the device itself has.
        self.fonts
            .registered_named(&wanted, bold, italic)
            .map(|font| format!("+{}", font.key()))
    }

    /// The library's face of `family` in exactly the weight and slant asked
    /// for, once fetched, as a style names it.
    fn library_sibling(&self, family: &str, bold: bool, italic: bool) -> Option<String> {
        let face = self
            .fonts
            .library()?
            .family(family)?
            .face_for(bold, italic)
            .filter(|face| face.is_bold() == bold && face.italic == italic)?;
        face.font().map(|font| format!("+{}", font.key()))
    }

    /// The open font library's faces a rewrite would draw with that have not
    /// been fetched: what a host fetches and hands over
    /// ([`super::library::FontLibrary::install_face`]) before committing it.
    /// With them the edit is set in them; without them, as it was before the
    /// library existed, so an edit made offline still goes through.
    ///
    /// Asked of rewriting the block `element_ids` to `text` formatted as
    /// `formats`: a library family an editor chose; the letters of the new
    /// text a document font's subset lacks, from that font's own family or a
    /// family drawn to its widths; a real bold or italic of it where one is
    /// asked for and the document has none; and, for recognised words, the
    /// faces whose letters look like the scan's (`scan`, read from the page as
    /// a rewrite reads it). The same choices the rewrite then makes.
    pub fn fonts_wanted(
        &self,
        element_ids: &[u32],
        text: &str,
        formats: &[super::blocks::PdfTextFormat],
        scan: Option<&ScanColors>,
    ) -> Result<Vec<&'static super::library::LibraryFace>> {
        let Some(library) = self.fonts.library() else {
            return Ok(Vec::new());
        };
        let (page_index, _) = self.resolve_selection(element_ids)?;
        let selected: HashSet<u32> = element_ids.iter().copied().collect();
        let blocks = self.text_blocks(page_index)?;
        let Some(block) = blocks.iter().find(|block| {
            block.element_ids.len() == selected.len()
                && block.element_ids.iter().all(|id| selected.contains(id))
        }) else {
            return Ok(Vec::new());
        };
        let page = self.page(page_index)?;
        let mut out: Vec<&'static super::library::LibraryFace> = Vec::new();
        let mut want = |face: &'static super::library::LibraryFace| {
            if !face.is_installed() && !out.iter().any(|known| known.id == face.id) {
                out.push(face);
            }
        };

        // Recognised words: the faces the scan looks like.
        if let Some(mask) = scan.and_then(|colors| colors.mask.as_ref()) {
            if let Some((words, scans)) = scanned_words(page, block, mask) {
                let texts: Vec<&str> = words.iter().map(|(word, _)| *word).collect();
                let reach =
                    ((0.08 * block.font_size / mask.pixel_width).ceil() as usize).clamp(1, 8);
                let defaults: Vec<std::sync::Arc<EmbeddedFont>> = self
                    .fonts
                    .default_faces()
                    .into_iter()
                    .filter(|font| texts.iter().all(|text| font.covers(text)))
                    .collect();
                for face in library_shortlist(library, &texts, &scans, reach, &defaults) {
                    want(face);
                }
            }
        }

        // The letters of the new text each document font the block is drawn
        // in lacks, from its own family.
        let mut keys: Vec<&str> = Vec::new();
        for id in &block.element_ids {
            if let Some(key) = page
                .elements
                .iter()
                .find(|element| element.id == *id)
                .and_then(|element| element.text_style.font_key.as_deref())
            {
                if !keys.contains(&key) {
                    keys.push(key);
                }
            }
        }
        for key in keys {
            let Some(font) = self.source_fonts.get(key) else {
                continue;
            };
            let map = if super::text::parse_font_key(key).is_some_and(|(_, name)| name.is_some()) {
                font.declared_drawing_map()
            } else {
                font.drawing_map()
            };
            let missing: Vec<char> = text
                .chars()
                .filter(|character| !character.is_whitespace() && !character.is_control())
                .filter(|character| !map.contains_key(&character.to_string()))
                .collect();
            if missing.is_empty() {
                continue;
            }
            if let Some(face) = library_face_for_font(&self.fonts, font)
                .filter(|face| missing.iter().all(|character| face.covers(*character)))
            {
                want(face);
            }
        }

        // What the formats ask for.
        for format in formats {
            let bold = format.bold.unwrap_or(block.bold);
            let italic = format.italic.unwrap_or(block.italic);
            match format.font_family.as_deref() {
                Some(family) => {
                    if self.face_in_hand(family, bold, italic).is_none() {
                        if let Some(face) = self.fonts.library_face(family, bold, italic, false) {
                            want(face);
                        }
                    }
                }
                None if format.bold.is_some() || format.italic.is_some() => {
                    let Some(family) = block.font_family.as_deref() else {
                        continue;
                    };
                    let weight = if bold { 700 } else { 400 };
                    if self.document_sibling(family, weight, italic).is_none() {
                        if let Some(face) = self
                            .fonts
                            .library_face(family, bold, italic, true)
                            .filter(|face| face.is_bold() == bold && face.italic == italic)
                        {
                            want(face);
                        }
                    }
                }
                None => {}
            }
        }
        Ok(out)
    }

    /// The families text in this document can be set in, for an editor's font
    /// list: the document's own fonts, the standard PDF faces, and whatever
    /// has been registered with the document.
    ///
    /// A family appears once however many of its styles exist, and says which
    /// of bold and italic it has a real face for: the rest are drawn on.
    pub fn available_fonts(&self) -> Vec<PdfFontChoice> {
        use super::standard::StandardFace;

        let mut choices: Vec<PdfFontChoice> = Vec::new();
        let mut add = |family: String, source: PdfFontSource, bold: bool, italic: bool| {
            let normalized = normalized_family(&family);
            if normalized.is_empty() {
                return;
            }
            match choices
                .iter_mut()
                .find(|choice| normalized_family(&choice.family) == normalized)
            {
                Some(known) => {
                    known.has_bold |= bold;
                    known.has_italic |= italic;
                    // The document's own font is the one an editor should name.
                    if source == PdfFontSource::Document && known.source != PdfFontSource::Document
                    {
                        known.source = source;
                        known.family = family;
                    }
                }
                None => choices.push(PdfFontChoice {
                    family,
                    source,
                    has_bold: bold,
                    has_italic: italic,
                    category: None,
                    needs_download: false,
                }),
            }
        };
        for font in self.source_fonts.values() {
            if font.program.is_none() && font.face.family.is_none() {
                continue;
            }
            add(
                font.family(),
                PdfFontSource::Document,
                font.is_bold(),
                font.is_italic(),
            );
        }
        for face in StandardFace::FAMILIES {
            add(
                super::font::Font::standard(face).family(),
                PdfFontSource::Standard,
                true,
                true,
            );
        }
        for font in self.fonts.registered() {
            let style = super::face::program_style(super::face::ProgramKind::Sfnt, &font.data)
                .or(super::face::name_style(&font.postscript_name));
            let Some(family) = style.family else {
                continue;
            };
            add(
                family,
                PdfFontSource::Registered,
                style.weight.unwrap_or(400) >= 600,
                style.italic.unwrap_or(false),
            );
        }
        // The open font library's families, after everything already here: a
        // family the document or the host already offers is not listed twice.
        if let Some(library) = self.fonts.library() {
            for family in library.families() {
                let normalized = normalized_family(&family.name);
                if choices
                    .iter()
                    .any(|choice| normalized_family(&choice.family) == normalized)
                {
                    continue;
                }
                choices.push(PdfFontChoice {
                    family: family.name.clone(),
                    source: PdfFontSource::Library,
                    has_bold: family.has_bold(),
                    has_italic: family.has_italic(),
                    category: Some(family.category.clone()).filter(|kind| !kind.is_empty()),
                    needs_download: !family.faces.iter().any(|face| face.is_installed()),
                });
            }
        }
        choices.sort_by(|a, b| {
            a.source
                .cmp(&b.source)
                .then_with(|| a.family.to_lowercase().cmp(&b.family.to_lowercase()))
        });
        choices
    }

    /// How every stretch of a block's text is drawn.
    fn block_spans(
        &self,
        page: &PdfCanvasPage,
        block: &super::blocks::PdfTextBlock,
    ) -> Vec<super::blocks::PdfTextSpan> {
        use super::blocks::PdfTextSpan;

        if block.char_elements.len() != block.text.chars().count() {
            return Vec::new();
        }
        let round = |value: f64, step: f64| (value / step).round() * step;
        let line_of: HashMap<u32, f64> = block
            .lines
            .iter()
            .flat_map(|line| line.element_ids.iter().map(|id| (*id, line.baseline)))
            .collect();
        let gaps = measured_letter_gaps(page, block);
        let (lines, _) = lines_drawn_with(page, block);
        let mut looks: HashMap<u32, PdfTextSpan> = HashMap::new();
        let mut spans: Vec<PdfTextSpan> = Vec::new();
        let mut offset = 0u32;
        for (character, id) in block.text.chars().zip(&block.char_elements) {
            let units = character.len_utf16() as u32;
            let look = match looks.get(id) {
                Some(look) => look.clone(),
                None => {
                    let Some(element) = page.elements.iter().find(|element| element.id == *id)
                    else {
                        offset += units;
                        continue;
                    };
                    let face = self.named_face(
                        element.font_name.as_deref(),
                        element.text_style.font_key.as_deref(),
                    );
                    let size = super::blocks::run_size(element);
                    let style = &element.text_style;
                    let mode = style.render_mode % 4;
                    let rise = line_of
                        .get(id)
                        .map(|baseline| baseline - super::blocks::element_baseline(element))
                        .filter(|rise| rise.abs() >= 0.04 * size)
                        .map_or(0.0, |rise| round(rise, 0.01));
                    let drawn = lines.get(id);
                    let look = PdfTextSpan {
                        start: 0,
                        end: 0,
                        font_key: face.key,
                        font_family: face.family,
                        font_weight: if element.embolden > 0.0 {
                            (face.weight + 300).min(1000)
                        } else {
                            face.weight
                        },
                        italic: face.italic || element.skew.abs() > 0.05,
                        serif: face.serif,
                        monospace: face.monospace,
                        font_size: round(size, 0.01),
                        color: element.color,
                        letter_spacing: round(
                            style.letter_spacing + gaps.get(id).copied().unwrap_or(0.0),
                            0.001,
                        ),
                        word_spacing: round(style.word_spacing, 0.001),
                        horizontal_scale: round(set_run_stretch(element), 0.001),
                        rise,
                        underline: drawn.is_some_and(|lines| lines.0.is_some()),
                        strikethrough: drawn.is_some_and(|lines| lines.1.is_some()),
                        filled: !matches!(mode, 1 | 3),
                        outline_color: matches!(mode, 1 | 2)
                            .then_some(style.stroke_color)
                            .flatten(),
                        outline_width: if matches!(mode, 1 | 2) {
                            round(style.stroke_width, 0.01)
                        } else {
                            0.0
                        },
                        opacity: round(element.opacity, 0.001),
                    };
                    looks.insert(*id, look.clone());
                    look
                }
            };
            match spans.last_mut() {
                Some(last)
                    if last.end == offset
                        && PdfTextSpan {
                            start: last.start,
                            end: last.end,
                            ..look.clone()
                        } == *last =>
                {
                    last.end += units;
                }
                _ => spans.push(PdfTextSpan {
                    start: offset,
                    end: offset + units,
                    ..look
                }),
            }
            offset += units;
        }
        spans
    }

    /// The document font most of a block is drawn with: the font its key
    /// names, or, for text a rewrite set in the document's own font, the
    /// one its name carries.
    fn block_font(&self, block: &super::blocks::PdfTextBlock) -> Option<&super::font::Font> {
        let key = block.font_key.as_deref().or_else(|| {
            block
                .font_name
                .as_deref()
                .and_then(|name| name.strip_prefix('='))
        })?;
        self.source_fonts.get(key)
    }

    /// Rewrite a block's text, laid out again in the block's own frame.
    ///
    /// The block's runs are removed: the writer blanks each one in place, so
    /// nothing else on the page moves, and the new text is set line by line
    /// in the frame the block occupied: the same left edge, width, line pitch
    /// and alignment. Every character keeps the style of the text it replaced
    /// or follows. A character the document's own font cannot draw is set in
    /// the standard face closest to that font, and only a character nothing
    /// available can draw refuses the edit. One undo step.
    ///
    /// Empty text deletes the block.
    pub fn replace_text_block(
        &mut self,
        element_ids: Vec<u32>,
        text: String,
    ) -> Result<PdfCanvasBatchEditOutcome> {
        self.rewrite_text_block(&element_ids, Some(text), None, None, &[], None)
    }

    /// Move or resize a block. A new width re-wraps its text; the height of
    /// `bounds` is ignored, because a block is as tall as its text.
    pub fn move_text_block(
        &mut self,
        element_ids: Vec<u32>,
        bounds: PdfCanvasBounds,
    ) -> Result<PdfCanvasBatchEditOutcome> {
        self.rewrite_text_block(&element_ids, None, Some(bounds), None, &[], None)
    }

    /// [`Self::replace_text_block`] for recognised words on a scan, with the
    /// paper and ink read from the scan's pixels. Without them a scan is
    /// assumed to be black on white.
    pub fn replace_text_block_on_scan(
        &mut self,
        element_ids: Vec<u32>,
        text: String,
        colors: ScanColors,
    ) -> Result<PdfCanvasBatchEditOutcome> {
        self.rewrite_text_block(&element_ids, Some(text), None, Some(colors), &[], None)
    }

    /// [`Self::replace_text_block`], with formatting asked for over stretches
    /// of the new text: face, size, colour, weight, slant, spacing, the lines
    /// drawn with it, and with how the block as a whole is set. Everything
    /// left unsaid keeps the style of the text it replaced or follows.
    /// `scan` is the paper and ink of recognised words, when the block is some.
    pub fn replace_text_block_formatted(
        &mut self,
        element_ids: Vec<u32>,
        text: String,
        formats: &[super::blocks::PdfTextFormat],
        layout: Option<super::blocks::PdfTextLayout>,
        scan: Option<ScanColors>,
    ) -> Result<PdfCanvasBatchEditOutcome> {
        self.rewrite_text_block(&element_ids, Some(text), None, scan, formats, layout)
    }

    /// The program of a font the document embeds, for a host that wants to
    /// show text in it: a TrueType program Titan reads, with what it says
    /// about its face.
    pub fn document_font_program(&self, key: &str) -> Option<DocumentFontProgram> {
        let font = self.source_fonts.get(key)?;
        let program = font.program.as_ref()?;
        Some(DocumentFontProgram {
            bytes: program.font.data.clone(),
            family: font.face.family.clone(),
            weight: font.weight_class(),
            italic: font.is_italic(),
        })
    }

    /// [`Self::move_text_block`] for recognised words on a scan.
    pub fn move_text_block_on_scan(
        &mut self,
        element_ids: Vec<u32>,
        bounds: PdfCanvasBounds,
        colors: ScanColors,
    ) -> Result<PdfCanvasBatchEditOutcome> {
        self.rewrite_text_block(&element_ids, None, Some(bounds), Some(colors), &[], None)
    }

    /// Where to read a block of recognised words' paper and ink from: the page
    /// it is on and the words' bounds, which the page's drawing shows.
    ///
    /// `None` unless some of the runs are recognised words on a page that still
    /// shows what they were read from. Only those words are read: text a
    /// retype set has no pixels of its own.
    pub fn scan_under_block(&self, element_ids: &[u32]) -> Option<(u32, PdfCanvasBounds)> {
        let (page_index, _) = self.resolve_selection(element_ids).ok()?;
        let page = self.page(page_index).ok()?;
        if page.mode == PdfCanvasPageMode::EditableBlank {
            return None;
        }
        let wanted: HashSet<u32> = element_ids.iter().copied().collect();
        let words: Vec<&PdfCanvasElement> = page
            .elements
            .iter()
            .filter(|element| {
                wanted.contains(&element.id) && element.origin == PdfCanvasElementOrigin::Ocr
            })
            .collect();
        if words.is_empty() {
            return None;
        }
        let left = words
            .iter()
            .map(|word| word.bounds.left)
            .fold(f64::INFINITY, f64::min);
        let top = words
            .iter()
            .map(|word| word.bounds.top)
            .fold(f64::INFINITY, f64::min);
        let right = words
            .iter()
            .map(|word| word.bounds.right())
            .fold(f64::NEG_INFINITY, f64::max);
        let bottom = words
            .iter()
            .map(|word| word.bounds.bottom())
            .fold(f64::NEG_INFINITY, f64::max);
        let block = PdfCanvasBounds {
            left,
            top,
            width: right - left,
            height: bottom - top,
        };
        Some((page_index, block))
    }

    /// Rewrite a block: see [`Self::replace_text_block`]. `bounds` moves it:
    /// for text set at an angle, the box it is drawn turned from (its
    /// `frame`), moved on the page.
    #[allow(clippy::too_many_arguments)]
    fn rewrite_text_block(
        &mut self,
        element_ids: &[u32],
        text: Option<String>,
        bounds: Option<PdfCanvasBounds>,
        scan: Option<ScanColors>,
        formats: &[super::blocks::PdfTextFormat],
        layout: Option<super::blocks::PdfTextLayout>,
    ) -> Result<PdfCanvasBatchEditOutcome> {
        let (page_index, _) = self.resolve_selection(element_ids)?;
        let page_position = self.page_position(page_index)?;
        let turned = {
            let page = &self.pages[page_position];
            let wanted: HashSet<u32> = element_ids.iter().copied().collect();
            let angle = page
                .elements
                .iter()
                .find(|element| wanted.contains(&element.id))
                .map(|element| element.rotation_degrees)
                .unwrap_or(0.0);
            super::blocks::turned_text(page).into_iter().find(|turned| {
                let near = (turned.turn.degrees - angle.rem_euclid(360.0)).rem_euclid(360.0);
                near.min(360.0 - near) <= 0.5
                    && element_ids
                        .iter()
                        .all(|id| turned.page.elements.iter().any(|element| element.id == *id))
            })
        };
        let Some(turned) = turned else {
            let (new_ids, before) =
                self.rewrite_block_here(element_ids, text, bounds, scan, formats, layout)?;
            self.record_state(before, true);
            return self.batch_outcome(page_index, &new_ids, 0.0, 0.0, None, None);
        };

        // Text at an angle is rewritten in its own frame, where it runs level:
        // the page is swapped for that frame's view of it for the rewrite, and
        // what the rewrite changed there is set back on the page turned.
        let before = self.state();
        let turn = turned.turn;
        let level_before: HashSet<u32> = turned
            .page
            .elements
            .iter()
            .map(|element| element.id)
            .collect();
        let frames_before = turned.page.text_frames.clone();
        let level_bounds = match bounds {
            Some(asked) => {
                let block = super::blocks::detect_level_blocks(&turned.page)
                    .into_iter()
                    .find(|block| {
                        block.element_ids.len() == element_ids.len()
                            && element_ids.iter().all(|id| block.element_ids.contains(id))
                    })
                    .ok_or_else(|| {
                        CoreError::Encode(
                            "that text has changed since it was selected; select it again"
                                .to_string(),
                        )
                    })?;
                let placed = turn.place(block.clone());
                let (dx, dy) =
                    turn.level_step(asked.left - placed.frame.left, asked.top - placed.frame.top);
                Some(PdfCanvasBounds {
                    left: block.bounds.left + dx,
                    top: block.bounds.top + dy,
                    width: asked.width,
                    height: asked.height,
                })
            }
            None => None,
        };
        let real = std::mem::replace(&mut self.pages[page_position], turned.page);
        let rewritten =
            self.rewrite_block_here(element_ids, text, level_bounds, scan, formats, layout);
        let level_after = std::mem::replace(&mut self.pages[page_position], real);
        let (new_ids, _) = rewritten?;

        let page = &mut self.pages[page_position];
        let level_now: HashSet<u32> = level_after
            .elements
            .iter()
            .map(|element| element.id)
            .collect();
        page.elements.retain(|element| {
            !level_before.contains(&element.id) || level_now.contains(&element.id)
        });
        let mut z_index = page
            .elements
            .iter()
            .map(|element| element.z_index)
            .max()
            .unwrap_or(-1);
        let mut added: Vec<&PdfCanvasElement> = level_after
            .elements
            .iter()
            .filter(|element| !level_before.contains(&element.id))
            .collect();
        added.sort_by_key(|element| element.z_index);
        for element in added {
            let mut placed = if element.kind == PdfCanvasElementKind::VectorPath {
                turn.turn_path(element, super::blocks::Turn::page)
            } else {
                turn.page_run(element)
            };
            z_index = z_index.saturating_add(1);
            placed.z_index = z_index;
            page.elements.push(placed);
        }
        for tag in frames_before.keys() {
            if !level_after.text_frames.contains_key(tag) {
                page.text_frames.remove(tag);
            }
        }
        for (tag, frame) in &level_after.text_frames {
            if frames_before.get(tag) != Some(frame) {
                page.text_frames.insert(
                    *tag,
                    super::blocks::PdfTextFrame {
                        turn: turn.degrees,
                        ..frame.clone()
                    },
                );
            }
        }
        page.invalidate_index();
        self.refresh_page_text(page_position);
        self.recompute_text_ranges()?;
        self.record_state(before, true);
        self.batch_outcome(page_index, &new_ids, 0.0, 0.0, None, None)
    }

    /// Plan and make a block's rewrite on the page as it stands, without
    /// recording it: the ids of what now draws the block, and the state to
    /// record the change against.
    #[allow(clippy::too_many_arguments)]
    fn rewrite_block_here(
        &mut self,
        element_ids: &[u32],
        text: Option<String>,
        bounds: Option<PdfCanvasBounds>,
        scan: Option<ScanColors>,
        formats: &[super::blocks::PdfTextFormat],
        layout: Option<super::blocks::PdfTextLayout>,
    ) -> Result<(Vec<u32>, CanvasState)> {
        use super::blocks::{PdfTextAlignment, PdfTextFrame, ASCENT};
        use super::standard::StandardFace;

        let (page_index, _) = self.resolve_selection(element_ids)?;
        let page_position = self.page_position(page_index)?;
        let wanted: HashSet<u32> = element_ids.iter().copied().collect();
        let blocks = self.text_blocks(page_index)?;
        let block = blocks
            .iter()
            .find(|block| {
                block.element_ids.len() == wanted.len()
                    && block.element_ids.iter().all(|id| wanted.contains(id))
            })
            .cloned()
            .ok_or_else(|| {
                CoreError::Encode(
                    "that text has changed since it was selected; select it again".to_string(),
                )
            })?;
        if let Some(reason) = &block.refusal {
            return Err(CoreError::Encode(reason.clone()));
        }
        self.require_replaceable_page(page_position)?;
        if let Some(bounds) = bounds {
            self.validate_bounds(page_index, bounds)?;
        }
        // Recognised words on a page still showing its scan are pixels, not
        // runs a writer can blank: rewriting them means covering those pixels.
        let scanned = {
            let page = &self.pages[page_position];
            page.mode != PdfCanvasPageMode::EditableBlank
                && page
                    .elements
                    .iter()
                    .filter(|element| wanted.contains(&element.id))
                    .any(|element| element.origin == PdfCanvasElementOrigin::Ocr)
        };
        let scan = scanned.then(|| scan.unwrap_or(ScanColors::PLAIN));
        let retyped = text.is_some();
        let new_text = match text {
            Some(text) => normalize_block_text(&text)?,
            None => block.text.clone(),
        };
        // On a scan, what a retype leaves unchanged at the start stays the
        // scan's own pixels, not covered, not redrawn, so a character the
        // recognition misread, or a symbol no font here draws the way the
        // document printed it, is not replaced by the misreading.
        let keep = match (scan.as_ref(), retyped, bounds) {
            (Some(colors), true, None) => {
                kept_scan_prefix(&self.pages[page_position], &block, &new_text, colors)
            }
            _ => None,
        };

        let (drafts, styles, frame, old_tag, rule_sources) = {
            let page = &self.pages[page_position];
            let old_tag = page
                .elements
                .iter()
                .find(|element| wanted.contains(&element.id))
                .and_then(|element| element.block_index)
                .filter(|tag| page.text_frames.contains_key(tag));
            let stored = old_tag.and_then(|tag| page.text_frames.get(&tag)).cloned();
            let framed = stored.is_some();
            let mut frame = stored.unwrap_or_else(|| PdfTextFrame {
                left: block.bounds.left,
                baseline: block
                    .lines
                    .first()
                    .map_or(block.bounds.top + block.font_size * ASCENT, |line| {
                        line.baseline
                    }),
                width: block.bounds.width.max(block.font_size),
                line_height: block.line_height,
                alignment: block.alignment,
                first_line_indent: block.first_line_indent,
                hard_breaks: Vec::new(),
                turn: 0.0,
            });
            if let Some(bounds) = bounds {
                frame.baseline += bounds.top - block.bounds.top;
                frame.left = bounds.left;
                frame.width = bounds.width.max(1.0);
            }
            // How the block as a whole is set, where an editor changed it.
            // Before the frame is measured or grown below, because both of
            // those work from the edge the text is set against: a block just
            // made right-aligned has to grow leftwards from this point on.
            if let Some(layout) = layout {
                if let Some(alignment) = layout.alignment {
                    frame.alignment = alignment;
                }
                if let Some(indent) = layout.first_line_indent.filter(|indent| indent.is_finite()) {
                    frame.first_line_indent =
                        (indent.clamp(-10_000.0, 10_000.0) * 100.0).round() / 100.0;
                }
                if let Some(height) = layout
                    .line_height
                    .filter(|height| height.is_finite() && *height > 0.0)
                {
                    frame.line_height = (height.clamp(0.1, 10_000.0) * 100.0).round() / 100.0;
                }
            }

            // What the page says about each run beyond its own text state: how
            // far above its line it sits, how far apart its letters are set,
            // and the lines drawn with it. Recognised words say none of it;
            // their look is read off the scan below.
            let line_of: HashMap<u32, f64> = block
                .lines
                .iter()
                .flat_map(|line| line.element_ids.iter().map(|id| (*id, line.baseline)))
                .collect();
            let letter_gaps = if scan.is_none() {
                measured_letter_gaps(page, &block)
            } else {
                HashMap::new()
            };
            let (text_lines, rule_sources) = if scan.is_none() {
                lines_drawn_with(page, &block)
            } else {
                (HashMap::new(), Vec::new())
            };

            // One style per distinct way of drawing among the runs.
            let mut styles: Vec<BlockStyle> = Vec::new();
            let mut style_of: HashMap<u32, usize> = HashMap::new();
            for id in &block.element_ids {
                let Some(element) = page.elements.iter().find(|element| element.id == *id) else {
                    continue;
                };
                // The document's own font, by the name the whole document
                // knows it by: a run in a form names its font in the form's
                // resources, which mean nothing on the page.
                let font_name = match element.text_style.font_key.as_deref() {
                    Some(key) if self.source_fonts.contains_key(key) => Some(format!("={key}")),
                    _ if element.origin == PdfCanvasElementOrigin::PdfContent => None,
                    _ => element.font_name.clone(),
                };
                let size = super::blocks::run_size(element);
                // Rounded throughout, so runs that differ only in a producer's
                // last decimal place are one style rather than a dozen.
                let round = |value: f64, step: f64| (value / step).round() * step;
                let rise = line_of
                    .get(id)
                    .map(|baseline| baseline - super::blocks::element_baseline(element))
                    .filter(|rise| rise.abs() >= 0.04 * size)
                    .map_or(0.0, |rise| round(rise, 0.01));
                let mut text = PdfTextRunStyle {
                    font_key: None,
                    letter_spacing: round(
                        element.text_style.letter_spacing
                            + letter_gaps.get(id).copied().unwrap_or(0.0),
                        0.001,
                    ),
                    word_spacing: round(element.text_style.word_spacing, 0.001),
                    horizontal_scale: 1.0,
                    rise,
                    render_mode: element.text_style.render_mode,
                    stroke_color: element.text_style.stroke_color,
                    stroke_width: round(element.text_style.stroke_width, 0.01),
                    underline: None,
                    strikethrough: None,
                    structure: None,
                    anchored: false,
                };
                if let Some((underline, strikethrough)) = text_lines.get(id) {
                    text.underline = underline.clone();
                    text.strikethrough = strikethrough.clone();
                }
                let style = BlockStyle {
                    font_name,
                    size,
                    color: element.color,
                    skew: round(element.skew, 0.001),
                    stretch: round(set_run_stretch(element), 0.001),
                    embolden: round(element.embolden, 0.01),
                    text,
                    opacity: round(element.opacity, 0.001),
                };
                let index = match styles.iter().position(|known| *known == style) {
                    Some(index) => index,
                    None => {
                        styles.push(style);
                        styles.len() - 1
                    }
                };
                style_of.insert(*id, index);
            }
            if styles.is_empty() {
                styles.push(BlockStyle {
                    font_name: block.font_key.as_ref().map(|key| format!("={key}")),
                    size: block.font_size,
                    color: block.color,
                    skew: 0.0,
                    stretch: 1.0,
                    embolden: 0.0,
                    text: PdfTextRunStyle::default(),
                    opacity: 1.0,
                });
            }
            // Recognised words have no face or colour of their own; they were
            // read off pixels. The new text is set in the face that draws them
            // most as the scan shows them, family, weight, lean, as narrow or
            // as wide as their letters ran, at the size they were printed at,
            // in the ink they were printed in.
            if let Some(colors) = scan.as_ref() {
                let (font_name, stretch, embolden) =
                    match printed_type(page, &block, colors, &self.fonts) {
                        Some(printed) => {
                            (printed.face.font_name(), printed.stretch, printed.embolden)
                        }
                        None => {
                            // Nothing that could be drawn and compared: strokes a
                            // seventh of an em or thicker were printed bold: a
                            // regular sans stem is under a tenth, a bold one about a
                            // seventh.
                            let bold = colors
                                .stroke
                                .is_some_and(|stroke| stroke / block.font_size.max(0.1) > 0.115);
                            let name = format!("@{}", StandardFace::HelveticaBold.base_font());
                            (bold.then_some(name), 1.0, 0.0)
                        }
                    };
                styles = vec![BlockStyle {
                    font_name,
                    size: block.font_size,
                    color: Some(colors.ink),
                    skew: 0.0,
                    stretch,
                    embolden,
                    text: PdfTextRunStyle::default(),
                    opacity: 1.0,
                }];
                style_of = block.element_ids.iter().map(|id| (*id, 0)).collect();
            }
            let old_chars: Vec<char> = block.text.chars().collect();
            let old_styles: Vec<usize> = block
                .char_elements
                .iter()
                .map(|id| style_of.get(id).copied().unwrap_or(0))
                .collect();
            let new_chars: Vec<char> = new_text.chars().collect();
            let fallback = style_of.get(&block.id).copied().unwrap_or(0);
            let mut styled = inherit_styles(&old_chars, &old_styles, &new_chars, fallback);
            // Formatting asked for over the new text, where it differs from
            // what each character inherited.
            let largest = |styled: &[(char, usize)], styles: &[BlockStyle]| {
                styled
                    .iter()
                    .map(|(_, style)| styles[*style].size)
                    .fold(0.0_f64, f64::max)
            };
            let was_largest = largest(&styled, &styles);
            self.apply_formats(&mut styled, &mut styles, formats);
            // Type set larger needs its lines further apart, and type set
            // smaller leaves a hole between them. Unless a line height was
            // asked for outright, the block's pitch follows the size of its
            // largest text, which is what it was set from to begin with.
            let now_largest = largest(&styled, &styles);
            if layout.and_then(|layout| layout.line_height).is_none()
                && was_largest > 0.01
                && now_largest > 0.01
                && (now_largest - was_largest).abs() > 0.01
            {
                frame.line_height =
                    ((frame.line_height * now_largest / was_largest) * 100.0).round() / 100.0;
            }

            let mut resolver = FaceResolver::new(
                &styles,
                &self.source_fonts,
                &self.fonts,
                Hint::of(&new_text),
            );
            resolver.settle_substitutes(&styled);
            let mut missing: Vec<char> = Vec::new();
            for (character, style) in &styled {
                if !character.is_whitespace()
                    && resolver.face(*style, *character).is_none()
                    && !missing.contains(character)
                {
                    missing.push(*character);
                }
            }
            if !missing.is_empty() {
                let list = missing
                    .iter()
                    .map(|character| format!("{character:?}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                return Err(CoreError::Encode(format!(
                    "{list} cannot be drawn by this document's fonts, the standard PDF fonts or any font on this device; add a font that has {} and try again",
                    if missing.len() == 1 { "it" } else { "them" }
                )));
            }

            // A producer's spaces at either end of a line belong to the box, not
            // to the text: a space after "INVOICE" boxed the word a space wider,
            // and set against the right margin it came back a space further
            // right. Until a frame has been set, the frame is the ink.
            if !framed {
                let edge = |ids: &[u32], from_start: bool| -> f64 {
                    let ordered: Vec<&u32> = if from_start {
                        ids.iter().collect()
                    } else {
                        ids.iter().rev().collect()
                    };
                    let mut total = 0.0;
                    for id in ordered {
                        let Some(element) = page.elements.iter().find(|element| element.id == *id)
                        else {
                            break;
                        };
                        let style = style_of.get(id).copied().unwrap_or(fallback);
                        let text = element.text.as_deref().unwrap_or_default();
                        let glyphs: Vec<char> = if from_start {
                            text.chars().collect()
                        } else {
                            text.chars().rev().collect()
                        };
                        let spaces = glyphs.iter().take_while(|c| c.is_whitespace()).count();
                        total += glyphs[..spaces]
                            .iter()
                            .map(|character| resolver.advance(style, *character))
                            .sum::<f64>();
                        if spaces < glyphs.len() {
                            break;
                        }
                    }
                    total
                };
                let least = |values: Vec<f64>| values.into_iter().fold(f64::INFINITY, f64::min);
                let leading = least(
                    block
                        .lines
                        .iter()
                        .map(|line| edge(&line.element_ids, true))
                        .collect(),
                );
                let trailing = least(
                    block
                        .lines
                        .iter()
                        .map(|line| edge(&line.element_ids, false))
                        .collect(),
                );
                if leading.is_finite()
                    && trailing.is_finite()
                    && leading + trailing > 0.0
                    && frame.width - leading - trailing >= 1.0
                {
                    frame.left += leading;
                    frame.width -= leading + trailing;
                }
            }

            // A block's box is measured from where the producer put its glyphs,
            // and this frame sets text with the widths of the faces that will
            // draw it. The two rarely agree to the point: a space a producer
            // drew as a narrow gap measures a full space here. A line that
            // filled its box then comes out a hair too wide and wraps: on a
            // move that changed nothing but where the block sits, which is how
            // this was found. So until a new width is asked for, every line the
            // block already has fits its frame.
            let keeps_width =
                bounds.is_none_or(|asked| (asked.width - block.bounds.width).abs() <= 0.5);
            if !framed && keeps_width {
                let widest = block
                    .lines
                    .iter()
                    .enumerate()
                    .map(|(index, line)| {
                        let indent = if index == 0 {
                            frame.first_line_indent.max(0.0)
                        } else {
                            0.0
                        };
                        // Each run's own text in its own style, with a space
                        // wherever the producer left a word gap between runs:
                        // what the line measures once it is set again. Every
                        // character measured in the widest style on its line
                        // made a paragraph that opens with a bold word too wide
                        // for its box, and widening it re-flowed the paragraph.
                        let runs: Vec<&PdfCanvasElement> = line
                            .element_ids
                            .iter()
                            .filter_map(|id| page.elements.iter().find(|element| element.id == *id))
                            .collect();
                        let mut width = indent;
                        // The space set after the line's last letter is not
                        // part of what the line measures.
                        let mut after_last = 0.0;
                        for (position, element) in runs.iter().enumerate() {
                            let style = style_of.get(&element.id).copied().unwrap_or(fallback);
                            let mut text = element.text.as_deref().unwrap_or_default();
                            if position == 0 {
                                text = text.trim_start();
                            }
                            if position + 1 == runs.len() {
                                text = text.trim_end();
                            }
                            if let Some(prior) = position.checked_sub(1).map(|at| runs[at]) {
                                let size = super::blocks::run_size(prior)
                                    .max(super::blocks::run_size(element));
                                let prior_text = prior.text.as_deref().unwrap_or_default();
                                if element.bounds.left - prior.bounds.right() > 0.2 * size
                                    && !prior_text.ends_with(char::is_whitespace)
                                    && !text.starts_with(char::is_whitespace)
                                {
                                    width += resolver.advance(style, ' ');
                                }
                            }
                            width += text
                                .chars()
                                .map(|character| resolver.advance(style, character))
                                .sum::<f64>();
                            if !text.is_empty() {
                                after_last = styles[style].text.letter_spacing.max(0.0);
                            }
                        }
                        width - after_last
                    })
                    .fold(0.0, f64::max);
                // Widened from the edge the text is set against: right-aligned
                // text keeps its right edge and centred text its centre, or an
                // unchanged rewrite of a heading lands a few points off.
                let extra = widest - frame.width;
                if extra > 0.0 {
                    match frame.alignment {
                        PdfTextAlignment::Right => frame.left -= extra,
                        PdfTextAlignment::Center => frame.left -= extra / 2.0,
                        PdfTextAlignment::Left | PdfTextAlignment::Justify => {}
                    }
                    frame.width = widest;
                }
            }

            // A one-line block grows as it is typed into before it wraps, the
            // way a text box in any editor does: to the right for left-aligned
            // text, out from its centre for a centred title, leftwards for text
            // set against the right margin, never past the page's margins or
            // into the next thing on its row.
            //
            // A block whose lines each stand alone: a name over a name, an
            // amount over its tax: grows the same way, by its widest line.
            let lines_stand_alone = block.lines.len() == block.text.split('\n').count();
            if !framed
                && bounds.is_none()
                && keep.as_ref().is_none_or(|kept| kept.fresh_line)
                && lines_stand_alone
            {
                let natural: f64 = styled
                    .split(|(character, _)| *character == '\n')
                    .map(|line| {
                        let after_last = line
                            .iter()
                            .rev()
                            .find(|(character, _)| !character.is_whitespace())
                            .map_or(0.0, |(_, style)| {
                                styles[*style].text.letter_spacing.max(0.0)
                            });
                        line.iter()
                            .map(|(character, style)| resolver.advance(*style, *character))
                            .sum::<f64>()
                            - after_last
                    })
                    .fold(0.0, f64::max);
                if natural > frame.width {
                    let margin = super::blocks::page_margin(page.width, &blocks);
                    match frame.alignment {
                        PdfTextAlignment::Left | PdfTextAlignment::Justify => {
                            let room = room_to_the_right(page, &block, &blocks);
                            frame.width = natural.min(room).max(frame.width);
                        }
                        PdfTextAlignment::Center => {
                            // Out from the centre while there is room on both
                            // sides; along the row, away from whatever stands
                            // on one side, once there is not.
                            let center = frame.left + frame.width / 2.0;
                            let (lowest, highest) = row_limits(page, &block, &blocks, margin);
                            let width = natural
                                .min((highest - lowest).max(frame.width))
                                .max(frame.width);
                            let mut left = center - width / 2.0;
                            if left < lowest {
                                left = lowest;
                            }
                            if left + width > highest {
                                left = (highest - width).max(lowest.min(frame.left));
                            }
                            frame.left = left;
                            frame.width = width;
                        }
                        PdfTextAlignment::Right => {
                            let right = frame.left + frame.width;
                            let room = room_to_the_left(page, &block, &blocks).min(right - margin);
                            let width = natural.min(room).max(frame.width);
                            frame.left = right - width;
                            frame.width = width;
                        }
                    }
                }
            }

            // All of the text; or, when a scanned block's start is kept, only
            // what follows it. The rest of the kept line's paragraph flows on
            // from where the kept pixels end, since they cannot move; the
            // paragraphs after it are set the way the block sets them.
            let advance = |style: usize, character: char| resolver.advance(style, character);
            let trailing = |style: usize| styles[style].text.letter_spacing;
            let (lines, laid_text, first_line) = match &keep {
                None => (
                    super::reflow::lay_out_with(
                        &styled,
                        super::reflow::Frame {
                            left: frame.left,
                            baseline: frame.baseline,
                            width: frame.width,
                            line_height: frame.line_height,
                            alignment: frame.alignment,
                            first_line_indent: frame.first_line_indent,
                        },
                        &advance,
                        &trailing,
                    ),
                    new_text.clone(),
                    0,
                ),
                Some(kept) => {
                    let rest = &styled[kept.chars.min(styled.len())..];
                    let (opening, after) = if kept.fresh_line {
                        (None, Some(rest))
                    } else {
                        match rest.iter().position(|(character, _)| *character == '\n') {
                            Some(at) => (Some(&rest[..at]), Some(&rest[at + 1..])),
                            None => (Some(rest), None),
                        }
                    };
                    let mut lines = Vec::new();
                    if let Some(opening) = opening {
                        let natural: f64 = opening
                            .iter()
                            .map(|(character, style)| advance(*style, *character))
                            .sum();
                        let indent = (kept.edge - frame.left).max(0.0);
                        let room = room_to_the_right(page, &block, &blocks) + block.bounds.left
                            - frame.left;
                        let width = frame.width.max((indent + natural).min(room));
                        if matches!(
                            frame.alignment,
                            PdfTextAlignment::Left | PdfTextAlignment::Justify
                        ) {
                            frame.width = width;
                        }
                        lines = super::reflow::lay_out_with(
                            opening,
                            super::reflow::Frame {
                                left: frame.left,
                                baseline: kept.baseline,
                                width,
                                line_height: frame.line_height,
                                alignment: PdfTextAlignment::Left,
                                first_line_indent: indent,
                            },
                            &advance,
                            &trailing,
                        );
                    }
                    if let Some(after) = after {
                        let mut more = super::reflow::lay_out_with(
                            after,
                            super::reflow::Frame {
                                left: frame.left,
                                baseline: kept.baseline + lines.len() as f64 * frame.line_height,
                                width: frame.width,
                                line_height: frame.line_height,
                                alignment: frame.alignment,
                                first_line_indent: 0.0,
                            },
                            &advance,
                            &trailing,
                        );
                        // After the kept line's own paragraph, a break; after a
                        // kept break, the break is already the kept block's.
                        if let Some(first) = more.first_mut() {
                            first.hard_break = !kept.fresh_line;
                        }
                        lines.extend(more);
                    }
                    let laid_text: String = rest.iter().map(|(character, _)| *character).collect();
                    (lines, laid_text, kept.line)
                }
            };
            frame.hard_breaks = keep
                .iter()
                .flat_map(|kept| kept.breaks.iter().copied())
                .chain(
                    lines
                        .iter()
                        .enumerate()
                        .filter(|(_, line)| line.hard_break)
                        .map(|(index, _)| (index + first_line) as u32),
                )
                .collect();
            // A word wider than the frame has a line to itself and stands out
            // of it to the right. The frame is widened to hold it: a frame
            // that does not hold its own runs is read as one the page moved
            // out from under, and the block fell apart. The W-9's "–" box
            // retyped longer read back as a list marker, its last word joined
            // to the label below.
            let reach = lines
                .iter()
                .filter_map(|line| line.pieces.last())
                .map(|piece| {
                    piece.x + piece.width - trailing(piece.style).clamp(0.0, piece.width.max(0.0))
                })
                .fold(f64::NEG_INFINITY, f64::max);
            if reach > frame.left + frame.width + 0.01 {
                frame.width = reach - frame.left;
            }

            let mut drafts: Vec<TextDraft> = Vec::new();
            for (line_number, line) in lines.iter().enumerate() {
                // How far apart a reader takes the line's letters to be set,
                // in ems: on a line of nothing but one-letter words, ". . . .
                // 5", the gaps between them are all it has to go on.
                let letter_gap = super::blocks::letter_gap_of(
                    &line
                        .pieces
                        .iter()
                        .map(|piece| {
                            (
                                piece.text.as_str(),
                                piece.x,
                                piece.x + piece.width,
                                styles[piece.style].size,
                            )
                        })
                        .collect::<Vec<_>>(),
                );
                for (index, piece) in line.pieces.iter().enumerate() {
                    // A word the document's font can only partly draw is split
                    // where the face changes, each part placed where it falls.
                    let mut x = piece.x;
                    let mut current: Option<TextDraft> = None;
                    for character in piece.text.chars() {
                        let face = resolver
                            .face(piece.style, character)
                            .unwrap_or(Face::Standard(StandardFace::Helvetica));
                        let width = resolver.advance(piece.style, character);
                        match current.as_mut() {
                            Some(draft) if draft.face == face => {
                                draft.text.push(character);
                                draft.width += width;
                            }
                            _ => {
                                if let Some(done) = current.take() {
                                    drafts.push(done);
                                }
                                current = Some(TextDraft {
                                    text: character.to_string(),
                                    face,
                                    x,
                                    width,
                                    // A superscript stays up, a subscript down.
                                    baseline: line.baseline - styles[piece.style].text.rise,
                                    style: piece.style,
                                    line: line_number as u32,
                                    spaces_after: String::new(),
                                });
                            }
                        }
                        x += width;
                    }
                    if let Some(mut done) = current.take() {
                        // One space is what the gap to the next word already
                        // says. More are written after the word, so the text
                        // reads back with every one of them: in a face that
                        // can draw a space, or the save would refuse. So is
                        // one where the gap is hardly wider than a gap between
                        // letters, which no reader can tell from none: Figma's
                        // Manrope sets its space a fifth of an em, and "Royal
                        // Fuchsia" came back "RoyalFuchsia"; the W-9 squeezes
                        // one space to half its width. A line read as set a
                        // letter at a time needs its spaces wider by as much
                        // as its letters stand apart.
                        let spaces = piece.spaces_after.chars().count();
                        let narrow = line.pieces.get(index + 1).is_some_and(|next| {
                            let size = styles[piece.style]
                                .size
                                .min(styles[next.style].size)
                                .max(0.1);
                            next.x - (piece.x + piece.width)
                                <= 1.1 * (super::blocks::WORD_GAP + letter_gap) * size
                        });
                        if (spaces >= 2 || (spaces == 1 && narrow))
                            && resolver.face_draws(&done.face, ' ')
                        {
                            done.spaces_after = piece.spaces_after.clone();
                        }
                        drafts.push(done);
                    }
                }
            }
            shape_fallback_widths(&mut drafts, &|style| {
                styles[style].size * styles[style].stretch
            });
            if super::bidi::has_rtl(&laid_text) {
                drafts = order_for_reading(drafts, &laid_text, &lines, &advance);
            }
            // Laid out from the kept line on, so numbered from it.
            for draft in &mut drafts {
                draft.line += first_line as u32;
            }
            // Kept pixels cannot move, so the frame is where the text now
            // stands: from the kept words to the end of what follows them.
            if keep.as_ref().is_some_and(|kept| !kept.fresh_line) {
                let left = drafts
                    .iter()
                    .map(|draft| draft.x)
                    .fold(block.bounds.left, f64::min);
                let right = drafts
                    .iter()
                    .map(|draft| draft.x + draft.width)
                    .fold(block.bounds.right(), f64::max);
                frame.left = left;
                frame.width = (right - left).max(1.0);
            }
            if std::env::var_os("DBG_DRAFTS").is_some() {
                for draft in &drafts {
                    let face = match &draft.face {
                        Face::Source(key) => format!("source {key}"),
                        Face::Standard(face) => format!("standard {}", face.base_font()),
                        Face::Embedded(face) => format!("embedded {}", face.0.key()),
                    };
                    let style = &styles[draft.style];
                    eprintln!(
                        "DBG_DRAFTS {:?} x {:.2} w {:.2} style {} after {:?} {face} size {:.3} stretch {:.4} ls {:.4} ws {:.4}",
                        draft.text, draft.x, draft.width, draft.style, draft.spaces_after,
                        style.size, style.stretch, style.text.letter_spacing, style.text.word_spacing
                    );
                }
            }
            (drafts, styles, frame, old_tag, rule_sources)
        };

        let before = self.state();
        let mut z_index = self.pages[page_position]
            .elements
            .iter()
            .map(|element| element.z_index)
            .max()
            .unwrap_or(-1);
        // On a scan, removing the recognised words removes nothing a reader
        // sees: the words are in the picture. They are covered in the paper
        // they were printed on, and the new text is set over the cover.
        let covers: Vec<PdfCanvasElement> = match scan.as_ref() {
            Some(colors) => {
                let (page_width, page_height) = {
                    let page = &self.pages[page_position];
                    (page.width, page.height)
                };
                // The words' box and whatever of their ink runs past it: the
                // edge of a letter the recognition box cut through: padded.
                let pad = 0.12 * block.font_size;
                let inked = colors.ink_bounds.unwrap_or(block.bounds);
                let (ink_left, ink_top) = (
                    block.bounds.left.min(inked.left),
                    block.bounds.top.min(inked.top),
                );
                let (ink_right, ink_bottom) = (
                    block.bounds.right().max(inked.right()),
                    block.bounds.bottom().max(inked.bottom()),
                );
                // The margin goes into paper only: never over a letter beside
                // the words that recognition did not read, or the line above.
                let (left, top, right, bottom) = match colors.mask.as_ref() {
                    Some(mask) => (
                        mask.clear_across(ink_top, ink_bottom, ink_left, ink_left - pad),
                        mask.clear_down(ink_left, ink_right, ink_top, ink_top - pad),
                        mask.clear_across(ink_top, ink_bottom, ink_right, ink_right + pad),
                        mask.clear_down(ink_left, ink_right, ink_bottom, ink_bottom + pad),
                    ),
                    None => (
                        ink_left - pad,
                        ink_top - pad,
                        ink_right + pad,
                        ink_bottom + pad,
                    ),
                };
                let (left, top) = (left.max(0.0), top.max(0.0));
                let (right, bottom) = (right.min(page_width), bottom.min(page_height));
                let mut areas: Vec<(f64, f64, f64, f64)> = Vec::new();
                match &keep {
                    None => areas.push((left, top, right, bottom)),
                    Some(kept) => {
                        // The kept pixels stay: what is removed from the line
                        // they end on is covered from where its pixels start,
                        // and every line below it whole.
                        let line_top = |number: usize| {
                            if number == 0 {
                                top
                            } else {
                                (block.lines[number].bounds.top - pad).max(0.0)
                            }
                        };
                        if kept.removes_on_line && kept.line < block.lines.len() {
                            let from = if kept.fresh_line {
                                left
                            } else {
                                kept.cover_from.max(left)
                            };
                            let line_bottom = if kept.line + 1 >= block.lines.len() {
                                bottom
                            } else {
                                (block.lines[kept.line].bounds.bottom() + pad).min(page_height)
                            };
                            if right - from > 0.01 {
                                areas.push((from, line_top(kept.line), right, line_bottom));
                            }
                        }
                        if kept.line + 1 < block.lines.len() {
                            areas.push((left, line_top(kept.line + 1), right, bottom));
                        }
                    }
                }
                let byte = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
                let paper = super::image::solid_color_image(
                    byte(colors.paper.red),
                    byte(colors.paper.green),
                    byte(colors.paper.blue),
                )?;
                let mut covers = Vec::with_capacity(areas.len());
                for (area_left, area_top, area_right, area_bottom) in areas {
                    z_index = z_index.saturating_add(1);
                    covers.push(cover_element(
                        self.take_element_id()?,
                        page_index,
                        PdfCanvasBounds {
                            left: area_left,
                            top: area_top,
                            width: (area_right - area_left).max(0.01),
                            height: (area_bottom - area_top).max(0.01),
                        },
                        paper.clone(),
                        z_index,
                    ));
                }
                covers
            }
            None => Vec::new(),
        };
        // Lines drawn with the words: an underline, a line struck through.
        // On a scan they run under every line of the block: read off the scan,
        // or carried from the ones an earlier rewrite drew with this block,
        // which go with its old runs. Anywhere else each run carries its own,
        // found with the runs' other styles above.
        let rule_marks: Vec<u32> = old_tag
            .map(|old| {
                self.pages[page_position]
                    .elements
                    .iter()
                    .filter(|element| {
                        matches!(
                            element.kind,
                            PdfCanvasElementKind::Image | PdfCanvasElementKind::VectorPath
                        ) && element.origin == PdfCanvasElementOrigin::User
                            && element.block_index == Some(old)
                    })
                    .map(|element| element.id)
                    .collect()
            })
            .unwrap_or_default();
        let read_rules = match scan.as_ref() {
            Some(colors) => printed_rules(&block, colors),
            None => Vec::new(),
        };
        let rules = if scan.is_none() {
            Vec::new()
        } else if read_rules.is_empty() {
            let mut carried: Vec<Rule> = Vec::new();
            for mark in self.pages[page_position]
                .elements
                .iter()
                .filter(|element| rule_marks.contains(&element.id))
            {
                let Some(line) = block.lines.iter().min_by(|a, b| {
                    (a.baseline - mark.bounds.top)
                        .abs()
                        .total_cmp(&(b.baseline - mark.bounds.top).abs())
                }) else {
                    continue;
                };
                let rule = Rule {
                    offset: mark.bounds.top - line.baseline,
                    thickness: mark.bounds.height,
                    right: f64::NEG_INFINITY,
                };
                if !carried.iter().any(|known| {
                    (known.offset - rule.offset).abs() < 0.1 * block.font_size.max(0.1)
                }) {
                    carried.push(rule);
                }
            }
            carried
        } else {
            read_rules
        };
        // The tag the new runs share. Never one a frame or a recognised block
        // on this page already uses, or two blocks would gather as one.
        let mut tag = self.take_element_id()?;
        while self.pages[page_position].text_frames.contains_key(&tag)
            || self.pages[page_position]
                .elements
                .iter()
                .any(|element| element.block_index == Some(tag))
        {
            tag = self.take_element_id()?;
        }
        let kept_count = keep.as_ref().map_or(0, |kept| {
            kept.whole.len() + usize::from(kept.part.is_some())
        });
        let mut created = Vec::with_capacity(drafts.len());
        let mut created_styles = Vec::with_capacity(drafts.len());
        for (word, draft) in drafts.into_iter().enumerate() {
            let style = &styles[draft.style];
            let (font_name, font_key) = match &draft.face {
                Face::Source(key) => (Some(format!("={key}")), Some(key.clone())),
                Face::Standard(face) => (Some(format!("@{}", face.base_font())), None),
                Face::Embedded(face) => (Some(format!("+{}", face.0.key())), None),
            };
            z_index = z_index.saturating_add(1);
            let id = self.take_element_id()?;
            let mut element = block_text_element(BlockTextElement {
                id,
                page_index,
                text: draft.text,
                font_name,
                font_size: style.size,
                color: style.color,
                bounds: PdfCanvasBounds {
                    left: draft.x,
                    top: draft.baseline - style.size * ASCENT,
                    width: draft.width.max(0.01),
                    height: style.size,
                },
                z_index,
                block: tag,
                line: draft.line,
                word: (word + kept_count) as u32,
                skew: style.skew,
                embolden: style.embolden,
                text_style: PdfTextRunStyle {
                    font_key,
                    horizontal_scale: style.stretch,
                    ..style.text.clone()
                },
            });
            element.opacity = style.opacity;
            element.text_suffix = draft.spaces_after;
            created.push(element);
            created_styles.push(draft.style);
        }

        // Each run's own lines, under or through the words that carry them:
        // one line across neighbouring words that carry the same one, as a
        // word processor underlines the space between two underlined words
        // and stops at the first word that is not.
        let mut rule_elements = Vec::new();
        {
            struct Span {
                /// The last run the line was drawn with, by its place in
                /// `created`.
                last: usize,
                left: f64,
                right: f64,
                baseline: f64,
                rule: PdfTextLine,
            }
            let mut spans: Vec<Span> = Vec::new();
            let mut previous_on_line: HashMap<u32, usize> = HashMap::new();
            for (index, (element, style)) in created.iter().zip(&created_styles).enumerate() {
                if element
                    .text
                    .as_deref()
                    .is_none_or(|text| text.trim().is_empty())
                {
                    continue;
                }
                let text = &styles[*style].text;
                let previous = previous_on_line.insert(element.line_index.unwrap_or(0), index);
                // On the line the run is set on, not the one it is raised to.
                let baseline = element.bounds.top + element.bounds.height * ASCENT + text.rise;
                // The space after the last letter is not ink.
                let right = element.bounds.right() - text.letter_spacing.max(0.0);
                for rule in [&text.underline, &text.strikethrough].into_iter().flatten() {
                    let continues = previous.and_then(|previous| {
                        spans.iter_mut().find(|span| {
                            span.last == previous
                                && (span.rule.offset - rule.offset).abs()
                                    < 0.05 * element.bounds.height
                                && span.rule.color == rule.color
                        })
                    });
                    match continues {
                        Some(span) => {
                            span.last = index;
                            span.left = span.left.min(element.bounds.left);
                            span.right = span.right.max(right);
                            span.rule.thickness = span.rule.thickness.max(rule.thickness);
                        }
                        None => spans.push(Span {
                            last: index,
                            left: element.bounds.left,
                            right,
                            baseline,
                            rule: rule.clone(),
                        }),
                    }
                }
            }
            for Span {
                left,
                right,
                baseline,
                rule,
                ..
            } in spans
            {
                if right <= left {
                    continue;
                }
                z_index = z_index.saturating_add(1);
                let thickness = rule.thickness.max(0.01);
                let mut mark = rule_element(
                    self.take_element_id()?,
                    page_index,
                    PdfCanvasBounds {
                        left,
                        top: baseline + rule.offset - thickness / 2.0,
                        width: right - left,
                        height: thickness,
                    },
                    rule.color.unwrap_or(PdfCanvasColor {
                        red: 0.0,
                        green: 0.0,
                        blue: 0.0,
                    }),
                    z_index,
                );
                mark.block_index = Some(tag);
                rule_elements.push(mark);
            }
        }

        // The lines drawn with a scan's words, with each line's new words, in
        // their ink, as far as they reach, and on the line the kept pixels end
        // on, from where their own lines were covered.
        if !rules.is_empty() {
            let color = styles
                .first()
                .and_then(|style| style.color)
                .unwrap_or(PdfCanvasColor {
                    red: 0.0,
                    green: 0.0,
                    blue: 0.0,
                });
            let mut lines: std::collections::BTreeMap<u32, (f64, f64, f64)> =
                std::collections::BTreeMap::new();
            for element in &created {
                if element
                    .text
                    .as_deref()
                    .is_none_or(|text| text.trim().is_empty())
                {
                    continue;
                }
                let baseline = element.bounds.top + element.bounds.height * ASCENT;
                let entry = lines.entry(element.line_index.unwrap_or(0)).or_insert((
                    f64::INFINITY,
                    f64::NEG_INFINITY,
                    baseline,
                ));
                entry.0 = entry.0.min(element.bounds.left);
                entry.1 = entry.1.max(element.bounds.right());
            }
            let kept_line = keep
                .as_ref()
                .filter(|kept| !kept.fresh_line)
                .map(|kept| kept.line as u32);
            if let Some(kept) = keep.as_ref().filter(|kept| !kept.fresh_line) {
                if let Some(entry) = lines.get_mut(&(kept.line as u32)) {
                    entry.0 = entry.0.min(kept.cover_from);
                }
            }
            for (line, (left, right, baseline)) in lines {
                if right <= left {
                    continue;
                }
                for rule in &rules {
                    // Where the scan's own line stays, under kept words on
                    // the line it was read from, the drawn one goes on from
                    // its end: begun at the new words, it left a gap the
                    // width of the space before them.
                    let left = if kept_line == Some(line) && line == 0 && rule.right.is_finite() {
                        left.min(rule.right)
                    } else {
                        left
                    };
                    z_index = z_index.saturating_add(1);
                    let mut mark = rule_element(
                        self.take_element_id()?,
                        page_index,
                        PdfCanvasBounds {
                            left,
                            top: baseline + rule.offset,
                            width: right - left,
                            height: rule.thickness.max(0.01),
                        },
                        color,
                        z_index,
                    );
                    mark.block_index = Some(tag);
                    rule_elements.push(mark);
                }
            }
        }

        // A word kept in part stays a recognised word, over the part kept.
        let part = match keep.as_ref().and_then(|kept| kept.part.as_ref()) {
            Some(kept_part) => {
                let original = self.element(kept_part.id)?.clone();
                // The whole word, where it came from the file, is taken out of
                // it; the part is a word of its own, written anew.
                Some(PdfCanvasElement {
                    id: self.take_element_id()?,
                    text: Some(kept_part.text.clone()),
                    text_prefix: String::new(),
                    text_suffix: String::new(),
                    bounds: kept_part.bounds,
                    block_index: Some(tag),
                    line_index: Some(kept_part.line as u32),
                    word_index: Some(keep.as_ref().map_or(0, |kept| kept.whole.len()) as u32),
                    source_operation: None,
                    source_string: None,
                    source_stream: None,
                    ..original
                })
            }
            None => None,
        };
        // Where each word kept whole now sits in the block: line, then word.
        let kept_whole: HashMap<u32, (u32, u32)> = keep
            .as_ref()
            .map(|kept| {
                kept.whole
                    .iter()
                    .enumerate()
                    .map(|(word, (id, line))| (*id, (*line as u32, word as u32)))
                    .collect()
            })
            .unwrap_or_default();
        let mut new_ids: Vec<u32> = keep
            .iter()
            .flat_map(|kept| kept.whole.iter().map(|(id, _)| *id))
            .collect();
        new_ids.extend(part.as_ref().map(|element| element.id));
        new_ids.extend(created.iter().map(|element| element.id));
        let last_word = keep.as_ref().and_then(|kept| kept.last_word);
        let page = &mut self.pages[page_position];
        page.elements.retain(|element| {
            (!wanted.contains(&element.id) || kept_whole.contains_key(&element.id))
                && !rule_marks.contains(&element.id)
                && !rule_sources.contains(&element.id)
        });
        for element in page.elements.iter_mut() {
            if let Some((line, word)) = kept_whole.get(&element.id) {
                element.block_index = Some(tag);
                element.line_index = Some(*line);
                element.word_index = Some(*word);
            }
            // A separator recognition read after the last kept word goes when
            // the new text follows it straight on. Its box stays: a recognised
            // word stands for pixels, and moving its box would claim others.
            if let Some((id, _, false)) = last_word {
                if element.id == id {
                    element.text_suffix.clear();
                }
            }
        }
        if let Some(old) = old_tag {
            page.text_frames.remove(&old);
        }
        if !new_ids.is_empty() {
            page.text_frames.insert(tag, frame);
        }
        page.elements.extend(covers);
        page.elements.extend(part);
        page.elements.extend(created);
        page.elements.extend(rule_elements);
        page.invalidate_index();
        self.refresh_page_text(page_position);
        self.recompute_text_ranges()?;
        Ok((new_ids, before))
    }

    pub fn replace_element_text(
        &mut self,
        element_id: u32,
        text: String,
    ) -> Result<PdfCanvasEditOutcome> {
        let (page_position, element_position) = self.element_position(element_id)?;
        let element = &self.pages[page_position].elements[element_position];
        // An annotation's text is its comment, not a run of glyphs on the page.
        // It is stored as a string in the annotation dictionary, so it needs no
        // font, may hold line breaks, and is written in any script.
        if element.kind == PdfCanvasElementKind::Annotation {
            return self.set_annotation_contents(element_id, text);
        }
        validate_canvas_text(&text)?;
        self.preflight_text(&text, element.font_name.as_deref())?;
        self.preflight_source_font(page_position, element_id, &text)?;
        if element.origin == PdfCanvasElementOrigin::Ocr
            && self.pages[page_position].mode != PdfCanvasPageMode::EditableBlank
        {
            return Err(CoreError::Encode(
                "recognized text still belongs to pixels in the scanned page; convert that page to an editable blank canvas before changing it"
                    .to_string(),
            ));
        }
        self.change_element(element_id, |element| {
            if !matches!(
                element.kind,
                PdfCanvasElementKind::Text | PdfCanvasElementKind::OcrText
            ) {
                return Err(CoreError::Encode(
                    "only a text canvas object can receive text".to_string(),
                ));
            }
            element.text = Some(text);
            Ok(())
        })
    }

    pub fn transform_element(
        &mut self,
        element_id: u32,
        bounds: PdfCanvasBounds,
        rotation_degrees: f64,
    ) -> Result<PdfCanvasEditOutcome> {
        self.validate_bounds_for_element(element_id, bounds)?;
        if !rotation_degrees.is_finite() || rotation_degrees.abs() > 36_000.0 {
            return Err(CoreError::Decode(
                "PDF canvas rotation is not finite or is unreasonably large".to_string(),
            ));
        }
        let normalized_rotation = normalize_degrees(rotation_degrees);
        let current = self.element(element_id)?;
        if current.bounds == bounds && current.rotation_degrees == normalized_rotation {
            return Ok(self.edit_outcome(current.page_index, Some(current.clone())));
        }
        // A rotated or sheared object is not described by its bounding box, so
        // asking it to *rotate* by dragging that box has no answer: the shape
        // the box would have to hold is not the shape it holds now. Moving and
        // resizing are a different matter: the box map is an axis-aligned
        // scale and translation, which carries the real corners faithfully and
        // lands their bounding box exactly where the drag put it. That case is
        // allowed below; only a rotation change is refused, and `set_element_quad`
        // is the call that can express one.
        if !current.source_axis_aligned
            && current.rotation_degrees != normalized_rotation
            && current.origin == PdfCanvasElementOrigin::PdfContent
        {
            return Err(CoreError::Encode(
                "that PDF image or form is rotated or sheared, so its bounding box cannot describe a rotation of it; set its four corners instead"
                    .to_string(),
            ));
        }
        // An annotation's placement is its `/Rect`, which is axis-aligned in
        // page space and has nowhere to record an angle. The appearance's
        // matrix could hold one, but a viewer that regenerates the appearance
        // from the annotation's own properties would draw it straight again,
        // so a rotated highlight would be rotated in some readers and not in
        // others, which is worse than not offering it.
        if current.kind == PdfCanvasElementKind::Annotation && normalized_rotation != 0.0 {
            return Err(CoreError::Encode(
                "an annotation cannot be turned: its rectangle is upright in page space, and readers that redraw it would put it back"
                    .to_string(),
            ));
        }
        if current.origin == PdfCanvasElementOrigin::Annotation {
            self.require_editable_annotation(current)?;
        }
        let page_position = self.page_position(current.page_index)?;
        if current.origin == PdfCanvasElementOrigin::Ocr
            && self.pages[page_position].mode != PdfCanvasPageMode::EditableBlank
        {
            return Err(CoreError::Encode(
                "recognized text still belongs to pixels in the scanned page; convert that page to an editable blank canvas before moving it"
                    .to_string(),
            ));
        }
        // A vector path read from a PDF is refused because its drawing state:
        // colour, dash, clipping, blend: is not modelled, so redrawing it
        // elsewhere could change how it looks. A drawing Titan made itself is
        // the exception: every stroke, its width and its colour are known
        // exactly, because Titan is what produced them.
        let modelled_drawing =
            current.kind == PdfCanvasElementKind::VectorPath && current.ink.is_some();
        if !modelled_drawing
            && !matches!(
                current.kind,
                PdfCanvasElementKind::Text
                    | PdfCanvasElementKind::OcrText
                    | PdfCanvasElementKind::Image
                    | PdfCanvasElementKind::Form
                    | PdfCanvasElementKind::Annotation
            )
        {
            return Err(CoreError::Encode(
                "that PDF canvas object cannot yet be transformed without rewriting unmodelled drawing state"
                    .to_string(),
            ));
        }
        let front_z = self.pages[page_position]
            .elements
            .iter()
            .map(|element| element.z_index)
            .max()
            .unwrap_or(-1)
            .saturating_add(1);
        self.change_element(element_id, |element| {
            if matches!(
                element.kind,
                PdfCanvasElementKind::Text | PdfCanvasElementKind::OcrText
            ) {
                let height_scale = bounds.height / element.bounds.height.max(GEOMETRY_EPSILON);
                if let Some(size) = &mut element.font_size {
                    *size = (*size * height_scale).clamp(0.1, 10_000.0);
                }
            }
            // Carry the real corners along with the box, or the writer places
            // the object from stale geometry. A rotation change only reaches
            // here for a shape the box does describe, so rebuilding the quad
            // from the new box loses nothing in that case.
            element.source_quad = match (&element.source_quad, element.rotation_degrees) {
                (Some(quad), rotation) if rotation == normalized_rotation => {
                    Some(map_quad_between_bounds(quad, element.bounds, bounds).ok_or_else(
                        || {
                            CoreError::Encode(
                                "that PDF object has empty geometry, so its corners cannot be moved with its box"
                                    .to_string(),
                            )
                        },
                    )?)
                }
                (Some(_), _) => Some(quad_from_bounds(bounds, normalized_rotation)),
                (None, _) => None,
            };
            element.bounds = bounds;
            element.rotation_degrees = normalized_rotation;
            element.source_axis_aligned = element
                .source_quad
                .as_deref()
                .is_none_or(axis_aligned_quad);
            if element.kind == PdfCanvasElementKind::Text
                && element.origin == PdfCanvasElementOrigin::PdfContent
            {
                // A relocated run is emitted independently. Keeping it tied to
                // its `Tj` would also move every run sharing the text matrix.
                element.origin = PdfCanvasElementOrigin::User;
                element.z_index = front_z;
                element.source_operation = None;
                element.source_string = None;
            }
            Ok(())
        })
    }

    /// Refuse an edit that would need this page's drawing program replaced,
    /// when there is no object to replace it in.
    fn require_replaceable_page(&self, page_position: usize) -> Result<()> {
        match &self.pages[page_position].content_refusal {
            Some(reason) => Err(CoreError::Encode(reason.clone())),
            None => Ok(()),
        }
    }

    /// Refuse marking up a page that cannot be written to at all.
    fn require_annotatable_page(&self, page_position: usize) -> Result<()> {
        match &self.pages[page_position].annotation_refusal {
            Some(reason) => Err(CoreError::Encode(reason.clone())),
            None => Ok(()),
        }
    }

    /// Refuse changing an annotation that belongs to something else.
    ///
    /// A `/Widget` is not a mark on the page: it is where a form field is
    /// drawn, owned by the document's `/AcroForm`. Moving one leaves the field
    /// somewhere the form does not expect, and removing one leaves a field with
    /// nowhere to appear: a fillable form quietly missing a box.
    fn require_editable_annotation(&self, element: &PdfCanvasElement) -> Result<()> {
        let page_position = self.page_position(element.page_index)?;
        self.require_annotatable_page(page_position)?;
        if element.annotation_kind.as_deref() == Some("Widget") {
            return Err(CoreError::Encode(
                "that is a form field's box rather than an annotation on the page, and moving or removing it would break the form"
                    .to_string(),
            ));
        }
        Ok(())
    }

    /// Why no edit to this file could be saved, if none could.
    ///
    /// Checked once per edit by the caller that owns the document rather than
    /// by each operation here: a guard every mutating method has to remember to
    /// call is one a new method will eventually forget.
    pub(crate) fn document_refusal(&self) -> Option<&str> {
        self.document_refusal.as_deref()
    }

    /// Refuse adding, deleting or reordering pages in a tree that cannot take
    /// it.
    fn require_restructurable(&self) -> Result<()> {
        match &self.restructure_refusal {
            Some(reason) => Err(CoreError::Encode(reason.clone())),
            None => Ok(()),
        }
    }

    /// Refuse deleting the page at `position` when something else may point at
    /// it.
    fn require_deletable_page(&self, position: usize) -> Result<()> {
        if let Some(reason) = &self.delete_refusal {
            return Err(CoreError::Encode(reason.clone()));
        }
        // A page that survives the deletion and carries annotations or actions
        // may address the page being removed. A page Titan added has no source
        // of its own and cannot point anywhere.
        let survivor = self.pages.iter().enumerate().any(|(index, page)| {
            index != position && page.source_id.is_some() && page.may_target_other_pages
        });
        if survivor {
            return Err(CoreError::Encode(
                "page deletion is refused because a surviving page has an action or script that may lead to the removed page"
                    .to_string(),
            ));
        }
        Ok(())
    }

    /// Place an object by its four corners rather than by a bounding box.
    ///
    /// This is the general form of [`Self::transform_element`], and the only
    /// one that can rotate or shear an object whose shape a box does not
    /// describe. The corners are in display space, in the order the object's
    /// `source_quad` reports them: origin, along the source x axis, opposite,
    /// along the source y axis.
    pub fn set_element_quad(
        &mut self,
        element_id: u32,
        quad: Vec<PdfCanvasPoint>,
    ) -> Result<PdfCanvasEditOutcome> {
        if quad.len() != 4 || !quad.iter().copied().all(finite_point) {
            return Err(CoreError::Decode(
                "a PDF canvas quad must be four finite points".to_string(),
            ));
        }
        // A `cm` is affine: it carries the source rectangle to a parallelogram
        // and to nothing else. Accepting a general quadrilateral would mean
        // drawing one shape on the canvas and writing a different one to the
        // file.
        if !parallelogram_quad(&quad) {
            return Err(CoreError::Encode(
                "a PDF object's four corners must form a parallelogram; a perspective transform cannot be written to a content stream"
                    .to_string(),
            ));
        }
        let bounds = quad_bounds(&quad).ok_or_else(|| {
            CoreError::Decode("a PDF canvas quad must enclose a positive area".to_string())
        })?;
        let current = self.element(element_id)?;
        if !matches!(
            current.kind,
            PdfCanvasElementKind::Image | PdfCanvasElementKind::Form
        ) {
            return Err(CoreError::Encode(
                "only an image or form can be placed by its corners; other objects are positioned by their bounding box"
                    .to_string(),
            ));
        }
        self.validate_bounds_for_element(element_id, bounds)?;
        let rotation = quad_angle(&quad);
        self.change_element(element_id, |element| {
            element.bounds = bounds;
            element.rotation_degrees = rotation;
            element.source_axis_aligned = axis_aligned_quad(&quad);
            element.source_quad = Some(quad);
            Ok(())
        })
    }

    pub fn set_element_z_index(
        &mut self,
        element_id: u32,
        z_index: i32,
    ) -> Result<PdfCanvasEditOutcome> {
        let element = self.element(element_id)?;
        if element.z_index == z_index {
            return Ok(self.edit_outcome(element.page_index, Some(element.clone())));
        }
        if !matches!(
            element.origin,
            PdfCanvasElementOrigin::User | PdfCanvasElementOrigin::Ocr
        ) {
            return Err(CoreError::Encode(
                "changing the stacking order of an existing PDF object would move it outside its original graphics-state program"
                    .to_string(),
            ));
        }
        let page_position = self.page_position(element.page_index)?;
        if element.origin == PdfCanvasElementOrigin::Ocr
            && self.pages[page_position].mode != PdfCanvasPageMode::EditableBlank
        {
            return Err(CoreError::Encode(
                "recognized text can be reordered only after its scanned page is converted to an editable blank canvas"
                    .to_string(),
            ));
        }
        if self.pages[page_position].mode == PdfCanvasPageMode::Original {
            let original_front = self.pages[page_position]
                .elements
                .iter()
                .filter(|item| item.origin == PdfCanvasElementOrigin::PdfContent)
                .map(|item| item.z_index)
                .max()
                .unwrap_or(i32::MIN);
            if z_index <= original_front {
                return Err(CoreError::Encode(
                    "a newly added PDF object can be reordered only in front of the original page content"
                        .to_string(),
                ));
            }
        }
        self.change_element(element_id, |element| {
            element.z_index = z_index;
            Ok(())
        })
    }

    pub fn set_element_locked(
        &mut self,
        element_id: u32,
        locked: bool,
    ) -> Result<PdfCanvasEditOutcome> {
        self.change_element_allow_locked(element_id, |element| {
            element.locked = locked;
            Ok(())
        })
    }

    /// Objects intersecting a rubber-band selection, front-to-back.
    pub fn select_elements_in(
        &self,
        page_index: u32,
        bounds: PdfCanvasBounds,
        fully_contained: bool,
    ) -> Result<Vec<PdfCanvasElement>> {
        self.validate_bounds(page_index, bounds)?;
        let page = self.page(page_index)?;
        let mut selected: Vec<PdfCanvasElement> = page
            .elements
            .iter()
            .filter(|element| {
                if fully_contained {
                    bounds_contains(bounds, element.bounds)
                } else {
                    element.bounds.intersects(bounds)
                }
            })
            .cloned()
            .collect();
        selected.sort_by_key(|element| (std::cmp::Reverse(element.z_index), element.id));
        Ok(selected)
    }

    /// Scale and translate a selection's union box as one atomic command.
    pub fn transform_elements(
        &mut self,
        element_ids: Vec<u32>,
        bounds: PdfCanvasBounds,
    ) -> Result<PdfCanvasBatchEditOutcome> {
        let (page_index, selected) = self.resolve_selection(&element_ids)?;
        self.validate_bounds(page_index, bounds)?;
        let source = selection_bounds(&selected)?;
        let transforms: Vec<(u32, PdfCanvasBounds)> = selected
            .iter()
            .map(|element| {
                (
                    element.id,
                    map_bounds_between(element.bounds, source, bounds),
                )
            })
            .collect();
        let ids: Vec<u32> = selected.iter().map(|element| element.id).collect();
        self.atomic_sequence(true, |canvas| canvas.apply_element_bounds(&transforms))?;
        self.batch_outcome(page_index, &ids, 0.0, 0.0, None, None)
    }

    pub fn delete_elements(&mut self, element_ids: Vec<u32>) -> Result<PdfCanvasBatchEditOutcome> {
        let (page_index, selected) = self.resolve_selection(&element_ids)?;
        let ids: Vec<u32> = selected.iter().map(|element| element.id).collect();
        self.atomic_sequence(true, |canvas| {
            for element_id in &ids {
                // Deleting a comment deletes its replies with it. If a reply
                // was selected too, it is already gone and must not turn the
                // otherwise valid batch into a late refusal.
                if canvas.element_position(*element_id).is_ok() {
                    canvas.delete_element(*element_id)?;
                }
            }
            Ok(())
        })?;
        self.batch_outcome(page_index, &[], 0.0, 0.0, None, None)
    }

    pub fn duplicate_elements(
        &mut self,
        element_ids: Vec<u32>,
    ) -> Result<PdfCanvasBatchEditOutcome> {
        let (page_index, selected) = self.resolve_selection(&element_ids)?;
        let ids: Vec<u32> = selected.iter().map(|element| element.id).collect();
        let duplicate_ids = self.atomic_sequence(true, |canvas| {
            let mut created = Vec::with_capacity(ids.len());
            for element_id in &ids {
                let duplicate = canvas
                    .duplicate_element(*element_id)?
                    .element
                    .expect("a successful duplicate returns its object");
                created.push(duplicate.id);
            }
            Ok(created)
        })?;
        self.batch_outcome(page_index, &duplicate_ids, 0.0, 0.0, None, None)
    }

    pub fn set_elements_locked(
        &mut self,
        element_ids: Vec<u32>,
        locked: bool,
    ) -> Result<PdfCanvasBatchEditOutcome> {
        let (page_index, selected) = self.resolve_selection(&element_ids)?;
        let ids: Vec<u32> = selected.iter().map(|element| element.id).collect();
        self.atomic_sequence(false, |canvas| {
            for element_id in &ids {
                canvas.set_element_locked(*element_id, locked)?;
            }
            Ok(())
        })?;
        self.batch_outcome(page_index, &ids, 0.0, 0.0, None, None)
    }

    pub fn group_elements(&mut self, element_ids: Vec<u32>) -> Result<PdfCanvasBatchEditOutcome> {
        let (page_index, selected) = self.resolve_selection(&element_ids)?;
        if selected.len() < 2 {
            return Err(CoreError::Decode(
                "grouping PDF objects needs at least two selected objects".to_string(),
            ));
        }
        if selected.iter().any(|element| element.group_id.is_some()) {
            return Err(CoreError::Encode(
                "one of those PDF objects is already grouped; ungroup it before creating a different group"
                    .to_string(),
            ));
        }
        for element in &selected {
            self.validate_groupable(element)?;
        }
        let group_id = self.take_group_id()?;
        let ids: Vec<u32> = selected.iter().map(|element| element.id).collect();
        self.atomic_sequence(true, |canvas| {
            for element_id in &ids {
                canvas.change_element(*element_id, |element| {
                    prepare_grouped_element(element);
                    element.group_id = Some(group_id);
                    Ok(())
                })?;
            }
            Ok(())
        })?;
        self.batch_outcome(page_index, &ids, 0.0, 0.0, None, None)
    }

    /// Remove the group containing `element_id` as one undoable command.
    pub fn ungroup_elements(&mut self, element_id: u32) -> Result<PdfCanvasBatchEditOutcome> {
        let selected = self.element(element_id)?;
        let group_id = selected.group_id.ok_or_else(|| {
            CoreError::Decode("that PDF canvas object does not belong to a group".to_string())
        })?;
        let page_index = selected.page_index;
        let ids: Vec<u32> = self
            .page(page_index)?
            .elements
            .iter()
            .filter(|element| element.group_id == Some(group_id))
            .map(|element| element.id)
            .collect();
        self.atomic_sequence(true, |canvas| {
            for member_id in &ids {
                canvas.change_element(*member_id, |element| {
                    prepare_grouped_element(element);
                    element.group_id = None;
                    Ok(())
                })?;
            }
            Ok(())
        })?;
        self.batch_outcome(page_index, &ids, 0.0, 0.0, None, None)
    }

    pub fn group_members(&self, element_id: u32) -> Result<Vec<PdfCanvasElement>> {
        let selected = self.element(element_id)?;
        let Some(group_id) = selected.group_id else {
            return Ok(vec![selected.clone()]);
        };
        let mut members: Vec<PdfCanvasElement> = self
            .page(selected.page_index)?
            .elements
            .iter()
            .filter(|element| element.group_id == Some(group_id))
            .cloned()
            .collect();
        members.sort_by_key(|element| (element.z_index, element.id));
        Ok(members)
    }

    fn validate_groupable(&self, element: &PdfCanvasElement) -> Result<()> {
        if element.locked {
            return Err(CoreError::Encode(
                "a locked PDF canvas object cannot be grouped".to_string(),
            ));
        }
        if element.annotation_kind.as_deref() == Some("Widget") {
            return Err(CoreError::Encode(
                "a form field's widget cannot join a movable group without breaking the form"
                    .to_string(),
            ));
        }
        if element.kind == PdfCanvasElementKind::Annotation {
            self.require_editable_annotation(element)?;
            return Ok(());
        }
        let page_position = self.page_position(element.page_index)?;
        self.require_replaceable_page(page_position)?;
        if element.origin == PdfCanvasElementOrigin::Ocr
            && self.pages[page_position].mode != PdfCanvasPageMode::EditableBlank
        {
            return Err(CoreError::Encode(
                "recognized text can join a group only after its scanned page is converted to an editable blank canvas"
                    .to_string(),
            ));
        }
        let independently_drawable = matches!(
            element.kind,
            PdfCanvasElementKind::Text | PdfCanvasElementKind::OcrText
        ) || (element.kind == PdfCanvasElementKind::VectorPath
            && element.ink.is_some())
            || (matches!(
                element.kind,
                PdfCanvasElementKind::Image | PdfCanvasElementKind::Form
            ) && (element.image.is_some()
                || element.inline_image.is_some()
                || (element.resource_name.is_some() && element.source_stream.is_none())));
        if !independently_drawable {
            return Err(CoreError::Encode(
                "that PDF object cannot join a persistent group because it cannot be redrawn independently from unmodelled graphics state"
                    .to_string(),
            ));
        }
        Ok(())
    }

    fn take_group_id(&mut self) -> Result<u32> {
        let id = self.next_group_id;
        self.next_group_id = self
            .next_group_id
            .checked_add(1)
            .ok_or_else(|| CoreError::Decode("PDF contains too many canvas groups".to_string()))?;
        Ok(id)
    }

    pub fn align_elements(
        &mut self,
        element_ids: Vec<u32>,
        alignment: PdfCanvasAlignment,
    ) -> Result<PdfCanvasBatchEditOutcome> {
        let (page_index, selected) = self.resolve_selection(&element_ids)?;
        if selected.len() < 2 {
            return Err(CoreError::Decode(
                "aligning PDF objects needs at least two selected objects".to_string(),
            ));
        }
        let union = selection_bounds(&selected)?;
        let transforms = selected
            .iter()
            .map(|element| {
                let mut bounds = element.bounds;
                match alignment {
                    PdfCanvasAlignment::Left => bounds.left = union.left,
                    PdfCanvasAlignment::HorizontalCenter => {
                        bounds.left = union.left + (union.width - bounds.width) / 2.0;
                    }
                    PdfCanvasAlignment::Right => bounds.left = union.right() - bounds.width,
                    PdfCanvasAlignment::Top => bounds.top = union.top,
                    PdfCanvasAlignment::VerticalCenter => {
                        bounds.top = union.top + (union.height - bounds.height) / 2.0;
                    }
                    PdfCanvasAlignment::Bottom => bounds.top = union.bottom() - bounds.height,
                }
                (element.id, bounds)
            })
            .collect::<Vec<_>>();
        let ids: Vec<u32> = selected.iter().map(|element| element.id).collect();
        self.atomic_sequence(true, |canvas| canvas.apply_element_bounds(&transforms))?;
        self.batch_outcome(page_index, &ids, 0.0, 0.0, None, None)
    }

    pub fn distribute_elements(
        &mut self,
        element_ids: Vec<u32>,
        distribution: PdfCanvasDistribution,
    ) -> Result<PdfCanvasBatchEditOutcome> {
        let (page_index, mut selected) = self.resolve_selection(&element_ids)?;
        if selected.len() < 3 {
            return Err(CoreError::Decode(
                "distributing PDF objects needs at least three selected objects".to_string(),
            ));
        }
        match distribution {
            PdfCanvasDistribution::Horizontal => selected.sort_by(|left, right| {
                left.bounds
                    .left
                    .partial_cmp(&right.bounds.left)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then(left.id.cmp(&right.id))
            }),
            PdfCanvasDistribution::Vertical => selected.sort_by(|left, right| {
                left.bounds
                    .top
                    .partial_cmp(&right.bounds.top)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then(left.id.cmp(&right.id))
            }),
        }
        let mut transforms = Vec::with_capacity(selected.len());
        match distribution {
            PdfCanvasDistribution::Horizontal => {
                let left = selected.first().expect("length checked").bounds.left;
                let right = selected.last().expect("length checked").bounds.right();
                let occupied: f64 = selected.iter().map(|element| element.bounds.width).sum();
                let gap = (right - left - occupied) / (selected.len() - 1) as f64;
                let mut cursor = left;
                for element in &selected {
                    let mut bounds = element.bounds;
                    bounds.left = cursor;
                    cursor += bounds.width + gap;
                    transforms.push((element.id, bounds));
                }
            }
            PdfCanvasDistribution::Vertical => {
                let top = selected.first().expect("length checked").bounds.top;
                let bottom = selected.last().expect("length checked").bounds.bottom();
                let occupied: f64 = selected.iter().map(|element| element.bounds.height).sum();
                let gap = (bottom - top - occupied) / (selected.len() - 1) as f64;
                let mut cursor = top;
                for element in &selected {
                    let mut bounds = element.bounds;
                    bounds.top = cursor;
                    cursor += bounds.height + gap;
                    transforms.push((element.id, bounds));
                }
            }
        }
        let ids: Vec<u32> = selected.iter().map(|element| element.id).collect();
        self.atomic_sequence(true, |canvas| canvas.apply_element_bounds(&transforms))?;
        self.batch_outcome(page_index, &ids, 0.0, 0.0, None, None)
    }

    /// Translate a selection, snapping any of its outer/centre guides to the
    /// page, another object, or an optional grid when it falls within
    /// `tolerance` points.
    #[allow(clippy::too_many_arguments)]
    pub fn snap_elements(
        &mut self,
        element_ids: Vec<u32>,
        delta_x: f64,
        delta_y: f64,
        tolerance: f64,
        grid_size: Option<f64>,
    ) -> Result<PdfCanvasBatchEditOutcome> {
        if [delta_x, delta_y, tolerance]
            .iter()
            .any(|value| !value.is_finite())
            || !(0.0..=10_000.0).contains(&tolerance)
        {
            return Err(CoreError::Decode(
                "PDF snapping needs finite deltas and a tolerance from 0 through 10000 points"
                    .to_string(),
            ));
        }
        if grid_size.is_some_and(|size| !size.is_finite() || size <= 0.0 || size > 200_000.0) {
            return Err(CoreError::Decode(
                "PDF snap grid size must be between 0 and 200000 points".to_string(),
            ));
        }
        let (page_index, selected) = self.resolve_selection(&element_ids)?;
        let ids: Vec<u32> = selected.iter().map(|element| element.id).collect();
        let selected_ids: HashSet<u32> = ids.iter().copied().collect();
        let union = selection_bounds(&selected)?;
        let page = self.page(page_index)?;
        let mut vertical_guides = vec![0.0, page.width / 2.0, page.width];
        let mut horizontal_guides = vec![0.0, page.height / 2.0, page.height];
        for element in &page.elements {
            if selected_ids.contains(&element.id) {
                continue;
            }
            vertical_guides.extend([
                element.bounds.left,
                element.bounds.left + element.bounds.width / 2.0,
                element.bounds.right(),
            ]);
            horizontal_guides.extend([
                element.bounds.top,
                element.bounds.top + element.bounds.height / 2.0,
                element.bounds.bottom(),
            ]);
        }
        let x_anchors = [union.left, union.left + union.width / 2.0, union.right()];
        let y_anchors = [union.top, union.top + union.height / 2.0, union.bottom()];
        if let Some(grid) = grid_size {
            for anchor in x_anchors {
                vertical_guides.push(((anchor + delta_x) / grid).round() * grid);
            }
            for anchor in y_anchors {
                horizontal_guides.push(((anchor + delta_y) / grid).round() * grid);
            }
        }
        let (applied_delta_x, vertical_guide) =
            snapped_delta(x_anchors, delta_x, tolerance, &vertical_guides);
        let (applied_delta_y, horizontal_guide) =
            snapped_delta(y_anchors, delta_y, tolerance, &horizontal_guides);
        let transforms = selected
            .iter()
            .map(|element| {
                let mut bounds = element.bounds;
                bounds.left += applied_delta_x;
                bounds.top += applied_delta_y;
                (element.id, bounds)
            })
            .collect::<Vec<_>>();
        self.atomic_sequence(true, |canvas| canvas.apply_element_bounds(&transforms))?;
        self.batch_outcome(
            page_index,
            &ids,
            applied_delta_x,
            applied_delta_y,
            vertical_guide,
            horizontal_guide,
        )
    }

    fn resolve_selection(&self, element_ids: &[u32]) -> Result<(u32, Vec<PdfCanvasElement>)> {
        if element_ids.is_empty() {
            return Err(CoreError::Decode(
                "a PDF canvas selection cannot be empty".to_string(),
            ));
        }
        let mut seen = HashSet::new();
        let mut selected = Vec::with_capacity(element_ids.len());
        for element_id in element_ids {
            if seen.insert(*element_id) {
                selected.push(self.element(*element_id)?.clone());
            }
        }
        let page_index = selected[0].page_index;
        if selected
            .iter()
            .any(|element| element.page_index != page_index)
        {
            return Err(CoreError::Encode(
                "one PDF canvas selection cannot span several pages".to_string(),
            ));
        }
        Ok((page_index, selected))
    }

    fn apply_element_bounds(&mut self, transforms: &[(u32, PdfCanvasBounds)]) -> Result<()> {
        for (element_id, bounds) in transforms {
            let rotation = self.element(*element_id)?.rotation_degrees;
            self.transform_element(*element_id, *bounds, rotation)?;
        }
        Ok(())
    }

    /// Collapse several ordinary element commands into one history entry.
    fn atomic_sequence<T>(
        &mut self,
        affects_file: bool,
        operation: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        let checkpoint = self.checkpoint();
        let before = self.state();
        // Individual commands clear redo and may evict the oldest undo entry.
        // Saving the stacks is what makes a late refusal restore *all* session
        // state, not only the visible page.
        let undo = self.undo.clone();
        let redo = self.redo.clone();
        let mutation_epoch = self.mutation_epoch;
        let file_epoch = self.file_epoch;
        let file_change_depth = self.file_change_depth;
        match operation(self) {
            Ok(value) => {
                let changed = self.state() != before;
                self.undo = undo;
                self.redo = redo;
                self.mutation_epoch = mutation_epoch;
                self.file_epoch = file_epoch;
                self.file_change_depth = file_change_depth;
                if changed {
                    self.record_state(before, affects_file);
                }
                Ok(value)
            }
            Err(error) => {
                self.restore(checkpoint);
                self.undo = undo;
                self.redo = redo;
                Err(error)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn batch_outcome(
        &self,
        page_index: u32,
        element_ids: &[u32],
        applied_delta_x: f64,
        applied_delta_y: f64,
        vertical_guide: Option<f64>,
        horizontal_guide: Option<f64>,
    ) -> Result<PdfCanvasBatchEditOutcome> {
        let mut elements = Vec::with_capacity(element_ids.len());
        for element_id in element_ids {
            elements.push(self.element(*element_id)?.clone());
        }
        Ok(PdfCanvasBatchEditOutcome {
            elements,
            page_index,
            text_patch: None,
            can_undo: self.can_undo(),
            can_redo: self.can_redo(),
            applied_delta_x,
            applied_delta_y,
            vertical_guide,
            horizontal_guide,
        })
    }

    pub fn delete_element(&mut self, element_id: u32) -> Result<PdfCanvasEditOutcome> {
        let (page_position, element_position) = self.element_position(element_id)?;
        let page_index = self.pages[page_position].index;
        let element = &self.pages[page_position].elements[element_position];
        if element.locked {
            return Err(CoreError::Encode(
                "that PDF canvas object is locked".to_string(),
            ));
        }
        // The writer can erase a text run, a path, an image, a form and a
        // shading. Anything else it does not model, so it cannot prove that
        // removing the operation leaves the surrounding graphics state intact.
        // Refusing here keeps the object on screen instead of deleting it and
        // then failing the save.
        if element.origin == PdfCanvasElementOrigin::PdfContent
            && matches!(
                element.kind,
                PdfCanvasElementKind::Unknown | PdfCanvasElementKind::OcrText
            )
        {
            return Err(CoreError::Encode(
                "that PDF object is not one Titan models, so deleting it could change drawing state it does not understand"
                    .to_string(),
            ));
        }
        if element.origin == PdfCanvasElementOrigin::Annotation {
            self.require_editable_annotation(element)?;
        }
        if element.origin == PdfCanvasElementOrigin::Ocr
            && self.pages[page_position].mode != PdfCanvasPageMode::EditableBlank
        {
            return Err(CoreError::Encode(
                "recognized text still belongs to pixels in the scanned page; convert that page to an editable blank canvas before deleting it"
                    .to_string(),
            ));
        }
        // Removing an annotation only rewrites the page's `/Annots`, so it does
        // not need the page's drawing program to be replaceable.
        if element.kind != PdfCanvasElementKind::Annotation {
            self.require_replaceable_page(page_position)?;
        }
        // A mark's replies belong to the mark. Leaving them behind would show
        // the reader answers to a comment that is gone, so the thread goes as
        // one action, and comes back as one on undo.
        let replies: Vec<u32> = self.pages[page_position]
            .elements
            .iter()
            .filter(|other| other.reply_to == Some(element_id))
            .map(|other| other.id)
            .collect();
        if !replies.is_empty() {
            return self.delete_thread(page_position, element_id, &replies);
        }
        let before = self.pages[page_position].elements.remove(element_position);
        self.pages[page_position].invalidate_index();
        self.refresh_page_text(page_position);
        self.recompute_text_ranges()?;
        self.record(
            CanvasChange::Element {
                page_index,
                before: Box::new(Some((element_position, before))),
                after: Box::new(None),
            },
            true,
        );
        Ok(self.edit_outcome(page_index, None))
    }

    /// Remove a mark together with everything that answers it.
    ///
    /// Recorded as a page snapshot rather than as a run of single-object
    /// changes: a thread has to disappear and come back in one step, and the
    /// history entry for several objects at once is the page list. That is
    /// heavier than an element entry, which is why only this one path uses it.
    fn delete_thread(
        &mut self,
        page_position: usize,
        element_id: u32,
        replies: &[u32],
    ) -> Result<PdfCanvasEditOutcome> {
        let page_index = self.pages[page_position].index;
        let before = self.state();
        self.pages[page_position]
            .elements
            .retain(|element| element.id != element_id && !replies.contains(&element.id));
        self.pages[page_position].invalidate_index();
        self.refresh_page_text(page_position);
        self.recompute_text_ranges()?;
        self.record_state(before, true);
        Ok(self.edit_outcome(page_index, None))
    }

    pub fn duplicate_element(&mut self, element_id: u32) -> Result<PdfCanvasEditOutcome> {
        let (page_position, element_position) = self.element_position(element_id)?;
        let page_index = self.pages[page_position].index;
        let mut duplicate = self.pages[page_position].elements[element_position].clone();
        // As in `transform_element`: a drawing Titan made is fully modelled, so
        // it copies faithfully where a path read from the file does not.
        let modelled_drawing =
            duplicate.kind == PdfCanvasElementKind::VectorPath && duplicate.ink.is_some();
        // A mark Titan made is described completely by the element, so a copy
        // is drawn from the same description. One that came with the file is a
        // dictionary Titan did not write, holding keys it does not model:
        // replies, popups, a form field's value, and copying those blindly
        // makes a second annotation claiming to be the first.
        let copyable_annotation =
            duplicate.kind == PdfCanvasElementKind::Annotation && duplicate.annotation.is_some();
        if duplicate.kind == PdfCanvasElementKind::Annotation && !copyable_annotation {
            return Err(CoreError::Encode(
                "an annotation that came with the file cannot be copied, because its dictionary may carry replies and form data that belong only to the original"
                    .to_string(),
            ));
        }
        if !modelled_drawing
            && !copyable_annotation
            && !matches!(
                duplicate.kind,
                PdfCanvasElementKind::Text
                    | PdfCanvasElementKind::OcrText
                    | PdfCanvasElementKind::Image
                    | PdfCanvasElementKind::Form
            )
        {
            return Err(CoreError::Encode(
                "that PDF canvas object cannot be duplicated independently from its drawing program"
                    .to_string(),
            ));
        }
        // An object drawn inside a Form XObject names its resources in the
        // *form's* dictionary, not the page's, so a copy placed on the page
        // would point at a name the page does not have. Copy the form instead.
        if duplicate.source_stream.is_some() && duplicate.ink.is_none() {
            return Err(CoreError::Encode(
                "that object is drawn inside a form, so a copy of it alone would reference a resource the page does not have; duplicate the form instead"
                    .to_string(),
            ));
        }
        if duplicate.origin == PdfCanvasElementOrigin::Ocr
            && self.pages[page_position].mode != PdfCanvasPageMode::EditableBlank
        {
            return Err(CoreError::Encode(
                "recognized text can be duplicated only after its scanned page is converted to an editable blank canvas"
                    .to_string(),
            ));
        }
        if !copyable_annotation {
            self.require_replaceable_page(page_position)?;
        }
        // An image needs *something* to draw the copy from: a resource to point
        // a second `Do` at, pixels Titan itself added, or, for an image
        // written inline in the drawing program: the original `BI … EI` run to
        // re-emit. A Form has only the first of those.
        if matches!(
            duplicate.kind,
            PdfCanvasElementKind::Image | PdfCanvasElementKind::Form
        ) && duplicate.resource_name.is_none()
            && duplicate.image.is_none()
            && duplicate.inline_image.is_none()
        {
            return Err(CoreError::Encode(
                "that image is written inline in the page's drawing program rather than as a reusable resource, so it cannot be duplicated"
                    .to_string(),
            ));
        }
        duplicate.id = self.take_element_id()?;
        duplicate.origin = PdfCanvasElementOrigin::User;
        duplicate.bounds.left += 8.0;
        duplicate.bounds.top += 8.0;
        // The offset is a pure translation, which every affine placement can
        // express, so a rotated or sheared object copies faithfully as long as
        // its corners move with its box.
        if let Some(quad) = &mut duplicate.source_quad {
            for point in quad.iter_mut() {
                point.x += 8.0;
                point.y += 8.0;
            }
        }
        duplicate.z_index = self.pages[page_position]
            .elements
            .iter()
            .map(|element| element.z_index)
            .max()
            .unwrap_or(-1)
            .saturating_add(1);
        duplicate.locked = false;
        // A copy is Titan's own mark from here on, not the entry it came from.
        duplicate.annotation_index = None;
        let inserted_at = element_position + 1;
        self.pages[page_position]
            .elements
            .insert(inserted_at, duplicate.clone());
        self.pages[page_position].invalidate_index();
        self.refresh_page_text(page_position);
        self.recompute_text_ranges()?;
        self.record(
            CanvasChange::Element {
                page_index,
                before: Box::new(None),
                after: Box::new(Some((inserted_at, duplicate.clone()))),
            },
            true,
        );
        Ok(self.edit_outcome(page_index, Some(duplicate)))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_text_element(
        &mut self,
        page_index: u32,
        bounds: PdfCanvasBounds,
        text: String,
        font_name: Option<String>,
        font_size: f64,
        rotation_degrees: f64,
        color: Option<PdfCanvasColor>,
    ) -> Result<PdfCanvasEditOutcome> {
        validate_canvas_text(&text)?;
        self.preflight_text(&text, font_name.as_deref())?;
        self.validate_bounds(page_index, bounds)?;
        if !font_size.is_finite() || !(0.1..=10_000.0).contains(&font_size) {
            return Err(CoreError::Decode(
                "PDF canvas font size must be between 0.1 and 10000 points".to_string(),
            ));
        }
        // The box says *where* the text goes, not how wide its letters are.
        //
        // The writer stretches every run to fill its own box, which is exact
        // for text read from a document: that box came from the producer's
        // own glyph positions, so the scale lands on 100% and the spacing is
        // reproduced to the point. For text somebody has just typed the box is
        // whatever rectangle they dragged, so a short phrase in a wide box was
        // drawn smeared across it, and then snapped back to its own shape the
        // first time it was moved, because a move re-measures. Every other
        // path in this file sets a run's box to what it measures; this one now
        // does too, so what is typed is drawn in the face's own proportions
        // and stays that way.
        let (bounds, font_size) =
            self.measured_text_bounds(page_index, bounds, &text, font_size)?;
        if font_name
            .as_deref()
            .is_some_and(|name| name.is_empty() || name.len() > 256 || name.contains('\0'))
        {
            return Err(CoreError::Decode(
                "PDF canvas font name is invalid".to_string(),
            ));
        }
        if !rotation_degrees.is_finite() {
            return Err(CoreError::Decode(
                "PDF canvas rotation is not finite".to_string(),
            ));
        }

        let id = self.take_element_id()?;
        let page_position = self.page_position(page_index)?;
        self.require_replaceable_page(page_position)?;
        let z_index = self.pages[page_position]
            .elements
            .iter()
            .map(|element| element.z_index)
            .max()
            .unwrap_or(-1)
            .saturating_add(1);
        let line = self.pages[page_position]
            .elements
            .iter()
            .filter_map(|element| element.line_index)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let element = PdfCanvasElement {
            embolden: 0.0,
            text_style: PdfTextRunStyle::default(),
            id,
            page_index,
            kind: PdfCanvasElementKind::Text,
            origin: PdfCanvasElementOrigin::User,
            bounds,
            rotation_degrees: normalize_degrees(rotation_degrees),
            z_index,
            locked: false,
            group_id: None,
            decoration_kind: None,
            underlay: false,
            text: Some(text),
            text_prefix: String::new(),
            text_suffix: String::new(),
            font_name,
            font_size: Some(font_size),
            // Unstated is the PDF default, which is black. A colour given here
            // is what the text is written in, and a later rewrite keeps it the
            // way it keeps any other run's colour.
            color,
            invisible: false,
            confidence: None,
            language: None,
            block_index: Some(u32::MAX - 1),
            line_index: Some(line),
            word_index: Some(0),
            resource_name: None,
            annotation_kind: None,
            link_target: None,
            link_target_modified: false,
            annotation: None,
            annotation_index: None,
            reply_to: None,
            source_style: None,
            source_annotation: None,
            image: None,
            image_crop: None,
            image_mask: None,
            opacity: 1.0,
            blend_mode: PdfCanvasBlendMode::Normal,
            ink: None,
            inline_image: None,
            source_axis_aligned: true,
            source_quad: None,
            layer_ids: Vec::new(),
            layer_name: None,
            layer_hidden: false,
            path_points: Vec::new(),
            path_paint: None,
            clip_points: Vec::new(),
            clip_bounds: None,
            source_operation: None,
            source_string: None,
            source_stream: None,
            skew: 0.0,
        };
        let inserted_at = self.pages[page_position].elements.len();
        self.pages[page_position].elements.push(element.clone());
        self.pages[page_position].invalidate_index();
        self.refresh_page_text(page_position);
        self.recompute_text_ranges()?;
        self.record(
            CanvasChange::Element {
                page_index,
                before: Box::new(None),
                after: Box::new(Some((inserted_at, element.clone()))),
            },
            true,
        );
        Ok(self.edit_outcome(page_index, Some(element)))
    }

    pub fn add_image_element(
        &mut self,
        page_index: u32,
        bounds: PdfCanvasBounds,
        bytes: Vec<u8>,
        rotation_degrees: f64,
    ) -> Result<PdfCanvasEditOutcome> {
        // Parse before reserving an id or touching history so a corrupt image
        // cannot leave a half-created canvas object behind.
        let image = decode_canvas_image(&bytes)?;
        self.add_decoded_image_element(page_index, bounds, image, rotation_degrees)
    }

    /// Add one opaque solid-colour rectangle to the page drawing program.
    ///
    /// This stays crate-private because ordinary callers should use the page
    /// background or annotation surfaces. Redaction needs a permanent cover
    /// in page content after the objects below it have been removed, and a
    /// one-pixel image gives that cover without introducing a new public
    /// canvas primitive or depending on a font.
    pub(crate) fn add_solid_color_element(
        &mut self,
        page_index: u32,
        bounds: PdfCanvasBounds,
        color: PdfCanvasColor,
    ) -> Result<PdfCanvasEditOutcome> {
        validate_color(color)?;
        let image = solid_color_image(
            (color.red * 255.0).round() as u8,
            (color.green * 255.0).round() as u8,
            (color.blue * 255.0).round() as u8,
        )?;
        self.add_decoded_image_element(page_index, bounds, image, 0.0)
    }

    fn add_decoded_image_element(
        &mut self,
        page_index: u32,
        bounds: PdfCanvasBounds,
        image: CanvasImage,
        rotation_degrees: f64,
    ) -> Result<PdfCanvasEditOutcome> {
        self.validate_bounds(page_index, bounds)?;
        if !rotation_degrees.is_finite() || rotation_degrees.abs() > 36_000.0 {
            return Err(CoreError::Decode(
                "PDF canvas rotation is not finite or is unreasonably large".to_string(),
            ));
        }
        let id = self.take_element_id()?;
        let page_position = self.page_position(page_index)?;
        self.require_replaceable_page(page_position)?;
        let z_index = self.pages[page_position]
            .elements
            .iter()
            .map(|element| element.z_index)
            .max()
            .unwrap_or(-1)
            .saturating_add(1);
        let element = PdfCanvasElement {
            embolden: 0.0,
            text_style: PdfTextRunStyle::default(),
            id,
            page_index,
            kind: PdfCanvasElementKind::Image,
            origin: PdfCanvasElementOrigin::User,
            bounds,
            rotation_degrees: normalize_degrees(rotation_degrees),
            z_index,
            locked: false,
            group_id: None,
            decoration_kind: None,
            underlay: false,
            text: None,
            text_prefix: String::new(),
            text_suffix: String::new(),
            font_name: None,
            font_size: None,
            color: None,
            invisible: false,
            confidence: None,
            language: None,
            block_index: None,
            line_index: None,
            word_index: None,
            resource_name: None,
            annotation_kind: None,
            link_target: None,
            link_target_modified: false,
            annotation: None,
            annotation_index: None,
            reply_to: None,
            source_style: None,
            source_annotation: None,
            image: Some(image),
            image_crop: None,
            image_mask: None,
            opacity: 1.0,
            blend_mode: PdfCanvasBlendMode::Normal,
            ink: None,
            inline_image: None,
            source_axis_aligned: true,
            source_quad: None,
            layer_ids: Vec::new(),
            layer_name: None,
            layer_hidden: false,
            path_points: Vec::new(),
            path_paint: None,
            clip_points: Vec::new(),
            clip_bounds: None,
            source_operation: None,
            source_string: None,
            source_stream: None,
            skew: 0.0,
        };
        let inserted_at = self.pages[page_position].elements.len();
        self.pages[page_position].elements.push(element.clone());
        self.pages[page_position].invalidate_index();
        self.record(
            CanvasChange::Element {
                page_index,
                before: Box::new(None),
                after: Box::new(Some((inserted_at, element.clone()))),
            },
            true,
        );
        Ok(self.edit_outcome(page_index, Some(element)))
    }

    /// Crop an image by a normalized source window and optionally clip the
    /// fitted result to a shape. `None` removes the corresponding operation.
    pub fn set_image_crop_and_mask(
        &mut self,
        element_id: u32,
        crop: Option<PdfCanvasImageCrop>,
        mask: Option<PdfCanvasImageMask>,
    ) -> Result<PdfCanvasEditOutcome> {
        if let Some(crop) = crop {
            validate_image_crop(crop)?;
        }
        self.require_independently_drawable_image(element_id)?;
        let current = self.element(element_id)?;
        if current.image_crop == crop && current.image_mask == mask {
            return Ok(self.edit_outcome(current.page_index, Some(current.clone())));
        }
        self.change_element(element_id, |element| {
            element.image_crop = crop;
            element.image_mask = mask;
            detach_source_image(element);
            Ok(())
        })
    }

    /// Set an image's isolated non-stroking alpha and PDF blend mode.
    pub fn set_image_style(
        &mut self,
        element_id: u32,
        opacity: f64,
        blend_mode: PdfCanvasBlendMode,
    ) -> Result<PdfCanvasEditOutcome> {
        if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
            return Err(CoreError::Decode(
                "PDF image opacity must be between 0 and 1".to_string(),
            ));
        }
        self.require_independently_drawable_image(element_id)?;
        let current = self.element(element_id)?;
        if current.opacity == opacity && current.blend_mode == blend_mode {
            return Ok(self.edit_outcome(current.page_index, Some(current.clone())));
        }
        self.change_element(element_id, |element| {
            element.opacity = opacity;
            element.blend_mode = blend_mode;
            detach_source_image(element);
            Ok(())
        })
    }

    /// Replace only the pixels of an image, retaining its placement, crop,
    /// mask, opacity, blend, lock and stacking order.
    pub fn replace_image_element(
        &mut self,
        element_id: u32,
        bytes: Vec<u8>,
    ) -> Result<PdfCanvasEditOutcome> {
        // Decode before touching the canvas: a malformed replacement must not
        // consume an undo step or detach the old image from its source.
        let image = decode_canvas_image(&bytes)?;
        if self.element(element_id)?.kind != PdfCanvasElementKind::Image {
            return Err(CoreError::Encode(
                "only an image canvas object can have its pixels replaced".to_string(),
            ));
        }
        self.change_element(element_id, |element| {
            element.image = Some(image);
            element.resource_name = None;
            element.inline_image = None;
            detach_source_image(element);
            Ok(())
        })
    }

    /// Put the same translucent text across several pages as one undo step.
    pub fn add_text_watermark(
        &mut self,
        options: PdfTextWatermarkOptions,
    ) -> Result<PdfDocumentEditOutcome> {
        validate_document_text_style(options.font_size, options.color, options.opacity)?;
        validate_canvas_text(&options.text)?;
        if options.text.is_empty() {
            return Err(CoreError::Decode(
                "a PDF text watermark cannot be empty".to_string(),
            ));
        }
        if !options.rotation_degrees.is_finite() || options.rotation_degrees.abs() > 36_000.0 {
            return Err(CoreError::Decode(
                "PDF watermark rotation is not finite or is unreasonably large".to_string(),
            ));
        }
        self.preflight_text(&options.text, options.font_name.as_deref())?;
        let pages = self.selected_page_indices(&options.page_indices)?;
        for page_index in &pages {
            let page = self.page(*page_index)?;
            if options.font_size * 1.4 >= page.height {
                return Err(CoreError::Decode(format!(
                    "the watermark font is too large for page {}",
                    page_index + 1
                )));
            }
        }
        let ids = self.atomic_sequence(true, |canvas| {
            let mut ids = Vec::with_capacity(pages.len());
            for page_index in &pages {
                let page = canvas.page(*page_index)?;
                let height = options.font_size * 1.4;
                let bounds = PdfCanvasBounds {
                    left: page.width * 0.1,
                    top: (page.height - height) * 0.5,
                    width: page.width * 0.8,
                    height,
                };
                ids.push(canvas.add_document_text(
                    *page_index,
                    bounds,
                    expand_page_template(&options.text, *page_index, canvas.pages.len() as u32),
                    options.font_name.clone(),
                    options.font_size,
                    options.color,
                    options.opacity,
                    options.rotation_degrees,
                    PdfDocumentDecorationKind::Watermark,
                )?);
            }
            Ok(ids)
        })?;
        self.document_outcome(pages, &ids)
    }

    /// Put one image across a page selection, decoding its pixels only once.
    pub fn add_image_watermark(
        &mut self,
        options: PdfImageWatermarkOptions,
    ) -> Result<PdfDocumentEditOutcome> {
        if !options.width_fraction.is_finite() || !(0.01..=1.0).contains(&options.width_fraction) {
            return Err(CoreError::Decode(
                "a PDF image watermark width must be from 0.01 through 1.0 of the page".to_string(),
            ));
        }
        validate_opacity(options.opacity, "watermark")?;
        if !options.rotation_degrees.is_finite() || options.rotation_degrees.abs() > 36_000.0 {
            return Err(CoreError::Decode(
                "PDF watermark rotation is not finite or is unreasonably large".to_string(),
            ));
        }
        let image = decode_canvas_image(&options.bytes)?;
        let pages = self.selected_page_indices(&options.page_indices)?;
        let aspect = image.height as f64 / image.width as f64;
        let ids = self.atomic_sequence(true, |canvas| {
            let mut ids = Vec::with_capacity(pages.len());
            for page_index in &pages {
                let page = canvas.page(*page_index)?;
                let mut width = page.width * options.width_fraction;
                let mut height = width * aspect;
                let height_limit = page.height * 0.9;
                if height > height_limit {
                    let scale = height_limit / height;
                    width *= scale;
                    height = height_limit;
                }
                let outcome = canvas.add_decoded_image_element(
                    *page_index,
                    PdfCanvasBounds {
                        left: (page.width - width) * 0.5,
                        top: (page.height - height) * 0.5,
                        width,
                        height,
                    },
                    image.clone(),
                    options.rotation_degrees,
                )?;
                let id = outcome.element.expect("an added image has an element").id;
                canvas.mark_document_decoration(
                    id,
                    PdfDocumentDecorationKind::Watermark,
                    None,
                    options.opacity,
                    false,
                )?;
                ids.push(id);
            }
            Ok(ids)
        })?;
        self.document_outcome(pages, &ids)
    }

    /// Add left/centre/right header and footer fields. `{page}` and `{pages}`
    /// are expanded per page before text enters the canvas.
    pub fn add_headers_and_footers(
        &mut self,
        options: PdfHeaderFooterOptions,
    ) -> Result<PdfDocumentEditOutcome> {
        validate_document_text_style(options.font_size, options.color, options.opacity)?;
        if !options.margin.is_finite() || options.margin < 0.0 {
            return Err(CoreError::Decode(
                "PDF header and footer margin must be a finite non-negative number".to_string(),
            ));
        }
        let templates = [
            options.header.left.as_deref(),
            options.header.center.as_deref(),
            options.header.right.as_deref(),
            options.footer.left.as_deref(),
            options.footer.center.as_deref(),
            options.footer.right.as_deref(),
        ];
        if templates
            .iter()
            .all(|value| value.is_none_or(str::is_empty))
        {
            return Err(CoreError::Decode(
                "a PDF header/footer command needs at least one non-empty field".to_string(),
            ));
        }
        for template in templates.iter().flatten() {
            validate_canvas_text(template)?;
        }
        let pages = self.selected_page_indices(&options.page_indices)?;
        validate_page_label_geometry(self, &pages, options.font_size, options.margin)?;
        let total_pages = self.pages.len() as u32;
        let ids = self.atomic_sequence(true, |canvas| {
            let mut ids = Vec::new();
            for page_index in &pages {
                for (is_header, row, kind) in [
                    (true, &options.header, PdfDocumentDecorationKind::Header),
                    (false, &options.footer, PdfDocumentDecorationKind::Footer),
                ] {
                    for (column, template) in
                        [row.left.as_ref(), row.center.as_ref(), row.right.as_ref()]
                            .into_iter()
                            .enumerate()
                    {
                        let Some(template) = template.filter(|value| !value.is_empty()) else {
                            continue;
                        };
                        let page = canvas.page(*page_index)?;
                        let bounds = header_footer_bounds(
                            page,
                            options.font_size,
                            options.margin,
                            is_header,
                            column,
                        );
                        ids.push(canvas.add_document_text(
                            *page_index,
                            bounds,
                            expand_page_template(template, *page_index, total_pages),
                            options.font_name.clone(),
                            options.font_size,
                            options.color,
                            options.opacity,
                            0.0,
                            kind,
                        )?);
                    }
                }
            }
            Ok(ids)
        })?;
        self.document_outcome(pages, &ids)
    }

    /// Add ordinary page labels or a zero-padded Bates sequence.
    pub fn add_page_numbers(
        &mut self,
        options: PdfPageNumberOptions,
    ) -> Result<PdfDocumentEditOutcome> {
        validate_document_text_style(options.font_size, options.color, options.opacity)?;
        if !options.margin.is_finite() || options.margin < 0.0 {
            return Err(CoreError::Decode(
                "PDF page-number margin must be a finite non-negative number".to_string(),
            ));
        }
        validate_canvas_text(&options.prefix)?;
        validate_canvas_text(&options.suffix)?;
        if options.zero_pad > 20 {
            return Err(CoreError::Decode(
                "PDF Bates numbering supports at most 20 digits".to_string(),
            ));
        }
        let pages = self.selected_page_indices(&options.page_indices)?;
        validate_page_label_geometry(self, &pages, options.font_size, options.margin)?;
        let last = options
            .start_number
            .checked_add(pages.len().saturating_sub(1) as u64)
            .ok_or_else(|| CoreError::Decode("PDF page numbering overflows u64".to_string()))?;
        if options.zero_pad != 0 && last.to_string().len() > options.zero_pad as usize {
            return Err(CoreError::Decode(
                "the Bates digit width is too small for the requested final number".to_string(),
            ));
        }
        let kind = if options.zero_pad == 0 {
            PdfDocumentDecorationKind::PageNumber
        } else {
            PdfDocumentDecorationKind::BatesNumber
        };
        let ids = self.atomic_sequence(true, |canvas| {
            let mut ids = Vec::with_capacity(pages.len());
            for (offset, page_index) in pages.iter().enumerate() {
                let number = options.start_number + offset as u64;
                let digits = if options.zero_pad == 0 {
                    number.to_string()
                } else {
                    format!("{number:0width$}", width = options.zero_pad as usize)
                };
                let text = format!("{}{}{}", options.prefix, digits, options.suffix);
                validate_canvas_text(&text)?;
                let page = canvas.page(*page_index)?;
                ids.push(canvas.add_document_text(
                    *page_index,
                    page_label_bounds(page, options.font_size, options.margin, options.position),
                    text,
                    options.font_name.clone(),
                    options.font_size,
                    options.color,
                    options.opacity,
                    0.0,
                    kind,
                )?);
            }
            Ok(ids)
        })?;
        self.document_outcome(pages, &ids)
    }

    /// Replace the page selection's background with one solid colour.
    pub fn set_page_background_color(
        &mut self,
        page_indices: Vec<u32>,
        color: PdfCanvasColor,
    ) -> Result<PdfDocumentEditOutcome> {
        validate_color(color)?;
        let red = (color.red * 255.0).round() as u8;
        let green = (color.green * 255.0).round() as u8;
        let blue = (color.blue * 255.0).round() as u8;
        let image = solid_color_image(red, green, blue)?;
        self.set_page_background(page_indices, image, Some(color), 1.0)
    }

    /// Replace the page selection's background with one stretched image.
    pub fn set_page_background_image(
        &mut self,
        page_indices: Vec<u32>,
        bytes: Vec<u8>,
        opacity: f64,
    ) -> Result<PdfDocumentEditOutcome> {
        validate_opacity(opacity, "background")?;
        let image = decode_canvas_image(&bytes)?;
        self.set_page_background(page_indices, image, None, opacity)
    }

    pub fn clear_page_background(
        &mut self,
        page_indices: Vec<u32>,
    ) -> Result<PdfDocumentEditOutcome> {
        self.remove_document_decorations(page_indices, PdfDocumentDecorationKind::Background)
    }

    /// Remove one semantic document-wide feature across a page selection.
    pub fn remove_document_decorations(
        &mut self,
        page_indices: Vec<u32>,
        kind: PdfDocumentDecorationKind,
    ) -> Result<PdfDocumentEditOutcome> {
        let pages = self.selected_page_indices(&page_indices)?;
        let ids: Vec<u32> = self
            .pages
            .iter()
            .filter(|page| pages.contains(&page.index))
            .flat_map(|page| &page.elements)
            .filter(|element| element.decoration_kind == Some(kind))
            .map(|element| element.id)
            .collect();
        self.atomic_sequence(true, |canvas| {
            for id in &ids {
                canvas.delete_element(*id)?;
            }
            Ok(())
        })?;
        self.document_outcome(pages, &[])
    }

    fn set_page_background(
        &mut self,
        page_indices: Vec<u32>,
        image: CanvasImage,
        color: Option<PdfCanvasColor>,
        opacity: f64,
    ) -> Result<PdfDocumentEditOutcome> {
        let pages = self.selected_page_indices(&page_indices)?;
        let ids = self.atomic_sequence(true, |canvas| {
            let old: Vec<u32> = canvas
                .pages
                .iter()
                .filter(|page| pages.contains(&page.index))
                .flat_map(|page| &page.elements)
                .filter(|element| {
                    element.decoration_kind == Some(PdfDocumentDecorationKind::Background)
                })
                .map(|element| element.id)
                .collect();
            for id in old {
                canvas.delete_element(id)?;
            }
            let mut ids = Vec::with_capacity(pages.len());
            for page_index in &pages {
                let page = canvas.page(*page_index)?;
                let outcome = canvas.add_decoded_image_element(
                    *page_index,
                    PdfCanvasBounds {
                        left: 0.0,
                        top: 0.0,
                        width: page.width,
                        height: page.height,
                    },
                    image.clone(),
                    0.0,
                )?;
                let id = outcome
                    .element
                    .expect("an added background has an element")
                    .id;
                canvas.mark_document_decoration(
                    id,
                    PdfDocumentDecorationKind::Background,
                    color,
                    opacity,
                    true,
                )?;
                ids.push(id);
            }
            Ok(ids)
        })?;
        self.document_outcome(pages, &ids)
    }

    #[allow(clippy::too_many_arguments)]
    fn add_document_text(
        &mut self,
        page_index: u32,
        bounds: PdfCanvasBounds,
        text: String,
        font_name: Option<String>,
        font_size: f64,
        color: PdfCanvasColor,
        opacity: f64,
        rotation_degrees: f64,
        kind: PdfDocumentDecorationKind,
    ) -> Result<u32> {
        let outcome = self.add_text_element(
            page_index,
            bounds,
            text,
            font_name,
            font_size,
            rotation_degrees,
            Some(color),
        )?;
        let id = outcome
            .element
            .expect("an added text object has an element")
            .id;
        self.mark_document_decoration(id, kind, Some(color), opacity, false)?;
        Ok(id)
    }

    fn mark_document_decoration(
        &mut self,
        element_id: u32,
        kind: PdfDocumentDecorationKind,
        color: Option<PdfCanvasColor>,
        opacity: f64,
        underlay: bool,
    ) -> Result<()> {
        self.change_element(element_id, |element| {
            element.decoration_kind = Some(kind);
            element.underlay = underlay;
            element.color = color;
            element.opacity = opacity;
            if underlay {
                element.z_index = i32::MIN / 2;
            }
            Ok(())
        })?;
        Ok(())
    }

    fn selected_page_indices(&self, requested: &[u32]) -> Result<Vec<u32>> {
        if requested.is_empty() {
            return Err(CoreError::Decode(
                "a PDF page selection cannot be empty".to_string(),
            ));
        }
        let requested: HashSet<u32> = requested.iter().copied().collect();
        for page_index in &requested {
            self.page(*page_index)?;
        }
        Ok(self
            .pages
            .iter()
            .filter(|page| requested.contains(&page.index))
            .map(|page| page.index)
            .collect())
    }

    fn document_outcome(
        &self,
        page_indices: Vec<u32>,
        element_ids: &[u32],
    ) -> Result<PdfDocumentEditOutcome> {
        let mut elements = Vec::with_capacity(element_ids.len());
        for id in element_ids {
            elements.push(self.element(*id)?.clone());
        }
        Ok(PdfDocumentEditOutcome {
            elements,
            page_indices,
            text_patch: None,
            can_undo: self.can_undo(),
            can_redo: self.can_redo(),
        })
    }

    fn require_independently_drawable_image(&self, element_id: u32) -> Result<()> {
        let element = self.element(element_id)?;
        if element.kind != PdfCanvasElementKind::Image {
            return Err(CoreError::Encode(
                "only an image canvas object can be cropped, masked, faded or blended".to_string(),
            ));
        }
        // A nested Form owns a different resource dictionary. Re-emitting its
        // image on the page by name would point at an unrelated resource (or
        // nothing), so refuse before mutation. Replacing the pixels is still
        // supported because that creates a self-contained page resource.
        if element.source_stream.is_some()
            && element.image.is_none()
            && element.inline_image.is_none()
        {
            return Err(CoreError::Encode(
                "that image is drawn from inside a Form XObject whose resources belong to the form; replace it first before applying an independent crop or blend"
                    .to_string(),
            ));
        }
        Ok(())
    }

    /// Draw freehand strokes onto a page: a signature, an initial, a tick.
    ///
    /// `strokes` are in displayed page coordinates, one list of points per
    /// continuous movement of the finger or pen. A stroke of a single point is
    /// a dot and is drawn as one, which is what a signature's punctuation is
    /// made of.
    ///
    /// The result is an ordinary canvas object: it can be selected, moved,
    /// resized, duplicated, restacked and deleted like anything else, and it is
    /// written into the page as vector paths rather than as a picture, so it
    /// stays sharp at any zoom and costs a few hundred bytes.
    pub fn add_ink_element(
        &mut self,
        page_index: u32,
        strokes: Vec<Vec<PdfCanvasPoint>>,
        width: f64,
        color: PdfCanvasColor,
    ) -> Result<PdfCanvasEditOutcome> {
        let ink = self.prepare_ink(page_index, strokes, width, color)?;
        let bounds = ink.0;
        let ink = ink.1;
        let id = self.take_element_id()?;
        let page_position = self.page_position(page_index)?;
        self.require_replaceable_page(page_position)?;
        let z_index = self.pages[page_position]
            .elements
            .iter()
            .map(|element| element.z_index)
            .max()
            .unwrap_or(-1)
            .saturating_add(1);
        let element = PdfCanvasElement {
            embolden: 0.0,
            text_style: PdfTextRunStyle::default(),
            id,
            page_index,
            kind: PdfCanvasElementKind::VectorPath,
            origin: PdfCanvasElementOrigin::User,
            bounds,
            rotation_degrees: 0.0,
            z_index,
            locked: false,
            group_id: None,
            decoration_kind: None,
            underlay: false,
            text: None,
            text_prefix: String::new(),
            text_suffix: String::new(),
            font_name: None,
            font_size: None,
            color: None,
            invisible: false,
            confidence: None,
            language: None,
            block_index: None,
            line_index: None,
            word_index: None,
            resource_name: None,
            annotation_kind: None,
            link_target: None,
            link_target_modified: false,
            annotation: None,
            annotation_index: None,
            reply_to: None,
            source_style: None,
            source_annotation: None,
            image: None,
            image_crop: None,
            image_mask: None,
            opacity: 1.0,
            blend_mode: PdfCanvasBlendMode::Normal,
            ink: Some(ink),
            inline_image: None,
            source_axis_aligned: true,
            source_quad: None,
            layer_ids: Vec::new(),
            layer_name: None,
            layer_hidden: false,
            path_points: Vec::new(),
            path_paint: None,
            clip_points: Vec::new(),
            clip_bounds: None,
            source_operation: None,
            source_string: None,
            source_stream: None,
            skew: 0.0,
        };
        let inserted_at = self.pages[page_position].elements.len();
        self.pages[page_position].elements.push(element.clone());
        self.pages[page_position].invalidate_index();
        self.record(
            CanvasChange::Element {
                page_index,
                before: Box::new(None),
                after: Box::new(Some((inserted_at, element.clone()))),
            },
            true,
        );
        Ok(self.edit_outcome(page_index, Some(element)))
    }

    /// Check a drawing and turn it into a box plus strokes normalized into it.
    ///
    /// Everything that can be rejected is rejected here, before an element id
    /// is taken or history is touched, so a bad drawing cannot leave a
    /// half-created object behind.
    fn prepare_ink(
        &self,
        page_index: u32,
        strokes: Vec<Vec<PdfCanvasPoint>>,
        width: f64,
        color: PdfCanvasColor,
    ) -> Result<(PdfCanvasBounds, CanvasInk)> {
        if strokes.iter().all(|stroke| stroke.is_empty()) {
            return Err(CoreError::Decode(
                "a drawing needs at least one point".to_string(),
            ));
        }
        if !width.is_finite() || width <= 0.0 || width > 144.0 {
            return Err(CoreError::Decode(
                "a drawn line must be wider than nothing and no wider than two inches".to_string(),
            ));
        }
        for component in [color.red, color.green, color.blue] {
            if !component.is_finite() || !(0.0..=1.0).contains(&component) {
                return Err(CoreError::Decode(
                    "a drawing colour component must be between 0 and 1".to_string(),
                ));
            }
        }
        // A page's worth of finger-painting is thousands of points, and every
        // one is cloned into undo history on the next edit.
        let points: usize = strokes.iter().map(Vec::len).sum();
        if points > MAX_INK_POINTS {
            return Err(CoreError::Decode(format!(
                "a single drawing cannot hold more than {MAX_INK_POINTS} points; end the stroke and start another"
            )));
        }
        let strokes: Vec<Vec<PdfCanvasPoint>> = strokes
            .into_iter()
            .filter(|stroke| !stroke.is_empty())
            .collect();
        for point in strokes.iter().flatten() {
            if !point.x.is_finite() || !point.y.is_finite() {
                return Err(CoreError::Decode(
                    "a drawn point is not a finite coordinate".to_string(),
                ));
            }
        }

        let (mut left, mut top) = (f64::INFINITY, f64::INFINITY);
        let (mut right, mut bottom) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
        for point in strokes.iter().flatten() {
            left = left.min(point.x);
            right = right.max(point.x);
            top = top.min(point.y);
            bottom = bottom.max(point.y);
        }
        // The box has to contain the *ink*, not the centre line of it, or half
        // the stroke sits outside the selection the user drags. A dead straight
        // line has no extent across itself, so this is also what stops the box
        // being degenerate.
        let margin = width / 2.0;
        let bounds = PdfCanvasBounds {
            left: left - margin,
            top: top - margin,
            width: (right - left) + width,
            height: (bottom - top) + width,
        };
        self.validate_bounds(page_index, bounds)?;

        // Into the unit square, matching the convention an image uses: y counts
        // up from the bottom, while display y counts down from the top.
        let normalized = strokes
            .into_iter()
            .map(|stroke| {
                stroke
                    .into_iter()
                    .map(|point| PdfCanvasPoint {
                        x: (point.x - bounds.left) / bounds.width,
                        y: (bounds.bottom() - point.y) / bounds.height,
                    })
                    .collect()
            })
            .collect();
        Ok((
            bounds,
            CanvasInk {
                strokes: normalized,
                width,
                color,
            },
        ))
    }

    /// Mark up text already on the page: highlight, underline, strike through
    /// or squiggle.
    ///
    /// `regions` are the rectangles the marked text occupies in displayed page
    /// coordinates: one per line of a selection, which is what makes a
    /// highlight follow the words rather than boxing the paragraph.
    pub fn add_markup_annotation(
        &mut self,
        page_index: u32,
        kind: PdfAnnotationKind,
        regions: Vec<PdfCanvasBounds>,
        style: PdfAnnotationStyle,
        contents: String,
        author: String,
    ) -> Result<PdfCanvasEditOutcome> {
        validate_region_count(regions.len())?;
        for region in &regions {
            self.validate_bounds(page_index, *region)?;
        }
        let bounds = union_bounds(&regions).ok_or_else(|| {
            CoreError::Decode("a markup annotation needs a region with area".to_string())
        })?;
        let normalized = regions
            .iter()
            .map(|region| normalize_region(*region, bounds))
            .collect();
        self.insert_annotation(
            page_index,
            kind,
            bounds,
            normalized,
            Vec::new(),
            None,
            style,
            contents,
            author,
            String::new(),
        )
    }

    /// Leave a sticky note at a point on the page.
    ///
    /// The icon is a fixed size, because a comment marker that scaled with the
    /// zoom would be a different size on every screen. What the reader typed
    /// lives in `contents`, and every reader shows it on a click.
    pub fn add_note_annotation(
        &mut self,
        page_index: u32,
        at: PdfCanvasPoint,
        style: PdfAnnotationStyle,
        contents: String,
        author: String,
    ) -> Result<PdfCanvasEditOutcome> {
        if !finite_point(at) {
            return Err(CoreError::Decode(
                "a note's position is not a finite coordinate".to_string(),
            ));
        }
        const NOTE_SIZE: f64 = 20.0;
        let bounds = PdfCanvasBounds {
            left: at.x,
            top: at.y,
            width: NOTE_SIZE,
            height: NOTE_SIZE,
        };
        self.insert_annotation(
            page_index,
            PdfAnnotationKind::Note,
            bounds,
            Vec::new(),
            Vec::new(),
            None,
            style,
            contents,
            author,
            String::new(),
        )
    }

    /// Draw a rectangle, an ellipse, a line or an arrow.
    ///
    /// `from` and `to` are the opposite corners of a rectangle or ellipse, and
    /// the two ends of a line or arrow: an arrowhead is drawn at `to`, so
    /// which way round they are given is what the arrow points at.
    #[allow(clippy::too_many_arguments)]
    pub fn add_shape_annotation(
        &mut self,
        page_index: u32,
        kind: PdfAnnotationKind,
        from: PdfCanvasPoint,
        to: PdfCanvasPoint,
        style: PdfAnnotationStyle,
        contents: String,
        author: String,
    ) -> Result<PdfCanvasEditOutcome> {
        if !finite_point(from) || !finite_point(to) {
            return Err(CoreError::Decode(
                "a shape's corner is not a finite coordinate".to_string(),
            ));
        }
        // The stroke straddles the path, so half of it lies outside the corners
        // the finger touched. Without the margin a line drawn dead flat has a
        // box of no height, and half of every border sits outside the selection
        // the user drags.
        let margin = (style.border_width / 2.0).max(0.5);
        let bounds = PdfCanvasBounds {
            left: from.x.min(to.x) - margin,
            top: from.y.min(to.y) - margin,
            width: (from.x - to.x).abs() + margin * 2.0,
            height: (from.y - to.y).abs() + margin * 2.0,
        };
        let regions = vec![AnnotationRegion {
            left: (from.x - bounds.left) / bounds.width,
            top: (from.y - bounds.top) / bounds.height,
            right: (to.x - bounds.left) / bounds.width,
            bottom: (to.y - bounds.top) / bounds.height,
        }];
        self.insert_annotation(
            page_index,
            kind,
            bounds,
            regions,
            Vec::new(),
            None,
            style,
            contents,
            author,
            String::new(),
        )
    }

    /// Put a box of text on the page as an annotation.
    ///
    /// Unlike [`Self::add_text_element`] this does not touch the page's drawing
    /// program, so it works on a page Titan will not redraw, and it stays a
    /// separate, removable object rather than becoming part of the page.
    ///
    /// `callout` turns it into a labelled pointer: the first point is the tip,
    /// at whatever the note is about, and an optional second is a knee the line
    /// bends at. The line's far end is worked out on the box's own edge, so the
    /// caller never has to compute where a line meets a rectangle.
    pub fn add_text_box_annotation(
        &mut self,
        page_index: u32,
        bounds: PdfCanvasBounds,
        text: String,
        callout: Vec<PdfCanvasPoint>,
        style: PdfAnnotationStyle,
        author: String,
    ) -> Result<PdfCanvasEditOutcome> {
        validate_drawn_text(&text, &self.fonts)?;
        self.validate_bounds(page_index, bounds)?;
        if callout.is_empty() {
            return self.insert_annotation(
                page_index,
                PdfAnnotationKind::TextBox,
                bounds,
                Vec::new(),
                Vec::new(),
                None,
                style,
                String::new(),
                author,
                text,
            );
        }
        if callout.len() > 2 || !callout.iter().copied().all(finite_point) {
            return Err(CoreError::Decode(
                "a callout is one point to aim at, or two if the line bends once".to_string(),
            ));
        }
        // The line ends where it meets the box, which is what stops it being
        // drawn across the words.
        let from = *callout.last().expect("checked above");
        let mut line = callout;
        line.push(edge_point(bounds, from));
        // The shape has to hold the words *and* the line, or a reader clips
        // half the pointer away.
        let whole = union_bounds(&[
            bounds,
            PdfCanvasBounds::from_points(&line).ok_or_else(|| {
                CoreError::Decode("a callout needs points that are not all the same".to_string())
            })?,
        ])
        .ok_or_else(|| CoreError::Decode("a callout does not fit on the page".to_string()))?;
        self.validate_bounds(page_index, whole)?;
        let points = line
            .into_iter()
            .map(|point| PdfCanvasPoint {
                x: (point.x - whole.left) / whole.width,
                y: (point.y - whole.top) / whole.height,
            })
            .collect();
        self.insert_annotation(
            page_index,
            PdfAnnotationKind::TextBox,
            whole,
            vec![normalize_region(bounds, whole)],
            points,
            None,
            style,
            String::new(),
            author,
            text,
        )
    }

    /// Draw a closed polygon or an open polyline through a run of points.
    pub fn add_polygon_annotation(
        &mut self,
        page_index: u32,
        kind: PdfAnnotationKind,
        points: Vec<PdfCanvasPoint>,
        style: PdfAnnotationStyle,
        contents: String,
        author: String,
    ) -> Result<PdfCanvasEditOutcome> {
        if points.len() < 2 || !points.iter().copied().all(finite_point) {
            return Err(CoreError::Decode(
                "a polygon needs at least two finite corners".to_string(),
            ));
        }
        validate_region_count(points.len())?;
        // As for a drawn line, half the stroke lies outside the corners the
        // finger touched, and a flat polyline would otherwise have a box of no
        // height at all.
        let margin = (style.border_width / 2.0).max(0.5);
        let tight = PdfCanvasBounds::from_points(&points).ok_or_else(|| {
            CoreError::Decode("a polygon needs corners that are not all the same".to_string())
        })?;
        let bounds = PdfCanvasBounds {
            left: tight.left - margin,
            top: tight.top - margin,
            width: tight.width + margin * 2.0,
            height: tight.height + margin * 2.0,
        };
        let normalized = points
            .into_iter()
            .map(|point| PdfCanvasPoint {
                x: (point.x - bounds.left) / bounds.width,
                y: (point.y - bounds.top) / bounds.height,
            })
            .collect();
        self.insert_annotation(
            page_index,
            kind,
            bounds,
            Vec::new(),
            normalized,
            None,
            style,
            contents,
            author,
            String::new(),
        )
    }

    /// Answer a mark with a written reply.
    ///
    /// A reply sits at the same place as the mark it answers and is drawn as
    /// nothing: it belongs in the reader's comment list, where an icon of its
    /// own would land exactly on top of the one it is replying to.
    pub fn add_reply_annotation(
        &mut self,
        element_id: u32,
        contents: String,
        author: String,
    ) -> Result<PdfCanvasEditOutcome> {
        let parent = self.element(element_id)?.clone();
        if parent.kind != PdfCanvasElementKind::Annotation {
            return Err(CoreError::Encode(
                "only a mark can be replied to".to_string(),
            ));
        }
        if parent.reply_to.is_some() {
            // A thread is a list, not a tree: every reply answers the mark, and
            // readers that show one flatten it anyway.
            return Err(CoreError::Encode(
                "reply to the mark itself rather than to one of its replies; a comment thread is a list"
                    .to_string(),
            ));
        }
        if contents.is_empty() {
            return Err(CoreError::Decode(
                "a reply with nothing in it is not a reply".to_string(),
            ));
        }
        if parent.origin == PdfCanvasElementOrigin::Annotation {
            self.require_editable_annotation(&parent)?;
        }
        self.insert_annotation(
            parent.page_index,
            PdfAnnotationKind::Reply,
            parent.bounds,
            Vec::new(),
            Vec::new(),
            Some(element_id),
            PdfAnnotationStyle {
                color: PdfCanvasColor {
                    red: 1.0,
                    green: 0.8,
                    blue: 0.0,
                },
                fill: None,
                opacity: 1.0,
                border_width: 1.0,
                font_size: 12.0,
            },
            contents,
            author,
            String::new(),
        )
    }

    /// Stamp a short phrase, "Approved", "Draft", "Paid", inside a border.
    pub fn add_stamp_annotation(
        &mut self,
        page_index: u32,
        bounds: PdfCanvasBounds,
        label: String,
        style: PdfAnnotationStyle,
        author: String,
    ) -> Result<PdfCanvasEditOutcome> {
        if label.contains('\n') {
            return Err(CoreError::Decode(
                "a stamp is a single line; use a text box for more than one".to_string(),
            ));
        }
        validate_drawn_text(&label, &self.fonts)?;
        self.insert_annotation(
            page_index,
            PdfAnnotationKind::Stamp,
            bounds,
            Vec::new(),
            Vec::new(),
            None,
            style,
            String::new(),
            author,
            label,
        )
    }

    /// Put an invisible clickable rectangle over a URL.
    pub fn add_url_link(
        &mut self,
        page_index: u32,
        bounds: PdfCanvasBounds,
        url: String,
    ) -> Result<PdfCanvasEditOutcome> {
        validate_link_url(&url)?;
        self.insert_link(page_index, bounds, PdfCanvasLinkTarget::Url(url))
    }

    /// Put an invisible clickable rectangle that opens another page.
    pub fn add_page_link(
        &mut self,
        page_index: u32,
        bounds: PdfCanvasBounds,
        target_page_index: u32,
    ) -> Result<PdfCanvasEditOutcome> {
        self.validate_navigation_page_target(target_page_index)?;
        self.insert_link(
            page_index,
            bounds,
            PdfCanvasLinkTarget::Page {
                page_index: target_page_index,
            },
        )
    }

    pub fn set_link_url(&mut self, element_id: u32, url: String) -> Result<PdfCanvasEditOutcome> {
        validate_link_url(&url)?;
        self.set_link_target(element_id, PdfCanvasLinkTarget::Url(url))
    }

    pub fn set_link_page(
        &mut self,
        element_id: u32,
        target_page_index: u32,
    ) -> Result<PdfCanvasEditOutcome> {
        self.validate_navigation_page_target(target_page_index)?;
        self.set_link_target(
            element_id,
            PdfCanvasLinkTarget::Page {
                page_index: target_page_index,
            },
        )
    }

    pub fn set_link_named_destination(
        &mut self,
        element_id: u32,
        name: String,
    ) -> Result<PdfCanvasEditOutcome> {
        validate_destination_name(&name)?;
        self.set_link_target(element_id, PdfCanvasLinkTarget::Named(name))
    }

    fn set_link_target(
        &mut self,
        element_id: u32,
        target: PdfCanvasLinkTarget,
    ) -> Result<PdfCanvasEditOutcome> {
        let element = self.element(element_id)?.clone();
        if element.annotation_kind.as_deref() != Some("Link") {
            return Err(CoreError::Encode(
                "only a PDF link has a destination".to_string(),
            ));
        }
        if element.origin == PdfCanvasElementOrigin::Annotation {
            self.require_editable_annotation(&element)?;
        }
        if element.link_target.as_ref() == Some(&target) {
            return Ok(self.edit_outcome(element.page_index, Some(element)));
        }
        self.change_element(element_id, |element| {
            element.link_target = Some(target);
            element.link_target_modified = true;
            Ok(())
        })
    }

    fn insert_link(
        &mut self,
        page_index: u32,
        bounds: PdfCanvasBounds,
        target: PdfCanvasLinkTarget,
    ) -> Result<PdfCanvasEditOutcome> {
        self.validate_bounds(page_index, bounds)?;
        let page_position = self.page_position(page_index)?;
        self.require_annotatable_page(page_position)?;
        let id = self.take_element_id()?;
        let z_index = self.pages[page_position]
            .elements
            .iter()
            .map(|element| element.z_index)
            .max()
            .unwrap_or(-1)
            .saturating_add(1);
        let element = PdfCanvasElement {
            embolden: 0.0,
            text_style: PdfTextRunStyle::default(),
            id,
            page_index,
            kind: PdfCanvasElementKind::Annotation,
            origin: PdfCanvasElementOrigin::User,
            bounds,
            rotation_degrees: 0.0,
            z_index,
            locked: false,
            group_id: None,
            decoration_kind: None,
            underlay: false,
            text: None,
            text_prefix: String::new(),
            text_suffix: String::new(),
            font_name: None,
            font_size: None,
            color: None,
            invisible: false,
            confidence: None,
            language: None,
            block_index: None,
            line_index: None,
            word_index: None,
            resource_name: None,
            annotation_kind: Some("Link".to_string()),
            link_target: Some(target),
            link_target_modified: true,
            annotation: None,
            annotation_index: None,
            reply_to: None,
            source_style: None,
            source_annotation: None,
            image: None,
            image_crop: None,
            image_mask: None,
            opacity: 1.0,
            blend_mode: PdfCanvasBlendMode::Normal,
            ink: None,
            inline_image: None,
            source_axis_aligned: true,
            source_quad: None,
            layer_ids: Vec::new(),
            layer_name: None,
            layer_hidden: false,
            path_points: Vec::new(),
            path_paint: None,
            clip_points: Vec::new(),
            clip_bounds: None,
            source_operation: None,
            source_string: None,
            source_stream: None,
            skew: 0.0,
        };
        let inserted_at = self.pages[page_position].elements.len();
        self.pages[page_position].elements.push(element.clone());
        self.pages[page_position].invalidate_index();
        self.record(
            CanvasChange::Element {
                page_index,
                before: Box::new(None),
                after: Box::new(Some((inserted_at, element.clone()))),
            },
            true,
        );
        Ok(self.edit_outcome(page_index, Some(element)))
    }

    /// Retype the comment on an annotation, whether Titan made it or not.
    pub fn set_annotation_contents(
        &mut self,
        element_id: u32,
        contents: String,
    ) -> Result<PdfCanvasEditOutcome> {
        validate_annotation_text(&contents, "comment")?;
        let element = self.element(element_id)?;
        if element.kind != PdfCanvasElementKind::Annotation {
            return Err(CoreError::Encode(
                "only an annotation carries a comment".to_string(),
            ));
        }
        if element.origin == PdfCanvasElementOrigin::Annotation {
            let element = element.clone();
            self.require_editable_annotation(&element)?;
        }
        self.change_element(element_id, |element| {
            element.text = (!contents.is_empty()).then_some(contents);
            Ok(())
        })
    }

    /// Change how a mark is drawn.
    ///
    /// For a mark Titan made this is just a new style. For one that came with
    /// the file it is more: a mark's colour lives in its dictionary *and* in a
    /// picture Titan did not draw, and every reader shows the picture, so the
    /// mark has to be read back out of the keys that describe its shape and
    /// drawn again. That is only honest for the kinds Titan can draw, which is
    /// why a `/Stamp` or an `/Ink` is refused: its picture is a picture, and
    /// nothing in the dictionary says what it was.
    pub fn set_annotation_style(
        &mut self,
        element_id: u32,
        style: PdfAnnotationStyle,
    ) -> Result<PdfCanvasEditOutcome> {
        style.validate()?;
        let element = self.element(element_id)?.clone();
        if element.kind != PdfCanvasElementKind::Annotation {
            return Err(CoreError::Encode(
                "only a mark has a style of its own".to_string(),
            ));
        }
        if element.annotation.is_some() {
            return self.change_element(element_id, |element| {
                if let Some(annotation) = &mut element.annotation {
                    annotation.style = style;
                }
                Ok(())
            });
        }
        self.require_editable_annotation(&element)?;
        let mut adopted = element
            .source_annotation
            .as_deref()
            .cloned()
            .ok_or_else(|| {
                CoreError::Encode(format!(
                    "a /{} annotation cannot be restyled, because its appearance is a picture Titan did not draw and cannot draw again",
                    element.annotation_kind.as_deref().unwrap_or("unknown")
                ))
            })?;
        adopted.style = style;
        // The words a text box draws are its `/Contents`, and the reader may
        // have retyped them since the file opened.
        if adopted.kind == PdfAnnotationKind::TextBox {
            adopted.label = element.text.clone().unwrap_or_default();
            validate_drawn_text(&adopted.label, &self.fonts)?;
        }
        self.change_element(element_id, |element| {
            element.annotation = Some(adopted);
            element.source_style = Some(style);
            Ok(())
        })
    }

    /// Everything the five creators share: validation, the element, history.
    #[allow(clippy::too_many_arguments)]
    fn insert_annotation(
        &mut self,
        page_index: u32,
        kind: PdfAnnotationKind,
        bounds: PdfCanvasBounds,
        regions: Vec<AnnotationRegion>,
        points: Vec<PdfCanvasPoint>,
        reply_to: Option<u32>,
        style: PdfAnnotationStyle,
        contents: String,
        author: String,
        label: String,
    ) -> Result<PdfCanvasEditOutcome> {
        style.validate()?;
        validate_annotation_text(&contents, "comment")?;
        validate_annotation_text(&author, "author")?;
        validate_annotation_text(&label, "text")?;
        self.validate_bounds(page_index, bounds)?;
        let page_position = self.page_position(page_index)?;
        self.require_annotatable_page(page_position)?;
        // Reserved after every refusal, so a rejected mark does not burn an id.
        let id = self.take_element_id()?;
        let z_index = self.pages[page_position]
            .elements
            .iter()
            .map(|element| element.z_index)
            .max()
            .unwrap_or(-1)
            .saturating_add(1);
        let element = PdfCanvasElement {
            embolden: 0.0,
            text_style: PdfTextRunStyle::default(),
            id,
            page_index,
            kind: PdfCanvasElementKind::Annotation,
            origin: PdfCanvasElementOrigin::User,
            bounds,
            rotation_degrees: 0.0,
            z_index,
            locked: false,
            group_id: None,
            decoration_kind: None,
            underlay: false,
            text: (!contents.is_empty()).then_some(contents),
            text_prefix: String::new(),
            text_suffix: String::new(),
            font_name: None,
            font_size: Some(style.font_size),
            color: None,
            invisible: false,
            confidence: None,
            language: None,
            block_index: None,
            line_index: None,
            word_index: None,
            resource_name: None,
            annotation_kind: Some(kind.subtype().to_string()),
            link_target: None,
            link_target_modified: false,
            annotation: Some(CanvasAnnotation {
                kind,
                style,
                regions,
                points,
                reply_to,
                author,
                label,
                created: super::edit::pdf_date_now()
                    .unwrap_or_else(|| b"D:19700101000000Z".to_vec()),
            }),
            annotation_index: None,
            // Mirrored onto the element as well as into the mark, because this
            // is what a UI reads to draw a thread and what the delete rule
            // looks at: a field only the writer can see is one they would
            // both miss.
            reply_to,
            source_style: None,
            source_annotation: None,
            image: None,
            image_crop: None,
            image_mask: None,
            opacity: 1.0,
            blend_mode: PdfCanvasBlendMode::Normal,
            ink: None,
            inline_image: None,
            source_axis_aligned: true,
            source_quad: None,
            layer_ids: Vec::new(),
            layer_name: None,
            layer_hidden: false,
            path_points: Vec::new(),
            path_paint: None,
            clip_points: Vec::new(),
            clip_bounds: None,
            source_operation: None,
            source_string: None,
            source_stream: None,
            skew: 0.0,
        };
        let inserted_at = self.pages[page_position].elements.len();
        self.pages[page_position].elements.push(element.clone());
        self.pages[page_position].invalidate_index();
        self.record(
            CanvasChange::Element {
                page_index,
                before: Box::new(None),
                after: Box::new(Some((inserted_at, element.clone()))),
            },
            true,
        );
        Ok(self.edit_outcome(page_index, Some(element)))
    }

    pub fn add_blank_page(
        &mut self,
        at: u32,
        width: f64,
        height: f64,
    ) -> Result<PdfCanvasEditOutcome> {
        validate_page_size(width, height)?;
        self.require_restructurable()?;
        let position = at as usize;
        if position > self.pages.len() {
            return Err(CoreError::OutOfBounds {
                start: position,
                end: position,
                len: self.pages.len(),
            });
        }
        let before = self.state();
        remap_page_links(&mut self.pages, |target| {
            if target >= at {
                target.saturating_add(1)
            } else {
                target
            }
        });
        self.navigation.remap_pages(|target| {
            if target >= at {
                target.saturating_add(1)
            } else {
                target
            }
        });
        self.pages.insert(
            position,
            PdfCanvasPage {
                index: at,
                width,
                height,
                rotate: 0,
                needs_ocr: false,
                ocr_complete: false,
                mode: PdfCanvasPageMode::EditableBlank,
                text_start: 0,
                text_end: 0,
                elements: Vec::new(),
                text: String::new(),
                source_id: None,
                element_index: ElementIndexCache::default(),
                // A page Titan is creating has no dependent geometry yet, and
                // nothing in it can point at another page.
                content_refusal: None,
                may_target_other_pages: false,
                resize_refusal: None,
                annotation_refusal: None,
                text_frames: BTreeMap::new(),
            },
        );
        self.normalize_page_indices();
        self.recompute_text_ranges()?;
        self.record_state(before, true);
        Ok(self.edit_outcome(at, None))
    }

    /// Delete a page for an extraction or a split, taking with it what led to
    /// it.
    ///
    /// Deleting a page by hand refuses while a bookmark, a named destination
    /// or a link still leads to it, so nothing goes unasked. Choosing which
    /// pages to keep is the asking: a bookmark into a page left out cannot come
    /// along. Such a bookmark keeps its title and its children and loses only
    /// its destination; a named destination to the page goes, and so does
    /// every link to the page or to that name.
    pub fn delete_page_for_extraction(&mut self, page_index: u32) -> Result<PdfCanvasEditOutcome> {
        let names: Vec<String> = self
            .navigation
            .named_destinations
            .iter()
            .filter(|destination| destination.page_index == Some(page_index))
            .map(|destination| destination.name.clone())
            .collect();
        let leads_here = |target: &Option<PdfCanvasLinkTarget>| match target {
            Some(PdfCanvasLinkTarget::Page { page_index: to }) => *to == page_index,
            Some(PdfCanvasLinkTarget::Named(name)) => names.contains(name),
            _ => false,
        };
        let links: Vec<u32> = self
            .pages
            .iter()
            .flat_map(|page| &page.elements)
            .filter(|element| leads_here(&element.link_target))
            .map(|element| element.id)
            .collect();
        for link in links {
            self.delete_element(link)?;
        }
        for bookmark in &mut self.navigation.bookmarks {
            if leads_here(&bookmark.target) {
                bookmark.target = None;
                bookmark.target_modified = true;
            }
        }
        for name in &names {
            self.navigation.delete_named_destination(name)?;
        }
        self.delete_page(page_index)
    }

    pub fn delete_page(&mut self, page_index: u32) -> Result<PdfCanvasEditOutcome> {
        if self.pages.len() == 1 {
            return Err(CoreError::Encode(
                "a PDF must contain at least one page".to_string(),
            ));
        }
        self.require_restructurable()?;
        let position = self.page_position(page_index)?;
        self.require_deletable_page(position)?;
        if let Some(reason) = self.navigation.page_delete_refusal(page_index) {
            return Err(CoreError::Encode(reason));
        }
        if self
            .pages
            .iter()
            .flat_map(|page| &page.elements)
            .any(|element| {
                matches!(
                    element.link_target,
                    Some(PdfCanvasLinkTarget::Page { page_index: target }) if target == page_index
                )
            })
        {
            return Err(CoreError::Encode(
                "that page is still the destination of a link; retarget or remove the link before deleting the page"
                    .to_string(),
            ));
        }
        let before = self.state();
        self.pages.remove(position);
        remap_page_links(&mut self.pages, |target| {
            if target > page_index {
                target - 1
            } else {
                target
            }
        });
        self.navigation.remap_pages(|target| {
            if target > page_index {
                target - 1
            } else {
                target
            }
        });
        self.normalize_page_indices();
        self.recompute_text_ranges()?;
        self.record_state(before, true);
        let remaining = page_index.min(self.pages.len().saturating_sub(1) as u32);
        Ok(self.edit_outcome(remaining, None))
    }

    pub fn reorder_page(&mut self, page_index: u32, to: u32) -> Result<PdfCanvasEditOutcome> {
        self.require_restructurable()?;
        let from = self.page_position(page_index)?;
        let destination = to as usize;
        if destination >= self.pages.len() {
            return Err(CoreError::OutOfBounds {
                start: destination,
                end: destination,
                len: self.pages.len(),
            });
        }
        if from == destination {
            return Ok(self.edit_outcome(page_index, None));
        }
        let before = self.state();
        let page = self.pages.remove(from);
        self.pages.insert(destination, page);
        remap_page_links(&mut self.pages, |target| {
            if target == page_index {
                to
            } else if page_index < to && target > page_index && target <= to {
                target - 1
            } else if page_index > to && target >= to && target < page_index {
                target.saturating_add(1)
            } else {
                target
            }
        });
        self.navigation.remap_pages(|target| {
            if target == page_index {
                to
            } else if page_index < to && target > page_index && target <= to {
                target - 1
            } else if page_index > to && target >= to && target < page_index {
                target.saturating_add(1)
            } else {
                target
            }
        });
        self.normalize_page_indices();
        self.recompute_text_ranges()?;
        self.record_state(before, true);
        Ok(self.edit_outcome(to, None))
    }

    pub fn resize_page(
        &mut self,
        page_index: u32,
        width: f64,
        height: f64,
    ) -> Result<PdfCanvasEditOutcome> {
        validate_page_size(width, height)?;
        let position = self.page_position(page_index)?;
        if self.pages[position].width == width && self.pages[position].height == height {
            return Ok(self.edit_outcome(page_index, None));
        }
        if let Some(reason) = &self.pages[position].resize_refusal {
            return Err(CoreError::Encode(reason.clone()));
        }
        // A resize rewrites the page's drawing program to rescale what is on
        // it, so it needs everything a content replacement needs.
        self.require_replaceable_page(position)?;
        let before = self.state();
        self.pages[position].width = width;
        self.pages[position].height = height;
        self.record_state(before, true);
        Ok(self.edit_outcome(page_index, None))
    }

    /// Turn a page on the screen, in quarter turns clockwise.
    ///
    /// Cheaper and safer than every other page operation, because it changes
    /// **only the page dictionary's `/Rotate`**: nothing on the page is
    /// redrawn, no content stream is touched, and the geometry of everything
    /// drawn on it is untouched. That is why it works on pages a resize is
    /// refused on: a scanned page that came out of the feeder sideways is
    /// exactly the case, and it usually carries the annotations and boxes that
    /// block a resize.
    ///
    /// `degrees` must be a multiple of 90; the specification allows nothing
    /// else, and a reader given 45 either ignores it or refuses the file.
    pub fn rotate_page(&mut self, page_index: u32, degrees: i32) -> Result<PdfCanvasEditOutcome> {
        if degrees % 90 != 0 {
            return Err(CoreError::Encode(
                "a PDF page can only be turned in quarter turns, so the rotation must be a multiple of 90 degrees"
                    .to_string(),
            ));
        }
        let position = self.page_position(page_index)?;
        // The page still needs an object of its own for the dictionary to be
        // replaced, but not the content replacement a resize needs.
        if self.pages[position].source_id.is_none()
            && self.pages[position].mode != PdfCanvasPageMode::EditableBlank
        {
            return Err(CoreError::Encode(
                "this page is written directly into the PDF page tree with no object of its own, so it cannot be turned"
                    .to_string(),
            ));
        }

        // Normalised into 0, 90, 180 or 270: readers vary on what they do with
        // 450 or -90, and the file should not depend on that.
        let rotate = ((self.pages[position].rotate + degrees) % 360 + 360) % 360;
        if rotate == self.pages[position].rotate {
            return Ok(self.edit_outcome(page_index, None));
        }

        let before = self.state();
        self.pages[position].rotate = rotate;
        // A quarter turn swaps what the page measures on screen. Everything
        // positioned on it is expressed in *display* space, so leaving these
        // alone would put every object off the side of a turned page.
        if degrees % 180 != 0 {
            let page = &mut self.pages[position];
            std::mem::swap(&mut page.width, &mut page.height);
        }
        self.pages[position].invalidate_index();
        self.record_state(before, true);
        Ok(self.edit_outcome(page_index, None))
    }

    /// Write this page's recognized words onto it as invisible text.
    ///
    /// The difference from [`Self::convert_scanned_page_to_editable_blank`] is
    /// the whole point of the operation: that one rebuilds the page from
    /// positioned objects and drops the scan, while this one leaves the page's
    /// drawing program alone and appends a text layer over it. The picture the
    /// user photographed is still the picture; the page is merely searchable
    /// now, which is what "a searchable PDF" means everywhere else.
    ///
    /// The glyphs are drawn in text rendering mode 3, so they select and copy
    /// but never paint. Each one is marked as an `OcrLayer` decoration so a
    /// later session can find the layer again rather than stacking a second
    /// one on top of it.
    pub fn persist_ocr_layer(&mut self, page_indices: &[u32]) -> Result<PdfDocumentEditOutcome> {
        let pages = self.selected_page_indices(page_indices)?;
        for page_index in &pages {
            let position = self.page_position(*page_index)?;
            let page = &self.pages[position];
            if !page.ocr_complete {
                return Err(CoreError::Encode(format!(
                    "page {} has no completed OCR results to write; recognize the page before persisting its text layer",
                    page_index + 1
                )));
            }
            if page.mode == PdfCanvasPageMode::EditableBlank {
                return Err(CoreError::Encode(format!(
                    "page {} was already rebuilt as an editable blank canvas, so its recognized words are ordinary text rather than an overlay",
                    page_index + 1
                )));
            }
            if page
                .elements
                .iter()
                .any(|element| element.decoration_kind == Some(PdfDocumentDecorationKind::OcrLayer))
            {
                return Err(CoreError::Encode(format!(
                    "page {} already carries a written OCR text layer; remove it before writing another",
                    page_index + 1
                )));
            }
            self.require_replaceable_page(position)?;
        }

        // The recognised words themselves are marked as the layer the file
        // carries: the save writes each where it is, in mode 3, so the glyphs
        // are positioned and selectable but never painted and the scan
        // underneath is unchanged. They stay the scan's words to edit, and the
        // file keeps up with every edit made to them after, rather than
        // holding a copy of them as they were when they were written.
        let is_word = |element: &PdfCanvasElement| {
            element.origin == PdfCanvasElementOrigin::Ocr
                && element.kind == PdfCanvasElementKind::OcrText
                && element
                    .text
                    .as_deref()
                    .is_some_and(|text| !text.trim().is_empty())
        };
        let mut positions = Vec::new();
        let mut ids = Vec::new();
        for page_index in &pages {
            let position = self.page_position(*page_index)?;
            positions.push(position);
            ids.extend(
                self.pages[position]
                    .elements
                    .iter()
                    .filter(|element| is_word(element))
                    .map(|element| element.id),
            );
        }
        if ids.is_empty() {
            return Err(CoreError::Encode(
                "the recognized pages produced no words to write".to_string(),
            ));
        }
        let before = self.state();
        for position in positions {
            for element in self.pages[position].elements.iter_mut() {
                if is_word(element) {
                    element.decoration_kind = Some(PdfDocumentDecorationKind::OcrLayer);
                    element.invisible = true;
                }
            }
            self.pages[position].invalidate_index();
        }
        self.record_state(before, true);
        self.document_outcome(pages, &ids)
    }

    pub fn convert_scanned_page_to_editable_blank(
        &mut self,
        page_index: u32,
    ) -> Result<PdfCanvasEditOutcome> {
        let position = self.page_position(page_index)?;
        let page = &self.pages[position];
        if !page.needs_ocr || !page.ocr_complete {
            return Err(CoreError::Encode(
                "only a scanned page with completed OCR can be converted to an editable blank canvas"
                    .to_string(),
            ));
        }
        if page.mode == PdfCanvasPageMode::EditableBlank {
            return Ok(self.edit_outcome(page_index, None));
        }
        let before = self.state();
        self.pages[position].mode = PdfCanvasPageMode::EditableBlank;
        for element in &mut self.pages[position].elements {
            if element.kind == PdfCanvasElementKind::OcrText {
                element.invisible = false;
                element.locked = false;
            } else if matches!(
                element.origin,
                PdfCanvasElementOrigin::PdfContent | PdfCanvasElementOrigin::Annotation
            ) {
                element.locked = true;
            }
        }
        self.record_state(before, true);
        Ok(self.edit_outcome(page_index, None))
    }

    pub fn undo(&mut self) -> Result<PdfCanvasEditOutcome> {
        let entry = self.undo.pop().ok_or(CoreError::NothingToUndo)?;
        let page_index = entry.change.page_index();
        // A failed apply must put the entry back. Popping it and returning the
        // error would destroy that step of the user's history: it is no longer
        // on the undo stack and never reached the redo stack, so the edit it
        // describes can neither be reversed nor replayed.
        if let Err(error) = self.apply_change(&entry.change, false) {
            self.undo.push(entry);
            return Err(error);
        }
        if entry.affects_file {
            self.file_change_depth = self.file_change_depth.saturating_sub(1);
            self.file_epoch = self.file_epoch.saturating_add(1);
        }
        self.redo.push(entry);
        self.mutation_epoch = self.mutation_epoch.saturating_add(1);
        Ok(self.edit_outcome(
            page_index.min(self.pages.len().saturating_sub(1) as u32),
            None,
        ))
    }

    pub fn redo(&mut self) -> Result<PdfCanvasEditOutcome> {
        let entry = self.redo.pop().ok_or(CoreError::NothingToRedo)?;
        let page_index = entry.change.page_index();
        if let Err(error) = self.apply_change(&entry.change, true) {
            self.redo.push(entry);
            return Err(error);
        }
        if entry.affects_file {
            self.file_change_depth = self.file_change_depth.saturating_add(1);
            self.file_epoch = self.file_epoch.saturating_add(1);
        }
        self.undo.push(entry);
        self.mutation_epoch = self.mutation_epoch.saturating_add(1);
        Ok(self.edit_outcome(
            page_index.min(self.pages.len().saturating_sub(1) as u32),
            None,
        ))
    }

    fn change_element(
        &mut self,
        element_id: u32,
        change: impl FnOnce(&mut PdfCanvasElement) -> Result<()>,
    ) -> Result<PdfCanvasEditOutcome> {
        let (_, element_position) = self.element_position(element_id)?;
        let page_position = self
            .pages
            .iter()
            .position(|page| page.elements.iter().any(|element| element.id == element_id))
            .expect("element position was just resolved");
        if self.pages[page_position].elements[element_position].locked {
            return Err(CoreError::Encode(
                "that PDF canvas object is locked".to_string(),
            ));
        }
        self.change_element_at(page_position, element_position, true, change)
    }

    fn change_element_allow_locked(
        &mut self,
        element_id: u32,
        change: impl FnOnce(&mut PdfCanvasElement) -> Result<()>,
    ) -> Result<PdfCanvasEditOutcome> {
        let (page_position, element_position) = self.element_position(element_id)?;
        self.change_element_at(page_position, element_position, false, change)
    }

    fn change_element_at(
        &mut self,
        page_position: usize,
        element_position: usize,
        affects_file: bool,
        change: impl FnOnce(&mut PdfCanvasElement) -> Result<()>,
    ) -> Result<PdfCanvasEditOutcome> {
        // An annotation is not part of the page's drawing program, so changing
        // one needs no permission to replace that program. This is why a page
        // Titan will not redraw can still be marked up.
        let annotation = self.pages[page_position]
            .elements
            .get(element_position)
            .is_some_and(|element| element.kind == PdfCanvasElementKind::Annotation);
        if affects_file && !annotation {
            self.require_replaceable_page(page_position)?;
        }
        let page_index = self.pages[page_position].index;
        let before = self.pages[page_position].elements[element_position].clone();
        change(&mut self.pages[page_position].elements[element_position])?;
        self.pages[page_position].invalidate_index();
        let after = self.pages[page_position].elements[element_position].clone();
        if before == after {
            return Ok(self.edit_outcome(page_index, Some(after)));
        }
        self.refresh_page_text(page_position);
        self.recompute_text_ranges()?;
        self.record(
            CanvasChange::Element {
                page_index,
                before: Box::new(Some((element_position, before))),
                after: Box::new(Some((element_position, after.clone()))),
            },
            affects_file,
        );
        Ok(self.edit_outcome(page_index, Some(after)))
    }

    fn validate_bounds_for_element(&self, element_id: u32, bounds: PdfCanvasBounds) -> Result<()> {
        let element = self.element(element_id)?;
        self.validate_bounds(element.page_index, bounds)
    }

    fn validate_bounds(&self, page_index: u32, bounds: PdfCanvasBounds) -> Result<()> {
        let page = self.page(page_index)?;
        let values = [bounds.left, bounds.top, bounds.width, bounds.height];
        if values.iter().any(|value| !value.is_finite())
            || bounds.width <= 0.0
            || bounds.height <= 0.0
        {
            return Err(CoreError::Decode(
                "PDF canvas bounds must be finite and have positive size".to_string(),
            ));
        }
        let limit = page.width.max(page.height) * 100.0;
        if values.iter().any(|value| value.abs() > limit) {
            return Err(CoreError::Decode(
                "PDF canvas bounds are unreasonably far outside the page".to_string(),
            ));
        }
        Ok(())
    }

    fn page_position(&self, page_index: u32) -> Result<usize> {
        self.pages
            .iter()
            .position(|page| page.index == page_index)
            .ok_or_else(|| CoreError::Decode(format!("PDF has no page {}", page_index + 1)))
    }

    fn element_position(&self, element_id: u32) -> Result<(usize, usize)> {
        for (page_position, page) in self.pages.iter().enumerate() {
            if let Some(element_position) = page
                .elements
                .iter()
                .position(|element| element.id == element_id)
            {
                return Ok((page_position, element_position));
            }
        }
        Err(CoreError::Decode(format!(
            "PDF canvas has no object with id {element_id}"
        )))
    }

    fn refresh_page_text(&mut self, page_position: usize) {
        let page = &mut self.pages[page_position];
        let mut lines: BTreeMap<(u32, u32), Vec<&PdfCanvasElement>> = BTreeMap::new();
        for element in &page.elements {
            if !matches!(
                element.kind,
                PdfCanvasElementKind::Text | PdfCanvasElementKind::OcrText
            ) || element.text.as_deref().is_none_or(str::is_empty)
            {
                continue;
            }
            lines
                .entry((
                    element.block_index.unwrap_or(u32::MAX),
                    element.line_index.unwrap_or(u32::MAX),
                ))
                .or_default()
                .push(element);
        }

        let mut rendered_lines = Vec::with_capacity(lines.len());
        for (_, mut elements) in lines {
            elements.sort_by(|left, right| {
                left.word_index
                    .unwrap_or(u32::MAX)
                    .cmp(&right.word_index.unwrap_or(u32::MAX))
                    .then(
                        left.bounds
                            .left
                            .partial_cmp(&right.bounds.left)
                            .unwrap_or(std::cmp::Ordering::Equal),
                    )
            });
            let mut line = String::new();
            let mut previous: Option<&PdfCanvasElement> = None;
            for element in elements {
                let text = element.text.as_deref().unwrap_or_default();
                line.push_str(&element.text_prefix);
                if let Some(prior) = previous {
                    let separated = element.origin != PdfCanvasElementOrigin::Ocr
                        && prior.origin != PdfCanvasElementOrigin::Ocr
                        && element.bounds.left - prior.bounds.right()
                            > prior.font_size.unwrap_or(prior.bounds.height) * 0.2;
                    let line_has_space = line.chars().next_back().is_some_and(char::is_whitespace);
                    let text_has_space = text.chars().next().is_some_and(char::is_whitespace);
                    if separated && !line_has_space && !text_has_space {
                        line.push(' ');
                    }
                }
                line.push_str(text);
                line.push_str(&element.text_suffix);
                previous = Some(element);
            }
            rendered_lines.push(line.trim_end().to_string());
        }
        page.text = rendered_lines.join("\n");
    }

    fn normalize_page_indices(&mut self) {
        for (index, page) in self.pages.iter_mut().enumerate() {
            page.index = index as u32;
            for element in &mut page.elements {
                element.page_index = page.index;
            }
        }
    }

    fn state(&self) -> CanvasState {
        CanvasState {
            pages: self.pages.clone(),
            navigation: self.navigation.clone(),
            metadata: self.metadata.clone(),
        }
    }

    fn record_state(&mut self, before: CanvasState, affects_file: bool) {
        let after = self.state();
        self.record(
            CanvasChange::State {
                before: Box::new(before),
                after: Box::new(after),
            },
            affects_file,
        );
    }

    fn record(&mut self, change: CanvasChange, affects_file: bool) {
        if self.undo.len() == MAX_CANVAS_HISTORY {
            self.undo.remove(0);
        }
        let cost = change.heap_cost();
        self.undo.push(CanvasHistoryEntry {
            change,
            affects_file,
            cost,
        });
        self.trim_history();
        self.redo.clear();
        self.mutation_epoch = self.mutation_epoch.saturating_add(1);
        if affects_file {
            self.file_change_depth = self.file_change_depth.saturating_add(1);
            self.file_epoch = self.file_epoch.saturating_add(1);
        }
    }

    /// Drop the oldest undo entries until the history fits its memory budget.
    ///
    /// A structural change stores the page list before *and* after it, so one
    /// entry on a large scanned document can be tens of megabytes. A thousand
    /// of those is an out-of-memory kill on a phone, and losing the oldest
    /// undo steps is a far better outcome than losing the whole session.
    ///
    /// The newest entry is always kept, however large: an undo stack that
    /// refused to record the change just made would be worse than useless.
    fn trim_history(&mut self) {
        let mut total: usize = self.undo.iter().map(|entry| entry.cost).sum();
        while total > MAX_CANVAS_HISTORY_BYTES && self.undo.len() > 1 {
            total -= self.undo.remove(0).cost;
        }
    }

    /// Apply a history entry, leaving the canvas untouched if it cannot be.
    ///
    /// A half-applied change is worse than a refused one: the caller has
    /// already decided whether the entry moves between the undo and redo
    /// stacks, so a partial mutation would leave the canvas in a state no
    /// history entry describes and none can reverse.
    fn apply_change(&mut self, change: &CanvasChange, forward: bool) -> Result<()> {
        match change {
            CanvasChange::Element {
                page_index,
                before,
                after,
            } => {
                let target = if forward { after } else { before };
                let other = if forward { before } else { after };
                // Resolved before any mutation, so an unknown page cannot
                // half-apply.
                let page_position = self.page_position(*page_index)?;
                let restore_elements = self.pages[page_position].elements.clone();
                let restore_text = self.pages[page_position].text.clone();

                if let Some((_, element)) = other.as_ref() {
                    if let Some(position) = self.pages[page_position]
                        .elements
                        .iter()
                        .position(|candidate| candidate.id == element.id)
                    {
                        self.pages[page_position].elements.remove(position);
                    }
                }
                self.pages[page_position].invalidate_index();
                if let Some((position, element)) = target.as_ref() {
                    let position = (*position).min(self.pages[page_position].elements.len());
                    self.pages[page_position]
                        .elements
                        .insert(position, element.clone());
                }
                self.refresh_page_text(page_position);

                if let Err(error) = self.recompute_text_ranges() {
                    self.pages[page_position].elements = restore_elements;
                    // Today this is redundant: the invalidation above already
                    // emptied the cache and nothing between here and there
                    // queries it, so no test can tell whether this line is
                    // present. It is kept because that is a property of where
                    // the other call sits, not of this branch: the moment a
                    // lookup appears in between, the restored list needs it.
                    self.pages[page_position].invalidate_index();
                    self.pages[page_position].text = restore_text;
                    // Restoring a state whose ranges were already valid cannot
                    // fail, but swallowing the result would hide it if it did.
                    self.recompute_text_ranges()?;
                    return Err(error);
                }
                Ok(())
            }
            CanvasChange::State { before, after } => {
                let restore = self.state();
                let target = if forward { after } else { before };
                self.pages = target.pages.clone();
                self.navigation = target.navigation.clone();
                self.metadata = target.metadata.clone();
                self.normalize_page_indices();
                if let Err(error) = self.recompute_text_ranges() {
                    self.pages = restore.pages;
                    self.navigation = restore.navigation;
                    self.metadata = restore.metadata;
                    self.recompute_text_ranges()?;
                    return Err(error);
                }
                Ok(())
            }
        }
    }

    fn edit_outcome(
        &self,
        page_index: u32,
        element: Option<PdfCanvasElement>,
    ) -> PdfCanvasEditOutcome {
        // The patch is filled in by the document boundary, which is the only
        // place that holds the pre-edit text to diff against.
        PdfCanvasEditOutcome {
            element,
            page_index,
            text_patch: None,
            can_undo: self.can_undo(),
            can_redo: self.can_redo(),
        }
    }

    /// Discard recognition results so the pages can be recognized again.
    ///
    /// A first pass can be wrong: the wrong language, a page that was upside
    /// down, an engine that has since improved, and without this the results
    /// were final for the life of the open document. Recognition is a derived
    /// read result rather than an edit, so clearing it does not touch history
    /// or mark the document dirty, exactly like applying it.
    ///
    /// A layer already written into the page is a different thing: those glyphs
    /// are in the file. Remove them with the ordinary decoration call first.
    pub fn clear_ocr(&mut self, page_indices: &[u32]) -> Result<u32> {
        let pages = self.selected_page_indices(page_indices)?;
        for page_index in &pages {
            let position = self.page_position(*page_index)?;
            let page = &self.pages[position];
            if page
                .elements
                .iter()
                .any(|element| element.decoration_kind == Some(PdfDocumentDecorationKind::OcrLayer))
            {
                return Err(CoreError::Encode(format!(
                    "page {} has a written OCR text layer; remove that decoration before recognizing the page again",
                    page_index + 1
                )));
            }
            if !page.ocr_complete {
                return Err(CoreError::Decode(format!(
                    "page {} has no recognition results to discard",
                    page_index + 1
                )));
            }
        }

        let mut cleared = 0u32;
        for page_index in &pages {
            let page = self.page_mut(*page_index)?;
            let before = page.elements.len();
            page.elements
                .retain(|element| element.origin != PdfCanvasElementOrigin::Ocr);
            cleared = cleared.saturating_add((before - page.elements.len()) as u32);
            page.invalidate_index();
            page.text = String::new();
            page.ocr_complete = false;
        }
        self.recompute_text_ranges()?;
        Ok(cleared)
    }

    pub fn ocr_plan(&self, document_revision: u64) -> PdfOcrPlan {
        PdfOcrPlan {
            document_revision,
            source_fingerprint: self.source_fingerprint.clone(),
            pages: self
                .pages
                .iter()
                .filter(|page| page.needs_ocr && !page.ocr_complete)
                .map(|page| PdfOcrPagePlan {
                    page_index: page.index,
                    width_points: page.width,
                    height_points: page.height,
                    rotate: page.rotate,
                })
                .collect(),
        }
    }

    /// Validate and ingest native OCR. Recognition is a derived read result,
    /// not a user edit: callers update the document's searchable text without
    /// marking the original PDF dirty.
    pub fn apply_ocr(
        &mut self,
        expected_revision: u64,
        current_revision: u64,
        expected_fingerprint: &str,
        results: Vec<PdfOcrPageResult>,
    ) -> Result<PdfOcrApplyOutcome> {
        self.apply_ocr_with_scans(
            expected_revision,
            current_revision,
            expected_fingerprint,
            results,
            &HashMap::new(),
        )
    }

    /// Apply recognition, with the pixels of the scans the words were read
    /// from, by page. With a page's pixels each word is sized and set on its
    /// baseline from its own ink; without, from its box.
    pub fn apply_ocr_with_scans(
        &mut self,
        expected_revision: u64,
        current_revision: u64,
        expected_fingerprint: &str,
        results: Vec<PdfOcrPageResult>,
        scans: &HashMap<u32, ScanPixels>,
    ) -> Result<PdfOcrApplyOutcome> {
        if self.can_undo() || self.can_redo() || self.has_user_edits() {
            return Err(CoreError::Decode(
                "OCR cannot be applied while the positioned canvas has edit history; save and reopen the exact PDF bytes first"
                    .to_string(),
            ));
        }
        if expected_revision != current_revision {
            return Err(CoreError::Decode(format!(
                "OCR was started at document revision {expected_revision}, but the document is now at revision {current_revision}"
            )));
        }
        if expected_fingerprint != self.source_fingerprint {
            return Err(CoreError::Decode(
                "OCR results were produced from different PDF bytes than this document".to_string(),
            ));
        }
        if results.is_empty() {
            return Err(CoreError::Decode(
                "OCR returned no page results; an empty page must still have a page result"
                    .to_string(),
            ));
        }

        let mut seen = HashSet::new();
        for result in &results {
            if !seen.insert(result.page_index) {
                return Err(CoreError::Decode(format!(
                    "OCR returned page {} more than once",
                    result.page_index + 1
                )));
            }
            let page = self.page(result.page_index)?;
            validate_ocr_page(page, result)?;
        }

        let created_count: usize = results.iter().map(ocr_element_count).sum();
        let created_count = u32::try_from(created_count).map_err(|_| {
            CoreError::Decode("OCR returned too many positioned text objects".to_string())
        })?;
        self.next_element_id
            .checked_add(created_count)
            .ok_or_else(|| CoreError::Decode("PDF contains too many canvas objects".to_string()))?;
        preflight_ocr_text_ranges(&self.pages, &results)?;

        let mut words_added = 0u32;
        for result in results {
            words_added = words_added.saturating_add(self.apply_ocr_page(result, scans)?);
        }
        self.recompute_text_ranges()?;
        for page_index in seen.iter().copied() {
            let page = self.page(page_index)?.clone();
            if let Some(base) = self.base_pages.iter_mut().find(|base| {
                page.source_id
                    .zip(base.source_id)
                    .is_some_and(|(page_id, base_id)| page_id == base_id)
                    || (page.source_id.is_none()
                        && base.source_id.is_none()
                        && base.index == page_index)
            }) {
                *base = page;
            }
        }
        let remaining_pages = self
            .pages
            .iter()
            .filter(|page| page.needs_ocr && !page.ocr_complete)
            .count() as u32;
        Ok(PdfOcrApplyOutcome {
            pages_applied: seen.len() as u32,
            words_added,
            remaining_pages,
            text: self.text(),
        })
    }

    fn apply_ocr_page(
        &mut self,
        result: PdfOcrPageResult,
        scans: &HashMap<u32, ScanPixels>,
    ) -> Result<u32> {
        let mut staged = Vec::new();
        let mut lines = Vec::new();
        let mut words_added = 0u32;
        let page_index = result.page_index;
        let (page_width, page_height) = {
            let page = self.page(page_index)?;
            (page.width, page.height)
        };

        for (block_index, block) in result.blocks.into_iter().enumerate() {
            for (line_index, line) in block.lines.into_iter().enumerate() {
                lines.push(line.text.clone());

                if line.words.is_empty() {
                    staged.push(PendingOcrElement {
                        text: line.text,
                        text_prefix: String::new(),
                        text_suffix: String::new(),
                        bounds: normalized_to_page(line.bounds, page_width, page_height),
                        confidence: line.confidence,
                        language: line.language,
                        rotation_degrees: line.rotation_degrees.unwrap_or(0.0),
                        block_index: block_index as u32,
                        line_index: line_index as u32,
                        word_index: 0,
                    });
                    words_added = words_added.saturating_add(1);
                    continue;
                }

                let Some(affixes) = ocr_word_affixes(&line.text, &line.words) else {
                    staged.push(PendingOcrElement {
                        text: line.text,
                        text_prefix: String::new(),
                        text_suffix: String::new(),
                        bounds: normalized_to_page(line.bounds, page_width, page_height),
                        confidence: line.confidence,
                        language: line.language,
                        rotation_degrees: line.rotation_degrees.unwrap_or(0.0),
                        block_index: block_index as u32,
                        line_index: line_index as u32,
                        word_index: 0,
                    });
                    words_added = words_added.saturating_add(1);
                    continue;
                };

                for (word_index, (word, (text_prefix, text_suffix))) in
                    line.words.into_iter().zip(affixes).enumerate()
                {
                    staged.push(PendingOcrElement {
                        text: word.text,
                        text_prefix,
                        text_suffix,
                        bounds: normalized_to_page(word.bounds, page_width, page_height),
                        confidence: word.confidence.or(line.confidence),
                        language: word.language.or_else(|| line.language.clone()),
                        rotation_degrees: word
                            .rotation_degrees
                            .or(line.rotation_degrees)
                            .unwrap_or(0.0),
                        block_index: block_index as u32,
                        line_index: line_index as u32,
                        word_index: word_index as u32,
                    });
                    words_added = words_added.saturating_add(1);
                }
            }
        }

        // On a page that already has text, drop the words that landed on it.
        // The engine read the whole page, so everything it found over existing
        // text is a duplicate of something already searchable.
        let existing = {
            let page = self.page(page_index)?;
            if page.needs_ocr {
                Vec::new()
            } else {
                existing_text_bounds(page)
            }
        };
        let had_existing_text = !existing.is_empty();
        let staged: Vec<PendingOcrElement> = if existing.is_empty() {
            staged
        } else {
            staged
                .into_iter()
                .filter(|item| {
                    !existing
                        .iter()
                        .any(|bounds| bounds_overlap(item.bounds, *bounds))
                })
                .collect()
        };
        // Nothing survived, so the page is text that was already searchable.
        // Reporting success for a no-op would tell a UI that recognition had
        // added something when it added nothing.
        if had_existing_text && staged.is_empty() {
            return Err(CoreError::Decode(format!(
                "page {} already has a PDF text layer, and every word recognized on it falls on text that is already searchable",
                page_index + 1
            )));
        }
        let words_added = words_added.min(staged.len() as u32);

        // The type each word was printed in: its size and baseline, from its
        // own ink where the scan can be read, so a retyped word comes out as
        // tall as the one it replaces and sitting where it sat.
        let scan = scans.get(&page_index);
        let typed: Vec<(PdfCanvasBounds, f64, Option<PdfCanvasColor>)> = staged
            .iter()
            .map(|item| recognised_type_box(item, scan, &self.fonts))
            .collect();
        let mut created = Vec::with_capacity(staged.len());
        for (item, (bounds, font_size, ink)) in staged.into_iter().zip(typed) {
            let id = self.take_element_id()?;
            created.push(PdfCanvasElement {
                embolden: 0.0,
                text_style: PdfTextRunStyle::default(),
                id,
                page_index,
                kind: PdfCanvasElementKind::OcrText,
                origin: PdfCanvasElementOrigin::Ocr,
                bounds,
                rotation_degrees: normalize_degrees(item.rotation_degrees),
                z_index: i32::MAX / 4 + item.block_index as i32,
                locked: false,
                group_id: None,
                decoration_kind: None,
                underlay: false,
                text: Some(item.text),
                text_prefix: item.text_prefix,
                text_suffix: item.text_suffix,
                font_name: None,
                font_size: Some(font_size),
                // The ink the word was printed in, so an editor shows it in
                // that colour: nothing else says what colour it is.
                color: ink,
                invisible: true,
                confidence: item.confidence,
                language: item.language,
                block_index: Some(item.block_index),
                line_index: Some(item.line_index),
                word_index: Some(item.word_index),
                resource_name: None,
                annotation_kind: None,
                link_target: None,
                link_target_modified: false,
                annotation: None,
                annotation_index: None,
                reply_to: None,
                source_style: None,
                source_annotation: None,
                image: None,
                image_crop: None,
                image_mask: None,
                opacity: 1.0,
                blend_mode: PdfCanvasBlendMode::Normal,
                ink: None,
                inline_image: None,
                source_axis_aligned: true,
                source_quad: None,
                layer_ids: Vec::new(),
                layer_name: None,
                layer_hidden: false,
                path_points: Vec::new(),
                path_paint: None,
                clip_points: Vec::new(),
                clip_bounds: None,
                source_operation: None,
                source_string: None,
                source_stream: None,
                skew: 0.0,
            });
        }

        let page = self.page_mut(page_index)?;
        page.elements
            .retain(|element| element.origin != PdfCanvasElementOrigin::Ocr);
        page.elements.extend(created);
        page.invalidate_index();
        page.text = lines.join("\n");
        page.ocr_complete = true;
        Ok(words_added)
    }

    fn take_element_id(&mut self) -> Result<u32> {
        let id = self.next_element_id;
        self.next_element_id = self
            .next_element_id
            .checked_add(1)
            .ok_or_else(|| CoreError::Decode("PDF contains too many canvas objects".to_string()))?;
        Ok(id)
    }

    /// Recompute every page's UTF-16 range, all or nothing.
    ///
    /// The ranges are worked out in full before any are written, so a document
    /// too large to address cannot leave half the pages renumbered against the
    /// other half: offsets that disagree with the text send every later edit
    /// to the wrong characters.
    fn recompute_text_ranges(&mut self) -> Result<()> {
        let ranges = text_ranges(&self.pages)?;
        for (page, (start, end)) in self.pages.iter_mut().zip(ranges) {
            page.text_start = start;
            page.text_end = end;
        }
        Ok(())
    }
}

/// Every page's UTF-16 range, without touching anything.
///
/// Pages are joined by a single newline, so each page after the first starts
/// one code unit past the previous page's end.
fn text_ranges(pages: &[PdfCanvasPage]) -> Result<Vec<(u32, u32)>> {
    let too_large = || CoreError::Decode("PDF text is too large for UTF-16 offsets".to_string());
    let mut out = Vec::with_capacity(pages.len());
    let mut cursor = 0u32;
    for (index, page) in pages.iter().enumerate() {
        let length = u32::try_from(page.text.encode_utf16().count()).map_err(|_| too_large())?;
        let end = cursor.checked_add(length).ok_or_else(too_large)?;
        out.push((cursor, end));
        cursor = end;
        if index + 1 < pages.len() {
            cursor = cursor.checked_add(1).ok_or_else(too_large)?;
        }
    }
    Ok(out)
}

fn ocr_element_count(result: &PdfOcrPageResult) -> usize {
    result
        .blocks
        .iter()
        .flat_map(|block| &block.lines)
        .map(|line| {
            if line.words.is_empty() || ocr_word_affixes(&line.text, &line.words).is_none() {
                1
            } else {
                line.words.len()
            }
        })
        .sum()
}

fn ocr_result_text(result: &PdfOcrPageResult) -> String {
    result
        .blocks
        .iter()
        .flat_map(|block| &block.lines)
        .map(|line| line.text.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

fn preflight_ocr_text_ranges(pages: &[PdfCanvasPage], results: &[PdfOcrPageResult]) -> Result<()> {
    let replacements: HashMap<u32, String> = results
        .iter()
        .map(|result| (result.page_index, ocr_result_text(result)))
        .collect();
    let mut cursor = 0u32;
    for (index, page) in pages.iter().enumerate() {
        let text = replacements
            .get(&page.index)
            .map(String::as_str)
            .unwrap_or(page.text());
        let length = u32::try_from(text.encode_utf16().count()).map_err(|_| {
            CoreError::Decode("PDF text is too large for UTF-16 offsets".to_string())
        })?;
        cursor = cursor.checked_add(length).ok_or_else(|| {
            CoreError::Decode("PDF text is too large for UTF-16 offsets".to_string())
        })?;
        if index + 1 < pages.len() {
            cursor = cursor.checked_add(1).ok_or_else(|| {
                CoreError::Decode("PDF text is too large for UTF-16 offsets".to_string())
            })?;
        }
    }
    Ok(())
}

fn ocr_word_affixes(line: &str, words: &[PdfOcrWord]) -> Option<Vec<(String, String)>> {
    let mut out = vec![(String::new(), String::new()); words.len()];
    let mut cursor = 0usize;
    for (index, word) in words.iter().enumerate() {
        let offset = line.get(cursor..)?.find(&word.text)?;
        let start = cursor.checked_add(offset)?;
        let separator = line.get(cursor..start)?;
        if !separator.chars().all(char::is_whitespace) {
            return None;
        }
        if index == 0 {
            out[index].0 = separator.to_string();
        } else {
            out[index - 1].1 = separator.to_string();
        }
        cursor = start.checked_add(word.text.len())?;
    }
    let trailing = line.get(cursor..)?;
    if !trailing.chars().all(char::is_whitespace) {
        return None;
    }
    if let Some(last) = out.last_mut() {
        last.1 = trailing.to_string();
    }
    Some(out)
}

impl CanvasChange {
    fn page_index(&self) -> u32 {
        match self {
            Self::Element { page_index, .. } => *page_index,
            Self::State { before, after } => after
                .pages
                .first()
                .or_else(|| before.pages.first())
                .map(|page| page.index)
                .unwrap_or(0),
        }
    }
}

#[derive(Debug)]
/// The pixels of a page's scan, and where on the page they are drawn.
pub struct ScanPixels {
    pub width: u32,
    pub height: u32,
    /// Three bytes a pixel, rows from the top.
    pub rgb: Vec<u8>,
    pub image: PdfCanvasBounds,
}

/// A recognised word's type box: `size` tall, set on its baseline the way any
/// run of text is, and its size.
///
/// A recognition box holds a word's ink, and how much of an em that is depends
/// on its letters and on the face. The ink's height is read off the scan where
/// there is one, or taken from the box; the letters' reach is measured by
/// drawing them in the face a rewrite would use. Size is the one over the
/// other, and the baseline sits the letters' measured depth above the ink's
/// bottom. A word that cannot be measured keeps its box.
fn recognised_type_box(
    item: &PendingOcrElement,
    scan: Option<&ScanPixels>,
    fonts: &FontSet,
) -> (PdfCanvasBounds, f64, Option<PdfCanvasColor>) {
    let word = item.bounds;
    let inked = scan.and_then(|scan| ink_rows(scan, word));
    let ink = inked.map(|(_, _, ink)| ink);
    let unmeasured = (word, word.height.max(1.0), ink);
    // A recogniser reports almost every word a fraction of a degree off
    // level, which is its estimate, not the print. The ink of a word tipped
    // that little reaches a little higher at one end and lower at the other
    // than a level word's: that much is taken off what is measured, half from
    // each side. A word tipped further than a quarter of its height across its
    // width is measured by its box.
    let tilt = normalize_degrees(item.rotation_degrees);
    let tilt = tilt.min(360.0 - tilt);
    let drift = if tilt < 45.0 {
        word.width * tilt.to_radians().tan()
    } else {
        f64::INFINITY
    };
    if drift > 0.25 * word.height {
        return unmeasured;
    }
    let Some((above, below)) = super::reach::text_reach(&item.text, fonts) else {
        return unmeasured;
    };
    let (ink_top, ink_bottom) = inked
        .map(|(top, bottom, _)| (top, bottom))
        .unwrap_or((word.top, word.bottom()));
    let (ink_top, ink_bottom) = (ink_top + drift / 2.0, ink_bottom - drift / 2.0);
    let size = (ink_bottom - ink_top) / (above - below);
    // A measurement far from the box it came from was read off something else:
    // a rule, a stamp, a neighbouring line.
    if !(size.is_finite() && size >= word.height * 0.5 && size <= word.height * 4.0) {
        return unmeasured;
    }
    let baseline = ink_bottom + below * size;
    (
        PdfCanvasBounds {
            left: word.left,
            top: baseline - size * super::blocks::ASCENT,
            width: word.width,
            height: size,
        },
        size,
        ink,
    )
}

/// The first and last rows of ink of the word at `word` on a scan, in page
/// points, including ink the recognition box cut through, and the ink's
/// colour.
fn ink_rows(scan: &ScanPixels, word: PdfCanvasBounds) -> Option<(f64, f64, PdfCanvasColor)> {
    let colors = sample_scan_colors(&scan.rgb, scan.width, scan.height, scan.image, word);
    let area = colors.ink_bounds?;
    let paper = [colors.paper.red, colors.paper.green, colors.paper.blue].map(|c| c * 255.0);
    let luma = |pixel: [f64; 3]| 0.299 * pixel[0] + 0.587 * pixel[1] + 0.114 * pixel[2];
    let paper_luma = luma(paper);
    let (columns, rows) = (scan.width as f64, scan.height as f64);
    let pixel_width = scan.image.width / columns;
    let pixel_height = scan.image.height / rows;
    let inked = |x: f64, y: f64| {
        let column = ((x - scan.image.left) / scan.image.width * columns).floor();
        let row = ((y - scan.image.top) / scan.image.height * rows).floor();
        if column < 0.0 || row < 0.0 || column >= columns || row >= rows {
            return false;
        }
        let index = (row as usize * scan.width as usize + column as usize) * 3;
        scan.rgb.get(index..index + 3).is_some_and(|pixel| {
            (luma([pixel[0], pixel[1], pixel[2]].map(f64::from)) - paper_luma).abs() > 60.0
        })
    };
    let row_inked = |y: f64| {
        let mut x = area.left;
        while x <= area.right() {
            if inked(x, y) {
                return true;
            }
            x += pixel_width;
        }
        false
    };
    let mut first = None;
    let mut last = None;
    let mut y = area.top + pixel_height / 2.0;
    while y <= area.bottom() {
        if row_inked(y) {
            first.get_or_insert(y - pixel_height / 2.0);
            last = Some(y + pixel_height / 2.0);
        }
        y += pixel_height;
    }
    Some((first?, last?, colors.ink))
}

struct PendingOcrElement {
    text: String,
    text_prefix: String,
    text_suffix: String,
    bounds: PdfCanvasBounds,
    confidence: Option<f64>,
    language: Option<String>,
    rotation_degrees: f64,
    block_index: u32,
    line_index: u32,
    word_index: u32,
}

fn page_elements(
    document: &PdfDocument,
    page: &Page,
    extracted: &PageText,
    page_indices: &HashMap<ObjectId, u32>,
    layers: &HashMap<ObjectId, PdfLayer>,
    next_id: &mut u32,
) -> (
    Vec<PdfCanvasElement>,
    BTreeMap<u32, super::blocks::PdfTextFrame>,
) {
    let transform = PageCoordinates::new(page);
    let content = page_content(document, page);
    let operations = parse_content(&content);
    let text_structure = text_structure(extracted);
    // The page's own text, by where its operation is in the page's stream.
    // Text drawn inside a form carries a place in the *form's* stream, which
    // is numbered from zero as the page's is: keyed together, a page operation
    // that drew nothing of its own: the second half of a mark written as its
    // own `TJ`: took a letter from a form at the same place, and one that
    // drew text could lose it to the form's. Form text is walked below.
    let mut text_by_source: HashMap<(usize, usize), &TextItem> = HashMap::new();
    for item in &extracted.items {
        if let (Some(source), None) = (item.source, item.source_stream) {
            text_by_source.insert(source, item);
        }
    }

    let mut out = Vec::new();
    let mut stack = Vec::new();
    let mut ctm = Matrix::IDENTITY;
    let mut opacity = 1.0;
    let mut blend_mode = PdfCanvasBlendMode::Normal;
    let mut image_metadata: Vec<Option<(Option<PdfCanvasImageCrop>, Option<PdfCanvasImageMask>)>> =
        Vec::new();
    let mut group_metadata: Vec<Option<u32>> = Vec::new();
    let mut decoration_metadata: Vec<Option<DecorationMetadata>> = Vec::new();
    let mut layer_metadata: Vec<Option<CanvasLayerScope>> = Vec::new();
    // Text a block rewrite set, and the frame it was set in.
    let mut text_block_metadata: Vec<Option<TextBlockMetadata>> = Vec::new();
    let mut text_frames: BTreeMap<u32, super::blocks::PdfTextFrame> = BTreeMap::new();
    let mut path_points: Vec<(f64, f64)> = Vec::new();
    // Paint state. PDF starts every page with black in DeviceGray and a line
    // width of 1.0, so those are the defaults rather than "unset".
    let mut fill_color = PdfCanvasColor {
        red: 0.0,
        green: 0.0,
        blue: 0.0,
    };
    let mut stroke_color = fill_color;
    let mut line_width = 1.0f64;
    // Clipping. `W`/`W*` mark the *current* path as the new clip, which only
    // takes effect once that path is ended by a paint operator or `n`.
    let mut clip_path: Option<Vec<PdfCanvasPoint>> = None;
    let mut clip_bounds: Option<PdfCanvasBounds> = None;
    let mut clip_pending = false;
    let mut z_index = 0i32;

    for (operation_index, operation) in operations.iter().enumerate() {
        let first_new_element = out.len();
        match operation.operator.as_str() {
            "q" => stack.push((
                ctm,
                opacity,
                blend_mode,
                fill_color,
                stroke_color,
                line_width,
                clip_path.clone(),
                clip_bounds,
            )),
            "Q" => {
                let black = PdfCanvasColor {
                    red: 0.0,
                    green: 0.0,
                    blue: 0.0,
                };
                let restored = stack.pop().unwrap_or((
                    Matrix::IDENTITY,
                    1.0,
                    PdfCanvasBlendMode::Normal,
                    black,
                    black,
                    1.0,
                    None,
                    None,
                ));
                ctm = restored.0;
                opacity = restored.1;
                blend_mode = restored.2;
                fill_color = restored.3;
                stroke_color = restored.4;
                line_width = restored.5;
                clip_path = restored.6;
                clip_bounds = restored.7;
            }
            "w" => {
                if let Some(width) = operation.number(0) {
                    // Widths are in user space; the CTM's scale is what a
                    // renderer actually draws with.
                    line_width = width * ctm.scale();
                }
            }
            "g" | "G" | "rg" | "RG" | "k" | "K" | "sc" | "SC" | "scn" | "SCN" => {
                if let Some(color) = operation_color(operation) {
                    if operation.operator.chars().all(char::is_lowercase) {
                        fill_color = color;
                    } else {
                        stroke_color = color;
                    }
                }
            }
            "cm" => {
                if let Some(matrix) = operation_matrix(operation) {
                    ctm = matrix.then(ctm);
                }
            }
            "gs" => {
                if let Some((new_opacity, new_blend)) = operation
                    .name(0)
                    .and_then(|name| image_graphics_style(document, page, name))
                {
                    if let Some(value) = new_opacity {
                        opacity = value;
                    }
                    if let Some(value) = new_blend {
                        blend_mode = value;
                    }
                }
            }
            "BMC" => {
                image_metadata.push(None);
                group_metadata.push(None);
                decoration_metadata.push(None);
                layer_metadata.push(None);
                text_block_metadata.push(None);
            }
            "BDC" => {
                image_metadata.push(read_titan_image_metadata(operation));
                group_metadata.push(read_titan_group_metadata(operation));
                decoration_metadata.push(read_titan_decoration_metadata(operation));
                layer_metadata.push(read_optional_content(document, page, operation, layers));
                text_block_metadata.push(read_titan_text_block_metadata(operation));
            }
            "EMC" => {
                image_metadata.pop();
                group_metadata.pop();
                decoration_metadata.pop();
                layer_metadata.pop();
                text_block_metadata.pop();
            }
            "W" | "W*" => clip_pending = true,
            "m" | "l" => add_path_point(operation, 0, ctm, &mut path_points),
            "c" => {
                for at in [0, 2, 4] {
                    add_path_point(operation, at, ctm, &mut path_points);
                }
            }
            "v" | "y" => {
                for at in [0, 2] {
                    add_path_point(operation, at, ctm, &mut path_points);
                }
            }
            "re" => add_rectangle(operation, ctm, &mut path_points),
            "S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" => {
                let operator = operation.operator.as_str();
                let strokes = matches!(operator, "S" | "s" | "B" | "B*" | "b" | "b*");
                let fills = matches!(operator, "f" | "F" | "f*" | "B" | "B*" | "b" | "b*");
                let display_path: Vec<PdfCanvasPoint> = path_points
                    .iter()
                    .map(|(x, y)| transform.user_point(*x, *y))
                    .collect();
                let paint = PdfCanvasPathPaint {
                    fill: fills.then_some(fill_color),
                    stroke: strokes.then_some(stroke_color),
                    line_width,
                };
                if let Some(bounds) = transform.user_points_to_bounds(&path_points) {
                    push_element(
                        &mut out,
                        next_id,
                        page,
                        PdfCanvasElementKind::VectorPath,
                        bounds,
                        0.0,
                        z_index,
                        None,
                        None,
                        None,
                        false,
                        Some(operation_index),
                        None,
                        None,
                        None,
                        None,
                    );
                    if let Some(element) = out.last_mut() {
                        element.path_points = display_path;
                        element.path_paint = Some(paint);
                    }
                    z_index = z_index.saturating_add(1);
                }
                if clip_pending {
                    establish_clip(transform, &path_points, &mut clip_path, &mut clip_bounds);
                    clip_pending = false;
                }
                path_points.clear();
            }
            "n" => {
                if clip_pending {
                    establish_clip(transform, &path_points, &mut clip_path, &mut clip_bounds);
                    clip_pending = false;
                }
                path_points.clear();
            }
            "Do" => {
                let name = operation.name(0).map(str::to_string);
                let name_for_form = name.clone();
                let (kind, mut points) = xobject_geometry(document, page, name.as_deref(), ctm);
                let metadata = image_metadata.iter().rev().flatten().next().copied();
                if kind == PdfCanvasElementKind::Image {
                    if let Some((Some(crop), _)) = metadata {
                        points = transformed_image_crop(ctm, crop);
                    }
                }
                let display_points: Vec<PdfCanvasPoint> = points
                    .iter()
                    .map(|(x, y)| transform.user_point(*x, *y))
                    .collect();
                if let Some(bounds) = transform.user_points_to_bounds(&points) {
                    push_element(
                        &mut out,
                        next_id,
                        page,
                        kind,
                        bounds,
                        transform.user_vector_angle(ctm.a, ctm.b),
                        z_index,
                        None,
                        None,
                        None,
                        false,
                        Some(operation_index),
                        None,
                        None,
                        name,
                        None,
                    );
                    if let Some(element) = out.last_mut() {
                        element.source_axis_aligned = axis_aligned_quad(&display_points);
                        element.source_quad = Some(display_points);
                        if kind == PdfCanvasElementKind::Image {
                            element.image_crop = metadata.and_then(|value| value.0);
                            element.image_mask = metadata.and_then(|value| value.1);
                            element.opacity = opacity;
                            element.blend_mode = blend_mode;
                        }
                    }
                    z_index = z_index.saturating_add(1);
                }
                // A form is not a single opaque box: what it draws is on the
                // page and a canvas has to be able to see it.
                if kind == PdfCanvasElementKind::Form {
                    if let Some((form_id, form_dict)) =
                        form_reference(document, &page.resources, name_for_form.as_deref())
                    {
                        form_child_elements(
                            document,
                            page,
                            transform,
                            form_id,
                            &form_dict,
                            ctm,
                            0,
                            next_id,
                            &mut z_index,
                            &mut out,
                        );
                    }
                }
            }
            "BI" => {
                let metadata = image_metadata.iter().rev().flatten().next().copied();
                let points = metadata.and_then(|value| value.0).map_or_else(
                    || transformed_unit_square(ctm),
                    |crop| transformed_image_crop(ctm, crop),
                );
                let display_points: Vec<PdfCanvasPoint> = points
                    .iter()
                    .map(|(x, y)| transform.user_point(*x, *y))
                    .collect();
                if let Some(bounds) = transform.user_points_to_bounds(&points) {
                    push_element(
                        &mut out,
                        next_id,
                        page,
                        PdfCanvasElementKind::Image,
                        bounds,
                        transform.user_vector_angle(ctm.a, ctm.b),
                        z_index,
                        None,
                        None,
                        None,
                        false,
                        Some(operation_index),
                        None,
                        None,
                        None,
                        None,
                    );
                    if let Some(element) = out.last_mut() {
                        element.source_axis_aligned = axis_aligned_quad(&display_points);
                        element.source_quad = Some(display_points);
                        element.image_crop = metadata.and_then(|value| value.0);
                        element.image_mask = metadata.and_then(|value| value.1);
                        element.opacity = opacity;
                        element.blend_mode = blend_mode;
                        // The whole `BI … EI` run, kept so a copy can be drawn
                        // by re-emitting it rather than refused for having no
                        // resource to reference.
                        let (start, end) = operation.span;
                        if let Some(bytes) = content.get(start..end) {
                            element.inline_image = Some(Arc::new(bytes.to_vec()));
                        }
                    }
                    z_index = z_index.saturating_add(1);
                }
            }
            "sh" => {
                push_element(
                    &mut out,
                    next_id,
                    page,
                    PdfCanvasElementKind::Shading,
                    PdfCanvasBounds {
                        left: 0.0,
                        top: 0.0,
                        width: transform.width,
                        height: transform.height,
                    },
                    0.0,
                    z_index,
                    None,
                    None,
                    None,
                    false,
                    Some(operation_index),
                    None,
                    None,
                    operation.name(0).map(str::to_string),
                    None,
                );
                z_index = z_index.saturating_add(1);
            }
            "Tj" | "TJ" | "'" | "\"" => {
                for string_index in 0..operation.string_spans.len().max(1) {
                    let Some(item) = text_by_source.get(&(operation_index, string_index)) else {
                        continue;
                    };
                    let (block, line, word) = text_structure
                        .get(&(operation_index, string_index))
                        .copied()
                        .unwrap_or((0, 0, string_index as u32));
                    let (bounds, angle) = transform.text_bounds(item);
                    push_element(
                        &mut out,
                        next_id,
                        page,
                        PdfCanvasElementKind::Text,
                        bounds,
                        angle,
                        z_index,
                        Some(item.text.clone()),
                        Some(item.font.clone()),
                        Some(item.size * page.user_unit),
                        item.invisible,
                        Some(operation_index),
                        Some(string_index),
                        None,
                        None,
                        Some((block, line, word)),
                    );
                    // The colour the run is filled with, so a rewrite of red
                    // text is red. Black stays unstated, as it always was.
                    // The lean comes with it: a producer with no italic face
                    // slants an upright one, and nothing else records that.
                    if let Some(element) = out.last_mut() {
                        element.color = text_fill(item);
                        element.skew = item.skew;
                        apply_source_run_style(element, item, page.user_unit);
                    }
                    z_index = z_index.saturating_add(1);
                }
            }
            _ => {}
        }
        let current_group = group_metadata.iter().rev().flatten().next().copied();
        let current_decoration = decoration_metadata.iter().rev().flatten().next().copied();
        // The innermost scope names the layer this object belongs to, but any
        // enclosing scope that is off still hides it: visibility is an AND
        // down the whole stack, so `hidden` is an OR over it.
        let current_layer = layer_metadata.iter().rev().flatten().next();
        let layer_hidden = layer_metadata.iter().flatten().any(|scope| scope.hidden);
        let current_text_block = text_block_metadata.iter().rev().flatten().next().cloned();
        for element in &mut out[first_new_element..] {
            if let Some((tag, line, word, frame)) = current_text_block.as_ref() {
                if element.kind == PdfCanvasElementKind::Text {
                    element.block_index = Some(*tag);
                    element.line_index = Some(*line);
                    // The run's place in the order it was typed, which a line
                    // read right to left does not show on the page.
                    if word.is_some() {
                        element.word_index = *word;
                    }
                    text_frames.insert(*tag, frame.clone());
                }
            }
            element.group_id = current_group;
            if let Some(scope) = current_layer {
                element.layer_ids.clone_from(&scope.ids);
                element.layer_name.clone_from(&scope.name);
            }
            element.layer_hidden = layer_hidden;
            // The graphics state belongs to every object the page draws, not
            // only to Titan's own decorations. Reporting a run the file draws
            // at 40% in Multiply as opaque and Normal makes a canvas render it
            // wrong, and makes a rewrite lose the transparency it never saw.
            element.opacity = opacity;
            element.blend_mode = blend_mode;
            if let Some(points) = &clip_path {
                element.clip_points.clone_from(points);
            }
            element.clip_bounds = clip_bounds;
            if let Some(metadata) = current_decoration {
                element.decoration_kind = Some(metadata.kind);
                element.underlay = metadata.underlay;
                element.color = metadata.color;
            }
        }
    }

    // Text drawn from inside a Form XObject: the loop above walks the page's
    // own operations, so it never reaches any of it. It is on the page and has
    // to be selectable and searchable either way. Whether it is *editable*
    // depends on the form, not on the nesting:
    //
    //   * drawn exactly once: its stream serves this one place, so rewriting
    //     it changes nothing else. The item carries the form's object id and
    //     the operation index inside that form's stream, and the writer patches
    //     there. Producers that wrap a whole page in one form are the reason
    //     this matters: locking it made those files entirely uneditable.
    //   * drawn anywhere else as well: its bytes are shared, so an edit would
    //     change every other use. Locked, as before.
    //
    // Either way the `Do` element that invoked it stays in `out` as the
    // selectable object for the form as a whole.
    for item in &extracted.items {
        if item.source.is_some() && item.source_stream.is_none() {
            continue;
        }
        let (bounds, angle) = transform.text_bounds(item);
        let (operation, string) = item.source.unzip();
        push_element(
            &mut out,
            next_id,
            page,
            PdfCanvasElementKind::Text,
            bounds,
            angle,
            z_index,
            Some(item.text.clone()),
            Some(item.font.clone()),
            Some(item.size * page.user_unit),
            item.invisible,
            operation,
            string,
            item.source_stream,
            None,
            None,
        );
        if let Some(element) = out.last_mut() {
            element.locked = item.source.is_none();
            element.skew = item.skew;
            // Without this, every paragraph in a form, which is every
            // paragraph, for producers that wrap the whole page in one: came
            // back black when it was rewritten.
            element.color = text_fill(item);
            // The page's own walk never sees a form's graphics states.
            element.opacity = item.fill_alpha;
            apply_source_run_style(element, item, page.user_unit);
        }
        z_index = z_index.saturating_add(1);
    }

    append_annotations(
        document,
        page,
        &transform,
        page_indices,
        next_id,
        z_index,
        &mut out,
    );
    read_recognised_layer(&mut out);
    (out, text_frames)
}

/// Words a file carries as its scan's searchable layer, read back as the
/// scan's recognised words, so they are edited as they were before the save.
///
/// A save writes recognised words as text nothing paints, marked as the
/// layer; scanner apps and other recognisers write the same shape unmarked:
/// a picture, and over it the words as invisible text. Either way the words
/// are the picture's, and are edited the way recognised words are: covering
/// their pixels and setting the new text over the cover. Each keeps its place
/// in the file, so what a rewrite removes is taken out of the file's text too,
/// and the space written after a word is its separator, outside its box.
fn read_recognised_layer(elements: &mut [PdfCanvasElement]) {
    let pictures: Vec<PdfCanvasBounds> = elements
        .iter()
        .filter(|element| element.kind == PdfCanvasElementKind::Image)
        .map(|element| element.bounds)
        .collect();
    for element in elements.iter_mut() {
        if element.kind != PdfCanvasElementKind::Text
            || element.origin != PdfCanvasElementOrigin::PdfContent
            || element.locked
        {
            continue;
        }
        let marked = element.decoration_kind == Some(PdfDocumentDecorationKind::OcrLayer);
        let over_picture = element.invisible
            && element.decoration_kind.is_none()
            && element.annotation_kind.is_none()
            && pictures.iter().any(|picture| {
                let (x, y) = (
                    element.bounds.left + element.bounds.width / 2.0,
                    element.bounds.top + element.bounds.height / 2.0,
                );
                picture.contains(PdfCanvasPoint { x, y })
            });
        if !marked && !over_picture {
            continue;
        }
        let Some(text) = element.text.clone() else {
            continue;
        };
        let word = text.trim();
        if word.is_empty() {
            continue;
        }
        let total = text.chars().count().max(1);
        let leading = text.chars().take_while(|c| c.is_whitespace()).count();
        let trailing = text.chars().rev().take_while(|c| c.is_whitespace()).count();
        // The separators' share of the run's advance, at a space's width in
        // the standard sans, is taken off the box: a word's box is its ink.
        let size = element.font_size.unwrap_or(element.bounds.height).max(0.1);
        if element.rotation_degrees.abs() < 0.01 && leading + trailing < total {
            let space = (0.278 * size).min(element.bounds.width / total as f64);
            let lead = leading as f64 * space;
            let trail = trailing as f64 * space;
            if element.bounds.width - lead - trail > 0.5 * element.bounds.width {
                element.bounds.left += lead;
                element.bounds.width -= lead + trail;
            }
        }
        element.text_prefix = text.chars().take(leading).collect();
        element.text_suffix = text.chars().skip(total - trailing).collect();
        element.text = Some(word.to_string());
        element.kind = PdfCanvasElementKind::OcrText;
        element.origin = PdfCanvasElementOrigin::Ocr;
        element.decoration_kind = Some(PdfDocumentDecorationKind::OcrLayer);
        element.invisible = true;
    }
}

/// Give a run read from the file everything its text state says about how it
/// is drawn.
///
/// A run filled and stroked in one colour is type drawn heavier than its
/// face, which the canvas already knows as `embolden`; any other outline is an
/// outline, and keeps its own colour and width.
fn apply_source_run_style(element: &mut PdfCanvasElement, item: &TextItem, user_unit: f64) {
    let rgb = |channels: Option<[f64; 3]>| {
        channels.map(|[red, green, blue]| PdfCanvasColor { red, green, blue })
    };
    let render_mode = item.render_mode.clamp(0, 7) as u8;
    let stroke_color = rgb(item.stroke);
    let stroke_width = (item.line_width * user_unit).max(0.0);
    let emboldened = matches!(render_mode, 2 | 6)
        && stroke_color.is_some()
        && stroke_color
            == element.color.or(Some(PdfCanvasColor {
                red: 0.0,
                green: 0.0,
                blue: 0.0,
            }));
    if emboldened {
        element.embolden = stroke_width;
    }
    element.text_style = PdfTextRunStyle {
        font_key: item.font_key.clone(),
        letter_spacing: item.letter_spacing * user_unit,
        word_spacing: item.space_spacing * user_unit,
        horizontal_scale: item.stretch,
        rise: item.rise * user_unit,
        render_mode: if emboldened {
            render_mode - 2
        } else {
            render_mode
        },
        stroke_color: if emboldened { None } else { stroke_color },
        stroke_width: if emboldened { 0.0 } else { stroke_width },
        underline: None,
        strikethrough: None,
        structure: item.structure.clone(),
        anchored: item.anchored,
    };
}

#[allow(clippy::too_many_arguments)]
fn push_element(
    out: &mut Vec<PdfCanvasElement>,
    next_id: &mut u32,
    page: &Page,
    kind: PdfCanvasElementKind,
    bounds: PdfCanvasBounds,
    rotation_degrees: f64,
    z_index: i32,
    text: Option<String>,
    font_name: Option<String>,
    font_size: Option<f64>,
    invisible: bool,
    source_operation: Option<usize>,
    source_string: Option<usize>,
    source_stream: Option<ObjectId>,
    resource_name: Option<String>,
    structure: Option<(u32, u32, u32)>,
) {
    let id = *next_id;
    *next_id = next_id.saturating_add(1);
    let (block_index, line_index, word_index) = structure
        .map(|value| (Some(value.0), Some(value.1), Some(value.2)))
        .unwrap_or((None, None, None));
    out.push(PdfCanvasElement {
        embolden: 0.0,
        text_style: PdfTextRunStyle::default(),
        id,
        page_index: page.index as u32,
        kind,
        origin: PdfCanvasElementOrigin::PdfContent,
        bounds,
        rotation_degrees,
        z_index,
        locked: false,
        group_id: None,
        decoration_kind: None,
        underlay: false,
        // A page draws a run in the order it reads; the canvas holds text in
        // the order it was typed, and for a run in one direction the one
        // turns back into the other.
        text: match kind {
            PdfCanvasElementKind::Text => text.map(|text| super::bidi::visual(&text).into_owned()),
            _ => text,
        },
        text_prefix: String::new(),
        text_suffix: String::new(),
        font_name,
        font_size,
        color: None,
        invisible,
        confidence: None,
        language: None,
        block_index,
        line_index,
        word_index,
        resource_name,
        annotation_kind: None,
        link_target: None,
        link_target_modified: false,
        annotation: None,
        annotation_index: None,
        reply_to: None,
        source_style: None,
        source_annotation: None,
        image: None,
        image_crop: None,
        image_mask: None,
        opacity: 1.0,
        blend_mode: PdfCanvasBlendMode::Normal,
        ink: None,
        inline_image: None,
        source_axis_aligned: true,
        source_quad: None,
        layer_ids: Vec::new(),
        layer_name: None,
        layer_hidden: false,
        path_points: Vec::new(),
        path_paint: None,
        clip_points: Vec::new(),
        clip_bounds: None,
        source_operation: source_operation.and_then(|value| u32::try_from(value).ok()),
        source_string: source_string.and_then(|value| u32::try_from(value).ok()),
        source_stream,
        skew: 0.0,
    });
}

fn append_annotations(
    document: &PdfDocument,
    page: &Page,
    transform: &PageCoordinates,
    page_indices: &HashMap<ObjectId, u32>,
    next_id: &mut u32,
    mut z_index: i32,
    out: &mut Vec<PdfCanvasElement>,
) {
    let Some(annotations) = document
        .resolve_in(&page.dict, "Annots")
        .and_then(Object::as_array)
    else {
        return;
    };
    // Which element each annotation *object* became, so a reply's `/IRT` can
    // name the mark it answers rather than an object number the canvas has no
    // other use for. Built first, because a reply may sit before its parent in
    // the array.
    let mut by_object: HashMap<ObjectId, u32> = HashMap::new();
    let mut assigned = *next_id;
    for annotation in annotations {
        let Some(dict) = document.resolve(annotation).as_dict() else {
            continue;
        };
        if !annotation_is_shown(document, dict) {
            continue;
        }
        if let Some(id) = annotation.as_reference() {
            by_object.insert(id, assigned);
        }
        assigned = assigned.saturating_add(1);
    }

    for (position, annotation) in annotations.iter().enumerate() {
        let Some(dict) = document.resolve(annotation).as_dict() else {
            continue;
        };
        if !annotation_is_shown(document, dict) {
            continue;
        }
        let Some(rect) = dict
            .get("Rect")
            .and_then(|object| rect_from_object(document, object))
        else {
            continue;
        };
        let points = rect_points(rect);
        let Some(bounds) = transform.user_points_to_bounds(&points) else {
            continue;
        };
        let id = *next_id;
        *next_id = next_id.saturating_add(1);
        let style = super::annot::style_of(document, dict);
        let reply_to = dict
            .get("IRT")
            .and_then(Object::as_reference)
            .and_then(|parent| by_object.get(&parent).copied());
        // Read back into Titan's own model now, so restyling later needs
        // neither a second copy of the file nor a second parse of it. A kind
        // whose picture cannot be redrawn simply has no model, and restyling
        // one is refused with that as the reason.
        let adopted = super::annot::adopt_from_page(
            document,
            dict,
            page,
            bounds,
            id,
            reply_to,
            annotation_text(document, dict),
            style,
        );
        out.push(PdfCanvasElement {
            embolden: 0.0,
            text_style: PdfTextRunStyle::default(),
            id,
            page_index: page.index as u32,
            kind: PdfCanvasElementKind::Annotation,
            origin: PdfCanvasElementOrigin::Annotation,
            bounds,
            rotation_degrees: 0.0,
            z_index,
            locked: false,
            group_id: annotation_group_id(document, dict),
            decoration_kind: None,
            underlay: false,
            text: annotation_text(document, dict),
            text_prefix: String::new(),
            text_suffix: String::new(),
            font_name: None,
            font_size: None,
            color: None,
            invisible: false,
            confidence: None,
            language: None,
            block_index: None,
            line_index: None,
            word_index: None,
            resource_name: None,
            annotation_kind: dict
                .get("Subtype")
                .and_then(Object::as_name)
                .map(str::to_string),
            link_target: link_target(document, dict, page_indices),
            link_target_modified: false,
            annotation: None,
            annotation_index: u32::try_from(position).ok(),
            reply_to,
            source_style: Some(style),
            source_annotation: adopted.map(Box::new),
            image: None,
            image_crop: None,
            image_mask: None,
            opacity: 1.0,
            blend_mode: PdfCanvasBlendMode::Normal,
            ink: None,
            inline_image: None,
            source_axis_aligned: true,
            source_quad: None,
            layer_ids: Vec::new(),
            layer_name: None,
            layer_hidden: false,
            path_points: Vec::new(),
            path_paint: None,
            clip_points: Vec::new(),
            clip_bounds: None,
            source_operation: None,
            source_string: None,
            source_stream: None,
            skew: 0.0,
        });
        z_index = z_index.saturating_add(1);
    }
}

/// Whether an annotation is one the canvas offers as an object of its own.
///
/// A `/Popup` is the little window belonging to another mark, not a mark: shown
/// as an object it would put an empty selectable box over every comment. One
/// with no `/Rect` has nowhere to be. Both are skipped, and both have to be
/// skipped *identically* wherever `/Annots` is walked, or the element ids and
/// the array positions stop lining up.
fn annotation_is_shown(document: &PdfDocument, dict: &Dictionary) -> bool {
    dict.get("Subtype").and_then(Object::as_name) != Some("Popup")
        && dict
            .get("Rect")
            .and_then(|object| rect_from_object(document, object))
            .is_some()
}

/// Read the two link forms Titan can faithfully offer for editing.
///
/// An unknown action deliberately produces `None` rather than a guessed
/// target. The annotation remains a selectable `/Link`, and moving or deleting
/// it preserves/removes the original dictionary exactly as before; only the
/// target control is unavailable until the user explicitly replaces it.
fn link_target(
    document: &PdfDocument,
    dict: &Dictionary,
    page_indices: &HashMap<ObjectId, u32>,
) -> Option<PdfCanvasLinkTarget> {
    if dict.get("Subtype").and_then(Object::as_name) != Some("Link") {
        return None;
    }
    if let Some(action) = dict
        .get("A")
        .map(|value| document.resolve(value))
        .and_then(Object::as_dict)
    {
        match action.get("S").and_then(Object::as_name) {
            Some("URI") => {
                let bytes = action
                    .get("URI")
                    .map(|value| document.resolve(value))
                    .and_then(Object::as_bytes)?;
                return super::annot::read_text_string(bytes).map(PdfCanvasLinkTarget::Url);
            }
            Some("GoTo") => {
                return action.get("D").and_then(|destination| {
                    destination_target(document, destination, page_indices)
                });
            }
            _ => return None,
        }
    }
    dict.get("Dest")
        .and_then(|destination| destination_target(document, destination, page_indices))
}

fn destination_target(
    document: &PdfDocument,
    destination: &Object,
    page_indices: &HashMap<ObjectId, u32>,
) -> Option<PdfCanvasLinkTarget> {
    let resolved = document.resolve(destination);
    match resolved {
        Object::Array(items) => items
            .first()
            .and_then(Object::as_reference)
            .and_then(|id| page_indices.get(&id).copied())
            .map(|page_index| PdfCanvasLinkTarget::Page { page_index }),
        Object::Dictionary(dict) => dict
            .get("D")
            .and_then(|value| destination_target(document, value, page_indices)),
        Object::Name(name) => Some(PdfCanvasLinkTarget::Named(name.clone())),
        Object::String(bytes, _) => {
            super::annot::read_text_string(bytes).map(PdfCanvasLinkTarget::Named)
        }
        _ => None,
    }
}

/// The reader's own words on an annotation, whichever key holds them.
///
/// Only `/Contents` is offered back for editing: `/T` is the author's name and
/// `/Subj` a fixed label, and neither is the comment. They are read as a
/// fallback so an annotation carrying one is not shown as empty.
fn annotation_text(document: &PdfDocument, dict: &Dictionary) -> Option<String> {
    for key in ["Contents", "T", "Subj"] {
        let Some(bytes) = dict
            .get(key)
            .and_then(|value| document.resolve(value).as_bytes())
        else {
            continue;
        };
        // A text string is either PDFDocEncoding or UTF-16BE behind a byte
        // order mark. Reading the second as bytes turns every note written in
        // Arabic, Greek or Japanese into mojibake.
        if let Some(value) = super::annot::read_text_string(bytes) {
            if !value.is_empty() {
                return Some(value);
            }
        }
    }
    None
}

fn text_structure(extracted: &PageText) -> HashMap<(usize, usize), (u32, u32, u32)> {
    let mut out = HashMap::new();
    for (line_index, line) in extracted.layout().iter().enumerate() {
        for (word_index, segment) in line.segments.iter().enumerate() {
            if let Some(source) = segment.item.source {
                out.insert(source, (0, line_index as u32, word_index as u32));
            }
        }
    }
    out
}

/// How deep a `/VE` visibility expression may nest before it is treated as
/// damaged. Real expressions are two or three levels; the cap is here so a
/// file cannot drive this into unbounded recursion.
const MAX_VISIBILITY_EXPRESSION_DEPTH: usize = 32;

/// One `/OC` marked-content scope, resolved to the layers that decide whether
/// the page paints what it encloses.
#[derive(Debug, Clone)]
struct CanvasLayerScope {
    ids: Vec<u32>,
    name: Option<String>,
    hidden: bool,
}

/// Reads the optional-content scope a `BDC` opens, when it opens one.
///
/// `None` for a `BDC` carrying any other tag. Titan's own `image_metadata`,
/// `group_metadata` and `decoration_metadata` scopes all pass through here as
/// well, and none of them hides anything.
fn read_optional_content(
    document: &PdfDocument,
    page: &Page,
    operation: &Operation,
    layers: &HashMap<ObjectId, PdfLayer>,
) -> Option<CanvasLayerScope> {
    if operation.name(0) != Some("OC") {
        return None;
    }
    let source = property_source(document, page, operation)?;
    if let Some(layer) = source.as_reference().and_then(|id| layers.get(&id)) {
        return Some(CanvasLayerScope {
            ids: vec![layer.id],
            name: Some(layer.name.clone()),
            hidden: !layer.visible,
        });
    }
    let dictionary = document.resolve(source).as_dict()?;
    // An /OCG named here but missing from /OCProperties/OCGs belongs to no
    // configuration, so nothing can turn it off. Report the name it carries
    // and leave it painted, rather than inventing a visibility for it.
    if dictionary.type_name() == Some("OCG") {
        return Some(CanvasLayerScope {
            ids: Vec::new(),
            name: dictionary
                .get("Name")
                .map(|value| document.resolve(value))
                .and_then(Object::as_bytes)
                .and_then(read_text_string),
            hidden: false,
        });
    }
    let members = membership_layers(document, dictionary, layers);
    Some(CanvasLayerScope {
        ids: members.iter().map(|layer| layer.id).collect(),
        name: match members.as_slice() {
            [single] => Some(single.name.clone()),
            _ => None,
        },
        hidden: membership_hidden(document, dictionary, layers, &members),
    })
}

/// The catalogue layers an `/OCMD` gathers, in the order it lists them and
/// without repeats. `/OCGs` may be a single group or an array of them.
fn membership_layers<'a>(
    document: &PdfDocument,
    dictionary: &Dictionary,
    layers: &'a HashMap<ObjectId, PdfLayer>,
) -> Vec<&'a PdfLayer> {
    let Some(groups) = dictionary.get("OCGs") else {
        return Vec::new();
    };
    let references: Vec<ObjectId> = match document.resolve(groups).as_array() {
        Some(array) => array.iter().filter_map(Object::as_reference).collect(),
        None => groups.as_reference().into_iter().collect(),
    };
    let mut out: Vec<&PdfLayer> = Vec::new();
    for reference in references {
        if let Some(layer) = layers.get(&reference) {
            if !out.iter().any(|seen| seen.id == layer.id) {
                out.push(layer);
            }
        }
    }
    out
}

/// Whether an `/OCMD` hides what its scope encloses.
///
/// `/VE` wins when it is present and well formed, as the specification
/// requires. Otherwise `/P` combines the member groups, defaulting to `AnyOn`
/// both when the key is absent and when it names a policy this does not know,
/// which is what a reader that ignored the key would do.
fn membership_hidden(
    document: &PdfDocument,
    dictionary: &Dictionary,
    layers: &HashMap<ObjectId, PdfLayer>,
    members: &[&PdfLayer],
) -> bool {
    if let Some(expression) = dictionary.get("VE") {
        if let Some(visible) = visibility_expression(document, expression, layers, 0) {
            return !visible;
        }
    }
    // An /OCMD naming no group it can resolve constrains nothing.
    if members.is_empty() {
        return false;
    }
    let visible = match dictionary
        .get("P")
        .map(|value| document.resolve(value))
        .and_then(Object::as_name)
    {
        Some("AllOn") => members.iter().all(|layer| layer.visible),
        Some("AnyOff") => members.iter().any(|layer| !layer.visible),
        Some("AllOff") => members.iter().all(|layer| !layer.visible),
        _ => members.iter().any(|layer| layer.visible),
    };
    !visible
}

/// Evaluates an `/OCMD` visibility expression: a nested array whose first
/// element is `/And`, `/Or` or `/Not`, and whose remaining elements are either
/// optional-content groups or further expressions.
///
/// `None` when the expression is not one of those shapes, names a group that
/// is not in the catalogue, or nests deeper than
/// [`MAX_VISIBILITY_EXPRESSION_DEPTH`]. The caller then falls back to `/P`,
/// exactly as a reader without expression support would.
fn visibility_expression(
    document: &PdfDocument,
    object: &Object,
    layers: &HashMap<ObjectId, PdfLayer>,
    depth: usize,
) -> Option<bool> {
    if depth >= MAX_VISIBILITY_EXPRESSION_DEPTH {
        return None;
    }
    if let Some(layer) = object.as_reference().and_then(|id| layers.get(&id)) {
        return Some(layer.visible);
    }
    let array = document.resolve(object).as_array()?;
    let operator = array
        .first()
        .map(|value| document.resolve(value))
        .and_then(Object::as_name)?;
    let operands = array.get(1..).unwrap_or_default();
    match operator {
        "Not" => visibility_expression(document, operands.first()?, layers, depth + 1)
            .map(|value| !value),
        "And" => {
            let mut result = true;
            for operand in operands {
                result &= visibility_expression(document, operand, layers, depth + 1)?;
            }
            Some(result)
        }
        "Or" => {
            let mut result = false;
            for operand in operands {
                result |= visibility_expression(document, operand, layers, depth + 1)?;
            }
            Some(result)
        }
        _ => None,
    }
}

fn read_titan_image_metadata(
    operation: &Operation,
) -> Option<(Option<PdfCanvasImageCrop>, Option<PdfCanvasImageMask>)> {
    if operation.name(0) != Some("TitanImage") {
        return None;
    }
    let dictionary = operation.operands.get(1).and_then(Object::as_dict)?;
    let crop = dictionary
        .get("TitanCrop")
        .and_then(Object::as_array)
        .filter(|values| values.len() == 4)
        .and_then(|values| {
            let numbers: Option<Vec<f64>> = values.iter().map(Object::as_f64).collect();
            let numbers = numbers?;
            let crop = PdfCanvasImageCrop {
                left: numbers[0],
                top: numbers[1],
                width: numbers[2],
                height: numbers[3],
            };
            validate_image_crop(crop).ok().map(|()| crop)
        });
    let mask = dictionary
        .get("TitanMask")
        .and_then(Object::as_name)
        .and_then(|name| match name {
            "Rectangle" => Some(PdfCanvasImageMask::Rectangle),
            "RoundedRectangle" => Some(PdfCanvasImageMask::RoundedRectangle),
            "Ellipse" => Some(PdfCanvasImageMask::Ellipse),
            _ => None,
        });
    (crop.is_some() || mask.is_some()).then_some((crop, mask))
}

/// What a block rewrite recorded around the text it set: the block tag, the
/// line, the run's place in the order it was typed (absent in files written
/// before it was recorded), and the frame.
type TextBlockMetadata = (u32, u32, Option<u32>, super::blocks::PdfTextFrame);

/// The block tag, line, typed order and frame of text a block rewrite set.
fn read_titan_text_block_metadata(operation: &Operation) -> Option<TextBlockMetadata> {
    if operation.name(0) != Some("TitanTextBlock") {
        return None;
    }
    let dictionary = operation.operands.get(1).and_then(Object::as_dict)?;
    let whole = |value: &Object| value.as_i64().and_then(|value| u32::try_from(value).ok());
    let tag = dictionary
        .get("TitanBlock")
        .and_then(whole)
        .filter(|tag| *tag != 0)?;
    let line = dictionary.get("TitanLine").and_then(whole).unwrap_or(0);
    let word = dictionary.get("TitanWord").and_then(whole);
    let numbers: Vec<f64> = dictionary
        .get("TitanFrame")
        .and_then(Object::as_array)?
        .iter()
        .map(Object::as_f64)
        .collect::<Option<_>>()?;
    let [left, baseline, width, line_height, first_line_indent] = numbers.as_slice() else {
        return None;
    };
    if !numbers.iter().all(|value| value.is_finite()) || *width <= 0.0 || *line_height <= 0.0 {
        return None;
    }
    let alignment = dictionary
        .get("TitanAlign")
        .and_then(Object::as_name)
        .and_then(super::blocks::PdfTextAlignment::from_pdf_name)
        .unwrap_or(super::blocks::PdfTextAlignment::Left);
    let hard_breaks = dictionary
        .get("TitanBreaks")
        .and_then(Object::as_array)
        .map(|values| values.iter().filter_map(whole).collect())
        .unwrap_or_default();
    // A block set at an angle: its frame is in its own level frame.
    let turn = dictionary
        .get("TitanTurn")
        .and_then(Object::as_f64)
        .filter(|turn| turn.is_finite())
        .map_or(0.0, |turn| turn.rem_euclid(360.0));
    Some((
        tag,
        line,
        word,
        super::blocks::PdfTextFrame {
            left: *left,
            baseline: *baseline,
            width: *width,
            line_height: *line_height,
            alignment,
            first_line_indent: *first_line_indent,
            hard_breaks,
            turn,
        },
    ))
}

fn read_titan_group_metadata(operation: &Operation) -> Option<u32> {
    if operation.name(0) != Some("TitanGroup") {
        return None;
    }
    operation
        .operands
        .get(1)
        .and_then(Object::as_dict)
        .and_then(|dictionary| dictionary.get("TitanGroupId"))
        .and_then(Object::as_i64)
        .and_then(|value| u32::try_from(value).ok())
        .filter(|value| *value != 0)
}

#[derive(Debug, Clone, Copy)]
struct DecorationMetadata {
    kind: PdfDocumentDecorationKind,
    underlay: bool,
    color: Option<PdfCanvasColor>,
}

fn read_titan_decoration_metadata(operation: &Operation) -> Option<DecorationMetadata> {
    if operation.name(0) != Some("TitanDecoration") {
        return None;
    }
    let dictionary = operation.operands.get(1).and_then(Object::as_dict)?;
    let kind = match dictionary.get("TitanKind").and_then(Object::as_name)? {
        "Watermark" => PdfDocumentDecorationKind::Watermark,
        "Header" => PdfDocumentDecorationKind::Header,
        "Footer" => PdfDocumentDecorationKind::Footer,
        "PageNumber" => PdfDocumentDecorationKind::PageNumber,
        "BatesNumber" => PdfDocumentDecorationKind::BatesNumber,
        "Background" => PdfDocumentDecorationKind::Background,
        "OcrLayer" => PdfDocumentDecorationKind::OcrLayer,
        _ => return None,
    };
    let underlay = matches!(dictionary.get("TitanUnderlay"), Some(Object::Boolean(true)));
    let color = dictionary
        .get("TitanColor")
        .and_then(Object::as_array)
        .filter(|values| values.len() == 3)
        .and_then(|values| {
            let color = PdfCanvasColor {
                red: values[0].as_f64()?,
                green: values[1].as_f64()?,
                blue: values[2].as_f64()?,
            };
            validate_color(color).ok().map(|()| color)
        });
    Some(DecorationMetadata {
        kind,
        underlay,
        color,
    })
}

fn annotation_group_id(document: &PdfDocument, dictionary: &Dictionary) -> Option<u32> {
    dictionary
        .get("TitanGroupId")
        .map(|value| document.resolve(value))
        .and_then(Object::as_i64)
        .and_then(|value| u32::try_from(value).ok())
        .filter(|value| *value != 0)
}

fn transformed_image_crop(matrix: Matrix, crop: PdfCanvasImageCrop) -> Vec<(f64, f64)> {
    let left = crop.left;
    let right = crop.left + crop.width;
    let bottom = 1.0 - crop.top - crop.height;
    let top = 1.0 - crop.top;
    [(left, bottom), (right, bottom), (right, top), (left, top)]
        .into_iter()
        .map(|(x, y)| matrix.apply(x, y))
        .collect()
}

fn image_graphics_style(
    document: &PdfDocument,
    page: &Page,
    name: &str,
) -> Option<(Option<f64>, Option<PdfCanvasBlendMode>)> {
    let dictionary = document
        .resolve_in(&page.resources, "ExtGState")
        .and_then(Object::as_dict)?
        .get(name)
        .map(|value| document.resolve(value))
        .and_then(Object::as_dict)?;
    let opacity = dictionary
        .get("ca")
        .map(|value| document.resolve(value))
        .and_then(Object::as_f64)
        .filter(|value| value.is_finite() && (0.0..=1.0).contains(value));
    let blend = dictionary.get("BM").and_then(|value| {
        let value = document.resolve(value);
        let name = value.as_name().or_else(|| {
            value
                .as_array()
                .and_then(|values| values.first())
                .map(|value| document.resolve(value))
                .and_then(Object::as_name)
        })?;
        PdfCanvasBlendMode::from_pdf_name(name)
    });
    Some((opacity, blend))
}

pub(crate) fn operation_matrix(operation: &Operation) -> Option<Matrix> {
    let values: Vec<f64> = (0..6).filter_map(|index| operation.number(index)).collect();
    (values.len() == 6).then(|| Matrix {
        a: values[0],
        b: values[1],
        c: values[2],
        d: values[3],
        e: values[4],
        f: values[5],
    })
}

/// The colour a colour-setting operator selects, as RGB.
///
/// The operand *count* names the space, which is what makes `sc`/`scn` usable
/// without resolving `/ColorSpace`: one number is grey, three are RGB, four are
/// CMYK. Anything else is a separation, an indexed palette or a pattern, whose
/// value cannot be known without the resource: those return `None` and leave
/// the previous colour in force rather than guessing at black.
/// The colour a text run is filled with, as the text walk read it in the
/// stream that drew the run. Black stays unstated, as it always has, and so
/// does a colour the walk could not read as one.
fn text_fill(item: &super::text::TextItem) -> Option<PdfCanvasColor> {
    let [red, green, blue] = item.fill?;
    (red != 0.0 || green != 0.0 || blue != 0.0).then_some(PdfCanvasColor { red, green, blue })
}

fn operation_color(operation: &Operation) -> Option<PdfCanvasColor> {
    let mut operands = Vec::new();
    while let Some(value) = operation.number(operands.len()) {
        operands.push(value);
        if operands.len() > 4 {
            return None;
        }
    }
    let clamp = |value: f64| value.clamp(0.0, 1.0);
    match operands[..] {
        [gray] => Some(PdfCanvasColor {
            red: clamp(gray),
            green: clamp(gray),
            blue: clamp(gray),
        }),
        [red, green, blue] => Some(PdfCanvasColor {
            red: clamp(red),
            green: clamp(green),
            blue: clamp(blue),
        }),
        [cyan, magenta, yellow, black] => Some(PdfCanvasColor {
            red: clamp((1.0 - cyan) * (1.0 - black)),
            green: clamp((1.0 - magenta) * (1.0 - black)),
            blue: clamp((1.0 - yellow) * (1.0 - black)),
        }),
        _ => None,
    }
}

/// The vector paths and images a Form XObject draws.
///
/// Text inside a form already reaches the payload: the text pass walks into
/// forms and emits those runs with their `source_stream` set. Nothing else did,
/// so a form's shapes and pictures were invisible to a canvas: the form was a
/// single opaque box.
///
/// Elements are pushed with the form's object id as their `source_stream`,
/// which is the same marker the text pass uses and what tells an editor which
/// stream to patch.
#[allow(clippy::too_many_arguments)]
fn form_child_elements(
    document: &PdfDocument,
    page: &Page,
    transform: PageCoordinates,
    form_id: ObjectId,
    form_dict: &Dictionary,
    base_ctm: Matrix,
    depth: usize,
    next_id: &mut u32,
    z_index: &mut i32,
    out: &mut Vec<PdfCanvasElement>,
) {
    // Forms can invoke forms. A cycle would otherwise recurse until the stack
    // gives out, and depth beyond a handful is a generated file, not a document.
    const MAX_FORM_DEPTH: usize = 8;
    if depth >= MAX_FORM_DEPTH {
        return;
    }
    let Some(stream) = document
        .resolve(&Object::Reference(form_id))
        .as_stream()
        .cloned()
    else {
        return;
    };
    let Ok(decoded) = super::filter::decode_stream(&stream) else {
        return;
    };
    if decoded.is_image() {
        return;
    }
    let resources = form_dict
        .get("Resources")
        .map(|value| document.resolve(value))
        .and_then(|value| value.as_dict().cloned())
        .unwrap_or_else(|| page.resources.clone());
    let form_matrix = form_dict
        .get("Matrix")
        .and_then(|value| matrix_from_object(document, value))
        .unwrap_or(Matrix::IDENTITY);

    let mut ctm = form_matrix.then(base_ctm);
    let mut stack: Vec<(Matrix, PdfCanvasColor, PdfCanvasColor, f64)> = Vec::new();
    let black = PdfCanvasColor {
        red: 0.0,
        green: 0.0,
        blue: 0.0,
    };
    let mut fill_color = black;
    let mut stroke_color = black;
    let mut line_width = 1.0f64;
    let mut path_points: Vec<(f64, f64)> = Vec::new();

    for (operation_index, operation) in parse_content(&decoded.data).iter().enumerate() {
        match operation.operator.as_str() {
            "q" => stack.push((ctm, fill_color, stroke_color, line_width)),
            "Q" => {
                let restored = stack.pop().unwrap_or((Matrix::IDENTITY, black, black, 1.0));
                ctm = restored.0;
                fill_color = restored.1;
                stroke_color = restored.2;
                line_width = restored.3;
            }
            "cm" => {
                if let Some(matrix) = operation_matrix(operation) {
                    ctm = matrix.then(ctm);
                }
            }
            "w" => {
                if let Some(width) = operation.number(0) {
                    line_width = width * ctm.scale();
                }
            }
            "g" | "G" | "rg" | "RG" | "k" | "K" | "sc" | "SC" | "scn" | "SCN" => {
                if let Some(color) = operation_color(operation) {
                    if operation.operator.chars().all(char::is_lowercase) {
                        fill_color = color;
                    } else {
                        stroke_color = color;
                    }
                }
            }
            "m" | "l" => add_path_point(operation, 0, ctm, &mut path_points),
            "c" => {
                for at in [0, 2, 4] {
                    add_path_point(operation, at, ctm, &mut path_points);
                }
            }
            "v" | "y" => {
                for at in [0, 2] {
                    add_path_point(operation, at, ctm, &mut path_points);
                }
            }
            "re" => add_rectangle(operation, ctm, &mut path_points),
            "S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" => {
                let operator = operation.operator.as_str();
                let strokes = matches!(operator, "S" | "s" | "B" | "B*" | "b" | "b*");
                let fills = matches!(operator, "f" | "F" | "f*" | "B" | "B*" | "b" | "b*");
                let display_path: Vec<PdfCanvasPoint> = path_points
                    .iter()
                    .map(|(x, y)| transform.user_point(*x, *y))
                    .collect();
                if let Some(bounds) = transform.user_points_to_bounds(&path_points) {
                    push_element(
                        out,
                        next_id,
                        page,
                        PdfCanvasElementKind::VectorPath,
                        bounds,
                        0.0,
                        *z_index,
                        None,
                        None,
                        None,
                        false,
                        Some(operation_index),
                        None,
                        Some(form_id),
                        None,
                        None,
                    );
                    if let Some(element) = out.last_mut() {
                        element.path_points = display_path;
                        element.path_paint = Some(PdfCanvasPathPaint {
                            fill: fills.then_some(fill_color),
                            stroke: strokes.then_some(stroke_color),
                            line_width,
                        });
                        // Visible, not movable. A form's placement comes from
                        // its matrix and the operation that invokes it, so an
                        // object inside one cannot be moved on its own: the
                        // writer refuses it, and offering the edit anyway is
                        // how a canvas promises something the save breaks.
                        element.locked = true;
                    }
                    *z_index = z_index.saturating_add(1);
                }
                path_points.clear();
            }
            "n" => path_points.clear(),
            "Do" => {
                let name = operation.name(0).map(str::to_string);
                let (kind, points) =
                    xobject_geometry_in(document, &resources, name.as_deref(), ctm);
                if let Some(bounds) = transform.user_points_to_bounds(&points) {
                    push_element(
                        out,
                        next_id,
                        page,
                        kind,
                        bounds,
                        transform.user_vector_angle(ctm.a, ctm.b),
                        *z_index,
                        None,
                        None,
                        None,
                        false,
                        Some(operation_index),
                        None,
                        Some(form_id),
                        name.clone(),
                        None,
                    );
                    if let Some(element) = out.last_mut() {
                        let display: Vec<PdfCanvasPoint> = points
                            .iter()
                            .map(|(x, y)| transform.user_point(*x, *y))
                            .collect();
                        element.source_axis_aligned = axis_aligned_quad(&display);
                        element.source_quad = Some(display);
                        element.locked = true;
                    }
                    *z_index = z_index.saturating_add(1);
                }
                if kind == PdfCanvasElementKind::Form {
                    if let Some((nested_id, nested_dict)) =
                        form_reference(document, &resources, name.as_deref())
                    {
                        form_child_elements(
                            document,
                            page,
                            transform,
                            nested_id,
                            &nested_dict,
                            ctm,
                            depth + 1,
                            next_id,
                            z_index,
                            out,
                        );
                    }
                }
            }
            _ => {}
        }
    }
}

/// Resolve a named XObject to a Form's object id and dictionary.
fn form_reference(
    document: &PdfDocument,
    resources: &Dictionary,
    name: Option<&str>,
) -> Option<(ObjectId, Dictionary)> {
    let name = name?;
    let reference = document
        .resolve_in(resources, "XObject")
        .and_then(Object::as_dict)
        .and_then(|xobjects| xobjects.get(name))?;
    let Object::Reference(id) = reference else {
        return None;
    };
    let dict = document.resolve(reference).as_stream()?.dict.clone();
    if dict.get("Subtype").and_then(Object::as_name) != Some("Form") {
        return None;
    }
    Some((*id, dict))
}

/// The paper a block of recognised words is printed on, and the ink it is
/// printed in.
#[derive(Debug, Clone, PartialEq)]
pub struct ScanColors {
    pub paper: PdfCanvasColor,
    pub ink: PdfCanvasColor,
    /// The words' box grown outwards while ink still touches it, in page
    /// points. A recognition box often falls a little short of a word's first
    /// or last letter; a cover cut to the box leaves that sliver showing.
    pub ink_bounds: Option<PdfCanvasBounds>,
    /// How thick the words' strokes are, in page points: the middle length of
    /// the runs of ink across them. Read against the type size, it says
    /// whether the words were printed bold.
    pub stroke: Option<f64>,
    /// Which of the scan's pixels over and just around the words are ink:
    /// where their letters part, and where a word's last letter really ends.
    pub mask: Option<InkMask>,
}

impl ScanColors {
    /// What a scan whose pixels cannot be read is taken to be.
    pub const PLAIN: ScanColors = ScanColors {
        paper: PdfCanvasColor {
            red: 1.0,
            green: 1.0,
            blue: 1.0,
        },
        ink: PdfCanvasColor {
            red: 0.0,
            green: 0.0,
            blue: 0.0,
        },
        ink_bounds: None,
        stroke: None,
        mask: None,
    };
}

/// Read the paper and ink of the words at `block` from an RGB image drawn at
/// `image`, both in page points.
///
/// Paper is the colour most of a ring just outside the words is: a scan's grey
/// or cream, not an assumed white, so a cover over retyped words does not show
/// as a white patch. Ink is the average of the pixels inside the words that
/// stand furthest from the paper, whichever way: dark type on light paper,
/// or light type on a dark band.
pub fn sample_scan_colors(
    rgb: &[u8],
    width: u32,
    height: u32,
    image: PdfCanvasBounds,
    block: PdfCanvasBounds,
) -> ScanColors {
    let (columns, rows) = (width as usize, height as usize);
    if columns == 0
        || rows == 0
        || image.width <= 0.0
        || image.height <= 0.0
        || rgb.len() < columns * rows * 3
    {
        return ScanColors::PLAIN;
    }
    let at = |x: f64, y: f64| -> Option<[u8; 3]> {
        let column = ((x - image.left) / image.width * width as f64).floor();
        let row = ((y - image.top) / image.height * height as f64).floor();
        if column < 0.0 || row < 0.0 || column >= width as f64 || row >= height as f64 {
            return None;
        }
        let index = (row as usize * columns + column as usize) * 3;
        Some([rgb[index], rgb[index + 1], rgb[index + 2]])
    };
    let luma = |pixel: [f64; 3]| 0.299 * pixel[0] + 0.587 * pixel[1] + 0.114 * pixel[2];
    let color = |pixel: [f64; 3]| PdfCanvasColor {
        red: (pixel[0] / 255.0).clamp(0.0, 1.0),
        green: (pixel[1] / 255.0).clamp(0.0, 1.0),
        blue: (pixel[2] / 255.0).clamp(0.0, 1.0),
    };

    // Paper: the commonest colour on a ring a little outside the words.
    let pad = (block.height * 0.3).max(1.0);
    let ring = PdfCanvasBounds {
        left: block.left - pad,
        top: block.top - pad,
        width: block.width + 2.0 * pad,
        height: block.height + 2.0 * pad,
    };
    let mut buckets: HashMap<(u8, u8, u8), (u32, [u64; 3])> = HashMap::new();
    const STEPS: u32 = 64;
    for step in 0..=STEPS {
        let t = f64::from(step) / f64::from(STEPS);
        let x = ring.left + ring.width * t;
        let y = ring.top + ring.height * t;
        for (sx, sy) in [
            (x, ring.top),
            (x, ring.bottom()),
            (ring.left, y),
            (ring.right(), y),
        ] {
            if let Some(pixel) = at(sx, sy) {
                let entry = buckets
                    .entry((pixel[0] >> 4, pixel[1] >> 4, pixel[2] >> 4))
                    .or_insert((0, [0; 3]));
                entry.0 += 1;
                for (sum, value) in entry.1.iter_mut().zip(pixel) {
                    *sum += u64::from(value);
                }
            }
        }
    }
    let Some((count, sums)) = buckets.values().copied().max_by_key(|(count, _)| *count) else {
        return ScanColors::PLAIN;
    };
    let paper = [0, 1, 2].map(|channel| sums[channel] as f64 / f64::from(count));
    let paper_luma = luma(paper);

    // Ink: the pixels inside the words that stand clearly apart from the
    // paper, on whichever side there are more of, and of those the most
    // extreme third: the cores of the strokes, not their anti-aliased edges.
    let across = (block.width / image.width * width as f64).max(1.0);
    let down = (block.height / image.height * height as f64).max(1.0);
    let step_x = block.width / across.min(240.0);
    let step_y = block.height / down.min(120.0);
    let mut darker: Vec<(f64, [f64; 3])> = Vec::new();
    let mut lighter: Vec<(f64, [f64; 3])> = Vec::new();
    let mut y = block.top;
    while y <= block.bottom() {
        let mut x = block.left;
        while x <= block.right() {
            if let Some(pixel) = at(x, y) {
                let pixel = pixel.map(f64::from);
                let difference = luma(pixel) - paper_luma;
                if difference < -60.0 {
                    darker.push((luma(pixel), pixel));
                } else if difference > 60.0 {
                    lighter.push((luma(pixel), pixel));
                }
            }
            x += step_x;
        }
        y += step_y;
    }
    let ink = if darker.len() >= lighter.len() {
        darker.sort_by(|a, b| a.0.total_cmp(&b.0));
        darker
    } else {
        lighter.sort_by(|a, b| b.0.total_cmp(&a.0));
        lighter
    };
    if ink.is_empty() {
        return ScanColors {
            paper: color(paper),
            ink: ScanColors::PLAIN.ink,
            ink_bounds: None,
            stroke: None,
            mask: None,
        };
    }
    let core = &ink[..ink.len().div_ceil(3)];
    let average = [0, 1, 2].map(|channel| {
        core.iter().map(|(_, pixel)| pixel[channel]).sum::<f64>() / core.len() as f64
    });

    let pixel_width = image.width / width as f64;
    let pixel_height = image.height / height as f64;
    let inked = |x: f64, y: f64| {
        at(x, y).is_some_and(|pixel| (luma(pixel.map(f64::from)) - paper_luma).abs() > 60.0)
    };
    let column_inked = |x: f64, top: f64, bottom: f64| {
        let mut y = top;
        while y <= bottom {
            if inked(x, y) {
                return true;
            }
            y += pixel_height;
        }
        false
    };
    let row_inked = |y: f64, left: f64, right: f64| {
        let mut x = left;
        while x <= right {
            if inked(x, y) {
                return true;
            }
            x += pixel_width;
        }
        false
    };

    // The box grown while ink touches its edge, a column or row of pixels at a
    // time, and never further than half an em across or a third of one up and
    // down. Across, it stops at the first clean column: the letter the box cut
    // through ends there, and whatever follows: a colon, the seconds of a time
    // recognition did not read: is not the box's. Up and down it stops at two
    // clean rows, so the dot of an i stays with its stem.
    let grow = |start: f64, step: f64, reach: f64, stop: usize, inked_at: &dyn Fn(f64) -> bool| {
        let mut edge = start;
        let mut clean = 0;
        let mut at = start + step;
        while (at - start).abs() <= reach {
            if inked_at(at) {
                edge = at;
                clean = 0;
            } else {
                clean += 1;
                if clean >= stop {
                    break;
                }
            }
            at += step;
        }
        edge
    };
    let (top, bottom) = (block.top, block.bottom());
    let left = grow(block.left, -pixel_width, block.height * 0.5, 1, &|x| {
        column_inked(x, top, bottom)
    });
    let right = grow(block.right(), pixel_width, block.height * 0.5, 1, &|x| {
        column_inked(x, top, bottom)
    });
    let top = grow(block.top, -pixel_height, block.height * 0.35, 2, &|y| {
        row_inked(y, left, right)
    });
    let bottom = grow(block.bottom(), pixel_height, block.height * 0.35, 2, &|y| {
        row_inked(y, left, right)
    });
    let ink_bounds = PdfCanvasBounds {
        left,
        top,
        width: (right - left).max(0.01),
        height: (bottom - top).max(0.01),
    };

    // Stroke thickness: the middle length of the runs of ink met crossing the
    // words row by row. Strokes are most of what a row crosses; the bars of an
    // "E" or a "T" are few, and the middle of the lengths ignores them.
    let mut runs: Vec<f64> = Vec::new();
    let mut y = block.top + pixel_height / 2.0;
    while y <= block.bottom() {
        let mut x = block.left;
        let mut run = 0usize;
        while x <= block.right() + pixel_width {
            if x <= block.right() && inked(x, y) {
                run += 1;
            } else if run > 0 {
                runs.push(run as f64 * pixel_width);
                run = 0;
            }
            x += pixel_width;
        }
        y += pixel_height;
    }
    runs.sort_by(|a, b| a.total_cmp(b));
    // Too few pixels across the words to tell a stroke from a smudge.
    let stroke =
        (runs.len() >= 8 && block.height / pixel_height >= 10.0).then(|| runs[runs.len() / 2]);

    // The ink pixel by pixel over the grown box and as far around it as the
    // box could grow, which is further than a cover's margin reaches, so the
    // margin can be kept off ink too, unless that is more pixels than a block
    // of words could ever cover.
    let column_at = |x: f64| ((x - image.left) / pixel_width).floor();
    let row_at = |y: f64| ((y - image.top) / pixel_height).floor();
    let last_column_index = (columns - 1) as f64;
    let last_row_index = (rows - 1) as f64;
    let (across, down) = (block.height * 0.5, block.height * 0.35);
    let first_column =
        (column_at(ink_bounds.left - across) - 1.0).clamp(0.0, last_column_index) as usize;
    let last_column =
        (column_at(ink_bounds.right() + across) + 1.0).clamp(0.0, last_column_index) as usize;
    let first_row = (row_at(ink_bounds.top - down) - 1.0).clamp(0.0, last_row_index) as usize;
    let last_row = (row_at(ink_bounds.bottom() + down) + 1.0).clamp(0.0, last_row_index) as usize;
    let (mask_columns, mask_rows) = (last_column + 1 - first_column, last_row + 1 - first_row);
    let mask = (mask_columns * mask_rows <= 4_000_000).then(|| {
        let mut inked = Vec::with_capacity(mask_columns * mask_rows);
        for row in first_row..=last_row {
            for column in first_column..=last_column {
                let index = (row * columns + column) * 3;
                let pixel = [rgb[index], rgb[index + 1], rgb[index + 2]].map(f64::from);
                inked.push((luma(pixel) - paper_luma).abs() > 60.0);
            }
        }
        InkMask {
            left: image.left + first_column as f64 * pixel_width,
            top: image.top + first_row as f64 * pixel_height,
            pixel_width,
            pixel_height,
            columns: mask_columns,
            rows: mask_rows,
            inked,
        }
    });

    ScanColors {
        paper: color(paper),
        ink: color(average),
        ink_bounds: Some(ink_bounds),
        stroke,
        mask,
    }
}

/// Which of a scan's pixels, over and just around a block of words, are ink.
#[derive(Debug, Clone, PartialEq)]
pub struct InkMask {
    /// The top left corner of the first pixel, in page points.
    pub left: f64,
    pub top: f64,
    /// One pixel's size, in page points.
    pub pixel_width: f64,
    pub pixel_height: f64,
    pub columns: usize,
    pub rows: usize,
    /// Row by row, whether each pixel stands clearly apart from the paper.
    pub inked: Vec<bool>,
}

impl InkMask {
    /// The first and last columns, then rows, of pixels `area` reaches.
    fn span(&self, area: PdfCanvasBounds) -> Option<(usize, usize, usize, usize)> {
        if self.columns == 0 || self.rows == 0 || self.inked.len() < self.columns * self.rows {
            return None;
        }
        let first_column = ((area.left - self.left) / self.pixel_width).floor();
        let last_column = ((area.right() - self.left) / self.pixel_width).floor();
        let first_row = ((area.top - self.top) / self.pixel_height).floor();
        let last_row = ((area.bottom() - self.top) / self.pixel_height).floor();
        if !(first_column.is_finite() && last_column.is_finite())
            || last_column < 0.0
            || last_row < 0.0
            || first_column >= self.columns as f64
            || first_row >= self.rows as f64
        {
            return None;
        }
        Some((
            first_column.max(0.0) as usize,
            (last_column as usize).min(self.columns - 1),
            first_row.max(0.0) as usize,
            (last_row as usize).min(self.rows - 1),
        ))
    }

    fn column_inked(&self, column: usize, first_row: usize, last_row: usize) -> bool {
        (first_row..=last_row).any(|row| self.inked[row * self.columns + column])
    }

    /// Where the ink across `area`'s rows starts and ends: its first and last
    /// inked columns, followed outwards while the ink runs on past its edges:
    /// a letter the recognition box cut through, for up to half its height.
    pub fn ink_across(&self, area: PdfCanvasBounds) -> Option<(f64, f64)> {
        let (first, last, top, bottom) = self.span(area)?;
        let reach = (area.height * 0.5 / self.pixel_width).ceil() as usize;
        let mut start = (first..=last).find(|column| self.column_inked(*column, top, bottom))?;
        let mut end = (first..=last)
            .rev()
            .find(|column| self.column_inked(*column, top, bottom))?;
        while start > 0
            && first.saturating_sub(start) < reach
            && self.column_inked(start - 1, top, bottom)
        {
            start -= 1;
        }
        while end + 1 < self.columns
            && end.saturating_sub(last) < reach
            && self.column_inked(end + 1, top, bottom)
        {
            end += 1;
        }
        Some((
            self.left + start as f64 * self.pixel_width,
            self.left + (end + 1) as f64 * self.pixel_width,
        ))
    }

    /// Where paper running from `from` towards `to`, across the rows from `top`
    /// to `bottom`, first meets ink: the near edge of the first inked column,
    /// or `to`, when there is none on the way or no pixels are known there.
    pub fn clear_across(&self, top: f64, bottom: f64, from: f64, to: f64) -> f64 {
        let area = PdfCanvasBounds {
            left: from.min(to),
            top,
            width: (to - from).abs(),
            height: (bottom - top).max(0.0),
        };
        let Some((first, last, first_row, last_row)) = self.span(area) else {
            return to;
        };
        let columns: Vec<usize> = if to >= from {
            (first..=last).collect()
        } else {
            (first..=last).rev().collect()
        };
        for column in columns {
            let (near, far) = (
                self.left + column as f64 * self.pixel_width,
                self.left + (column + 1) as f64 * self.pixel_width,
            );
            // The column `from` stands in is the ink's own, not the next.
            if (to >= from && far <= from) || (to < from && near >= from) {
                continue;
            }
            if self.column_inked(column, first_row, last_row) {
                return if to >= from {
                    near.max(from)
                } else {
                    far.min(from)
                };
            }
        }
        to
    }

    /// [`Self::clear_across`] up or down: where paper running from `from`
    /// towards `to`, across the columns from `left` to `right`, first meets ink.
    pub fn clear_down(&self, left: f64, right: f64, from: f64, to: f64) -> f64 {
        let area = PdfCanvasBounds {
            left,
            top: from.min(to),
            width: (right - left).max(0.0),
            height: (to - from).abs(),
        };
        let Some((first_column, last_column, first, last)) = self.span(area) else {
            return to;
        };
        let rows: Vec<usize> = if to >= from {
            (first..=last).collect()
        } else {
            (first..=last).rev().collect()
        };
        for row in rows {
            let (near, far) = (
                self.top + row as f64 * self.pixel_height,
                self.top + (row + 1) as f64 * self.pixel_height,
            );
            if (to >= from && far <= from) || (to < from && near >= from) {
                continue;
            }
            if (first_column..=last_column).any(|column| self.inked[row * self.columns + column]) {
                return if to >= from {
                    near.max(from)
                } else {
                    far.min(from)
                };
            }
        }
        to
    }

    /// The pixels the ink of the word at `area` covers, as indices into the
    /// mask: first and last column, then first and last row: across as
    /// [`Self::ink_across`] reads it, and up and down as far as ink reaches in
    /// those columns within a seventh of the area's height past it.
    pub fn ink_box(&self, area: PdfCanvasBounds) -> Option<(usize, usize, usize, usize)> {
        let (left, right) = self.ink_across(area)?;
        let reach = area.height / 7.0;
        let (first, last, top, bottom) = self.span(PdfCanvasBounds {
            left: left + self.pixel_width * 0.5,
            top: area.top - reach,
            width: (right - left - self.pixel_width).max(0.0),
            height: area.height + 2.0 * reach,
        })?;
        let inked_row =
            |row: usize| (first..=last).any(|column| self.inked[row * self.columns + column]);
        let upper = (top..=bottom).find(|row| inked_row(*row))?;
        let lower = (top..=bottom).rev().find(|row| inked_row(*row))?;
        Some((first, last, upper, lower))
    }

    /// Where letters part across `area`'s rows: each run of clean columns with
    /// ink on both sides, by its left and right edges, left to right.
    pub fn gaps(&self, area: PdfCanvasBounds) -> Vec<(f64, f64)> {
        let Some((first, last, top, bottom)) = self.span(area) else {
            return Vec::new();
        };
        let mut gaps = Vec::new();
        let mut seen_ink = false;
        let mut clean_from: Option<usize> = None;
        for column in first..=last {
            if self.column_inked(column, top, bottom) {
                if let Some(from) = clean_from.take() {
                    gaps.push((
                        self.left + from as f64 * self.pixel_width,
                        self.left + column as f64 * self.pixel_width,
                    ));
                }
                seen_ink = true;
            } else if seen_ink && clean_from.is_none() {
                clean_from = Some(column);
            }
        }
        gaps
    }
}

/// A paper-coloured cover over recognised words on a scan: a one-pixel image
/// stretched over them, which moves, deletes and saves like any other image.
fn cover_element(
    id: u32,
    page_index: u32,
    bounds: PdfCanvasBounds,
    image: CanvasImage,
    z_index: i32,
) -> PdfCanvasElement {
    PdfCanvasElement {
        embolden: 0.0,
        text_style: PdfTextRunStyle::default(),
        id,
        page_index,
        kind: PdfCanvasElementKind::Image,
        origin: PdfCanvasElementOrigin::User,
        bounds,
        rotation_degrees: 0.0,
        z_index,
        locked: false,
        group_id: None,
        decoration_kind: None,
        underlay: false,
        text: None,
        text_prefix: String::new(),
        text_suffix: String::new(),
        font_name: None,
        font_size: None,
        color: None,
        invisible: false,
        confidence: None,
        language: None,
        block_index: None,
        line_index: None,
        word_index: None,
        resource_name: None,
        annotation_kind: None,
        link_target: None,
        link_target_modified: false,
        annotation: None,
        annotation_index: None,
        reply_to: None,
        source_style: None,
        source_annotation: None,
        image: Some(image),
        image_crop: None,
        image_mask: None,
        opacity: 1.0,
        blend_mode: PdfCanvasBlendMode::Normal,
        ink: None,
        inline_image: None,
        source_axis_aligned: true,
        source_quad: None,
        layer_ids: Vec::new(),
        layer_name: None,
        layer_hidden: false,
        path_points: Vec::new(),
        path_paint: None,
        clip_points: Vec::new(),
        clip_bounds: None,
        source_operation: None,
        source_string: None,
        source_stream: None,
        skew: 0.0,
    }
}

/// An image XObject in a file, as 8-bit RGB: what [`sample_scan_colors`]
/// reads a scan's paper and ink from.
pub fn embedded_image_rgb(
    bytes: &[u8],
    password: Option<&str>,
    page_index: u32,
    resource_name: Option<&str>,
) -> Result<(u32, u32, Vec<u8>)> {
    let resource_name = resource_name.ok_or_else(|| {
        CoreError::UnsupportedFormat(
            "this element is not an image drawn from a named resource".to_string(),
        )
    })?;
    let document = PdfDocument::parse_with_password(bytes, password.unwrap_or(""))?;
    let page = pages(&document)
        .into_iter()
        .find(|page| page.index as u32 == page_index)
        .ok_or_else(|| CoreError::Decode(format!("page {} is not in this PDF", page_index + 1)))?;
    let object = document
        .resolve_in(&page.resources, "XObject")
        .and_then(Object::as_dict)
        .and_then(|xobjects| xobjects.get(resource_name))
        .map(|value| document.resolve(value))
        .ok_or_else(|| {
            CoreError::Decode(format!(
                "this page has no image resource named /{resource_name}"
            ))
        })?;
    let stream = object
        .as_stream()
        .ok_or_else(|| CoreError::Decode(format!("/{resource_name} is not an image stream")))?;
    let decoded = super::filter::decode_stream(stream)?;
    super::image::xobject_rgb(&stream.dict, &decoded, &document)
}

/// Read an image XObject back out of the file it came with.
///
/// The canvas keeps geometry, not pixels, so an image already in the document
/// has no decoded copy to hand over. Re-parsing the file for the occasional
/// thumbnail is much cheaper than holding every image of every open PDF in
/// memory against the chance one is asked for.
pub fn embedded_image_preview(
    bytes: &[u8],
    password: Option<&str>,
    page_index: u32,
    resource_name: Option<&str>,
) -> Result<(String, Vec<u8>, u32, u32)> {
    let resource_name = resource_name.ok_or_else(|| {
        CoreError::UnsupportedFormat(
            "this element is not an image drawn from a named resource, so it has no picture to preview"
                .to_string(),
        )
    })?;
    let document = PdfDocument::parse_with_password(bytes, password.unwrap_or(""))?;
    let page = pages(&document)
        .into_iter()
        .find(|page| page.index as u32 == page_index)
        .ok_or_else(|| CoreError::Decode(format!("page {} is not in this PDF", page_index + 1)))?;
    let object = document
        .resolve_in(&page.resources, "XObject")
        .and_then(Object::as_dict)
        .and_then(|xobjects| xobjects.get(resource_name))
        .map(|value| document.resolve(value))
        .ok_or_else(|| {
            CoreError::Decode(format!(
                "this page has no image resource named /{resource_name}"
            ))
        })?;
    let stream = object
        .as_stream()
        .ok_or_else(|| CoreError::Decode(format!("/{resource_name} is not an image stream")))?;
    let decoded = super::filter::decode_stream(stream)?;
    let (format, preview, width, height) =
        super::image::xobject_preview_bytes(&stream.dict, &decoded, &document)?;
    Ok((format.to_string(), preview, width, height))
}

/// Make the current path the clipping path.
///
/// The shape recorded is the innermost one, but the *box* is intersected with
/// whatever was already in force: PDF clips are cumulative, and reporting only
/// the newest box would claim a renderer may draw outside an enclosing clip.
fn establish_clip(
    transform: PageCoordinates,
    path_points: &[(f64, f64)],
    clip_path: &mut Option<Vec<PdfCanvasPoint>>,
    clip_bounds: &mut Option<PdfCanvasBounds>,
) {
    let Some(bounds) = transform.user_points_to_bounds(path_points) else {
        return;
    };
    *clip_path = Some(
        path_points
            .iter()
            .map(|(x, y)| transform.user_point(*x, *y))
            .collect(),
    );
    *clip_bounds = Some(match *clip_bounds {
        Some(existing) => {
            let left = existing.left.max(bounds.left);
            let top = existing.top.max(bounds.top);
            let right = existing.right().min(bounds.right());
            let bottom = existing.bottom().min(bounds.bottom());
            PdfCanvasBounds {
                left,
                top,
                // Disjoint clips leave nothing visible; a negative size would
                // be nonsense for a caller to cull against.
                width: (right - left).max(0.0),
                height: (bottom - top).max(0.0),
            }
        }
        None => bounds,
    });
}

fn add_path_point(operation: &Operation, at: usize, ctm: Matrix, out: &mut Vec<(f64, f64)>) {
    let (Some(x), Some(y)) = (operation.number(at), operation.number(at + 1)) else {
        return;
    };
    out.push(ctm.apply(x, y));
}

fn add_rectangle(operation: &Operation, ctm: Matrix, out: &mut Vec<(f64, f64)>) {
    let (Some(x), Some(y), Some(width), Some(height)) = (
        operation.number(0),
        operation.number(1),
        operation.number(2),
        operation.number(3),
    ) else {
        return;
    };
    out.extend(
        [
            (x, y),
            (x + width, y),
            (x + width, y + height),
            (x, y + height),
        ]
        .into_iter()
        .map(|(px, py)| ctm.apply(px, py)),
    );
}

fn xobject_geometry(
    document: &PdfDocument,
    page: &Page,
    name: Option<&str>,
    ctm: Matrix,
) -> (PdfCanvasElementKind, Vec<(f64, f64)>) {
    xobject_geometry_in(document, &page.resources, name, ctm)
}

/// The same lookup against an arbitrary resource dictionary.
///
/// A Form XObject brings its own `/Resources`, so walking inside one cannot go
/// through the page's.
pub(crate) fn xobject_geometry_in(
    document: &PdfDocument,
    resources: &Dictionary,
    name: Option<&str>,
    ctm: Matrix,
) -> (PdfCanvasElementKind, Vec<(f64, f64)>) {
    let Some(name) = name else {
        return (PdfCanvasElementKind::Unknown, transformed_unit_square(ctm));
    };
    let Some(object) = document
        .resolve_in(resources, "XObject")
        .and_then(Object::as_dict)
        .and_then(|xobjects| xobjects.get(name))
        .map(|value| document.resolve(value))
    else {
        return (PdfCanvasElementKind::Unknown, transformed_unit_square(ctm));
    };
    let Some(dict) = object.as_dict() else {
        return (PdfCanvasElementKind::Unknown, transformed_unit_square(ctm));
    };
    match dict.get("Subtype").and_then(Object::as_name) {
        Some("Image") => (PdfCanvasElementKind::Image, transformed_unit_square(ctm)),
        Some("Form") => {
            let rect = dict
                .get("BBox")
                .and_then(|value| rect_from_object(document, value))
                .unwrap_or(Rect {
                    x0: 0.0,
                    y0: 0.0,
                    x1: 1.0,
                    y1: 1.0,
                });
            let form_matrix = dict
                .get("Matrix")
                .and_then(|value| matrix_from_object(document, value))
                .unwrap_or(Matrix::IDENTITY);
            (
                PdfCanvasElementKind::Form,
                rect_points(rect)
                    .into_iter()
                    .map(|(x, y)| form_matrix.then(ctm).apply(x, y))
                    .collect(),
            )
        }
        _ => (PdfCanvasElementKind::Unknown, transformed_unit_square(ctm)),
    }
}

pub(crate) fn matrix_from_object(document: &PdfDocument, object: &Object) -> Option<Matrix> {
    let values = document.resolve(object).as_array()?;
    if values.len() < 6 {
        return None;
    }
    let values: Vec<f64> = values
        .iter()
        .take(6)
        .map(|value| document.resolve(value).as_f64())
        .collect::<Option<_>>()?;
    Some(Matrix {
        a: values[0],
        b: values[1],
        c: values[2],
        d: values[3],
        e: values[4],
        f: values[5],
    })
}

pub(crate) fn transformed_unit_square(matrix: Matrix) -> Vec<(f64, f64)> {
    [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]
        .into_iter()
        .map(|(x, y)| matrix.apply(x, y))
        .collect()
}

fn rect_from_object(document: &PdfDocument, object: &Object) -> Option<Rect> {
    let values = document.resolve(object).as_array()?;
    if values.len() < 4 {
        return None;
    }
    let numbers: Vec<f64> = values
        .iter()
        .take(4)
        .map(|value| document.resolve(value).as_f64())
        .collect::<Option<_>>()?;
    Some(Rect {
        x0: numbers[0].min(numbers[2]),
        y0: numbers[1].min(numbers[3]),
        x1: numbers[0].max(numbers[2]),
        y1: numbers[1].max(numbers[3]),
    })
}

fn rect_points(rect: Rect) -> Vec<(f64, f64)> {
    vec![
        (rect.x0, rect.y0),
        (rect.x1, rect.y0),
        (rect.x1, rect.y1),
        (rect.x0, rect.y1),
    ]
}

#[derive(Debug, Clone, Copy)]
struct PageCoordinates {
    crop: Rect,
    rotate: i32,
    user_unit: f64,
    width: f64,
    height: f64,
}

impl PageCoordinates {
    fn new(page: &Page) -> Self {
        let (width, height) = page.display_size();
        Self {
            crop: page.crop_box,
            rotate: page.rotate.rem_euclid(360),
            user_unit: page.user_unit,
            width,
            height,
        }
    }

    fn user_point(self, x: f64, y: f64) -> PdfCanvasPoint {
        let horizontal = (x - self.crop.x0) * self.user_unit;
        let vertical = (self.crop.y1 - y) * self.user_unit;
        let crop_width = self.crop.width() * self.user_unit;
        let crop_height = self.crop.height() * self.user_unit;
        match self.rotate {
            90 => PdfCanvasPoint {
                x: crop_height - vertical,
                y: horizontal,
            },
            180 => PdfCanvasPoint {
                x: crop_width - horizontal,
                y: crop_height - vertical,
            },
            270 => PdfCanvasPoint {
                x: vertical,
                y: crop_width - horizontal,
            },
            _ => PdfCanvasPoint {
                x: horizontal,
                y: vertical,
            },
        }
    }

    fn user_points_to_bounds(self, points: &[(f64, f64)]) -> Option<PdfCanvasBounds> {
        let display: Vec<PdfCanvasPoint> = points
            .iter()
            .map(|(x, y)| self.user_point(*x, *y))
            .collect();
        PdfCanvasBounds::from_points(&display)
    }

    fn user_vector_angle(self, x: f64, y: f64) -> f64 {
        let start = self.user_point(self.crop.x0, self.crop.y0);
        let end = self.user_point(self.crop.x0 + x, self.crop.y0 + y);
        normalize_degrees((end.y - start.y).atan2(end.x - start.x).to_degrees())
    }

    fn text_bounds(self, item: &TextItem) -> (PdfCanvasBounds, f64) {
        let bounds = self.text_span_bounds(item, 0.0, 1.0);
        let start = (item.x, item.y);
        let end = (item.x + item.advance_x, item.y + item.advance_y);
        let start_display = self.user_point(start.0, start.1);
        let end_display = self.user_point(end.0, end.1);
        let angle = normalize_degrees(
            (end_display.y - start_display.y)
                .atan2(end_display.x - start_display.x)
                .to_degrees(),
        );
        (bounds, angle)
    }

    /// The box of the stretch of a run from `from` to `to` of the way along
    /// its advance: 0 to 1 is the whole run, which is the box its element has.
    fn text_span_bounds(self, item: &TextItem, from: f64, to: f64) -> PdfCanvasBounds {
        let advance_length = item.advance_x.hypot(item.advance_y).max(GEOMETRY_EPSILON);
        let along = (
            item.advance_x / advance_length,
            item.advance_y / advance_length,
        );
        let up = (-along.1, along.0);
        let descent = item.size * 0.22;
        let ascent = item.size * 0.78;
        let start = (item.x + item.advance_x * from, item.y + item.advance_y * from);
        let end = (item.x + item.advance_x * to, item.y + item.advance_y * to);
        let corners = [
            (start.0 - up.0 * descent, start.1 - up.1 * descent),
            (end.0 - up.0 * descent, end.1 - up.1 * descent),
            (end.0 + up.0 * ascent, end.1 + up.1 * ascent),
            (start.0 + up.0 * ascent, start.1 + up.1 * ascent),
        ];
        self.user_points_to_bounds(&corners)
            .unwrap_or(PdfCanvasBounds {
                left: 0.0,
                top: 0.0,
                width: GEOMETRY_EPSILON,
                height: GEOMETRY_EPSILON,
            })
    }
}

/// The displayed box of part of a text run, `from` to `to` of the way along
/// it, measured exactly as the canvas measures the whole run's element.
///
/// Redaction asks this letter by letter, so the letters it leaves are known to
/// lie outside the box by the same geometry the canvas will judge them with.
pub(crate) fn text_run_bounds(page: &Page, item: &TextItem, from: f64, to: f64) -> PdfCanvasBounds {
    PageCoordinates::new(page).text_span_bounds(item, from, to)
}

/// The transform from a page's user space to the canvas's display space, as
/// a matrix: crop box, rotation and user unit, exactly as every element's
/// bounds are measured.
pub(crate) fn display_matrix(page: &Page) -> Matrix {
    let coordinates = PageCoordinates::new(page);
    let origin = coordinates.user_point(0.0, 0.0);
    let x = coordinates.user_point(1.0, 0.0);
    let y = coordinates.user_point(0.0, 1.0);
    Matrix {
        a: x.x - origin.x,
        b: x.y - origin.y,
        c: y.x - origin.x,
        d: y.y - origin.y,
        e: origin.x,
        f: origin.y,
    }
}

/// Whether a page draws anything OCR could read words out of.
fn page_has_recognizable_graphics(page: &PdfCanvasPage) -> bool {
    page.elements.iter().any(|element| {
        matches!(
            element.kind,
            PdfCanvasElementKind::Image | PdfCanvasElementKind::Form
        )
    })
}

/// Bounds that already hold real text on this page.
///
/// Recognition runs over the whole page: cropping to the picture would mean
/// teaching both native engines about regions, so the words it returns for
/// areas that are already text have to be dropped here instead. Keeping them
/// would put a second, invisible copy of every visible word on the page, and
/// every later search would find each one twice.
fn existing_text_bounds(page: &PdfCanvasPage) -> Vec<PdfCanvasBounds> {
    // Words the file already carries as a searchable layer are text there too.
    page.elements
        .iter()
        .filter(|element| {
            element.kind == PdfCanvasElementKind::Text
                || (element.kind == PdfCanvasElementKind::OcrText
                    && element.source_operation.is_some())
        })
        .map(|element| element.bounds)
        .collect()
}

fn bounds_overlap(a: PdfCanvasBounds, b: PdfCanvasBounds) -> bool {
    a.left < b.right() && b.left < a.right() && a.top < b.bottom() && b.top < a.bottom()
}

fn validate_ocr_page(page: &PdfCanvasPage, result: &PdfOcrPageResult) -> Result<()> {
    // A page that already has text can still be recognised, as long as it has
    // something to recognise. Words landing on top of the existing text are
    // dropped when the results are applied, so a mixed page gains searchable
    // words over its pictures without doubling the ones it already had. A page
    // with no pictures has nothing OCR could add and is refused, which is what
    // keeps a born-digital document away from the native engine entirely.
    if !page.needs_ocr && !page_has_recognizable_graphics(page) {
        return Err(CoreError::Decode(format!(
            "page {} is already text and has no picture to recognize, so OCR coordinates are not accepted for it",
            page.index + 1
        )));
    }
    if page.ocr_complete {
        return Err(CoreError::Decode(format!(
            "page {} already has OCR results",
            page.index + 1
        )));
    }
    if result.image_width == 0 || result.image_height == 0 {
        return Err(CoreError::Decode(format!(
            "OCR rendered page {} at an empty size",
            page.index + 1
        )));
    }
    if result.engine.trim().is_empty() || result.engine.len() > 128 {
        return Err(CoreError::Decode(
            "OCR engine identifier is missing or too long".to_string(),
        ));
    }
    let rendered_ratio = result.image_width as f64 / result.image_height as f64;
    let page_ratio = page.width / page.height;
    let ratio_error = ((rendered_ratio / page_ratio) - 1.0).abs();
    if !ratio_error.is_finite() || ratio_error > ASPECT_TOLERANCE {
        return Err(CoreError::Decode(format!(
            "OCR page {} has aspect ratio {:.4}, but the displayed PDF page is {:.4}; rotation or crop geometry does not match",
            page.index + 1,
            rendered_ratio,
            page_ratio
        )));
    }
    if result.blocks.len() > MAX_OCR_BLOCKS_PER_PAGE {
        return Err(CoreError::Decode(format!(
            "OCR returned too many blocks for page {}",
            page.index + 1
        )));
    }

    let mut line_count = 0usize;
    let mut word_count = 0usize;
    let mut text_length = 0usize;
    for (block_index, block) in result.blocks.iter().enumerate() {
        validate_ocr_box(block.bounds, "block", page.index, block_index)?;
        line_count = line_count.saturating_add(block.lines.len());
        for (line_index, line) in block.lines.iter().enumerate() {
            if line.text.is_empty() {
                return Err(CoreError::Decode(format!(
                    "OCR line {} on page {} has no canonical text",
                    line_index + 1,
                    page.index + 1
                )));
            }
            validate_ocr_text(&line.text, "line", page.index)?;
            validate_ocr_box(line.bounds, "line", page.index, line_index)?;
            validate_confidence(line.confidence, page.index)?;
            validate_ocr_rotation(line.rotation_degrees, page.index)?;
            validate_language(line.language.as_deref(), page.index)?;
            text_length = text_length.saturating_add(line.text.encode_utf16().count());
            word_count = word_count.saturating_add(line.words.len());
            for (word_index, word) in line.words.iter().enumerate() {
                if word.text.is_empty() {
                    return Err(CoreError::Decode(format!(
                        "OCR word {} on page {} has no text",
                        word_index + 1,
                        page.index + 1
                    )));
                }
                validate_ocr_text(&word.text, "word", page.index)?;
                validate_ocr_box(word.bounds, "word", page.index, word_index)?;
                validate_confidence(word.confidence, page.index)?;
                validate_ocr_rotation(word.rotation_degrees, page.index)?;
                validate_language(word.language.as_deref(), page.index)?;
                text_length = text_length.saturating_add(word.text.encode_utf16().count());
            }
        }
    }
    if line_count > MAX_OCR_LINES_PER_PAGE
        || word_count > MAX_OCR_WORDS_PER_PAGE
        || text_length > MAX_OCR_TEXT_UTF16_PER_PAGE
    {
        return Err(CoreError::Decode(format!(
            "OCR result for page {} is too large to accept safely",
            page.index + 1
        )));
    }
    Ok(())
}

impl PdfCanvasElement {
    /// How this mark is drawn, whoever made it.
    ///
    /// One accessor rather than two fields to consult, because a caller that
    /// checks only one of them is right about half the marks on the page.
    pub fn annotation_style(&self) -> Option<PdfAnnotationStyle> {
        self.annotation
            .as_ref()
            .map(|annotation| annotation.style)
            .or(self.source_style)
    }

    /// Roughly how much heap the adopted models hold, for the undo budget.
    fn adopted_cost(&self) -> usize {
        self.source_annotation
            .as_ref()
            .map_or(0, |annotation| annotation.heap_cost())
    }
}

/// Where a line aimed at `toward` leaves the box.
///
/// A callout is drawn from the thing being pointed at to the note about it, and
/// it has to stop at the note's edge: carried on to the centre it would be
/// drawn straight through the words.
fn edge_point(bounds: PdfCanvasBounds, toward: PdfCanvasPoint) -> PdfCanvasPoint {
    let centre = (
        bounds.left + bounds.width / 2.0,
        bounds.top + bounds.height / 2.0,
    );
    let (dx, dy) = (toward.x - centre.0, toward.y - centre.1);
    if dx.abs() < GEOMETRY_EPSILON && dy.abs() < GEOMETRY_EPSILON {
        return PdfCanvasPoint {
            x: centre.0,
            y: bounds.top,
        };
    }
    let horizontal = if dx.abs() < GEOMETRY_EPSILON {
        f64::INFINITY
    } else {
        (bounds.width / 2.0) / dx.abs()
    };
    let vertical = if dy.abs() < GEOMETRY_EPSILON {
        f64::INFINITY
    } else {
        (bounds.height / 2.0) / dy.abs()
    };
    let scale = horizontal.min(vertical);
    PdfCanvasPoint {
        x: centre.0 + dx * scale,
        y: centre.1 + dy * scale,
    }
}

/// The smallest box holding every one of these.
fn union_bounds(regions: &[PdfCanvasBounds]) -> Option<PdfCanvasBounds> {
    let first = *regions.first()?;
    let (mut left, mut top) = (first.left, first.top);
    let (mut right, mut bottom) = (first.right(), first.bottom());
    for region in &regions[1..] {
        left = left.min(region.left);
        top = top.min(region.top);
        right = right.max(region.right());
        bottom = bottom.max(region.bottom());
    }
    let (width, height) = (right - left, bottom - top);
    (width.is_finite() && height.is_finite()).then_some(PdfCanvasBounds {
        left,
        top,
        width: width.max(GEOMETRY_EPSILON),
        height: height.max(GEOMETRY_EPSILON),
    })
}

/// One region as fractions of the box that contains it.
///
/// Held this way so a highlight's separate lines move, resize and copy with its
/// box through the same code every other object uses.
fn normalize_region(region: PdfCanvasBounds, bounds: PdfCanvasBounds) -> AnnotationRegion {
    AnnotationRegion {
        left: (region.left - bounds.left) / bounds.width,
        top: (region.top - bounds.top) / bounds.height,
        right: (region.right() - bounds.left) / bounds.width,
        bottom: (region.bottom() - bounds.top) / bounds.height,
    }
}

/// The longest text one block may be rewritten with.
const MAX_BLOCK_TEXT_UTF16: usize = 200_000;

/// Line endings as the layout understands them, and nothing it cannot set.
fn normalize_block_text(text: &str) -> Result<String> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    if text
        .chars()
        .any(|character| character.is_control() && character != '\n' && character != '\t')
    {
        return Err(CoreError::Decode(
            "text in a PDF block cannot contain control characters".to_string(),
        ));
    }
    if text.encode_utf16().count() > MAX_BLOCK_TEXT_UTF16 {
        return Err(CoreError::Decode(
            "that text is too long for one block".to_string(),
        ));
    }
    Ok(text)
}

/// How one run of a block is drawn: the font, the size and the colour.
#[derive(Debug, Clone, PartialEq)]
struct BlockStyle {
    font_name: Option<String>,
    size: f64,
    color: Option<PdfCanvasColor>,
    /// The lean of a faked italic, as the tangent of the slant.
    skew: f64,
    /// How much wider than its face draws it the text is set: below one for
    /// type narrower than the face, as a scan's often is.
    stretch: f64,
    /// How much heavier than its face the text is set: the width, in points,
    /// of a stroke in its own colour round its glyphs.
    embolden: f64,
    /// Spacing, rise, outline and the lines drawn with the text. Its font key
    /// is left empty: `font_name` names the font.
    text: PdfTextRunStyle,
    /// How opaque the text is drawn.
    opacity: f64,
}

/// What draws one character of a rewritten block.
#[derive(Debug, Clone, PartialEq)]
enum Face {
    /// The document's own font, by its key.
    Source(String),
    /// A standard face every viewer supplies.
    Standard(super::standard::StandardFace),
    /// A face from the fonts the canvas falls back on.
    Embedded(FallbackFace),
}

/// A fallback face in a [`Face`], compared by the face it names.
#[derive(Clone)]
struct FallbackFace(std::sync::Arc<EmbeddedFont>);

impl PartialEq for FallbackFace {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0) || self.0.key() == other.0.key()
    }
}

impl std::fmt::Debug for FallbackFace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FallbackFace({})", self.0.key())
    }
}

/// Measure runs set in a fallback face the way the face draws them.
///
/// Such a face can join letters or set ligatures, so a run is narrower or wider
/// than its characters measured one at a time. Each run is measured shaped, and
/// what follows it on its line moves by the difference, so the words keep the
/// gaps they were laid out with.
fn shape_fallback_widths(drafts: &mut [TextDraft], size_of: &dyn Fn(usize) -> f64) {
    let mut line = None;
    let mut shift = 0.0;
    for draft in drafts.iter_mut() {
        if line != Some(draft.line) {
            line = Some(draft.line);
            shift = 0.0;
        }
        draft.x += shift;
        let Face::Embedded(face) = &draft.face else {
            continue;
        };
        let Some(run) = super::shape::shape(&face.0, &draft.text) else {
            continue;
        };
        if run.glyphs.iter().any(|glyph| glyph.glyph.glyph_id == 0) {
            continue;
        }
        let width = run.width / 1000.0 * size_of(draft.style);
        shift += width - draft.width;
        draft.width = width;
    }
}

/// Put each line of a rewritten block in the order it reads.
///
/// The drafts are laid out from the left in the order the text was typed. A
/// line holding right-to-left text is split wherever the direction changes,
/// each part at its own place, and every right-to-left stretch is mirrored
/// where it stands. The drafts stay in typed order, only their places move,
/// so the save draws them in typed order, and reading the page back recovers
/// the text as it was typed.
fn order_for_reading(
    drafts: Vec<TextDraft>,
    text: &str,
    lines: &[super::reflow::LaidLine],
    advance: &dyn Fn(usize, char) -> f64,
) -> Vec<TextDraft> {
    // Which paragraph each laid line belongs to: a hard break starts the next.
    let mut paragraph_of_line = Vec::with_capacity(lines.len());
    let mut paragraph = 0usize;
    for line in lines {
        if line.hard_break {
            paragraph += 1;
        }
        paragraph_of_line.push(paragraph);
    }
    let paragraphs_rtl: Vec<bool> = text
        .split('\n')
        .map(super::bidi::paragraph_is_rtl)
        .collect();

    let mut out = Vec::with_capacity(drafts.len());
    let mut remaining = drafts.into_iter().peekable();
    while let Some(first) = remaining.next() {
        let line_number = first.line;
        let mut line = vec![first];
        while remaining
            .peek()
            .is_some_and(|draft| draft.line == line_number)
        {
            line.extend(remaining.next());
        }

        // The line's text as a reader meets it, with a space wherever two
        // drafts do not touch, so spaces take their direction from the words
        // around them.
        let mut line_text = String::new();
        let mut owner: Vec<Option<(usize, usize)>> = Vec::new();
        for (index, draft) in line.iter().enumerate() {
            if index > 0 {
                let previous = &line[index - 1];
                if draft.x - (previous.x + previous.width) > 0.01 {
                    line_text.push(' ');
                    owner.push(None);
                }
            }
            for (offset, character) in draft.text.chars().enumerate() {
                line_text.push(character);
                owner.push(Some((index, offset)));
            }
        }
        let rtl = paragraphs_rtl
            .get(
                paragraph_of_line
                    .get(line_number as usize)
                    .copied()
                    .unwrap_or(0),
            )
            .copied()
            .unwrap_or(false);
        let levels = super::bidi::line_levels(&line_text, rtl);

        // Split every draft where the level of its characters changes.
        let mut level_of: Vec<Vec<u8>> = line
            .iter()
            .map(|draft| vec![0; draft.text.chars().count()])
            .collect();
        for (position, slot) in owner.iter().enumerate() {
            if let Some((index, offset)) = slot {
                level_of[*index][*offset] = levels[position];
            }
        }
        let mut parts: Vec<(TextDraft, u8)> = Vec::new();
        for (index, draft) in line.into_iter().enumerate() {
            let mut x = draft.x;
            let mut current: Option<(TextDraft, u8)> = None;
            for (offset, character) in draft.text.chars().enumerate() {
                let level = level_of[index][offset];
                let width = advance(draft.style, character);
                match current.as_mut() {
                    Some((part, part_level)) if *part_level == level => {
                        part.text.push(character);
                        part.width += width;
                    }
                    _ => {
                        parts.extend(current.take());
                        current = Some((
                            TextDraft {
                                text: character.to_string(),
                                face: draft.face.clone(),
                                x,
                                width,
                                baseline: draft.baseline,
                                style: draft.style,
                                line: draft.line,
                                // Mirrored parts have no one word after them.
                                spaces_after: String::new(),
                            },
                            level,
                        ));
                    }
                }
                x += width;
            }
            parts.extend(current);
        }

        let places = super::bidi::mirror_runs(
            &parts
                .iter()
                .map(|(part, level)| (part.x, part.width, *level))
                .collect::<Vec<_>>(),
        );
        for ((mut part, _), x) in parts.into_iter().zip(places) {
            part.x = x;
            out.push(part);
        }
    }
    out
}

/// A document font a style draws with: its key, the font, and the codes of
/// every character it can really draw.
type SourceFont<'a> = (
    String,
    &'a super::font::Font,
    std::sync::Arc<HashMap<String, u32>>,
);

/// A piece of laid-out text in one face, waiting for its object id.
struct TextDraft {
    text: String,
    face: Face,
    x: f64,
    width: f64,
    baseline: f64,
    style: usize,
    /// Spaces written after the piece: see [`super::reflow::Piece`].
    spaces_after: String,
    line: u32,
}

/// The fonts one style can draw with, and their encodings, looked up once.
struct StyleFonts<'a> {
    /// The document's own font, by key, with the characters it really draws.
    source: Option<SourceFont<'a>>,
    standard: super::standard::StandardFace,
    standard_map: HashMap<String, u32>,
    size: f64,
    stretch: f64,
    /// Extra space after every glyph, and after every space, in points.
    letter_spacing: f64,
    word_spacing: f64,
    /// A face the style names from the fonts the canvas falls back on: the
    /// device's own, or one registered, which draws what it can before the
    /// standard face.
    own: Option<std::sync::Arc<EmbeddedFont>>,
    /// The one face that draws everything in this style the document's own
    /// font cannot, where one face can ([`FaceResolver::settle_substitutes`]).
    substitute: Option<Face>,
}

/// The open font library's face for a document font: its own family, or a
/// family drawn to its widths, in its weight and slant. Fetched or not.
///
/// A font's family is what its program says, else its PostScript name with
/// the style taken off ("Poppins-Bold" is Poppins).
pub(crate) fn library_face_for_font(
    fonts: &FontSet,
    font: &super::font::Font,
) -> Option<&'static super::library::LibraryFace> {
    let library = fonts.library()?;
    let named = super::face::name_style(&font.base_font).family;
    let family = [Some(font.family()), named]
        .into_iter()
        .flatten()
        .find_map(|name| library.family(&name))?;
    family.face_for(font.is_bold(), font.is_italic())
}

/// Decides, per character, which face draws it and how far it advances.
struct FaceResolver<'a> {
    styles: Vec<StyleFonts<'a>>,
    fallback: &'a FontSet,
    /// What the new text says about its language, for the fallback faces.
    hint: Hint,
}

impl<'a> FaceResolver<'a> {
    /// `fonts` are the document's own, by font key; a style names one as
    /// `=key`.
    fn new(
        styles: &[BlockStyle],
        fonts: &'a HashMap<String, super::font::Font>,
        fallback: &'a FontSet,
        hint: Hint,
    ) -> Self {
        use super::standard::StandardFace;

        let styles = styles
            .iter()
            .map(|style| {
                let name = style.font_name.as_deref();
                let named_face = name
                    .and_then(|name| name.strip_prefix('@'))
                    .and_then(StandardFace::from_base_font);
                let source = name
                    .and_then(|name| name.strip_prefix('='))
                    .and_then(|key| fonts.get_key_value(key))
                    .map(|(key, font)| {
                        // A font with no object of its own cannot be given
                        // characters it has not declared.
                        let map = if super::text::parse_font_key(key)
                            .is_some_and(|(_, name)| name.is_some())
                        {
                            font.declared_drawing_map()
                        } else {
                            font.drawing_map()
                        };
                        (key.clone(), font, map)
                    });
                let standard = named_face
                    .or_else(|| {
                        source
                            .as_ref()
                            .map(|(_, font, _)| StandardFace::resembling(font))
                    })
                    .unwrap_or(StandardFace::Helvetica);
                StyleFonts {
                    source,
                    standard,
                    standard_map: super::font::Font::standard(standard).reverse_map(),
                    size: style.size,
                    stretch: style.stretch,
                    letter_spacing: style.text.letter_spacing,
                    word_spacing: style.text.word_spacing,
                    own: name
                        .and_then(|name| name.strip_prefix('+'))
                        .and_then(|key| fallback.by_key(key)),
                    substitute: None,
                }
            })
            .collect();
        FaceResolver {
            styles,
            fallback,
            hint,
        }
    }

    /// Settle, for each style, one face for every character of the new text
    /// the style's own font cannot draw.
    ///
    /// Chosen character by character, a word the document's font could only
    /// partly draw came out in three faces: "Olúyẹdé" set its ú and é in
    /// Helvetica, because the standard face has them, and its ẹ in a fallback
    /// font, because it has not. A reader sees that as a word in pieces. So
    /// the substitute is chosen for all of them at once: the standard face the
    /// style resembles when it has every one, which keeps a serif document's
    /// letters serif; else the first fallback font that has every one. Only
    /// when no one face has them all is each drawn by the first that can.
    fn settle_substitutes(&mut self, styled: &[(char, usize)]) {
        let fallback = self.fallback;
        for (index, fonts) in self.styles.iter_mut().enumerate() {
            let mut missing: Vec<char> = styled
                .iter()
                .filter(|(character, style)| {
                    *style == index && !character.is_whitespace() && !character.is_control()
                })
                .map(|(character, _)| *character)
                .filter(|character| {
                    let key = character.to_string();
                    let in_source = fonts
                        .source
                        .as_ref()
                        .is_some_and(|(_, _, map)| map.contains_key(&key));
                    let in_own = fonts
                        .own
                        .as_ref()
                        .is_some_and(|font| font.glyph_for(*character as u32).is_some());
                    !in_source && !in_own
                })
                .collect();
            missing.sort_unstable();
            missing.dedup();
            if missing.is_empty() {
                continue;
            }
            // The document font's own family from the open font library, or a
            // face drawn to its widths, once fetched: the letters a subset
            // lacks in the design the rest of the word is in.
            if let Some(font) = fonts
                .source
                .as_ref()
                .and_then(|(_, font, _)| library_face_for_font(fallback, font))
                .and_then(|face| face.font())
                .filter(|font| {
                    missing
                        .iter()
                        .all(|character| font.glyph_for(*character as u32).is_some())
                })
            {
                fonts.substitute = Some(Face::Embedded(FallbackFace(font)));
                continue;
            }
            fonts.substitute = if missing
                .iter()
                .all(|character| fonts.standard_map.contains_key(&character.to_string()))
            {
                Some(Face::Standard(fonts.standard))
            } else {
                fallback
                    .for_text(&missing.iter().collect::<String>())
                    .map(|font| Face::Embedded(FallbackFace(font)))
            };
        }
    }

    fn face(&self, style: usize, character: char) -> Option<Face> {
        let fonts = self.styles.get(style)?;
        let key = character.to_string();
        if let Some((name, _, map)) = &fonts.source {
            if map.contains_key(&key) {
                return Some(Face::Source(name.clone()));
            }
        }
        if let Some(font) = &fonts.own {
            if font.glyph_for(character as u32).is_some() {
                return Some(Face::Embedded(FallbackFace(font.clone())));
            }
        }
        if let Some(substitute) = &fonts.substitute {
            if self.face_draws(substitute, character) {
                return Some(substitute.clone());
            }
        }
        if fonts.standard_map.contains_key(&key) {
            return Some(Face::Standard(fonts.standard));
        }
        if let Some(font) = self.fallback.for_char(character, self.hint) {
            return Some(Face::Embedded(FallbackFace(font)));
        }
        None
    }

    /// Whether a face this resolver chose can draw `character` itself.
    fn face_draws(&self, face: &Face, character: char) -> bool {
        match face {
            Face::Source(key) => self.styles.iter().any(|fonts| {
                fonts.source.as_ref().is_some_and(|(known, _, map)| {
                    known == key && map.contains_key(&character.to_string())
                })
            }),
            Face::Standard(face) => super::font::Font::standard(*face)
                .reverse_map()
                .contains_key(&character.to_string()),
            Face::Embedded(face) => face.0.glyph_for(character as u32).is_some(),
        }
    }

    /// The character's advance in points.
    fn advance(&self, style: usize, character: char) -> f64 {
        let Some(fonts) = self.styles.get(style) else {
            return 0.0;
        };
        let key = character.to_string();
        let mut thousandths = match self.face(style, character) {
            Some(Face::Source(_)) => fonts
                .source
                .as_ref()
                .and_then(|(_, font, map)| map.get(&key).map(|code| font.drawing_width(*code)))
                .unwrap_or(0.0),
            Some(Face::Standard(face)) => fonts
                .standard_map
                .get(&key)
                .map(|code| face.width(*code))
                .unwrap_or(0.0),
            Some(Face::Embedded(face)) => face
                .0
                .glyph_for(character as u32)
                .map(|glyph| face.0.advance(glyph))
                .unwrap_or(500.0),
            None => fonts.standard.width(32),
        };
        // Words are placed apart by the width of the space between them, and
        // some subsets carry a space glyph with no width at all. Words set that
        // close would read as one.
        if character == ' ' && thousandths < 150.0 {
            thousandths = fonts.standard.width(32);
        }
        let spacing = if character == ' ' {
            fonts.letter_spacing + fonts.word_spacing
        } else {
            fonts.letter_spacing
        };
        thousandths / 1000.0 * fonts.size * fonts.stretch + spacing
    }
}

/// Give each character of the new text the style of the old text it stands
/// in for.
///
/// Every word the edit left alone keeps its style exactly, wherever it now
/// sits: found as the longest common subsequence of words, so a bold phrase
/// in the middle of a paragraph stays bold however much was typed before and
/// after it. Anything typed takes the style of the text before it, the way a
/// cursor carries the formatting it sits in.
fn inherit_styles(
    old_chars: &[char],
    old_styles: &[usize],
    new_chars: &[char],
    fallback: usize,
) -> Vec<(char, usize)> {
    if old_chars.len() != old_styles.len() {
        return new_chars
            .iter()
            .map(|character| (*character, fallback))
            .collect();
    }
    let old_words = word_spans(old_chars);
    let new_words = word_spans(new_chars);
    let same = |old: usize, new: usize| {
        old_chars[old_words[old].clone()] == new_chars[new_words[new].clone()]
    };

    // Which old word each new word is, if it is one left unchanged.
    let (count_old, count_new) = (old_words.len(), new_words.len());
    let mut matched: Vec<Option<usize>> = vec![None; count_new];
    if count_old.saturating_mul(count_new) <= MAX_STYLE_DIFF_CELLS {
        let width = count_new + 1;
        let mut table = vec![0u32; (count_old + 1) * width];
        for old in (0..count_old).rev() {
            for new in (0..count_new).rev() {
                table[old * width + new] = if same(old, new) {
                    table[(old + 1) * width + new + 1] + 1
                } else {
                    table[(old + 1) * width + new].max(table[old * width + new + 1])
                };
            }
        }
        let (mut old, mut new) = (0, 0);
        while old < count_old && new < count_new {
            if same(old, new) {
                matched[new] = Some(old);
                old += 1;
                new += 1;
            } else if table[(old + 1) * width + new] >= table[old * width + new + 1] {
                old += 1;
            } else {
                new += 1;
            }
        }
    } else {
        // Too long to compare word by word: keep what is unchanged at either
        // end, which covers typing into one place in a very long block.
        let prefix = (0..count_old.min(count_new))
            .take_while(|index| same(*index, *index))
            .count();
        for (index, slot) in matched.iter_mut().enumerate().take(prefix) {
            *slot = Some(index);
        }
        let suffix = (0..count_old.min(count_new) - prefix)
            .take_while(|back| same(count_old - 1 - back, count_new - 1 - back))
            .count();
        for back in 0..suffix {
            matched[count_new - 1 - back] = Some(count_old - 1 - back);
        }
    }

    let mut styles: Vec<Option<usize>> = vec![None; new_chars.len()];
    for (new, old) in matched.iter().enumerate() {
        if let Some(old) = old {
            for (offset, position) in new_words[new].clone().enumerate() {
                styles[position] = Some(old_styles[old_words[*old].start + offset]);
            }
        }
    }
    // Typed text follows what precedes it; text typed before anything that
    // survived takes the style of what follows.
    let mut previous = None;
    for style in &mut styles {
        match style {
            Some(known) => previous = Some(*known),
            None => *style = previous,
        }
    }
    let mut next = None;
    for style in styles.iter_mut().rev() {
        match style {
            Some(known) => next = Some(*known),
            None => *style = next,
        }
    }
    new_chars
        .iter()
        .zip(styles)
        .map(|(character, style)| (*character, style.unwrap_or(fallback)))
        .collect()
}

/// Past this many word-pair comparisons the style diff falls back to matching
/// the unchanged ends only. About four megabytes of table.
const MAX_STYLE_DIFF_CELLS: usize = 1_000_000;

/// A word with the whitespace that follows it, as ranges of characters.
///
/// Carrying the space with the word keeps the diff from lining up the gaps
/// between words instead of the words, which all look alike.
fn word_spans(chars: &[char]) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut index = 0usize;
    while index < chars.len() {
        while index < chars.len() && !chars[index].is_whitespace() {
            index += 1;
        }
        while index < chars.len() && chars[index].is_whitespace() {
            index += 1;
        }
        out.push(start..index);
        start = index;
    }
    out
}

/// How far a one-line block may grow to the right: to the page's own margin,
/// mirrored, or to the next block on its row, whichever comes first.
fn room_to_the_right(
    page: &PdfCanvasPage,
    block: &super::blocks::PdfTextBlock,
    blocks: &[super::blocks::PdfTextBlock],
) -> f64 {
    let margin = blocks
        .iter()
        .map(|other| other.bounds.left)
        .fold(page.width, f64::min)
        .clamp(18.0, (page.width / 4.0).max(18.0));
    let mut right = page.width - margin;
    for other in blocks {
        if other.id == block.id {
            continue;
        }
        let same_row =
            other.bounds.top < block.bounds.bottom() && other.bounds.bottom() > block.bounds.top;
        if same_row && other.bounds.left >= block.bounds.right() - 0.5 {
            right = right.min(other.bounds.left - 2.0);
        }
    }
    for (left, _) in obstacles_beside(page, block) {
        if left >= block.bounds.right() - 0.5 {
            right = right.min(left - 2.0);
        }
    }
    (right - block.bounds.left).max(block.bounds.width)
}

/// How far along its row a block can reach either way: to the page's margins,
/// short of the text and the objects beside it.
fn row_limits(
    page: &PdfCanvasPage,
    block: &super::blocks::PdfTextBlock,
    blocks: &[super::blocks::PdfTextBlock],
    margin: f64,
) -> (f64, f64) {
    let mut lowest = margin;
    let mut highest = page.width - margin;
    let beside = blocks
        .iter()
        .filter(|other| {
            other.id != block.id
                && other.bounds.top < block.bounds.bottom()
                && other.bounds.bottom() > block.bounds.top
        })
        .map(|other| (other.bounds.left, other.bounds.right()))
        .chain(obstacles_beside(page, block));
    for (left, right) in beside {
        if right <= block.bounds.left + 0.5 {
            lowest = lowest.max(right + 2.0);
        } else if left >= block.bounds.right() - 0.5 {
            highest = highest.min(left - 2.0);
        }
    }
    (
        lowest.min(block.bounds.left),
        highest.max(block.bounds.right()),
    )
}

/// The left and right edges of what else the page draws on a block's row:
/// an icon, a picture, a rule: that text growing along the row must stop
/// short of. A shape the block sits inside, as a band behind a title does, is
/// its ground, not in its way.
fn obstacles_beside(page: &PdfCanvasPage, block: &super::blocks::PdfTextBlock) -> Vec<(f64, f64)> {
    let inside = |bounds: &PdfCanvasBounds| {
        bounds.left <= block.bounds.left + 0.5
            && bounds.right() >= block.bounds.right() - 0.5
            && bounds.top <= block.bounds.top + 0.5
            && bounds.bottom() >= block.bounds.bottom() - 0.5
    };
    page.elements
        .iter()
        .filter(|element| {
            matches!(
                element.kind,
                PdfCanvasElementKind::Image | PdfCanvasElementKind::VectorPath
            ) && !element.layer_hidden
                && !element.underlay
                && !block.element_ids.contains(&element.id)
                // The lines the block's own words carry move with them.
                && element.block_index.is_none_or(|tag| {
                    !page
                        .elements
                        .iter()
                        .any(|run| block.element_ids.contains(&run.id) && run.block_index == Some(tag))
                })
        })
        .map(|element| element.bounds)
        .filter(|bounds| {
            let same_row = bounds.top < block.bounds.bottom() && bounds.bottom() > block.bounds.top;
            same_row && !inside(bounds) && bounds.width < page.width * 0.9
        })
        .map(|bounds| (bounds.left, bounds.right()))
        .collect()
}

/// A face a rewrite can set recognised words in.
#[derive(Debug, Clone)]
enum PrintedFace {
    Standard(super::standard::StandardFace),
    Embedded(std::sync::Arc<EmbeddedFont>),
}

impl PrintedFace {
    /// The name a style gives the face: none for the standard sans, which is
    /// what a style without a name is set in.
    fn font_name(&self) -> Option<String> {
        match self {
            PrintedFace::Standard(super::standard::StandardFace::Helvetica) => None,
            PrintedFace::Standard(face) => Some(format!("@{}", face.base_font())),
            PrintedFace::Embedded(font) => Some(format!("+{}", font.key())),
        }
    }
}

/// How a block of recognised words was printed: the face that draws them most
/// as the scan shows them, and how much wider than that face draws them the
/// words' letters ran: below one for type narrower than the face.
#[derive(Debug, Clone)]
struct PrintedType {
    face: PrintedFace,
    stretch: f64,
    /// How much heavier than the face the words were printed: the width, in
    /// points, of the stroke that thickens its letters to the scan's.
    embolden: f64,
}

/// A recognised word, and the pixels of the scan its ink covers: first and last
/// column, then first and last row, as indices into the mask.
type WordInk<'t> = (&'t str, (usize, usize, usize, usize));

/// Measure how the recognised words of `block` were printed.
///
/// The words are drawn in every face a rewrite could set them in: the
/// standard sans, serif and monospace, each regular, bold, leaning and both,
/// then the faces the document and the device set text in by default: at the
/// block's size, and each drawing of a word is stretched onto the scan's own
/// pixels of it. Two things are read off that, apart, so neither can stand in
/// for the other:
///
/// - the shape, letter by letter: each letter of the drawing is laid over the
///   same letter of the scan, box to box, and the two compared once the
///   thinner is thickened to the other, so a face is judged by the shapes of
///   its letters, not by its spacing or by being as heavy as the scan. The
///   middle comparison stands for the face, so one misread letter does not
///   decide it. The family and lean with the best-shaped face win;
/// - the weight: of that family and lean, the face whose strokes run as thick
///   across as the scan's.
///
/// Nothing about a face or a letter is assumed; every face is drawn and
/// compared the same way. `None` when no word can be measured.
fn printed_type(
    page: &PdfCanvasPage,
    block: &super::blocks::PdfTextBlock,
    colors: &ScanColors,
    fonts: &FontSet,
) -> Option<PrintedType> {
    use super::standard::StandardFace;

    let mask = colors.mask.as_ref()?;
    let size = block.font_size;
    let (words, scans) = scanned_words(page, block, mask)?;
    let texts: Vec<&str> = words.iter().map(|(text, _)| *text).collect();
    let scan_width: f64 = words
        .iter()
        .map(|(_, (first, last, _, _))| (last + 1 - first) as f64 * mask.pixel_width)
        .sum();
    let mut scan_runs: Vec<usize> = scans
        .iter()
        .flat_map(|(width, height, cells)| crossing_runs(cells, *width, *height))
        .collect();
    scan_runs.sort_unstable();
    let scan_stroke = *scan_runs.get(scan_runs.len() / 2)?;

    let mut faces: Vec<PrintedFace> = [
        StandardFace::Helvetica,
        StandardFace::HelveticaBold,
        StandardFace::HelveticaOblique,
        StandardFace::HelveticaBoldOblique,
        StandardFace::TimesRoman,
        StandardFace::TimesBold,
        StandardFace::TimesItalic,
        StandardFace::TimesBoldItalic,
        StandardFace::Courier,
        StandardFace::CourierBold,
        StandardFace::CourierOblique,
        StandardFace::CourierBoldOblique,
    ]
    .into_iter()
    .map(PrintedFace::Standard)
    .collect();
    let defaults: Vec<std::sync::Arc<EmbeddedFont>> = fonts
        .default_faces()
        .into_iter()
        .filter(|font| texts.iter().all(|text| font.covers(text)))
        .collect();
    faces.extend(defaults.iter().cloned().map(PrintedFace::Embedded));
    // How far either side may be thickened to meet the other: the difference
    // between the lightest and the heaviest strokes a face comes in.
    let reach = ((0.08 * size / mask.pixel_width).ceil() as usize).clamp(1, 8);
    // The open font library's faces whose letters look more like the scan's
    // than any standard face's do, judged from their pictures, where they have
    // been fetched: drawn and compared in full like the rest, a family and
    // lean at a time.
    let library_faces: Vec<(PrintedFace, String)> = fonts
        .library()
        .map(|library| library_shortlist(library, &texts, &scans, reach, &defaults))
        .unwrap_or_default()
        .into_iter()
        .filter_map(|face| {
            let font = face.font()?;
            let group = format!("library {} {}", face.family, face.italic);
            texts
                .iter()
                .all(|text| font.covers(text))
                .then_some((PrintedFace::Embedded(font), group))
        })
        .collect();

    // A word to a line, three ems apart, on a page as wide as the longest word
    // could run; drawn as finely as the scan's own pixels, and no finer than
    // comparing shapes needs.
    let pitch = 3.0 * size;
    let longest = texts.iter().map(|text| text.chars().count()).max()?;
    let page_width = size * (2.0 + 1.2 * longest as f64);
    let page_height = pitch * (texts.len() + 1) as f64;
    let scale = (1.0 / mask.pixel_width).min(4.0);
    if page_width * scale * page_height * scale > 16_000_000.0 {
        return None;
    }
    struct Measured {
        face: PrintedFace,
        /// The faces of one family and lean share this.
        group: String,
        shape: f64,
        /// How thick its strokes run across, in points, stretched as the
        /// scan's are.
        stroke: f64,
        stretch: f64,
    }
    let mut measured: Vec<Measured> = Vec::new();
    let every = faces.into_iter().map(|face| (face, None)).chain(
        library_faces
            .into_iter()
            .map(|(face, group)| (face, Some(group))),
    );
    for (face, library_group) in every {
        let sample = match &face {
            PrintedFace::Standard(standard) => {
                super::writer::SampleFace::Standard(standard.base_font())
            }
            PrintedFace::Embedded(font) => super::writer::SampleFace::Embedded(font.clone()),
        };
        let Ok(pdf) = super::writer::text_sample_pdf(&texts, sample, size, page_width, pitch)
        else {
            continue;
        };
        let Ok(drawn) = super::raster::render_page(&pdf, 0, scale as f32) else {
            continue;
        };
        let (columns, rows) = (drawn.width as usize, drawn.height as usize);
        if columns == 0 || rows == 0 || drawn.pixels.len() < columns * rows * 4 {
            continue;
        }
        let across = columns as f64 / page_width;
        let down = rows as f64 / page_height;
        // Ink told from the paper as the scan's is: well darker than white,
        // however the drawing stores coverage.
        let inked = |x: usize, y: usize| {
            let at = (y * columns + x) * 4;
            let pixel = &drawn.pixels[at..at + 4];
            let luma = 0.299 * f64::from(pixel[0])
                + 0.587 * f64::from(pixel[1])
                + 0.114 * f64::from(pixel[2]);
            f64::from(pixel[3]) - luma > 60.0
        };
        let mut shapes: Vec<f64> = Vec::new();
        let mut drawn_runs: Vec<usize> = Vec::new();
        let mut width = 0.0;
        let mut every_word = true;
        for (index, (scan_columns, scan_rows, scan_cells)) in scans.iter().enumerate() {
            let baseline = pitch * (index + 1) as f64;
            let top = ((baseline - 1.5 * size) * down).floor().max(0.0) as usize;
            let bottom = (((baseline + 1.5 * size) * down).ceil() as usize).min(rows);
            let ink_columns: Vec<usize> = (0..columns)
                .filter(|&x| (top..bottom).any(|y| inked(x, y)))
                .collect();
            let ink_rows: Vec<usize> = (top..bottom)
                .filter(|&y| ink_columns.iter().any(|&x| inked(x, y)))
                .collect();
            let (Some(&left), Some(&right), Some(&upper), Some(&lower)) = (
                ink_columns.first(),
                ink_columns.last(),
                ink_rows.first(),
                ink_rows.last(),
            ) else {
                every_word = false;
                break;
            };
            width += (right + 1 - left) as f64 / across;
            // The drawing's box stretched onto the scan's, a cell of the scan
            // at a time.
            let drawn_columns = (right + 1 - left) as f64;
            let drawn_rows = (lower + 1 - upper) as f64;
            let mut cells = Vec::with_capacity(scan_columns * scan_rows);
            for row in 0..*scan_rows {
                let y = (upper + ((row as f64 + 0.5) * drawn_rows / *scan_rows as f64) as usize)
                    .min(lower);
                for column in 0..*scan_columns {
                    let x = (left
                        + ((column as f64 + 0.5) * drawn_columns / *scan_columns as f64) as usize)
                        .min(right);
                    cells.push(inked(x, y));
                }
            }
            shapes.extend(letter_overlaps(
                scan_cells,
                &cells,
                *scan_columns,
                *scan_rows,
                reach,
            ));
            drawn_runs.extend(crossing_runs(&cells, *scan_columns, *scan_rows));
        }
        if !every_word || width <= 0.0 || shapes.is_empty() {
            continue;
        }
        shapes.sort_by(f64::total_cmp);
        let shape = shapes[shapes.len() / 2];
        drawn_runs.sort_unstable();
        let Some(&drawn_stroke) = drawn_runs.get(drawn_runs.len() / 2) else {
            continue;
        };
        let stroke = drawn_stroke as f64 * mask.pixel_width;
        let group = library_group.unwrap_or_else(|| match &face {
            PrintedFace::Standard(standard) => format!(
                "standard {} {} {}",
                standard.is_serif(),
                standard.is_fixed_pitch(),
                standard.is_italic()
            ),
            PrintedFace::Embedded(font) => format!("embedded {}", font.key()),
        });
        measured.push(Measured {
            face,
            group,
            shape,
            stroke,
            stretch: scan_width / width,
        });
    }

    // The family and lean drawn most like the scan. Of its faces, the heaviest
    // whose strokes are no thicker than the scan's, thickened by the rest, as
    // a PDF draws text heavier with a stroke round its fill, or, when every
    // face of it is heavier, the lightest as it is. Strokes less than a pixel
    // of the scan apart are one weight.
    let scan_stroke_points = scan_stroke as f64 * mask.pixel_width;
    // A family no lighter than its lightest face.
    let likeness = |candidate: &Measured| {
        let lightest = measured
            .iter()
            .filter(|other| other.group == candidate.group)
            .map(|other| other.stroke)
            .fold(f64::INFINITY, f64::min);
        candidate.shape
            - HEAVIER_THAN_PRINTED
                * heavier_than_printed(lightest, scan_stroke_points, mask.pixel_width)
    };
    let family = &measured
        .iter()
        .max_by(|a, b| likeness(a).total_cmp(&likeness(b)))?
        .group;
    let of_family = || {
        measured
            .iter()
            .filter(move |candidate| &candidate.group == family)
    };
    let (chosen, embolden) = match of_family()
        .filter(|candidate| candidate.stroke <= scan_stroke_points + mask.pixel_width)
        .max_by(|a, b| a.stroke.total_cmp(&b.stroke))
    {
        Some(lighter) => (lighter, scan_stroke_points - lighter.stroke),
        None => (
            of_family().min_by(|a, b| a.stroke.total_cmp(&b.stroke))?,
            0.0,
        ),
    };
    let embolden = if embolden < mask.pixel_width {
        0.0
    } else {
        embolden
    };
    Some(PrintedType {
        face: chosen.face.clone(),
        stretch: (chosen.stretch * 1000.0).round() / 1000.0,
        embolden: (embolden * 100.0).round() / 100.0,
    })
    .filter(|printed| (0.5..=2.0).contains(&printed.stretch))
}

/// A block's recognised words as the scan shows them: the longest few, each
/// with the box of pixels its ink covers and those pixels as a grid of its
/// own. The longest words say the most about a face and cost the least to
/// compare. `None` when no word can be read off the scan.
#[allow(clippy::type_complexity)]
fn scanned_words<'p>(
    page: &'p PdfCanvasPage,
    block: &super::blocks::PdfTextBlock,
    mask: &InkMask,
) -> Option<(Vec<WordInk<'p>>, Vec<(usize, usize, Vec<bool>)>)> {
    let size = block.font_size;
    if !(size.is_finite() && size > 0.0 && mask.pixel_width > 0.0 && mask.pixel_height > 0.0) {
        return None;
    }
    let mut words: Vec<WordInk<'p>> = Vec::new();
    for id in &block.element_ids {
        let Some(word) = page.elements.iter().find(|element| element.id == *id) else {
            continue;
        };
        let text = word.text.as_deref().unwrap_or_default().trim();
        // A recogniser reads almost every word a fraction of a degree off
        // level: the user's certificate's name at 0.22°. Its letters are the
        // same letters until the tilt moves its baseline a tenth of its
        // height from one end to the other; only past that are its pixels
        // not the shapes they are compared with.
        let tilt = normalize_degrees(word.rotation_degrees);
        let tilt = tilt.min(360.0 - tilt);
        let tipped =
            tilt >= 45.0 || word.bounds.width * tilt.to_radians().tan() > 0.1 * word.bounds.height;
        if word.origin != PdfCanvasElementOrigin::Ocr
            || tipped
            || text.is_empty()
            || super::writer::encode_cp1252(text).is_err()
        {
            continue;
        }
        if let Some(ink) = mask.ink_box(word.bounds) {
            words.push((text, ink));
        }
    }
    words.sort_by_key(|(text, _)| std::cmp::Reverse(text.chars().count()));
    words.truncate(4);
    if words.is_empty() {
        return None;
    }
    let scans = words
        .iter()
        .map(|(_, (left, right, top, bottom))| {
            let (width, height) = (right + 1 - left, bottom + 1 - top);
            let cells: Vec<bool> = (0..height)
                .flat_map(|row| {
                    (0..width)
                        .map(move |column| mask.inked[(top + row) * mask.columns + left + column])
                })
                .collect();
            (width, height, cells)
        })
        .collect();
    Some((words, scans))
}

/// `cells` at a `factor`th of their size across and down: a cell is ink where
/// a third of the pixels under it are, so a hairline stays.
fn shrink_cells(
    cells: &[bool],
    width: usize,
    height: usize,
    factor: usize,
) -> (usize, usize, Vec<bool>) {
    let (columns, rows) = (width.div_ceil(factor), height.div_ceil(factor));
    let mut out = Vec::with_capacity(columns * rows);
    for row in 0..rows {
        for column in 0..columns {
            let (mut ink, mut all) = (0usize, 0usize);
            for y in row * factor..((row + 1) * factor).min(height) {
                for x in column * factor..((column + 1) * factor).min(width) {
                    all += 1;
                    ink += usize::from(cells[y * width + x]);
                }
            }
            out.push(all > 0 && ink * 3 >= all);
        }
    }
    (columns, rows, out)
}

/// How many families of the library a scan's words may send for at once.
const SHORTLIST: usize = 3;

/// How much less like a scan a family counts for each time over its lightest
/// face's strokes are heavier than the scan's.
///
/// Type is thickened to meet a heavier scan, never thinned to meet a lighter
/// one, and letter shapes compared with either side thickened to meet the
/// other say nothing about weight: a heavy display face's letters fill the
/// boxes a light sans's do. Without this, a certificate's light sans was
/// retyped in Titan One.
const HEAVIER_THAN_PRINTED: f64 = 0.25;

/// How much heavier than a scan's strokes a face's are, as a share of the
/// scan's: none within `slack` (the grain either is measured at).
fn heavier_than_printed(face: f64, printed: f64, slack: f64) -> f64 {
    (face - printed - slack).max(0.0) / printed.max(slack).max(f64::EPSILON)
}

/// How much better than the best face already to hand a library face's letters
/// must match a scan's to be worth fetching: a face drawn no better than
/// Helvetica is no reason to fetch one.
const SHORTLIST_MARGIN: f64 = 0.02;

/// The library's faces worth fetching to set a scan's words in: of every
/// family and lean whose letters are pictured, the few whose pictures, put
/// together into the scan's words, lie over the scan's own pixels better than
/// those of anything the words can be set in without a fetch: the standard
/// faces, and `defaults`, the faces [`printed_type`] draws them in besides.
/// Each is judged from its pictures by the rule [`printed_type`] then chooses
/// by, so what it would turn down is not fetched. Every weight of each chosen
/// family's lean is named, since which weight the words were printed in is
/// read off the scan only once they are drawn.
fn library_shortlist(
    library: &'static super::library::FontLibrary,
    texts: &[&str],
    scans: &[(usize, usize, Vec<bool>)],
    reach: usize,
    defaults: &[std::sync::Arc<EmbeddedFont>],
) -> Vec<&'static super::library::LibraryFace> {
    use super::library::FaceShapes;
    use super::standard::StandardFace;

    // Compared at the grain of the letter pictures, or a little finer: a
    // scan's pixels past that say nothing the pictures can be matched with,
    // and a large word's cost a great deal (the certificate's name took three
    // seconds at its own 180 pixels a line).
    let grain_rows = 3 * super::library::SIDE;
    let factor = scans
        .iter()
        .map(|(_, rows, _)| rows.div_ceil(grain_rows))
        .max()
        .unwrap_or(1)
        .max(1);
    let shrunk: Vec<(usize, usize, Vec<bool>)>;
    let (scans, reach) = if factor > 1 {
        shrunk = scans
            .iter()
            .map(|(width, height, cells)| shrink_cells(cells, *width, *height, factor))
            .collect();
        (shrunk.as_slice(), reach.div_ceil(factor).max(1))
    } else {
        (scans, reach)
    };

    // How thick the scan's strokes run across.
    let middle = |mut runs: Vec<usize>| {
        runs.sort_unstable();
        runs.get(runs.len() / 2).map(|run| *run as f64)
    };
    let printed = middle(
        scans
            .iter()
            .flat_map(|(width, height, cells)| crossing_runs(cells, *width, *height))
            .collect(),
    );
    // A face's pictures put together into the scan's words: how alike their
    // letters' shapes are, and how thick its strokes run across.
    let measure = |shapes: &FaceShapes| -> Option<(f64, Option<f64>)> {
        if !texts.iter().all(|text| shapes.has_all(text)) {
            return None;
        }
        let mut overlaps: Vec<f64> = Vec::new();
        let mut runs: Vec<usize> = Vec::new();
        for (text, (columns, rows, cells)) in texts.iter().zip(scans) {
            let drawn = shapes.word_cells(text, *columns, *rows)?;
            overlaps.extend(letter_overlaps(cells, &drawn, *columns, *rows, reach));
            runs.extend(crossing_runs(&drawn, *columns, *rows));
        }
        if overlaps.is_empty() {
            return None;
        }
        overlaps.sort_by(f64::total_cmp);
        Some((overlaps[overlaps.len() / 2], middle(runs)))
    };
    // A family and lean as `printed_type` counts it: by its best-shaped face,
    // less the weight its lightest face is heavier than the scan's by more
    // than a pixel of it. A cell of the pictures used to be let off instead,
    // several of the scan's pixels on small type: heavy families passed here
    // that the choice then turned down for their weight, and were fetched for
    // nothing (Press Start 2P for a certificate's light 15-point sans).
    let likeness = |faces: &[(f64, Option<f64>)]| -> Option<f64> {
        let shape = faces.iter().map(|(shape, _)| *shape).reduce(f64::max)?;
        let lightest = faces
            .iter()
            .filter_map(|(_, stroke)| *stroke)
            .reduce(f64::min);
        let heavier = match (lightest, printed) {
            (Some(face), Some(printed)) => heavier_than_printed(face, printed, 1.0),
            _ => 0.0,
        };
        Some(shape - HEAVIER_THAN_PRINTED * heavier)
    };
    // What the words can be set in without a fetch, judged the same way from
    // pictures of their letters, so the two are compared like for like: each
    // standard family and lean in both its weights, and the faces the device
    // and the document offer.
    let standard = [
        [StandardFace::Helvetica, StandardFace::HelveticaBold],
        [
            StandardFace::HelveticaOblique,
            StandardFace::HelveticaBoldOblique,
        ],
        [StandardFace::TimesRoman, StandardFace::TimesBold],
        [StandardFace::TimesItalic, StandardFace::TimesBoldItalic],
        [StandardFace::Courier, StandardFace::CourierBold],
        [
            StandardFace::CourierOblique,
            StandardFace::CourierBoldOblique,
        ],
    ]
    .into_iter()
    .filter_map(|family| {
        let faces: Vec<(f64, Option<f64>)> = family
            .into_iter()
            .filter_map(|face| library.standard_shapes(face.base_font()))
            .filter_map(|shapes| measure(&shapes))
            .collect();
        likeness(&faces)
    })
    .chain(defaults.iter().filter_map(|font| {
        let shapes = library.embedded_shapes(font)?;
        likeness(&[measure(&shapes)?])
    }))
    .fold(0.0_f64, f64::max);

    let mut scored: Vec<(f64, &'static super::library::LibraryFamily, bool)> = Vec::new();
    for family in library.families() {
        for italic in [false, true] {
            let Some(face) = family
                .faces
                .iter()
                .filter(|face| face.italic == italic && library.has_shapes(&face.id))
                .min_by_key(|face| face.weight.abs_diff(400))
            else {
                continue;
            };
            // The face pictured is the lightest of its lean the library
            // carries: the one nearest a regular weight, and none is lighter.
            let Some(value) = library
                .shapes(&face.id)
                .and_then(measure)
                .and_then(|measured| likeness(&[measured]))
            else {
                continue;
            };
            if value > standard + SHORTLIST_MARGIN {
                scored.push((value, family, italic));
            }
        }
    }
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    scored
        .into_iter()
        .take(SHORTLIST)
        .flat_map(|(_, family, italic)| {
            family
                .faces
                .iter()
                .filter(move |face| face.italic == italic)
        })
        .collect()
}

/// How alike the letters of two grids of one size are: each grid is split
/// into letters where a column holds no ink, and with as many letters on each
/// side each letter is laid over its twin, box to box; otherwise the grids are
/// compared whole. Each comparison is [`thickened_overlap`].
fn letter_overlaps(
    scan: &[bool],
    drawing: &[bool],
    width: usize,
    height: usize,
    reach: usize,
) -> Vec<f64> {
    let letters = |cells: &[bool]| -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        let mut start: Option<usize> = None;
        for column in 0..=width {
            let inked = column < width && (0..height).any(|row| cells[row * width + column]);
            match (inked, start) {
                (true, None) => start = Some(column),
                (false, Some(from)) => {
                    out.push((from, column - 1));
                    start = None;
                }
                _ => {}
            }
        }
        out
    };
    let (scan_letters, drawn_letters) = (letters(scan), letters(drawing));
    if scan_letters.is_empty() || scan_letters.len() != drawn_letters.len() {
        return vec![thickened_overlap(scan, drawing, width, height, reach)];
    }
    scan_letters
        .iter()
        .zip(&drawn_letters)
        .filter_map(|(&(scan_left, scan_right), &(drawn_left, drawn_right))| {
            let (scan_cells, columns, rows) =
                letter_cells(scan, width, height, scan_left, scan_right)?;
            let (drawn_cells, drawn_columns, drawn_rows) =
                letter_cells(drawing, width, height, drawn_left, drawn_right)?;
            let stretched: Vec<bool> = (0..rows * columns)
                .map(|cell| {
                    let (row, column) = (cell / columns, cell % columns);
                    let y = (((row as f64 + 0.5) * drawn_rows as f64 / rows as f64) as usize)
                        .min(drawn_rows - 1);
                    let x = (((column as f64 + 0.5) * drawn_columns as f64 / columns as f64)
                        as usize)
                        .min(drawn_columns - 1);
                    drawn_cells[y * drawn_columns + x]
                })
                .collect();
            Some(thickened_overlap(
                &scan_cells,
                &stretched,
                columns,
                rows,
                reach,
            ))
        })
        .collect()
}

/// The cells of one letter, columns `left` to `right` of a grid, cropped to
/// the rows its ink reaches, with the crop's width and height.
fn letter_cells(
    cells: &[bool],
    width: usize,
    height: usize,
    left: usize,
    right: usize,
) -> Option<(Vec<bool>, usize, usize)> {
    let inked_row = |row: usize| (left..=right).any(|column| cells[row * width + column]);
    let top = (0..height).find(|row| inked_row(*row))?;
    let bottom = (0..height).rev().find(|row| inked_row(*row))?;
    let crop = (top..=bottom)
        .flat_map(|row| (left..=right).map(move |column| cells[row * width + column]))
        .collect();
    Some((crop, right + 1 - left, bottom + 1 - top))
}

/// The best overlap of two grids of one size: cells both cover, for cells
/// either covers, with either side thickened by up to `reach` cells.
fn thickened_overlap(
    first: &[bool],
    second: &[bool],
    width: usize,
    height: usize,
    reach: usize,
) -> f64 {
    let over = |thin: &[bool], thick: &[bool]| {
        let distances = ink_distances(thick, width, height);
        let mut counts = vec![(0usize, 0usize); reach + 1];
        for (cell, distance) in distances.iter().enumerate() {
            if let Some(entry) = counts.get_mut(*distance) {
                if thin[cell] {
                    entry.0 += 1;
                } else {
                    entry.1 += 1;
                }
            }
        }
        // Within each thickening: the cells both cover, and the thin side's
        // own ink with the thickened side's cells outside it.
        let mut both = 0usize;
        let mut either = thin.iter().filter(|cell| **cell).count();
        counts.iter().fold(0.0f64, |best, (covered, uncovered)| {
            both += covered;
            either += uncovered;
            if either > 0 {
                best.max(both as f64 / either as f64)
            } else {
                best
            }
        })
    };
    over(first, second).max(over(second, first))
}

/// For each cell of a grid, how many cells away the nearest inked one is:
/// counting a diagonal step as one: capped a little past any thickening
/// compared.
fn ink_distances(cells: &[bool], width: usize, height: usize) -> Vec<usize> {
    const FAR: usize = 64;
    let mut distances: Vec<usize> = cells
        .iter()
        .map(|cell| if *cell { 0 } else { FAR })
        .collect();
    let at = |column: usize, row: usize| row * width + column;
    for row in 0..height {
        for column in 0..width {
            let mut nearest = distances[at(column, row)];
            if row > 0 {
                nearest = nearest.min(distances[at(column, row - 1)] + 1);
                if column > 0 {
                    nearest = nearest.min(distances[at(column - 1, row - 1)] + 1);
                }
                if column + 1 < width {
                    nearest = nearest.min(distances[at(column + 1, row - 1)] + 1);
                }
            }
            if column > 0 {
                nearest = nearest.min(distances[at(column - 1, row)] + 1);
            }
            distances[at(column, row)] = nearest.min(FAR);
        }
    }
    for row in (0..height).rev() {
        for column in (0..width).rev() {
            let mut nearest = distances[at(column, row)];
            if row + 1 < height {
                nearest = nearest.min(distances[at(column, row + 1)] + 1);
                if column > 0 {
                    nearest = nearest.min(distances[at(column - 1, row + 1)] + 1);
                }
                if column + 1 < width {
                    nearest = nearest.min(distances[at(column + 1, row + 1)] + 1);
                }
            }
            if column + 1 < width {
                nearest = nearest.min(distances[at(column + 1, row)] + 1);
            }
            distances[at(column, row)] = nearest.min(FAR);
        }
    }
    distances
}

/// The lengths of the runs of ink met crossing a grid row by row, in cells.
fn crossing_runs(cells: &[bool], width: usize, height: usize) -> Vec<usize> {
    let mut runs = Vec::new();
    for row in 0..height {
        let mut run = 0usize;
        for column in 0..width {
            if cells[row * width + column] {
                run += 1;
            } else if run > 0 {
                runs.push(run);
                run = 0;
            }
        }
        if run > 0 {
            runs.push(run);
        }
    }
    runs
}

/// A line drawn with recognised words: an underline, or a line struck
/// through them: where its top runs from their baseline, downwards positive,
/// and how thick it is, in page points.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Rule {
    offset: f64,
    thickness: f64,
    /// Where it ends on the right, on the scan: a line drawn on from it starts
    /// there. Minus infinity for one an earlier rewrite drew, which has no
    /// line on the scan to meet.
    right: f64,
}

/// The lines drawn with a block's first line of recognised words, as the scan
/// shows them: each a thin band of rows, from above the words' middle to below
/// their baseline, where a single run of ink crosses most of the words' width
/// without reaching far past it, and with more of the words' ink above or
/// below it than the band itself. The bar of an E or an H, a descender, a row
/// of dashes, or a rule across the whole page is not one.
fn printed_rules(block: &super::blocks::PdfTextBlock, colors: &ScanColors) -> Vec<Rule> {
    let (Some(mask), Some(line)) = (colors.mask.as_ref(), block.lines.first()) else {
        return Vec::new();
    };
    let size = block.font_size.max(0.1);
    let Some((ink_left, ink_right)) = mask.ink_across(line.bounds) else {
        return Vec::new();
    };
    let ink_width = ink_right - ink_left;
    let Some((_, _, ink_top, ink_bottom)) = mask.ink_box(line.bounds) else {
        return Vec::new();
    };
    let ink_height = (ink_bottom + 1 - ink_top) as f64 * mask.pixel_height;
    let search = PdfCanvasBounds {
        left: ink_left - size,
        top: line.baseline - 0.8 * size,
        width: ink_width + 2.0 * size,
        height: 1.2 * size,
    };
    let Some((first, last, top, bottom)) = mask.span(search).filter(|_| ink_width > 0.0) else {
        return Vec::new();
    };
    // Where the longest run of ink across a row runs, when it crosses most
    // of the words' width without reaching far past it.
    let crossing = |row: usize| -> Option<(f64, f64)> {
        let (mut longest, mut longest_start) = (0usize, 0usize);
        let mut start: Option<usize> = None;
        for column in first..=last + 1 {
            let inked = column <= last && mask.inked[row * mask.columns + column];
            match (inked, start) {
                (true, None) => start = Some(column),
                (false, Some(from)) => {
                    if column - from > longest {
                        (longest, longest_start) = (column - from, from);
                    }
                    start = None;
                }
                _ => {}
            }
        }
        let from = mask.left + longest_start as f64 * mask.pixel_width;
        let to = from + longest as f64 * mask.pixel_width;
        (to - from >= 0.8 * ink_width
            && from >= ink_left - 0.5 * size
            && to <= ink_right + 0.5 * size)
            .then_some((from, to))
    };
    let crossed: Vec<bool> = (top..=bottom).map(|row| crossing(row).is_some()).collect();
    let mut rules = Vec::new();
    let mut row = 0;
    while row < crossed.len() {
        if !crossed[row] {
            row += 1;
            continue;
        }
        let start = row;
        while row < crossed.len() && crossed[row] {
            row += 1;
        }
        // A band the edge of the rows searched cuts runs on past it. The
        // certificate's rule under its name sits just below them, and was
        // measured one row thick: the line drawn on from it came out thinner.
        let (mut upper, mut lower) = (top + start, top + row);
        if start == 0 {
            while upper > 0 && crossing(upper - 1).is_some() {
                upper -= 1;
            }
        }
        if row == crossed.len() {
            while lower < mask.rows && crossing(lower).is_some() {
                lower += 1;
            }
        }
        let thickness = (lower - upper) as f64 * mask.pixel_height;
        if thickness <= 0.15 * size && ink_height >= 3.0 * thickness {
            rules.push(Rule {
                offset: mask.top + upper as f64 * mask.pixel_height - line.baseline,
                thickness,
                right: (upper..lower)
                    .filter_map(crossing)
                    .map(|(_, to)| to)
                    .fold(f64::NEG_INFINITY, f64::max),
            });
        }
    }
    rules
}

/// How much wider than its face draws it a run is set: condensed type, or
/// type an earlier rewrite matched to a narrow scan, stays as narrow when it is
/// set again. A file's run says so in its text state; a run a rewrite set
/// records the stretch it was set with. A stretch no one would set on purpose
/// is a producer's rounding, and reads as none.
fn set_run_stretch(element: &PdfCanvasElement) -> f64 {
    let stretch = element.text_style.horizontal_scale;
    if !stretch.is_finite() || (stretch - 1.0).abs() < 0.015 || !(0.25..=4.0).contains(&stretch) {
        1.0
    } else {
        stretch
    }
}

/// What of a scanned block a retype leaves as it is.
struct KeptPrefix {
    /// How many characters of the new text are kept.
    chars: usize,
    /// Words kept whole, each with the block line it is on.
    whole: Vec<(u32, usize)>,
    /// A recognised word kept in part.
    part: Option<KeptPart>,
    /// Where the new text starts on `line`: straight after the kept pixels.
    edge: f64,
    /// Where what is removed from `line` starts: where its pixels start, and
    /// never into the kept ones.
    cover_from: f64,
    /// The block line the kept start ends on, and its baseline.
    line: usize,
    baseline: f64,
    /// Whether the kept start ends with a line break, so the new text starts
    /// a line of its own.
    fresh_line: bool,
    /// Lines up to and including `line` that open after an explicit break.
    breaks: Vec<u32>,
    /// Whether anything on `line` after the kept start is removed.
    removes_on_line: bool,
    /// The last word kept whole: where its ink ends, and whether the kept
    /// start ends in the space after it.
    last_word: Option<(u32, f64, bool)>,
}

/// A recognised word kept in part: its first characters, over its pixels up
/// to where its letters part after them.
struct KeptPart {
    id: u32,
    text: String,
    bounds: PdfCanvasBounds,
    line: usize,
}

/// The start of a scanned block that a retype leaves unchanged.
///
/// The characters the old and new text begin with in common are kept as far as
/// the scan allows: words they cover whole stay as they are, and a recognised
/// word they cover in part is cut where the scan shows its letters part after
/// them: found by counting the gaps between its letters, or failing that the
/// gap nearest to where a sans face would end them. A word with no such gap is
/// redrawn whole. `None` when nothing is kept.
fn kept_scan_prefix(
    page: &PdfCanvasPage,
    block: &super::blocks::PdfTextBlock,
    new_text: &str,
    colors: &ScanColors,
) -> Option<KeptPrefix> {
    use super::standard::StandardFace;

    let old: Vec<char> = block.text.chars().collect();
    let new: Vec<char> = new_text.chars().collect();
    // Right-to-left text is kept in reading order, not the order it is drawn
    // in, so its start is not where its pixels start.
    if old == new
        || block.char_elements.len() != old.len()
        || super::bidi::has_rtl(&block.text)
        || super::bidi::has_rtl(new_text)
    {
        return None;
    }
    let mut shared = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    if shared == 0 {
        return None;
    }
    let element = |id: u32| page.elements.iter().find(|element| element.id == id);
    let line_of = |id: u32| {
        block
            .lines
            .iter()
            .position(|line| line.element_ids.contains(&id))
    };
    let own_text = |id: u32| -> Vec<char> {
        element(id)
            .and_then(|element| element.text.as_deref())
            .unwrap_or_default()
            .chars()
            .collect()
    };

    // The shared start run by run, in reading order, with how many of each
    // run's own characters it covers. A space the layout implied between runs,
    // or a line break, is in no run's text and covers nothing.
    let mut covered: Vec<(u32, usize)> = Vec::new();
    for (index, character) in old.iter().enumerate().take(shared) {
        let id = block.char_elements[index];
        if covered.last().is_none_or(|(last, _)| *last != id) {
            if covered.iter().any(|(known, _)| *known == id) {
                return None;
            }
            covered.push((id, 0));
        }
        let text = own_text(id);
        let entry = covered.last_mut()?;
        if text.get(entry.1) == Some(character) {
            entry.1 += 1;
        }
    }

    let mut whole: Vec<(u32, usize)> = Vec::new();
    let mut part: Option<(u32, usize)> = None;
    for (position, (id, count)) in covered.iter().copied().enumerate() {
        let length = own_text(id).len();
        if count == length && length > 0 {
            whole.push((id, line_of(id)?));
        } else if position + 1 == covered.len() {
            // Only the run the shared start ends in can be cut short, and only
            // a recognised word has pixels to cut.
            if count > 0 && element(id)?.origin == PdfCanvasElementOrigin::Ocr {
                part = Some((id, count));
            } else {
                shared = block.char_elements.iter().position(|known| *known == id)?;
            }
        } else {
            return None;
        }
    }

    let mut kept_part: Option<KeptPart> = None;
    let mut cut_at: Option<f64> = None;
    if let Some((id, count)) = part {
        let run = element(id)?;
        let text = own_text(id);
        let letters = text.iter().filter(|c| !c.is_whitespace()).count();
        let kept_letters = text[..count].iter().filter(|c| !c.is_whitespace()).count();
        let gaps = colors
            .mask
            .as_ref()
            .map(|mask| mask.gaps(run.bounds))
            .unwrap_or_default();
        let cut = if kept_letters == 0 {
            None
        } else if gaps.len() + 1 == letters {
            // One gap between each two letters: the cut is simply after the
            // last kept one.
            gaps.get(kept_letters - 1).copied()
        } else {
            // Letters that touch, or break apart: where a sans face would end
            // the kept characters, moved to the nearest gap within a letter.
            let widths: Vec<Option<f64>> = text
                .iter()
                .map(|character| {
                    super::writer::encode_cp1252(&character.to_string())
                        .ok()
                        .and_then(|bytes| bytes.first().copied())
                        .map(|code| StandardFace::Helvetica.width(u32::from(code)))
                })
                .collect();
            let known: Vec<f64> = widths.iter().flatten().copied().collect();
            let typical = if known.is_empty() {
                1.0
            } else {
                known.iter().sum::<f64>() / known.len() as f64
            };
            let width_of = |range: &[Option<f64>]| -> f64 {
                range.iter().map(|width| width.unwrap_or(typical)).sum()
            };
            let estimate = run.bounds.left
                + run.bounds.width * width_of(&widths[..count]) / width_of(&widths).max(1e-6);
            let reach = run.bounds.width / letters.max(1) as f64 * 0.6;
            gaps.iter()
                .copied()
                .filter(|(from, to)| ((from + to) / 2.0 - estimate).abs() <= reach)
                .min_by(|a, b| {
                    ((a.0 + a.1) / 2.0 - estimate)
                        .abs()
                        .total_cmp(&((b.0 + b.1) / 2.0 - estimate).abs())
                })
        };
        match cut {
            Some((from, to)) => {
                let middle = (from + to) / 2.0;
                cut_at = Some(middle);
                kept_part = Some(KeptPart {
                    id,
                    text: text[..count].iter().collect(),
                    bounds: PdfCanvasBounds {
                        left: run.bounds.left,
                        top: run.bounds.top,
                        width: (middle - run.bounds.left).max(0.01),
                        height: run.bounds.height,
                    },
                    line: line_of(id)?,
                });
            }
            None => {
                shared = block.char_elements.iter().position(|known| *known == id)?;
            }
        }
    }
    if shared == 0 || (whole.is_empty() && kept_part.is_none()) {
        return None;
    }

    // Runs on a line that are not kept whole.
    let removed_on = |line: usize| -> Vec<&PdfCanvasElement> {
        block
            .lines
            .get(line)
            .map(|line| {
                line.element_ids
                    .iter()
                    .filter(|id| !whole.iter().any(|(kept, _)| kept == *id))
                    .filter_map(|id| element(*id))
                    .collect()
            })
            .unwrap_or_default()
    };
    let (mut line, mut edge, mut cover_from, last_word) = match (&kept_part, cut_at) {
        (Some(kept), Some(middle)) => (kept.line, middle, middle, None),
        _ => {
            let (last, line) = *whole.last()?;
            let run = element(last)?;
            // Only a recognised word's pixels are its own; under text a retype
            // set lie pixels already covered.
            let mask = colors
                .mask
                .as_ref()
                .filter(|_| run.origin == PdfCanvasElementOrigin::Ocr);
            let kept_end = mask
                .and_then(|mask| mask.ink_across(run.bounds))
                .map_or(run.bounds.right(), |(_, end)| end);
            // The scan's own spacing: the middle width of the gaps between the
            // letters of the words kept on the line, half of it each side of a
            // new letter. A word of one letter has no gaps of its own.
            let mut spacings: Vec<f64> = whole
                .iter()
                .filter(|(_, on)| *on == line)
                .filter_map(|(id, _)| element(*id))
                .filter(|word| word.origin == PdfCanvasElementOrigin::Ocr)
                .flat_map(|word| {
                    colors
                        .mask
                        .as_ref()
                        .map(|mask| mask.gaps(word.bounds))
                        .unwrap_or_default()
                })
                .map(|(from, to)| to - from)
                .collect();
            spacings.sort_by(f64::total_cmp);
            let spacing = spacings.get(spacings.len() / 2).copied().unwrap_or(0.0);
            let next = removed_on(line)
                .into_iter()
                .filter(|other| other.bounds.left >= run.bounds.left)
                .min_by(|a, b| a.bounds.left.total_cmp(&b.bounds.left));
            let ends_in_space = old[shared - 1].is_whitespace();
            let edge = match next {
                // Where the next word began, so the new text starts there.
                Some(next) if ends_in_space => next.bounds.left.max(kept_end),
                None if ends_in_space => {
                    kept_end
                        + spacing / 2.0
                        + StandardFace::Helvetica.width(32) / 1000.0 * block.font_size
                }
                _ => kept_end + spacing / 2.0,
            };
            let next_ink = next.map(|next| {
                colors
                    .mask
                    .as_ref()
                    .and_then(|mask| mask.ink_across(next.bounds))
                    .map_or(next.bounds.left, |(start, _)| start.min(next.bounds.left))
            });
            let cover_from = next_ink.unwrap_or(edge).min(edge).max(kept_end);
            (
                line,
                edge,
                cover_from,
                Some((last, kept_end, ends_in_space)),
            )
        }
    };
    let mut baseline = block.lines.get(line)?.baseline;

    // Lines up to the kept one that open after an explicit break.
    let opens_after_break = |number: usize| {
        block
            .lines
            .get(number)
            .and_then(|line| line.element_ids.first())
            .and_then(|first| block.char_elements.iter().position(|id| id == first))
            .is_some_and(|at| at > 0 && old[at - 1] == '\n')
    };
    let mut breaks: Vec<u32> = (1..=line)
        .filter(|number| opens_after_break(*number))
        .map(|number| number as u32)
        .collect();
    let mut removes_on_line = kept_part.is_some() || !removed_on(line).is_empty();
    // A kept start ending in a line break: the new text starts the next line.
    let fresh_line = old[shared - 1] == '\n';
    if fresh_line {
        line += 1;
        edge = block.bounds.left;
        cover_from = block.bounds.left;
        baseline = block
            .lines
            .get(line)
            .map_or(baseline + block.line_height, |next| next.baseline);
        breaks.push(line as u32);
        removes_on_line = line < block.lines.len();
    }

    Some(KeptPrefix {
        chars: shared,
        whole,
        part: kept_part,
        edge,
        cover_from,
        line,
        baseline,
        fresh_line,
        breaks,
        removes_on_line,
        last_word,
    })
}

/// How far a block set against the right may grow to the left: to the page's
/// own margin, or to the text before it on its row, whichever comes first.
fn room_to_the_left(
    page: &PdfCanvasPage,
    block: &super::blocks::PdfTextBlock,
    blocks: &[super::blocks::PdfTextBlock],
) -> f64 {
    let margin = blocks
        .iter()
        .map(|other| other.bounds.left)
        .fold(page.width, f64::min)
        .clamp(18.0, (page.width / 4.0).max(18.0));
    let mut left = margin;
    for other in blocks {
        if other.id == block.id {
            continue;
        }
        let same_row =
            other.bounds.top < block.bounds.bottom() && other.bounds.bottom() > block.bounds.top;
        if same_row && other.bounds.right() <= block.bounds.left + 0.5 {
            left = left.max(other.bounds.right() + 2.0);
        }
    }
    for (_, right) in obstacles_beside(page, block) {
        if right <= block.bounds.left + 0.5 {
            left = left.max(right + 2.0);
        }
    }
    (block.bounds.right() - left).max(block.bounds.width)
}

/// Everything that differs between the runs a block rewrite creates.
struct BlockTextElement {
    id: u32,
    page_index: u32,
    text: String,
    font_name: Option<String>,
    font_size: f64,
    color: Option<PdfCanvasColor>,
    bounds: PdfCanvasBounds,
    z_index: i32,
    block: u32,
    line: u32,
    word: u32,
    skew: f64,
    embolden: f64,
    text_style: PdfTextRunStyle,
}

/// A line drawn with a block's text, an underline, a line through it, as a
/// filled rectangle tagged with nothing yet; the rewrite gives it its block.
///
/// A path rather than a picture: it stays sharp at any zoom, and a file that
/// is saved and opened again reads it as the line under its words it is.
fn rule_element(
    id: u32,
    page_index: u32,
    bounds: PdfCanvasBounds,
    color: PdfCanvasColor,
    z_index: i32,
) -> PdfCanvasElement {
    let corners = [
        (bounds.left, bounds.top),
        (bounds.right(), bounds.top),
        (bounds.right(), bounds.bottom()),
        (bounds.left, bounds.bottom()),
    ];
    let mut element = block_text_element(BlockTextElement {
        id,
        page_index,
        text: String::new(),
        font_name: None,
        font_size: bounds.height,
        color: None,
        bounds,
        z_index,
        block: 0,
        line: 0,
        word: 0,
        skew: 0.0,
        embolden: 0.0,
        text_style: PdfTextRunStyle::default(),
    });
    element.kind = PdfCanvasElementKind::VectorPath;
    element.text = None;
    element.font_size = None;
    element.block_index = None;
    element.line_index = None;
    element.word_index = None;
    element.path_points = corners
        .iter()
        .map(|(x, y)| PdfCanvasPoint { x: *x, y: *y })
        .collect();
    element.path_paint = Some(PdfCanvasPathPaint {
        fill: Some(color),
        stroke: None,
        line_width: 0.0,
    });
    element
}

/// How far apart each run's letters are set, beyond what its own text state
/// says: the even gap a producer placed each letter of a word with.
///
/// Measured over every pair of letters of one word that share a font and a
/// size, and read as the middle of those gaps, so a pair a producer kerned
/// closer does not count, and neither does a single odd gap. A style with
/// fewer than two such pairs says nothing.
fn measured_letter_gaps(
    page: &PdfCanvasPage,
    block: &super::blocks::PdfTextBlock,
) -> HashMap<u32, f64> {
    let element = |id: u32| page.elements.iter().find(|element| element.id == id);
    let style_of = |element: &PdfCanvasElement| {
        (
            super::blocks::font_identity(element),
            (super::blocks::run_size(element) * 10.0).round() as i64,
        )
    };
    let mut gaps: HashMap<(Option<String>, i64), Vec<f64>> = HashMap::new();
    for line in &block.lines {
        for (first, second, gap) in &line.joins {
            let (Some(first), Some(second)) = (element(*first), element(*second)) else {
                continue;
            };
            if style_of(first) != style_of(second) {
                continue;
            }
            gaps.entry(style_of(first)).or_default().push(*gap);
        }
    }
    let spacing: HashMap<(Option<String>, i64), f64> = gaps
        .into_iter()
        .filter(|(_, gaps)| gaps.len() >= 2)
        .filter_map(|((font, size), mut gaps)| {
            gaps.sort_by(f64::total_cmp);
            let gap = gaps[gaps.len() / 2];
            let em = size as f64 / 10.0;
            tracking_is_real(gap, &gaps, em).then_some(((font, size), gap))
        })
        .collect();
    block
        .element_ids
        .iter()
        .filter_map(|id| {
            let element = element(*id)?;
            let gap = *spacing.get(&style_of(element))?;
            Some((*id, gap))
        })
        .collect()
}

/// Whether the middle gap `gap` of a style's letter pairs is tracking the
/// producer set, rather than noise in how the positions were written.
///
/// A gap of a hundredth of an em or more always is. A smaller one is kept when
/// it is beyond what the width tables can resolve: they give advances in whole
/// thousandths of an em, so less than one and a half of those is within their
/// rounding, and the pairs agree on it: most of them lie within half the gap
/// of it. Positions rounded as they were written scatter around nothing and
/// fail that; a producer's even tracking of a few thousandths passes, and it
/// matters, because it is spent on every letter: three thousandths of an em
/// across a line of thirty letters moves its last word by a whole point.
fn tracking_is_real(gap: f64, gaps: &[f64], em: f64) -> bool {
    if em <= 0.0 || !gap.is_finite() {
        return false;
    }
    if gap.abs() >= 0.01 * em {
        return true;
    }
    if gap.abs() < 0.0015 * em {
        return false;
    }
    let agreeing = gaps
        .iter()
        .filter(|other| (**other - gap).abs() <= gap.abs() / 2.0)
        .count();
    agreeing * 4 >= gaps.len() * 3
}

/// The lines drawn with a block's runs: underlines and lines through them,
/// and the page objects that draw those lines.
///
/// A line belongs to text when it is thin and level, sits where an underline
/// or a strike sits against a line of the block: from just above the
/// baseline to a third of an em below it, or around the middle of the lower
/// case, and runs under words without running far past them. A rule that
/// starts after a heading ends, a border round a cell, or a line across the
/// column is none of those. Each run the line runs under carries it; a run it
/// misses does not.
#[allow(clippy::type_complexity)]
fn lines_drawn_with(
    page: &PdfCanvasPage,
    block: &super::blocks::PdfTextBlock,
) -> (
    HashMap<u32, (Option<PdfTextLine>, Option<PdfTextLine>)>,
    Vec<u32>,
) {
    let mut carried: HashMap<u32, (Option<PdfTextLine>, Option<PdfTextLine>)> = HashMap::new();
    let mut sources = Vec::new();
    let candidates: Vec<&PdfCanvasElement> = page
        .elements
        .iter()
        .filter(|element| {
            element.kind == PdfCanvasElementKind::VectorPath
                && !element.locked
                && element.ink.is_none()
                && element.path_paint.is_some()
                && element.rotation_degrees.abs() < 0.01
                && element.bounds.width > 2.0 * element.bounds.height
        })
        .collect();
    if candidates.is_empty() {
        return (carried, sources);
    }
    for line in &block.lines {
        let runs: Vec<&PdfCanvasElement> = line
            .element_ids
            .iter()
            .filter_map(|id| page.elements.iter().find(|element| element.id == *id))
            .filter(|element| {
                element
                    .text
                    .as_deref()
                    .is_some_and(|text| !text.trim().is_empty())
            })
            .collect();
        let Some(size) = runs
            .iter()
            .map(|run| super::blocks::run_size(run))
            .max_by(f64::total_cmp)
        else {
            continue;
        };
        for candidate in &candidates {
            let bounds = candidate.bounds;
            let paint = candidate.path_paint.as_ref().expect("filtered on paint");
            // A stroked path is as thick as its pen; a filled one as its box.
            let thickness = if paint.fill.is_none() && paint.stroke.is_some() {
                paint.line_width.max(bounds.height)
            } else {
                bounds.height
            };
            if thickness > 0.2 * size || thickness <= 0.0 {
                continue;
            }
            let centre = bounds.top + bounds.height / 2.0;
            let offset = centre - line.baseline;
            let under = (-0.05 * size..=0.35 * size).contains(&offset);
            let through = (-0.45 * size..=-0.12 * size).contains(&offset);
            if !under && !through {
                continue;
            }
            // The runs whose middle the line passes under.
            let covered: Vec<&&PdfCanvasElement> = runs
                .iter()
                .filter(|run| {
                    let middle = run.bounds.left + run.bounds.width / 2.0;
                    middle >= bounds.left && middle <= bounds.right()
                })
                .collect();
            let (Some(first), Some(last)) = (covered.first(), covered.last()) else {
                continue;
            };
            // Not far past the words it marks, either way.
            let slack = 0.6 * size;
            if bounds.left < first.bounds.left - slack
                || bounds.right() > last.bounds.right() + slack
            {
                continue;
            }
            let rule = PdfTextLine {
                offset: (offset * 100.0).round() / 100.0,
                thickness: (thickness * 100.0).round() / 100.0,
                color: paint.fill.or(paint.stroke),
            };
            for run in covered {
                let entry = carried.entry(run.id).or_insert((None, None));
                if under {
                    entry.0 = Some(rule.clone());
                } else {
                    entry.1 = Some(rule.clone());
                }
            }
            if !sources.contains(&candidate.id) {
                sources.push(candidate.id);
            }
        }
    }
    (carried, sources)
}

fn block_text_element(spec: BlockTextElement) -> PdfCanvasElement {
    PdfCanvasElement {
        id: spec.id,
        page_index: spec.page_index,
        kind: PdfCanvasElementKind::Text,
        origin: PdfCanvasElementOrigin::User,
        bounds: spec.bounds,
        rotation_degrees: 0.0,
        z_index: spec.z_index,
        locked: false,
        group_id: None,
        decoration_kind: None,
        underlay: false,
        text: Some(spec.text),
        text_prefix: String::new(),
        text_suffix: String::new(),
        font_name: spec.font_name,
        font_size: Some(spec.font_size),
        color: spec.color,
        invisible: false,
        confidence: None,
        language: None,
        block_index: Some(spec.block),
        line_index: Some(spec.line),
        word_index: Some(spec.word),
        resource_name: None,
        annotation_kind: None,
        link_target: None,
        link_target_modified: false,
        annotation: None,
        annotation_index: None,
        reply_to: None,
        source_style: None,
        source_annotation: None,
        image: None,
        image_crop: None,
        image_mask: None,
        opacity: 1.0,
        blend_mode: PdfCanvasBlendMode::Normal,
        ink: None,
        inline_image: None,
        source_axis_aligned: true,
        source_quad: None,
        layer_ids: Vec::new(),
        layer_name: None,
        layer_hidden: false,
        path_points: Vec::new(),
        path_paint: None,
        clip_points: Vec::new(),
        clip_bounds: None,
        source_operation: None,
        source_string: None,
        source_stream: None,
        skew: spec.skew,
        embolden: spec.embolden,
        text_style: spec.text_style,
    }
}

fn validate_canvas_text(text: &str) -> Result<()> {
    if text
        .chars()
        .any(|character| character == '\n' || character == '\r' || character.is_control())
    {
        return Err(CoreError::Decode(
            "one positioned PDF text object cannot contain line breaks or control characters; create one object per displayed line"
                .to_string(),
        ));
    }
    if text.encode_utf16().count() > MAX_ELEMENT_TEXT_UTF16 {
        return Err(CoreError::Decode(
            "PDF canvas text object is too large".to_string(),
        ));
    }
    Ok(())
}

fn validate_color(color: PdfCanvasColor) -> Result<()> {
    if [color.red, color.green, color.blue]
        .iter()
        .any(|value| !value.is_finite() || !(0.0..=1.0).contains(value))
    {
        return Err(CoreError::Decode(
            "PDF colour components must be finite numbers from 0 through 1".to_string(),
        ));
    }
    Ok(())
}

fn validate_opacity(opacity: f64, subject: &str) -> Result<()> {
    if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
        return Err(CoreError::Decode(format!(
            "PDF {subject} opacity must be from 0 through 1"
        )));
    }
    Ok(())
}

fn validate_document_text_style(font_size: f64, color: PdfCanvasColor, opacity: f64) -> Result<()> {
    if !font_size.is_finite() || !(0.1..=10_000.0).contains(&font_size) {
        return Err(CoreError::Decode(
            "PDF document text size must be between 0.1 and 10000 points".to_string(),
        ));
    }
    validate_color(color)?;
    validate_opacity(opacity, "document text")
}

fn validate_page_label_geometry(
    canvas: &PdfCanvas,
    pages: &[u32],
    font_size: f64,
    margin: f64,
) -> Result<()> {
    for page_index in pages {
        let page = canvas.page(*page_index)?;
        if margin * 2.0 >= page.width || margin * 2.0 + font_size * 1.25 >= page.height {
            return Err(CoreError::Decode(format!(
                "the requested label margin and font do not fit page {}",
                page_index + 1
            )));
        }
    }
    Ok(())
}

fn header_footer_bounds(
    page: &PdfCanvasPage,
    font_size: f64,
    margin: f64,
    header: bool,
    column: usize,
) -> PdfCanvasBounds {
    let width = (page.width - margin * 2.0) / 3.0;
    let height = font_size * 1.25;
    PdfCanvasBounds {
        left: margin + width * column.min(2) as f64,
        top: if header {
            margin
        } else {
            page.height - margin - height
        },
        width,
        height,
    }
}

fn page_label_bounds(
    page: &PdfCanvasPage,
    font_size: f64,
    margin: f64,
    position: PdfPageTextPosition,
) -> PdfCanvasBounds {
    let width = (page.width - margin * 2.0) / 3.0;
    let height = font_size * 1.25;
    let column = match position {
        PdfPageTextPosition::TopLeft
        | PdfPageTextPosition::CenterLeft
        | PdfPageTextPosition::BottomLeft => 0,
        PdfPageTextPosition::TopCenter
        | PdfPageTextPosition::Center
        | PdfPageTextPosition::BottomCenter => 1,
        PdfPageTextPosition::TopRight
        | PdfPageTextPosition::CenterRight
        | PdfPageTextPosition::BottomRight => 2,
    };
    let top = match position {
        PdfPageTextPosition::TopLeft
        | PdfPageTextPosition::TopCenter
        | PdfPageTextPosition::TopRight => margin,
        PdfPageTextPosition::CenterLeft
        | PdfPageTextPosition::Center
        | PdfPageTextPosition::CenterRight => (page.height - height) * 0.5,
        PdfPageTextPosition::BottomLeft
        | PdfPageTextPosition::BottomCenter
        | PdfPageTextPosition::BottomRight => page.height - margin - height,
    };
    PdfCanvasBounds {
        left: margin + width * column as f64,
        top,
        width,
        height,
    }
}

fn expand_page_template(template: &str, page_index: u32, page_count: u32) -> String {
    template
        .replace("{page}", &(page_index + 1).to_string())
        .replace("{pages}", &page_count.to_string())
}

fn validate_link_url(url: &str) -> Result<()> {
    if url.is_empty() || url.len() > 8_192 {
        return Err(CoreError::Decode(
            "a PDF link URL must be between 1 and 8192 bytes".to_string(),
        ));
    }
    if !url.is_ascii()
        || url
            .bytes()
            .any(|byte| byte.is_ascii_control() || byte.is_ascii_whitespace())
    {
        return Err(CoreError::Decode(
            "a PDF link URL must be ASCII with spaces and non-ASCII characters percent-encoded"
                .to_string(),
        ));
    }
    let Some((scheme, _)) = url.split_once(':') else {
        return Err(CoreError::Decode(
            "a PDF link URL must be absolute and include a scheme such as https:".to_string(),
        ));
    };
    if scheme.is_empty()
        || !scheme.as_bytes()[0].is_ascii_alphabetic()
        || !scheme
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.'))
    {
        return Err(CoreError::Decode(
            "a PDF link URL has an invalid scheme".to_string(),
        ));
    }
    Ok(())
}

fn validate_destination_name(name: &str) -> Result<()> {
    if name.is_empty() || name.encode_utf16().count() > 1_024 || name.contains('\0') {
        return Err(CoreError::Decode(
            "a PDF destination name must be between 1 and 1024 UTF-16 code units and contain no null character"
                .to_string(),
        ));
    }
    Ok(())
}

fn remap_page_links(pages: &mut [PdfCanvasPage], map: impl Fn(u32) -> u32) {
    for element in pages.iter_mut().flat_map(|page| &mut page.elements) {
        if let Some(PdfCanvasLinkTarget::Page { page_index }) = &mut element.link_target {
            *page_index = map(*page_index);
        }
    }
}

fn validate_page_size(width: f64, height: f64) -> Result<()> {
    if !width.is_finite()
        || !height.is_finite()
        || !(1.0..=200_000.0).contains(&width)
        || !(1.0..=200_000.0).contains(&height)
    {
        return Err(CoreError::Decode(
            "PDF page size must be between 1 and 200000 points".to_string(),
        ));
    }
    Ok(())
}

fn validate_ocr_box(bounds: PdfOcrBox, kind: &str, page: u32, index: usize) -> Result<()> {
    let values = [bounds.left, bounds.top, bounds.right, bounds.bottom];
    if values.iter().any(|value| !value.is_finite()) {
        return Err(CoreError::Decode(format!(
            "OCR {kind} {} on page {} has a non-finite bounding box",
            index + 1,
            page + 1
        )));
    }
    if bounds.left < 0.0
        || bounds.top < 0.0
        || bounds.right > 1.0
        || bounds.bottom > 1.0
        || bounds.left >= bounds.right
        || bounds.top >= bounds.bottom
    {
        return Err(CoreError::Decode(format!(
            "OCR {kind} {} on page {} has an invalid normalized bounding box",
            index + 1,
            page + 1
        )));
    }
    Ok(())
}

fn validate_confidence(confidence: Option<f64>, page: u32) -> Result<()> {
    if confidence.is_some_and(|value| !value.is_finite() || !(0.0..=1.0).contains(&value)) {
        return Err(CoreError::Decode(format!(
            "OCR confidence on page {} is outside 0 through 1",
            page + 1
        )));
    }
    Ok(())
}

fn validate_ocr_rotation(rotation: Option<f64>, page: u32) -> Result<()> {
    if rotation.is_some_and(|value| !value.is_finite() || value.abs() > 360.0) {
        return Err(CoreError::Decode(format!(
            "OCR rotation on page {} is invalid",
            page + 1
        )));
    }
    Ok(())
}

fn validate_language(language: Option<&str>, page: u32) -> Result<()> {
    if language.is_some_and(|value| value.len() > 64 || value.contains(['\0', '\n', '\r'])) {
        return Err(CoreError::Decode(format!(
            "OCR language tag on page {} is invalid",
            page + 1
        )));
    }
    Ok(())
}

fn validate_ocr_text(text: &str, kind: &str, page: u32) -> Result<()> {
    if text.chars().any(char::is_control) {
        return Err(CoreError::Decode(format!(
            "OCR {kind} text on page {} contains an invalid control character",
            page + 1
        )));
    }
    Ok(())
}

fn normalized_to_page(bounds: PdfOcrBox, width: f64, height: f64) -> PdfCanvasBounds {
    PdfCanvasBounds {
        left: bounds.left * width,
        top: bounds.top * height,
        width: (bounds.right - bounds.left) * width,
        height: (bounds.bottom - bounds.top) * height,
    }
}

fn finite_point(point: PdfCanvasPoint) -> bool {
    point.x.is_finite() && point.y.is_finite()
}

fn bounds_contains(outer: PdfCanvasBounds, inner: PdfCanvasBounds) -> bool {
    inner.left >= outer.left
        && inner.top >= outer.top
        && inner.right() <= outer.right()
        && inner.bottom() <= outer.bottom()
}

fn selection_bounds(elements: &[PdfCanvasElement]) -> Result<PdfCanvasBounds> {
    let first = elements
        .first()
        .ok_or_else(|| CoreError::Decode("a PDF canvas selection cannot be empty".to_string()))?;
    let mut left = first.bounds.left;
    let mut top = first.bounds.top;
    let mut right = first.bounds.right();
    let mut bottom = first.bounds.bottom();
    for element in &elements[1..] {
        left = left.min(element.bounds.left);
        top = top.min(element.bounds.top);
        right = right.max(element.bounds.right());
        bottom = bottom.max(element.bounds.bottom());
    }
    Ok(PdfCanvasBounds {
        left,
        top,
        width: (right - left).max(GEOMETRY_EPSILON),
        height: (bottom - top).max(GEOMETRY_EPSILON),
    })
}

fn map_bounds_between(
    bounds: PdfCanvasBounds,
    source: PdfCanvasBounds,
    target: PdfCanvasBounds,
) -> PdfCanvasBounds {
    PdfCanvasBounds {
        left: target.left + (bounds.left - source.left) / source.width * target.width,
        top: target.top + (bounds.top - source.top) / source.height * target.height,
        width: bounds.width / source.width * target.width,
        height: bounds.height / source.height * target.height,
    }
}

fn snapped_delta(
    anchors: [f64; 3],
    requested: f64,
    tolerance: f64,
    guides: &[f64],
) -> (f64, Option<f64>) {
    let mut best: Option<(f64, f64)> = None;
    for anchor in anchors {
        for guide in guides {
            let adjustment = *guide - (anchor + requested);
            if adjustment.abs() <= tolerance
                && best.is_none_or(|(current, _)| adjustment.abs() < current.abs())
            {
                best = Some((adjustment, *guide));
            }
        }
    }
    best.map_or((requested, None), |(adjustment, guide)| {
        (requested + adjustment, Some(guide))
    })
}

fn validate_image_crop(crop: PdfCanvasImageCrop) -> Result<()> {
    let values = [crop.left, crop.top, crop.width, crop.height];
    if values.iter().any(|value| !value.is_finite())
        || crop.left < 0.0
        || crop.top < 0.0
        || crop.width <= 0.0
        || crop.height <= 0.0
        || crop.left + crop.width > 1.0 + GEOMETRY_EPSILON
        || crop.top + crop.height > 1.0 + GEOMETRY_EPSILON
    {
        return Err(CoreError::Decode(
            "a PDF image crop must be a positive normalized rectangle inside 0 through 1"
                .to_string(),
        ));
    }
    Ok(())
}

fn detach_source_image(element: &mut PdfCanvasElement) {
    if element.source_operation.is_some() {
        element.origin = PdfCanvasElementOrigin::User;
        element.source_operation = None;
        element.source_string = None;
        element.source_stream = None;
    }
}

fn prepare_grouped_element(element: &mut PdfCanvasElement) {
    if element.kind != PdfCanvasElementKind::Annotation && element.source_operation.is_some() {
        element.origin = PdfCanvasElementOrigin::User;
        element.source_operation = None;
        element.source_string = None;
        element.source_stream = None;
    }
}

fn axis_aligned_quad(points: &[PdfCanvasPoint]) -> bool {
    let Some([first, second, _, fourth]) = points.get(..4) else {
        return false;
    };
    let first_edge = (second.x - first.x, second.y - first.y);
    let second_edge = (fourth.x - first.x, fourth.y - first.y);
    let horizontal_vertical =
        first_edge.1.abs() <= GEOMETRY_EPSILON && second_edge.0.abs() <= GEOMETRY_EPSILON;
    let vertical_horizontal =
        first_edge.0.abs() <= GEOMETRY_EPSILON && second_edge.1.abs() <= GEOMETRY_EPSILON;
    horizontal_vertical || vertical_horizontal
}

/// The corners of a placement box, in the order the quad stores them.
///
/// The source rectangle's origin corner is `[0]`, its x axis runs to `[1]` and
/// its y axis to `[3]`. Source y points up and display y points down, so `[0]`
/// is the box's *bottom* left on screen. Getting this backwards mirrors every
/// image vertically while leaving its bounding box exactly right, which is why
/// it is written down here rather than inferred at each use.
pub(crate) fn quad_from_bounds(
    bounds: PdfCanvasBounds,
    rotation_degrees: f64,
) -> Vec<PdfCanvasPoint> {
    let center_x = bounds.left + bounds.width / 2.0;
    let center_y = bounds.top + bounds.height / 2.0;
    let radians = rotation_degrees.to_radians();
    let rotate = |x: f64, y: f64| {
        let dx = x - center_x;
        let dy = y - center_y;
        PdfCanvasPoint {
            x: center_x + dx * radians.cos() - dy * radians.sin(),
            y: center_y + dx * radians.sin() + dy * radians.cos(),
        }
    };
    vec![
        rotate(bounds.left, bounds.bottom()),
        rotate(bounds.right(), bounds.bottom()),
        rotate(bounds.right(), bounds.top),
        rotate(bounds.left, bounds.top),
    ]
}

/// The smallest axis-aligned box containing a quad.
fn quad_bounds(points: &[PdfCanvasPoint]) -> Option<PdfCanvasBounds> {
    if points.len() != 4 || !points.iter().copied().all(finite_point) {
        return None;
    }
    let left = points.iter().map(|point| point.x).fold(f64::MAX, f64::min);
    let right = points.iter().map(|point| point.x).fold(f64::MIN, f64::max);
    let top = points.iter().map(|point| point.y).fold(f64::MAX, f64::min);
    let bottom = points.iter().map(|point| point.y).fold(f64::MIN, f64::max);
    if right - left <= 0.0 || bottom - top <= 0.0 {
        return None;
    }
    Some(PdfCanvasBounds {
        left,
        top,
        width: right - left,
        height: bottom - top,
    })
}

/// Whether four corners form a parallelogram.
///
/// A PDF `cm` is affine, so it can carry a source rectangle to any
/// parallelogram and to nothing else. A general quadrilateral needs a
/// perspective transform, which the content stream cannot express: such a
/// shape is refused rather than approximated.
fn parallelogram_quad(points: &[PdfCanvasPoint]) -> bool {
    let Some([first, second, third, fourth]) = points.get(..4) else {
        return false;
    };
    if !points.iter().copied().all(finite_point) {
        return false;
    }
    // Opposite corners of a parallelogram share a midpoint.
    let tolerance = GEOMETRY_EPSILON
        * [first.x, first.y, third.x, third.y]
            .into_iter()
            .fold(1.0f64, |scale, value| scale.max(value.abs()));
    ((first.x + third.x) - (second.x + fourth.x)).abs() <= tolerance
        && ((first.y + third.y) - (second.y + fourth.y)).abs() <= tolerance
}

/// Carry a quad through the map that takes one box to another.
///
/// Only valid when the two boxes differ by an axis-aligned scale and
/// translation: no rotation. That map commutes with taking a bounding box, so
/// the moved quad's own bounds land exactly on `after` and the canvas never has
/// to snap the selection to something the user did not drag.
fn map_quad_between_bounds(
    points: &[PdfCanvasPoint],
    before: PdfCanvasBounds,
    after: PdfCanvasBounds,
) -> Option<Vec<PdfCanvasPoint>> {
    if before.width <= 0.0 || before.height <= 0.0 {
        return None;
    }
    let scale_x = after.width / before.width;
    let scale_y = after.height / before.height;
    let moved: Vec<PdfCanvasPoint> = points
        .iter()
        .map(|point| PdfCanvasPoint {
            x: after.left + (point.x - before.left) * scale_x,
            y: after.top + (point.y - before.top) * scale_y,
        })
        .collect();
    moved.iter().copied().all(finite_point).then_some(moved)
}

/// The on-screen angle of a quad's first edge, which is what the canvas reports
/// as the object's rotation.
fn quad_angle(points: &[PdfCanvasPoint]) -> f64 {
    let Some([first, second, ..]) = points.get(..4) else {
        return 0.0;
    };
    let angle = (second.y - first.y).atan2(second.x - first.x).to_degrees();
    if angle.is_finite() {
        normalize_degrees(angle)
    } else {
        0.0
    }
}

fn normalize_degrees(value: f64) -> f64 {
    let normalized = value.rem_euclid(360.0);
    if (normalized - 360.0).abs() < GEOMETRY_EPSILON {
        0.0
    } else {
        normalized
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canvas() -> PdfCanvas {
        let path = format!(
            "{}/tests/fixtures/titan-sample.pdf",
            env!("CARGO_MANIFEST_DIR")
        );
        let bytes = std::fs::read(&path).expect("the sample fixture must exist");
        PdfCanvas::from_bytes(&bytes).expect("the sample must open")
    }

    /// A history entry naming a page that is not there, which is what
    /// `apply_change` refuses on before it mutates anything.
    fn unapplicable_entry() -> CanvasHistoryEntry {
        CanvasHistoryEntry {
            change: CanvasChange::Element {
                page_index: 9_999,
                before: Box::new(None),
                after: Box::new(None),
            },
            affects_file: true,
            cost: 0,
        }
    }

    #[test]
    fn a_failed_undo_keeps_the_history_entry() {
        // Popping the entry and returning the error destroys that step: it is
        // off the undo stack and never reached the redo stack, so the edit can
        // neither be reversed nor replayed. The user silently loses an undo.
        let mut canvas = canvas();
        canvas.undo.push(unapplicable_entry());
        let depth = canvas.undo.len();
        let file_depth = canvas.file_change_depth;

        canvas
            .undo()
            .expect_err("an unapplicable change must not be applied");

        assert_eq!(canvas.undo.len(), depth, "the undo entry was destroyed");
        assert!(
            canvas.redo.is_empty(),
            "a failed undo populated the redo stack"
        );
        assert_eq!(
            canvas.file_change_depth, file_depth,
            "a failed undo still moved the file-change depth"
        );
        assert!(canvas.can_undo());
    }

    #[test]
    fn a_failed_redo_keeps_the_history_entry() {
        let mut canvas = canvas();
        canvas.redo.push(unapplicable_entry());
        let depth = canvas.redo.len();
        let file_depth = canvas.file_change_depth;

        canvas
            .redo()
            .expect_err("an unapplicable change must not be applied");

        assert_eq!(canvas.redo.len(), depth, "the redo entry was destroyed");
        assert!(
            canvas.undo.is_empty(),
            "a failed redo populated the undo stack"
        );
        assert_eq!(canvas.file_change_depth, file_depth);
        assert!(canvas.can_redo());
    }

    /// Hit testing by brute force, which the index must agree with exactly.
    fn scan(page: &PdfCanvasPage, point: PdfCanvasPoint) -> Vec<u32> {
        let mut hits: Vec<&PdfCanvasElement> = page
            .elements
            .iter()
            .filter(|element| element.bounds.contains(point))
            .collect();
        hits.sort_by_key(|element| std::cmp::Reverse(element.z_index));
        hits.into_iter().map(|element| element.id).collect()
    }

    /// Points that hit, miss, and land exactly on a cell boundary.
    fn probes() -> Vec<PdfCanvasPoint> {
        let mut points = vec![
            PdfCanvasPoint { x: 0.0, y: 0.0 },
            PdfCanvasPoint { x: 7.0, y: 7.0 },
            PdfCanvasPoint { x: 14.0, y: 14.0 },
            PdfCanvasPoint { x: 15.0, y: 15.0 },
            PdfCanvasPoint { x: 599.0, y: 219.0 },
            PdfCanvasPoint { x: -5.0, y: -5.0 },
            PdfCanvasPoint {
                x: 10_000.0,
                y: 10_000.0,
            },
        ];
        for step in 0..60 {
            points.push(PdfCanvasPoint {
                x: step as f64 * 9.7,
                y: step as f64 * 4.3,
            });
        }
        points
    }

    /// The index must return exactly what the scan it replaces returns.
    fn assert_hits_match_scan(page: &PdfCanvasPage, after: &str) {
        for point in probes() {
            assert_eq!(
                page.hit_test(point)
                    .into_iter()
                    .map(|element| element.id)
                    .collect::<Vec<_>>(),
                scan(page, point),
                "the index disagreed with the scan at {point:?} after {after}"
            );
        }
    }

    /// An object the canvas is willing to move, delete and duplicate, so the
    /// index can be exercised through the real editing calls.
    fn grid_element(template: &PdfCanvasElement, position: usize) -> PdfCanvasElement {
        let mut element = template.clone();
        element.id = 10_000 + position as u32;
        element.kind = PdfCanvasElementKind::Text;
        element.origin = PdfCanvasElementOrigin::User;
        element.locked = false;
        element.invisible = false;
        element.z_index = position as i32;
        element.bounds = PdfCanvasBounds {
            left: (position % 40) as f64 * 15.0,
            top: (position / 40) as f64 * 15.0,
            width: 14.0,
            height: 14.0,
        };
        element.rotation_degrees = 0.0;
        element.text = Some(format!("w{position}"));
        element.text_prefix = String::new();
        element.text_suffix = String::new();
        element.font_size = Some(12.0);
        element.block_index = Some(0);
        element.line_index = Some(position as u32);
        element.word_index = Some(0);
        element.image = None;
        element.resource_name = None;
        element.annotation_kind = None;
        element.source_axis_aligned = true;
        element.source_quad = None;
        element.source_operation = None;
        element.source_string = None;
        element
    }

    fn indexed_page(count: usize) -> PdfCanvasPage {
        let mut page = canvas().pages[0].clone();
        let template = page.elements[0].clone();
        page.elements.clear();
        // Enough objects to cross the threshold where the index is used, laid
        // out in a grid across the page.
        for position in 0..count {
            page.elements.push(grid_element(&template, position));
        }
        // One object covering most of the page: the oversized case.
        let mut background = grid_element(&template, 0);
        background.id = 9_999;
        background.z_index = -1;
        background.line_index = Some(u32::MAX - 1);
        background.bounds = PdfCanvasBounds {
            left: 0.0,
            top: 0.0,
            width: page.width,
            height: page.height,
        };
        page.elements.insert(0, background);
        page.invalidate_index();
        page
    }

    /// A canvas whose first page carries enough objects for the index to be
    /// used, so the editing calls can be driven against it.
    fn indexed_canvas() -> PdfCanvas {
        let mut canvas = canvas();
        canvas.pages[0] = indexed_page(600);
        canvas.next_element_id = 20_000;
        canvas
            .recompute_text_ranges()
            .expect("the seeded page must have addressable text");
        canvas
    }

    #[test]
    fn the_element_index_agrees_with_a_brute_force_scan() {
        // A wrong index does not make the app slow, it selects the wrong
        // object, so it is checked against the scan it replaces.
        let page = indexed_page(600);
        assert!(page.elements.len() > 512, "below the indexing threshold");
        assert_hits_match_scan(&page, "building the page");
    }

    #[test]
    fn the_element_index_is_dropped_when_the_page_changes() {
        // The index stores *positions* into the element list, so a mutation
        // that leaves it in place makes taps miss an object or resolve one to
        // its neighbour.
        //
        // Which mutations that is, is worth being precise about. An object
        // moving *out* from under the tap is not one of them: the candidate it
        // yields is still rejected by the exact bounds test, so a stale index
        // survives it and a test built on it proves nothing. What a stale index
        // does not survive is an object arriving under the tap, and the list
        // shifting beneath the positions it recorded. Every step below is one
        // of those, driven through the editing call that has to invalidate.
        let mut canvas = indexed_canvas();
        let probe = PdfCanvasPoint { x: 7.0, y: 7.0 };
        assert!(
            canvas.pages[0].hit_test(probe).len() >= 2,
            "expected the first object and the background under the probe"
        );

        // change_element_at: an object arrives from the far side of the page.
        canvas
            .transform_element(
                10_500,
                PdfCanvasBounds {
                    left: 2.0,
                    top: 2.0,
                    width: 10.0,
                    height: 10.0,
                },
                0.0,
            )
            .expect("a user text object can be moved");
        assert_hits_match_scan(&canvas.pages[0], "a transform");

        // delete_element: every later position shifts down by one.
        canvas
            .delete_element(10_000)
            .expect("a user text object can be deleted");
        assert_hits_match_scan(&canvas.pages[0], "a delete");

        // duplicate_element: an insert in the middle shifts the tail up.
        canvas
            .duplicate_element(10_001)
            .expect("a user text object can be duplicated");
        assert_hits_match_scan(&canvas.pages[0], "a duplicate");

        // add_text_element: a new object lands on a position the index has
        // never heard of.
        canvas
            .add_text_element(
                0,
                PdfCanvasBounds {
                    left: 1.0,
                    top: 1.0,
                    width: 12.0,
                    height: 12.0,
                },
                "added".to_string(),
                None,
                12.0,
                0.0,
                None,
            )
            .expect("text can be added");
        assert_hits_match_scan(&canvas.pages[0], "an add");

        // add_image_element: the same, on the path that does not rebuild the
        // page text and so cannot borrow anything from that refresh.
        canvas
            .add_image_element(
                0,
                PdfCanvasBounds {
                    left: 3.0,
                    top: 3.0,
                    width: 9.0,
                    height: 9.0,
                },
                super::super::image::rgba_png(),
                0.0,
            )
            .expect("an image can be added");
        assert_hits_match_scan(&canvas.pages[0], "an image add");

        // apply_change, both directions: undo removes the added object and
        // then reinstates the deleted one, shifting the list each time.
        canvas.undo().expect("the add can be undone");
        assert_hits_match_scan(&canvas.pages[0], "an undo of the add");
        canvas.undo().expect("the duplicate can be undone");
        canvas.undo().expect("the delete can be undone");
        assert_hits_match_scan(&canvas.pages[0], "an undo of the delete");
        canvas.redo().expect("the delete can be redone");
        assert_hits_match_scan(&canvas.pages[0], "a redo");

        // And a page cloned into history starts with no index of its own, so
        // page-list operations need no invalidation call at all.
        let copy = canvas.pages[0].clone();
        assert_hits_match_scan(&copy, "a clone");
    }

    /// One OCR line per element, laid out in a grid over the rendered page.
    fn ocr_grid(page_index: u32, count: usize, shift: f64) -> PdfOcrPageResult {
        let columns = 25;
        let mut lines = Vec::with_capacity(count);
        for position in 0..count {
            let left = (position % columns) as f64 / columns as f64;
            let top = (position / columns) as f64 / (count / columns + 1) as f64;
            let bounds = PdfOcrBox {
                left: (left + shift).clamp(0.0, 0.98),
                top: (top + shift).clamp(0.0, 0.98),
                right: (left + shift + 0.02).clamp(0.02, 1.0),
                bottom: (top + shift + 0.02).clamp(0.02, 1.0),
            };
            lines.push(PdfOcrLine {
                text: format!("r{position}"),
                bounds,
                confidence: Some(0.9),
                language: Some("en".to_string()),
                rotation_degrees: Some(0.0),
                words: Vec::new(),
            });
        }
        PdfOcrPageResult {
            page_index,
            image_width: 612,
            image_height: 792,
            engine: "test".to_string(),
            script: None,
            blocks: vec![PdfOcrBlock {
                bounds: PdfOcrBox {
                    left: 0.0,
                    top: 0.0,
                    right: 1.0,
                    bottom: 1.0,
                },
                lines,
            }],
        }
    }

    #[test]
    fn recognition_drops_the_index_of_the_page_it_rewrites() {
        // Recognition is the workload the index exists for, and it replaces
        // every recognised word on the page in one go. It is also the one
        // mutation that does not record history, so nothing else will drop the
        // index on its behalf.
        let mut canvas = canvas();
        let position = canvas
            .pages
            .iter()
            .position(|page| page.needs_ocr && !page.ocr_complete)
            .expect("the sample must carry a scanned page");
        let page_index = canvas.pages[position].index;
        let fingerprint = canvas.source_fingerprint.clone();

        // A scanned page can already carry drawn objects; enough of them and
        // the index is built before recognition ever runs.
        let template = canvas.pages[0].elements[0].clone();
        for seeded in 0..600 {
            let mut element = grid_element(&template, seeded);
            element.page_index = page_index;
            element.invisible = true;
            canvas.pages[position].elements.push(element);
        }
        canvas.pages[position].invalidate_index();
        canvas
            .recompute_text_ranges()
            .expect("the seeded page must have addressable text");
        assert!(
            canvas.pages[position].elements.len() > 512,
            "below the indexing threshold"
        );
        assert_hits_match_scan(&canvas.pages[position], "seeding the page");

        canvas
            .apply_ocr(0, 0, &fingerprint, vec![ocr_grid(page_index, 600, 0.0)])
            .expect("recognition must apply");

        assert_hits_match_scan(&canvas.pages[position], "recognition");
    }

    #[test]
    fn history_is_bounded_by_memory_not_only_by_entry_count() {
        // A structural change stores the page list before *and* after it. On a
        // scanned document carrying hundreds of thousands of recognised words a
        // single entry runs to tens of megabytes, so a thousand of them is an
        // out-of-memory kill on a phone. Entry count alone does not bound this.
        let mut canvas = canvas();

        // One page carrying enough text that a handful of entries exceed the
        // budget, without allocating anything like it in the test itself.
        let heavy = "x".repeat(4 * 1024 * 1024);
        let mut page = canvas.pages[0].clone();
        page.text = heavy;

        for _ in 0..40 {
            canvas.record(
                CanvasChange::State {
                    before: Box::new(CanvasState {
                        pages: vec![page.clone()],
                        navigation: canvas.navigation.clone(),
                        metadata: None,
                    }),
                    after: Box::new(CanvasState {
                        pages: vec![page.clone()],
                        navigation: canvas.navigation.clone(),
                        metadata: None,
                    }),
                },
                true,
            );
        }

        let total: usize = canvas.undo.iter().map(|entry| entry.cost).sum();
        assert!(
            total <= MAX_CANVAS_HISTORY_BYTES,
            "the undo stack holds {total} bytes, over the {MAX_CANVAS_HISTORY_BYTES} budget"
        );
        // Evicting everything would be its own bug: the change just made has to
        // remain undoable however large it is.
        assert!(!canvas.undo.is_empty(), "the newest entry was evicted");
        assert!(canvas.can_undo());
    }

    #[test]
    fn a_small_edit_history_is_not_evicted() {
        // The budget must not cost ordinary editing its undo stack.
        let mut canvas = canvas();
        let element = canvas.pages[0].elements[0].clone();
        for _ in 0..500 {
            canvas.record(
                CanvasChange::Element {
                    page_index: 0,
                    before: Box::new(Some((0, element.clone()))),
                    after: Box::new(None),
                },
                false,
            );
        }
        assert_eq!(canvas.undo.len(), 500, "ordinary edits were evicted");
    }

    #[test]
    fn text_ranges_are_computed_before_any_are_written() {
        // Half-renumbered pages are worse than none: offsets that disagree with
        // the text send every later edit to the wrong characters.
        let canvas = canvas();
        let ranges = text_ranges(&canvas.pages).expect("ranges");
        assert_eq!(ranges.len(), canvas.pages.len());
        for (page, (start, end)) in canvas.pages.iter().zip(&ranges) {
            assert_eq!((page.text_start, page.text_end), (*start, *end));
        }
        // Pages are joined by one newline, so each starts one unit past the last.
        for pair in ranges.windows(2) {
            assert_eq!(pair[1].0, pair[0].1 + 1);
        }
    }

    #[test]
    fn page_rotation_maps_all_four_orientations() {
        let crop = Rect {
            x0: 10.0,
            y0: 20.0,
            x1: 110.0,
            y1: 220.0,
        };
        let coordinate = |rotate, width, height| PageCoordinates {
            crop,
            rotate,
            user_unit: 1.0,
            width,
            height,
        };

        assert_eq!(
            coordinate(0, 100.0, 200.0).user_point(10.0, 20.0),
            PdfCanvasPoint { x: 0.0, y: 200.0 }
        );
        assert_eq!(
            coordinate(90, 200.0, 100.0).user_point(10.0, 20.0),
            PdfCanvasPoint { x: 0.0, y: 0.0 }
        );
        assert_eq!(
            coordinate(180, 100.0, 200.0).user_point(10.0, 20.0),
            PdfCanvasPoint { x: 100.0, y: 0.0 }
        );
        assert_eq!(
            coordinate(270, 200.0, 100.0).user_point(10.0, 20.0),
            PdfCanvasPoint { x: 200.0, y: 100.0 }
        );
    }

    #[test]
    fn normalized_boxes_become_display_points() {
        assert_eq!(
            normalized_to_page(
                PdfOcrBox {
                    left: 0.1,
                    top: 0.2,
                    right: 0.4,
                    bottom: 0.5,
                },
                600.0,
                800.0,
            ),
            PdfCanvasBounds {
                left: 60.0,
                top: 160.0,
                width: 180.00000000000003,
                height: 240.0,
            }
        );
    }
}
