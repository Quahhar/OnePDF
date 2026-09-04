//! Flatten interactive PDF page objects into ordinary page drawing programs.
//!
//! This is deliberately an explicit operation rather than part of an ordinary
//! save. A normal save keeps annotations and forms as annotations and forms;
//! flattening trades that editability for page content a reader cannot toggle,
//! fill, reply to, or remove independently.
//!
//! The source revision is still retained byte-for-byte. Appearance streams are
//! invoked from a new page-content suffix, `/Annots` and `/AcroForm` are
//! detached in replacement dictionaries, and the result is appended as one
//! incremental update. An appearance Titan cannot place faithfully refuses the
//! whole operation before any bytes are returned.

use super::document::PdfDocument;
use super::forms::{PdfFormFieldKind, PdfForms};
use super::object::{Dictionary, Object, ObjectId, Stream};
use super::page::{page_content_checked, pages, Page, Rect};
use crate::core::error::{CoreError, Result};

const MAX_ANNOTATIONS: usize = 1_000_000;

/// What an explicit flatten operation changed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PdfFlattenReport {
    pub page_count: u32,
    pub pages_changed: u32,
    pub form_fields_removed: u32,
    pub form_widgets_flattened: u32,
    pub annotation_appearances_flattened: u32,
    /// Every `/Annots` entry detached from a page, including invisible links
    /// and popups that have no page picture to preserve.
    pub annotations_removed: u32,
}

/// Flattened bytes and the counts a UI can show before replacing a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfFlattenResult {
    pub bytes: Vec<u8>,
    pub report: PdfFlattenReport,
}

/// Flatten forms and annotations using an empty PDF user password.
pub fn flatten_pdf(bytes: &[u8]) -> Result<PdfFlattenResult> {
    flatten_pdf_with_password(bytes, "")
}

