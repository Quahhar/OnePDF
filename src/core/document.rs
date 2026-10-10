//! The document model and the process-wide registry of open documents.
//!
//! Flutter never holds document content wholesale: it receives an opaque `u64`
//! handle and queries through it. That is what makes a large spreadsheet or a
//! 500-page PDF possible later without copying the whole thing across the
//! bridge on every frame.

use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock, Mutex, RwLock};

use crate::codec::pdf::annot::{PdfAnnotationKind, PdfAnnotationStyle};
use crate::codec::pdf::canvas::{
    PdfCanvas, PdfCanvasAlignment, PdfCanvasBatchEditOutcome, PdfCanvasBlendMode, PdfCanvasBounds,
    PdfCanvasColor, PdfCanvasDistribution, PdfCanvasEditOutcome, PdfCanvasElement,
    PdfCanvasImageCrop, PdfCanvasImageMask, PdfCanvasLinkTarget, PdfCanvasPage, PdfCanvasPoint,
    PdfCanvasTextPatch, PdfDocumentDecorationKind, PdfDocumentEditOutcome, PdfHeaderFooterOptions,
    PdfImageWatermarkOptions, PdfOcrApplyOutcome, PdfOcrPageResult, PdfOcrPlan,
    PdfPageNumberOptions, PdfTextWatermarkOptions,
};
use crate::codec::pdf::forms::{PdfFormField, PdfForms};
use crate::codec::pdf::navigation::{PdfBookmark, PdfNamedDestination};
use crate::codec::pdf::structure::{
    PdfLayer, PdfLayerMembership, PdfStructureEditor, PdfStructureNode, PdfStructuredContent,
};
use crate::codec::pdf::writer::write_text_pdf_with_fonts;
use crate::codec::{codec_for, FormatId, Residue};

use super::analysis::{self, TextStatistics};
use super::buffer::TextBuffer;
use super::encoding::{Charset, EncodingInfo, LineEnding};
use super::error::{CoreError, Result};
use super::history::{Edit, History};
use super::operations::{self, CaseTransform, SortOptions};
use super::search::{self, Match, SearchQuery};

/// What changed, so the UI can react without re-reading everything.
///
/// Milestone 1's Flutter shell re-reads the full text after each edit (a
/// `TextField` holds the whole string in Dart regardless, so nothing is gained
/// by patching). These fields exist for the custom renderer in Milestone 2,
/// which will patch incrementally.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EditOutcome {
    pub revision: u64,
    /// UTF-16 offset at which the change starts.
    pub at: usize,
    /// UTF-16 code units removed.
    pub removed: usize,
    /// UTF-16 code units inserted.
    pub inserted: usize,
}

/// What a header or footer field stands for, for one print job.
///
/// `&F`, `&Z`, `&D` and `&T` name things the document model does not know: a
/// path it may never have had, and a date in whatever format the reader's
/// locale asks for. The host supplies them rather than this layer guessing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PrintFields {
    pub file_name: String,
    pub file_path: String,
    pub date: String,
    pub time: String,
}

#[derive(Debug, Clone)]
pub struct DocumentStats {
    pub len_utf16: usize,
    pub len_chars: usize,
    pub len_bytes: usize,
    pub len_lines: usize,
    pub dirty: bool,
    pub revision: u64,
    pub can_undo: bool,
    pub can_redo: bool,
    pub charset: String,
    pub has_bom: bool,
    /// Decoding was lossy, so overwriting the original would not be faithful.
    pub lossy: bool,
    pub line_ending: LineEnding,
    pub format: FormatId,
}

#[derive(Clone, Default)]
struct PdfPassword(String);

impl fmt::Debug for PdfPassword {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PdfPassword([redacted])")
    }
}

#[derive(Debug, Clone)]
pub struct Document {
    buffer: TextBuffer,
    encoding: EncodingInfo,
    line_ending: LineEnding,
    format: FormatId,
    residue: Residue,
    history: History,
    dirty: bool,
    revision: u64,
    /// Fixed-layout object geometry is kept beside the text buffer. It is
    /// present only for PDFs and never crosses the bridge wholesale.
    pdf_canvas: Option<PdfCanvas>,
    /// The user password is needed again when an incremental update parses and
    /// encrypts its new objects. Its `Debug` implementation is deliberately
    /// redacted so diagnostics cannot print a document secret.
    pdf_password: Option<PdfPassword>,
    pdf_forms: Option<PdfForms>,
    /// Optional-content and tagged-PDF state has source identities and its own
    /// undo history, just like the canvas and forms.
    pdf_structure: Option<PdfStructureEditor>,
    /// The flat text patcher and positioned canvas have different baselines.
    /// Mixing them in one open session could make the later encoder silently
    /// overwrite the earlier mode's work, even after an intervening save.
    pdf_flat_edits_used: bool,
    /// When to take the next crash snapshot. `SHIP.md` task 14.
    autosave: crate::core::autosave::Autosave,
    /// A fingerprint of the bytes this document was opened from, so a save can
    /// tell that something else rewrote the file underneath it. `None` for a
    /// document with no file behind it.
    source: Option<crate::core::autosave::SourceFingerprint>,
}

impl Document {
    /// Decode `bytes` with the codec for `format`.
    pub fn open(bytes: &[u8], format: FormatId) -> Result<Self> {
        Self::open_with_password(bytes, format, None)
    }

    /// Decode a document, authenticating a protected PDF when a password was
    /// supplied by the platform UI.
    ///
    /// A damaged PDF, one opened by scanning for its objects because its
    /// cross-reference table was unusable, is repaired here, once
    /// ([`crate::codec::pdf::optimize::repair_pdf`]), and the document is the
    /// repaired copy. Left damaged, every edit and every save of it was
    /// refused, all of them with the advice to repair it in another tool. A
    /// repair that fails leaves it opened as it was.
    pub fn open_with_password(
        bytes: &[u8],
        format: FormatId,
        password: Option<&str>,
    ) -> Result<Self> {
        let password = password.unwrap_or("");
        let opened = Self::decode_parts(bytes, format, password)?;
        let damaged = opened
            .pdf_canvas
            .as_ref()
            .is_some_and(PdfCanvas::needs_repair);
        if damaged {
            if let Ok(Some(repaired)) = crate::codec::pdf::optimize::repair_pdf(bytes, password) {
                if let Ok(document) = Self::decode_parts(&repaired, format, password) {
                    return Ok(document);
                }
            }
        }
        Ok(opened)
    }

    fn decode_parts(bytes: &[u8], format: FormatId, password: &str) -> Result<Self> {
        let (pdf_canvas, pdf_password, pdf_forms, pdf_structure, decoded) =
            if format == FormatId::Pdf {
                (
                    Some(PdfCanvas::from_bytes_with_password(bytes, password)?),
                    Some(PdfPassword(password.to_string())),
                    Some(PdfForms::from_bytes_with_password(bytes, password)?),
                    Some(PdfStructureEditor::from_bytes_with_password(
                        bytes, password,
                    )?),
                    crate::codec::pdf::decode_with_password(bytes, password)?,
                )
            } else {
                (
                    None,
                    None,
                    None,
                    None,
                    crate::codec::decode_guarded(format, bytes)?,
                )
            };
        Ok(Self {
            buffer: TextBuffer::from_text(&decoded.text),
            encoding: decoded.encoding,
            line_ending: decoded.line_ending,
            format,
            residue: decoded.residue,
            history: History::new(),
            dirty: false,
            revision: 0,
            pdf_canvas,
            pdf_password,
            pdf_forms,
            pdf_structure,
            pdf_flat_edits_used: false,
            autosave: Default::default(),
            source: None,
        })
    }

    /// A new, empty document.
    ///
    /// Container formats need a scaffold: a DOCX with no `[Content_Types].xml`
    /// is not a file Word will open, so this goes through the codec rather
    /// than assuming "empty" means "no bytes".
    pub fn blank(format: FormatId) -> Result<Self> {
        let blank = codec_for(format).blank()?;
        let pdf_canvas = if format == FormatId::Pdf {
            let bytes = blank
                .residue
                .parts
                .iter()
                .find(|part| part.name == "pdf:original")
                .map(|part| part.bytes.as_slice())
                .ok_or_else(|| {
                    CoreError::Decode("a blank PDF has no original bytes".to_string())
                })?;
            Some(PdfCanvas::from_bytes(bytes)?)
        } else {
            None
        };
        let pdf_structure = if format == FormatId::Pdf {
            let bytes = blank
                .residue
                .parts
                .iter()
                .find(|part| part.name == "pdf:original")
                .map(|part| part.bytes.as_slice())
                .ok_or_else(|| {
                    CoreError::Decode("a blank PDF has no original bytes".to_string())
                })?;
            Some(PdfStructureEditor::from_bytes(bytes)?)
        } else {
            None
        };
        Ok(Self {
            buffer: TextBuffer::from_text(&blank.text),
            encoding: blank.encoding,
            line_ending: blank.line_ending,
            format,
            residue: blank.residue,
            history: History::new(),
            dirty: false,
            revision: 0,
            pdf_canvas,
            pdf_password: (format == FormatId::Pdf).then(PdfPassword::default),
            pdf_forms: (format == FormatId::Pdf).then(PdfForms::default),
            pdf_structure,
            pdf_flat_edits_used: false,
            autosave: Default::default(),
            source: None,
        })
    }

    /// Apply an edit to the buffer. Does *not* touch history: callers decide
    /// whether the change is user-initiated (record it) or an undo (do not).
    fn apply(&mut self, edit: &Edit) -> Result<(usize, usize, usize)> {
        match edit {
            Edit::Insert { at, text } => {
                self.buffer.insert(*at, text)?;
                Ok((*at, 0, utf16_len(text)))
            }
            Edit::Delete { at, text } => {
                let end = at + utf16_len(text);
                self.buffer.remove(*at, end)?;
                Ok((*at, utf16_len(text), 0))
            }
            Edit::Compound(edits) => {
                let mut at = usize::MAX;
                let (mut removed, mut inserted) = (0usize, 0usize);
                for sub in edits {
                    let (a, r, i) = self.apply(sub)?;
                    at = at.min(a);
                    removed += r;
                    inserted += i;
                }
                Ok((if at == usize::MAX { 0 } else { at }, removed, inserted))
            }
        }
    }

    fn commit(&mut self, edit: Edit) -> Result<EditOutcome> {
        if self.format == FormatId::Pdf
            && self.pdf_canvas.as_ref().is_some_and(|canvas| {
                canvas.has_user_edits() || canvas.can_undo() || canvas.can_redo()
            })
        {
            return Err(CoreError::Encode(
                "this PDF already has positioned canvas edits; continue editing through the PDF canvas so no change is lost"
                    .to_string(),
                ));
        }
        if self.format == FormatId::Pdf
            && self
                .pdf_structure
                .as_ref()
                .is_some_and(PdfStructureEditor::has_changes)
        {
            return Err(CoreError::Encode(
                "this PDF already has layer or accessibility edits; save and reopen before editing its flat text so neither mode overwrites the other's content scopes"
                    .to_string(),
            ));
        }
        let (at, removed, inserted) = self.apply(&edit)?;
        self.history.record(edit);
        if self.format == FormatId::Pdf {
            self.pdf_flat_edits_used = true;
        }
        self.dirty = true;
        self.revision += 1;
        Ok(EditOutcome {
            revision: self.revision,
            at,
            removed,
            inserted,
        })
    }

