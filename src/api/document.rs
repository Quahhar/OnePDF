//! The bridge boundary.
//!
//! This module is deliberately thin: it translates between bridge-friendly
//! types and [`crate::core`], and contains no logic of its own. Anything that
//! deserves a unit test belongs in `core` or `codec`, where it can be tested
//! without Flutter.
//!
//! # Sync vs async
//!
//! Edit operations are `#[frb(sync)]`. A user typing feels an async bridge hop
//! on every keystroke, and these calls are a rope splice: nanoseconds. File
//! decode/encode stay async because they are genuinely slow on large documents
//! and must not block the UI isolate.
//!
//! # Offsets
//!
//! Every offset here is a **UTF-16 code unit**, matching Dart's `String`
//! indexing exactly, so `TextEditingValue` offsets can be passed through
//! unmodified. See [`crate::core::buffer`].

use flutter_rust_bridge_macros::frb;

use crate::api::pdf_canvas::{TitanPdfCanvasBounds, TitanPdfCanvasColor};
use crate::codec::pdf::crypt::{PdfAuthentication, PdfPermissions};
use crate::codec::pdf::flatten::{PdfFlattenReport, PdfFlattenResult};
use crate::codec::pdf::identity::{CertificateDescription, SigningIdentity, SubjectIdentity};
use crate::codec::pdf::image_document::{PdfImageDocumentOptions, PdfImageDocumentResult};
use crate::codec::pdf::metadata::{PdfDocumentInfo, PdfInfoEdit};
use crate::codec::pdf::optimize::{PdfOptimizeOptions, PdfOptimizeReport, PdfOptimizeResult};
use crate::codec::pdf::redact::{
    PdfRedactionOptions, PdfRedactionRegion, PdfRedactionReport, PdfRedactionResult,
};
use crate::codec::pdf::security::{PdfSecurityInfo, PdfSecurityOptions, PdfSignatureInfo};
use crate::codec::pdf::sign::{
    sign_pdf, verify_pdf_signatures, CertificationLevel, SignatureAppearance, SignatureOptions,
    SignatureVerification,
};
use crate::codec::FormatId as CoreFormatId;
use crate::core::document::{self, Document};
use crate::core::encoding::LineEnding as CoreLineEnding;
use crate::core::refusal::{Refusal as CoreRefusal, RefusalKind as CoreRefusalKind};

// ---------------------------------------------------------------------------
// Bridge-facing types
// ---------------------------------------------------------------------------

/// Why a save did less than the user asked: the host's copy of
/// [`crate::core::refusal::RefusalKind`].
///
/// A closed set on purpose: a host branches on the kind and shows its own
/// wording, rather than matching on an English sentence. `AGENTS.md` §2.7:
/// an absent capability is *visibly* absent.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TitanRefusalKind {
    StructuralEdit,
    FormatIsReadOnly,
    ValueCannotBeRepresented,
    SignatureWillBreak,
    FormulaInjection,
    PartPreservedNotEdited,
    SourceChangedOnDisk,
    Approximation,
    ValidationFailure,
    Other,
}

impl From<CoreRefusalKind> for TitanRefusalKind {
    fn from(kind: CoreRefusalKind) -> Self {
        match kind {
            CoreRefusalKind::StructuralEdit => TitanRefusalKind::StructuralEdit,
            CoreRefusalKind::FormatIsReadOnly => TitanRefusalKind::FormatIsReadOnly,
            CoreRefusalKind::ValueCannotBeRepresented => TitanRefusalKind::ValueCannotBeRepresented,
            CoreRefusalKind::SignatureWillBreak => TitanRefusalKind::SignatureWillBreak,
            CoreRefusalKind::FormulaInjection => TitanRefusalKind::FormulaInjection,
            CoreRefusalKind::PartPreservedNotEdited => TitanRefusalKind::PartPreservedNotEdited,
            CoreRefusalKind::SourceChangedOnDisk => TitanRefusalKind::SourceChangedOnDisk,
            CoreRefusalKind::Approximation => TitanRefusalKind::Approximation,
            CoreRefusalKind::ValidationFailure => TitanRefusalKind::ValidationFailure,
            CoreRefusalKind::Other => TitanRefusalKind::Other,
        }
    }
}

/// One thing this save will refuse, or do differently than asked.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TitanRefusal {
    pub kind: TitanRefusalKind,
    /// A stable machine-readable name for the kind, for logging and for a host
    /// that localises its own wording.
    pub slug: String,
    /// Worded for a user, not a log: it is going on a screen.
    pub message: String,
    /// A sheet name or part name, when the refusal has one.
    pub subject: Option<String>,
    /// `true` stops the save; `false` is a warning about a save that goes
    /// ahead. Showing both the same way teaches users to dismiss both.
    pub blocking: bool,
}

impl From<CoreRefusal> for TitanRefusal {
    fn from(refusal: CoreRefusal) -> Self {
        TitanRefusal {
            kind: refusal.kind.into(),
            slug: refusal.kind.slug().to_string(),
            message: refusal.message,
            subject: refusal.subject,
            blocking: refusal.blocking,
        }
    }
}

/// Document formats Titan can open. One variant per format as codecs land.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TitanFormat {
    PlainText,
    Markdown,
    Pdf,
}

impl From<TitanFormat> for CoreFormatId {
    fn from(value: TitanFormat) -> Self {
        match value {
            TitanFormat::PlainText => CoreFormatId::PlainText,
            TitanFormat::Markdown => CoreFormatId::Markdown,
            TitanFormat::Pdf => CoreFormatId::Pdf,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TitanLineEnding {
    Lf,
    CrLf,
    Cr,
    Mixed,
    None,
}

impl From<CoreLineEnding> for TitanLineEnding {
    fn from(value: CoreLineEnding) -> Self {
        match value {
            CoreLineEnding::Lf => TitanLineEnding::Lf,
            CoreLineEnding::CrLf => TitanLineEnding::CrLf,
            CoreLineEnding::Cr => TitanLineEnding::Cr,
            CoreLineEnding::Mixed => TitanLineEnding::Mixed,
            CoreLineEnding::None => TitanLineEnding::None,
        }
    }
}

/// A snapshot of document state for the UI.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TitanDocumentStats {
    /// Length in UTF-16 code units: directly comparable to Dart's
    /// `String.length`.
    pub len_utf16: u32,
    pub len_chars: u32,
    pub len_bytes: u32,
    pub len_lines: u32,
    pub dirty: bool,
    pub revision: u64,
    pub can_undo: bool,
    pub can_redo: bool,
    pub charset: String,
    pub has_bom: bool,
    /// Decoding replaced malformed bytes, so overwriting the original file
    /// would not be byte-faithful. The UI should warn before saving in place.
    pub lossy: bool,
    pub line_ending: TitanLineEnding,
    pub format: TitanFormat,
}

/// What an edit changed. `revision` increments on every successful mutation.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub struct TitanEdit {
    pub revision: u64,
    pub at: u32,
    pub removed: u32,
    pub inserted: u32,
}

/// Bytes and the exact state token they represent. Flutter must acknowledge
/// this revision after the platform write; acknowledging an older concurrent
/// save never clears a newer edit.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TitanEncodedDocument {
    #[serde(with = "serde_bytes")]
    pub bytes: Vec<u8>,
    pub revision: u64,
}