/// Flatten forms and annotations to plain page content.
///
/// The operation is pure from the caller's perspective: every page and every
/// appearance is validated first, and an error returns no candidate bytes.
/// Successful output begins with `bytes` verbatim and adds one incremental
/// revision.
pub fn flatten_pdf_with_password(bytes: &[u8], password: &str) -> Result<PdfFlattenResult> {
    let document = PdfDocument::parse_with_password(bytes, password)?;
    super::edit::ensure_incremental_source(&document)?;

    let parsed_pages = pages(&document);
    let page_count = u32::try_from(parsed_pages.len()).unwrap_or(u32::MAX);
    let mut report = PdfFlattenReport {
        page_count,
        ..PdfFlattenReport::default()
    };
    let acroform_widgets = inspect_acroform(&document, &mut report)?;
    let has_acroform = acroform_widgets.is_some();

    let mut plans = Vec::with_capacity(parsed_pages.len());
    let mut annotation_count = 0usize;
    for page in &parsed_pages {
        if let Some(plan) = plan_page(&document, page, &mut annotation_count, &mut report)? {
            plans.push(plan);
        }
    }

    if plans.is_empty() && !has_acroform {
        return Ok(PdfFlattenResult {
            bytes: bytes.to_vec(),
            report,
        });
    }

    if let Some(expected) = acroform_widgets {
        if usize::try_from(report.form_widgets_flattened).unwrap_or(usize::MAX) != expected {
            return Err(CoreError::Encode(format!(
                "the PDF's AcroForm field tree describes {expected} page widget(s), but its pages contain {}; flattening is refused because an orphaned or missing widget could leave a field value out of the page",
                report.form_widgets_flattened
            )));
        }
    }

    if has_acroform && report.form_fields_removed > 0 && report.form_widgets_flattened == 0 {
        return Err(CoreError::Encode(
            "the PDF has AcroForm fields but no page widgets for their visible values; flattening is refused because removing the field tree could discard form data that has no page appearance"
                .to_string(),
        ));
    }

    report.pages_changed = u32::try_from(plans.len()).unwrap_or(u32::MAX);
    let mut next = document.max_object_number().checked_add(1).ok_or_else(|| {
        CoreError::Encode("the PDF has no object numbers left for flattened content".to_string())
    })?;
    let mut objects = Vec::new();

    for plan in plans {
        let mut page_dictionary = plan.page.dict.clone();
        page_dictionary.remove("Annots");

        if !plan.appearances.is_empty() {
            let mut resources = plan.page.resources.clone();
            let mut xobjects = resources
                .get("XObject")
                .map(|value| document.resolve(value))
                .and_then(Object::as_dict)
                .cloned()
                .unwrap_or_default();
            let mut suffix = b"Q\n".repeat(plan.open_graphics_states.saturating_add(1));

            for (index, appearance) in plan.appearances.into_iter().enumerate() {
                let appearance_id = match appearance.object_id {
                    Some(id) => id,
                    None => {
                        let id = take_object_id(&mut next)?;
                        objects.push((id, appearance.object));
                        id
                    }
                };
                let resource = unique_xobject_name(&xobjects, index);
                xobjects.set(resource.clone(), Object::Reference(appearance_id));
                let matrix = appearance.placement;
                suffix.extend_from_slice(b"q\n");
                suffix.extend_from_slice(
                    format!(
                        "{} {} {} {} {} {} cm\n/{} Do\nQ\n",
                        pdf_number(matrix[0]),
                        pdf_number(matrix[1]),
                        pdf_number(matrix[2]),
                        pdf_number(matrix[3]),
                        pdf_number(matrix[4]),
                        pdf_number(matrix[5]),
                        resource
                    )
                    .as_bytes(),
                );
            }

            resources.set("XObject", Object::Dictionary(xobjects));
            page_dictionary.set("Resources", Object::Dictionary(resources));

            // Save the default page state around the complete foreign program.
            // The suffix closes any states that program deliberately left open
            // and finally restores this one, so transformations, clipping and
            // paint choices cannot leak into the annotation appearances.
            let prefix_id = take_object_id(&mut next)?;
            objects.push((prefix_id, content_stream(b"q\n".to_vec())));
            let suffix_id = take_object_id(&mut next)?;
            objects.push((suffix_id, content_stream(suffix)));
            wrap_page_content(&document, &mut page_dictionary, prefix_id, suffix_id);
            super::edit::update_page_for_new_content(&mut page_dictionary);
        } else {
            // Detaching an invisible link, popup, or hidden annotation changes
            // only the page dictionary, not its drawing program. Its content-
            // dependent working data and cached thumbnail remain valid.
        }

        objects.push((
            plan.page.id.expect("validated page object"),
            Object::Dictionary(page_dictionary),
        ));
    }

    if has_acroform {
        let catalog_id = document
            .trailer
            .get("Root")
            .and_then(Object::as_reference)
            .ok_or_else(|| {
                CoreError::Encode(
                    "the PDF catalogue has no object of its own, so its AcroForm cannot be removed"
                        .to_string(),
                )
            })?;
        let mut catalog = document
            .catalog()
            .cloned()
            .ok_or_else(|| CoreError::Encode("the PDF has no catalogue".to_string()))?;
        catalog.remove("AcroForm");
        objects.push((catalog_id, Object::Dictionary(catalog)));
    }

    objects.sort_by_key(|(id, _)| *id);
    let flattened = super::edit::append_objects(&document, bytes, objects)?;
    Ok(PdfFlattenResult {
        bytes: flattened,
        report,
    })
}

#[derive(Debug)]
struct PagePlan {
    page: Page,
    appearances: Vec<AppearancePlan>,
    /// Saved graphics states the foreign program intentionally leaves open.
    /// The suffix closes these plus the default state Titan saves in a prefix
    /// before invoking appearances.
    open_graphics_states: usize,
}

#[derive(Debug)]
struct AppearancePlan {
    object_id: Option<ObjectId>,
    object: Object,
    placement: [f64; 6],
}