    pub fn insert(&mut self, at: usize, text: &str) -> Result<EditOutcome> {
        self.commit(Edit::Insert {
            at,
            text: text.to_string(),
        })
    }

    pub fn delete(&mut self, start: usize, end: usize) -> Result<EditOutcome> {
        // Read before mutating so the edit record can invert itself later.
        let removed = self.buffer.slice(start, end)?;
        self.commit(Edit::Delete {
            at: start,
            text: removed,
        })
    }

    /// Replace a range. Recorded as one compound edit so a single undo restores
    /// the original selection rather than leaving it half-applied.
    pub fn replace(&mut self, start: usize, end: usize, text: &str) -> Result<EditOutcome> {
        let removed = self.buffer.slice(start, end)?;
        let mut steps = Vec::new();
        if !removed.is_empty() {
            steps.push(Edit::Delete {
                at: start,
                text: removed,
            });
        }
        if !text.is_empty() {
            steps.push(Edit::Insert {
                at: start,
                text: text.to_string(),
            });
        }
        if steps.is_empty() {
            // Nothing to do; do not dirty the document or bump the revision.
            return Ok(EditOutcome {
                revision: self.revision,
                at: start,
                removed: 0,
                inserted: 0,
            });
        }
        self.commit(Edit::Compound(steps))
    }

    pub fn undo(&mut self) -> Result<EditOutcome> {
        let edit = self.history.take_undo().ok_or(CoreError::NothingToUndo)?;
        let (at, removed, inserted) = self.apply(&edit.inverse())?;
        self.dirty = true;
        self.revision += 1;
        Ok(EditOutcome {
            revision: self.revision,
            at,
            removed,
            inserted,
        })
    }

    pub fn redo(&mut self) -> Result<EditOutcome> {
        let edit = self.history.take_redo().ok_or(CoreError::NothingToRedo)?;
        let (at, removed, inserted) = self.apply(&edit)?;
        self.dirty = true;
        self.revision += 1;
        Ok(EditOutcome {
            revision: self.revision,
            at,
            removed,
            inserted,
        })
    }

    /// Serialise to bytes, preserving charset, BOM and any unmodelled parts.
    ///
    /// This deliberately does **not** clear the dirty flag: Flutter performs the
    /// actual write, and if that write fails the document is still unsaved.
    /// Call [`Document::mark_saved`] once the bytes are safely on disk.
    pub fn encode(&self) -> Result<Vec<u8>> {
        if self.format == FormatId::Pdf {
            let original = self
                .residue
                .parts
                .iter()
                .find(|part| part.name == "pdf:original")
                .map(|part| part.bytes.as_slice())
                .ok_or_else(|| {
                    CoreError::Encode("cannot write a PDF without its original bytes".to_string())
                })?;
            let canvas_changed = self
                .pdf_canvas
                .as_ref()
                .is_some_and(PdfCanvas::has_user_edits);
            let forms_changed = self.pdf_forms.as_ref().is_some_and(PdfForms::has_changes);
            let structure_changed = self
                .pdf_structure
                .as_ref()
                .is_some_and(PdfStructureEditor::has_changes);
            if structure_changed && (canvas_changed || forms_changed || self.pdf_flat_edits_used) {
                return Err(CoreError::Encode(
                    "this PDF has layer or accessibility edits together with another PDF edit mode; save and reopen after one mode before using the other so neither content program can overwrite the other's source locations"
                        .to_string(),
                ));
            }
            if structure_changed {
                return self
                    .pdf_structure
                    .as_ref()
                    .expect("checked above")
                    .encode(original, self.pdf_password());
            }
            if canvas_changed || forms_changed {
                let mut encoded = if canvas_changed {
                    self.pdf_canvas
                        .as_ref()
                        .expect("checked above")
                        .encode_with_password(original, self.pdf_password())?
                } else {
                    original.to_vec()
                };
                if forms_changed {
                    encoded = self
                        .pdf_forms
                        .as_ref()
                        .expect("checked above")
                        .encode(&encoded, self.pdf_password())?;
                }
                return Ok(encoded);
            }
            if self
                .pdf_canvas
                .as_ref()
                .is_some_and(PdfCanvas::has_ocr_text)
            {
                if self.pdf_flat_edits_used {
                    return Err(CoreError::Encode(
                        "this PDF contains text derived from a scanned image; saving a flat-text edit would not remove the old pixels faithfully; use the positioned PDF canvas edit operations"
                            .to_string(),
                    ));
                }
                return Ok(original.to_vec());
            }
            let summary = crate::codec::pdf::read_pdf_with_password(original, self.pdf_password())?;
            let text = self.buffer.text();
            if summary.to_text() == text {
                return Ok(original.to_vec());
            }
            if summary.editable {
                let fonts = self
                    .pdf_canvas
                    .as_ref()
                    .map(PdfCanvas::fonts)
                    .cloned()
                    .unwrap_or_default();
                return write_text_pdf_with_fonts(&text, &fonts);
            }
            return crate::codec::pdf::edit::edit_text_with_password(
                original,
                &text,
                self.pdf_password(),
            );
        }
        let text = self.buffer.text();
        codec_for(self.format).encode(&text, &self.encoding, &self.residue)
    }

    /// What this document's next save will refuse, or do differently.
    ///
    /// `SHIP.md` task 18. Asked *before* the save, so a host can put the
    /// question to the user while the original file is still intact, which is
    /// the whole difference between a warning and a post-mortem.
    pub fn save_refusals(&self) -> Vec<crate::core::refusal::Refusal> {
        codec_for(self.format).refusals(&self.buffer.text(), &self.residue)
    }

    fn pdf_password(&self) -> &str {
        self.pdf_password
            .as_ref()
            .map(|password| password.0.as_str())
            .unwrap_or("")
    }

    // -----------------------------------------------------------------------
    // PDF AcroForm fields
    // -----------------------------------------------------------------------

    pub fn pdf_form_fields(&self) -> Result<&[PdfFormField]> {
        self.pdf_forms
            .as_ref()
            .map(PdfForms::fields)
            .ok_or_else(|| CoreError::UnsupportedFormat("this document is not a PDF".to_string()))
    }

    pub fn pdf_form_has_xfa(&self) -> Result<bool> {
        self.pdf_forms
            .as_ref()
            .map(PdfForms::has_xfa)
            .ok_or_else(|| CoreError::UnsupportedFormat("this document is not a PDF".to_string()))
    }

    pub fn set_pdf_form_text(&mut self, field_id: u32, value: String) -> Result<PdfFormField> {
        self.commit_pdf_form(|forms| forms.set_text(field_id, value))
    }

    pub fn set_pdf_form_checked(&mut self, field_id: u32, checked: bool) -> Result<PdfFormField> {
        self.commit_pdf_form(|forms| forms.set_checked(field_id, checked))
    }

    pub fn set_pdf_form_button_value(
        &mut self,
        field_id: u32,
        value: String,
    ) -> Result<PdfFormField> {
        self.commit_pdf_form(|forms| forms.set_button_value(field_id, value))
    }

    pub fn set_pdf_form_choices(
        &mut self,
        field_id: u32,
        values: Vec<String>,
    ) -> Result<PdfFormField> {
        self.commit_pdf_form(|forms| forms.set_choices(field_id, values))
    }

    pub fn clear_pdf_form_field(&mut self, field_id: u32) -> Result<PdfFormField> {
        self.commit_pdf_form(|forms| forms.clear(field_id))
    }

    pub fn flatten_pdf_form(&mut self) -> Result<u64> {
        self.commit_pdf_form(PdfForms::flatten)?;
        Ok(self.revision)
    }

    pub fn undo_pdf_form(&mut self) -> Result<u64> {
        self.commit_pdf_form(PdfForms::undo)?;
        Ok(self.revision)
    }

    pub fn redo_pdf_form(&mut self) -> Result<u64> {
        self.commit_pdf_form(PdfForms::redo)?;
        Ok(self.revision)
    }

    fn commit_pdf_form<T>(&mut self, change: impl FnOnce(&mut PdfForms) -> Result<T>) -> Result<T> {
        self.ensure_no_pdf_structure_edits("filling its form")?;
        if self.pdf_flat_edits_used {
            return Err(CoreError::Encode(
                "this PDF was edited through its flat text view in the current session; reopen the saved file before filling its form"
                    .to_string(),
            ));
        }
        if let Some(reason) = self
            .pdf_canvas
            .as_ref()
            .and_then(PdfCanvas::document_refusal)
        {
            return Err(CoreError::Encode(reason.to_string()));
        }
        let forms = self.pdf_forms.as_mut().ok_or_else(|| {
            CoreError::UnsupportedFormat("this document is not a PDF".to_string())
        })?;
        let checkpoint = forms.clone();
        let epoch = forms.mutation_epoch();
        let value = match change(forms) {
            Ok(value) => value,
            Err(error) => {
                *forms = checkpoint;
                return Err(error);
            }
        };
        if forms.mutation_epoch() != epoch {
            self.history.clear();
            self.dirty = true;
            self.revision = self.revision.saturating_add(1);
        }
        Ok(value)
    }

    // -----------------------------------------------------------------------
    // PDF layers and tagged accessibility
    // -----------------------------------------------------------------------

    pub fn pdf_layers(&self) -> Result<Vec<PdfLayer>> {
        Ok(self.pdf_structure()?.layers())
    }

    pub fn pdf_layer_memberships(&self) -> Result<Vec<PdfLayerMembership>> {
        Ok(self.pdf_structure()?.memberships())
    }

    pub fn pdf_structure_nodes(&self) -> Result<Vec<PdfStructureNode>> {
        Ok(self.pdf_structure()?.structure_nodes())
    }

    pub fn pdf_structured_content(&self) -> Result<Vec<PdfStructuredContent>> {
        Ok(self.pdf_structure()?.content())
    }

    pub fn set_pdf_layer_visible(&mut self, layer_id: u32, visible: bool) -> Result<PdfLayer> {
        self.commit_pdf_structure(|structure| structure.set_layer_visible(layer_id, visible))
    }

    pub fn set_pdf_layer_membership(
        &mut self,
        membership_id: u32,
        layer_ids: Vec<u32>,
    ) -> Result<PdfLayerMembership> {
        self.commit_pdf_structure(|structure| {
            structure.set_membership_layers(membership_id, layer_ids)
        })
    }

    pub fn set_pdf_content_alt_text(
        &mut self,
        content_id: u32,
        alt_text: Option<String>,
    ) -> Result<PdfStructuredContent> {
        self.commit_pdf_structure(|structure| structure.set_content_alt_text(content_id, alt_text))
    }

