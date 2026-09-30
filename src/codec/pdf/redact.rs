//! Destructive PDF redaction.
//!
//! A black rectangle is not a redaction: the text below it remains searchable,
//! and an image below it can still be extracted. This module first removes the
//! drawing objects covered by every requested region, then writes an opaque
//! replacement into the page program. The save is still an incremental update,
//! so the original revision remains at the start of the file; callers that need
//! forensic removal of revision history must explicitly run the full-rewrite
//! optimiser after redacting.
//!
//! The canvas gives each modelled operation a stable source address. That lets
//! this path share the ordinary append-only writer rather than building a
//! second content rewriter whose residue rules would inevitably drift. A
//! region has to cover a content object's complete displayed bounds: silently
//! deleting the rest of a photograph, path, or text run outside the selected
//! box is data loss, while clipping it merely hides the bytes being redacted.

use std::collections::{HashMap, HashSet};

use super::canvas::{
    PdfCanvas, PdfCanvasBounds, PdfCanvasColor, PdfCanvasElement, PdfCanvasElementKind,
    PdfCanvasElementOrigin,
};
use super::content::parse_content_strict;
use super::document::PdfDocument;
use super::edit::{ensure_incremental_source, page_content_refusal};
use super::object::{Object, ObjectId};
use super::page::{page_content_checked, pages, Page};
use super::text::form_use_counts;
use crate::core::error::{CoreError, Result};

const MAX_REDACTION_REGIONS: usize = 4_096;
const GEOMETRY_EPSILON: f64 = 0.01;

/// One redaction rectangle in display coordinates: origin at the visible
/// page's top-left, x right and y down. Page indices are zero-based.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PdfRedactionRegion {
    pub page_index: u32,
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