fn inspect_acroform(
    document: &PdfDocument,
    report: &mut PdfFlattenReport,
) -> Result<Option<usize>> {
    let Some(acroform_object) = document
        .catalog()
        .and_then(|catalog| catalog.get("AcroForm"))
    else {
        return Ok(None);
    };
    let acroform = document
        .resolve(acroform_object)
        .as_dict()
        .ok_or_else(|| CoreError::Encode("the PDF /AcroForm is not a dictionary".to_string()))?;
    if acroform.contains("XFA") {
        return Err(CoreError::Encode(
            "this PDF uses XFA forms, whose viewer-generated presentation cannot be flattened without losing form content"
                .to_string(),
        ));
    }
    if acroform
        .get("NeedAppearances")
        .map(|value| document.resolve(value))
        .is_some_and(|value| matches!(value, Object::Boolean(true)))
    {
        return Err(CoreError::Encode(
            "this PDF asks the reader to generate its form appearances; open and save it in a form-aware PDF tool before flattening so the visible field values are stored in the file"
                .to_string(),
        ));
    }

    let roots = document
        .resolve_in(acroform, "Fields")
        .and_then(Object::as_array)
        .ok_or_else(|| {
            CoreError::Encode("the PDF /AcroForm has no usable /Fields array".to_string())
        })?;
    if roots.is_empty() {
        report.form_fields_removed = 0;
        return Ok(Some(0));
    }

    let forms = PdfForms::read(document)?;
    if forms
        .fields()
        .iter()
        .any(|field| field.kind == PdfFormFieldKind::Signature)
    {
        return Err(CoreError::Encode(
            "flattening a cryptographic signature field would discard its validation semantics"
                .to_string(),
        ));
    }
    report.form_fields_removed = u32::try_from(forms.fields().len()).unwrap_or(u32::MAX);
    Ok(Some(
        forms.fields().iter().map(|field| field.widgets.len()).sum(),
    ))
}

