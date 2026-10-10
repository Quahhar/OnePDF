//! Thin bridge translation for the Rust-owned PDF canvas and native OCR.

use flutter_rust_bridge_macros::frb;

use crate::codec::pdf::annot::{PdfAnnotationKind, PdfAnnotationStyle};
use crate::codec::pdf::blocks::{PdfTextAlignment, PdfTextBlock, PdfTextBlockLine};
use crate::codec::pdf::canvas::{
    PdfCanvasAlignment, PdfCanvasBatchEditOutcome, PdfCanvasBlendMode, PdfCanvasBounds,
    PdfCanvasColor, PdfCanvasDistribution, PdfCanvasEditOutcome, PdfCanvasElement,
    PdfCanvasElementKind, PdfCanvasElementOrigin, PdfCanvasImageCrop, PdfCanvasImageMask,
    PdfCanvasLinkTarget, PdfCanvasPage, PdfCanvasPageMode, PdfCanvasPathPaint, PdfCanvasPoint,
    PdfDocumentDecorationKind, PdfDocumentEditOutcome, PdfHeaderFooterOptions, PdfHeaderFooterRow,
    PdfImageWatermarkOptions, PdfOcrApplyOutcome, PdfOcrBlock, PdfOcrBox, PdfOcrLine,
    PdfOcrPageResult, PdfOcrPlan, PdfOcrWord, PdfPageNumberOptions, PdfPageTextPosition,
    PdfTextWatermarkOptions,
};
use crate::codec::pdf::forms::{
    PdfFormField, PdfFormFieldKind, PdfFormOption, PdfFormValue, PdfFormWidget,
};
use crate::codec::pdf::navigation::{PdfBookmark, PdfNamedDestination};
use crate::codec::pdf::structure::{
    PdfLayer, PdfLayerMembership, PdfStructureNode, PdfStructuredContent, PdfStructuredContentKind,
};
use crate::core::document;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfCanvasBounds {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

impl From<PdfCanvasBounds> for TitanPdfCanvasBounds {
    fn from(value: PdfCanvasBounds) -> Self {
        Self {
            left: value.left,
            top: value.top,
            width: value.width,
            height: value.height,
        }
    }
}

impl From<TitanPdfCanvasBounds> for PdfCanvasBounds {
    fn from(value: TitanPdfCanvasBounds) -> Self {
        Self {
            left: value.left,
            top: value.top,
            width: value.width,
            height: value.height,
        }
    }
}

/// A normalized source window inside an image, measured from its top-left.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfCanvasImageCrop {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

impl From<PdfCanvasImageCrop> for TitanPdfCanvasImageCrop {
    fn from(value: PdfCanvasImageCrop) -> Self {
        Self {
            left: value.left,
            top: value.top,
            width: value.width,
            height: value.height,
        }
    }
}

impl From<TitanPdfCanvasImageCrop> for PdfCanvasImageCrop {
    fn from(value: TitanPdfCanvasImageCrop) -> Self {
        Self {
            left: value.left,
            top: value.top,
            width: value.width,
            height: value.height,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TitanPdfCanvasImageMask {
    Rectangle,
    RoundedRectangle,
    Ellipse,
}

impl From<PdfCanvasImageMask> for TitanPdfCanvasImageMask {
    fn from(value: PdfCanvasImageMask) -> Self {
        match value {
            PdfCanvasImageMask::Rectangle => Self::Rectangle,
            PdfCanvasImageMask::RoundedRectangle => Self::RoundedRectangle,
            PdfCanvasImageMask::Ellipse => Self::Ellipse,
        }
    }
}

impl From<TitanPdfCanvasImageMask> for PdfCanvasImageMask {
    fn from(value: TitanPdfCanvasImageMask) -> Self {
        match value {
            TitanPdfCanvasImageMask::Rectangle => Self::Rectangle,
            TitanPdfCanvasImageMask::RoundedRectangle => Self::RoundedRectangle,
            TitanPdfCanvasImageMask::Ellipse => Self::Ellipse,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TitanPdfCanvasBlendMode {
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

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TitanPdfCanvasAlignment {
    Left,
    HorizontalCenter,
    Right,
    Top,
    VerticalCenter,
    Bottom,
}

impl From<TitanPdfCanvasAlignment> for PdfCanvasAlignment {
    fn from(value: TitanPdfCanvasAlignment) -> Self {
        match value {
            TitanPdfCanvasAlignment::Left => Self::Left,
            TitanPdfCanvasAlignment::HorizontalCenter => Self::HorizontalCenter,
            TitanPdfCanvasAlignment::Right => Self::Right,
            TitanPdfCanvasAlignment::Top => Self::Top,
            TitanPdfCanvasAlignment::VerticalCenter => Self::VerticalCenter,
            TitanPdfCanvasAlignment::Bottom => Self::Bottom,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TitanPdfCanvasDistribution {
    Horizontal,
    Vertical,
}

impl From<TitanPdfCanvasDistribution> for PdfCanvasDistribution {
    fn from(value: TitanPdfCanvasDistribution) -> Self {
        match value {
            TitanPdfCanvasDistribution::Horizontal => Self::Horizontal,
            TitanPdfCanvasDistribution::Vertical => Self::Vertical,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TitanPdfDocumentDecorationKind {
    Watermark,
    Header,
    Footer,
    PageNumber,
    BatesNumber,
    Background,
    OcrLayer,
}

impl From<PdfDocumentDecorationKind> for TitanPdfDocumentDecorationKind {
    fn from(value: PdfDocumentDecorationKind) -> Self {
        match value {
            PdfDocumentDecorationKind::Watermark => Self::Watermark,
            PdfDocumentDecorationKind::Header => Self::Header,
            PdfDocumentDecorationKind::Footer => Self::Footer,
            PdfDocumentDecorationKind::PageNumber => Self::PageNumber,
            PdfDocumentDecorationKind::BatesNumber => Self::BatesNumber,
            PdfDocumentDecorationKind::Background => Self::Background,
            PdfDocumentDecorationKind::OcrLayer => Self::OcrLayer,
        }
    }
}

impl From<TitanPdfDocumentDecorationKind> for PdfDocumentDecorationKind {
    fn from(value: TitanPdfDocumentDecorationKind) -> Self {
        match value {
            TitanPdfDocumentDecorationKind::Watermark => Self::Watermark,
            TitanPdfDocumentDecorationKind::Header => Self::Header,
            TitanPdfDocumentDecorationKind::Footer => Self::Footer,
            TitanPdfDocumentDecorationKind::PageNumber => Self::PageNumber,
            TitanPdfDocumentDecorationKind::BatesNumber => Self::BatesNumber,
            TitanPdfDocumentDecorationKind::Background => Self::Background,
            TitanPdfDocumentDecorationKind::OcrLayer => Self::OcrLayer,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TitanPdfPageTextPosition {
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

impl From<TitanPdfPageTextPosition> for PdfPageTextPosition {
    fn from(value: TitanPdfPageTextPosition) -> Self {
        match value {
            TitanPdfPageTextPosition::TopLeft => Self::TopLeft,
            TitanPdfPageTextPosition::TopCenter => Self::TopCenter,
            TitanPdfPageTextPosition::TopRight => Self::TopRight,
            TitanPdfPageTextPosition::CenterLeft => Self::CenterLeft,
            TitanPdfPageTextPosition::Center => Self::Center,
            TitanPdfPageTextPosition::CenterRight => Self::CenterRight,
            TitanPdfPageTextPosition::BottomLeft => Self::BottomLeft,
            TitanPdfPageTextPosition::BottomCenter => Self::BottomCenter,
            TitanPdfPageTextPosition::BottomRight => Self::BottomRight,
        }
    }
}

impl From<PdfCanvasBlendMode> for TitanPdfCanvasBlendMode {
    fn from(value: PdfCanvasBlendMode) -> Self {
        match value {
            PdfCanvasBlendMode::Normal => Self::Normal,
            PdfCanvasBlendMode::Multiply => Self::Multiply,
            PdfCanvasBlendMode::Screen => Self::Screen,
            PdfCanvasBlendMode::Overlay => Self::Overlay,
            PdfCanvasBlendMode::Darken => Self::Darken,
            PdfCanvasBlendMode::Lighten => Self::Lighten,
            PdfCanvasBlendMode::ColorDodge => Self::ColorDodge,
            PdfCanvasBlendMode::ColorBurn => Self::ColorBurn,
            PdfCanvasBlendMode::HardLight => Self::HardLight,
            PdfCanvasBlendMode::SoftLight => Self::SoftLight,
            PdfCanvasBlendMode::Difference => Self::Difference,
            PdfCanvasBlendMode::Exclusion => Self::Exclusion,
            PdfCanvasBlendMode::Hue => Self::Hue,
            PdfCanvasBlendMode::Saturation => Self::Saturation,
            PdfCanvasBlendMode::Color => Self::Color,
            PdfCanvasBlendMode::Luminosity => Self::Luminosity,
        }
    }
}

impl From<TitanPdfCanvasBlendMode> for PdfCanvasBlendMode {
    fn from(value: TitanPdfCanvasBlendMode) -> Self {
        match value {
            TitanPdfCanvasBlendMode::Normal => Self::Normal,
            TitanPdfCanvasBlendMode::Multiply => Self::Multiply,
            TitanPdfCanvasBlendMode::Screen => Self::Screen,
            TitanPdfCanvasBlendMode::Overlay => Self::Overlay,
            TitanPdfCanvasBlendMode::Darken => Self::Darken,
            TitanPdfCanvasBlendMode::Lighten => Self::Lighten,
            TitanPdfCanvasBlendMode::ColorDodge => Self::ColorDodge,
            TitanPdfCanvasBlendMode::ColorBurn => Self::ColorBurn,
            TitanPdfCanvasBlendMode::HardLight => Self::HardLight,
            TitanPdfCanvasBlendMode::SoftLight => Self::SoftLight,
            TitanPdfCanvasBlendMode::Difference => Self::Difference,
            TitanPdfCanvasBlendMode::Exclusion => Self::Exclusion,
            TitanPdfCanvasBlendMode::Hue => Self::Hue,
            TitanPdfCanvasBlendMode::Saturation => Self::Saturation,
            TitanPdfCanvasBlendMode::Color => Self::Color,
            TitanPdfCanvasBlendMode::Luminosity => Self::Luminosity,
        }
    }
}

/// One corner of an object's placement, in display points.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfCanvasPoint {
    pub x: f64,
    pub y: f64,
}

/// How a vector path is painted.
///
/// `fill` and `stroke` are `null` when the path is *not* filled or stroked:
/// the operator that ended the path decides that, not the colours in force, so
/// a null here means "not painted this way" rather than "colour unknown".
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfCanvasPathPaint {
    pub fill: Option<TitanPdfCanvasColor>,
    pub stroke: Option<TitanPdfCanvasColor>,
    /// Line width in display units, with the page transform already applied.
    /// Zero means the thinnest line the device can draw.
    pub line_width: f64,
}

impl From<PdfCanvasPathPaint> for TitanPdfCanvasPathPaint {
    fn from(value: PdfCanvasPathPaint) -> Self {
        Self {
            fill: value.fill.map(Into::into),
            stroke: value.stroke.map(Into::into),
            line_width: value.line_width,
        }
    }
}

/// A colour to draw with. Each component runs 0.0 to 1.0.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfCanvasColor {
    pub red: f64,
    pub green: f64,
    pub blue: f64,
}

impl From<TitanPdfCanvasColor> for PdfCanvasColor {
    fn from(value: TitanPdfCanvasColor) -> Self {
        Self {
            red: value.red,
            green: value.green,
            blue: value.blue,
        }
    }
}

impl From<PdfCanvasPoint> for TitanPdfCanvasPoint {
    fn from(value: PdfCanvasPoint) -> Self {
        Self {
            x: value.x,
            y: value.y,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfTextWatermarkOptions {
    pub page_indices: Vec<u32>,
    pub text: String,
    pub font_name: Option<String>,
    pub font_size: f64,
    pub color: TitanPdfCanvasColor,
    pub opacity: f64,
    pub rotation_degrees: f64,
}

impl From<TitanPdfTextWatermarkOptions> for PdfTextWatermarkOptions {
    fn from(value: TitanPdfTextWatermarkOptions) -> Self {
        Self {
            page_indices: value.page_indices,
            text: value.text,
            font_name: value.font_name,
            font_size: value.font_size,
            color: value.color.into(),
            opacity: value.opacity,
            rotation_degrees: value.rotation_degrees,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfImageWatermarkOptions {
    pub page_indices: Vec<u32>,
    #[serde(with = "serde_bytes")]
    pub bytes: Vec<u8>,
    pub width_fraction: f64,
    pub opacity: f64,
    pub rotation_degrees: f64,
}

impl From<TitanPdfImageWatermarkOptions> for PdfImageWatermarkOptions {
    fn from(value: TitanPdfImageWatermarkOptions) -> Self {
        Self {
            page_indices: value.page_indices,
            bytes: value.bytes,
            width_fraction: value.width_fraction,
            opacity: value.opacity,
            rotation_degrees: value.rotation_degrees,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfHeaderFooterRow {
    pub left: Option<String>,
    pub center: Option<String>,
    pub right: Option<String>,
}

impl From<TitanPdfHeaderFooterRow> for PdfHeaderFooterRow {
    fn from(value: TitanPdfHeaderFooterRow) -> Self {
        Self {
            left: value.left,
            center: value.center,
            right: value.right,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfHeaderFooterOptions {
    pub page_indices: Vec<u32>,
    pub header: TitanPdfHeaderFooterRow,
    pub footer: TitanPdfHeaderFooterRow,
    pub font_name: Option<String>,
    pub font_size: f64,
    pub color: TitanPdfCanvasColor,
    pub opacity: f64,
    pub margin: f64,
}

impl From<TitanPdfHeaderFooterOptions> for PdfHeaderFooterOptions {
    fn from(value: TitanPdfHeaderFooterOptions) -> Self {
        Self {
            page_indices: value.page_indices,
            header: value.header.into(),
            footer: value.footer.into(),
            font_name: value.font_name,
            font_size: value.font_size,
            color: value.color.into(),
            opacity: value.opacity,
            margin: value.margin,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfPageNumberOptions {
    pub page_indices: Vec<u32>,
    pub start_number: u64,
    pub prefix: String,
    pub suffix: String,
    pub zero_pad: u32,
    pub position: TitanPdfPageTextPosition,
    pub font_name: Option<String>,
    pub font_size: f64,
    pub color: TitanPdfCanvasColor,
    pub opacity: f64,
    pub margin: f64,
}

impl From<TitanPdfPageNumberOptions> for PdfPageNumberOptions {
    fn from(value: TitanPdfPageNumberOptions) -> Self {
        Self {
            page_indices: value.page_indices,
            start_number: value.start_number,
            prefix: value.prefix,
            suffix: value.suffix,
            zero_pad: value.zero_pad,
            position: value.position.into(),
            font_name: value.font_name,
            font_size: value.font_size,
            color: value.color.into(),
            opacity: value.opacity,
            margin: value.margin,
        }
    }
}

impl From<TitanPdfCanvasPoint> for PdfCanvasPoint {
    fn from(value: TitanPdfCanvasPoint) -> Self {
        Self {
            x: value.x,
            y: value.y,
        }
    }
}

/// Which way text already on the page is marked.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TitanPdfMarkupKind {
    Highlight,
    Underline,
    StrikeOut,
    Squiggly,
}

impl From<TitanPdfMarkupKind> for PdfAnnotationKind {
    fn from(value: TitanPdfMarkupKind) -> Self {
        match value {
            TitanPdfMarkupKind::Highlight => Self::Highlight,
            TitanPdfMarkupKind::Underline => Self::Underline,
            TitanPdfMarkupKind::StrikeOut => Self::StrikeOut,
            TitanPdfMarkupKind::Squiggly => Self::Squiggly,
        }
    }
}

/// Which shape to draw.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TitanPdfShapeKind {
    Rectangle,
    Ellipse,
    Line,
    Arrow,
}

impl From<TitanPdfShapeKind> for PdfAnnotationKind {
    fn from(value: TitanPdfShapeKind) -> Self {
        match value {
            TitanPdfShapeKind::Rectangle => Self::Square,
            TitanPdfShapeKind::Ellipse => Self::Circle,
            TitanPdfShapeKind::Line => Self::Line,
            TitanPdfShapeKind::Arrow => Self::Arrow,
        }
    }
}

/// How a mark is drawn.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfAnnotationStyle {
    /// The mark's own colour: the highlighter, the line, the shape's edge, the
    /// note icon, the letters in a text box.
    pub color: TitanPdfCanvasColor,
    /// What fills a shape or sits behind a text box. `null` leaves the page
    /// showing through.
    pub fill: Option<TitanPdfCanvasColor>,
    /// 0.0 invisible to 1.0 solid.
    pub opacity: f64,
    /// Line width in points, for shapes and borders.
    pub border_width: f64,
    /// Point size for a text box or a stamp's label.
    pub font_size: f64,
}

impl From<PdfCanvasColor> for TitanPdfCanvasColor {
    fn from(value: PdfCanvasColor) -> Self {
        Self {
            red: value.red,
            green: value.green,
            blue: value.blue,
        }
    }
}

impl From<PdfAnnotationStyle> for TitanPdfAnnotationStyle {
    fn from(value: PdfAnnotationStyle) -> Self {
        Self {
            color: value.color.into(),
            fill: value.fill.map(Into::into),
            opacity: value.opacity,
            border_width: value.border_width,
            font_size: value.font_size,
        }
    }
}

impl From<TitanPdfAnnotationStyle> for PdfAnnotationStyle {
    fn from(value: TitanPdfAnnotationStyle) -> Self {
        Self {
            color: value.color.into(),
            fill: value.fill.map(Into::into),
            opacity: value.opacity,
            border_width: value.border_width,
            font_size: value.font_size,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TitanPdfCanvasElementKind {
    Text,
    OcrText,
    Image,
    VectorPath,
    Form,
    Shading,
    Annotation,
    Unknown,
}

impl From<PdfCanvasElementKind> for TitanPdfCanvasElementKind {
    fn from(value: PdfCanvasElementKind) -> Self {
        match value {
            PdfCanvasElementKind::Text => Self::Text,
            PdfCanvasElementKind::OcrText => Self::OcrText,
            PdfCanvasElementKind::Image => Self::Image,
            PdfCanvasElementKind::VectorPath => Self::VectorPath,
            PdfCanvasElementKind::Form => Self::Form,
            PdfCanvasElementKind::Shading => Self::Shading,
            PdfCanvasElementKind::Annotation => Self::Annotation,
            PdfCanvasElementKind::Unknown => Self::Unknown,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TitanPdfCanvasElementOrigin {
    PdfContent,
    Ocr,
    Annotation,
    User,
}

/// Exactly one field is set. A struct keeps the generated Dart surface simple
/// while Rust's internal enum keeps impossible combinations out of the model.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfLinkTarget {
    pub url: Option<String>,
    pub page_index: Option<u32>,
    pub named_destination: Option<String>,
}

impl From<&PdfCanvasLinkTarget> for TitanPdfLinkTarget {
    fn from(value: &PdfCanvasLinkTarget) -> Self {
        match value {
            PdfCanvasLinkTarget::Url(url) => Self {
                url: Some(url.clone()),
                page_index: None,
                named_destination: None,
            },
            PdfCanvasLinkTarget::Page { page_index } => Self {
                url: None,
                page_index: Some(*page_index),
                named_destination: None,
            },
            PdfCanvasLinkTarget::Named(name) => Self {
                url: None,
                page_index: None,
                named_destination: Some(name.clone()),
            },
        }
    }
}

impl TryFrom<TitanPdfLinkTarget> for PdfCanvasLinkTarget {
    type Error = String;

    fn try_from(value: TitanPdfLinkTarget) -> Result<Self, Self::Error> {
        match (value.url, value.page_index, value.named_destination) {
            (Some(url), None, None) => Ok(Self::Url(url)),
            (None, Some(page_index), None) => Ok(Self::Page { page_index }),
            (None, None, Some(name)) => Ok(Self::Named(name)),
            _ => Err(
                "a PDF navigation target must set exactly one of url, pageIndex, or namedDestination"
                    .to_string(),
            ),
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfBookmark {
    pub id: u32,
    pub parent_id: Option<u32>,
    pub sibling_index: u32,
    pub title: String,
    pub target: Option<TitanPdfLinkTarget>,
    pub open: bool,
}

impl From<&PdfBookmark> for TitanPdfBookmark {
    fn from(value: &PdfBookmark) -> Self {
        Self {
            id: value.id,
            parent_id: value.parent_id,
            sibling_index: value.sibling_index,
            title: value.title.clone(),
            target: value.target.as_ref().map(Into::into),
            open: value.open,
        }
    }
}

impl From<PdfBookmark> for TitanPdfBookmark {
    fn from(value: PdfBookmark) -> Self {
        Self::from(&value)
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfNamedDestination {
    pub name: String,
    /// `null` means the source destination uses a form Titan can preserve but
    /// cannot offer for page retargeting.
    pub page_index: Option<u32>,
}

impl From<&PdfNamedDestination> for TitanPdfNamedDestination {
    fn from(value: &PdfNamedDestination) -> Self {
        Self {
            name: value.name.clone(),
            page_index: value.page_index,
        }
    }
}

impl From<PdfNamedDestination> for TitanPdfNamedDestination {
    fn from(value: PdfNamedDestination) -> Self {
        Self::from(&value)
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TitanPdfFormFieldKind {
    Text,
    Checkbox,
    Radio,
    Dropdown,
    List,
    PushButton,
    Signature,
    Unknown,
}

impl From<PdfFormFieldKind> for TitanPdfFormFieldKind {
    fn from(value: PdfFormFieldKind) -> Self {
        match value {
            PdfFormFieldKind::Text => Self::Text,
            PdfFormFieldKind::Checkbox => Self::Checkbox,
            PdfFormFieldKind::Radio => Self::Radio,
            PdfFormFieldKind::Dropdown => Self::Dropdown,
            PdfFormFieldKind::List => Self::List,
            PdfFormFieldKind::PushButton => Self::PushButton,
            PdfFormFieldKind::Signature => Self::Signature,
            PdfFormFieldKind::Unknown => Self::Unknown,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TitanPdfFormValueKind {
    None,
    Text,
    Choice,
    Button,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfFormValue {
    pub kind: TitanPdfFormValueKind,
    pub text: Option<String>,
    pub choices: Vec<String>,
}

impl From<&PdfFormValue> for TitanPdfFormValue {
    fn from(value: &PdfFormValue) -> Self {
        match value {
            PdfFormValue::None => Self {
                kind: TitanPdfFormValueKind::None,
                text: None,
                choices: Vec::new(),
            },
            PdfFormValue::Text(value) => Self {
                kind: TitanPdfFormValueKind::Text,
                text: Some(value.clone()),
                choices: Vec::new(),
            },
            PdfFormValue::Choice(values) => Self {
                kind: TitanPdfFormValueKind::Choice,
                text: None,
                choices: values.clone(),
            },
            PdfFormValue::Button(value) => Self {
                kind: TitanPdfFormValueKind::Button,
                text: Some(value.clone()),
                choices: Vec::new(),
            },
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfFormOption {
    pub export_value: String,
    pub label: String,
}

impl From<&PdfFormOption> for TitanPdfFormOption {
    fn from(value: &PdfFormOption) -> Self {
        Self {
            export_value: value.export_value.clone(),
            label: value.label.clone(),
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfFormWidget {
    pub page_index: u32,
    pub bounds: TitanPdfCanvasBounds,
}

impl From<&PdfFormWidget> for TitanPdfFormWidget {
    fn from(value: &PdfFormWidget) -> Self {
        Self {
            page_index: value.page_index,
            bounds: value.bounds.into(),
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfFormField {
    pub id: u32,
    pub name: String,
    pub alternate_name: Option<String>,
    pub kind: TitanPdfFormFieldKind,
    pub value: TitanPdfFormValue,
    pub default_value: TitanPdfFormValue,
    pub options: Vec<TitanPdfFormOption>,
    pub read_only: bool,
    pub required: bool,
    pub no_export: bool,
    pub multiline: bool,
    pub multi_select: bool,
    pub widgets: Vec<TitanPdfFormWidget>,
}

impl From<&PdfFormField> for TitanPdfFormField {
    fn from(value: &PdfFormField) -> Self {
        Self {
            id: value.id,
            name: value.name.clone(),
            alternate_name: value.alternate_name.clone(),
            kind: value.kind.into(),
            value: (&value.value).into(),
            default_value: (&value.default_value).into(),
            options: value.options.iter().map(Into::into).collect(),
            read_only: value.read_only,
            required: value.required,
            no_export: value.no_export,
            multiline: value.multiline,
            multi_select: value.multi_select,
            widgets: value.widgets.iter().map(Into::into).collect(),
        }
    }
}

impl From<PdfFormField> for TitanPdfFormField {
    fn from(value: PdfFormField) -> Self {
        Self::from(&value)
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfLayer {
    pub id: u32,
    pub name: String,
    pub visible: bool,
    pub locked: bool,
}

impl From<PdfLayer> for TitanPdfLayer {
    fn from(value: PdfLayer) -> Self {
        Self {
            id: value.id,
            name: value.name,
            visible: value.visible,
            locked: value.locked,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfLayerMembership {
    pub id: u32,
    pub page_index: u32,
    pub layer_ids: Vec<u32>,
    pub content_ids: Vec<u32>,
}

impl From<PdfLayerMembership> for TitanPdfLayerMembership {
    fn from(value: PdfLayerMembership) -> Self {
        Self {
            id: value.id,
            page_index: value.page_index,
            layer_ids: value.layer_ids,
            content_ids: value.content_ids,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TitanPdfStructuredContentKind {
    Text,
    Image,
    Vector,
    Form,
    Shading,
}

impl From<PdfStructuredContentKind> for TitanPdfStructuredContentKind {
    fn from(value: PdfStructuredContentKind) -> Self {
        match value {
            PdfStructuredContentKind::Text => Self::Text,
            PdfStructuredContentKind::Image => Self::Image,
            PdfStructuredContentKind::Vector => Self::Vector,
            PdfStructuredContentKind::Form => Self::Form,
            PdfStructuredContentKind::Shading => Self::Shading,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfStructuredContent {
    pub id: u32,
    pub page_index: u32,
    pub operation_index: u32,
    pub kind: TitanPdfStructuredContentKind,
    pub resource_name: Option<String>,
    pub layer_ids: Vec<u32>,
    pub membership_ids: Vec<u32>,
    pub structure_node_id: Option<u32>,
    pub alt_text: Option<String>,
    pub reading_index: u32,
}

impl From<PdfStructuredContent> for TitanPdfStructuredContent {
    fn from(value: PdfStructuredContent) -> Self {
        Self {
            id: value.id,
            page_index: value.page_index,
            operation_index: value.operation_index,
            kind: value.kind.into(),
            resource_name: value.resource_name,
            layer_ids: value.layer_ids,
            membership_ids: value.membership_ids,
            structure_node_id: value.structure_node_id,
            alt_text: value.alt_text,
            reading_index: value.reading_index,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfStructureNode {
    pub id: u32,
    pub parent_id: Option<u32>,
    pub sibling_index: u32,
    pub role: String,
    pub mapped_role: String,
    pub alt_text: Option<String>,
    pub actual_text: Option<String>,
    pub language: Option<String>,
    pub title: Option<String>,
    pub page_index: Option<u32>,
    pub mcids: Vec<u32>,
    pub editable: bool,
}

impl From<PdfStructureNode> for TitanPdfStructureNode {
    fn from(value: PdfStructureNode) -> Self {
        Self {
            id: value.id,
            parent_id: value.parent_id,
            sibling_index: value.sibling_index,
            role: value.role,
            mapped_role: value.mapped_role,
            alt_text: value.alt_text,
            actual_text: value.actual_text,
            language: value.language,
            title: value.title,
            page_index: value.page_index,
            mcids: value.mcids,
            editable: value.editable,
        }
    }
}

impl From<PdfCanvasElementOrigin> for TitanPdfCanvasElementOrigin {
    fn from(value: PdfCanvasElementOrigin) -> Self {
        match value {
            PdfCanvasElementOrigin::PdfContent => Self::PdfContent,
            PdfCanvasElementOrigin::Ocr => Self::Ocr,
            PdfCanvasElementOrigin::Annotation => Self::Annotation,
            PdfCanvasElementOrigin::User => Self::User,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfCanvasElement {
    pub id: u32,
    pub page_index: u32,
    pub kind: TitanPdfCanvasElementKind,
    pub origin: TitanPdfCanvasElementOrigin,
    pub bounds: TitanPdfCanvasBounds,
    /// The object's real corners, when it was read from the file. A rotated or
    /// sheared placement is not its bounding box: draw the selection on this.
    pub source_quad: Option<Vec<TitanPdfCanvasPoint>>,
    pub rotation_degrees: f64,
    pub z_index: i32,
    pub locked: bool,
    pub group_id: Option<u32>,
    pub decoration_kind: Option<TitanPdfDocumentDecorationKind>,
    pub underlay: bool,
    pub text: Option<String>,
    pub font_name: Option<String>,
    pub font_size: Option<f64>,
    pub color: Option<TitanPdfCanvasColor>,
    pub invisible: bool,
    pub confidence: Option<f64>,
    pub language: Option<String>,
    pub block_index: Option<u32>,
    pub line_index: Option<u32>,
    pub word_index: Option<u32>,
    pub resource_name: Option<String>,
    pub annotation_kind: Option<String>,
    pub link_target: Option<TitanPdfLinkTarget>,
    /// The mark this one answers, by element id. What turns a pile of comments
    /// in the same place into a thread.
    pub reply_to: Option<u32>,
    /// How this mark is drawn, whoever made it. `null` for anything that is not
    /// a mark: and, for a mark that came with the file, `null` also means
    /// `setPdfCanvasAnnotationStyle` would refuse it, because Titan cannot draw
    /// that kind again.
    pub annotation_style: Option<TitanPdfAnnotationStyle>,
    pub image_format: Option<String>,
    pub image_width_pixels: Option<u32>,
    pub image_height_pixels: Option<u32>,
    pub image_crop: Option<TitanPdfCanvasImageCrop>,
    pub image_mask: Option<TitanPdfCanvasImageMask>,
    pub opacity: f64,
    pub blend_mode: TitanPdfCanvasBlendMode,
    /// The optional-content layers that decide whether this element is drawn.
    ///
    /// Empty for the ordinary case of a page that draws unconditionally. These
    /// join `TitanPdfLayer.id` from `pdfLayers`, so a layer panel can
    /// highlight what a layer owns, and toggling a layer can be previewed on
    /// the canvas without reopening the document.
    ///
    /// More than one id means an `/OCMD` gathers several groups under a single
    /// visibility policy; the element follows the combined result reported in
    /// `layerHidden`, not any one group's own switch.
    pub layer_ids: Vec<u32>,
    /// The layer's name, for labelling the element. `null` when nothing
    /// encloses it, and when an `/OCMD` gathers more than one group.
    pub layer_name: Option<String>,
    /// True when the document's default configuration says not to paint this.
    ///
    /// **A renderer that ignores this draws content the file hides.** It is
    /// not the same question as `invisible`, which is text drawn in rendering
    /// mode 3 and is about a search layer rather than a layer switch.
    pub layer_hidden: bool,
    /// The path this element draws, in display coordinates and drawing order.
    ///
    /// Empty for everything that is not a `vectorPath`. `bounds` is only the
    /// box around these points: a canvas with the box alone draws a rectangle
    /// where a diagonal line belongs. Curves contribute their control points
    /// as vertices, so a curve renders as the polyline through them.
    pub path_points: Vec<TitanPdfCanvasPoint>,
    /// How the path is painted. `null` for everything that is not a path.
    pub path_paint: Option<TitanPdfCanvasPathPaint>,
    /// The innermost clipping path in force when this was drawn, in display
    /// coordinates. Empty when nothing clips it.
    ///
    /// PDF *intersects* nested clips and this is only the innermost shape, so
    /// drawing exactly this can show content an enclosing clip would have
    /// removed. `clipBounds` is the true intersection of every clip in force:
    /// exact for the ordinary rectangular case, and a correct culling box
    /// always.
    pub clip_points: Vec<TitanPdfCanvasPoint>,
    /// The intersection of every clip in force. `null` when unclipped; a zero
    /// width or height means nothing of this element is visible.
    pub clip_bounds: Option<TitanPdfCanvasBounds>,
}

impl From<&PdfCanvasElement> for TitanPdfCanvasElement {
    fn from(value: &PdfCanvasElement) -> Self {
        Self {
            id: value.id,
            page_index: value.page_index,
            kind: value.kind.into(),
            origin: value.origin.into(),
            bounds: value.bounds.into(),
            source_quad: value
                .source_quad
                .as_ref()
                .map(|quad| quad.iter().copied().map(Into::into).collect()),
            rotation_degrees: value.rotation_degrees,
            z_index: value.z_index,
            locked: value.locked,
            group_id: value.group_id,
            decoration_kind: value.decoration_kind.map(Into::into),
            underlay: value.underlay,
            text: value.text.clone(),
            font_name: value.font_name.clone(),
            font_size: value.font_size,
            color: value.color.map(Into::into),
            invisible: value.invisible,
            confidence: value.confidence,
            language: value.language.clone(),
            block_index: value.block_index,
            line_index: value.line_index,
            word_index: value.word_index,
            resource_name: value.resource_name.clone(),
            annotation_kind: value.annotation_kind.clone(),
            link_target: value.link_target.as_ref().map(Into::into),
            reply_to: value.reply_to,
            annotation_style: value.annotation_style().map(Into::into),
            image_format: value.image.as_ref().map(|image| image.format.to_string()),
            image_width_pixels: value.image.as_ref().map(|image| image.width),
            image_height_pixels: value.image.as_ref().map(|image| image.height),
            image_crop: value.image_crop.map(Into::into),
            image_mask: value.image_mask.map(Into::into),
            opacity: value.opacity,
            blend_mode: value.blend_mode.into(),
            layer_ids: value.layer_ids.clone(),
            layer_name: value.layer_name.clone(),
            layer_hidden: value.layer_hidden,
            path_points: value.path_points.iter().copied().map(Into::into).collect(),
            path_paint: value.path_paint.map(Into::into),
            clip_points: value.clip_points.iter().copied().map(Into::into).collect(),
            clip_bounds: value.clip_bounds.map(Into::into),
        }
    }
}

impl From<PdfCanvasElement> for TitanPdfCanvasElement {
    fn from(value: PdfCanvasElement) -> Self {
        Self::from(&value)
    }
}

/// An embedded image's own bytes, for showing it without rendering the page.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfCanvasImagePreview {
    /// `"jpeg"` or `"png"`. Both decode natively on Android and iOS.
    pub format: String,
    #[serde(with = "serde_bytes")]
    pub bytes: Vec<u8>,
    /// The image's natural size, to scale from when decoding.
    pub width_pixels: u32,
    pub height_pixels: u32,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfCanvasPage {
    pub index: u32,
    pub width: f64,
    pub height: f64,
    pub rotate: i32,
    pub needs_ocr: bool,
    pub ocr_complete: bool,
    pub mode: TitanPdfCanvasPageMode,
    pub text_start: u32,
    pub text_end: u32,
    pub text: String,
    pub elements: Vec<TitanPdfCanvasElement>,
}

impl From<&PdfCanvasPage> for TitanPdfCanvasPage {
    fn from(value: &PdfCanvasPage) -> Self {
        Self {
            index: value.index,
            width: value.width,
            height: value.height,
            rotate: value.rotate,
            needs_ocr: value.needs_ocr,
            ocr_complete: value.ocr_complete,
            mode: value.mode.into(),
            text_start: value.text_start,
            text_end: value.text_end,
            text: value.text().to_string(),
            elements: value.elements.iter().map(Into::into).collect(),
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TitanPdfCanvasPageMode {
    Original,
    EditableBlank,
}

impl From<PdfCanvasPageMode> for TitanPdfCanvasPageMode {
    fn from(value: PdfCanvasPageMode) -> Self {
        match value {
            PdfCanvasPageMode::Original => Self::Original,
            PdfCanvasPageMode::EditableBlank => Self::EditableBlank,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfOcrPagePlan {
    pub page_index: u32,
    pub width_points: f64,
    pub height_points: f64,
    pub rotate: i32,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfOcrPlan {
    pub document_revision: u64,
    pub source_fingerprint: String,
    pub pages: Vec<TitanPdfOcrPagePlan>,
}

impl From<PdfOcrPlan> for TitanPdfOcrPlan {
    fn from(value: PdfOcrPlan) -> Self {
        Self {
            document_revision: value.document_revision,
            source_fingerprint: value.source_fingerprint,
            pages: value
                .pages
                .into_iter()
                .map(|page| TitanPdfOcrPagePlan {
                    page_index: page.page_index,
                    width_points: page.width_points,
                    height_points: page.height_points,
                    rotate: page.rotate,
                })
                .collect(),
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfOcrBox {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl From<TitanPdfOcrBox> for PdfOcrBox {
    fn from(value: TitanPdfOcrBox) -> Self {
        Self {
            left: value.left,
            top: value.top,
            right: value.right,
            bottom: value.bottom,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfOcrWord {
    pub text: String,
    pub bounds: TitanPdfOcrBox,
    pub confidence: Option<f64>,
    pub language: Option<String>,
    pub rotation_degrees: Option<f64>,
}

impl From<TitanPdfOcrWord> for PdfOcrWord {
    fn from(value: TitanPdfOcrWord) -> Self {
        Self {
            text: value.text,
            bounds: value.bounds.into(),
            confidence: value.confidence,
            language: value.language,
            rotation_degrees: value.rotation_degrees,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfOcrLine {
    pub text: String,
    pub bounds: TitanPdfOcrBox,
    pub confidence: Option<f64>,
    pub language: Option<String>,
    pub rotation_degrees: Option<f64>,
    pub words: Vec<TitanPdfOcrWord>,
}

impl From<TitanPdfOcrLine> for PdfOcrLine {
    fn from(value: TitanPdfOcrLine) -> Self {
        Self {
            text: value.text,
            bounds: value.bounds.into(),
            confidence: value.confidence,
            language: value.language,
            rotation_degrees: value.rotation_degrees,
            words: value.words.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfOcrBlock {
    pub bounds: TitanPdfOcrBox,
    pub lines: Vec<TitanPdfOcrLine>,
}

impl From<TitanPdfOcrBlock> for PdfOcrBlock {
    fn from(value: TitanPdfOcrBlock) -> Self {
        Self {
            bounds: value.bounds.into(),
            lines: value.lines.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfOcrPageResult {
    pub page_index: u32,
    pub image_width: u32,
    pub image_height: u32,
    pub engine: String,
    pub script: Option<String>,
    pub blocks: Vec<TitanPdfOcrBlock>,
}

impl From<TitanPdfOcrPageResult> for PdfOcrPageResult {
    fn from(value: TitanPdfOcrPageResult) -> Self {
        Self {
            page_index: value.page_index,
            image_width: value.image_width,
            image_height: value.image_height,
            engine: value.engine,
            script: value.script,
            blocks: value.blocks.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfOcrApplyOutcome {
    pub pages_applied: u32,
    pub words_added: u32,
    pub remaining_pages: u32,
    pub text: String,
}

impl From<PdfOcrApplyOutcome> for TitanPdfOcrApplyOutcome {
    fn from(value: PdfOcrApplyOutcome) -> Self {
        Self {
            pages_applied: value.pages_applied,
            words_added: value.words_added,
            remaining_pages: value.remaining_pages,
            text: value.text,
        }
    }
}

/// Replace `[start, end)` of the document text with `replacement`, in UTF-16
/// code units.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfCanvasTextPatch {
    pub start: u32,
    pub end: u32,
    pub replacement: String,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfCanvasEditOutcome {
    pub element: Option<TitanPdfCanvasElement>,
    pub page_index: u32,
    /// How the document text changed. Apply this to the copy you already hold.
    ///
    /// `null` means the change was structural and every offset after it moved,
    /// so re-read the text with `fullText`. Sending the whole document back on
    /// every edit copies it in full on the synchronous per-keystroke path.
    pub text_patch: Option<TitanPdfCanvasTextPatch>,
    pub can_undo: bool,
    pub can_redo: bool,
}

impl From<PdfCanvasEditOutcome> for TitanPdfCanvasEditOutcome {
    fn from(value: PdfCanvasEditOutcome) -> Self {
        Self {
            element: value.element.map(Into::into),
            page_index: value.page_index,
            text_patch: value.text_patch.map(|patch| TitanPdfCanvasTextPatch {
                start: patch.start,
                end: patch.end,
                replacement: patch.replacement,
            }),
            can_undo: value.can_undo,
            can_redo: value.can_redo,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfCanvasBatchEditOutcome {
    pub elements: Vec<TitanPdfCanvasElement>,
    pub page_index: u32,
    pub text_patch: Option<TitanPdfCanvasTextPatch>,
    pub can_undo: bool,
    pub can_redo: bool,
    pub applied_delta_x: f64,
    pub applied_delta_y: f64,
    pub vertical_guide: Option<f64>,
    pub horizontal_guide: Option<f64>,
}

impl From<PdfCanvasBatchEditOutcome> for TitanPdfCanvasBatchEditOutcome {
    fn from(value: PdfCanvasBatchEditOutcome) -> Self {
        Self {
            elements: value.elements.into_iter().map(Into::into).collect(),
            page_index: value.page_index,
            text_patch: value.text_patch.map(|patch| TitanPdfCanvasTextPatch {
                start: patch.start,
                end: patch.end,
                replacement: patch.replacement,
            }),
            can_undo: value.can_undo,
            can_redo: value.can_redo,
            applied_delta_x: value.applied_delta_x,
            applied_delta_y: value.applied_delta_y,
            vertical_guide: value.vertical_guide,
            horizontal_guide: value.horizontal_guide,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfDocumentEditOutcome {
    pub elements: Vec<TitanPdfCanvasElement>,
    pub page_indices: Vec<u32>,
    pub text_patch: Option<TitanPdfCanvasTextPatch>,
    pub can_undo: bool,
    pub can_redo: bool,
}

impl From<PdfDocumentEditOutcome> for TitanPdfDocumentEditOutcome {
    fn from(value: PdfDocumentEditOutcome) -> Self {
        Self {
            elements: value.elements.into_iter().map(Into::into).collect(),
            page_indices: value.page_indices,
            text_patch: value.text_patch.map(|patch| TitanPdfCanvasTextPatch {
                start: patch.start,
                end: patch.end,
                replacement: patch.replacement,
            }),
            can_undo: value.can_undo,
            can_redo: value.can_redo,
        }
    }
}

#[frb(sync)]
pub fn pdf_canvas_page_count(id: u32) -> Result<u32, String> {
    document::with_document(id, |document| {
        document.pdf_canvas_pages().map(|pages| pages.len())
    })
    .map_err(|error| error.to_string())?
    .map(|count| count.min(u32::MAX as usize) as u32)
    .map_err(|error| error.to_string())
}

#[frb(sync)]
pub fn pdf_canvas_page(id: u32, page_index: u32) -> Result<TitanPdfCanvasPage, String> {
    document::with_document(id, |document| {
        document.pdf_canvas_page(page_index).map(Into::into)
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[frb(sync)]
pub fn pdf_canvas_hit_test(
    id: u32,
    page_index: u32,
    x: f64,
    y: f64,
) -> Result<Vec<TitanPdfCanvasElement>, String> {
    document::with_document(id, |document| {
        document
            .pdf_canvas_hit_test(page_index, PdfCanvasPoint { x, y })
            .map(|elements| elements.into_iter().map(Into::into).collect())
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

/// The canvas objects overlapping a viewport, one window at a time.
///
/// Use this rather than reading a whole page's `elements` when the page may be
/// a scan: OCR can put hundreds of thousands of recognised words on one page,
/// and copying all of them across the bridge to paint one screenful is a large
/// allocation on both sides.
///
/// Results are ordered by stacking, so successive windows do not interleave.
#[frb(sync)]
pub fn pdf_canvas_elements_in(
    id: u32,
    page_index: u32,
    viewport: TitanPdfCanvasBounds,
    offset: u32,
    limit: u32,
) -> Result<Vec<TitanPdfCanvasElement>, String> {
    document::with_document(id, |document| {
        document
            .pdf_canvas_elements_in(page_index, viewport.into(), offset, limit)
            .map(|elements| elements.into_iter().map(Into::into).collect())
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

/// How many objects overlap that viewport, so a caller can size its paging.
#[frb(sync)]
pub fn pdf_canvas_count_elements_in(
    id: u32,
    page_index: u32,
    viewport: TitanPdfCanvasBounds,
) -> Result<u32, String> {
    document::with_document(id, |document| {
        document.pdf_canvas_count_elements_in(page_index, viewport.into())
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[frb(sync)]
pub fn pdf_ocr_plan(id: u32) -> Result<TitanPdfOcrPlan, String> {
    document::with_document(id, |document| document.pdf_ocr_plan().map(Into::into))
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

pub fn apply_pdf_ocr(
    id: u32,
    expected_revision: u64,
    expected_fingerprint: String,
    results: Vec<TitanPdfOcrPageResult>,
) -> Result<TitanPdfOcrApplyOutcome, String> {
    document::with_document_mut(id, |document| {
        document
            .apply_pdf_ocr(
                expected_revision,
                &expected_fingerprint,
                results.into_iter().map(Into::into).collect(),
            )
            .map(Into::into)
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[frb(sync)]
pub fn replace_pdf_canvas_text(
    id: u32,
    element_id: u32,
    text: String,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| {
        document.replace_pdf_canvas_text(element_id, text)
    })
}

#[frb(sync)]
pub fn transform_pdf_canvas_element(
    id: u32,
    element_id: u32,
    bounds: TitanPdfCanvasBounds,
    rotation_degrees: f64,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| {
        document.transform_pdf_canvas_element(element_id, bounds.into(), rotation_degrees)
    })
}

/// Place an image or form by its four corners.
///
/// The general form of `transform_pdf_canvas_element`. A bounding box and an
/// angle cannot describe a sheared object, so rotating one is expressed here.
/// The corners must form a parallelogram: a PDF content stream places an
/// XObject with an affine matrix, which has no perspective term.
#[frb(sync)]
pub fn set_pdf_canvas_element_quad(
    id: u32,
    element_id: u32,
    quad: Vec<TitanPdfCanvasPoint>,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| {
        document.set_pdf_canvas_element_quad(element_id, quad.into_iter().map(Into::into).collect())
    })
}

#[frb(sync)]
pub fn set_pdf_canvas_z_index(
    id: u32,
    element_id: u32,
    z_index: i32,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| {
        document.set_pdf_canvas_z_index(element_id, z_index)
    })
}

#[frb(sync)]
pub fn set_pdf_canvas_locked(
    id: u32,
    element_id: u32,
    locked: bool,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| {
        document.set_pdf_canvas_locked(element_id, locked)
    })
}

#[frb(sync)]
pub fn delete_pdf_canvas_element(
    id: u32,
    element_id: u32,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| {
        document.delete_pdf_canvas_element(element_id)
    })
}

#[frb(sync)]
pub fn duplicate_pdf_canvas_element(
    id: u32,
    element_id: u32,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| {
        document.duplicate_pdf_canvas_element(element_id)
    })
}

/// Rubber-band selection in displayed page coordinates, front-most first.
#[frb(sync)]
pub fn select_pdf_canvas_elements(
    id: u32,
    page_index: u32,
    bounds: TitanPdfCanvasBounds,
    fully_contained: bool,
) -> Result<Vec<TitanPdfCanvasElement>, String> {
    document::with_document(id, |document| {
        document
            .select_pdf_canvas_elements(page_index, bounds.into(), fully_contained)
            .map(|elements| elements.into_iter().map(Into::into).collect())
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

/// The picture behind an image element, as bytes a UI can decode directly.
///
/// **Async, unlike the rest of the canvas reads.** A JPEG comes back untouched,
/// but a Flate-stored image is inflated and re-encoded as a PNG, which is real
/// work on a photograph and does not belong on the gesture path.
///
/// These are the file's own pixels, not a rasterisation of the page, so a
/// thumbnail strip does not need to render whole pages. The bytes are full
/// size: both platforms decode straight to a requested size, so sampling them
/// there is cheaper than decoding twice. `widthPixels`/`heightPixels` give the
/// natural size to scale from.
pub async fn pdf_canvas_image_preview(
    id: u32,
    element_id: u32,
) -> Result<TitanPdfCanvasImagePreview, String> {
    document::with_document(id, |document| document.pdf_canvas_image_preview(element_id))
        .map_err(|error| error.to_string())?
        .map(
            |(format, bytes, width_pixels, height_pixels)| TitanPdfCanvasImagePreview {
                format,
                bytes,
                width_pixels,
                height_pixels,
            },
        )
        .map_err(|error| error.to_string())
}

/// Expand one selected object to every member of its persistent group. An
/// ungrouped object returns a one-item list.
#[frb(sync)]
pub fn pdf_canvas_group_members(
    id: u32,
    element_id: u32,
) -> Result<Vec<TitanPdfCanvasElement>, String> {
    document::with_document(id, |document| {
        document
            .pdf_canvas_group_members(element_id)
            .map(|elements| elements.into_iter().map(Into::into).collect())
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

/// How the lines of a text block sit against its edges.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TitanPdfTextAlignment {
    Left,
    Center,
    Right,
    Justify,
}

impl From<TitanPdfTextAlignment> for PdfTextAlignment {
    fn from(value: TitanPdfTextAlignment) -> Self {
        match value {
            TitanPdfTextAlignment::Left => Self::Left,
            TitanPdfTextAlignment::Center => Self::Center,
            TitanPdfTextAlignment::Right => Self::Right,
            TitanPdfTextAlignment::Justify => Self::Justify,
        }
    }
}

impl From<PdfTextAlignment> for TitanPdfTextAlignment {
    fn from(value: PdfTextAlignment) -> Self {
        match value {
            PdfTextAlignment::Left => Self::Left,
            PdfTextAlignment::Center => Self::Center,
            PdfTextAlignment::Right => Self::Right,
            PdfTextAlignment::Justify => Self::Justify,
        }
    }
}

/// One line of a text block.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfTextBlockLine {
    pub bounds: TitanPdfCanvasBounds,
    /// Baseline, in page points from the top.
    pub baseline: f64,
    pub element_ids: Vec<u32>,
    pub text: String,
}

impl From<PdfTextBlockLine> for TitanPdfTextBlockLine {
    fn from(value: PdfTextBlockLine) -> Self {
        Self {
            bounds: value.bounds.into(),
            baseline: value.baseline,
            element_ids: value.element_ids,
            text: value.text,
        }
    }
}

/// A paragraph, heading, list item or table cell: what an editor boxes, selects
/// and rewrites as one thing, however many runs the file draws it with.
///
/// Hand `elementIds` back unchanged to `replacePdfCanvasTextBlock` or
/// `movePdfCanvasTextBlock`. After either, read the page's blocks again: the
/// block's runs, and so its ids, are new.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfTextBlock {
    pub id: u32,
    pub page_index: u32,
    /// The box the block covers on the page.
    pub bounds: TitanPdfCanvasBounds,
    /// Clockwise degrees the block's lines run at: 0 for level text, 270 for
    /// text running up the page.
    pub rotation_degrees: f64,
    /// The block's box in its own frame, placed so that turning it by
    /// `rotation_degrees` about its centre sets it on the page: what an editor
    /// draws, turned. Lines' boxes and baselines are in this frame. The same
    /// as `bounds` for level text.
    pub frame: TitanPdfCanvasBounds,
    /// The block's text, with soft line breaks read as spaces and explicit
    /// ones as `\n`.
    pub text: String,
    pub element_ids: Vec<u32>,
    pub lines: Vec<TitanPdfTextBlockLine>,
    pub font_name: Option<String>,
    pub font_size: f64,
    pub color: Option<TitanPdfCanvasColor>,
    /// Baseline to baseline.
    pub line_height: f64,
    pub alignment: TitanPdfTextAlignment,
    pub first_line_indent: f64,
    /// Only a bullet or a list number.
    pub list_marker: bool,
    /// The style of the font most of the text is drawn with, so an editor can
    /// show what is being typed in something like it.
    pub bold: bool,
    pub italic: bool,
    pub serif: bool,
    pub monospace: bool,
    /// That font's name across the document, family and weight (1–1000).
    pub font_key: Option<String>,
    pub font_family: Option<String>,
    pub font_weight: u32,
    /// How every stretch of the text is drawn, in order, covering all of it:
    /// each word in its own face, weight, slant, spacing and lines.
    pub spans: Vec<TitanPdfTextSpan>,
    /// Why this block cannot be rewritten, when it cannot.
    pub refusal: Option<String>,
}

impl From<PdfTextBlock> for TitanPdfTextBlock {
    fn from(value: PdfTextBlock) -> Self {
        Self {
            id: value.id,
            page_index: value.page_index,
            bounds: value.bounds.into(),
            rotation_degrees: value.rotation_degrees,
            frame: value.frame.into(),
            text: value.text,
            element_ids: value.element_ids,
            lines: value.lines.into_iter().map(Into::into).collect(),
            font_name: value.font_name,
            font_size: value.font_size,
            color: value.color.map(Into::into),
            line_height: value.line_height,
            alignment: value.alignment.into(),
            first_line_indent: value.first_line_indent,
            list_marker: value.list_marker,
            bold: value.bold,
            italic: value.italic,
            serif: value.serif,
            monospace: value.monospace,
            font_key: value.font_key,
            font_family: value.font_family,
            font_weight: value.font_weight as u32,
            spans: value.spans.into_iter().map(Into::into).collect(),
            refusal: value.refusal,
        }
    }
}

/// How a stretch of a block's text is drawn.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfTextSpan {
    /// Where the stretch starts and ends in the block's text, in UTF-16 code
    /// units.
    pub start: u32,
    pub end: u32,
    /// The document font that draws it, for [`pdf_document_font_program`];
    /// `None` for a standard face or one the device supplied.
    pub font_key: Option<String>,
    pub font_family: Option<String>,
    /// 1 to 1000.
    pub font_weight: u32,
    pub italic: bool,
    pub serif: bool,
    pub monospace: bool,
    pub font_size: f64,
    pub color: Option<TitanPdfCanvasColor>,
    /// Extra space after each letter and each word, in points.
    pub letter_spacing: f64,
    pub word_spacing: f64,
    /// How much wider than its face draws it the text is set.
    pub horizontal_scale: f64,
    /// How far above the line the text sits, in points; negative is below.
    pub rise: f64,
    pub underline: bool,
    pub strikethrough: bool,
    /// The glyphs are filled; outlined-only text is not.
    pub filled: bool,
    pub outline_color: Option<TitanPdfCanvasColor>,
    pub outline_width: f64,
    pub opacity: f64,
}

impl From<crate::codec::pdf::blocks::PdfTextSpan> for TitanPdfTextSpan {
    fn from(value: crate::codec::pdf::blocks::PdfTextSpan) -> Self {
        Self {
            start: value.start,
            end: value.end,
            font_key: value.font_key,
            font_family: value.font_family,
            font_weight: value.font_weight as u32,
            italic: value.italic,
            serif: value.serif,
            monospace: value.monospace,
            font_size: value.font_size,
            color: value.color.map(Into::into),
            letter_spacing: value.letter_spacing,
            word_spacing: value.word_spacing,
            horizontal_scale: value.horizontal_scale,
            rise: value.rise,
            underline: value.underline,
            strikethrough: value.strikethrough,
            filled: value.filled,
            outline_color: value.outline_color.map(Into::into),
            outline_width: value.outline_width,
            opacity: value.opacity,
        }
    }
}

/// Formatting asked for over a stretch of a block's new text. A property left
/// `None` stays as the text around it has it.
///
/// This is everything an editor can change about how a stretch of text is
/// drawn. A caller switching one thing on fills in that one field and leaves
/// the rest `None`; the text keeps the face, size, colour and spacing it has.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfTextFormat {
    /// In UTF-16 code units of the new text.
    pub start: u32,
    pub end: u32,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub strikethrough: Option<bool>,
    /// A family from [`pdf_canvas_fonts`]. One nothing answers to is ignored,
    /// so text is never moved into a face that does not exist.
    pub font_family: Option<String>,
    /// Points.
    pub font_size: Option<f64>,
    pub color: Option<TitanPdfCanvasColor>,
    /// Extra space after each letter, in points: tracking. Negative sets the
    /// letters tighter than the face draws them.
    pub letter_spacing: Option<f64>,
    /// How much wider than its face draws it the text is set: 1 as designed,
    /// below 1 condensed, above 1 extended.
    pub horizontal_scale: Option<f64>,
    /// How far above the line the text sits, in points; negative is below. A
    /// superscript or a subscript is this together with a smaller size.
    pub rise: Option<f64>,
    /// 0 is invisible, 1 solid.
    pub opacity: Option<f64>,
    /// The width, in points, of the outline stroked round the glyphs; 0 takes
    /// it away.
    pub outline_width: Option<f64>,
    /// What that outline is stroked in; the text's own colour when unset.
    pub outline_color: Option<TitanPdfCanvasColor>,
}

impl From<TitanPdfTextFormat> for crate::codec::pdf::blocks::PdfTextFormat {
    fn from(value: TitanPdfTextFormat) -> Self {
        Self {
            start: value.start,
            end: value.end,
            bold: value.bold,
            italic: value.italic,
            underline: value.underline,
            strikethrough: value.strikethrough,
            font_family: value.font_family,
            font_size: value.font_size,
            color: value.color.map(Into::into),
            letter_spacing: value.letter_spacing,
            horizontal_scale: value.horizontal_scale,
            rise: value.rise,
            opacity: value.opacity,
            outline_width: value.outline_width,
            outline_color: value.outline_color.map(Into::into),
        }
    }
}

/// How a block as a whole is set: what an editor's paragraph controls change.
/// A property left `None` stays as the block already has it.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfTextLayout {
    pub alignment: Option<TitanPdfTextAlignment>,
    /// Baseline to baseline, in points. Left unset, the block's own pitch
    /// follows the size of its largest text.
    pub line_height: Option<f64>,
    /// How far the first line starts right of the others, in points; negative
    /// hangs it left, the way a list item's marker hangs.
    pub first_line_indent: Option<f64>,
}

impl From<TitanPdfTextLayout> for crate::codec::pdf::blocks::PdfTextLayout {
    fn from(value: TitanPdfTextLayout) -> Self {
        Self {
            alignment: value.alignment.map(Into::into),
            line_height: value.line_height,
            first_line_indent: value.first_line_indent,
        }
    }
}

/// Where a face text can be set in comes from.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TitanPdfFontSource {
    /// One of the document's own fonts: text set in it matches the page.
    Document,
    /// A standard PDF face, which every reader supplies.
    Standard,
    /// A font registered with the document by [`register_pdf_font`].
    Registered,
    /// A family of the open font library: fetched the first time text is set
    /// in it. See [`pdf_fonts_wanted`].
    Library,
}

impl From<crate::codec::pdf::canvas::PdfFontSource> for TitanPdfFontSource {
    fn from(value: crate::codec::pdf::canvas::PdfFontSource) -> Self {
        use crate::codec::pdf::canvas::PdfFontSource;
        match value {
            PdfFontSource::Document => Self::Document,
            PdfFontSource::Standard => Self::Standard,
            PdfFontSource::Registered => Self::Registered,
            PdfFontSource::Library => Self::Library,
        }
    }
}

/// A family text can be set in: see [`pdf_canvas_fonts`].
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfFontChoice {
    /// The name to pass as [`TitanPdfTextFormat::font_family`].
    pub family: String,
    pub source: TitanPdfFontSource,
    /// Whether the family has a real bold or italic face here. Where it does
    /// not, asking for one still works: the weight or the slant is drawn on.
    pub has_bold: bool,
    pub has_italic: bool,
    /// For a library family, its kind: "Sans Serif", "Serif", "Display",
    /// "Handwriting" or "Monospace".
    pub category: Option<String>,
    /// A library family none of whose faces has been fetched yet.
    pub needs_download: bool,
}

impl From<crate::codec::pdf::canvas::PdfFontChoice> for TitanPdfFontChoice {
    fn from(value: crate::codec::pdf::canvas::PdfFontChoice) -> Self {
        Self {
            family: value.family,
            source: value.source.into(),
            has_bold: value.has_bold,
            has_italic: value.has_italic,
            category: value.category,
            needs_download: value.needs_download,
        }
    }
}

/// A face of the open font library: where its file is, and what to hand it
/// over as once fetched ([`install_library_font`]).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfLibraryFace {
    /// The face's name to the engine: family, colon, weight, and `i` for an
    /// italic.
    pub id: String,
    pub family: String,
    pub weight: u32,
    pub italic: bool,
    /// Where to fetch the file.
    pub url: String,
    /// The file's SHA-256, lowercase hex: the engine refuses any other file.
    pub sha256: String,
    /// The file's size, to say how much a fetch costs.
    pub bytes: u32,
}

impl From<crate::codec::pdf::library::LibraryFaceInfo> for TitanPdfLibraryFace {
    fn from(value: crate::codec::pdf::library::LibraryFaceInfo) -> Self {
        Self {
            id: value.id,
            family: value.family,
            weight: u32::from(value.weight),
            italic: value.italic,
            url: value.url,
            sha256: value.sha256,
            bytes: value.bytes,
        }
    }
}

/// The faces of the open font library rewriting a block would draw with that
/// have not been fetched yet: a family chosen from the library, letters the
/// document's own fonts lack drawn in their own family, a real bold or italic
/// the document does not have, the faces a scan's words look like. Fetch
/// them, hand each over with [`install_library_font`], then commit the edit
/// with the same arguments ([`replace_pdf_canvas_text_block_formatted`]). An
/// edit committed without them is drawn as it was before the library.
#[frb(sync)]
pub fn pdf_fonts_wanted(
    id: u32,
    element_ids: Vec<u32>,
    text: String,
    formats: Vec<TitanPdfTextFormat>,
) -> Result<Vec<TitanPdfLibraryFace>, String> {
    document::with_document(id, |document| {
        document.pdf_fonts_wanted(
            element_ids,
            text,
            formats.into_iter().map(Into::into).collect(),
        )
    })
    .map_err(|error| error.to_string())?
    .map(|faces| faces.into_iter().map(Into::into).collect())
    .map_err(|error| error.to_string())
}

/// Hand over a fetched face of the open font library, for every document. It
/// must be the file the library names: its SHA-256 is checked.
#[frb(sync)]
pub fn install_library_font(face_id: String, bytes: Vec<u8>) -> Result<(), String> {
    crate::codec::pdf::library::FontLibrary::current()
        .install_face(&face_id, bytes)
        .map_err(|error| error.to_string())
}

/// A font file text falls back on, as [`install_fallback_fonts`] takes it.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanFallbackFace {
    /// The file on this device.
    pub path: String,
    /// The face's place in its file, for a collection.
    pub index: u32,
    /// The BCP-47 languages the face is for, most preferred first.
    pub languages: Vec<String>,
}

/// Use `faces` as the fonts text falls back on, in the order given, for a
/// device whose own fonts the engine does not read (anything but Android).
///
/// Says whether they were taken: fallback fonts are settled the first time the
/// engine looks for one, so this has to come before any document is opened.
#[frb(sync)]
pub fn install_fallback_fonts(faces: Vec<TitanFallbackFace>) -> bool {
    use crate::codec::pdf::fontset::SystemFonts;
    SystemFonts::install(SystemFonts::from_faces(
        faces
            .into_iter()
            .map(|face| (face.path.into(), face.index, face.languages)),
    ))
}

/// Every face of one of the library's families, fetched or not: for an editor
/// that shows text in a family as it is typed.
#[frb(sync)]
pub fn pdf_library_font_faces(family: String) -> Vec<TitanPdfLibraryFace> {
    crate::codec::pdf::library::FontLibrary::current()
        .family_named(&family)
        .map(|family| family.faces.iter().map(|face| face.info().into()).collect())
        .unwrap_or_default()
}

/// The families text in this document can be set in, for an editor's font
/// list: the document's own fonts first, then the standard PDF faces, then
/// whatever [`register_pdf_font`] has added.
#[frb(sync)]
pub fn pdf_canvas_fonts(id: u32) -> Result<Vec<TitanPdfFontChoice>, String> {
    document::with_document(id, |document| document.pdf_available_fonts())
        .map_err(|error| error.to_string())?
        .map(|fonts| fonts.into_iter().map(Into::into).collect())
        .map_err(|error| error.to_string())
}

/// A font program a document embeds, to show text in.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfFontProgram {
    /// A TrueType program: what a browser's `FontFace` or Flutter's
    /// `FontLoader` loads.
    #[serde(with = "serde_bytes")]
    pub bytes: Vec<u8>,
    pub family: Option<String>,
    pub weight: u32,
    pub italic: bool,
}

/// The text blocks on a page, top to bottom: what an editor should box.
#[frb(sync)]
pub fn pdf_canvas_text_blocks(id: u32, page_index: u32) -> Result<Vec<TitanPdfTextBlock>, String> {
    document::with_document(id, |document| document.pdf_text_blocks(page_index))
        .map_err(|error| error.to_string())?
        .map(|blocks| blocks.into_iter().map(Into::into).collect())
        .map_err(|error| error.to_string())
}

/// [`replace_pdf_canvas_text_block`], with formatting asked for over stretches
/// of the new text and with how the block as a whole is set: what an editor
/// that shows formatting sends back. One undo step.
#[frb(sync)]
pub fn replace_pdf_canvas_text_block_formatted(
    id: u32,
    element_ids: Vec<u32>,
    text: String,
    formats: Vec<TitanPdfTextFormat>,
    layout: Option<TitanPdfTextLayout>,
) -> Result<TitanPdfCanvasBatchEditOutcome, String> {
    canvas_batch_edit(id, |document| {
        document.replace_pdf_text_block_formatted(
            element_ids,
            text,
            formats.into_iter().map(Into::into).collect(),
            layout.map(Into::into),
        )
    })
}

/// The program of a font the document embeds, by the key a span names it
/// with, so a host can show text in it. `None` when Titan cannot hand it out.
#[frb(sync)]
pub fn pdf_document_font_program(
    id: u32,
    font_key: String,
) -> Result<Option<TitanPdfFontProgram>, String> {
    document::with_document(id, |document| document.pdf_document_font_program(&font_key))
        .map_err(|error| error.to_string())?
        .map(|program| {
            program.map(|program| TitanPdfFontProgram {
                bytes: program.bytes,
                family: program.family,
                weight: program.weight as u32,
                italic: program.italic,
            })
        })
        .map_err(|error| error.to_string())
}

/// Rewrite a text block, re-wrapped in its own frame and keeping the style of
/// the text around every change. Empty text deletes the block. One undo step.
#[frb(sync)]
pub fn replace_pdf_canvas_text_block(
    id: u32,
    element_ids: Vec<u32>,
    text: String,
) -> Result<TitanPdfCanvasBatchEditOutcome, String> {
    canvas_batch_edit(id, |document| {
        document.replace_pdf_text_block(element_ids, text)
    })
}

/// Move or resize a text block. A new width re-wraps its text; the height is
/// ignored, since a block is as tall as its text. For text set at an angle,
/// `bounds` is where its `frame` goes: the box it is drawn turned from.
#[frb(sync)]
pub fn move_pdf_canvas_text_block(
    id: u32,
    element_ids: Vec<u32>,
    bounds: TitanPdfCanvasBounds,
) -> Result<TitanPdfCanvasBatchEditOutcome, String> {
    canvas_batch_edit(id, |document| {
        document.move_pdf_text_block(element_ids, bounds.into())
    })
}

#[frb(sync)]
pub fn transform_pdf_canvas_elements(
    id: u32,
    element_ids: Vec<u32>,
    bounds: TitanPdfCanvasBounds,
) -> Result<TitanPdfCanvasBatchEditOutcome, String> {
    canvas_batch_edit(id, |document| {
        document.transform_pdf_canvas_elements(element_ids, bounds.into())
    })
}

#[frb(sync)]
pub fn delete_pdf_canvas_elements(
    id: u32,
    element_ids: Vec<u32>,
) -> Result<TitanPdfCanvasBatchEditOutcome, String> {
    canvas_batch_edit(id, |document| {
        document.delete_pdf_canvas_elements(element_ids)
    })
}

#[frb(sync)]
pub fn duplicate_pdf_canvas_elements(
    id: u32,
    element_ids: Vec<u32>,
) -> Result<TitanPdfCanvasBatchEditOutcome, String> {
    canvas_batch_edit(id, |document| {
        document.duplicate_pdf_canvas_elements(element_ids)
    })
}

#[frb(sync)]
pub fn set_pdf_canvas_elements_locked(
    id: u32,
    element_ids: Vec<u32>,
    locked: bool,
) -> Result<TitanPdfCanvasBatchEditOutcome, String> {
    canvas_batch_edit(id, |document| {
        document.set_pdf_canvas_elements_locked(element_ids, locked)
    })
}

#[frb(sync)]
pub fn group_pdf_canvas_elements(
    id: u32,
    element_ids: Vec<u32>,
) -> Result<TitanPdfCanvasBatchEditOutcome, String> {
    canvas_batch_edit(id, |document| {
        document.group_pdf_canvas_elements(element_ids)
    })
}

#[frb(sync)]
pub fn ungroup_pdf_canvas_elements(
    id: u32,
    element_id: u32,
) -> Result<TitanPdfCanvasBatchEditOutcome, String> {
    canvas_batch_edit(id, |document| {
        document.ungroup_pdf_canvas_elements(element_id)
    })
}

#[frb(sync)]
pub fn align_pdf_canvas_elements(
    id: u32,
    element_ids: Vec<u32>,
    alignment: TitanPdfCanvasAlignment,
) -> Result<TitanPdfCanvasBatchEditOutcome, String> {
    canvas_batch_edit(id, |document| {
        document.align_pdf_canvas_elements(element_ids, alignment.into())
    })
}

#[frb(sync)]
pub fn distribute_pdf_canvas_elements(
    id: u32,
    element_ids: Vec<u32>,
    distribution: TitanPdfCanvasDistribution,
) -> Result<TitanPdfCanvasBatchEditOutcome, String> {
    canvas_batch_edit(id, |document| {
        document.distribute_pdf_canvas_elements(element_ids, distribution.into())
    })
}

#[frb(sync)]
pub fn snap_pdf_canvas_elements(
    id: u32,
    element_ids: Vec<u32>,
    delta_x: f64,
    delta_y: f64,
    tolerance: f64,
    grid_size: Option<f64>,
) -> Result<TitanPdfCanvasBatchEditOutcome, String> {
    canvas_batch_edit(id, |document| {
        document.snap_pdf_canvas_elements(element_ids, delta_x, delta_y, tolerance, grid_size)
    })
}

/// A new paragraph on the page.
///
/// `color` is what the letters are written in; unstated is the PDF default,
/// black. `font_name` is a family from [`pdf_canvas_fonts`], and everything
/// else about how the text is drawn can be changed afterwards with
/// [`replace_pdf_canvas_text_block_formatted`].
#[frb(sync)]
#[allow(clippy::too_many_arguments)]
pub fn add_pdf_canvas_text(
    id: u32,
    page_index: u32,
    bounds: TitanPdfCanvasBounds,
    text: String,
    font_name: Option<String>,
    font_size: f64,
    rotation_degrees: f64,
    color: Option<TitanPdfCanvasColor>,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| {
        document.add_pdf_canvas_text(
            page_index,
            bounds.into(),
            text,
            font_name,
            font_size,
            rotation_degrees,
            color.map(Into::into),
        )
    })
}

/// Register a font so text outside Western European can be written.
///
/// Rust cannot open files, so Flutter picks the font and hands over its bytes.
/// Stays async: the font is parsed and its embedding licence checked here, and
/// a CJK face runs to several megabytes.
///
/// Refuses a font whose licence forbids embedding, and one that is not a
/// readable TrueType/OpenType program: at registration, so the user learns
/// while choosing rather than after typing.
pub fn register_pdf_font(id: u32, bytes: Vec<u8>) -> Result<(), String> {
    document::with_document_mut(id, |document| document.register_pdf_font(bytes))
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

/// Whether Titan could write `text` into this PDF right now.
///
/// Lets the UI say "this needs a font" before the edit is recorded, instead of
/// accepting the typing and refusing the save.
#[frb(sync)]
pub fn pdf_can_write_text(id: u32, text: String) -> Result<bool, String> {
    document::with_document(id, |document| document.pdf_can_write_text(&text))
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

/// Decode and insert an independent JPEG or PNG object. This stays async
/// because image validation and alpha-mask construction are not per-keystroke
/// work and may touch tens of megabytes.
pub fn add_pdf_canvas_image(
    id: u32,
    page_index: u32,
    bounds: TitanPdfCanvasBounds,
    bytes: Vec<u8>,
    rotation_degrees: f64,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| {
        document.add_pdf_canvas_image(page_index, bounds.into(), bytes, rotation_degrees)
    })
}

/// Fit a normalized source window into the image's existing placement and
/// optionally clip it to a rectangle, rounded rectangle, or ellipse.
#[frb(sync)]
pub fn set_pdf_canvas_image_crop_and_mask(
    id: u32,
    element_id: u32,
    crop: Option<TitanPdfCanvasImageCrop>,
    mask: Option<TitanPdfCanvasImageMask>,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| {
        document.set_pdf_canvas_image_crop_and_mask(
            element_id,
            crop.map(Into::into),
            mask.map(Into::into),
        )
    })
}

/// Set isolated image alpha and blend. The graphics state is scoped with `q`
/// and `Q`, so neighbouring page content cannot inherit either value.
#[frb(sync)]
pub fn set_pdf_canvas_image_style(
    id: u32,
    element_id: u32,
    opacity: f64,
    blend_mode: TitanPdfCanvasBlendMode,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| {
        document.set_pdf_canvas_image_style(element_id, opacity, blend_mode.into())
    })
}

/// Replace only an image's pixels, retaining its geometry and styling. This is
/// async for the same reason as insertion: PNG/JPEG validation may touch many
/// megabytes and can construct a soft mask.
pub fn replace_pdf_canvas_image(
    id: u32,
    element_id: u32,
    bytes: Vec<u8>,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| {
        document.replace_pdf_canvas_image(element_id, bytes)
    })
}

/// Add one text watermark to every selected page as a single undoable edit.
#[frb(sync)]
pub fn add_pdf_text_watermark(
    id: u32,
    options: TitanPdfTextWatermarkOptions,
) -> Result<TitanPdfDocumentEditOutcome, String> {
    document_edit(id, |document| {
        document.add_pdf_text_watermark(options.into())
    })
}

/// Add one decoded image watermark across a page selection. Image validation
/// stays off the synchronous edit path.
pub fn add_pdf_image_watermark(
    id: u32,
    options: TitanPdfImageWatermarkOptions,
) -> Result<TitanPdfDocumentEditOutcome, String> {
    document_edit(id, |document| {
        document.add_pdf_image_watermark(options.into())
    })
}

/// Add up to three header and three footer fields per page. The templates
/// understand `{page}` and `{pages}`.
#[frb(sync)]
pub fn add_pdf_headers_and_footers(
    id: u32,
    options: TitanPdfHeaderFooterOptions,
) -> Result<TitanPdfDocumentEditOutcome, String> {
    document_edit(id, |document| {
        document.add_pdf_headers_and_footers(options.into())
    })
}

/// Add page numbers when `zeroPad` is zero, or a Bates sequence when it is
/// positive.
#[frb(sync)]
pub fn add_pdf_page_numbers(
    id: u32,
    options: TitanPdfPageNumberOptions,
) -> Result<TitanPdfDocumentEditOutcome, String> {
    document_edit(id, |document| document.add_pdf_page_numbers(options.into()))
}

#[frb(sync)]
pub fn set_pdf_page_background_color(
    id: u32,
    page_indices: Vec<u32>,
    color: TitanPdfCanvasColor,
) -> Result<TitanPdfDocumentEditOutcome, String> {
    document_edit(id, |document| {
        document.set_pdf_page_background_color(page_indices, color.into())
    })
}

pub fn set_pdf_page_background_image(
    id: u32,
    page_indices: Vec<u32>,
    bytes: Vec<u8>,
    opacity: f64,
) -> Result<TitanPdfDocumentEditOutcome, String> {
    document_edit(id, |document| {
        document.set_pdf_page_background_image(page_indices, bytes, opacity)
    })
}

#[frb(sync)]
pub fn clear_pdf_page_background(
    id: u32,
    page_indices: Vec<u32>,
) -> Result<TitanPdfDocumentEditOutcome, String> {
    document_edit(id, |document| {
        document.clear_pdf_page_background(page_indices)
    })
}

#[frb(sync)]
pub fn remove_pdf_document_decorations(
    id: u32,
    page_indices: Vec<u32>,
    kind: TitanPdfDocumentDecorationKind,
) -> Result<TitanPdfDocumentEditOutcome, String> {
    document_edit(id, |document| {
        document.remove_pdf_document_decorations(page_indices, kind.into())
    })
}

/// Draw freehand strokes onto a page: a signature, an initial, a tick.
///
/// `strokes` holds one list of points per continuous movement of the finger or
/// pen, in displayed page coordinates. A stroke of a single point is a dot.
/// `width` is the line width in points; `color` components run 0.0 to 1.0.
///
/// Synchronous like every other per-gesture edit: the strokes are already in
/// hand when the finger lifts, and writing them is a few hundred bytes of path
/// operators, not image work.
#[frb(sync)]
pub fn add_pdf_canvas_ink(
    id: u32,
    page_index: u32,
    strokes: Vec<Vec<TitanPdfCanvasPoint>>,
    width: f64,
    color: TitanPdfCanvasColor,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| {
        document.add_pdf_canvas_ink(
            page_index,
            strokes
                .into_iter()
                .map(|stroke| stroke.into_iter().map(Into::into).collect())
                .collect(),
            width,
            color.into(),
        )
    })
}

/// Mark up text already on the page: highlight, underline, strike through or
/// squiggle.
///
/// `regions` are the rectangles the marked words occupy, in displayed page
/// coordinates: one per line of the selection, which is what makes a highlight
/// follow the text rather than boxing the whole paragraph.
///
/// A mark is not part of the page's drawing program, so this works on pages
/// Titan refuses to redraw, and the save appends a few hundred bytes rather
/// than a second copy of the page.
#[frb(sync)]
pub fn add_pdf_canvas_markup(
    id: u32,
    page_index: u32,
    kind: TitanPdfMarkupKind,
    regions: Vec<TitanPdfCanvasBounds>,
    style: TitanPdfAnnotationStyle,
    contents: String,
    author: String,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| {
        document.add_pdf_canvas_markup(
            page_index,
            kind.into(),
            regions.into_iter().map(Into::into).collect(),
            style.into(),
            contents,
            author,
        )
    })
}

/// Leave a sticky note at a point on the page.
///
/// The icon is a fixed 20 points square. `contents` is what the reader typed,
/// and every viewer shows it on a click: in any script, because a comment is
/// stored as text rather than drawn.
#[frb(sync)]
pub fn add_pdf_canvas_note(
    id: u32,
    page_index: u32,
    at: TitanPdfCanvasPoint,
    style: TitanPdfAnnotationStyle,
    contents: String,
    author: String,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| {
        document.add_pdf_canvas_note(page_index, at.into(), style.into(), contents, author)
    })
}

/// Draw a rectangle, an ellipse, a line or an arrow.
///
/// `from` and `to` are the opposite corners of a rectangle or ellipse, and the
/// two ends of a line or arrow: the arrowhead is drawn at `to`.
#[frb(sync)]
#[allow(clippy::too_many_arguments)]
pub fn add_pdf_canvas_shape(
    id: u32,
    page_index: u32,
    kind: TitanPdfShapeKind,
    from: TitanPdfCanvasPoint,
    to: TitanPdfCanvasPoint,
    style: TitanPdfAnnotationStyle,
    contents: String,
    author: String,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| {
        document.add_pdf_canvas_shape(
            page_index,
            kind.into(),
            from.into(),
            to.into(),
            style.into(),
            contents,
            author,
        )
    })
}

/// Put a box of text on the page as a mark rather than as page content.
///
/// Unlike `addPdfCanvasText` this leaves the page's drawing program alone, so
/// it works on a page Titan will not redraw, and the box stays a separate
/// object the reader can move or remove later.
///
/// `callout` turns it into a labelled pointer: pass the tip: the point on the
/// page the note is about, and optionally a second point the line bends at.
/// Where the line meets the box is worked out here, so a caller never has to
/// intersect a line with a rectangle. Pass an empty list for a plain box.
#[frb(sync)]
#[allow(clippy::too_many_arguments)]
pub fn add_pdf_canvas_text_box(
    id: u32,
    page_index: u32,
    bounds: TitanPdfCanvasBounds,
    text: String,
    callout: Vec<TitanPdfCanvasPoint>,
    style: TitanPdfAnnotationStyle,
    author: String,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| {
        document.add_pdf_canvas_text_box(
            page_index,
            bounds.into(),
            text,
            callout.into_iter().map(Into::into).collect(),
            style.into(),
            author,
        )
    })
}

/// Draw a closed polygon or an open polyline through a run of points.
///
/// At least two points, in displayed page coordinates. A polygon closes back to
/// the first point and can be filled; a polyline is left open and is stroked
/// whatever `style.fill` says, because a shape that is not closed has no inside.
#[frb(sync)]
pub fn add_pdf_canvas_polygon(
    id: u32,
    page_index: u32,
    closed: bool,
    points: Vec<TitanPdfCanvasPoint>,
    style: TitanPdfAnnotationStyle,
    contents: String,
    author: String,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| {
        document.add_pdf_canvas_polygon(
            page_index,
            if closed {
                PdfAnnotationKind::Polygon
            } else {
                PdfAnnotationKind::PolyLine
            },
            points.into_iter().map(Into::into).collect(),
            style.into(),
            contents,
            author,
        )
    })
}

/// Answer a mark with a written reply.
///
/// The reply sits at the same place as the mark it answers and draws nothing:
/// it belongs in a comment list, where an icon of its own would land exactly on
/// top of the one it replies to. Read the thread back through `replyTo` on each
/// element, which holds the id of the mark being answered.
///
/// Replying to a reply is refused: a thread is a list, not a tree, and the
/// readers that show one flatten it anyway. Reply to the mark itself.
#[frb(sync)]
pub fn add_pdf_canvas_reply(
    id: u32,
    element_id: u32,
    contents: String,
    author: String,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| {
        document.add_pdf_canvas_reply(element_id, contents, author)
    })
}

/// Change how a mark is drawn: its colour, fill, opacity or line width.
///
/// Works on marks Titan made and on marks that came with the file. For the
/// second, Titan has to draw the mark again, because a mark's colour lives in
/// its dictionary *and* in a picture, and every reader shows the picture. That
/// is only possible for kinds Titan can draw: a `/Stamp`, an `/Ink` and
/// anything else whose picture is a picture is refused with that as the reason.
/// `element.annotationStyle` is null exactly when this call would refuse.
#[frb(sync)]
pub fn set_pdf_canvas_annotation_style(
    id: u32,
    element_id: u32,
    style: TitanPdfAnnotationStyle,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| {
        document.set_pdf_canvas_annotation_style(element_id, style.into())
    })
}

/// Stamp a short phrase, "Approved", "Draft", "Paid", inside a border.
///
/// The label is sized to its frame rather than to `style.fontSize`, which caps
/// it: a stamp that overflows its own border reads as a mistake.
#[frb(sync)]
pub fn add_pdf_canvas_stamp(
    id: u32,
    page_index: u32,
    bounds: TitanPdfCanvasBounds,
    label: String,
    style: TitanPdfAnnotationStyle,
    author: String,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| {
        document.add_pdf_canvas_stamp(page_index, bounds.into(), label, style.into(), author)
    })
}

/// Retype the comment on an annotation, whether Titan made it or not.
///
/// `replacePdfCanvasText` on an annotation does the same thing, so a UI that
/// edits "the text of the selected object" needs no special case.
#[frb(sync)]
pub fn set_pdf_canvas_annotation_contents(
    id: u32,
    element_id: u32,
    contents: String,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| {
        document.set_pdf_canvas_annotation_contents(element_id, contents)
    })
}

/// Add an invisible clickable rectangle that opens an absolute URL.
#[frb(sync)]
pub fn add_pdf_canvas_url_link(
    id: u32,
    page_index: u32,
    bounds: TitanPdfCanvasBounds,
    url: String,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| {
        document.add_pdf_canvas_url_link(page_index, bounds.into(), url)
    })
}

/// Add an invisible clickable rectangle that opens another page in this PDF.
#[frb(sync)]
pub fn add_pdf_canvas_page_link(
    id: u32,
    page_index: u32,
    bounds: TitanPdfCanvasBounds,
    target_page_index: u32,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| {
        document.add_pdf_canvas_page_link(page_index, bounds.into(), target_page_index)
    })
}

#[frb(sync)]
pub fn set_pdf_canvas_link_url(
    id: u32,
    element_id: u32,
    url: String,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| {
        document.set_pdf_canvas_link_url(element_id, url)
    })
}

#[frb(sync)]
pub fn set_pdf_canvas_link_page(
    id: u32,
    element_id: u32,
    target_page_index: u32,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| {
        document.set_pdf_canvas_link_page(element_id, target_page_index)
    })
}

/// Point a link at a catalogue destination. The destination itself is managed
/// through the named-destination API; this call only changes the annotation.
#[frb(sync)]
pub fn set_pdf_canvas_link_named_destination(
    id: u32,
    element_id: u32,
    name: String,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| {
        document.set_pdf_canvas_link_named_destination(element_id, name)
    })
}

/// AcroForm fields and every page rectangle where each field is drawn.
#[frb(sync)]
pub fn pdf_form_fields(id: u32) -> Result<Vec<TitanPdfFormField>, String> {
    document::with_document(id, |document| {
        document
            .pdf_form_fields()
            .map(|fields| fields.iter().map(Into::into).collect())
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

/// XFA carries a second form model in XML. Titan exposes the fact so a UI can
/// explain why filling and flattening are unavailable instead of discovering
/// it after the user types.
#[frb(sync)]
pub fn pdf_form_has_xfa(id: u32) -> Result<bool, String> {
    document::with_document(id, |document| document.pdf_form_has_xfa())
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

#[frb(sync)]
pub fn set_pdf_form_text(
    id: u32,
    field_id: u32,
    value: String,
) -> Result<TitanPdfFormField, String> {
    document::with_document_mut(id, |document| {
        document.set_pdf_form_text(field_id, value).map(Into::into)
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[frb(sync)]
pub fn set_pdf_form_checked(
    id: u32,
    field_id: u32,
    checked: bool,
) -> Result<TitanPdfFormField, String> {
    document::with_document_mut(id, |document| {
        document
            .set_pdf_form_checked(field_id, checked)
            .map(Into::into)
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[frb(sync)]
pub fn set_pdf_form_button_value(
    id: u32,
    field_id: u32,
    value: String,
) -> Result<TitanPdfFormField, String> {
    document::with_document_mut(id, |document| {
        document
            .set_pdf_form_button_value(field_id, value)
            .map(Into::into)
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[frb(sync)]
pub fn set_pdf_form_choices(
    id: u32,
    field_id: u32,
    values: Vec<String>,
) -> Result<TitanPdfFormField, String> {
    document::with_document_mut(id, |document| {
        document
            .set_pdf_form_choices(field_id, values)
            .map(Into::into)
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[frb(sync)]
pub fn clear_pdf_form_field(id: u32, field_id: u32) -> Result<TitanPdfFormField, String> {
    document::with_document_mut(id, |document| {
        document.clear_pdf_form_field(field_id).map(Into::into)
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[frb(sync)]
pub fn flatten_pdf_form(id: u32) -> Result<u64, String> {
    document::with_document_mut(id, |document| document.flatten_pdf_form())
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

#[frb(sync)]
pub fn undo_pdf_form(id: u32) -> Result<u64, String> {
    document::with_document_mut(id, |document| document.undo_pdf_form())
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

#[frb(sync)]
pub fn redo_pdf_form(id: u32) -> Result<u64, String> {
    document::with_document_mut(id, |document| document.redo_pdf_form())
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

/// Optional-content groups in catalogue order, including the effective default
/// visibility and whether the default configuration locks each toggle.
#[frb(sync)]
pub fn pdf_layers(id: u32) -> Result<Vec<TitanPdfLayer>, String> {
    document::with_document(id, |document| {
        document
            .pdf_layers()
            .map(|layers| layers.into_iter().map(Into::into).collect())
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

/// The page scopes whose optional-content membership can be changed safely.
#[frb(sync)]
pub fn pdf_layer_memberships(id: u32) -> Result<Vec<TitanPdfLayerMembership>, String> {
    document::with_document(id, |document| {
        document
            .pdf_layer_memberships()
            .map(|memberships| memberships.into_iter().map(Into::into).collect())
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

/// The flattened `/StructElem` tree. Rebuild the hierarchy from `parentId`
/// and `siblingIndex`; `mappedRole` has the catalogue `/RoleMap` applied.
#[frb(sync)]
pub fn pdf_structure_nodes(id: u32) -> Result<Vec<TitanPdfStructureNode>, String> {
    document::with_document(id, |document| {
        document
            .pdf_structure_nodes()
            .map(|nodes| nodes.into_iter().map(Into::into).collect())
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

/// Meaningful paint operations with their layers, owning tag and assistive-
/// technology order. These ids belong to this open session only.
#[frb(sync)]
pub fn pdf_structured_content(id: u32) -> Result<Vec<TitanPdfStructuredContent>, String> {
    document::with_document(id, |document| {
        document
            .pdf_structured_content()
            .map(|content| content.into_iter().map(Into::into).collect())
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[frb(sync)]
pub fn set_pdf_layer_visible(
    id: u32,
    layer_id: u32,
    visible: bool,
) -> Result<TitanPdfLayer, String> {
    document::with_document_mut(id, |document| {
        document
            .set_pdf_layer_visible(layer_id, visible)
            .map(Into::into)
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[frb(sync)]
pub fn set_pdf_layer_membership(
    id: u32,
    membership_id: u32,
    layer_ids: Vec<u32>,
) -> Result<TitanPdfLayerMembership, String> {
    document::with_document_mut(id, |document| {
        document
            .set_pdf_layer_membership(membership_id, layer_ids)
            .map(Into::into)
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

/// Set image/Figure alternative text. `null` removes it. An untagged image is
/// given a `/Figure` element and MCID during save.
#[frb(sync)]
pub fn set_pdf_content_alt_text(
    id: u32,
    content_id: u32,
    alt_text: Option<String>,
) -> Result<TitanPdfStructuredContent, String> {
    document::with_document_mut(id, |document| {
        document
            .set_pdf_content_alt_text(content_id, alt_text)
            .map(Into::into)
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[frb(sync)]
pub fn set_pdf_structure_node_alt_text(
    id: u32,
    node_id: u32,
    alt_text: Option<String>,
) -> Result<TitanPdfStructureNode, String> {
    document::with_document_mut(id, |document| {
        document
            .set_pdf_structure_node_alt_text(node_id, alt_text)
            .map(Into::into)
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[frb(sync)]
pub fn reorder_pdf_structure_node(
    id: u32,
    node_id: u32,
    parent_id: Option<u32>,
    sibling_index: u32,
) -> Result<TitanPdfStructureNode, String> {
    document::with_document_mut(id, |document| {
        document
            .reorder_pdf_structure_node(node_id, parent_id, sibling_index)
            .map(Into::into)
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

/// The order must contain every meaningful operation on `pageIndex` exactly
/// once. Missing page objects are tagged automatically; nested semantic
/// hierarchies refuse rather than being flattened.
#[frb(sync)]
pub fn set_pdf_page_reading_order(
    id: u32,
    page_index: u32,
    content_ids: Vec<u32>,
) -> Result<u64, String> {
    document::with_document_mut(id, |document| {
        document.set_pdf_page_reading_order(page_index, content_ids)
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[frb(sync)]
pub fn undo_pdf_structure(id: u32) -> Result<u64, String> {
    document::with_document_mut(id, |document| document.undo_pdf_structure())
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

#[frb(sync)]
pub fn redo_pdf_structure(id: u32) -> Result<u64, String> {
    document::with_document_mut(id, |document| document.redo_pdf_structure())
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

/// The bookmark tree in pre-order. `parentId` and `siblingIndex` reconstruct
/// the hierarchy without recursively copying every descendant.
#[frb(sync)]
pub fn pdf_bookmarks(id: u32) -> Result<Vec<TitanPdfBookmark>, String> {
    document::with_document(id, |document| {
        document
            .pdf_bookmarks()
            .map(|bookmarks| bookmarks.iter().map(Into::into).collect())
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[frb(sync)]
pub fn add_pdf_bookmark(
    id: u32,
    parent_id: Option<u32>,
    sibling_index: u32,
    title: String,
    target: TitanPdfLinkTarget,
    open: bool,
) -> Result<TitanPdfBookmark, String> {
    let target = PdfCanvasLinkTarget::try_from(target)?;
    document::with_document_mut(id, |document| {
        document
            .add_pdf_bookmark(parent_id, sibling_index, title, target, open)
            .map(Into::into)
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[frb(sync)]
pub fn rename_pdf_bookmark(
    id: u32,
    bookmark_id: u32,
    title: String,
) -> Result<TitanPdfBookmark, String> {
    document::with_document_mut(id, |document| {
        document
            .rename_pdf_bookmark(bookmark_id, title)
            .map(Into::into)
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[frb(sync)]
pub fn set_pdf_bookmark_target(
    id: u32,
    bookmark_id: u32,
    target: TitanPdfLinkTarget,
) -> Result<TitanPdfBookmark, String> {
    let target = PdfCanvasLinkTarget::try_from(target)?;
    document::with_document_mut(id, |document| {
        document
            .set_pdf_bookmark_target(bookmark_id, target)
            .map(Into::into)
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[frb(sync)]
pub fn set_pdf_bookmark_open(
    id: u32,
    bookmark_id: u32,
    open: bool,
) -> Result<TitanPdfBookmark, String> {
    document::with_document_mut(id, |document| {
        document
            .set_pdf_bookmark_open(bookmark_id, open)
            .map(Into::into)
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[frb(sync)]
pub fn reorder_pdf_bookmark(
    id: u32,
    bookmark_id: u32,
    parent_id: Option<u32>,
    sibling_index: u32,
) -> Result<TitanPdfBookmark, String> {
    document::with_document_mut(id, |document| {
        document
            .reorder_pdf_bookmark(bookmark_id, parent_id, sibling_index)
            .map(Into::into)
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[frb(sync)]
pub fn delete_pdf_bookmark(id: u32, bookmark_id: u32) -> Result<(), String> {
    document::with_document_mut(id, |document| document.delete_pdf_bookmark(bookmark_id))
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

#[frb(sync)]
pub fn pdf_named_destinations(id: u32) -> Result<Vec<TitanPdfNamedDestination>, String> {
    document::with_document(id, |document| {
        document
            .pdf_named_destinations()
            .map(|destinations| destinations.iter().map(Into::into).collect())
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[frb(sync)]
pub fn add_pdf_named_destination(
    id: u32,
    name: String,
    page_index: u32,
) -> Result<TitanPdfNamedDestination, String> {
    document::with_document_mut(id, |document| {
        document
            .add_pdf_named_destination(name, page_index)
            .map(Into::into)
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[frb(sync)]
pub fn rename_pdf_named_destination(
    id: u32,
    old_name: String,
    new_name: String,
) -> Result<TitanPdfNamedDestination, String> {
    document::with_document_mut(id, |document| {
        document
            .rename_pdf_named_destination(&old_name, new_name)
            .map(Into::into)
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[frb(sync)]
pub fn set_pdf_named_destination_page(
    id: u32,
    name: String,
    page_index: u32,
) -> Result<TitanPdfNamedDestination, String> {
    document::with_document_mut(id, |document| {
        document
            .set_pdf_named_destination_page(&name, page_index)
            .map(Into::into)
    })
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[frb(sync)]
pub fn delete_pdf_named_destination(id: u32, name: String) -> Result<(), String> {
    document::with_document_mut(id, |document| document.delete_pdf_named_destination(&name))
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

/// Turn a page on the screen, in quarter turns clockwise.
#[frb(sync)]
pub fn rotate_pdf_canvas_page(
    id: u32,
    page_index: u32,
    degrees: i32,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| {
        document.rotate_pdf_canvas_page(page_index, degrees)
    })
}

#[frb(sync)]
pub fn add_pdf_canvas_page(
    id: u32,
    at: u32,
    width: f64,
    height: f64,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| {
        document.add_pdf_canvas_page(at, width, height)
    })
}

#[frb(sync)]
pub fn delete_pdf_canvas_page(
    id: u32,
    page_index: u32,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| document.delete_pdf_canvas_page(page_index))
}

#[frb(sync)]
pub fn reorder_pdf_canvas_page(
    id: u32,
    page_index: u32,
    to: u32,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| {
        document.reorder_pdf_canvas_page(page_index, to)
    })
}

#[frb(sync)]
pub fn resize_pdf_canvas_page(
    id: u32,
    page_index: u32,
    width: f64,
    height: f64,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| {
        document.resize_pdf_canvas_page(page_index, width, height)
    })
}

/// Discard recognition results so the pages can be recognized again.
///
/// Returns how many recognized objects were dropped. Recognition is a derived
/// read result, so this does not mark the document dirty or add to undo
/// history. A layer already written with `persistPdfOcrLayer` is in the file:
/// remove it with `removePdfDocumentDecorations` first.
#[frb(sync)]
pub fn clear_pdf_ocr(id: u32, page_indices: Vec<u32>) -> Result<u32, String> {
    document::with_document_mut(id, |document| document.clear_pdf_ocr(page_indices))
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

/// Write recognized words onto scanned pages as an invisible text layer.
///
/// This is the non-destructive half of OCR: the scan stays exactly as it was
/// and the page becomes searchable, so it survives saving and reopening. Use it
/// rather than `convertScannedPdfPageToEditableBlank`, which rebuilds the page
/// from positioned objects and drops the picture.
///
/// The recognised words themselves are marked as the layer (their
/// `decorationKind` becomes `ocrLayer`), and stay the scan's words to edit:
/// the save writes them as they stand then, and a file reopened reads them
/// back as recognised words, editable as before.
#[frb(sync)]
pub fn persist_pdf_ocr_layer(
    id: u32,
    page_indices: Vec<u32>,
) -> Result<TitanPdfDocumentEditOutcome, String> {
    document_edit(id, |document| document.persist_pdf_ocr_layer(page_indices))
}

#[frb(sync)]
pub fn convert_scanned_pdf_page_to_editable_blank(
    id: u32,
    page_index: u32,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| {
        document.convert_scanned_pdf_page_to_editable_blank(page_index)
    })
}

#[frb(sync)]
pub fn undo_pdf_canvas(id: u32) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| document.undo_pdf_canvas())
}

#[frb(sync)]
pub fn redo_pdf_canvas(id: u32) -> Result<TitanPdfCanvasEditOutcome, String> {
    canvas_edit(id, |document| document.redo_pdf_canvas())
}

fn canvas_edit(
    id: u32,
    edit: impl FnOnce(
        &mut crate::core::document::Document,
    ) -> crate::core::error::Result<PdfCanvasEditOutcome>,
) -> Result<TitanPdfCanvasEditOutcome, String> {
    document::with_document_mut(id, |document| edit(document).map(Into::into))
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

fn canvas_batch_edit(
    id: u32,
    edit: impl FnOnce(
        &mut crate::core::document::Document,
    ) -> crate::core::error::Result<PdfCanvasBatchEditOutcome>,
) -> Result<TitanPdfCanvasBatchEditOutcome, String> {
    document::with_document_mut(id, |document| edit(document).map(Into::into))
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

fn document_edit(
    id: u32,
    edit: impl FnOnce(
        &mut crate::core::document::Document,
    ) -> crate::core::error::Result<PdfDocumentEditOutcome>,
) -> Result<TitanPdfDocumentEditOutcome, String> {
    document::with_document_mut(id, |document| edit(document).map(Into::into))
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

/// One rectangle of a page, in pixels at the requested scale, with the origin
/// at the page's top-left.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfRenderRegion {
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
}

/// One page drawn to pixels: 8-bit RGBA, rows top to bottom, no padding.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TitanRenderedPage {
    pub width: u32,
    pub height: u32,
    #[serde(with = "serde_bytes")]
    pub pixels: Vec<u8>,
}

/// Draw a PDF page to an image.
///
/// `scale` is 1.0 for 72 pixels per inch: 2.0 suits a screen, 4.0 approaches
/// print. Async because rasterising a page is real work and a large one at a
/// high scale is tens of megabytes of pixels.
pub async fn render_pdf_page(
    bytes: Vec<u8>,
    page_index: u32,
    scale: f32,
) -> Result<TitanRenderedPage, String> {
    crate::codec::pdf::raster::render_page(&bytes, page_index, scale)
        .map(|page| TitanRenderedPage {
            width: page.width,
            height: page.height,
            pixels: page.pixels,
        })
        .map_err(|error| error.to_string())
}

/// Draw a page of a password-protected PDF: [`render_pdf_page`] with the
/// password that opens the file. Without it an encrypted document's pages
/// cannot be drawn at all. `None` draws an unprotected file.
pub async fn render_pdf_page_with_password(
    bytes: Vec<u8>,
    password: Option<String>,
    page_index: u32,
    scale: f32,
) -> Result<TitanRenderedPage, String> {
    crate::codec::pdf::raster::render_page_with_password(
        &bytes,
        password.as_deref().unwrap_or(""),
        page_index,
        scale,
    )
    .map(|page| TitanRenderedPage {
        width: page.width,
        height: page.height,
        pixels: page.pixels,
    })
    .map_err(|error| error.to_string())
}

/// Draw one rectangle of a page: a viewport tile.
///
/// `left`/`top`/`width`/`height` are pixels at the requested `scale`, with the
/// origin at the page's top-left. A tile at the right or bottom edge is
/// clamped to the page rather than refused, so tiling a page needs no
/// special-casing of the last row and column.
///
/// **This is not yet cheaper to render than a whole page**, only cheaper to
/// carry. `hayro` cannot render an arbitrary region: its transform takes a
/// scale but no origin, so Titan draws the page and cuts the rectangle out.
/// The saving is the bridge payload, which is the dominant cost in practice: a
/// 512×512 tile is a megabyte where the page behind it at 8× is over a hundred.
/// The `MAX_PIXELS` ceiling still applies to the whole page, so very deep zoom
/// is refused rather than served. See `AGENTS.md` for the upstream change that
/// would make this render only the tile; this signature will not change when
/// it lands.
pub async fn render_pdf_page_region(
    bytes: Vec<u8>,
    password: Option<String>,
    page_index: u32,
    scale: f32,
    region: TitanPdfRenderRegion,
) -> Result<TitanRenderedPage, String> {
    crate::codec::pdf::raster::render_page_region(
        &bytes,
        password.as_deref().unwrap_or(""),
        page_index,
        scale,
        crate::codec::pdf::raster::PdfRenderRegion {
            left: region.left,
            top: region.top,
            width: region.width,
            height: region.height,
        },
    )
    .map(|page| TitanRenderedPage {
        width: page.width,
        height: page.height,
        pixels: page.pixels,
    })
    .map_err(|error| error.to_string())
}

/// Draw a PDF page and hand back a PNG rather than raw pixels.
///
/// Smaller across the bridge than the pixel buffer by a wide margin, which is
/// what a thumbnail strip wants.
pub async fn render_pdf_page_png(
    bytes: Vec<u8>,
    page_index: u32,
    scale: f32,
) -> Result<Vec<u8>, String> {
    let page = crate::codec::pdf::raster::render_page(&bytes, page_index, scale)
        .map_err(|error| error.to_string())?;
    crate::codec::pdf::raster::to_png(&page).map_err(|error| error.to_string())
}

/// Export every page of a PDF as a PNG.
pub async fn pdf_pages_to_images(bytes: Vec<u8>, scale: f32) -> Result<Vec<Vec<u8>>, String> {
    crate::core::convert::pdf_to_images(&bytes, scale).map_err(|error| error.to_string())
}

/// Draw one page as a JPEG at `quality` (1–100). Scale as for
/// [`render_pdf_page_png`].
pub async fn render_pdf_page_jpeg(
    bytes: Vec<u8>,
    page_index: u32,
    scale: f32,
    quality: u8,
) -> Result<Vec<u8>, String> {
    let page = crate::codec::pdf::raster::render_page(&bytes, page_index, scale)
        .map_err(|error| error.to_string())?;
    crate::codec::pdf::raster::to_jpeg(&page, quality).map_err(|error| error.to_string())
}

/// Export every page of a PDF as a JPEG at `quality` (1–100).
pub async fn pdf_pages_to_jpeg(
    bytes: Vec<u8>,
    scale: f32,
    quality: u8,
) -> Result<Vec<Vec<u8>>, String> {
    crate::core::convert::pdf_to_jpegs(&bytes, scale, quality).map_err(|error| error.to_string())
}