impl PdfRedactionRegion {
    fn bounds(self) -> PdfCanvasBounds {
        PdfCanvasBounds {
            left: self.left,
            top: self.top,
            width: self.width,
            height: self.height,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PdfRedactionOptions {
    /// The permanent replacement painted after the selected objects are gone.
    pub replacement_color: PdfCanvasColor,
    /// A signed revision remains cryptographically intact, but a viewer will
    /// report the appended redaction as a post-signing change. That policy
    /// decision must be explicit.
    pub allow_signed_document_change: bool,
}

impl Default for PdfRedactionOptions {
    fn default() -> Self {
        Self {
            replacement_color: PdfCanvasColor {
                red: 0.0,
                green: 0.0,
                blue: 0.0,
            },
            allow_signed_document_change: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PdfRedactionReport {
    pub pages_redacted: u32,
    pub regions_applied: u32,
    pub content_objects_removed: u32,
    pub annotations_removed: u32,
    pub signatures_affected: u32,
    /// Incremental saving deliberately retains earlier revisions. This is
    /// always true for a changed file and tells the bridge to offer an
    /// optimiser/full-rewrite step when forensic removal is required.
    pub source_revision_retained: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PdfRedactionResult {
    pub bytes: Vec<u8>,
    pub report: PdfRedactionReport,
}

pub fn redact_pdf(
    bytes: &[u8],
    regions: &[PdfRedactionRegion],
    options: PdfRedactionOptions,
) -> Result<PdfRedactionResult> {
    redact_pdf_with_password(bytes, "", regions, options)
}

pub fn redact_pdf_with_password(
    bytes: &[u8],
    password: &str,
    regions: &[PdfRedactionRegion],
    options: PdfRedactionOptions,
) -> Result<PdfRedactionResult> {
    validate_options(regions, options)?;
    let document = PdfDocument::parse_with_password(bytes, password)?;
    ensure_incremental_source(&document)?;
    let signature_count = signature_count(&document);
    if signature_count != 0 && !options.allow_signed_document_change {
        return Err(CoreError::Encode(format!(
            "redacting this PDF would append a change after {signature_count} cryptographic signature(s); confirm the signed-document change explicitly or leave the signed revision untouched"
        )));
    }
    if regions.is_empty() {
        return Ok(PdfRedactionResult {
            bytes: bytes.to_vec(),
            report: PdfRedactionReport {
                pages_redacted: 0,
                regions_applied: 0,
                content_objects_removed: 0,
                annotations_removed: 0,
                signatures_affected: 0,
                source_revision_retained: false,
            },
        });
    }

    let parsed_pages = pages(&document);
    let by_index: HashMap<u32, &Page> = parsed_pages
        .iter()
        .map(|page| (page.index as u32, page))
        .collect();
    let mut grouped: HashMap<u32, Vec<PdfCanvasBounds>> = HashMap::new();
    for region in regions {
        let page = by_index.get(&region.page_index).ok_or_else(|| {
            CoreError::Decode(format!("PDF has no page {}", region.page_index + 1))
        })?;
        let bounds = region.bounds();
        validate_region(page, bounds)?;
        grouped.entry(region.page_index).or_default().push(bounds);
    }

    // Strictly parse and inspect every requested page before touching the
    // ephemeral canvas. A clipping path changes the visible bounds of later
    // operations, and Titan does not yet retain that geometry in the object
    // index; guessing from the unclipped box could erase unrelated content.
    for (page_index, page_regions) in &grouped {
        let page = by_index[page_index];
        if let Some(reason) = page_content_refusal(page) {
            return Err(CoreError::Encode(reason));
        }
        let content = page_content_checked(&document, page)?;
        let operations = parse_content_strict(&content)?;
        // A clip set by a path that only clips (`re W n`, which word
        // processors put round every page) is not an object, and nothing
        // here removes it. An object is removed only when the region holds
        // all of it, unclipped, so whatever of it was visible was inside the
        // region too; and the cover is drawn after the page's program is
        // closed off in `q … Q`, beyond the reach of any clip. A path that is
        // painted *and* clips is different: it is an object, and removing it
        // would lift its clip from everything drawn after it.
        if paints_a_clipping_path(&operations) {
            return Err(CoreError::Encode(format!(
                "page {} paints a path that is also a clipping path; removing it would reveal what the clip hides, so redaction is refused on this page",
                page.index + 1
            )));
        }
        debug_assert!(!page_regions.is_empty());
    }

    let canvas = PdfCanvas::from_bytes_with_password(bytes, password)?;
    let form_counts = form_use_counts(&document);
    let mut planned = Vec::new();
    let mut annotations_removed = 0u32;
    let mut content_removed = 0u32;

    for (page_index, page_regions) in &grouped {
        let canvas_page = canvas.page(*page_index)?;
        let parsed_page = by_index[page_index];
        let fully_covered_forms: Vec<&PdfCanvasElement> = canvas_page
            .elements
            .iter()
            .filter(|element| {
                element.kind == PdfCanvasElementKind::Form
                    && page_regions
                        .iter()
                        .any(|region| contains(*region, element.bounds))
            })
            .collect();
        let covered_form_ids: HashSet<ObjectId> = fully_covered_forms
            .iter()
            .filter_map(|element| form_object_id(&document, parsed_page, element))
            .collect();

        // A partially covered form is a nested drawing program. Removing the
        // invoking `Do` would erase material outside the redaction, while
        // retaining it would leave unknown images and paths under the cover.
        for element in canvas_page
            .elements
            .iter()
            .filter(|element| element.kind == PdfCanvasElementKind::Form)
        {
            if intersects_any(element.bounds, page_regions)
                && !page_regions
                    .iter()
                    .any(|region| contains(*region, element.bounds))
            {
                let shared = form_object_id(&document, parsed_page, element)
                    .and_then(|id| form_counts.get(&id).copied())
                    .is_some_and(|count| count > 1);
                let subject = if shared {
                    "a shared Form XObject"
                } else {
                    "a Form XObject"
                };
                return Err(CoreError::Encode(format!(
                    "page {} redaction intersects only part of {subject}; expand the region to cover the complete form, because clipping it would leave the hidden form content extractable and deleting it would erase content outside the selection",
                    page_index + 1
                )));
            }
        }

        for element in &canvas_page.elements {
            if !intersects_any(element.bounds, page_regions) {
                continue;
            }
            if element.kind == PdfCanvasElementKind::Form
                && fully_covered_forms.iter().any(|form| form.id == element.id)
            {
                planned.push(element.id);
                content_removed = content_removed.saturating_add(1);
                continue;
            }
            // Text inside a form disappears with the invocation. Addressable
            // single-use form text names that form directly; shared form text
            // is locked, so containment by a covered form is the only safe
            // reason to skip it.
            if element.kind == PdfCanvasElementKind::Text
                && (element
                    .source_stream
                    .is_some_and(|id| covered_form_ids.contains(&id))
                    || (element.locked
                        && fully_covered_forms
                            .iter()
                            .any(|form| contains(form.bounds, element.bounds))))
            {
                continue;
            }
            if element.origin != PdfCanvasElementOrigin::Annotation
                && !page_regions
                    .iter()
                    .any(|region| contains(*region, element.bounds))
            {
                return Err(CoreError::Encode(format!(
                    "page {} redaction touches only part of a {} object; expand the region to cover that complete object, because Titan will neither leave hidden bytes under a cover nor erase the object's unselected content",
                    page_index + 1,
                    kind_name(element.kind)
                )));
            }
            planned.push(element.id);
            if element.origin == PdfCanvasElementOrigin::Annotation {
                annotations_removed = annotations_removed.saturating_add(1);
            } else {
                content_removed = content_removed.saturating_add(1);
            }
        }
    }

    planned.sort_unstable();
    planned.dedup();

    // Mutate only a private clone after the complete document has passed the
    // geometry/content preflight. `delete_element` supplies the second line of
    // defence for locked widgets, shared-form text, and unsupported objects.
    let mut changed = canvas.clone();
    for id in planned {
        // A parent annotation deletion also removes its replies. A later id can
        // therefore already be absent, which is success rather than a partial
        // failure; only skip ids no longer present for that reason.
        if changed.element(id).is_ok() {
            changed.delete_element(id)?;
        }
    }
    for (page_index, page_regions) in &grouped {
        for region in page_regions {
            changed.add_solid_color_element(*page_index, *region, options.replacement_color)?;
        }
    }
    let output = changed.encode_with_password(bytes, password)?;
    if !output.starts_with(bytes) {
        return Err(CoreError::Encode(
            "internal error: PDF redaction did not produce an append-only update".to_string(),
        ));
    }

    Ok(PdfRedactionResult {
        bytes: output,
        report: PdfRedactionReport {
            pages_redacted: grouped.len().try_into().unwrap_or(u32::MAX),
            regions_applied: regions.len().try_into().unwrap_or(u32::MAX),
            content_objects_removed: content_removed,
            annotations_removed,
            signatures_affected: signature_count,
            source_revision_retained: true,
        },
    })
}

/// Whether any clipping path on the page is also painted (`W f`, `W S`…),
/// rather than ended with `n` as a clip alone.
fn paints_a_clipping_path(operations: &[super::content::Operation]) -> bool {
    let mut clipping = false;
    for operation in operations {
        match operation.operator.as_str() {
            "W" | "W*" => clipping = true,
            "n" => clipping = false,
            "S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" if clipping => return true,
            _ => {}
        }
    }
    false
}

fn validate_options(regions: &[PdfRedactionRegion], options: PdfRedactionOptions) -> Result<()> {
    if regions.len() > MAX_REDACTION_REGIONS {
        return Err(CoreError::Decode(format!(
            "one redaction operation can contain at most {MAX_REDACTION_REGIONS} regions"
        )));
    }
    if [
        options.replacement_color.red,
        options.replacement_color.green,
        options.replacement_color.blue,
    ]
    .iter()
    .any(|value| !value.is_finite() || !(0.0..=1.0).contains(value))
    {
        return Err(CoreError::Decode(
            "a PDF redaction colour must contain finite components from 0 through 1".to_string(),
        ));
    }
    for region in regions {
        if [region.left, region.top, region.width, region.height]
            .iter()
            .any(|value| !value.is_finite())
            || region.width <= 0.0
            || region.height <= 0.0
        {
            return Err(CoreError::Decode(
                "a PDF redaction region must be finite and have positive width and height"
                    .to_string(),
            ));
        }
    }
    Ok(())
}

fn validate_region(page: &Page, bounds: PdfCanvasBounds) -> Result<()> {
    let (width, height) = page.display_size();
    if bounds.left < -GEOMETRY_EPSILON
        || bounds.top < -GEOMETRY_EPSILON
        || bounds.left + bounds.width > width + GEOMETRY_EPSILON
        || bounds.top + bounds.height > height + GEOMETRY_EPSILON
    {
        return Err(CoreError::Decode(format!(
            "a redaction region must stay inside the visible bounds of page {}",
            page.index + 1
        )));
    }
    Ok(())
}

fn intersects_any(bounds: PdfCanvasBounds, regions: &[PdfCanvasBounds]) -> bool {
    regions.iter().any(|region| bounds.intersects(*region))
}

fn contains(outer: PdfCanvasBounds, inner: PdfCanvasBounds) -> bool {
    inner.left + GEOMETRY_EPSILON >= outer.left
        && inner.top + GEOMETRY_EPSILON >= outer.top
        && inner.right() <= outer.right() + GEOMETRY_EPSILON
        && inner.bottom() <= outer.bottom() + GEOMETRY_EPSILON
}

fn form_object_id(
    document: &PdfDocument,
    page: &Page,
    element: &PdfCanvasElement,
) -> Option<ObjectId> {
    let name = element.resource_name.as_deref()?;
    let xobjects = document
        .resolve_in(&page.resources, "XObject")
        .and_then(Object::as_dict)?;
    xobjects.get(name)?.as_reference()
}

fn kind_name(kind: PdfCanvasElementKind) -> &'static str {
    match kind {
        PdfCanvasElementKind::Text | PdfCanvasElementKind::OcrText => "text",
        PdfCanvasElementKind::Image => "image",
        PdfCanvasElementKind::VectorPath => "vector path",
        PdfCanvasElementKind::Form => "form",
        PdfCanvasElementKind::Shading => "shading",
        PdfCanvasElementKind::Annotation => "annotation",
        PdfCanvasElementKind::Unknown => "unmodelled",
    }
}

fn signature_count(document: &PdfDocument) -> u32 {
    document
        .objects()
        .filter(|(_, object)| {
            object.as_dict().is_some_and(|dict| {
                dict.get("Type").and_then(Object::as_name) == Some("Sig")
                    || (dict.contains("ByteRange") && dict.contains("Contents"))
            })
        })
        .count()
        .try_into()
        .unwrap_or(u32::MAX)
}