fn plan_page(
    document: &PdfDocument,
    page: &Page,
    annotation_count: &mut usize,
    report: &mut PdfFlattenReport,
) -> Result<Option<PagePlan>> {
    let Some(annots_object) = page.dict.get("Annots") else {
        return Ok(None);
    };
    let entries = document.resolve(annots_object).as_array().ok_or_else(|| {
        CoreError::Encode(format!(
            "page {} has an /Annots entry that is not an annotation array",
            page.index + 1
        ))
    })?;
    *annotation_count = annotation_count.saturating_add(entries.len());
    if *annotation_count > MAX_ANNOTATIONS {
        return Err(CoreError::Encode(format!(
            "this PDF has more than {MAX_ANNOTATIONS} annotations, too many to flatten in one operation"
        )));
    }

    page.id.ok_or_else(|| {
        CoreError::Encode(format!(
            "page {} has no object of its own, so its annotations cannot be removed",
            page.index + 1
        ))
    })?;
    let mut appearances = Vec::new();
    let mut saw_widget = false;
    let mut open_graphics_states = 0usize;

    for entry in entries {
        let dictionary = document.resolve(entry).as_dict().ok_or_else(|| {
            CoreError::Encode(format!(
                "page {} has an annotation entry that is not a dictionary",
                page.index + 1
            ))
        })?;
        let subtype = dictionary
            .get("Subtype")
            .map(|value| document.resolve(value))
            .and_then(Object::as_name);
        if subtype == Some("Widget") {
            saw_widget = true;
            if widget_is_signature(document, dictionary) {
                return Err(CoreError::Encode(
                    "flattening a cryptographic signature field would discard its validation semantics"
                        .to_string(),
                ));
            }
            report.form_widgets_flattened = report.form_widgets_flattened.saturating_add(1);
        }

        // These entries have no persistent page picture. Hidden annotations
        // likewise contribute no visible pixels to preserve.
        if subtype == Some("Popup") || annotation_is_hidden(document, dictionary) {
            continue;
        }
        if dictionary.contains("OC") {
            return Err(CoreError::Encode(format!(
                "an annotation on page {} belongs to an optional-content layer; flattening it is refused until that layer's current visibility can be preserved",
                page.index + 1
            )));
        }
        if dictionary.contains("StructParent")
            && document
                .catalog()
                .is_some_and(|catalog| catalog.contains("StructTreeRoot"))
        {
            return Err(CoreError::Encode(format!(
                "an annotation on page {} participates in the tagged-PDF structure tree; flattening it is refused until its structure reference can be converted to page content too",
                page.index + 1
            )));
        }

        let normal = normal_appearance(document, dictionary)?;
        let Some((object_id, object)) = normal else {
            if subtype == Some("Link") {
                continue;
            }
            return Err(CoreError::Encode(format!(
                "a {} annotation on page {} has no normal appearance, so flattening it would make its visible mark disappear",
                subtype.unwrap_or("foreign"),
                page.index + 1
            )));
        };
        let stream = document.resolve(&object).as_stream().ok_or_else(|| {
            CoreError::Encode(format!(
                "a {} annotation on page {} has a normal appearance that is not a drawable stream",
                subtype.unwrap_or("foreign"),
                page.index + 1
            ))
        })?;
        if stream.dict.contains("OC") {
            return Err(CoreError::Encode(format!(
                "an annotation appearance on page {} belongs to an optional-content layer; flattening it is refused until that layer's current visibility can be preserved",
                page.index + 1
            )));
        }
        let rectangle = dictionary
            .get("Rect")
            .and_then(|value| rect_from_object(document, value))
            .ok_or_else(|| {
                CoreError::Encode(format!(
                    "a {} annotation on page {} has no usable rectangle to flatten",
                    subtype.unwrap_or("foreign"),
                    page.index + 1
                ))
            })?;
        let placement = appearance_placement(document, stream, rectangle, page.index)?;
        appearances.push(AppearancePlan {
            object_id,
            object,
            placement,
        });
        if subtype != Some("Widget") {
            report.annotation_appearances_flattened =
                report.annotation_appearances_flattened.saturating_add(1);
        }
    }

    report.annotations_removed = report
        .annotations_removed
        .saturating_add(u32::try_from(entries.len()).unwrap_or(u32::MAX));

    if saw_widget
        && document
            .catalog()
            .is_none_or(|catalog| !catalog.contains("AcroForm"))
    {
        return Err(CoreError::Encode(format!(
            "page {} has a form widget but the PDF catalogue has no AcroForm field tree; flattening it is refused because Titan cannot prove what value that orphan widget represents",
            page.index + 1
        )));
    }

    if !appearances.is_empty() {
        if let Some(reason) = super::edit::page_content_refusal(page) {
            return Err(CoreError::Encode(reason));
        }
        open_graphics_states = validate_content_state(document, page)?;
    }

    Ok(Some(PagePlan {
        page: page.clone(),
        appearances,
        open_graphics_states,
    }))
}

fn widget_is_signature(document: &PdfDocument, dictionary: &Dictionary) -> bool {
    let mut current = dictionary;
    for _ in 0..32 {
        if current
            .get("FT")
            .map(|value| document.resolve(value))
            .and_then(Object::as_name)
            == Some("Sig")
        {
            return true;
        }
        let Some(parent) = current
            .get("Parent")
            .map(|value| document.resolve(value))
            .and_then(Object::as_dict)
        else {
            return false;
        };
        current = parent;
    }
    true
}

fn annotation_is_hidden(document: &PdfDocument, dictionary: &Dictionary) -> bool {
    let flags = dictionary
        .get("F")
        .map(|value| document.resolve(value))
        .and_then(Object::as_i64)
        .unwrap_or(0);
    // Invisible, Hidden, or NoView.
    flags & (1 | 2 | 32) != 0
}