    pub fn set_pdf_structure_node_alt_text(
        &mut self,
        node_id: u32,
        alt_text: Option<String>,
    ) -> Result<PdfStructureNode> {
        self.commit_pdf_structure(|structure| structure.set_node_alt_text(node_id, alt_text))
    }

    pub fn reorder_pdf_structure_node(
        &mut self,
        node_id: u32,
        parent_id: Option<u32>,
        sibling_index: u32,
    ) -> Result<PdfStructureNode> {
        self.commit_pdf_structure(|structure| {
            structure.reorder_structure_node(node_id, parent_id, sibling_index)
        })
    }

    pub fn set_pdf_page_reading_order(
        &mut self,
        page_index: u32,
        content_ids: Vec<u32>,
    ) -> Result<u64> {
        self.commit_pdf_structure(|structure| {
            structure.set_page_reading_order(page_index, content_ids)
        })?;
        Ok(self.revision)
    }

    pub fn undo_pdf_structure(&mut self) -> Result<u64> {
        self.commit_pdf_structure(|structure| {
            structure
                .undo()
                .then_some(())
                .ok_or(CoreError::NothingToUndo)
        })?;
        Ok(self.revision)
    }

    pub fn redo_pdf_structure(&mut self) -> Result<u64> {
        self.commit_pdf_structure(|structure| {
            structure
                .redo()
                .then_some(())
                .ok_or(CoreError::NothingToRedo)
        })?;
        Ok(self.revision)
    }

    fn pdf_structure(&self) -> Result<&PdfStructureEditor> {
        self.pdf_structure
            .as_ref()
            .ok_or_else(|| CoreError::UnsupportedFormat("this document is not a PDF".to_string()))
    }

    fn commit_pdf_structure<T>(
        &mut self,
        change: impl FnOnce(&mut PdfStructureEditor) -> Result<T>,
    ) -> Result<T> {
        if self.pdf_flat_edits_used
            || self
                .pdf_canvas
                .as_ref()
                .is_some_and(PdfCanvas::has_user_edits)
            || self.pdf_forms.as_ref().is_some_and(PdfForms::has_changes)
        {
            return Err(CoreError::Encode(
                "this PDF already has another kind of edit in the current session; save and reopen before changing layers or accessibility so neither mode overwrites the other's content scopes"
                    .to_string(),
            ));
        }
        let structure = self.pdf_structure.as_mut().ok_or_else(|| {
            CoreError::UnsupportedFormat("this document is not a PDF".to_string())
        })?;
        let checkpoint = structure.clone();
        let epoch = structure.mutation_epoch();
        let value = match change(structure) {
            Ok(value) => value,
            Err(error) => {
                *structure = checkpoint;
                return Err(error);
            }
        };
        if structure.mutation_epoch() != epoch {
            self.history.clear();
            self.dirty = structure.has_changes();
            self.revision = self.revision.saturating_add(1);
        }
        Ok(value)
    }

    fn ensure_no_pdf_structure_edits(&self, action: &str) -> Result<()> {
        if self
            .pdf_structure
            .as_ref()
            .is_some_and(PdfStructureEditor::has_changes)
        {
            return Err(CoreError::Encode(format!(
                "this PDF already has layer or accessibility edits; save and reopen before {action} so neither edit mode overwrites the other's content scopes"
            )));
        }
        Ok(())
    }

    // -----------------------------------------------------------------------
    // PDF fixed-layout canvas and OCR
    // -----------------------------------------------------------------------

    pub fn pdf_canvas_pages(&self) -> Result<&[PdfCanvasPage]> {
        self.pdf_canvas
            .as_ref()
            .map(PdfCanvas::pages)
            .ok_or_else(|| CoreError::UnsupportedFormat("this document is not a PDF".to_string()))
    }

    /// Register a font for PDF text the standard-14 Helvetica cannot draw.
    ///
    /// Rust cannot open files, so Flutter picks the font and passes its bytes.
    /// The licence and structure are checked here, while the user is choosing
    /// it, not at save time, when they have already typed the text.
    pub fn register_pdf_font(&mut self, bytes: Vec<u8>) -> Result<()> {
        self.pdf_canvas
            .as_mut()
            .ok_or_else(|| CoreError::UnsupportedFormat("this document is not a PDF".to_string()))?
            .register_font(bytes)
    }

    /// Whether Titan could currently write `text` into this PDF.
    ///
    /// Lets a caller warn that a font is needed *before* the edit is recorded,
    /// rather than refusing the save afterwards.
    pub fn pdf_can_write_text(&self, text: &str) -> Result<bool> {
        Ok(self
            .pdf_canvas
            .as_ref()
            .ok_or_else(|| CoreError::UnsupportedFormat("this document is not a PDF".to_string()))?
            .can_write_text(text))
    }

    pub fn pdf_canvas_page(&self, page_index: u32) -> Result<&PdfCanvasPage> {
        self.pdf_canvas
            .as_ref()
            .ok_or_else(|| CoreError::UnsupportedFormat("this document is not a PDF".to_string()))?
            .page(page_index)
    }

    /// The canvas objects overlapping a viewport, one window at a time.
    ///
    /// A scanned page can hold hundreds of thousands of recognised words;
    /// sending all of them across the bridge to paint one screenful is a large
    /// copy on both sides. The caller asks for the region it is drawing.
    pub fn pdf_canvas_elements_in(
        &self,
        page_index: u32,
        viewport: PdfCanvasBounds,
        offset: u32,
        limit: u32,
    ) -> Result<Vec<PdfCanvasElement>> {
        Ok(self
            .pdf_canvas
            .as_ref()
            .ok_or_else(|| CoreError::UnsupportedFormat("this document is not a PDF".to_string()))?
            .page(page_index)?
            .elements_in(viewport, offset, limit)
            .into_iter()
            .cloned()
            .collect())
    }

    /// How many objects overlap that viewport, so the caller can size its paging.
    pub fn pdf_canvas_count_elements_in(
        &self,
        page_index: u32,
        viewport: PdfCanvasBounds,
    ) -> Result<u32> {
        Ok(self
            .pdf_canvas
            .as_ref()
            .ok_or_else(|| CoreError::UnsupportedFormat("this document is not a PDF".to_string()))?
            .page(page_index)?
            .count_elements_in(viewport))
    }

    pub fn pdf_canvas_hit_test(
        &self,
        page_index: u32,
        point: PdfCanvasPoint,
    ) -> Result<Vec<PdfCanvasElement>> {
        Ok(self
            .pdf_canvas
            .as_ref()
            .ok_or_else(|| CoreError::UnsupportedFormat("this document is not a PDF".to_string()))?
            .hit_test(page_index, point)?
            .into_iter()
            .cloned()
            .collect())
    }

    pub fn pdf_ocr_plan(&self) -> Result<PdfOcrPlan> {
        let canvas = self.pdf_canvas.as_ref().ok_or_else(|| {
            CoreError::UnsupportedFormat("this document is not a PDF".to_string())
        })?;
        if self.pdf_flat_edits_used
            || canvas.has_user_edits()
            || canvas.can_undo()
            || canvas.can_redo()
            || self
                .pdf_structure
                .as_ref()
                .is_some_and(PdfStructureEditor::has_changes)
        {
            return Err(CoreError::Encode(
                "OCR requires bytes from the exact open PDF revision; save and reopen this document before recognizing pages after an edit"
                    .to_string(),
            ));
        }
        Ok(canvas.ocr_plan(self.revision))
    }

    pub fn apply_pdf_ocr(
        &mut self,
        expected_revision: u64,
        expected_fingerprint: &str,
        results: Vec<PdfOcrPageResult>,
    ) -> Result<PdfOcrApplyOutcome> {
        let scans = self.recognition_scans(&results);
        let canvas = self.pdf_canvas.as_mut().ok_or_else(|| {
            CoreError::UnsupportedFormat("this document is not a PDF".to_string())
        })?;
        if self.pdf_flat_edits_used
            || canvas.has_user_edits()
            || canvas.can_undo()
            || canvas.can_redo()
            || self
                .pdf_structure
                .as_ref()
                .is_some_and(PdfStructureEditor::has_changes)
        {
            return Err(CoreError::Encode(
                "OCR requires bytes from the exact open PDF revision; save and reopen this document before applying recognition after an edit"
                    .to_string(),
            ));
        }
        let outcome = canvas.apply_ocr_with_scans(
            expected_revision,
            self.revision,
            expected_fingerprint,
            results,
            &scans,
        )?;
        self.buffer = TextBuffer::from_text(&outcome.text);
        self.history.clear();
        Ok(outcome)
    }