/// A document converted into another format, and what the conversion cost.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TitanConvertedDocument {
    #[serde(with = "serde_bytes")]
    pub bytes: Vec<u8>,
    /// What the target format could not hold, in words worth showing the user.
    ///
    /// Empty when nothing was lost. Never silently discarded: a conversion is
    /// the one operation in Titan allowed to drop what it cannot express, so it
    /// has to say what it dropped.
    pub notes: Vec<String>,
}

/// One input to a PDF merge. `password` is the user password, when the source
/// does not open with the common empty password.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfInput {
    #[serde(with = "serde_bytes")]
    pub bytes: Vec<u8>,
    pub password: Option<String>,
}

/// Choices for the explicit full-file PDF rewrite.
///
/// Ordinary saves remain append-only. This separate operation may discard old
/// revisions and therefore reports exactly what it applied.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfOptimizeOptions {
    pub max_image_dimension: Option<u32>,
    pub jpeg_quality: u8,
    pub subset_fonts: bool,
    pub deduplicate_objects: bool,
    pub drop_orphans: bool,
    pub allow_signature_invalidation: bool,
}

impl From<TitanPdfOptimizeOptions> for PdfOptimizeOptions {
    fn from(value: TitanPdfOptimizeOptions) -> Self {
        Self {
            max_image_dimension: value.max_image_dimension,
            jpeg_quality: value.jpeg_quality,
            subset_fonts: value.subset_fonts,
            deduplicate_objects: value.deduplicate_objects,
            drop_orphans: value.drop_orphans,
            allow_signature_invalidation: value.allow_signature_invalidation,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfOptimizeReport {
    pub original_bytes: u64,
    pub optimized_bytes: u64,
    pub candidate_bytes: u64,
    pub rewritten: bool,
    pub objects_before: u32,
    pub objects_after: u32,
    pub orphan_objects_dropped: u32,
    pub duplicate_objects_removed: u32,
    pub images_downsampled: u32,
    pub image_bytes_saved: u64,
    pub fonts_subset: u32,
    pub font_bytes_saved: u64,
    pub signatures_invalidated: u32,
}

impl From<PdfOptimizeReport> for TitanPdfOptimizeReport {
    fn from(value: PdfOptimizeReport) -> Self {
        Self {
            original_bytes: value.original_bytes,
            optimized_bytes: value.optimized_bytes,
            candidate_bytes: value.candidate_bytes,
            rewritten: value.rewritten,
            objects_before: value.objects_before,
            objects_after: value.objects_after,
            orphan_objects_dropped: value.orphan_objects_dropped,
            duplicate_objects_removed: value.duplicate_objects_removed,
            images_downsampled: value.images_downsampled,
            image_bytes_saved: value.image_bytes_saved,
            fonts_subset: value.fonts_subset,
            font_bytes_saved: value.font_bytes_saved,
            signatures_invalidated: value.signatures_invalidated,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfOptimizeResult {
    #[serde(with = "serde_bytes")]
    pub bytes: Vec<u8>,
    pub report: TitanPdfOptimizeReport,
}

impl From<PdfOptimizeResult> for TitanPdfOptimizeResult {
    fn from(value: PdfOptimizeResult) -> Self {
        Self {
            bytes: value.bytes,
            report: value.report.into(),
        }
    }
}

/// What an explicit interactive-to-content flatten operation removed.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfFlattenReport {
    pub page_count: u32,
    pub pages_changed: u32,
    pub form_fields_removed: u32,
    pub form_widgets_flattened: u32,
    pub annotation_appearances_flattened: u32,
    /// Includes invisible links and popups, which have no page picture to
    /// preserve but still cease to be interactive.
    pub annotations_removed: u32,
}

impl From<PdfFlattenReport> for TitanPdfFlattenReport {
    fn from(value: PdfFlattenReport) -> Self {
        Self {
            page_count: value.page_count,
            pages_changed: value.pages_changed,
            form_fields_removed: value.form_fields_removed,
            form_widgets_flattened: value.form_widgets_flattened,
            annotation_appearances_flattened: value.annotation_appearances_flattened,
            annotations_removed: value.annotations_removed,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfFlattenResult {
    #[serde(with = "serde_bytes")]
    pub bytes: Vec<u8>,
    pub report: TitanPdfFlattenReport,
}

impl From<PdfFlattenResult> for TitanPdfFlattenResult {
    fn from(value: PdfFlattenResult) -> Self {
        Self {
            bytes: value.bytes,
            report: value.report.into(),
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfImageDocumentOptions {
    pub dpi: f64,
    pub margin: f64,
    pub page_width: Option<f64>,
    pub page_height: Option<f64>,
}

impl From<TitanPdfImageDocumentOptions> for PdfImageDocumentOptions {
    fn from(value: TitanPdfImageDocumentOptions) -> Self {
        Self {
            dpi: value.dpi,
            margin: value.margin,
            page_width: value.page_width,
            page_height: value.page_height,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfImageDocumentResult {
    #[serde(with = "serde_bytes")]
    pub bytes: Vec<u8>,
    pub page_count: u32,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TitanPdfAuthentication {
    User,
    Owner,
}

impl From<PdfAuthentication> for TitanPdfAuthentication {
    fn from(value: PdfAuthentication) -> Self {
        match value {
            PdfAuthentication::User => Self::User,
            PdfAuthentication::Owner => Self::Owner,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfPermissions {
    pub print_low_quality: bool,
    pub modify: bool,
    pub copy: bool,
    pub annotate: bool,
    pub fill_forms: bool,
    pub accessibility: bool,
    pub assemble: bool,
    pub print_high_quality: bool,
}

impl From<TitanPdfPermissions> for PdfPermissions {
    fn from(value: TitanPdfPermissions) -> Self {
        Self {
            print_low_quality: value.print_low_quality,
            modify: value.modify,
            copy: value.copy,
            annotate: value.annotate,
            fill_forms: value.fill_forms,
            accessibility: value.accessibility,
            assemble: value.assemble,
            print_high_quality: value.print_high_quality,
        }
    }
}

impl From<PdfPermissions> for TitanPdfPermissions {
    fn from(value: PdfPermissions) -> Self {
        Self {
            print_low_quality: value.print_low_quality,
            modify: value.modify,
            copy: value.copy,
            annotate: value.annotate,
            fill_forms: value.fill_forms,
            accessibility: value.accessibility,
            assemble: value.assemble,
            print_high_quality: value.print_high_quality,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfSecurityInfo {
    pub encrypted: bool,
    pub authentication: Option<TitanPdfAuthentication>,
    pub permissions: TitanPdfPermissions,
}

impl From<PdfSecurityInfo> for TitanPdfSecurityInfo {
    fn from(value: PdfSecurityInfo) -> Self {
        Self {
            encrypted: value.encrypted,
            authentication: value.authentication.map(Into::into),
            permissions: value.permissions.into(),
        }
    }
}

/// What a PDF's signatures are, without any claim to have verified them.
///
/// Titan does not verify or create cryptographic signatures: `AGENTS.md` §5
/// records why. This is the part that needs no cryptography and closes the real
/// gap: **a UI can warn before the first edit** that saving will make viewers
/// report the document as changed since it was signed.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfSignatureInfo {
    pub count: u32,
    /// A certifying (`/DocMDP`) signature is present, which declares what later
    /// changes are permitted at all.
    pub certified: bool,
    /// An empty signature field: the document is asking to be signed.
    pub unsigned_fields: bool,
    /// An ordinary append-only save will make viewers report a change.
    ///
    /// Not that the signature *breaks*: the signed bytes are still there and
    /// still verify for the revision they cover. What changes is that a later
    /// revision now exists, and every viewer says so.
    pub save_will_report_a_change: bool,
}

impl From<PdfSignatureInfo> for TitanPdfSignatureInfo {
    fn from(value: PdfSignatureInfo) -> Self {
        Self {
            count: value.count,
            certified: value.certified,
            unsigned_fields: value.unsigned_fields,
            save_will_report_a_change: value.save_will_report_a_change(),
        }
    }
}

impl From<PdfImageDocumentResult> for TitanPdfImageDocumentResult {
    fn from(value: PdfImageDocumentResult) -> Self {
        Self {
            bytes: value.bytes,
            page_count: value.page_count,
        }
    }
}

/// One rectangle to remove, in the page's displayed coordinates: origin at the
/// visible top-left, y downwards, rotation and crop already applied.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfRedactionRegion {
    pub page_index: u32,
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

impl From<TitanPdfRedactionRegion> for PdfRedactionRegion {
    fn from(value: TitanPdfRedactionRegion) -> Self {
        Self {
            page_index: value.page_index,
            left: value.left,
            top: value.top,
            width: value.width,
            height: value.height,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfRedactionOptions {
    /// Painted permanently over the removed objects' former positions.
    pub replacement_color: TitanPdfCanvasColor,
    /// Appending a redaction to a signed document makes viewers report a
    /// post-signing change. That has to be the user's explicit decision.
    pub allow_signed_document_change: bool,
}

impl From<TitanPdfRedactionOptions> for PdfRedactionOptions {
    fn from(value: TitanPdfRedactionOptions) -> Self {
        Self {
            replacement_color: value.replacement_color.into(),
            allow_signed_document_change: value.allow_signed_document_change,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfRedactionReport {
    pub pages_redacted: u32,
    pub regions_applied: u32,
    pub content_objects_removed: u32,
    pub annotations_removed: u32,
    pub signatures_affected: u32,
    /// True for any file that changed: the save is append-only, so the removed
    /// content survives in the earlier revision until an explicit
    /// `optimize_pdf_document` rewrite drops it.
    pub source_revision_retained: bool,
}

impl From<PdfRedactionReport> for TitanPdfRedactionReport {
    fn from(value: PdfRedactionReport) -> Self {
        Self {
            pages_redacted: value.pages_redacted,
            regions_applied: value.regions_applied,
            content_objects_removed: value.content_objects_removed,
            annotations_removed: value.annotations_removed,
            signatures_affected: value.signatures_affected,
            source_revision_retained: value.source_revision_retained,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfRedactionResult {
    #[serde(with = "serde_bytes")]
    pub bytes: Vec<u8>,
    pub report: TitanPdfRedactionReport,
}

impl From<PdfRedactionResult> for TitanPdfRedactionResult {
    fn from(value: PdfRedactionResult) -> Self {
        Self {
            bytes: value.bytes,
            report: value.report.into(),
        }
    }
}

/// Convert a file from one format to another.
///
/// Async because a conversion decodes one format and encodes another, which on
/// a large document is real work and does not belong on the gesture path.
pub async fn convert_document(
    bytes: Vec<u8>,
    from: TitanFormat,
    to: TitanFormat,
) -> Result<TitanConvertedDocument, String> {
    crate::core::convert::convert(&bytes, from.into(), to.into())
        .map(|converted| TitanConvertedDocument {
            bytes: converted.bytes,
            notes: converted.notes,
        })
        .map_err(|error| error.to_string())
}

/// Export any editable source format to PDF with an optional embeddable font.
///
/// Supplying a font removes the WinAnsi ceiling for characters that font can
/// draw. The host still owns file access and passes the selected font bytes.
pub async fn convert_document_to_pdf(
    bytes: Vec<u8>,
    from: TitanFormat,
    font_bytes: Option<Vec<u8>>,
) -> Result<TitanConvertedDocument, String> {
    crate::core::convert::convert_with_pdf_font(
        &bytes,
        from.into(),
        CoreFormatId::Pdf,
        font_bytes.as_deref(),
    )
    .map(|converted| TitanConvertedDocument {
        bytes: converted.bytes,
        notes: converted.notes,
    })
    .map_err(|error| error.to_string())
}

/// What an open PDF can be turned into, besides pictures of its pages.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TitanPdfExportFormat {
    /// `.docx`: paragraphs in their fonts, sizes and colours, a section per
    /// page, text that sat side by side in borderless tables.
    Word,
    /// `.xlsx`: a sheet per page, words in rows and columns by where they sit,
    /// numbers stored as numbers.
    Excel,
    /// `.pptx`: a slide per page, paragraphs as text boxes where they were.
    PowerPoint,
    /// `.txt`: the words in reading order.
    PlainText,
    /// `.md`: headings, emphasis, lists and simple tables.
    Markdown,
}

impl From<TitanPdfExportFormat> for crate::office::PdfExport {
    fn from(value: TitanPdfExportFormat) -> Self {
        match value {
            TitanPdfExportFormat::Word => Self::Word,
            TitanPdfExportFormat::Excel => Self::Excel,
            TitanPdfExportFormat::PowerPoint => Self::PowerPoint,
            TitanPdfExportFormat::PlainText => Self::PlainText,
            TitanPdfExportFormat::Markdown => Self::Markdown,
        }
    }
}

/// A document a PDF can be made from: Word, a spreadsheet (Excel's formats
/// and OpenDocument's), or PowerPoint.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TitanOfficeFormat {
    Word,
    Excel,
    PowerPoint,
}

impl From<crate::office::OfficeFormat> for TitanOfficeFormat {
    fn from(value: crate::office::OfficeFormat) -> Self {
        match value {
            crate::office::OfficeFormat::Word => Self::Word,
            crate::office::OfficeFormat::Excel => Self::Excel,
            crate::office::OfficeFormat::PowerPoint => Self::PowerPoint,
        }
    }
}

/// Turn the open PDF into Word, Excel, PowerPoint, plain text or Markdown.
///
/// Reads the document as it is now: unsaved edits included, and the words
/// recognised on scanned pages this session, so a scan recognised a moment
/// ago converts to editable text. `notes` says what the target could not hold.
pub async fn export_pdf_document(
    id: u32,
    format: TitanPdfExportFormat,
) -> Result<TitanConvertedDocument, String> {
    document::with_document(id, |document| crate::office::from_pdf(document, format.into()))
        .map_err(|error| error.to_string())?
        .map(|converted| TitanConvertedDocument {
            bytes: converted.bytes,
            notes: converted.notes,
        })
        .map_err(|error| error.to_string())
}

/// Which of the formats a PDF can be made from these bytes are, read from
/// what the file says about itself rather than from its name. `None` for
/// anything else, including Word and PowerPoint files from Office 97–2003,
/// which [`office_to_pdf_document`] explains how to convert.
#[frb(sync)]
pub fn office_document_format(bytes: Vec<u8>) -> Option<TitanOfficeFormat> {
    crate::office::detect(&bytes).map(Into::into)
}

/// Turn a Word document, a spreadsheet or a presentation into a PDF.
///
/// Text is set in the fonts this device has: the phone's own, or the ones
/// the site serves: matched to the kind of face the document asks for, and
/// any script is drawn. `notes` says what was left out or substituted.
pub async fn office_to_pdf_document(bytes: Vec<u8>) -> Result<TitanConvertedDocument, String> {
    crate::office::to_pdf(&bytes, crate::codec::pdf::fontset::FontSet::new())
        .map(|converted| TitanConvertedDocument {
            bytes: converted.bytes,
            notes: converted.notes,
        })
        .map_err(|error| error.to_string())
}

/// Keep the selected PDF pages in source order.
///
/// Page numbers are zero-based. Duplicate numbers select the page once; page
/// duplication and reordering are explicit canvas operations rather than
/// surprising side effects of an export call.
pub async fn extract_pdf_pages(bytes: Vec<u8>, pages: Vec<u32>) -> Result<Vec<u8>, String> {
    crate::core::convert::extract_pdf_pages(&bytes, &pages).map_err(|error| error.to_string())
}

/// Split a PDF into one single-page PDF per source page.
pub async fn split_pdf_pages(bytes: Vec<u8>) -> Result<Vec<Vec<u8>>, String> {
    crate::core::convert::split_pdf_pages(&bytes).map_err(|error| error.to_string())
}

/// Crop a page in displayed top-left coordinates and return an incremental
/// revision of the supplied PDF.
pub async fn crop_pdf_page(
    bytes: Vec<u8>,
    page_index: u32,
    bounds: TitanPdfCanvasBounds,
    password: Option<String>,
) -> Result<Vec<u8>, String> {
    crate::codec::pdf::page_ops::crop_page(
        &bytes,
        password.as_deref().unwrap_or(""),
        page_index,
        bounds.into(),
    )
    .map_err(|error| error.to_string())
}

/// Duplicate a page and insert the independent copy at a zero-based position.
pub async fn duplicate_pdf_page(
    bytes: Vec<u8>,
    page_index: u32,
    at: u32,
    password: Option<String>,
) -> Result<Vec<u8>, String> {
    crate::codec::pdf::page_ops::duplicate_page(
        &bytes,
        password.as_deref().unwrap_or(""),
        page_index,
        at,
    )
    .map_err(|error| error.to_string())
}

/// Import selected pages from another PDF. Order and duplicates are retained.
pub async fn import_pdf_pages(
    target_bytes: Vec<u8>,
    source_bytes: Vec<u8>,
    source_pages: Vec<u32>,
    at: u32,
    target_password: Option<String>,
    source_password: Option<String>,
) -> Result<Vec<u8>, String> {
    crate::codec::pdf::page_ops::import_pages(
        &target_bytes,
        target_password.as_deref().unwrap_or(""),
        &source_bytes,
        source_password.as_deref().unwrap_or(""),
        &source_pages,
        at,
    )
    .map_err(|error| error.to_string())
}

/// Merge PDFs in input order. The first file remains the byte-for-byte prefix
/// of the result; every later document is imported through incremental updates.
pub async fn merge_pdf_documents(documents: Vec<TitanPdfInput>) -> Result<Vec<u8>, String> {
    let inputs: Vec<(Vec<u8>, String)> = documents
        .into_iter()
        .map(|document| (document.bytes, document.password.unwrap_or_default()))
        .collect();
    crate::codec::pdf::page_ops::merge_documents_with_passwords(&inputs)
        .map_err(|error| error.to_string())
}

/// Rebuild the latest reachable PDF object graph and return the smaller file.
///
/// If the candidate is not smaller, the original bytes come back unchanged.
/// A protected input stays protected under the supplied user password.
pub async fn optimize_pdf_document(
    bytes: Vec<u8>,
    password: Option<String>,
    options: TitanPdfOptimizeOptions,
) -> Result<TitanPdfOptimizeResult, String> {
    crate::codec::pdf::optimize::optimize_pdf(
        &bytes,
        password.as_deref().unwrap_or(""),
        options.into(),
    )
    .map(Into::into)
    .map_err(|error| error.to_string())
}

/// Make forms and annotations part of the ordinary page drawing programs.
///
/// This is an explicit bytes-to-bytes operation because it deliberately makes
/// interactive objects non-interactive. It remains append-only and refuses if
/// an appearance cannot be preserved exactly.
pub async fn flatten_pdf_document(
    bytes: Vec<u8>,
    password: Option<String>,
) -> Result<TitanPdfFlattenResult, String> {
    crate::codec::pdf::flatten::flatten_pdf_with_password(&bytes, password.as_deref().unwrap_or(""))
        .map(Into::into)
        .map_err(|error| error.to_string())
}

/// Remove the content under each region, then cover where it was.
///
/// Destructive by design: the drawing objects are deleted from the page
/// program, so the text underneath cannot be selected, copied or searched
/// afterwards. A region must cover an object completely: partial coverage,
/// shared Form XObjects, clipping paths and foreign `/PieceInfo` refuse rather
/// than discarding data outside the selection.
///
/// The save is append-only, so `report.source_revision_retained` is true and
/// the removed bytes remain in the file's earlier revision. Follow with
/// `optimize_pdf_document` when the removal has to be permanent.
pub async fn redact_pdf_document(
    bytes: Vec<u8>,
    password: Option<String>,
    regions: Vec<TitanPdfRedactionRegion>,
    options: TitanPdfRedactionOptions,
) -> Result<TitanPdfRedactionResult, String> {
    let regions: Vec<PdfRedactionRegion> = regions.into_iter().map(Into::into).collect();
    crate::codec::pdf::redact::redact_pdf_with_password(
        &bytes,
        password.as_deref().unwrap_or(""),
        &regions,
        options.into(),
    )
    .map(Into::into)
    .map_err(|error| error.to_string())
}

/// Make one image-only PDF page per JPEG/PNG input.
pub async fn images_to_pdf_document(
    images: Vec<Vec<u8>>,
    options: TitanPdfImageDocumentOptions,
) -> Result<TitanPdfImageDocumentResult, String> {
    crate::codec::pdf::image_document::images_to_pdf(images, options.into())
        .map(Into::into)
        .map_err(|error| error.to_string())
}

/// Report how this password authenticated and the advisory `/P` policy.
pub async fn pdf_security_info(
    bytes: Vec<u8>,
    password: Option<String>,
) -> Result<TitanPdfSecurityInfo, String> {
    crate::codec::pdf::security::pdf_security_info(&bytes, password.as_deref().unwrap_or(""))
        .map(Into::into)
        .map_err(|error| error.to_string())
}

/// Report what signatures a PDF carries, and whether saving will show up.
///
/// Nothing here is a verification claim: a signature is *detected*, never
/// checked. `AGENTS.md` §5 has the reasoning for that split.
pub async fn pdf_signature_info(
    bytes: Vec<u8>,
    password: Option<String>,
) -> Result<TitanPdfSignatureInfo, String> {
    crate::codec::pdf::security::pdf_signature_info(&bytes, password.as_deref().unwrap_or(""))
        .map(Into::into)
        .map_err(|error| error.to_string())
}

// ---------------------------------------------------------------------------
// Document metadata
// ---------------------------------------------------------------------------

/// One key a document carries that is not one of the standard fields.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfMetadataEntry {
    pub key: String,
    pub value: String,
}

/// What a document says about itself.
///
/// Dates are ISO-8601 in UTC, converted from whatever the file spells them as.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfMetadata {
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub keywords: Option<String>,
    /// The application the document was authored in.
    pub creator: Option<String>,
    /// The library that wrote the PDF.
    pub producer: Option<String>,
    pub created: Option<String>,
    pub modified: Option<String>,
    pub trapped: Option<String>,
    /// The document carries an XMP packet, which readers prefer to `/Info`.
    ///
    /// Shown to a host so it can say so; the fields above already take XMP's
    /// answer where it has one, so a host does not have to do anything with
    /// this beyond telling the user.
    pub has_xmp: bool,
    pub custom: Vec<TitanPdfMetadataEntry>,
}

impl From<PdfDocumentInfo> for TitanPdfMetadata {
    fn from(value: PdfDocumentInfo) -> Self {
        TitanPdfMetadata {
            title: value.title,
            author: value.author,
            subject: value.subject,
            keywords: value.keywords,
            creator: value.creator,
            producer: value.producer,
            created: value.created,
            modified: value.modified,
            trapped: value.trapped,
            has_xmp: value.has_xmp,
            custom: value
                .custom
                .into_iter()
                .map(|(key, value)| TitanPdfMetadataEntry { key, value })
                .collect(),
        }
    }
}

/// A change to a document's metadata.
///
/// Every field is three-valued, and the distinction matters: absent leaves the
/// field exactly as it is, an empty string clears it, and anything else sets
/// it. A type that could not tell "untouched" from "cleared" would wipe fields
/// nobody asked about every time one was edited.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TitanPdfMetadataEdit {
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub keywords: Option<String>,
    pub creator: Option<String>,
    pub producer: Option<String>,
    /// Custom keys to set, or to remove by giving an empty value.
    pub custom: Vec<TitanPdfMetadataEntry>,
    /// Stamp the modification date with the current time.
    pub touch_modified: bool,
}

/// Read what a document says about itself.
pub async fn pdf_document_metadata(
    bytes: Vec<u8>,
    password: Option<String>,
) -> Result<TitanPdfMetadata, String> {
    crate::codec::pdf::metadata::read_pdf_info(&bytes, password.as_deref().unwrap_or(""))
        .map(Into::into)
        .map_err(|error| error.to_string())
}

/// Change a document's metadata, returning the new bytes.
///
/// Written as an incremental update, so nothing already in the file moves. Any
/// XMP packet the document carries has its matching properties rewritten too:
/// setting only `/Info` would leave a reader that prefers XMP: Acrobat, among
/// others: still showing the old title.
pub async fn set_pdf_document_metadata(
    bytes: Vec<u8>,
    password: Option<String>,
    edit: TitanPdfMetadataEdit,
) -> Result<Vec<u8>, String> {
    crate::codec::pdf::metadata::write_pdf_info(
        &bytes,
        password.as_deref().unwrap_or(""),
        &edit.into(),
    )
    .map_err(|error| error.to_string())
}

/// Change what the open document says about itself, as an edit like any
/// other: it can be undone, it marks the document changed, and it is written
/// with the next save.
///
/// [`set_pdf_document_metadata`] rewrites a file's bytes, which is right for
/// a file on its own and wrong for one open in an editor: an app that adopted
/// the new bytes had to reopen them, and so lost everything that could be
/// undone, the mark that the document was unsaved, and which of the page's
/// objects the person had drawn.
#[frb(sync)]
pub fn set_pdf_canvas_metadata(id: u32, edit: TitanPdfMetadataEdit) -> Result<(), String> {
    document::with_document_mut(id, |document| document.set_pdf_metadata(edit.into()))
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

impl From<TitanPdfMetadataEdit> for PdfInfoEdit {
    fn from(edit: TitanPdfMetadataEdit) -> Self {
        PdfInfoEdit {
            title: edit.title,
            author: edit.author,
            subject: edit.subject,
            keywords: edit.keywords,
            creator: edit.creator,
            producer: edit.producer,
            custom: edit
                .custom
                .into_iter()
                .map(|entry| (entry.key, entry.value))
                .collect(),
            touch_modified: edit.touch_modified,
        }
    }
}

// ---------------------------------------------------------------------------
// Cryptographic signatures
// ---------------------------------------------------------------------------

/// The name to put on a certificate this app generates.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TitanSigningSubject {
    pub common_name: String,
    pub organization: Option<String>,
    pub organizational_unit: Option<String>,
    /// A two-letter ISO country code, or nothing.
    pub country: Option<String>,
    pub email: Option<String>,
}

impl From<TitanSigningSubject> for SubjectIdentity {
    fn from(value: TitanSigningSubject) -> Self {
        SubjectIdentity {
            common_name: value.common_name,
            organization: value.organization,
            organizational_unit: value.organizational_unit,
            country: value.country,
            email: value.email,
        }
    }
}

/// What a certificate says about itself. Claims, not findings.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TitanCertificate {
    pub subject: String,
    pub issuer: String,
    pub serial: String,
    pub not_before: String,
    pub not_after: String,
    /// Subject and issuer are the same: nobody else vouched for this.
    ///
    /// A reader will report a signature made with such a certificate as
    /// "validity unknown" rather than valid, however sound the mathematics.
    pub self_signed: bool,
    /// SHA-256 of the certificate, uppercase hex: what a person compares
    /// against a fingerprint they were given some other way.
    pub fingerprint: String,
}

impl From<CertificateDescription> for TitanCertificate {
    fn from(value: CertificateDescription) -> Self {
        TitanCertificate {
            subject: value.subject,
            issuer: value.issuer,
            serial: value.serial,
            not_before: value.not_before,
            not_after: value.not_after,
            self_signed: value.self_signed,
            fingerprint: value.fingerprint,
        }
    }
}

/// A newly generated identity: the file to keep, and what is in it.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TitanSigningIdentity {
    /// The PKCS#12 file, protected by the password that was passed in.
    ///
    /// **This is the only copy.** The private key exists nowhere else, and
    /// nothing regenerates it; a host that does not store these bytes has
    /// thrown the identity away.
    #[serde(with = "serde_bytes")]
    pub pkcs12: Vec<u8>,
    pub certificate: TitanCertificate,
}

/// How much a certifying signature still permits.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TitanCertificationLevel {
    NoChangesAllowed,
    FormFillingAndSignatures,
    FormFillingSignaturesAndAnnotations,
}

impl From<TitanCertificationLevel> for CertificationLevel {
    fn from(value: TitanCertificationLevel) -> Self {
        match value {
            TitanCertificationLevel::NoChangesAllowed => CertificationLevel::NoChangesAllowed,
            TitanCertificationLevel::FormFillingAndSignatures => {
                CertificationLevel::FormFillingAndSignatures
            }
            TitanCertificationLevel::FormFillingSignaturesAndAnnotations => {
                CertificationLevel::FormFillingSignaturesAndAnnotations
            }
        }
    }
}

impl From<CertificationLevel> for TitanCertificationLevel {
    fn from(value: CertificationLevel) -> Self {
        match value {
            CertificationLevel::NoChangesAllowed => TitanCertificationLevel::NoChangesAllowed,
            CertificationLevel::FormFillingAndSignatures => {
                TitanCertificationLevel::FormFillingAndSignatures
            }
            CertificationLevel::FormFillingSignaturesAndAnnotations => {
                TitanCertificationLevel::FormFillingSignaturesAndAnnotations
            }
        }
    }
}

/// Where a signature shows on the page.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanSignatureAppearance {
    pub page_index: u32,
    /// Page coordinates, y measured from the top: the same space every other
    /// canvas call uses, converted for the PDF at the boundary.
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    /// What to draw. Empty writes the signer's name, the reason and the date.
    pub text: Option<String>,
}

/// Everything about a signature except the key that makes it.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanSignatureOptions {
    pub reason: Option<String>,
    pub location: Option<String>,
    pub contact_info: Option<String>,
    /// The signer's name. Empty takes the certificate's own.
    pub name: Option<String>,
    /// Whole seconds since the Unix epoch. Empty reads the device's clock.
    pub signing_time: Option<u64>,
    pub field_name: Option<String>,
    pub appearance: Option<TitanSignatureAppearance>,
    pub certification: Option<TitanCertificationLevel>,
}

/// What could be established about one signature.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitanSignatureCheck {
    pub field_name: Option<String>,
    pub name: Option<String>,
    pub reason: Option<String>,
    pub location: Option<String>,
    pub contact_info: Option<String>,
    /// The date written beside the signature, which the signature does not
    /// cover: a signer can put anything here.
    pub claimed_time: Option<String>,
    /// The date inside the signed data, which it does cover.
    pub signed_time: Option<String>,
    pub chain: Vec<TitanCertificate>,
    /// The bytes the signature covers are unchanged.
    pub digest_matches: bool,
    /// The signature matches the certificate's public key.
    pub signature_valid: bool,
    /// Nothing was appended after it. `false` is normal for any but the last
    /// signature in a countersigned document.
    pub covers_whole_document: bool,
    pub page_index: Option<u32>,
    pub certification: Option<TitanCertificationLevel>,
    /// Why the check could not be completed, if it could not.
    pub problem: Option<String>,
    /// The strongest honest one-line summary, for showing to a person.
    ///
    /// Computed here rather than in each front-end so the phone and the
    /// browser cannot drift into claiming different things about the same
    /// file.
    pub summary: String,
}

impl From<SignatureVerification> for TitanSignatureCheck {
    fn from(value: SignatureVerification) -> Self {
        let summary = value.summary();
        TitanSignatureCheck {
            field_name: value.field_name,
            name: value.name,
            reason: value.reason,
            location: value.location,
            contact_info: value.contact_info,
            claimed_time: value.claimed_time,
            signed_time: value.signed_time,
            chain: value.chain.into_iter().map(Into::into).collect(),
            digest_matches: value.digest_matches,
            signature_valid: value.signature_valid,
            covers_whole_document: value.covers_whole_document,
            page_index: value.page_index,
            certification: value.certification.map(Into::into),
            problem: value.problem,
            summary,
        }
    }
}

/// Generate a signing identity and hand back the PKCS#12 file holding it.
///
/// # When this is the right thing to use
///
/// When the user has no certificate from an authority. The signature it makes
/// is cryptographically sound: the document is sealed and any later change is
/// detected, but no reader has heard of the issuer, so every reader reports
/// it as "validity unknown" rather than valid. A front-end offering this must
/// say so; the returned certificate's `self_signed` is how it knows.
///
/// A certificate from an authority on Adobe's Approved Trust List is what
/// removes that caveat, and [`sign_pdf_document`] takes one with no change.
///
/// Async because generating an RSA key takes seconds and a UI thread that
/// waits for it has stopped drawing.
pub async fn generate_pdf_signing_identity(
    subject: TitanSigningSubject,
    valid_days: u32,
    password: String,
) -> Result<TitanSigningIdentity, String> {
    let now = crate::core::time::Utc::now()
        .map(|_| unix_seconds())
        .ok_or_else(|| {
            "this device's clock is not set, so a certificate cannot be dated".to_string()
        })?;
    let identity = SigningIdentity::self_signed(&subject.into(), valid_days, now)
        .map_err(|error| error.to_string())?;
    let certificate = identity.describe().map_err(|error| error.to_string())?;
    let pkcs12 = identity
        .to_pkcs12(&password)
        .map_err(|error| error.to_string())?;
    Ok(TitanSigningIdentity {
        pkcs12,
        certificate: certificate.into(),
    })
}

/// Read a PKCS#12 file and say whose identity it holds.
///
/// Used to check a password and show the user what they are about to sign as,
/// before anything is written.
pub async fn read_pdf_signing_identity(
    pkcs12: Vec<u8>,
    password: String,
) -> Result<TitanCertificate, String> {
    SigningIdentity::from_pkcs12(&pkcs12, &password)
        .and_then(|identity| identity.describe())
        .map(Into::into)
        .map_err(|error| error.to_string())
}

/// Sign a PDF, returning the signed file.
///
/// Bytes to bytes, like every other document-wide operation, and for a reason
/// particular to this one: a signature covers an exact sequence of bytes, so
/// the thing signed has to be a file that already exists rather than a session
/// with edits outstanding. A host signs what it would have saved.
///
/// The original bytes come back unchanged at the front of the result.
pub async fn sign_pdf_document(
    bytes: Vec<u8>,
    password: Option<String>,
    pkcs12: Vec<u8>,
    pkcs12_password: String,
    options: TitanSignatureOptions,
) -> Result<Vec<u8>, String> {
    let identity = SigningIdentity::from_pkcs12(&pkcs12, &pkcs12_password)
        .map_err(|error| error.to_string())?;
    let page_height = options.appearance.as_ref().map(|appearance| {
        page_height_of(
            &bytes,
            password.as_deref().unwrap_or(""),
            appearance.page_index,
        )
    });
    let appearance = match (options.appearance, page_height) {
        (Some(appearance), Some(height)) => Some(SignatureAppearance {
            page_index: appearance.page_index,
            // Canvas space measures y downwards from the top of the page; PDF
            // user space measures it upwards from the bottom. Every other
            // canvas call converts at this boundary, and so does this one.
            rect: [
                appearance.left,
                height - appearance.top - appearance.height,
                appearance.left + appearance.width,
                height - appearance.top,
            ],
            text: appearance.text.filter(|text| !text.trim().is_empty()),
        }),
        _ => None,
    };
    let options = SignatureOptions {
        reason: options.reason.filter(|value| !value.trim().is_empty()),
        location: options.location.filter(|value| !value.trim().is_empty()),
        contact_info: options
            .contact_info
            .filter(|value| !value.trim().is_empty()),
        name: options.name.filter(|value| !value.trim().is_empty()),
        signing_time: options.signing_time,
        field_name: options.field_name.filter(|value| !value.trim().is_empty()),
        appearance,
        certification: options.certification.map(Into::into),
    };
    sign_pdf(
        &bytes,
        password.as_deref().unwrap_or(""),
        &identity,
        &options,
    )
    .map_err(|error| error.to_string())
}

/// Check every signature a PDF carries.
///
/// Reports the mathematics and nothing else: whether the covered bytes are
/// unchanged, and whether the signature matches its certificate. Whether the
/// certificate's issuer is *trustworthy* is a separate question that needs a
/// trust store this engine does not ship, and each result says plainly which
/// of the two it answered.
pub async fn verify_pdf_document_signatures(
    bytes: Vec<u8>,
    password: Option<String>,
) -> Result<Vec<TitanSignatureCheck>, String> {
    verify_pdf_signatures(&bytes, password.as_deref().unwrap_or(""))
        .map(|checks| checks.into_iter().map(Into::into).collect())
        .map_err(|error| error.to_string())
}

/// The displayed height of one page, for turning canvas coordinates into PDF
/// ones. Falls back to A4 when the page cannot be read, which only affects
/// where a visible signature is drawn.
fn page_height_of(bytes: &[u8], password: &str, page_index: u32) -> f64 {
    crate::codec::pdf::document::PdfDocument::parse_with_password(bytes, password)
        .ok()
        .and_then(|document| {
            crate::codec::pdf::page::pages(&document)
                .get(page_index as usize)
                .map(|page| page.display_size().1)
        })
        .unwrap_or(842.0)
}

/// Whole seconds since the Unix epoch, through the engine's own clock.
fn unix_seconds() -> u64 {
    let now = crate::core::time::Utc::now().unwrap_or(crate::core::time::Utc {
        year: 1970,
        month: 1,
        day: 1,
        hour: 0,
        minute: 0,
        second: 0,
    });
    let days = crate::core::time::Utc::to_days(now.year, now.month as i64, now.day as i64);
    (days.max(0) as u64) * 86_400
        + u64::from(now.hour) * 3_600
        + u64::from(now.minute) * 60
        + u64::from(now.second)
}

/// Set/change/remove Standard-handler protection by explicit full rewrite.
pub async fn set_pdf_security(
    bytes: Vec<u8>,
    current_password: Option<String>,
    user_password: Option<String>,
    owner_password: Option<String>,
    permissions: TitanPdfPermissions,
    allow_signature_invalidation: bool,
) -> Result<Vec<u8>, String> {
    crate::codec::pdf::security::rewrite_pdf_security(
        &bytes,
        current_password.as_deref().unwrap_or(""),
        PdfSecurityOptions {
            user_password,
            owner_password,
            permissions: permissions.into(),
            allow_signature_invalidation,
        },
    )
    .map_err(|error| error.to_string())
}

// ---------------------------------------------------------------------------
// Lifecycle: async: decoding a large file is real work
// ---------------------------------------------------------------------------

/// Decode `bytes` and return an opaque handle.
///
/// Flutter reads the file (via the system picker / SAF) and passes the bytes;
/// Rust never touches the filesystem, because an Android `Uri` cannot be held
/// here.
pub fn open_document(
    bytes: Vec<u8>,
    format: TitanFormat,
    password: Option<String>,
) -> Result<u32, String> {
    let doc = Document::open_with_password(&bytes, format.into(), password.as_deref())
        .map_err(|e| e.to_string())?;
    Ok(document::register(doc))
}

/// Create an empty document.
#[frb(sync)]
pub fn new_document(format: TitanFormat) -> Result<u32, String> {
    let doc = Document::blank(format.into()).map_err(|e| e.to_string())?;
    Ok(document::register(doc))
}

/// Serialise to bytes for Flutter to write.
///
/// This does **not** clear the dirty flag: call [`mark_saved`] only once the
/// write has actually succeeded, or a failed save would look like a successful
/// one.
pub fn encode_document(id: u32) -> Result<TitanEncodedDocument, String> {
    document::with_document(id, |d| {
        d.encode().map(|bytes| TitanEncodedDocument {
            bytes,
            revision: d.revision(),
        })
    })
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

/// Confirm the bytes reached storage.
pub fn mark_saved(id: u32, encoded_revision: u64) -> Result<bool, String> {
    document::with_document_mut(id, |d| d.mark_saved(encoded_revision)).map_err(|e| e.to_string())
}

pub fn close_document(id: u32) -> Result<(), String> {
    document::close(id).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Editing: sync: called per keystroke
// ---------------------------------------------------------------------------

#[frb(sync)]
pub fn insert_text(id: u32, at: u32, text: String) -> Result<TitanEdit, String> {
    document::with_document_mut(id, |d| d.insert(at as usize, &text))
        .map_err(|e| e.to_string())?
        .map(Into::into)
        .map_err(|e| e.to_string())
}

#[frb(sync)]
pub fn delete_range(id: u32, start: u32, end: u32) -> Result<TitanEdit, String> {
    document::with_document_mut(id, |d| d.delete(start as usize, end as usize))
        .map_err(|e| e.to_string())?
        .map(Into::into)
        .map_err(|e| e.to_string())
}

/// Replace a range. Undone as a single step.
#[frb(sync)]
pub fn replace_range(id: u32, start: u32, end: u32, text: String) -> Result<TitanEdit, String> {
    document::with_document_mut(id, |d| d.replace(start as usize, end as usize, &text))
        .map_err(|e| e.to_string())?
        .map(Into::into)
        .map_err(|e| e.to_string())
}

#[frb(sync)]
pub fn undo(id: u32) -> Result<TitanEdit, String> {
    document::with_document_mut(id, |d| d.undo())
        .map_err(|e| e.to_string())?
        .map(Into::into)
        .map_err(|e| e.to_string())
}

#[frb(sync)]
pub fn redo(id: u32) -> Result<TitanEdit, String> {
    document::with_document_mut(id, |d| d.redo())
        .map_err(|e| e.to_string())?
        .map(Into::into)
        .map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Queries: sync: cheap reads the UI needs during build
// ---------------------------------------------------------------------------

/// Read a UTF-16 range.
#[frb(sync)]
pub fn text_range(id: u32, start: u32, end: u32) -> Result<String, String> {
    document::with_document(id, |d| d.text_range(start as usize, end as usize))
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// Read the whole document.
///
/// Milestone 1 only: a Flutter `TextField` holds the entire string in Dart, so
/// there is nothing to gain from windowing yet. The custom renderer in
/// Milestone 2 replaces this with [`text_range`] over the visible viewport,
/// which is what makes large documents viable.
#[frb(sync)]
pub fn full_text(id: u32) -> Result<String, String> {
    document::with_document(id, |d| d.text()).map_err(|e| e.to_string())
}

/// What this document's next save will refuse, or do differently than asked.
///
/// `SHIP.md` task 18. Every refusal in the engine was a correct decision that
/// no host could see: the codec returned an error string or quietly preserved a
/// part, and the user found out from a counterparty. This is the call that ends
/// that: ask before offering *Save*, and show what comes back.
///
/// An empty list means the save will do everything asked. A `blocking` entry
/// means it will not; the rest are warnings about a save that goes ahead.
#[frb(sync)]
pub fn document_save_refusals(id: u32) -> Result<Vec<TitanRefusal>, String> {
    document::with_document(id, |d| {
        d.save_refusals().into_iter().map(Into::into).collect()
    })
    .map_err(|e| e.to_string())
}

/// A crash snapshot, ready for the host to write somewhere it will survive.
///
/// `SHIP.md` task 14. The bytes are an ordinary file of the document's format,
/// so recovering one is an ordinary open, and a user who finds it in a folder
/// can open it themselves.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TitanSnapshot {
    #[serde(with = "serde_bytes")]
    pub bytes: Vec<u8>,
    /// The revision these bytes were taken at. Compare it with the document's
    /// current revision to know whether the snapshot is still current.
    pub revision: u64,
    /// SHA-256 of `bytes`. Store it beside the file: a snapshot written as the
    /// process died is the *expected* case, and opening a truncated workbook
    /// and calling it recovered work is worse than admitting it is unusable.
    pub digest: String,
    /// Unix seconds, for the "recovered from 14:32" a user needs in order to
    /// decide whether they want it.
    pub taken_at: u64,
    /// Whether recovering this restores the undo stack. It does not: a
    /// structural undo step is a complete copy of the workbook, so a stack of
    /// them is gigabytes per snapshot for a large model. Reported rather than
    /// left to be assumed either way.
    pub keeps_undo_history: bool,
}

/// Verify a recovery snapshot before a host offers it as restored work.
///
/// The host owns the recovery directory, while Rust owns the digest algorithm
/// used when the snapshot was created. Keeping both sides of that contract
/// here prevents a host from accidentally changing algorithms and rejecting
/// every valid recovery after an update.
#[frb(sync)]
pub fn document_snapshot_is_intact(bytes: Vec<u8>, digest: String) -> bool {
    crate::core::hash::sha256_hex(&bytes).eq_ignore_ascii_case(&digest)
}

/// Remember what the file looked like when it was opened, so a later save can
/// tell that something else rewrote it.
///
/// Called with the same bytes that were passed to [`open_document`]. Rust never
/// touches the filesystem: an Android `Uri` from the system picker cannot be
/// held here, so the host is the only thing that can supply this.
#[frb(sync)]
pub fn document_remember_source(id: u32, bytes: Vec<u8>) -> Result<(), String> {
    document::with_document_mut(id, |d| d.remember_source(&bytes)).map_err(|e| e.to_string())
}

/// Whether the file on disk is still the one this document was opened from.
///
/// `current` is what the host has just read back from that file. Answers the
/// refusal to show, or `None` when there is no conflict, including for a
/// document that has no file behind it, which cannot conflict with anything.
///
/// **Blocking, not a warning.** Saving over somebody else's work loses the same
/// afternoon a crash would, just theirs rather than the user's.
#[frb(sync)]
pub fn document_source_conflict(id: u32, current: Vec<u8>) -> Result<Option<TitanRefusal>, String> {
    document::with_document(id, |d| d.source_conflict(&current).map(Into::into))
        .map_err(|e| e.to_string())
}

/// How often a crash snapshot is taken, in seconds.
#[frb(sync)]
pub fn document_autosave_interval_seconds(id: u32) -> Result<u64, String> {
    document::with_document(id, |d| d.autosave_interval_seconds()).map_err(|e| e.to_string())
}

/// Change the snapshot interval. Zero is clamped to one second.
#[frb(sync)]
pub fn document_set_autosave_interval_seconds(id: u32, seconds: u64) -> Result<(), String> {
    document::with_document_mut(id, |d| d.set_autosave_interval_seconds(seconds))
        .map_err(|e| e.to_string())
}

/// Whether a snapshot is worth taking at `now` (unix seconds).
///
/// Cheap, it compares a revision and a clock, so a host may call it on a
/// timer without thinking about cost. [`document_autosave_snapshot`] encodes
/// the document and is not cheap, which is why this exists to be asked first.
#[frb(sync)]
pub fn document_autosave_due(id: u32, now: u64) -> Result<bool, String> {
    document::with_document(id, |d| d.autosave_due(now)).map_err(|e| e.to_string())
}

/// Take a crash snapshot, if one is due.
///
/// `None` when nothing needs saving, so a host can call this on a timer and
/// write whatever comes back. Not `#[frb(sync)]`: encoding a large workbook is
/// real work and must not block the UI thread.
pub fn document_autosave_snapshot(id: u32, now: u64) -> Result<Option<TitanSnapshot>, String> {
    document::with_document_mut(id, |d| {
        d.autosave_snapshot(now).map(|snapshot| {
            snapshot.map(|snapshot| TitanSnapshot {
                revision: snapshot.revision,
                digest: snapshot.digest.clone(),
                taken_at: snapshot.taken_at,
                keeps_undo_history: snapshot.keeps_undo_history(),
                bytes: snapshot.bytes,
            })
        })
    })
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

/// Whether a snapshot the host wrote has been superseded by a real save and can
/// be deleted.
#[frb(sync)]
pub fn document_autosave_snapshot_is_stale(id: u32) -> Result<bool, String> {
    document::with_document(id, |d| d.autosave_snapshot_is_stale()).map_err(|e| e.to_string())
}

#[frb(sync)]
pub fn document_stats(id: u32) -> Result<TitanDocumentStats, String> {
    document::with_document(id, |d| {
        let s = d.stats();
        TitanDocumentStats {
            len_utf16: clamp32(s.len_utf16),
            len_chars: clamp32(s.len_chars),
            len_bytes: clamp32(s.len_bytes),
            len_lines: clamp32(s.len_lines),
            dirty: s.dirty,
            revision: s.revision,
            can_undo: s.can_undo,
            can_redo: s.can_redo,
            charset: s.charset,
            has_bom: s.has_bom,
            lossy: s.lossy,
            line_ending: s.line_ending.into(),
            format: match s.format {
                CoreFormatId::PlainText => TitanFormat::PlainText,
                CoreFormatId::Markdown => TitanFormat::Markdown,
                CoreFormatId::Pdf => TitanFormat::Pdf,
            },
        }
    })
    .map_err(|e| e.to_string())
}

/// Number of documents currently open: used by tests and diagnostics.
#[frb(sync)]
pub fn open_document_count() -> u32 {
    clamp32(document::open_count())
}

/// Narrow a core `usize` to the bridge's 32-bit width.
///
/// Saturating rather than truncating: a document larger than 4 GiB of UTF-16 is
/// not reachable on mobile, but silently wrapping a length would be a far worse
/// failure than reporting a clamped one.
fn clamp32(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

impl From<crate::core::document::EditOutcome> for TitanEdit {
    fn from(value: crate::core::document::EditOutcome) -> Self {
        Self {
            revision: value.revision,
            at: clamp32(value.at),
            removed: clamp32(value.removed),
            inserted: clamp32(value.inserted),
        }
    }
}