fn normal_appearance(
    document: &PdfDocument,
    dictionary: &Dictionary,
) -> Result<Option<(Option<ObjectId>, Object)>> {
    let Some(normal) = dictionary
        .get("AP")
        .map(|value| document.resolve(value))
        .and_then(Object::as_dict)
        .and_then(|appearances| appearances.get("N"))
    else {
        return Ok(None);
    };
    if document.resolve(normal).as_stream().is_some() {
        return Ok(Some((normal.as_reference(), normal.clone())));
    }
    let states = document.resolve(normal).as_dict().ok_or_else(|| {
        CoreError::Encode(
            "an annotation's /AP /N is neither a stream nor an appearance-state dictionary"
                .to_string(),
        )
    })?;
    let selected = dictionary
        .get("AS")
        .map(|value| document.resolve(value))
        .and_then(Object::as_name);
    let appearance = selected
        .and_then(|name| states.get(name))
        .or_else(|| states.get("Off"))
        .or_else(|| {
            let mut entries = states.iter();
            let first = entries.next().map(|(_, value)| value);
            (entries.next().is_none()).then_some(first).flatten()
        })
        .ok_or_else(|| {
            CoreError::Encode(match selected {
                Some(name) => {
                    format!("an annotation has no normal appearance for its selected state /{name}")
                }
                None => {
                    "an annotation has several normal appearance states but does not select one"
                        .to_string()
                }
            })
        })?;
    Ok(Some((appearance.as_reference(), appearance.clone())))
}

fn validate_content_state(document: &PdfDocument, page: &Page) -> Result<usize> {
    let content = page_content_checked(document, page)?;
    let operations = super::content::parse_content_strict(&content)?;
    let mut text = 0i64;
    let mut marked = 0i64;
    let mut compatibility = 0i64;
    let mut graphics = 0i64;
    for operation in operations {
        let depth = match operation.operator.as_str() {
            "q" => {
                graphics += 1;
                continue;
            }
            "BT" => &mut text,
            "BMC" | "BDC" => &mut marked,
            "BX" => &mut compatibility,
            "Q" => {
                graphics -= 1;
                if graphics < 0 {
                    return unbalanced_content(page);
                }
                continue;
            }
            "ET" => {
                text -= 1;
                if text < 0 {
                    return unbalanced_content(page);
                }
                continue;
            }
            "EMC" => {
                marked -= 1;
                if marked < 0 {
                    return unbalanced_content(page);
                }
                continue;
            }
            "EX" => {
                compatibility -= 1;
                if compatibility < 0 {
                    return unbalanced_content(page);
                }
                continue;
            }
            _ => continue,
        };
        *depth += 1;
    }
    if text != 0 || marked != 0 || compatibility != 0 {
        return unbalanced_content(page);
    }
    usize::try_from(graphics).map_err(|_| {
        CoreError::Encode(format!(
            "page {} leaves too many graphics states open to flatten safely",
            page.index + 1
        ))
    })
}

fn unbalanced_content<T>(page: &Page) -> Result<T> {
    Err(CoreError::Encode(format!(
        "page {} has an unbalanced text, marked-content, or compatibility section, so annotation appearances cannot be appended without changing how that drawing program is interpreted",
        page.index + 1
    )))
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
    let rect = Rect {
        x0: numbers[0].min(numbers[2]),
        y0: numbers[1].min(numbers[3]),
        x1: numbers[0].max(numbers[2]),
        y1: numbers[1].max(numbers[3]),
    };
    (rect.width() > 0.0
        && rect.height() > 0.0
        && [rect.x0, rect.y0, rect.x1, rect.y1]
            .into_iter()
            .all(f64::is_finite))
    .then_some(rect)
}