    pub fn replace_pdf_canvas_text(
        &mut self,
        element_id: u32,
        text: String,
    ) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| canvas.replace_element_text(element_id, text))
    }

    /// The text blocks on a page: see [`PdfCanvas::text_blocks`].
    pub fn pdf_text_blocks(
        &self,
        page_index: u32,
    ) -> Result<Vec<crate::codec::pdf::blocks::PdfTextBlock>> {
        self.pdf_canvas
            .as_ref()
            .ok_or_else(|| CoreError::UnsupportedFormat("this document is not a PDF".to_string()))?
            .text_blocks(page_index)
    }

    /// Rewrite a text block, re-wrapped in its own frame. One undo step.
    pub fn replace_pdf_text_block(
        &mut self,
        element_ids: Vec<u32>,
        text: String,
    ) -> Result<PdfCanvasBatchEditOutcome> {
        let scan = self.scan_colors(&element_ids);
        self.commit_pdf_canvas_batch(|canvas| match scan {
            Some(colors) => canvas.replace_text_block_on_scan(element_ids, text, colors),
            None => canvas.replace_text_block(element_ids, text),
        })
    }

    /// [`Self::replace_pdf_text_block`], with formatting asked for over
    /// stretches of the new text and with how the block as a whole is set.
    pub fn replace_pdf_text_block_formatted(
        &mut self,
        element_ids: Vec<u32>,
        text: String,
        formats: Vec<crate::codec::pdf::blocks::PdfTextFormat>,
        layout: Option<crate::codec::pdf::blocks::PdfTextLayout>,
    ) -> Result<PdfCanvasBatchEditOutcome> {
        let scan = self.scan_colors(&element_ids);
        self.commit_pdf_canvas_batch(|canvas| {
            canvas.replace_text_block_formatted(element_ids, text, &formats, layout, scan)
        })
    }

    /// The faces of the open font library a rewrite of a block would draw
    /// with that have not been fetched: see
    /// [`crate::codec::pdf::canvas::PdfCanvas::fonts_wanted`]. A host fetches
    /// these and hands them over before calling
    /// [`Self::replace_pdf_text_block_formatted`] with the same arguments.
    pub fn pdf_fonts_wanted(
        &self,
        element_ids: Vec<u32>,
        text: String,
        formats: Vec<crate::codec::pdf::blocks::PdfTextFormat>,
    ) -> Result<Vec<crate::codec::pdf::library::LibraryFaceInfo>> {
        let canvas = self
            .pdf_canvas
            .as_ref()
            .ok_or_else(|| CoreError::UnsupportedFormat("this document is not a PDF".to_string()))?;
        // The scan is read only for recognised words, as the rewrite reads it.
        let scan = canvas
            .scan_under_block(&element_ids)
            .and_then(|_| self.scan_colors(&element_ids));
        Ok(canvas
            .fonts_wanted(&element_ids, &text, &formats, scan.as_ref())?
            .into_iter()
            .map(crate::codec::pdf::library::LibraryFace::info)
            .collect())
    }

    /// The families text in this document can be set in: see
    /// [`crate::codec::pdf::canvas::PdfCanvas::available_fonts`].
    pub fn pdf_available_fonts(&self) -> Result<Vec<crate::codec::pdf::canvas::PdfFontChoice>> {
        Ok(self
            .pdf_canvas
            .as_ref()
            .ok_or_else(|| CoreError::UnsupportedFormat("this document is not a PDF".to_string()))?
            .available_fonts())
    }

    /// The program of a font the document embeds, by its key, for showing
    /// text in it. `None` for a font Titan cannot hand out.
    pub fn pdf_document_font_program(
        &self,
        key: &str,
    ) -> Result<Option<crate::codec::pdf::canvas::DocumentFontProgram>> {
        Ok(self
            .pdf_canvas
            .as_ref()
            .ok_or_else(|| CoreError::UnsupportedFormat("this document is not a PDF".to_string()))?
            .document_font_program(key))
    }

    /// Move or resize a text block; a new width re-wraps it.
    pub fn move_pdf_text_block(
        &mut self,
        element_ids: Vec<u32>,
        bounds: PdfCanvasBounds,
    ) -> Result<PdfCanvasBatchEditOutcome> {
        let scan = self.scan_colors(&element_ids);
        self.commit_pdf_canvas_batch(|canvas| match scan {
            Some(colors) => canvas.move_text_block_on_scan(element_ids, bounds, colors),
            None => canvas.move_text_block(element_ids, bounds),
        })
    }

    /// The page as a reader sees it, drawn from the original bytes: what
    /// recognised words are read off: their paper, their ink, how big and how
    /// heavy their type is.
    ///
    /// Drawn rather than taken from the picture the page shows, because the
    /// words are not always in a picture: a receipt an app exported can draw its
    /// amount as shapes over a watermark, a scan can sit inside a form, a
    /// picture can be in an encoding that has to be decoded to be read. In the
    /// drawing all of them are simply the page. The page is drawn as finely as
    /// a budget of pixels allows: enough to measure strokes a point thick,
    /// and never coarser than two pixels to the point.
    fn drawn_page(&self, page_index: u32) -> Option<crate::codec::pdf::canvas::ScanPixels> {
        const PIXEL_BUDGET: f64 = 3_000_000.0;
        let canvas = self.pdf_canvas.as_ref()?;
        let page = canvas.page(page_index).ok()?;
        let bytes = crate::codec::pdf::original_bytes(&self.residue)?;
        let password = self
            .pdf_password
            .as_ref()
            .map_or("", |password| password.0.as_str());
        let area = (page.width * page.height).max(1.0);
        let scale = (PIXEL_BUDGET / area).sqrt().clamp(2.0, 6.0);
        let drawn = crate::codec::pdf::raster::render_page_with_password(
            bytes,
            password,
            page_index,
            scale as f32,
        )
        .ok()?;
        let rgb = drawn
            .pixels
            .chunks_exact(4)
            .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
            .collect();
        Some(crate::codec::pdf::canvas::ScanPixels {
            width: drawn.width,
            height: drawn.height,
            rgb,
            image: PdfCanvasBounds {
                left: 0.0,
                top: 0.0,
                width: page.width,
                height: page.height,
            },
        })
    }

    /// Each recognised page, drawn, so its words can be sized from their own
    /// ink.
    fn recognition_scans(
        &self,
        results: &[PdfOcrPageResult],
    ) -> std::collections::HashMap<u32, crate::codec::pdf::canvas::ScanPixels> {
        results
            .iter()
            .filter_map(|result| {
                self.drawn_page(result.page_index)
                    .map(|pixels| (result.page_index, pixels))
            })
            .collect()
    }

    /// The paper and ink under a block of recognised words, read from the page
    /// as it is drawn. `None` for a block that is not recognised words on a
    /// page still showing what they were read from, or a page that cannot be
    /// drawn: the canvas then takes the words as black on white.
    ///
    /// Read here rather than in the canvas because the canvas keeps geometry,
    /// not pixels, and only the document holds the bytes the page is drawn from.
    fn scan_colors(&self, element_ids: &[u32]) -> Option<crate::codec::pdf::canvas::ScanColors> {
        let canvas = self.pdf_canvas.as_ref()?;
        let (page_index, block) = canvas.scan_under_block(element_ids)?;
        let drawn = self.drawn_page(page_index)?;
        Some(crate::codec::pdf::canvas::sample_scan_colors(
            &drawn.rgb,
            drawn.width,
            drawn.height,
            drawn.image,
            block,
        ))
    }

    pub fn transform_pdf_canvas_element(
        &mut self,
        element_id: u32,
        bounds: PdfCanvasBounds,
        rotation_degrees: f64,
    ) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| {
            canvas.transform_element(element_id, bounds, rotation_degrees)
        })
    }

    /// Place an image or form by its four display-space corners.
    ///
    /// The general form of [`Self::transform_pdf_canvas_element`]: a bounding
    /// box and an angle cannot describe a sheared object, so a rotation of one
    /// has to be expressed this way.
    pub fn set_pdf_canvas_element_quad(
        &mut self,
        element_id: u32,
        quad: Vec<PdfCanvasPoint>,
    ) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| canvas.set_element_quad(element_id, quad))
    }

    pub fn set_pdf_canvas_z_index(
        &mut self,
        element_id: u32,
        z_index: i32,
    ) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| canvas.set_element_z_index(element_id, z_index))
    }

    pub fn set_pdf_canvas_locked(
        &mut self,
        element_id: u32,
        locked: bool,
    ) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| canvas.set_element_locked(element_id, locked))
    }

    pub fn delete_pdf_canvas_element(&mut self, element_id: u32) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| canvas.delete_element(element_id))
    }

    pub fn duplicate_pdf_canvas_element(
        &mut self,
        element_id: u32,
    ) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| canvas.duplicate_element(element_id))
    }

    pub fn select_pdf_canvas_elements(
        &self,
        page_index: u32,
        bounds: PdfCanvasBounds,
        fully_contained: bool,
    ) -> Result<Vec<PdfCanvasElement>> {
        self.pdf_canvas
            .as_ref()
            .ok_or_else(|| CoreError::UnsupportedFormat("this document is not a PDF".to_string()))?
            .select_elements_in(page_index, bounds, fully_contained)
    }

    pub fn pdf_canvas_image_preview(&self, element_id: u32) -> Result<(String, Vec<u8>, u32, u32)> {
        let canvas = self.pdf_canvas.as_ref().ok_or_else(|| {
            CoreError::UnsupportedFormat("this document is not a PDF".to_string())
        })?;
        // An image Titan inserted this session is still decoded in memory.
        if let Ok(preview) = canvas.element_image_preview(element_id) {
            return Ok(preview);
        }
        // Otherwise it came with the file and has to be read back out of it.
        let element = canvas.element(element_id)?.clone();
        let bytes = crate::codec::pdf::original_bytes(&self.residue).ok_or_else(|| {
            CoreError::UnsupportedFormat("this PDF has no original bytes to read".to_string())
        })?;
        crate::codec::pdf::canvas::embedded_image_preview(
            bytes,
            self.pdf_password
                .as_ref()
                .map(|password| password.0.as_str()),
            element.page_index,
            element.resource_name.as_deref(),
        )
    }

    pub fn pdf_canvas_group_members(&self, element_id: u32) -> Result<Vec<PdfCanvasElement>> {
        self.pdf_canvas
            .as_ref()
            .ok_or_else(|| CoreError::UnsupportedFormat("this document is not a PDF".to_string()))?
            .group_members(element_id)
    }

    pub fn transform_pdf_canvas_elements(
        &mut self,
        element_ids: Vec<u32>,
        bounds: PdfCanvasBounds,
    ) -> Result<PdfCanvasBatchEditOutcome> {
        self.commit_pdf_canvas_batch(|canvas| canvas.transform_elements(element_ids, bounds))
    }

    pub fn delete_pdf_canvas_elements(
        &mut self,
        element_ids: Vec<u32>,
    ) -> Result<PdfCanvasBatchEditOutcome> {
        self.commit_pdf_canvas_batch(|canvas| canvas.delete_elements(element_ids))
    }

    pub fn duplicate_pdf_canvas_elements(
        &mut self,
        element_ids: Vec<u32>,
    ) -> Result<PdfCanvasBatchEditOutcome> {
        self.commit_pdf_canvas_batch(|canvas| canvas.duplicate_elements(element_ids))
    }

    pub fn set_pdf_canvas_elements_locked(
        &mut self,
        element_ids: Vec<u32>,
        locked: bool,
    ) -> Result<PdfCanvasBatchEditOutcome> {
        self.commit_pdf_canvas_batch(|canvas| canvas.set_elements_locked(element_ids, locked))
    }

    pub fn group_pdf_canvas_elements(
        &mut self,
        element_ids: Vec<u32>,
    ) -> Result<PdfCanvasBatchEditOutcome> {
        self.commit_pdf_canvas_batch(|canvas| canvas.group_elements(element_ids))
    }

    pub fn ungroup_pdf_canvas_elements(
        &mut self,
        element_id: u32,
    ) -> Result<PdfCanvasBatchEditOutcome> {
        self.commit_pdf_canvas_batch(|canvas| canvas.ungroup_elements(element_id))
    }

    pub fn align_pdf_canvas_elements(
        &mut self,
        element_ids: Vec<u32>,
        alignment: PdfCanvasAlignment,
    ) -> Result<PdfCanvasBatchEditOutcome> {
        self.commit_pdf_canvas_batch(|canvas| canvas.align_elements(element_ids, alignment))
    }

    pub fn distribute_pdf_canvas_elements(
        &mut self,
        element_ids: Vec<u32>,
        distribution: PdfCanvasDistribution,
    ) -> Result<PdfCanvasBatchEditOutcome> {
        self.commit_pdf_canvas_batch(|canvas| canvas.distribute_elements(element_ids, distribution))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn snap_pdf_canvas_elements(
        &mut self,
        element_ids: Vec<u32>,
        delta_x: f64,
        delta_y: f64,
        tolerance: f64,
        grid_size: Option<f64>,
    ) -> Result<PdfCanvasBatchEditOutcome> {
        self.commit_pdf_canvas_batch(|canvas| {
            canvas.snap_elements(element_ids, delta_x, delta_y, tolerance, grid_size)
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_pdf_canvas_text(
        &mut self,
        page_index: u32,
        bounds: PdfCanvasBounds,
        text: String,
        font_name: Option<String>,
        font_size: f64,
        rotation_degrees: f64,
        color: Option<PdfCanvasColor>,
    ) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| {
            canvas.add_text_element(
                page_index,
                bounds,
                text,
                font_name,
                font_size,
                rotation_degrees,
                color,
            )
        })
    }

    pub fn add_pdf_canvas_image(
        &mut self,
        page_index: u32,
        bounds: PdfCanvasBounds,
        bytes: Vec<u8>,
        rotation_degrees: f64,
    ) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| {
            canvas.add_image_element(page_index, bounds, bytes, rotation_degrees)
        })
    }

    pub fn set_pdf_canvas_image_crop_and_mask(
        &mut self,
        element_id: u32,
        crop: Option<PdfCanvasImageCrop>,
        mask: Option<PdfCanvasImageMask>,
    ) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| canvas.set_image_crop_and_mask(element_id, crop, mask))
    }

    pub fn set_pdf_canvas_image_style(
        &mut self,
        element_id: u32,
        opacity: f64,
        blend_mode: PdfCanvasBlendMode,
    ) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| canvas.set_image_style(element_id, opacity, blend_mode))
    }

    pub fn replace_pdf_canvas_image(
        &mut self,
        element_id: u32,
        bytes: Vec<u8>,
    ) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| canvas.replace_image_element(element_id, bytes))
    }

    pub fn add_pdf_text_watermark(
        &mut self,
        options: PdfTextWatermarkOptions,
    ) -> Result<PdfDocumentEditOutcome> {
        self.commit_pdf_document_edit(|canvas| canvas.add_text_watermark(options))
    }

    pub fn add_pdf_image_watermark(
        &mut self,
        options: PdfImageWatermarkOptions,
    ) -> Result<PdfDocumentEditOutcome> {
        self.commit_pdf_document_edit(|canvas| canvas.add_image_watermark(options))
    }

    pub fn add_pdf_headers_and_footers(
        &mut self,
        options: PdfHeaderFooterOptions,
    ) -> Result<PdfDocumentEditOutcome> {
        self.commit_pdf_document_edit(|canvas| canvas.add_headers_and_footers(options))
    }

    pub fn add_pdf_page_numbers(
        &mut self,
        options: PdfPageNumberOptions,
    ) -> Result<PdfDocumentEditOutcome> {
        self.commit_pdf_document_edit(|canvas| canvas.add_page_numbers(options))
    }

    pub fn set_pdf_page_background_color(
        &mut self,
        page_indices: Vec<u32>,
        color: PdfCanvasColor,
    ) -> Result<PdfDocumentEditOutcome> {
        self.commit_pdf_document_edit(|canvas| {
            canvas.set_page_background_color(page_indices, color)
        })
    }

    pub fn set_pdf_page_background_image(
        &mut self,
        page_indices: Vec<u32>,
        bytes: Vec<u8>,
        opacity: f64,
    ) -> Result<PdfDocumentEditOutcome> {
        self.commit_pdf_document_edit(|canvas| {
            canvas.set_page_background_image(page_indices, bytes, opacity)
        })
    }

    pub fn clear_pdf_page_background(
        &mut self,
        page_indices: Vec<u32>,
    ) -> Result<PdfDocumentEditOutcome> {
        self.commit_pdf_document_edit(|canvas| canvas.clear_page_background(page_indices))
    }

    pub fn remove_pdf_document_decorations(
        &mut self,
        page_indices: Vec<u32>,
        kind: PdfDocumentDecorationKind,
    ) -> Result<PdfDocumentEditOutcome> {
        self.commit_pdf_document_edit(|canvas| {
            canvas.remove_document_decorations(page_indices, kind)
        })
    }

    /// Draw freehand strokes onto a page: a signature, an initial, a tick.
    ///
    /// Points are in displayed page coordinates, one list per continuous
    /// movement of the finger or pen.
    pub fn add_pdf_canvas_ink(
        &mut self,
        page_index: u32,
        strokes: Vec<Vec<PdfCanvasPoint>>,
        width: f64,
        color: PdfCanvasColor,
    ) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| canvas.add_ink_element(page_index, strokes, width, color))
    }

    /// Mark up text on the page: highlight, underline, strike through, squiggle.
    pub fn add_pdf_canvas_markup(
        &mut self,
        page_index: u32,
        kind: PdfAnnotationKind,
        regions: Vec<PdfCanvasBounds>,
        style: PdfAnnotationStyle,
        contents: String,
        author: String,
    ) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| {
            canvas.add_markup_annotation(page_index, kind, regions, style, contents, author)
        })
    }

    /// Leave a sticky note at a point on the page.
    pub fn add_pdf_canvas_note(
        &mut self,
        page_index: u32,
        at: PdfCanvasPoint,
        style: PdfAnnotationStyle,
        contents: String,
        author: String,
    ) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| {
            canvas.add_note_annotation(page_index, at, style, contents, author)
        })
    }

    /// Draw a rectangle, an ellipse, a line or an arrow.
    #[allow(clippy::too_many_arguments)]
    pub fn add_pdf_canvas_shape(
        &mut self,
        page_index: u32,
        kind: PdfAnnotationKind,
        from: PdfCanvasPoint,
        to: PdfCanvasPoint,
        style: PdfAnnotationStyle,
        contents: String,
        author: String,
    ) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| {
            canvas.add_shape_annotation(page_index, kind, from, to, style, contents, author)
        })
    }

    /// Put a box of text on the page without touching its drawing program.
    ///
    /// `callout` is empty for a plain box, or one or two points for a pointer:
    /// the tip first, then a knee the line bends at.
    pub fn add_pdf_canvas_text_box(
        &mut self,
        page_index: u32,
        bounds: PdfCanvasBounds,
        text: String,
        callout: Vec<PdfCanvasPoint>,
        style: PdfAnnotationStyle,
        author: String,
    ) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| {
            canvas.add_text_box_annotation(page_index, bounds, text, callout, style, author)
        })
    }

    /// Draw a closed polygon or an open polyline through a run of points.
    pub fn add_pdf_canvas_polygon(
        &mut self,
        page_index: u32,
        kind: PdfAnnotationKind,
        points: Vec<PdfCanvasPoint>,
        style: PdfAnnotationStyle,
        contents: String,
        author: String,
    ) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| {
            canvas.add_polygon_annotation(page_index, kind, points, style, contents, author)
        })
    }

    /// Answer a mark with a written reply.
    pub fn add_pdf_canvas_reply(
        &mut self,
        element_id: u32,
        contents: String,
        author: String,
    ) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| canvas.add_reply_annotation(element_id, contents, author))
    }

    /// Change how a mark is drawn.
    pub fn set_pdf_canvas_annotation_style(
        &mut self,
        element_id: u32,
        style: PdfAnnotationStyle,
    ) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| canvas.set_annotation_style(element_id, style))
    }

    /// Stamp a short phrase inside a border.
    pub fn add_pdf_canvas_stamp(
        &mut self,
        page_index: u32,
        bounds: PdfCanvasBounds,
        label: String,
        style: PdfAnnotationStyle,
        author: String,
    ) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| {
            canvas.add_stamp_annotation(page_index, bounds, label, style, author)
        })
    }

    /// Retype the comment on an annotation.
    pub fn set_pdf_canvas_annotation_contents(
        &mut self,
        element_id: u32,
        contents: String,
    ) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| canvas.set_annotation_contents(element_id, contents))
    }

    pub fn pdf_bookmarks(&self) -> Result<&[PdfBookmark]> {
        Ok(self
            .pdf_canvas
            .as_ref()
            .ok_or_else(|| CoreError::UnsupportedFormat("this document is not a PDF".to_string()))?
            .bookmarks())
    }

    pub fn add_pdf_bookmark(
        &mut self,
        parent_id: Option<u32>,
        sibling_index: u32,
        title: String,
        target: PdfCanvasLinkTarget,
        open: bool,
    ) -> Result<PdfBookmark> {
        self.commit_pdf_navigation(|canvas| {
            canvas.add_bookmark(parent_id, sibling_index, title, target, open)
        })
    }

    pub fn rename_pdf_bookmark(&mut self, id: u32, title: String) -> Result<PdfBookmark> {
        self.commit_pdf_navigation(|canvas| canvas.rename_bookmark(id, title))
    }

    pub fn set_pdf_bookmark_target(
        &mut self,
        id: u32,
        target: PdfCanvasLinkTarget,
    ) -> Result<PdfBookmark> {
        self.commit_pdf_navigation(|canvas| canvas.set_bookmark_target(id, target))
    }

    pub fn set_pdf_bookmark_open(&mut self, id: u32, open: bool) -> Result<PdfBookmark> {
        self.commit_pdf_navigation(|canvas| canvas.set_bookmark_open(id, open))
    }

    pub fn reorder_pdf_bookmark(
        &mut self,
        id: u32,
        parent_id: Option<u32>,
        sibling_index: u32,
    ) -> Result<PdfBookmark> {
        self.commit_pdf_navigation(|canvas| canvas.reorder_bookmark(id, parent_id, sibling_index))
    }

    pub fn delete_pdf_bookmark(&mut self, id: u32) -> Result<()> {
        self.commit_pdf_navigation(|canvas| canvas.delete_bookmark(id))
    }

    /// Change the document's title, author, subject, keywords and the rest, as
    /// an edit of the open document: undone like any other, and written with
    /// the next save. Committed the way a bookmark is, since both change the
    /// document rather than one of its pages.
    pub fn set_pdf_metadata(
        &mut self,
        edit: crate::codec::pdf::metadata::PdfInfoEdit,
    ) -> Result<()> {
        self.commit_pdf_navigation(|canvas| canvas.set_metadata(edit))
    }

    pub fn pdf_named_destinations(&self) -> Result<&[PdfNamedDestination]> {
        Ok(self
            .pdf_canvas
            .as_ref()
            .ok_or_else(|| CoreError::UnsupportedFormat("this document is not a PDF".to_string()))?
            .named_destinations())
    }

    pub fn add_pdf_named_destination(
        &mut self,
        name: String,
        page_index: u32,
    ) -> Result<PdfNamedDestination> {
        self.commit_pdf_navigation(|canvas| canvas.add_named_destination(name, page_index))
    }

    pub fn rename_pdf_named_destination(
        &mut self,
        old_name: &str,
        new_name: String,
    ) -> Result<PdfNamedDestination> {
        self.commit_pdf_navigation(|canvas| canvas.rename_named_destination(old_name, new_name))
    }

    pub fn set_pdf_named_destination_page(
        &mut self,
        name: &str,
        page_index: u32,
    ) -> Result<PdfNamedDestination> {
        self.commit_pdf_navigation(|canvas| canvas.set_named_destination_page(name, page_index))
    }

    pub fn delete_pdf_named_destination(&mut self, name: &str) -> Result<()> {
        self.commit_pdf_navigation(|canvas| canvas.delete_named_destination(name))
    }

    pub fn add_pdf_canvas_url_link(
        &mut self,
        page_index: u32,
        bounds: PdfCanvasBounds,
        url: String,
    ) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| canvas.add_url_link(page_index, bounds, url))
    }

    pub fn add_pdf_canvas_page_link(
        &mut self,
        page_index: u32,
        bounds: PdfCanvasBounds,
        target_page_index: u32,
    ) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| canvas.add_page_link(page_index, bounds, target_page_index))
    }

    pub fn set_pdf_canvas_link_url(
        &mut self,
        element_id: u32,
        url: String,
    ) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| canvas.set_link_url(element_id, url))
    }

    pub fn set_pdf_canvas_link_page(
        &mut self,
        element_id: u32,
        target_page_index: u32,
    ) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| canvas.set_link_page(element_id, target_page_index))
    }

    pub fn set_pdf_canvas_link_named_destination(
        &mut self,
        element_id: u32,
        name: String,
    ) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| canvas.set_link_named_destination(element_id, name))
    }

    pub fn add_pdf_canvas_page(
        &mut self,
        at: u32,
        width: f64,
        height: f64,
    ) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| canvas.add_blank_page(at, width, height))
    }

    /// Delete a page, and with it what led to it: links and named
    /// destinations into it go, and a bookmark into it stays as a heading
    /// (the canvas's `delete_page_for_extraction`). Refusing until each was
    /// removed by hand made a page of nearly any document with a table of
    /// contents impossible to delete; Undo brings the page back.
    pub fn delete_pdf_canvas_page(&mut self, page_index: u32) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| canvas.delete_page_for_extraction(page_index))
    }

    /// Delete a page for an extraction or a split: links, bookmarks and named
    /// destinations that led to it go with it (see the canvas's
    /// `delete_page_for_extraction`).
    pub fn delete_pdf_canvas_page_for_extraction(&mut self, page_index: u32) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| canvas.delete_page_for_extraction(page_index))
    }

    pub fn reorder_pdf_canvas_page(
        &mut self,
        page_index: u32,
        to: u32,
    ) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| canvas.reorder_page(page_index, to))
    }

    /// Turn a page on the screen, in quarter turns clockwise.
    pub fn rotate_pdf_canvas_page(
        &mut self,
        page_index: u32,
        degrees: i32,
    ) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| canvas.rotate_page(page_index, degrees))
    }

    pub fn resize_pdf_canvas_page(
        &mut self,
        page_index: u32,
        width: f64,
        height: f64,
    ) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| canvas.resize_page(page_index, width, height))
    }

    /// Discard recognition results so the pages can be recognized again.
    ///
    /// Like [`Self::apply_pdf_ocr`] this is a derived read result, not an edit,
    /// so it neither marks the document dirty nor touches undo history.
    pub fn clear_pdf_ocr(&mut self, page_indices: Vec<u32>) -> Result<u32> {
        let canvas = self.pdf_canvas.as_mut().ok_or_else(|| {
            CoreError::UnsupportedFormat("this document is not a PDF".to_string())
        })?;
        let cleared = canvas.clear_ocr(&page_indices)?;
        let text = canvas.text();
        self.buffer = TextBuffer::from_text(&text);
        self.history.clear();
        Ok(cleared)
    }

    /// Write recognized words onto the selected scans as an invisible layer.
    ///
    /// Unlike [`Self::convert_scanned_pdf_page_to_editable_blank`] the scan
    /// survives: the page keeps its own drawing program and gains a text layer
    /// over it, which is what makes the file searchable after reopening.
    pub fn persist_pdf_ocr_layer(
        &mut self,
        page_indices: Vec<u32>,
    ) -> Result<PdfDocumentEditOutcome> {
        self.commit_pdf_document_edit(|canvas| canvas.persist_ocr_layer(&page_indices))
    }

    pub fn convert_scanned_pdf_page_to_editable_blank(
        &mut self,
        page_index: u32,
    ) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| canvas.convert_scanned_page_to_editable_blank(page_index))
    }

    pub fn undo_pdf_canvas(&mut self) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| canvas.undo())
    }

    pub fn redo_pdf_canvas(&mut self) -> Result<PdfCanvasEditOutcome> {
        self.commit_pdf_canvas(|canvas| canvas.redo())
    }

    fn commit_pdf_canvas(
        &mut self,
        change: impl FnOnce(&mut PdfCanvas) -> Result<PdfCanvasEditOutcome>,
    ) -> Result<PdfCanvasEditOutcome> {
        self.ensure_no_pdf_structure_edits("starting positioned canvas edits")?;
        if self.pdf_flat_edits_used {
            return Err(CoreError::Encode(
                "this PDF was edited through its flat text view in the current session; reopen the saved file before starting positioned canvas edits"
                    .to_string(),
            ));
        }
        let canvas = self.pdf_canvas.as_mut().ok_or_else(|| {
            CoreError::UnsupportedFormat("this document is not a PDF".to_string())
        })?;
        // Checked here rather than inside each canvas operation. This refuses
        // every edit to the file equally, and a guard that fourteen methods
        // must remember to call is one the fifteenth will not.
        if let Some(reason) = canvas.document_refusal() {
            return Err(CoreError::Encode(reason.to_string()));
        }
        let epoch = canvas.mutation_epoch();
        let file_epoch = canvas.file_epoch();
        // Every canvas operation is all-or-nothing. Several mutate a page and
        // only then reach work that can fail: a refused edit that left the
        // page changed would be visible on screen with no history entry
        // describing it, so it could not be undone.
        let checkpoint = canvas.checkpoint();
        let outcome = match change(canvas) {
            Ok(outcome) => outcome,
            Err(error) => {
                canvas.restore(checkpoint);
                return Err(error);
            }
        };
        if canvas.mutation_epoch() == epoch {
            // Nothing was mutated, so nothing about the text moved.
            let mut outcome = outcome;
            outcome.text_patch = Some(empty_text_patch());
            return Ok(outcome);
        }
        let file_state_changed = canvas.file_epoch() != file_epoch;
        // Splice the one page that changed rather than rebuilding the rope from
        // the whole document. Building a rope is proportional to the text, and
        // this runs on the synchronous per-keystroke path that §2.6 exists to
        // keep fast: on a long scanned document the rebuild dominates the edit.
        // The same splice serves both sides: it updates the rope here and is
        // handed back so the caller can patch its own copy instead of being
        // sent the whole document. When there is no splice the caller re-reads
        // the text: see `PdfCanvasEditOutcome::text_patch`.
        let mut outcome = outcome;
        match text_change(&checkpoint, canvas) {
            TextChange::None => outcome.text_patch = Some(empty_text_patch()),
            TextChange::Splice {
                start,
                end,
                replacement,
            } => {
                self.buffer.remove(start, end)?;
                self.buffer.insert(start, &replacement)?;
                outcome.text_patch = Some(PdfCanvasTextPatch {
                    start: u32::try_from(start).map_err(|_| {
                        CoreError::Encode("PDF text is too large for UTF-16 offsets".to_string())
                    })?,
                    end: u32::try_from(end).map_err(|_| {
                        CoreError::Encode("PDF text is too large for UTF-16 offsets".to_string())
                    })?,
                    replacement,
                });
            }
            TextChange::Rebuild => self.buffer = TextBuffer::from_text(&canvas.text()),
        }
        // Flat-text history cannot invert geometry. Canvas commands carry
        // their own exact before/after state.
        self.history.clear();
        if file_state_changed {
            self.dirty = true;
        }
        self.revision = self.revision.saturating_add(1);
        Ok(outcome)
    }

    fn commit_pdf_canvas_batch(
        &mut self,
        change: impl FnOnce(&mut PdfCanvas) -> Result<PdfCanvasBatchEditOutcome>,
    ) -> Result<PdfCanvasBatchEditOutcome> {
        self.ensure_no_pdf_structure_edits("starting positioned canvas edits")?;
        if self.pdf_flat_edits_used {
            return Err(CoreError::Encode(
                "this PDF was edited through its flat text view in the current session; reopen the saved file before starting positioned canvas edits"
                    .to_string(),
            ));
        }
        let canvas = self.pdf_canvas.as_mut().ok_or_else(|| {
            CoreError::UnsupportedFormat("this document is not a PDF".to_string())
        })?;
        if let Some(reason) = canvas.document_refusal() {
            return Err(CoreError::Encode(reason.to_string()));
        }
        let epoch = canvas.mutation_epoch();
        let file_epoch = canvas.file_epoch();
        let checkpoint = canvas.checkpoint();
        let mut outcome = match change(canvas) {
            Ok(outcome) => outcome,
            Err(error) => {
                canvas.restore(checkpoint);
                return Err(error);
            }
        };
        if canvas.mutation_epoch() == epoch {
            outcome.text_patch = Some(empty_text_patch());
            return Ok(outcome);
        }
        let file_state_changed = canvas.file_epoch() != file_epoch;
        match text_change(&checkpoint, canvas) {
            TextChange::None => outcome.text_patch = Some(empty_text_patch()),
            TextChange::Splice {
                start,
                end,
                replacement,
            } => {
                self.buffer.remove(start, end)?;
                self.buffer.insert(start, &replacement)?;
                outcome.text_patch = Some(PdfCanvasTextPatch {
                    start: u32::try_from(start).map_err(|_| {
                        CoreError::Encode("PDF text is too large for UTF-16 offsets".to_string())
                    })?,
                    end: u32::try_from(end).map_err(|_| {
                        CoreError::Encode("PDF text is too large for UTF-16 offsets".to_string())
                    })?,
                    replacement,
                });
            }
            TextChange::Rebuild => self.buffer = TextBuffer::from_text(&canvas.text()),
        }
        self.history.clear();
        if file_state_changed {
            self.dirty = true;
        }
        self.revision = self.revision.saturating_add(1);
        Ok(outcome)
    }

    fn commit_pdf_document_edit(
        &mut self,
        change: impl FnOnce(&mut PdfCanvas) -> Result<PdfDocumentEditOutcome>,
    ) -> Result<PdfDocumentEditOutcome> {
        self.ensure_no_pdf_structure_edits("starting positioned canvas edits")?;
        if self.pdf_flat_edits_used {
            return Err(CoreError::Encode(
                "this PDF was edited through its flat text view in the current session; reopen the saved file before starting positioned canvas edits"
                    .to_string(),
            ));
        }
        let canvas = self.pdf_canvas.as_mut().ok_or_else(|| {
            CoreError::UnsupportedFormat("this document is not a PDF".to_string())
        })?;
        if let Some(reason) = canvas.document_refusal() {
            return Err(CoreError::Encode(reason.to_string()));
        }
        let epoch = canvas.mutation_epoch();
        let file_epoch = canvas.file_epoch();
        let checkpoint = canvas.checkpoint();
        let mut outcome = match change(canvas) {
            Ok(outcome) => outcome,
            Err(error) => {
                canvas.restore(checkpoint);
                return Err(error);
            }
        };
        if canvas.mutation_epoch() == epoch {
            outcome.text_patch = Some(empty_text_patch());
            return Ok(outcome);
        }
        let file_state_changed = canvas.file_epoch() != file_epoch;
        match text_change(&checkpoint, canvas) {
            TextChange::None => outcome.text_patch = Some(empty_text_patch()),
            TextChange::Splice {
                start,
                end,
                replacement,
            } => {
                self.buffer.remove(start, end)?;
                self.buffer.insert(start, &replacement)?;
                outcome.text_patch = Some(PdfCanvasTextPatch {
                    start: u32::try_from(start).map_err(|_| {
                        CoreError::Encode("PDF text is too large for UTF-16 offsets".to_string())
                    })?,
                    end: u32::try_from(end).map_err(|_| {
                        CoreError::Encode("PDF text is too large for UTF-16 offsets".to_string())
                    })?,
                    replacement,
                });
            }
            TextChange::Rebuild => self.buffer = TextBuffer::from_text(&canvas.text()),
        }
        self.history.clear();
        if file_state_changed {
            self.dirty = true;
        }
        self.revision = self.revision.saturating_add(1);
        Ok(outcome)
    }

    fn commit_pdf_navigation<T>(
        &mut self,
        change: impl FnOnce(&mut PdfCanvas) -> Result<T>,
    ) -> Result<T> {
        self.ensure_no_pdf_structure_edits("editing navigation")?;
        if self.pdf_flat_edits_used {
            return Err(CoreError::Encode(
                "this PDF was edited through its flat text view in the current session; reopen the saved file before editing navigation"
                    .to_string(),
            ));
        }
        let canvas = self.pdf_canvas.as_mut().ok_or_else(|| {
            CoreError::UnsupportedFormat("this document is not a PDF".to_string())
        })?;
        if let Some(reason) = canvas.document_refusal() {
            return Err(CoreError::Encode(reason.to_string()));
        }
        let epoch = canvas.mutation_epoch();
        let file_epoch = canvas.file_epoch();
        let checkpoint = canvas.checkpoint();
        let value = match change(canvas) {
            Ok(value) => value,
            Err(error) => {
                canvas.restore(checkpoint);
                return Err(error);
            }
        };
        if canvas.mutation_epoch() == epoch {
            return Ok(value);
        }
        self.history.clear();
        if canvas.file_epoch() != file_epoch {
            self.dirty = true;
        }
        self.revision = self.revision.saturating_add(1);
        Ok(value)
    }

    /// Confirm bytes for `encoded_revision` reached storage. A save finishing
    /// after a newer edit cannot clear that newer state's dirty flag.
    pub fn mark_saved(&mut self, encoded_revision: u64) -> bool {
        let current = encoded_revision == self.revision;
        if current {
            self.dirty = false;
            // The work is in its real file now, so the crash snapshot beside it
            // is stale and the host may delete it.
            self.autosave.saved();
        } else {
            // An older write may have reached the same file after a newer
            // snapshot. Conservatively keep the document unsaved so closing
            // cannot silently accept stale bytes on disk.
            self.dirty = true;
        }
        current
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    // -----------------------------------------------------------------------
    // Autosave and crash recovery (SHIP.md task 14)
    // -----------------------------------------------------------------------

    /// Remember what the file looked like when it was opened.
    ///
    /// The host calls this with the bytes it read, because Rust never touches
    /// the filesystem: an Android `Uri` from the system picker cannot be held
    /// here. Without it [`Document::source_conflict`] has nothing to compare
    /// against and answers `None`, which is the honest answer for a document
    /// that arrived from a share sheet and has no file behind it at all.
    pub fn remember_source(&mut self, bytes: &[u8]) {
        self.source = Some(crate::core::autosave::SourceFingerprint::of(bytes));
    }

    /// The fingerprint of what was opened, if it is known.
    pub fn source_fingerprint(&self) -> Option<&crate::core::autosave::SourceFingerprint> {
        self.source.as_ref()
    }

    /// Whether the file on disk is still the one this was opened from.
    ///
    /// `current` is what the host just read from that file. A conflict is
    /// **blocking**: saving over somebody else's work loses the same afternoon
    /// a crash would, just theirs rather than the user's.
    pub fn source_conflict(&self, current: &[u8]) -> Option<crate::core::refusal::Refusal> {
        let current = crate::core::autosave::SourceFingerprint::of(current);
        crate::core::autosave::source_conflict(self.source.as_ref(), Some(&current))
    }

    /// How often a snapshot is taken.
    pub fn autosave_interval_seconds(&self) -> u64 {
        self.autosave.interval_seconds()
    }

    /// Change the snapshot interval. Zero is clamped to one second.
    pub fn set_autosave_interval_seconds(&mut self, seconds: u64) {
        self.autosave = crate::core::autosave::Autosave::new(seconds);
    }

    /// Whether a snapshot is worth taking at `now` (unix seconds).
    ///
    /// Cheap: it compares a revision and a clock and does not touch the
    /// document. A host may call it on a timer without thinking about cost.
    pub fn autosave_due(&self, now: u64) -> bool {
        self.autosave.due(self.revision, self.dirty, now)
    }

    /// Take one, if one is due.
    ///
    /// Encodes the document: real work, which is exactly why
    /// [`Document::autosave_due`] exists to be asked first. `None` when nothing
    /// needs saving, so a host can call this on a timer and write whatever
    /// comes back.
    pub fn autosave_snapshot(
        &mut self,
        now: u64,
    ) -> Result<Option<crate::core::autosave::Snapshot>> {
        if !self.autosave_due(now) {
            return Ok(None);
        }
        let bytes = self.encode()?;
        let snapshot = crate::core::autosave::Snapshot {
            digest: crate::core::hash::sha256_hex(&bytes),
            bytes,
            format: self.format,
            revision: self.revision,
            taken_at: now,
        };
        self.autosave.took(&snapshot);
        Ok(Some(snapshot))
    }

    /// Whether a snapshot the host wrote has been superseded by a real save and
    /// can be deleted.
    pub fn autosave_snapshot_is_stale(&self) -> bool {
        self.autosave.snapshot_is_stale()
    }

    // -----------------------------------------------------------------------
    // Search and replace
    // -----------------------------------------------------------------------

    pub fn find_all(&self, query: &SearchQuery, limit: Option<usize>) -> Result<Vec<Match>> {
        search::find_all(&self.buffer.text(), query, limit)
    }

    pub fn count_matches(&self, query: &SearchQuery) -> Result<usize> {
        search::count_matches(&self.buffer.text(), query)
    }

    pub fn find_next(&self, query: &SearchQuery, from: usize, wrap: bool) -> Result<Option<Match>> {
        search::find_next(&self.buffer.text(), query, from, wrap)
    }

    pub fn find_prev(
        &self,
        query: &SearchQuery,
        before: usize,
        wrap: bool,
    ) -> Result<Option<Match>> {
        search::find_prev(&self.buffer.text(), query, before, wrap)
    }

    /// Replace every match in one undoable step.
    ///
    /// Applied back-to-front so each edit's offsets are still valid when it
    /// runs: replacing forwards would shift every subsequent match.
    pub fn replace_all(&mut self, query: &SearchQuery, replacement: &str) -> Result<usize> {
        let replacements = search::compute_replacements(&self.buffer.text(), query, replacement)?;
        if replacements.is_empty() {
            return Ok(0);
        }
        let count = replacements.len();

        let mut steps = Vec::new();
        for r in replacements.iter().rev() {
            let removed = self.buffer.slice(r.start, r.end)?;
            if !removed.is_empty() {
                steps.push(Edit::Delete {
                    at: r.start,
                    text: removed,
                });
            }
            if !r.text.is_empty() {
                steps.push(Edit::Insert {
                    at: r.start,
                    text: r.text.clone(),
                });
            }
        }

        if steps.is_empty() {
            return Ok(0);
        }
        self.commit(Edit::Compound(steps))?;
        Ok(count)
    }

    // -----------------------------------------------------------------------
    // Line operations
    //
    // Each rewrites a span of whole lines as a single replace, so undo restores
    // the block exactly as it was.
    // -----------------------------------------------------------------------

    fn line_span(&self, from: usize, to: usize) -> Result<(usize, usize, Vec<String>)> {
        let count = self.buffer.len_lines();
        if from >= to {
            return Err(CoreError::InvertedRange {
                start: from,
                end: to,
            });
        }
        if from >= count {
            return Err(CoreError::NoSuchLine { line: from, count });
        }
        let last = to.min(count) - 1;
        let start = self.buffer.line_start(from)?;
        let end = self.buffer.line_end(last, false)?;
        let mut lines = Vec::with_capacity(last - from + 1);
        for line in from..=last {
            lines.push(self.buffer.line_text(line)?);
        }
        Ok((start, end, lines))
    }

    /// Replace a whole-line span with new content, as one undo step.
    fn rewrite_lines(&mut self, start: usize, end: usize, joined: String) -> Result<EditOutcome> {
        self.replace(start, end, &joined)
    }

    pub fn sort_lines(
        &mut self,
        from: usize,
        to: usize,
        options: SortOptions,
    ) -> Result<EditOutcome> {
        let (start, end, lines) = self.line_span(from, to)?;
        let sorted = operations::sort_lines(&lines, options);
        self.rewrite_lines(start, end, sorted.join(self.line_ending.as_str()))
    }

    pub fn transform_case_lines(
        &mut self,
        from: usize,
        to: usize,
        kind: CaseTransform,
    ) -> Result<EditOutcome> {
        let (start, end, lines) = self.line_span(from, to)?;
        let joined = lines.join(self.line_ending.as_str());
        let transformed = operations::transform_case(&joined, kind);
        self.rewrite_lines(start, end, transformed)
    }

    /// Case-transform an arbitrary character range, not just whole lines.
    pub fn transform_case_range(
        &mut self,
        start: usize,
        end: usize,
        kind: CaseTransform,
    ) -> Result<EditOutcome> {
        let selected = self.buffer.slice(start, end)?;
        let transformed = operations::transform_case(&selected, kind);
        self.replace(start, end, &transformed)
    }

    pub fn indent_lines(&mut self, from: usize, to: usize, unit: &str) -> Result<EditOutcome> {
        let (start, end, lines) = self.line_span(from, to)?;
        let indented = operations::indent(&lines, unit);
        self.rewrite_lines(start, end, indented.join(self.line_ending.as_str()))
    }

    pub fn outdent_lines(&mut self, from: usize, to: usize, unit: &str) -> Result<EditOutcome> {
        let (start, end, lines) = self.line_span(from, to)?;
        let outdented = operations::outdent(&lines, unit);
        self.rewrite_lines(start, end, outdented.join(self.line_ending.as_str()))
    }

    pub fn join_lines(&mut self, from: usize, to: usize, separator: &str) -> Result<EditOutcome> {
        let (start, end, lines) = self.line_span(from, to)?;
        let joined = operations::join_lines(&lines, separator);
        self.rewrite_lines(start, end, joined)
    }

    pub fn duplicate_lines(&mut self, from: usize, to: usize) -> Result<EditOutcome> {
        let (start, end, lines) = self.line_span(from, to)?;
        let eol = self.line_ending.as_str();
        let block = lines.join(eol);
        let doubled = format!("{block}{eol}{block}");
        self.rewrite_lines(start, end, doubled)
    }

    /// Delete whole lines, including their terminator.
    pub fn delete_lines(&mut self, from: usize, to: usize) -> Result<EditOutcome> {
        let count = self.buffer.len_lines();
        if from >= to {
            return Err(CoreError::InvertedRange {
                start: from,
                end: to,
            });
        }
        if from >= count {
            return Err(CoreError::NoSuchLine { line: from, count });
        }
        let last = to.min(count) - 1;
        let start = self.buffer.line_start(from)?;
        // Take the trailing break too, unless this is the final line: in which
        // case take the *preceding* break, so no blank line is left behind.
        let (start, end) = if last + 1 < count {
            (start, self.buffer.line_end(last, true)?)
        } else if from > 0 {
            (
                self.buffer.line_end(from - 1, false)?,
                self.buffer.line_end(last, true)?,
            )
        } else {
            (start, self.buffer.line_end(last, true)?)
        };
        self.replace(start, end, "")
    }

    pub fn move_lines(&mut self, from: usize, to: usize, delta: isize) -> Result<EditOutcome> {
        let count = self.buffer.len_lines();
        let mut all = Vec::with_capacity(count);
        for line in 0..count {
            all.push(self.buffer.line_text(line)?);
        }
        let Some((region_start, rewritten)) = operations::move_lines(&all, from, to, delta) else {
            // Out of range: report no change rather than clamping to something
            // the user did not ask for.
            return Ok(EditOutcome {
                revision: self.revision,
                at: 0,
                removed: 0,
                inserted: 0,
            });
        };
        let region_end = region_start + rewritten.len();
        let (start, end, _) = self.line_span(region_start, region_end)?;
        self.rewrite_lines(start, end, rewritten.join(self.line_ending.as_str()))
    }

    /// Strip trailing spaces and tabs from every line in the document.
    pub fn trim_trailing_whitespace(&mut self) -> Result<EditOutcome> {
        let count = self.buffer.len_lines();
        let (start, end, lines) = self.line_span(0, count)?;
        let trimmed = operations::trim_trailing_whitespace(&lines);
        if trimmed == lines {
            return Ok(EditOutcome {
                revision: self.revision,
                at: 0,
                removed: 0,
                inserted: 0,
            });
        }
        self.rewrite_lines(start, end, trimmed.join(self.line_ending.as_str()))
    }

    // -----------------------------------------------------------------------
    // Conversion
    // -----------------------------------------------------------------------

    /// Rewrite every line terminator to `target`.
    ///
    /// Explicit, never automatic: silently normalising on save would rewrite
    /// every line of a file the user only meant to spell-check.
    pub fn normalize_line_endings(&mut self, target: LineEnding) -> Result<EditOutcome> {
        let text = self.buffer.text();
        let eol = target.as_str();
        // Collapse to LF first so CRLF is not turned into CRCRLF.
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        let normalized = if eol == "\n" {
            normalized
        } else {
            normalized.replace('\n', eol)
        };
        if normalized == text {
            self.line_ending = target;
            return Ok(EditOutcome {
                revision: self.revision,
                at: 0,
                removed: 0,
                inserted: 0,
            });
        }
        let len = self.buffer.len_utf16();
        let outcome = self.replace(0, len, &normalized)?;
        self.line_ending = target;
        Ok(outcome)
    }

    /// Change the charset used when saving. Does not alter the text, so it is
    /// not undoable, but it does dirty the document, since the bytes on disk
    /// would now differ.
    pub fn set_encoding(&mut self, charset: Charset, bom: bool) {
        let encoding = EncodingInfo {
            charset,
            bom,
            // A deliberate re-encode is not the lossy decode we started from.
            lossy: false,
        };
        if self.encoding == encoding {
            return;
        }
        self.encoding = encoding;
        self.dirty = true;
        self.revision = self.revision.saturating_add(1);
    }

    pub fn statistics(&self) -> TextStatistics {
        analysis::analyze(&self.buffer.text())
    }

    // -----------------------------------------------------------------------
    // Reads
    // -----------------------------------------------------------------------

    pub fn text_range(&self, start: usize, end: usize) -> Result<String> {
        self.buffer.slice(start, end)
    }

    /// Read lines `[from, to)`: the windowed read a viewport renderer uses
    /// instead of pulling the whole document across the bridge.
    pub fn lines_text(&self, from: usize, to: usize) -> Result<String> {
        self.buffer.lines_text(from, to)
    }

    pub fn line_text(&self, line: usize) -> Result<String> {
        self.buffer.line_text(line)
    }

    /// UTF-16 offsets bounding a line, for go-to-line and caret placement.
    pub fn line_bounds(&self, line: usize) -> Result<(usize, usize)> {
        Ok((
            self.buffer.line_start(line)?,
            self.buffer.line_end(line, false)?,
        ))
    }

    pub fn line_of_offset(&self, offset: usize) -> Result<usize> {
        self.buffer.utf16_to_line(offset)
    }

    pub fn line_count(&self) -> usize {
        self.buffer.len_lines()
    }

    pub fn text(&self) -> String {
        self.buffer.text()
    }

    pub fn line_ending(&self) -> LineEnding {
        self.line_ending
    }

    pub fn stats(&self) -> DocumentStats {
        let (can_undo, can_redo) = self
            .pdf_structure
            .as_ref()
            .filter(|structure| {
                structure.has_changes() || structure.can_undo() || structure.can_redo()
            })
            .map(|structure| (structure.can_undo(), structure.can_redo()))
            .or_else(|| {
                self.pdf_canvas
                    .as_ref()
                    .filter(|canvas| {
                        canvas.has_user_edits() || canvas.can_undo() || canvas.can_redo()
                    })
                    .map(|canvas| (canvas.can_undo(), canvas.can_redo()))
            })
            .unwrap_or_else(|| (self.history.can_undo(), self.history.can_redo()));
        DocumentStats {
            len_utf16: self.buffer.len_utf16(),
            len_chars: self.buffer.len_chars(),
            len_bytes: self.buffer.len_bytes(),
            len_lines: self.buffer.len_lines(),
            dirty: self.dirty,
            revision: self.revision,
            can_undo,
            can_redo,
            charset: self.encoding.charset.name().to_string(),
            has_bom: self.encoding.bom,
            lossy: self.encoding.lossy,
            line_ending: self.line_ending,
            format: self.format,
        }
    }
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

// ---------------------------------------------------------------------------
// Registry
// ---------------------------------------------------------------------------

/// Handles are `u32` rather than `u64` so they arrive in Dart as `int` instead
/// of `BigInt`. Four billion opens in one process is not a reachable limit.
pub type DocumentId = u32;

/// The open documents, each behind its own lock.
///
/// The registry lock covers the *map* only, and is held just long enough to
/// look a handle up. A single lock over the documents themselves would mean one
/// slow operation: applying OCR to a large scan, decoding a 40-megapixel image:
/// froze every other open document with it, on the same thread pool the UI is
/// waiting on.
///
/// One consequence worth knowing: the per-document lock is **not reentrant**.
/// A closure passed to `with_document` must not itself call back into the
/// registry for the same handle.
static DOCUMENTS: LazyLock<RwLock<HashMap<DocumentId, Arc<Mutex<Document>>>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));
static NEXT_ID: AtomicU32 = AtomicU32::new(1);