fn appearance_placement(
    document: &PdfDocument,
    stream: &Stream,
    rectangle: Rect,
    page_index: usize,
) -> Result<[f64; 6]> {
    let bbox = stream
        .dict
        .get("BBox")
        .and_then(|value| rect_from_object(document, value))
        .ok_or_else(|| {
            CoreError::Encode(format!(
                "an annotation appearance on page {} has no usable /BBox",
                page_index + 1
            ))
        })?;
    let matrix = stream
        .dict
        .get("Matrix")
        .and_then(|value| matrix_from_object(document, value))
        .unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    let corners = [
        apply_matrix(matrix, bbox.x0, bbox.y0),
        apply_matrix(matrix, bbox.x1, bbox.y0),
        apply_matrix(matrix, bbox.x1, bbox.y1),
        apply_matrix(matrix, bbox.x0, bbox.y1),
    ];
    let min_x = corners
        .iter()
        .map(|point| point.0)
        .fold(f64::INFINITY, f64::min);
    let max_x = corners
        .iter()
        .map(|point| point.0)
        .fold(f64::NEG_INFINITY, f64::max);
    let min_y = corners
        .iter()
        .map(|point| point.1)
        .fold(f64::INFINITY, f64::min);
    let max_y = corners
        .iter()
        .map(|point| point.1)
        .fold(f64::NEG_INFINITY, f64::max);
    let width = max_x - min_x;
    let height = max_y - min_y;
    if width <= 0.0 || height <= 0.0 || !width.is_finite() || !height.is_finite() {
        return Err(CoreError::Encode(format!(
            "an annotation appearance on page {} has a degenerate transformed /BBox",
            page_index + 1
        )));
    }
    let scale_x = rectangle.width() / width;
    let scale_y = rectangle.height() / height;
    let placement = [
        scale_x,
        0.0,
        0.0,
        scale_y,
        rectangle.x0 - min_x * scale_x,
        rectangle.y0 - min_y * scale_y,
    ];
    placement
        .into_iter()
        .all(f64::is_finite)
        .then_some(placement)
        .ok_or_else(|| {
            CoreError::Encode(format!(
                "an annotation appearance on page {} cannot be placed with finite coordinates",
                page_index + 1
            ))
        })
}

fn matrix_from_object(document: &PdfDocument, object: &Object) -> Option<[f64; 6]> {
    let values = document.resolve(object).as_array()?;
    if values.len() < 6 {
        return None;
    }
    let values: Vec<f64> = values
        .iter()
        .take(6)
        .map(|value| document.resolve(value).as_f64())
        .collect::<Option<_>>()?;
    values.iter().copied().all(f64::is_finite).then_some([
        values[0], values[1], values[2], values[3], values[4], values[5],
    ])
}

fn apply_matrix(matrix: [f64; 6], x: f64, y: f64) -> (f64, f64) {
    (
        matrix[0] * x + matrix[2] * y + matrix[4],
        matrix[1] * x + matrix[3] * y + matrix[5],
    )
}

fn wrap_page_content(
    document: &PdfDocument,
    page: &mut Dictionary,
    prefix_id: ObjectId,
    suffix_id: ObjectId,
) {
    let mut contents = vec![Object::Reference(prefix_id)];
    if let Some(value) = page.get("Contents") {
        match document.resolve(value) {
            Object::Array(values) => contents.extend(values.iter().cloned()),
            _ => contents.push(value.clone()),
        }
    }
    contents.push(Object::Reference(suffix_id));
    page.set("Contents", Object::Array(contents));
}

fn content_stream(raw: Vec<u8>) -> Object {
    let mut dictionary = Dictionary::new();
    dictionary.set("Length", Object::Integer(raw.len() as i64));
    Object::Stream(Stream {
        dict: dictionary,
        raw,
    })
}

fn take_object_id(next: &mut u32) -> Result<ObjectId> {
    let id = *next;
    *next = next.checked_add(1).ok_or_else(|| {
        CoreError::Encode("the PDF has no object numbers left for this edit".to_string())
    })?;
    Ok((id, 0))
}

fn unique_xobject_name(xobjects: &Dictionary, seed: usize) -> String {
    let mut suffix = seed.saturating_add(1);
    loop {
        let candidate = format!("TitanFlat{suffix}");
        if !xobjects.contains(&candidate) {
            return candidate;
        }
        suffix = suffix.saturating_add(1);
    }
}

fn pdf_number(value: f64) -> String {
    let mut value = format!("{value:.8}");
    while value.ends_with('0') {
        value.pop();
    }
    if value.ends_with('.') {
        value.pop();
    }
    if value == "-0" {
        "0".to_string()
    } else {
        value
    }
}