/// Register a document and return its handle.
pub fn register(document: Document) -> DocumentId {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    DOCUMENTS
        .write()
        .expect("document registry poisoned")
        .insert(id, Arc::new(Mutex::new(document)));
    id
}

/// Take one document's lock, releasing the registry's first.
fn document_handle(id: DocumentId) -> Result<Arc<Mutex<Document>>> {
    let guard = DOCUMENTS.read().expect("document registry poisoned");
    guard.get(&id).cloned().ok_or(CoreError::NoSuchDocument(id))
}

pub fn with_document<T>(id: DocumentId, f: impl FnOnce(&Document) -> T) -> Result<T> {
    let handle = document_handle(id)?;
    // A panic while editing one document poisons only that document, rather
    // than taking every other open file down with it.
    let guard = handle.lock().expect("document lock poisoned");
    Ok(f(&guard))
}

pub fn with_document_mut<T>(id: DocumentId, f: impl FnOnce(&mut Document) -> T) -> Result<T> {
    let handle = document_handle(id)?;
    let mut guard = handle.lock().expect("document lock poisoned");
    Ok(f(&mut guard))
}

pub fn close(id: DocumentId) -> Result<()> {
    DOCUMENTS
        .write()
        .expect("document registry poisoned")
        .remove(&id)
        .map(|_| ())
        .ok_or(CoreError::NoSuchDocument(id))
}

pub fn open_count() -> usize {
    DOCUMENTS.read().expect("document registry poisoned").len()
}

/// How an edit changed the document text.
enum TextChange {
    /// No page's text changed, so the text already in hand is correct.
    ///
    /// This is the common case, not a corner one: dragging, resizing, locking
    /// and restacking an object all leave every character where it was. They
    /// also fire continuously while a finger is down, which is exactly when
    /// rebuilding the rope and shipping the document across the bridge is
    /// least affordable.
    None,
    /// Exactly one page changed: replace `[start, end)` with `replacement`.
    Splice {
        start: usize,
        end: usize,
        replacement: String,
    },
    /// Structural, so every offset after the change may have moved.
    Rebuild,
}

/// What an edit did to the document text, by comparing the pages either side.
///
/// Anything structural, a page added, deleted or reordered, moves every range
/// after it, and rebuilding is both simpler and far rarer than the
/// per-keystroke case this exists for.
fn text_change(
    checkpoint: &crate::codec::pdf::canvas::CanvasCheckpoint,
    canvas: &PdfCanvas,
) -> TextChange {
    let before = checkpoint.pages();
    let after = canvas.pages();
    if before.len() != after.len() {
        return TextChange::Rebuild;
    }

    let mut changed = None;
    for (index, (old, new)) in before.iter().zip(after).enumerate() {
        if old.text() != new.text() {
            // A second changed page means the splice would need to account for
            // every range between them; fall back rather than get it subtly
            // wrong.
            if changed.is_some() {
                return TextChange::Rebuild;
            }
            changed = Some(index);
        }
    }

    match changed {
        None => TextChange::None,
        Some(index) => TextChange::Splice {
            start: before[index].text_start as usize,
            end: before[index].text_end as usize,
            replacement: after[index].text().to_string(),
        },
    }
}

/// A splice that changes nothing, for an edit that left the text alone.
///
/// Sent rather than "re-read the document" so the caller can apply every
/// outcome the same way, and so an edit that did not touch the text does not
/// cost a copy of all of it.
fn empty_text_patch() -> PdfCanvasTextPatch {
    PdfCanvasTextPatch {
        start: 0,
        end: 0,
        replacement: String::new(),
    }
}
