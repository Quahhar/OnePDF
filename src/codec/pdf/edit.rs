//! Editing a PDF that Titan did not write.
//!
//! # The rule: append, never rewrite
//!
//! A PDF is edited by **incremental update**: the original bytes are left
//! exactly as they are and the changes are appended, followed by a new
//! cross-reference section that points at the new objects and back at the old
//! table through `/Prev`. Anything Titan does not understand is not merely
//! preserved, it is *untouched*: annotations, form fields, signatures on
//! earlier revisions, embedded files, colour profiles. This is also how Acrobat
//! saves, and it is why a PDF's edit history can be recovered.
//!
//! The alternative: parse the document, rebuild it from a model, write it
//! out: would silently drop everything the model does not represent, which for
//! a PDF is most of the file.
//!
//! # The rule: patch the operands, not the page
//!
//! Within a page, the same principle applies one level down. A changed word is
//! written back over the exact bytes of the `Tj` or `TJ` string that drew it.
//! Every path, image, clipping region and graphics-state change in the content
//! stream survives byte for byte, because none of them is ever re-emitted.
//!
//! # What PDF genuinely cannot do
//!
//! Two limits are the format's, not the implementation's, and both are reported
//! rather than worked around:
//!
//! * **No reflow.** A PDF stores glyphs at fixed positions; there are no
//!   paragraphs to re-wrap. Replacing a word with a longer one does not push
//!   the rest of the line along: it overlaps it. Editing therefore refuses a
//!   change that would alter the number of lines, because inserting a line has
//!   no meaning on a fixed page.
//! * **No glyphs outside the font.** Almost every font in a PDF is a subset
//!   containing only the glyphs the document already used. Typing a character
//!   the subset lacks cannot be drawn, and substituting a similar one, or a
//!   blank box, would be a silent corruption. The edit is refused and the
//!   character named.

use std::collections::{BTreeMap, HashMap};
use std::io::Write;

use flate2::write::ZlibEncoder;
use flate2::Compression;

use super::annot::{
    annotation_rect, plan_annotation, text_string, PlannedAnnotation, EMBEDDED_FONT,
};
use super::canvas::{
    quad_from_bounds, PdfCanvasBlendMode, PdfCanvasBounds, PdfCanvasElement, PdfCanvasElementKind,
    PdfCanvasElementOrigin, PdfCanvasImageMask, PdfCanvasLinkTarget, PdfCanvasPage,
    PdfCanvasPageMode, PdfCanvasPoint, PdfDocumentDecorationKind,
};
use super::content::parse_content_strict;
use super::document::PdfDocument;
use super::embed::{EmbeddedFont, ShapedGlyph};
use super::font::{page_fonts, Font};
use super::fontset::{FontSet, SaveFonts};
use super::image::{CanvasImage, CanvasImageColorSpace, CanvasImageProfile};
use super::navigation::{write_navigation, PdfNavigation};
use super::object::{
    dictionaries_equivalent, write_literal_string, write_object, Dictionary, Object, ObjectId,
    Stream, StringFormat,
};
use super::page::{page_content_checked, pages, Page, Rect};
use super::standard::StandardFace;
use super::text::{
    extract_page_text, extract_page_text_with_forms, form_use_counts, Matrix, PageText, TextItem,
};

type PendingPageEdit = (
    ObjectId,
    Dictionary,
    Option<Vec<u8>>,
    Vec<CanvasImageResource>,
    Vec<CanvasGraphicsState>,
    Dictionary,
);
use crate::core::error::{CoreError, Result};

/// Save positioned canvas edits as an incremental update.
///
/// Existing text operands are patched directly. Existing image/form drawing
/// operations can be independently transformed or removed. New text and
/// duplicates are appended to the page content and reuse its resources. The
/// original revision remains byte-for-byte at the start of the result.
#[allow(clippy::too_many_arguments)]
pub(crate) fn edit_canvas_with_password(
    original: &[u8],
    password: &str,
    baseline_pages: &[PdfCanvasPage],
    current_pages: &[PdfCanvasPage],
    baseline_navigation: &PdfNavigation,
    current_navigation: &PdfNavigation,
    fonts: &FontSet,
) -> Result<Vec<u8>> {
    let document = PdfDocument::parse_with_password(original, password)?;
    ensure_incremental_source(&document)?;
    let unicode = &SaveFonts::new(fonts);
    if canvas_page_structure_changed(baseline_pages, current_pages) {
        return edit_canvas_page_tree(
            &document,
            original,
            baseline_pages,
            current_pages,
            baseline_navigation,
            current_navigation,
            unicode,
        );
    }
    let parsed_pages = pages(&document);
    let parsed_by_id: HashMap<ObjectId, &Page> = parsed_pages
        .iter()
        .filter_map(|page| page.id.map(|id| (id, page)))
        .collect();
    let mut edits = Vec::new();

    for (baseline, current) in baseline_pages.iter().zip(current_pages) {
        // A page with no object of its own cannot be replaced, but only a page
        // that *changed* needs replacing. Demanding an id for every page made
        // one direct page-tree leaf, or one page added but not yet drawn on,
        // refuse every edit anywhere else in the document.
        if baseline.source_id.is_none() && baseline.file_local_eq(current) {
            continue;
        }
        let source_id = baseline.source_id.ok_or_else(|| {
            CoreError::Encode(
                "that page has no object of its own in the PDF, so its drawing program cannot be replaced"
                    .to_string(),
            )
        })?;
        let page = parsed_by_id.get(&source_id).copied().ok_or_else(|| {
            CoreError::Encode("a PDF canvas page no longer matches its source object".to_string())
        })?;
        if let Some(edit) = edit_canvas_page(&document, page, baseline, current, unicode)? {
            edits.push(edit);
        }
    }

    let navigation_changed = current_navigation.file_changed_from(baseline_navigation);
    if edits.is_empty() && !navigation_changed {
        return Ok(original.to_vec());
    }
    append_update(
        &document,
        original,
        edits,
        baseline_navigation,
        current_navigation,
        unicode,
    )
}

pub(crate) fn ensure_incremental_source(document: &PdfDocument) -> Result<()> {
    match document_edit_refusal(document) {
        Some(reason) => Err(CoreError::Encode(reason)),
        None => Ok(()),
    }
}

/// Why no edit to this document can be written back, if none can.
///
/// Shared by the writer and by the canvas, which calls it once when the file is
/// opened so every edit is refused as the user makes it rather than accepted
/// for a whole session and then rejected by the save.
pub(crate) fn document_edit_refusal(document: &PdfDocument) -> Option<String> {
    if document.recovered || document.last_xref_offset.is_none() {
        return Some(
            "this PDF is damaged and was opened through object recovery; repair it in a PDF tool before editing so the incremental update cannot point at a broken revision"
                .to_string(),
        );
    }
    // An incremental update appends new objects to the end of the file. In an
    // encrypted document every string and stream is ciphertext, so appending
    // plaintext ones produces a file that *saves without complaint* and then
    // reopens as gibberish, every reader, Titan included, decrypts what was
    // never encrypted. Reading such a file works; writing one has to wait for
    // the encryption half.
    None
}

fn canvas_page_structure_changed(baseline: &[PdfCanvasPage], current: &[PdfCanvasPage]) -> bool {
    baseline.len() != current.len()
        || baseline
            .iter()
            .zip(current)
            .any(|(before, after)| before.source_id != after.source_id)
}

fn validate_structural_page_edit(
    document: &PdfDocument,
    catalog: &Dictionary,
    baseline: &[PdfCanvasPage],
    current: &[PdfCanvasPage],
) -> Result<()> {
    // Page labels are rebuilt for the new order when the update is written
    // (page_labels.rs), rather than refused.
    let current_ids: std::collections::HashSet<ObjectId> =
        current.iter().filter_map(|page| page.source_id).collect();
    let deletes_page = baseline
        .iter()
        .filter_map(|page| page.source_id)
        .any(|id| !current_ids.contains(&id));
    if deletes_page {
        if let Some(reason) = page_delete_refusal(document) {
            return Err(CoreError::Encode(reason));
        }
        let current_ids: std::collections::HashSet<ObjectId> =
            current.iter().filter_map(|page| page.source_id).collect();
        if pages(document)
            .into_iter()
            .filter(|page| page.id.is_some_and(|id| current_ids.contains(&id)))
            .any(|page| page_may_target_other_pages(document, &page))
        {
            return Err(CoreError::Encode(
                "page deletion is refused because a surviving page has an action or script that may lead to the removed page"
                    .to_string(),
            ));
        }
    }

    let pages_root = catalog
        .get("Pages")
        .ok_or_else(|| CoreError::Encode("the PDF catalogue has no /Pages entry".to_string()))?;
    let mut visited = std::collections::HashSet::new();
    validate_page_tree_nodes(document, pages_root, true, &mut visited)
}

fn validate_page_tree_nodes(
    document: &PdfDocument,
    object: &Object,
    is_root: bool,
    visited: &mut std::collections::HashSet<ObjectId>,
) -> Result<()> {
    if let Some(id) = object.as_reference() {
        if !visited.insert(id) {
            return Err(CoreError::Encode(
                "the PDF page tree contains a cycle and cannot be reorganized safely".to_string(),
            ));
        }
    }
    let Some(dict) = document.resolve(object).as_dict() else {
        return Err(CoreError::Encode(
            "the PDF page tree contains a non-dictionary node".to_string(),
        ));
    };
    if dict.type_name() != Some("Pages") {
        if dict.type_name() != Some("Page") {
            return Err(CoreError::Encode(
                "the PDF page tree contains a child that is neither /Page nor /Pages".to_string(),
            ));
        }
        return Ok(());
    }
    if !is_root {
        const STANDARD: &[&str] = &[
            "Type",
            "Parent",
            "Kids",
            "Count",
            "Resources",
            "MediaBox",
            "CropBox",
            "Rotate",
        ];
        if let Some((key, _)) = dict.iter().find(|(key, _)| !STANDARD.contains(key)) {
            return Err(CoreError::Encode(format!(
                "an intermediate PDF page-tree node carries /{key}; flattening that node could detach unmodelled semantics"
            )));
        }
    }
    let kids = document
        .resolve_in(dict, "Kids")
        .and_then(Object::as_array)
        .ok_or_else(|| CoreError::Encode("a PDF /Pages node has no usable /Kids".to_string()))?;
    for kid in kids {
        if kid.as_reference().is_none() {
            return Err(CoreError::Encode(
                "the PDF page tree contains a direct child dictionary; reorganizing it could drop private page data"
                    .to_string(),
            ));
        }
        validate_page_tree_nodes(document, kid, false, visited)?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn edit_canvas_page_tree(
    document: &PdfDocument,
    original: &[u8],
    baseline_pages: &[PdfCanvasPage],
    current_pages: &[PdfCanvasPage],
    baseline_navigation: &PdfNavigation,
    current_navigation: &PdfNavigation,
    unicode: &SaveFonts<'_>,
) -> Result<Vec<u8>> {
    if current_pages.is_empty() {
        return Err(CoreError::Encode(
            "a PDF must contain at least one page".to_string(),
        ));
    }
    let parsed_pages = pages(document);
    let parsed_by_id: HashMap<ObjectId, &Page> = parsed_pages
        .iter()
        .filter_map(|page| page.id.map(|id| (id, page)))
        .collect();
    let baseline_by_id: HashMap<ObjectId, &PdfCanvasPage> = baseline_pages
        .iter()
        .filter_map(|page| page.source_id.map(|id| (id, page)))
        .collect();
    let root_id = document
        .trailer
        .get("Root")
        .and_then(Object::as_reference)
        .ok_or_else(|| {
            CoreError::Encode("the PDF catalogue is not an indirect object".to_string())
        })?;
    let mut catalog = document
        .catalog()
        .cloned()
        .ok_or_else(|| CoreError::Encode("the PDF has no catalogue to update".to_string()))?;
    validate_structural_page_edit(document, &catalog, baseline_pages, current_pages)?;
    let mut page_tree = catalog
        .get("Pages")
        .map(|value| document.resolve(value))
        .and_then(Object::as_dict)
        .cloned()
        .ok_or_else(|| CoreError::Encode("the PDF has no usable page-tree root".to_string()))?;
    let mut next = document.max_object_number().saturating_add(1);
    let page_tree_id = take_object_id(&mut next)?;
    let mut objects: Vec<(ObjectId, Object)> = Vec::new();
    let mut page_ids = Vec::with_capacity(current_pages.len());
    // The font subsets and the marks both need object numbers that depend on
    // the whole update, so the page dictionaries are finished in a second pass
    // rather than pushed as they are built. Writing them as they came would
    // leave a page naming a font resource nothing ever wrote: text that saves
    // without complaint and draws as nothing.
    let mut pending: Vec<PendingTreePage> = Vec::with_capacity(current_pages.len());
    let mut needs_transparency = false;

    for canvas_page in current_pages {
        // `inherited` is the page's effective resource dictionary. A page that
        // has none of its own still resolves fonts and XObjects through the
        // page tree, so anything installed here must start from these rather
        // than from an empty dictionary. A page Titan is creating outright
        // inherits nothing, and builds its own.
        let mut annotations = None;
        let mut fallback_fonts = Vec::new();
        let (page_id, mut page_dict, content, images, graphics_states, inherited): PendingPageEdit =
            if let Some(source_id) = canvas_page.source_id {
                let source = parsed_by_id.get(&source_id).copied().ok_or_else(|| {
                    CoreError::Encode("a reordered page has no source PDF object".to_string())
                })?;
                let baseline = baseline_by_id.get(&source_id).copied().ok_or_else(|| {
                    CoreError::Encode("a reordered page has no baseline canvas page".to_string())
                })?;
                let inherited = source.resources.clone();
                if baseline.file_local_eq(canvas_page) {
                    (
                        source_id,
                        source.dict.clone(),
                        None,
                        Vec::new(),
                        Vec::new(),
                        inherited,
                    )
                } else {
                    match edit_canvas_page(document, source, baseline, canvas_page, unicode)? {
                        Some(edit) => {
                            annotations = edit.annotations;
                            fallback_fonts = edit.fallback_fonts;
                            // Replacement streams for Form XObjects this page's
                            // edits rewrote. Dropped here, the page would keep
                            // drawing the text the user just changed.
                            objects.extend(edit.forms);
                            (
                                source_id,
                                edit.page_dict,
                                edit.content,
                                edit.images,
                                edit.graphics_states,
                                inherited,
                            )
                        }
                        None => (
                            source_id,
                            source.dict.clone(),
                            None,
                            Vec::new(),
                            Vec::new(),
                            inherited,
                        ),
                    }
                }
            } else {
                let page_id = take_object_id(&mut next)?;
                let created = new_canvas_page(document, canvas_page, unicode)?;
                fallback_fonts = created.fallback_fonts;
                annotations = created.annotations;
                (
                    page_id,
                    created.dict,
                    Some(created.content),
                    created.images,
                    created.graphics_states,
                    Dictionary::default(),
                )
            };

        if let Some(source_id) = canvas_page.source_id {
            let source = parsed_by_id[&source_id];
            materialize_inherited_page_values(document, &mut page_dict, source);
        }
        page_dict.set("Type", Object::Name("Page".to_string()));
        page_dict.set("Parent", Object::Reference(page_tree_id));
        if canvas_page.source_id.is_none() {
            page_dict.set(
                "MediaBox",
                rectangle_object(canvas_page.width, canvas_page.height),
            );
            page_dict.set(
                "CropBox",
                rectangle_object(canvas_page.width, canvas_page.height),
            );
        }
        install_image_resources(
            document,
            &mut page_dict,
            &inherited,
            &images,
            &mut next,
            &mut objects,
        )?;
        install_graphics_state_resources(document, &mut page_dict, &inherited, &graphics_states);
        needs_transparency |= images.iter().any(|asset| asset.image.alpha.is_some())
            || !graphics_states.is_empty()
            || annotations.iter().any(|annotations| {
                annotations
                    .added
                    .iter()
                    .any(|annotation| annotation.uses_transparency)
            });
        if let Some(content) = content {
            let content_id = take_object_id(&mut next)?;
            let mut stream_dict = Dictionary::new();
            stream_dict.set("Length", Object::Integer(content.len() as i64));
            objects.push((
                content_id,
                Object::Stream(Stream {
                    dict: stream_dict,
                    raw: content,
                }),
            ));
            page_dict.set("Contents", Object::Reference(content_id));
        }
        page_ids.push(page_id);
        pending.push(PendingTreePage {
            id: page_id,
            dict: page_dict,
            inherited,
            fallback_fonts,
            annotations,
        });
    }

    // Every page and mark has been planned, so each face's subset holds every
    // glyph the update draws with it.
    let (font_ids, font_objects) = unicode.write(&mut next)?;
    objects.extend(font_objects);
    objects.extend(write_font_declarations(document, unicode, &mut next)?);
    let link_page_ids: Vec<Option<ObjectId>> = page_ids.iter().copied().map(Some).collect();

    for page in pending {
        let mut page_dict = page.dict;
        for (key, resource) in &page.fallback_fonts {
            install_font_reference(
                document,
                &mut page_dict,
                &page.inherited,
                resource,
                fallback_font_id(&font_ids, key)?,
            );
        }
        if let Some(annotations) = page.annotations {
            write_annotations(
                &mut page_dict,
                annotations,
                &link_page_ids,
                current_navigation,
                &font_ids,
                &mut next,
                &mut objects,
            )?;
        }
        objects.push((page.id, Object::Dictionary(page_dict)));
    }

    page_tree.set("Type", Object::Name("Pages".to_string()));
    page_tree.set("Count", Object::Integer(page_ids.len() as i64));
    page_tree.set(
        "Kids",
        Object::Array(page_ids.into_iter().map(Object::Reference).collect()),
    );
    objects.push((page_tree_id, Object::Dictionary(page_tree)));
    catalog.set("Pages", Object::Reference(page_tree_id));
    if needs_transparency && document.effective_version() < (1, 4) {
        catalog.set("Version", Object::Name("1.4".to_string()));
    }
    write_navigation(
        document,
        baseline_navigation,
        current_navigation,
        &link_page_ids,
        &mut catalog,
        &mut next,
        &mut objects,
    )?;
    // Pages that were in the file and are not any more: what pointed at them
    // from the catalogue goes with them.
    let kept: std::collections::HashSet<ObjectId> =
        current_pages.iter().filter_map(|page| page.source_id).collect();
    let removed: std::collections::HashSet<ObjectId> = baseline_pages
        .iter()
        .filter_map(|page| page.source_id)
        .filter(|id| !kept.contains(id))
        .collect();
    if !removed.is_empty() {
        if let Some(patch) =
            super::tagged_pages::prune_removed_pages(document, &catalog, &removed, &mut next)?
        {
            objects.extend(patch.objects);
            if let Some(value) = patch.catalog_value {
                catalog.set("StructTreeRoot", value);
            }
        }
        if catalog
            .get("OpenAction")
            .is_some_and(|action| opens_on_removed_page(document, action, &removed))
        {
            // It opened on a page that is gone; it opens at the start now.
            catalog.remove("OpenAction");
        }
        if let Some(patch) = prune_removed_form_fields(document, &catalog, &removed) {
            objects.extend(patch.objects);
            if let Some(value) = patch.catalog_value {
                catalog.set("AcroForm", value);
            }
        }
    }
    // Each page keeps the label it had, wherever it now is (page_labels.rs).
    if catalog.contains("PageLabels") {
        if let Some(before) = super::page_labels::read(document, parsed_pages.len()) {
            let index_of: HashMap<ObjectId, usize> = parsed_pages
                .iter()
                .enumerate()
                .filter_map(|(index, page)| page.id.map(|id| (id, index)))
                .collect();
            let order: Vec<Option<usize>> = current_pages
                .iter()
                .map(|page| page.source_id.and_then(|id| index_of.get(&id).copied()))
                .collect();
            catalog.set(
                "PageLabels",
                super::page_labels::tree(&super::page_labels::moved(&before, &order)),
            );
        }
    }
    objects.push((root_id, Object::Dictionary(catalog)));
    append_objects(document, original, objects)
}

/// A form with what was only on removed pages taken out of it: objects
/// rewritten under their own numbers, and the form itself when it is held in
/// the catalogue directly.
struct FormPatch {
    objects: Vec<(ObjectId, Object)>,
    catalog_value: Option<Object>,
}

/// The form, after pages are deleted.
///
/// A form's fields are listed in the catalogue (`/AcroForm /Fields`), and each
/// shows on a page as one or more widgets. A deleted page's widgets go with
/// it; left in the form, they would be fields with nowhere to be shown that
/// readers still list and fill. So a widget on a removed page leaves its
/// field, and a field left with no widgets leaves the form. An XFA form
/// describes its pages itself, and would describe ones that are gone: it is
/// dropped, and readers use the form's fields, as every reader without XFA does.
fn prune_removed_form_fields(
    document: &PdfDocument,
    catalog: &Dictionary,
    removed: &std::collections::HashSet<ObjectId>,
) -> Option<FormPatch> {
    let value = catalog.get("AcroForm")?;
    let mut form = document.resolve(value).as_dict()?.clone();
    let mut gone = std::collections::HashSet::new();
    for page in removed {
        let Some(page) = document.get(*page).and_then(Object::as_dict) else {
            continue;
        };
        if let Some(annotations) = document.resolve_in(page, "Annots").and_then(Object::as_array) {
            gone.extend(annotations.iter().filter_map(Object::as_reference));
        }
    }
    if gone.is_empty() && !form.contains("XFA") {
        return None;
    }
    form.remove("XFA");
    let mut objects = Vec::new();
    let mut dropped = std::collections::HashSet::new();
    if let Some(fields) = document.resolve_in(&form, "Fields").and_then(Object::as_array) {
        let kept: Vec<Object> = fields
            .iter()
            .filter(|field| keeps_a_widget(document, field, &gone, &mut objects, &mut dropped, 0))
            .cloned()
            .collect();
        form.set("Fields", Object::Array(kept));
    }
    // The calculation order names fields too.
    if let Some(order) = document.resolve_in(&form, "CO").and_then(Object::as_array) {
        let kept: Vec<Object> = order
            .iter()
            .filter(|field| field.as_reference().is_none_or(|id| !dropped.contains(&id)))
            .cloned()
            .collect();
        form.set("CO", Object::Array(kept));
    }
    match value.as_reference() {
        Some(id) => {
            objects.push((id, Object::Dictionary(form)));
            Some(FormPatch { objects, catalog_value: None })
        }
        None => Some(FormPatch {
            objects,
            catalog_value: Some(Object::Dictionary(form)),
        }),
    }
}

/// Whether a field still shows anywhere: not a widget in `gone`, and if it
/// has kids, one of them still does. A field that lost only some kids is
/// rewritten without them, into `objects`; one that is gone goes in `dropped`.
fn keeps_a_widget(
    document: &PdfDocument,
    field: &Object,
    gone: &std::collections::HashSet<ObjectId>,
    objects: &mut Vec<(ObjectId, Object)>,
    dropped: &mut std::collections::HashSet<ObjectId>,
    depth: u32,
) -> bool {
    let Some(id) = field.as_reference() else {
        return true;
    };
    if gone.contains(&id) {
        dropped.insert(id);
        return false;
    }
    // A field tree deeper than this is a cycle, or hostile: kept as it is.
    if depth > 32 {
        return true;
    }
    let Some(dict) = document.get(id).and_then(Object::as_dict) else {
        return true;
    };
    let Some(kids) = document.resolve_in(dict, "Kids").and_then(Object::as_array) else {
        return true;
    };
    let kept: Vec<Object> = kids
        .iter()
        .filter(|kid| keeps_a_widget(document, kid, gone, objects, dropped, depth + 1))
        .cloned()
        .collect();
    if kept.len() == kids.len() {
        return true;
    }
    if kept.is_empty() {
        dropped.insert(id);
        return false;
    }
    let mut copy = dict.clone();
    copy.set("Kids", Object::Array(kept));
    objects.push((id, Object::Dictionary(copy)));
    true
}

/// Whether a document's `/OpenAction` shows a page that is being removed.
fn opens_on_removed_page(
    document: &PdfDocument,
    action: &Object,
    removed: &std::collections::HashSet<ObjectId>,
) -> bool {
    let on_removed = |destination: &Object| {
        document
            .resolve(destination)
            .as_array()
            .and_then(|items| items.first())
            .and_then(Object::as_reference)
            .is_some_and(|page| removed.contains(&page))
    };
    match document.resolve(action) {
        Object::Array(_) => on_removed(action),
        Object::Dictionary(dict) => {
            dict.get("S").and_then(Object::as_name) == Some("GoTo")
                && dict.get("D").is_some_and(on_removed)
        }
        _ => false,
    }
}

/// A page of a restructured tree, waiting on object numbers the whole update
/// has to agree on.
struct PendingTreePage {
    id: ObjectId,
    dict: Dictionary,
    /// The page's effective resources, so a font installed into it starts from
    /// what it already inherits rather than hiding it.
    inherited: Dictionary,
    /// The fallback faces the page's content drew with, by key, and the
    /// resource name it gave each.
    fallback_fonts: Vec<(String, String)>,
    annotations: Option<AnnotationEdit>,
}

fn take_object_id(next: &mut u32) -> Result<ObjectId> {
    let id = (*next, 0);
    *next = next.checked_add(1).ok_or_else(|| {
        CoreError::Encode("PDF has no object numbers left for an incremental update".to_string())
    })?;
    Ok(id)
}

pub(crate) fn materialize_inherited_page_values(
    document: &PdfDocument,
    page_dict: &mut Dictionary,
    source: &Page,
) {
    if dictionary_value_missing(document, page_dict, "Resources") {
        page_dict.set("Resources", Object::Dictionary(source.resources.clone()));
    }
    if dictionary_value_missing(document, page_dict, "MediaBox") {
        page_dict.set("MediaBox", rect_object(source.media_box));
    }
    if dictionary_value_missing(document, page_dict, "CropBox") {
        page_dict.set("CropBox", rect_object(source.crop_box));
    }
    if source.rotate != 0 && dictionary_value_missing(document, page_dict, "Rotate") {
        page_dict.set("Rotate", Object::Integer(source.rotate as i64));
    }
    if source.user_unit != 1.0 && dictionary_value_missing(document, page_dict, "UserUnit") {
        page_dict.set("UserUnit", Object::Real(source.user_unit));
    }
}

fn dictionary_value_missing(document: &PdfDocument, dictionary: &Dictionary, key: &str) -> bool {
    dictionary
        .get(key)
        .is_none_or(|value| document.resolve(value) == &Object::Null)
}

/// A page Titan is creating outright: its dictionary, its content stream, and
/// the resources that content needs.
struct NewCanvasPage {
    dict: Dictionary,
    content: Vec<u8>,
    images: Vec<CanvasImageResource>,
    graphics_states: Vec<CanvasGraphicsState>,
    /// The fallback faces the content drew with, by key, and the resource name
    /// it gave each.
    fallback_fonts: Vec<(String, String)>,
    /// Marks put on a page that did not exist before. They belong in `/Annots`
    /// rather than in the drawing program, so they are planned here and given
    /// object numbers by the save.
    annotations: Option<AnnotationEdit>,
}

fn new_canvas_page(
    document: &PdfDocument,
    canvas_page: &PdfCanvasPage,
    unicode: &SaveFonts<'_>,
) -> Result<NewCanvasPage> {
    let synthetic = Page {
        index: canvas_page.index as usize,
        id: None,
        dict: Dictionary::new(),
        media_box: super::page::Rect {
            x0: 0.0,
            y0: 0.0,
            x1: canvas_page.width,
            y1: canvas_page.height,
        },
        crop_box: super::page::Rect {
            x0: 0.0,
            y0: 0.0,
            x1: canvas_page.width,
            y1: canvas_page.height,
        },
        rotate: 0,
        user_unit: 1.0,
        resources: Dictionary::new(),
    };
    // A mark is written into `/Annots`, not drawn onto the page.
    let additions: Vec<&PdfCanvasElement> = canvas_page
        .elements
        .iter()
        .filter(|element| element.kind != PdfCanvasElementKind::Annotation)
        .collect();
    let fallback_resource = "TitanCanvas";
    let mut fallback_fonts = Vec::new();
    let mut document_fonts = Vec::new();
    let written = write_canvas_additions(
        document,
        &synthetic,
        canvas_page,
        &HashMap::new(),
        &additions,
        fallback_resource,
        &mut fallback_fonts,
        &mut document_fonts,
        unicode,
    )?;
    let mut new_marks: Vec<&PdfCanvasElement> = canvas_page
        .elements
        .iter()
        .filter(|element| element.annotation.is_some())
        .collect();
    new_marks.sort_by_key(|element| (element.z_index, element.id));
    let mut added = Vec::new();
    for element in new_marks {
        let annotation = element.annotation.as_ref().expect("filtered above");
        added.push(plan_annotation(&synthetic, element, annotation, unicode)?);
    }
    let mut new_links: Vec<&PdfCanvasElement> = canvas_page
        .elements
        .iter()
        .filter(|element| {
            element.annotation_kind.as_deref() == Some("Link") && element.link_target.is_some()
        })
        .collect();
    new_links.sort_by_key(|element| (element.z_index, element.id));
    let added_links: Vec<PlannedLink> = new_links
        .into_iter()
        .map(|element| plan_link(&synthetic, element))
        .collect::<Result<_>>()?;
    let mut page_dict = Dictionary::new();
    if written.needs_standard_font {
        install_canvas_font(
            document,
            &mut page_dict,
            &Dictionary::new(),
            fallback_resource,
        );
    }
    for (name, face) in &written.standard_fonts {
        install_standard_font(document, &mut page_dict, &Dictionary::new(), name, *face);
    }
    install_document_fonts(
        document,
        &mut page_dict,
        &Dictionary::new(),
        &document_fonts,
    );
    Ok(NewCanvasPage {
        dict: page_dict,
        content: written.bytes,
        images: written.images,
        graphics_states: written.graphics_states,
        fallback_fonts,
        annotations: (!added.is_empty() || !added_links.is_empty()).then(|| AnnotationEdit {
            entries: Vec::new(),
            rewritten: Vec::new(),
            added,
            added_links,
            retargeted_links: Vec::new(),
            regenerated: Vec::new(),
            slots: HashMap::new(),
        }),
    })
}

#[allow(clippy::too_many_arguments)]
fn edit_canvas_page(
    document: &PdfDocument,
    page: &Page,
    baseline: &PdfCanvasPage,
    current: &PdfCanvasPage,
    unicode: &SaveFonts<'_>,
) -> Result<Option<PageEdit>> {
    // Only a change that rewrites the page's *drawing program* needs this. A
    // turn writes `/Rotate` into the page dictionary and touches nothing else,
    // so it is allowed on a page whose content cannot be replaced, which is
    // the common case, since a scanned page that came out sideways is exactly
    // the one carrying the dependent data that blocks a rewrite.
    let turned_only =
        baseline.rotate != current.rotate && baseline.file_local_eq_ignoring_rotation(current);
    let annotations = plan_annotation_edit(document, page, baseline, current, unicode)?;
    // Marking a page up is not redrawing it, so a change that is only marks
    // skips the content rewrite entirely. That is what lets a highlight go on a
    // page whose drawing program Titan refuses to replace, and it is why a
    // comment on a scanned page costs a few hundred bytes rather than a second
    // copy of the scan.
    if annotations.is_some() && baseline.file_local_eq_ignoring_annotations(current) {
        let mut page_dict = page.dict.clone();
        // The page looks different now, so a cached picture of it is wrong.
        // `/LastModified` is deliberately left alone: it dates the page's
        // *contents*, and an annotation is not one of them.
        drop_stale_thumbnail(&mut page_dict);
        return Ok(Some(PageEdit {
            page_id: page.id.ok_or_else(|| {
                CoreError::Encode("that page is not an object Titan can replace".to_string())
            })?,
            page_dict,
            content: None,
            annotations,
            images: Vec::new(),
            graphics_states: Vec::new(),
            fallback_fonts: Vec::new(),
            resources: page.resources.clone(),
            forms: Vec::new(),
        }));
    }
    if !baseline.file_local_eq(current) && !turned_only {
        validate_page_content_replacement(page)?;
    }
    if current.mode == PdfCanvasPageMode::EditableBlank {
        return rebuild_editable_blank_page(document, page, current, unicode, annotations)
            .map(Some);
    }
    let content = page_content_checked(document, page)?;
    let operations = parse_content_strict(&content)?;
    validate_balanced_content(&operations, page.index)?;
    let fonts = page_fonts(document, &page.resources);
    let fallback_resource = unique_canvas_font_resource(document, &page.resources);
    let mut fallback_fonts = Vec::new();
    let form_counts = form_use_counts(document);
    let extracted = extract_page_text_with_forms(document, page, &form_counts);
    // Keyed by stream as well as by operation: a form's operation 3 and the
    // page's operation 3 are different operations in different bytes.
    let text_items: HashMap<(Option<ObjectId>, u32, u32), &TextItem> = extracted
        .items
        .iter()
        .filter_map(|item| {
            item.source.map(|(operation, string)| {
                ((item.source_stream, operation as u32, string as u32), item)
            })
        })
        .collect();
    let base_by_id: HashMap<u32, &PdfCanvasElement> = baseline
        .elements
        .iter()
        .map(|element| (element.id, element))
        .collect();
    let current_by_id: HashMap<u32, &PdfCanvasElement> = current
        .elements
        .iter()
        .map(|element| (element.id, element))
        .collect();
    let operation_counts = source_operation_counts(&baseline.elements);
    // A form carries its own `/Resources`, so text inside it names fonts the
    // page has never heard of. Encoding a replacement string needs that font's
    // encoding and widths, not the page's.
    let fonts_by_stream = stream_fonts(document, page, &baseline.elements, &fonts);
    let streams = edit_streams(document, &content, operations.clone(), &baseline.elements)?;
    let operation_ctms = operation_ctms(&operations);
    let mut mutations: HashMap<MutationKey, CanvasOperationMutation> = HashMap::new();
    let mut additions: Vec<&PdfCanvasElement> = Vec::new();
    let mut detached = std::collections::HashSet::new();
    let baseline_ids: std::collections::HashSet<u32> =
        baseline.elements.iter().map(|element| element.id).collect();

    for before in &baseline.elements {
        let after = current_by_id.get(&before.id).copied();
        match before.origin {
            PdfCanvasElementOrigin::Ocr => {
                // A recognised word taken out from under opaque covers the
                // canvas laid over it is erased faithfully: its letters in the
                // scan are painted over in the paper around them. A word a
                // retype kept the start of lives on as a recognised word of its
                // own over the pixels that stay, and only the rest needs a
                // cover. Anything else done to a recognised word would leave
                // letters showing that nothing on the page accounts for.
                let covered = after.is_none() && {
                    let across_its_rows = |element: &PdfCanvasElement| {
                        element.bounds.top <= before.bounds.top + 0.01
                            && element.bounds.bottom() >= before.bounds.bottom() - 0.01
                    };
                    let covers = current.elements.iter().filter(|cover| {
                        cover.kind == PdfCanvasElementKind::Image
                            && cover.origin == PdfCanvasElementOrigin::User
                            && !cover.underlay
                            && cover.opacity >= 1.0
                            && cover
                                .image
                                .as_ref()
                                .is_some_and(|image| image.format == "solid-rgb")
                            && across_its_rows(cover)
                    });
                    let kept_pieces = current.elements.iter().filter(|piece| {
                        piece.origin == PdfCanvasElementOrigin::Ocr
                            && !baseline_ids.contains(&piece.id)
                            && (piece.bounds.top - before.bounds.top).abs() <= 0.01
                            && (piece.bounds.bottom() - before.bounds.bottom()).abs() <= 0.01
                            && piece.bounds.left >= before.bounds.left - 0.01
                            && piece.bounds.right() <= before.bounds.right() + 0.01
                    });
                    let mut spans: Vec<(f64, f64)> = covers
                        .chain(kept_pieces)
                        .map(|element| (element.bounds.left, element.bounds.right()))
                        .collect();
                    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
                    // Walk the spans from the word's left edge; a gap between
                    // them is letters left showing.
                    let mut reached = before.bounds.left + 0.01;
                    for (left, right) in spans {
                        if left > reached {
                            break;
                        }
                        reached = reached.max(right);
                    }
                    reached >= before.bounds.right() - 0.01
                };
                let refused = || {
                    CoreError::Encode(
                        "editing OCR text cannot faithfully erase the original letters inside the scanned page image; convert the page to a new editable document before saving"
                            .to_string(),
                    )
                };
                // A word of the searchable layer the file already carries,
                // read back from it: what is done to it is done to the file's
                // text as well. Taken out of the page, it is taken out of the
                // file; changed (moved into a rewritten paragraph, recoloured)
                // it is taken out and written again as it now is.
                let in_file = before.source_operation.is_some();
                match after {
                    None => {
                        if !covered {
                            return Err(refused());
                        }
                        if in_file {
                            plan_source_element_mutation(
                                before,
                                None,
                                &operation_counts,
                                &streams,
                                &text_items,
                                &fonts_by_stream,
                                &mut mutations,
                            )?;
                        }
                    }
                    Some(after) if in_file => {
                        if layer_word_changed(before, after) {
                            plan_source_element_mutation(
                                before,
                                None,
                                &operation_counts,
                                &streams,
                                &text_items,
                                &fonts_by_stream,
                                &mut mutations,
                            )?;
                            additions.push(after);
                            detached.insert(after.id);
                        }
                    }
                    // Recognised since the file was opened and marked as the
                    // layer it is to carry: written where it is.
                    Some(after)
                        if after.decoration_kind == Some(PdfDocumentDecorationKind::OcrLayer) =>
                    {
                        additions.push(after);
                        detached.insert(after.id);
                    }
                    Some(after) => {
                        if visual_element_changed(before, after) {
                            return Err(refused());
                        }
                    }
                }
            }
            // Already planned: an annotation lives in `/Annots`, not in the
            // page's drawing program, so nothing about it belongs here.
            PdfCanvasElementOrigin::Annotation => {}
            PdfCanvasElementOrigin::PdfContent | PdfCanvasElementOrigin::User => {
                if let Some(after) = after {
                    if before.source_operation.is_some()
                        && after.source_operation.is_none()
                        && after.origin == PdfCanvasElementOrigin::User
                    {
                        plan_source_element_mutation(
                            before,
                            None,
                            &operation_counts,
                            &streams,
                            &text_items,
                            &fonts_by_stream,
                            &mut mutations,
                        )?;
                        additions.push(after);
                        detached.insert(after.id);
                        continue;
                    }
                }
                plan_source_element_mutation(
                    before,
                    after,
                    &operation_counts,
                    &streams,
                    &text_items,
                    &fonts_by_stream,
                    &mut mutations,
                )?;
            }
        }
    }

    for element in &current.elements {
        if element.kind == PdfCanvasElementKind::Annotation {
            continue;
        }
        if !base_by_id.contains_key(&element.id) && !detached.contains(&element.id) {
            additions.push(element);
        }
    }

    // Mutations that belong to a Form XObject's own stream are rewritten
    // separately, into that object rather than into the page.
    let form_mutations = split_off_form_mutations(&mut mutations)?;
    let page_mutations: HashMap<usize, CanvasOperationMutation> = mutations
        .into_iter()
        .map(|((_, operation), mutation)| (operation, mutation))
        .collect();
    let mut rewritten = rewrite_stream(
        &content,
        &operations,
        page_mutations,
        Some((page, &operation_ctms)),
    )?;
    let form_edits = rewrite_form_streams(document, &streams, form_mutations)?;
    let mut page_dict = page.dict.clone();
    let mut new_images = Vec::new();
    let mut new_graphics_states = Vec::new();
    // Turning a page is only a `/Rotate` in its dictionary: nothing is
    // redrawn and no geometry moves, which is why it works on pages a resize is
    // refused on. It is written before the resize check so a turn alone still
    // produces an edit: without this the canvas records the turn, the writer
    // finds no content change, and the save silently drops it.
    if baseline.rotate != current.rotate {
        page_dict.set("Rotate", Object::Integer(current.rotate as i64));
    }
    // A quarter turn swaps what the page measures on screen, and the canvas has
    // already swapped its width and height to match. Comparing those against
    // the baseline would then look like a resize and rescale the content.
    let turned_quarter = (current.rotate - baseline.rotate).rem_euclid(180) != 0;
    let resized =
        !turned_quarter && (baseline.width != current.width || baseline.height != current.height);
    let output_page = if resized {
        validate_page_resize(document, page)?;
        let resized_page = resized_page(page, current.width, current.height);
        page_dict.set("MediaBox", rect_object(resized_page.media_box));
        page_dict.set("CropBox", rect_object(resized_page.crop_box));
        let transform = display_matrix(page).then(inverse(display_matrix(&resized_page))?);
        rewritten = wrap_graphics_transform(transform, &rewritten);
        resized_page
    } else {
        page.clone()
    };
    if !additions.is_empty() {
        let (underlays, overlays): (Vec<&PdfCanvasElement>, Vec<&PdfCanvasElement>) =
            additions.into_iter().partition(|element| element.underlay);
        let mut document_fonts = Vec::new();
        let mut underlay = write_canvas_additions(
            document,
            &output_page,
            current,
            &fonts,
            &underlays,
            &fallback_resource,
            &mut fallback_fonts,
            &mut document_fonts,
            unicode,
        )?;
        let mut overlay = write_canvas_additions(
            document,
            &output_page,
            current,
            &fonts,
            &overlays,
            &fallback_resource,
            &mut fallback_fonts,
            &mut document_fonts,
            unicode,
        )?;
        if underlay.needs_standard_font || overlay.needs_standard_font {
            install_canvas_font(
                document,
                &mut page_dict,
                &page.resources,
                &fallback_resource,
            );
        }
        for (name, face) in underlay
            .standard_fonts
            .iter()
            .chain(&overlay.standard_fonts)
        {
            install_standard_font(document, &mut page_dict, &page.resources, name, *face);
        }
        install_document_fonts(document, &mut page_dict, &page.resources, &document_fonts);
        let mut combined = underlay.bytes;
        if !combined.is_empty() && !combined.ends_with(b"\n") {
            combined.push(b'\n');
        }
        if !rewritten.is_empty() {
            combined.extend_from_slice(&isolate_original_content(&rewritten));
        }
        if !combined.is_empty() && !combined.ends_with(b"\n") {
            combined.push(b'\n');
        }
        combined.append(&mut overlay.bytes);
        rewritten = combined;
        new_images.append(&mut underlay.images);
        new_images.append(&mut overlay.images);
        new_graphics_states.append(&mut underlay.graphics_states);
        new_graphics_states.append(&mut overlay.graphics_states);
        // Resolve rather than test for the key: `/Resources null` and a
        // reference to a free object both *have* the key and both resolve to
        // nothing, so a syntactic check would skip the inherited fallback and
        // leave the page with a resource dictionary it cannot use.
        if (!new_images.is_empty() || !new_graphics_states.is_empty())
            && dictionary_value_missing(document, &page_dict, "Resources")
        {
            page_dict.set("Resources", Object::Dictionary(page.resources.clone()));
        }
    }

    let content_changed = rewritten != content;
    let dictionary_changed = page_dict != page.dict;
    if !content_changed && !dictionary_changed && form_edits.is_empty() && annotations.is_none() {
        return Ok(None);
    }
    Ok(Some(PageEdit {
        page_id: page.id.ok_or_else(|| {
            CoreError::Encode("that page is not an object Titan can replace".to_string())
        })?,
        page_dict: {
            let mut page_dict = page_dict;
            update_page_for_new_content(&mut page_dict);
            page_dict
        },
        content: Some(rewritten),
        annotations,
        images: new_images,
        graphics_states: new_graphics_states,
        fallback_fonts,
        resources: page.resources.clone(),
        forms: form_edits,
    }))
}

fn rebuild_editable_blank_page(
    document: &PdfDocument,
    page: &Page,
    canvas_page: &PdfCanvasPage,
    unicode: &SaveFonts<'_>,
    annotations: Option<AnnotationEdit>,
) -> Result<PageEdit> {
    let fonts = page_fonts(document, &page.resources);
    let fallback_resource = unique_canvas_font_resource(document, &page.resources);
    let mut fallback_fonts = Vec::new();
    let output_page = resized_page(page, canvas_page.width, canvas_page.height);
    let objects: Vec<&PdfCanvasElement> = canvas_page
        .elements
        .iter()
        .filter(|element| {
            // An annotation is written into `/Annots`, not drawn onto the page,
            // so it survives the rebuild without being part of it.
            element.kind != PdfCanvasElementKind::Annotation
                && (element.kind == PdfCanvasElementKind::OcrText
                    || element.origin == PdfCanvasElementOrigin::User)
        })
        .collect();
    let mut document_fonts = Vec::new();
    let written = write_canvas_additions(
        document,
        &output_page,
        canvas_page,
        &fonts,
        &objects,
        &fallback_resource,
        &mut fallback_fonts,
        &mut document_fonts,
        unicode,
    )?;
    let mut page_dict = page.dict.clone();
    if written.needs_standard_font {
        install_canvas_font(
            document,
            &mut page_dict,
            &page.resources,
            &fallback_resource,
        );
    }
    for (name, face) in &written.standard_fonts {
        install_standard_font(document, &mut page_dict, &page.resources, name, *face);
    }
    install_document_fonts(document, &mut page_dict, &page.resources, &document_fonts);
    if (!written.images.is_empty() || !written.graphics_states.is_empty())
        && dictionary_value_missing(document, &page_dict, "Resources")
    {
        page_dict.set("Resources", Object::Dictionary(page.resources.clone()));
    }
    page_dict.set("MediaBox", rect_object(output_page.media_box));
    page_dict.set("CropBox", rect_object(output_page.crop_box));
    update_page_for_new_content(&mut page_dict);
    Ok(PageEdit {
        page_id: page.id.ok_or_else(|| {
            CoreError::Encode("that page is not an object Titan can replace".to_string())
        })?,
        page_dict,
        content: Some(written.bytes),
        annotations,
        images: written.images,
        graphics_states: written.graphics_states,
        fallback_fonts,
        resources: page.resources.clone(),
        // A rebuilt page draws its objects itself; no form stream is patched.
        forms: Vec::new(),
    })
}

fn validate_page_content_replacement(page: &Page) -> Result<()> {
    match page_content_refusal(page) {
        Some(reason) => Err(CoreError::Encode(reason)),
        None => Ok(()),
    }
}

/// Why this page's drawing program cannot be replaced, if it cannot.
///
/// Shared by the writer and by the canvas, which calls it once per page when
/// the file is opened. Two copies of this rule would drift.
pub(crate) fn page_content_refusal(page: &Page) -> Option<String> {
    if let Some(reason) = page_dictionary_refusal(page) {
        return Some(reason);
    }
    // Only `/PieceInfo` blocks a rewrite. Two neighbours that look similar do
    // not, and the difference is what the entry *is*:
    //
    // `/LastModified` records when the content changed, so a rewrite should
    // update it: see `refresh_last_modified`. `/Thumb` is an optional cached
    // rendering of the content, so a rewrite should drop it and let the viewer
    // make its own: see `drop_stale_thumbnail`. Refusing the user's edit to
    // protect either would be protecting bookkeeping at the expense of the
    // document.
    //
    // `/PieceInfo` is not a cache. It is another application's private working
    // data keyed to this content: the editable original a design tool keeps
    // beside the flattened page, and Titan can neither update nor regenerate
    // it. Dropping it silently could destroy work that exists nowhere else.
    if page.dict.contains("PieceInfo") {
        return Some(format!(
            "page {} was saved by Illustrator or Photoshop with their own editing data (/PieceInfo), which any change to what is drawn on it would leave describing the old page, so OnePDF does not change it. Highlights, notes and other comments still work",
            page.index + 1
        ));
    }
    None
}

/// Why nothing about this page can be written at all, if nothing can.
///
/// A page written *directly* into `/Kids` has no object of its own, so an
/// incremental update has nothing to replace, not its drawing program and not
/// its `/Annots`. Every other refusal is about one kind of change; this one is
/// about the page.
pub(crate) fn page_dictionary_refusal(page: &Page) -> Option<String> {
    page.id.is_none().then(|| {
        "this page is written directly into the PDF page tree with no object of its own, so nothing can be written to it"
            .to_string()
    })
}

/// Why this document's page tree cannot be restructured at all, if it cannot.
///
/// Covers adding, deleting and reordering alike: both reasons are properties of
/// the file rather than of the page being moved.
pub(crate) fn page_restructure_refusal(document: &PdfDocument) -> Option<String> {
    if let Some(catalog) = document.catalog() {
        // Page labels are no reason: they are rebuilt for the new order
        // (page_labels.rs). Refusing made every journal and book fixed.
        if let Some(root) = catalog.get("Pages") {
            let mut visited = std::collections::HashSet::new();
            if let Err(CoreError::Encode(reason)) =
                validate_page_tree_nodes(document, root, true, &mut visited)
            {
                return Some(reason);
            }
        }
    }
    None
}

/// Why no page of this document can be deleted, if none can.
///
/// The catalogue half of the deletion rule, which depends on the file and not
/// on which page is going. The other half: a *surviving* page that may point
/// at the one being removed: depends on the choice, so the canvas keeps a flag
/// per page and applies it at the point of deletion.
///
/// A tagged file's structure tree and an `/OpenAction` into the page are put
/// right when the deletion is saved (`tagged_pages`, `opens_on_removed_page`),
/// and document-level `/AA` actions run scripts rather than name pages, so none
/// of them refuses. What is left is what points at pages in a way a deletion
/// cannot repair yet: a form's field tree, whose widgets sit on pages; article
/// threads, whose beads do; and name trees that hold pages themselves.
pub(crate) fn page_delete_refusal(document: &PdfDocument) -> Option<String> {
    let catalog = document.catalog()?;
    // A form is no reason: the fields on a deleted page leave the form with it
    // (`prune_removed_form_fields`). Refusing made every form's pages fixed.
    if catalog.contains("Threads") {
        return Some(
            "page deletion is refused because the PDF catalogue /Threads may still target that page"
                .to_string(),
        );
    }
    if let Some(key) = catalog_names_holding_pages(document, catalog) {
        return Some(format!(
            "page deletion is refused because the PDF catalogue's /Names /{key} tree holds pages"
        ));
    }
    None
}

/// A catalogue name tree whose values are pages (page templates), if there is
/// one. Every other tree, scripts, embedded files, destinations the navigation
/// model updates, names no page.
fn catalog_names_holding_pages(document: &PdfDocument, catalog: &Dictionary) -> Option<String> {
    let names = document.resolve(catalog.get("Names")?).as_dict()?;
    names
        .iter()
        .map(|(key, _)| key)
        .find(|key| matches!(*key, "Pages" | "Templates"))
        .map(str::to_string)
}

/// Whether this page carries something that may lead to another page, and
/// that a deletion cannot put right.
///
/// A page like this surviving a deletion is what blocks the deletion, so the
/// canvas stores it per page at open time.
///
/// Links the canvas reads, a URI, a `GoTo`, a `/Dest`, are its own business:
/// it renumbers them when pages move, and refuses to delete a page one still
/// leads to. What is left is what it does not read: an action on the page
/// itself, an action chain, a script, a jump to an article thread. A highlight
/// or a note leads nowhere; any annotation at all used to block every deletion.
pub(crate) fn page_may_target_other_pages(document: &PdfDocument, page: &Page) -> bool {
    let triggers_reach = |dict: &Dictionary| {
        document
            .resolve_in(dict, "AA")
            .and_then(Object::as_dict)
            .is_some_and(|triggers| {
                triggers
                    .iter()
                    .any(|(_, action)| action_may_reach_pages(document, action, 0))
            })
    };
    if triggers_reach(&page.dict) {
        return true;
    }
    let Some(annotations) = document.resolve_in(&page.dict, "Annots").and_then(Object::as_array)
    else {
        return false;
    };
    annotations.iter().any(|annotation| {
        let Some(dict) = document.resolve(annotation).as_dict() else {
            return false;
        };
        let link = dict.get("Subtype").and_then(Object::as_name) == Some("Link");
        let action_unread = dict.get("A").is_some_and(|action| {
            let read_by_canvas = link
                && document.resolve(action).as_dict().is_some_and(|action| {
                    matches!(action.get("S").and_then(Object::as_name), Some("URI" | "GoTo"))
                        && !action.contains("Next")
                });
            !read_by_canvas && action_may_reach_pages(document, action, 0)
        });
        let destination_unread = !link
            && dict
                .get("Dest")
                .is_some_and(|destination| destination_is_page(document, destination));
        action_unread || destination_unread || triggers_reach(dict)
    })
}

/// Whether an action, or one it chains to, can take the reader to a page of
/// this document by itself. A named destination is the navigation model's to
/// answer for.
fn action_may_reach_pages(document: &PdfDocument, action: &Object, depth: usize) -> bool {
    if depth > 32 {
        return true;
    }
    let Some(dict) = document.resolve(action).as_dict() else {
        return false;
    };
    let here = match dict.get("S").and_then(Object::as_name) {
        Some("GoTo") => dict
            .get("D")
            .is_some_and(|destination| destination_is_page(document, destination)),
        // A script can go anywhere; a thread's beads sit on pages.
        Some("JavaScript" | "Thread") => true,
        _ => false,
    };
    here || match dict.get("Next").map(|next| document.resolve(next)) {
        Some(Object::Array(next)) => next
            .iter()
            .any(|action| action_may_reach_pages(document, action, depth + 1)),
        Some(next) => action_may_reach_pages(document, next, depth + 1),
        None => false,
    }
}

/// An explicit destination: a page of this document, named by reference.
fn destination_is_page(document: &PdfDocument, destination: &Object) -> bool {
    match document.resolve(destination) {
        Object::Array(items) => items.first().is_some_and(|first| first.as_reference().is_some()),
        Object::Dictionary(dict) => dict
            .get("D")
            .map(|inner| document.resolve(inner))
            .and_then(Object::as_array)
            .and_then(|items| items.first())
            .is_some_and(|first| first.as_reference().is_some()),
        _ => false,
    }
}

/// Bring a page dictionary in line with content that is about to be replaced.
///
/// Every path that rewrites a page's drawing program goes through here, so the
/// bookkeeping that depends on the content cannot be done by one of them and
/// forgotten by another.
pub(crate) fn update_page_for_new_content(page_dict: &mut Dictionary) {
    refresh_last_modified(page_dict);
    drop_stale_thumbnail(page_dict);
}

/// Remove a page's `/Thumb`, which is a cached picture of the content being
/// replaced.
///
/// Refusing the edit to protect this was backwards: `/Thumb` is an optional
/// cache of a rendering the viewer can make for itself, and every viewer either
/// regenerates it or shows nothing. Keeping a stale one would show the reader a
/// preview of a page that no longer exists, which is worse than having none.
/// `/PieceInfo` is deliberately *not* treated this way: that is another
/// application's private working data, not a cache, and dropping it can destroy
/// the editable original someone else depends on.
///
/// The image object itself is left where it is. An incremental update only ever
/// appends, so an object nothing references is simply never read again.
fn drop_stale_thumbnail(page_dict: &mut Dictionary) {
    page_dict.remove("Thumb");
}

/// Move a page's `/LastModified` forward, if it has one.
///
/// Only touched when the key is already present: adding one to a page that
/// never had it would be inventing structure, and a reader cannot tell the
/// difference between "not tracked" and "changed at the epoch".
fn refresh_last_modified(page_dict: &mut Dictionary) {
    if !page_dict.contains("LastModified") {
        return;
    }
    if let Some(now) = pdf_date_now() {
        page_dict.set("LastModified", Object::String(now, StringFormat::Literal));
    }
}

/// The current time as a PDF date string, `D:YYYYMMDDHHmmSSZ`.
///
/// Returns `None` if the clock is before the epoch, in which case the existing
/// value is left alone rather than replaced with something invented.
pub(crate) fn pdf_date_now() -> Option<Vec<u8>> {
    let now = crate::core::time::Utc::now()?;
    Some(
        format!(
            "D:{:04}{:02}{:02}{:02}{:02}{:02}Z",
            now.year, now.month, now.day, now.hour, now.minute, now.second
        )
        .into_bytes(),
    )
}

fn validate_page_resize(document: &PdfDocument, page: &Page) -> Result<()> {
    match page_resize_refusal(document, page) {
        Some(reason) => Err(CoreError::Encode(reason)),
        None => Ok(()),
    }
}

/// Why this page cannot be resized, if it cannot.
///
/// Shared by the writer and by the canvas, which calls it once when the file is
/// opened so a resize is refused as the user asks for it rather than accepted
/// and then rejected by the save. Two separate copies of this rule would drift.
pub(crate) fn page_resize_refusal(document: &PdfDocument, page: &Page) -> Option<String> {
    resize_refusal_inner(document, page)
}

fn resize_refusal_inner(document: &PdfDocument, page: &Page) -> Option<String> {
    for key in ["Annots", "AA", "BleedBox", "TrimBox", "ArtBox", "VP", "B"] {
        if page.dict.contains(key) {
            return Some(format!(
                "page {} has /{key} geometry that would become misaligned after resizing, so the resize is refused",
                page.index + 1
            ));
        }
    }
    if let Some(catalog) = document.catalog() {
        for key in ["Outlines", "Names", "Dests", "OpenAction", "AA"] {
            if catalog.contains(key) {
                return Some(format!(
                    "page {} cannot be resized because catalogue /{key} destinations may contain coordinates into it",
                    page.index + 1
                ));
            }
        }
    }
    for other in pages(document) {
        if other.id != page.id && (other.dict.contains("Annots") || other.dict.contains("AA")) {
            return Some(format!(
                "page {} cannot be resized because another page has actions or annotations that may target its coordinates",
                page.index + 1
            ));
        }
    }
    None
}

#[derive(Debug, Default)]
struct CanvasOperationMutation {
    strings: HashMap<usize, Vec<u8>>,
    /// Advance compensation written *inside* a `TJ` array, immediately after
    /// the string it belongs to, keyed by string index.
    string_adjustments: HashMap<usize, f64>,
    display_transform: Option<Matrix>,
    /// Advance compensation written after the whole operation, for the forms
    /// that have nowhere to put a number inside them.
    preserve_advance: Option<f64>,
    discard: bool,
    discard_path: bool,
}

impl CanvasOperationMutation {
    /// Planning opens an entry for every object that came from the file,
    /// changed or not, so most entries ask for nothing.
    fn changes_nothing(&self) -> bool {
        self.strings.is_empty()
            && self.string_adjustments.is_empty()
            && self.display_transform.is_none()
            && self.preserve_advance.is_none()
            && !self.discard
    }
}

/// One content stream an edit may address: the page's own, or a form's.
struct StreamSource {
    content: Vec<u8>,
    operations: Vec<super::content::Operation>,
}

/// Every stream this page's edits could touch, parsed once.
///
/// An element's operation index means nothing without the stream it indexes,
/// and the two are easy to mix up because both are just numbers, so they are
/// carried together from here on.
fn edit_streams(
    document: &PdfDocument,
    page_content: &[u8],
    page_operations: Vec<super::content::Operation>,
    elements: &[PdfCanvasElement],
) -> Result<HashMap<Option<ObjectId>, StreamSource>> {
    let mut out = HashMap::new();
    out.insert(
        None,
        StreamSource {
            content: page_content.to_vec(),
            operations: page_operations,
        },
    );
    for element in elements {
        let Some(id) = element.source_stream else {
            continue;
        };
        if out.contains_key(&Some(id)) {
            continue;
        }
        let content = document
            .stream_data(&Object::Reference(id))
            .ok_or_else(|| {
                CoreError::Encode("a form drawn on this page has no readable stream".to_string())
            })?;
        let operations = parse_content_strict(&content)?;
        out.insert(
            Some(id),
            StreamSource {
                content,
                operations,
            },
        );
    }
    Ok(out)
}

/// The fonts each edited stream can name.
///
/// The page's own under `None`; a form's own `/Resources` under its id, falling
/// back to the page's when the form declares none: the same inheritance the
/// interpreter applies when it draws the form.
fn stream_fonts(
    document: &PdfDocument,
    page: &Page,
    elements: &[PdfCanvasElement],
    page_font_map: &HashMap<String, Font>,
) -> HashMap<Option<ObjectId>, HashMap<String, Font>> {
    let mut out = HashMap::new();
    out.insert(None, page_font_map.clone());
    for element in elements {
        let Some(id) = element.source_stream else {
            continue;
        };
        if out.contains_key(&Some(id)) {
            continue;
        }
        let resources = document
            .resolve(&Object::Reference(id))
            .as_dict()
            .and_then(|dict| document.resolve_in(dict, "Resources"))
            .and_then(Object::as_dict)
            .cloned()
            .unwrap_or_else(|| page.resources.clone());
        out.insert(Some(id), page_fonts(document, &resources));
    }
    out
}

/// Which stream a mutation belongs to, and which operation in it.
///
/// `None` is the page's own content stream. Two streams can both have an
/// operation 3, so the stream is part of the key rather than assumed.
type MutationKey = (Option<ObjectId>, usize);

/// Take the mutations aimed at Form XObject streams out of the page's set.
///
/// A form's stream can be rewritten only when the form is drawn exactly once:
/// extraction already decided that, and gave a source only to text it holds.
/// What arrives here is checked again for the *kind* of change: a text string
/// can be patched in place, but a transform cannot, because the matrix that
/// places an object inside a form is composed with the form's own `/Matrix` and
/// with the `cm` at the invoking `Do`, neither of which the form's own stream
/// knows about. Computing a local transform there from page-space geometry
/// would move the object to the wrong place.
fn split_off_form_mutations(
    mutations: &mut HashMap<MutationKey, CanvasOperationMutation>,
) -> Result<HashMap<ObjectId, HashMap<usize, CanvasOperationMutation>>> {
    let mut out: HashMap<ObjectId, HashMap<usize, CanvasOperationMutation>> = HashMap::new();
    let keys: Vec<MutationKey> = mutations
        .keys()
        .filter(|(stream, _)| stream.is_some())
        .copied()
        .collect();
    for key in keys {
        let (Some(form), operation_index) = key else {
            continue;
        };
        let mutation = mutations.remove(&key).expect("key came from the map");
        // A form nothing on this page changed is not rewritten. Rewriting it
        // anyway made every page that draws a form count as changed, and a
        // form drawn from several pages was then written once for each of
        // them: a save that failed on an update to a different page.
        if mutation.changes_nothing() {
            continue;
        }
        if mutation.display_transform.is_some() {
            return Err(CoreError::Encode(
                "that object is drawn inside a form, whose placement depends on the form's matrix and the operation that invokes it; edit its text, or move the form itself"
                    .to_string(),
            ));
        }
        if mutation.discard {
            return Err(CoreError::Encode(
                "deleting an object from inside a form would leave the form's drawing state incomplete; delete the form itself instead"
                    .to_string(),
            ));
        }
        out.entry(form)
            .or_default()
            .insert(operation_index, mutation);
    }
    Ok(out)
}

/// Apply one stream's mutations to its bytes.
///
/// `page_space` is present for the page's own stream, where a transform has to
/// be converted from display space into the operation's local space. A form's
/// stream never carries one: see [`split_off_form_mutations`].
fn rewrite_stream(
    content: &[u8],
    operations: &[super::content::Operation],
    mutations: HashMap<usize, CanvasOperationMutation>,
    page_space: Option<(&Page, &[Matrix])>,
) -> Result<Vec<u8>> {
    let mut patches: Vec<(usize, usize, Vec<u8>)> = Vec::new();
    for (operation_index, mutation) in mutations {
        let operation = operations.get(operation_index).ok_or_else(|| {
            CoreError::Encode("a canvas object points outside its content stream".to_string())
        })?;
        let mut statement = content
            .get(operation.span.0..operation.span.1)
            .ok_or_else(|| {
                CoreError::Encode("a canvas object has an invalid source span".to_string())
            })?
            .to_vec();

        if mutation.discard {
            statement = if mutation.discard_path {
                b"n".to_vec()
            } else {
                Vec::new()
            };
        } else {
            // A string patch must be landing on an operation that shows text.
            // The indices that address it are just numbers, and a number that
            // belongs to another stream can resolve here to a real operation of
            // some other kind: at which point the patch would rewrite bytes
            // that have nothing to do with the edit. Refusing costs a save;
            // patching the wrong operation costs the document.
            if !mutation.strings.is_empty()
                && !matches!(operation.operator.as_str(), "Tj" | "TJ" | "'" | "\"")
            {
                return Err(CoreError::Encode(
                    "a text edit resolved to a PDF operation that does not draw text; the edit was not applied"
                        .to_string(),
                ));
            }
            let relative_patches: Vec<(usize, usize, Vec<u8>)> = mutation
                .strings
                .into_iter()
                .map(|(string_index, mut replacement)| {
                    let span = operation.string_spans.get(string_index).ok_or_else(|| {
                        CoreError::Encode(
                            "a canvas text object has no matching PDF string".to_string(),
                        )
                    })?;
                    // The compensating number rides along with the string it
                    // belongs to, so it lands inside the array between this
                    // string and the next one: the only place from which it
                    // can hold the following strings still.
                    if let Some(adjustment) = mutation.string_adjustments.get(&string_index) {
                        replacement
                            .extend_from_slice(format!(" {}", pdf_number(*adjustment)).as_bytes());
                    }
                    Ok((
                        span.0 - operation.span.0,
                        span.1 - operation.span.0,
                        replacement,
                    ))
                })
                .collect::<Result<_>>()?;
            statement = apply_patches(&statement, relative_patches)?;
            if let Some(adjustment) = mutation.preserve_advance {
                statement
                    .extend_from_slice(format!("\n[() {}] TJ", pdf_number(adjustment)).as_bytes());
            }
            if let Some(display_transform) = mutation.display_transform {
                let (page, operation_ctms) = page_space.ok_or_else(|| {
                    CoreError::Encode(
                        "a transform reached a stream that cannot express one".to_string(),
                    )
                })?;
                let ctm = *operation_ctms
                    .get(operation_index)
                    .unwrap_or(&Matrix::IDENTITY);
                let page_transform = display_matrix(page);
                let user_transform = page_transform
                    .then(display_transform)
                    .then(inverse(page_transform)?);
                let local_transform = ctm.then(user_transform).then(inverse(ctm)?);
                statement = wrap_graphics_transform(local_transform, &statement);
            }
        }
        patches.push((operation.span.0, operation.span.1, statement));
    }
    apply_patches(content, patches)
}

/// Rewrite each edited Form XObject's stream, keeping its dictionary.
///
/// The replacement is written uncompressed, so any filter the original carried
/// has to come off with it: a `/Filter` left behind would tell a reader to
/// inflate bytes that are already plain text.
fn rewrite_form_streams(
    document: &PdfDocument,
    streams: &HashMap<Option<ObjectId>, StreamSource>,
    forms: HashMap<ObjectId, HashMap<usize, CanvasOperationMutation>>,
) -> Result<Vec<(ObjectId, Object)>> {
    let mut out = Vec::new();
    for (id, mutations) in forms {
        let stream = streams.get(&Some(id)).ok_or_else(|| {
            CoreError::Encode("a form this edit changes was never read".to_string())
        })?;
        let dict = document
            .resolve(&Object::Reference(id))
            .as_dict()
            .cloned()
            .ok_or_else(|| CoreError::Encode("a form has no dictionary".to_string()))?;

        let rewritten = rewrite_stream(&stream.content, &stream.operations, mutations, None)?;
        let mut dict = dict;
        dict.remove("Filter");
        dict.remove("DecodeParms");
        dict.set("Length", Object::Integer(rewritten.len() as i64));
        out.push((
            id,
            Object::Stream(Stream {
                dict,
                raw: rewritten,
            }),
        ));
    }
    Ok(out)
}

/// Where a width change has to be compensated so its neighbours do not move.
///
/// A `TJ` array places each string by the accumulated advance of everything
/// before it, so a number appended after the *operation* cannot reach a string
/// inside it, which is why editing one string of a kerned line used to be
/// refused outright. Putting the number directly after the edited string does
/// reach them, and is what a kerned line is made of anyway.
fn compensate_inside_array(operation: Option<&super::content::Operation>) -> bool {
    operation
        .is_some_and(|operation| operation.operator == "TJ" && operation.string_spans.len() > 1)
}

/// Check that a text edit can address its own string, without requiring the
/// operation to hold only that one.
fn require_addressable_string(
    element: &PdfCanvasElement,
    operations: &[super::content::Operation],
) -> Result<()> {
    let operation = element
        .source_operation
        .and_then(|index| operations.get(index as usize));
    let Some(operation) = operation else {
        return Err(CoreError::Encode(
            "that text object no longer has a PDF drawing operation to edit".to_string(),
        ));
    };
    let index = element.source_string.unwrap_or(0) as usize;
    if index >= operation.string_spans.len() {
        return Err(CoreError::Encode(
            "that text object points at a PDF string that is no longer there".to_string(),
        ));
    }
    if operation.operator != "TJ" && operation.string_spans.len() != 1 {
        return Err(CoreError::Encode(
            "several PDF strings share one text-showing operation that cannot carry a per-string adjustment"
                .to_string(),
        ));
    }
    Ok(())
}

/// How many canvas objects each drawing operation produced, per stream.
fn source_operation_counts(
    elements: &[PdfCanvasElement],
) -> HashMap<(Option<ObjectId>, u32), usize> {
    let mut counts = HashMap::new();
    for element in elements {
        if let Some(operation) = element.source_operation {
            *counts
                .entry((element.source_stream, operation))
                .or_insert(0) += 1;
        }
    }
    counts
}

fn plan_source_element_mutation(
    before: &PdfCanvasElement,
    after: Option<&PdfCanvasElement>,
    operation_counts: &HashMap<(Option<ObjectId>, u32), usize>,
    streams: &HashMap<Option<ObjectId>, StreamSource>,
    text_items: &HashMap<(Option<ObjectId>, u32, u32), &TextItem>,
    fonts_by_stream: &HashMap<Option<ObjectId>, HashMap<String, Font>>,
    mutations: &mut HashMap<MutationKey, CanvasOperationMutation>,
) -> Result<()> {
    // The operations of the stream that drew this object: a form's own, or the
    // page's. Its index means nothing against any other stream.
    let operations: &[super::content::Operation] = streams
        .get(&before.source_stream)
        .map(|stream| stream.operations.as_slice())
        .ok_or_else(|| {
            CoreError::Encode(
                "that canvas object names a content stream this page does not draw".to_string(),
            )
        })?;
    let Some(operation_index) = before.source_operation else {
        if after.is_none_or(|after| visual_element_changed(before, after)) {
            return Err(CoreError::Encode(
                "that canvas object has no source operation Titan can update".to_string(),
            ));
        }
        return Ok(());
    };
    let operation_index_usize = operation_index as usize;
    let mutation = mutations
        .entry((before.source_stream, operation_index_usize))
        .or_default();

    let Some(after) = after else {
        match before.kind {
            PdfCanvasElementKind::Text | PdfCanvasElementKind::OcrText => {
                let item = source_text_item(before, text_items)?;
                let string_index = before.source_string.unwrap_or(0) as usize;
                let operation = before
                    .source_operation
                    .and_then(|index| operations.get(index as usize));
                let adjustment = text_advance_adjustment(item)?;
                if compensate_inside_array(operation) {
                    require_addressable_string(before, operations)?;
                    mutation.string_adjustments.insert(string_index, adjustment);
                } else {
                    require_single_source(before, operation_counts, operations, true)?;
                    mutation.preserve_advance = Some(adjustment);
                }
                mutation.strings.insert(string_index, b"()".to_vec());
            }
            PdfCanvasElementKind::VectorPath => {
                mutation.discard = true;
                mutation.discard_path = true;
            }
            PdfCanvasElementKind::Image
            | PdfCanvasElementKind::Form
            | PdfCanvasElementKind::Shading => mutation.discard = true,
            _ => {
                return Err(CoreError::Encode(
                    "that PDF object cannot be deleted without rewriting unmodelled page state"
                        .to_string(),
                ))
            }
        }
        return Ok(());
    };

    if before.z_index != after.z_index {
        return Err(CoreError::Encode(
            "changing the stacking order of an existing PDF object would require moving its graphics-state program; duplicate it at the front instead"
                .to_string(),
        ));
    }
    let geometry_changed = before.bounds != after.bounds
        || before.rotation_degrees != after.rotation_degrees
        || before.source_quad != after.source_quad;
    if geometry_changed {
        match before.kind {
            PdfCanvasElementKind::Image | PdfCanvasElementKind::Form => {
                require_single_source(before, operation_counts, operations, false)?;
                // Corners describe the move exactly, including a shear the
                // bounding boxes cannot show. The box map is the fallback for
                // objects that never carried corners.
                mutation.display_transform = Some(
                    match (before.source_quad.as_deref(), after.source_quad.as_deref()) {
                        (Some(from), Some(to)) => quad_transform(from, to)?,
                        _ => bounds_transform(
                            before.bounds,
                            after.bounds,
                            after.rotation_degrees - before.rotation_degrees,
                        )?,
                    },
                );
            }
            PdfCanvasElementKind::Text | PdfCanvasElementKind::OcrText => {
                require_single_source(before, operation_counts, operations, true)?;
                let item = source_text_item(before, text_items)?;
                mutation
                    .strings
                    .insert(before.source_string.unwrap_or(0) as usize, b"()".to_vec());
                mutation.preserve_advance = Some(text_advance_adjustment(item)?);
                // The relocated run is emitted independently at the end.
                // Marking it as an addition is handled by giving it a new
                // source-free duplicate in the canvas API; moving a source run
                // directly is refused until that split is explicit.
                return Err(CoreError::Encode(
                    "move or resize a PDF text object by duplicating it to the desired position and deleting the source object; this preserves neighbouring text placement"
                        .to_string(),
                ));
            }
            _ => {
                return Err(CoreError::Encode(
                    "that PDF object depends on surrounding clipping or path state and cannot be transformed independently"
                        .to_string(),
                ))
            }
        }
    }

    if matches!(before.kind, PdfCanvasElementKind::Text) && before.text != after.text {
        let font_name = before.font_name.as_deref().ok_or_else(|| {
            CoreError::Encode("that text object has no PDF font resource".to_string())
        })?;
        let font = fonts_by_stream
            .get(&before.source_stream)
            .and_then(|fonts| fonts.get(font_name))
            .ok_or_else(|| {
                CoreError::Encode(format!(
                    "the stream that draws that text does not declare the font resource /{font_name}"
                ))
            })?;
        let map = font.reverse_map();
        // Held in the order it was typed; the run is drawn in the order it
        // reads, as the page drew it before.
        let shown = super::bidi::visual(after.text.as_deref().unwrap_or_default());
        let text: &str = &shown;
        let codes = mapped_codes(&map, text)?;
        let encoded = encode_string(font, &map, text)?;
        let item = source_text_item(before, text_items)?;
        let new_advance = text_advance_for_codes(font, item, &codes);
        let delta = new_advance - item.text_advance;
        let string_index = before.source_string.unwrap_or(0) as usize;
        if delta.abs() > 0.000_001 {
            require_addressable_string(before, operations)?;
            if item.adjustment_scale.abs() < f64::EPSILON {
                return Err(CoreError::Encode(
                    "that text has no usable font scale for preserving neighbouring text placement"
                        .to_string(),
                ));
            }
            let adjustment = delta / item.adjustment_scale * 1000.0;
            let operation = before
                .source_operation
                .and_then(|index| operations.get(index as usize));
            if compensate_inside_array(operation) {
                mutation.string_adjustments.insert(string_index, adjustment);
            } else {
                require_single_source(before, operation_counts, operations, true)?;
                mutation.preserve_advance = Some(adjustment);
            }
        }
        mutation.strings.insert(string_index, encoded);
    }
    Ok(())
}

fn require_single_source(
    element: &PdfCanvasElement,
    counts: &HashMap<(Option<ObjectId>, u32), usize>,
    operations: &[super::content::Operation],
    require_single_string: bool,
) -> Result<()> {
    if element
        .source_operation
        .and_then(|operation| counts.get(&(element.source_stream, operation)))
        .copied()
        .unwrap_or(0)
        != 1
    {
        return Err(CoreError::Encode(
            "several canvas objects share one PDF drawing operation, so changing only one would move or delete its neighbours"
                .to_string(),
        ));
    }
    if require_single_string
        && element
            .source_operation
            .and_then(|index| operations.get(index as usize))
            .is_none_or(|operation| operation.string_spans.len() != 1)
    {
        return Err(CoreError::Encode(
            "several PDF strings share one text-showing operation, so changing one cannot preserve the placement of its unmodelled neighbours"
                .to_string(),
        ));
    }
    Ok(())
}

fn source_text_item<'a>(
    element: &PdfCanvasElement,
    items: &'a HashMap<(Option<ObjectId>, u32, u32), &TextItem>,
) -> Result<&'a TextItem> {
    items
        .get(&(
            element.source_stream,
            element.source_operation.unwrap_or(0),
            element.source_string.unwrap_or(0),
        ))
        .copied()
        .ok_or_else(|| CoreError::Encode("a canvas text source is no longer present".to_string()))
}

fn text_advance_adjustment(item: &TextItem) -> Result<f64> {
    if item.adjustment_scale.abs() < f64::EPSILON {
        return Err(CoreError::Encode(
            "that text has no usable font scale for preserving its advance".to_string(),
        ));
    }
    Ok(-item.text_advance / item.adjustment_scale * 1000.0)
}

/// Whether a recognised word the file carries as its searchable layer has
/// changed in anything that layer writes: its text and separators, where it
/// is and how large, its colour, and the paragraph it belongs to.
fn layer_word_changed(before: &PdfCanvasElement, after: &PdfCanvasElement) -> bool {
    before.text != after.text
        || before.text_prefix != after.text_prefix
        || before.text_suffix != after.text_suffix
        || before.bounds != after.bounds
        || before.rotation_degrees != after.rotation_degrees
        || before.font_size != after.font_size
        || before.color != after.color
        || before.decoration_kind != after.decoration_kind
        || before.block_index != after.block_index
        || before.line_index != after.line_index
        || before.word_index != after.word_index
}

fn visual_element_changed(before: &PdfCanvasElement, after: &PdfCanvasElement) -> bool {
    before.kind != after.kind
        || before.bounds != after.bounds
        || before.rotation_degrees != after.rotation_degrees
        // Nothing reaches this today: the objects it guards: OCR words,
        // annotations, and source objects with no operation of their own,
        // never carry corners, and `set_element_quad` only accepts images and
        // forms. It is here because the predicate decides whether to *refuse*,
        // and a refusal predicate that is merely usually complete is the kind
        // that lets a silent change through later.
        || before.source_quad != after.source_quad
        || before.image_crop != after.image_crop
        || before.image_mask != after.image_mask
        || before.opacity != after.opacity
        || before.blend_mode != after.blend_mode
        || before.color != after.color
        || before.decoration_kind != after.decoration_kind
        || before.underlay != after.underlay
        || before.z_index != after.z_index
        || before.text != after.text
        || before.font_name != after.font_name
        || before.font_size != after.font_size
        || before.invisible != after.invisible
}

fn operation_ctms(operations: &[super::content::Operation]) -> Vec<Matrix> {
    let mut out = Vec::with_capacity(operations.len());
    let mut ctm = Matrix::IDENTITY;
    let mut stack = Vec::new();
    for operation in operations {
        out.push(ctm);
        match operation.operator.as_str() {
            "q" => stack.push(ctm),
            "Q" => ctm = stack.pop().unwrap_or(Matrix::IDENTITY),
            "cm" => {
                let values: Vec<f64> = (0..6).filter_map(|index| operation.number(index)).collect();
                if values.len() == 6 {
                    ctm = Matrix {
                        a: values[0],
                        b: values[1],
                        c: values[2],
                        d: values[3],
                        e: values[4],
                        f: values[5],
                    }
                    .then(ctm);
                }
            }
            _ => {}
        }
    }
    out
}

/// The affine map in display space taking one quad onto another.
///
/// Three corners fix an affine map completely; the fourth is implied. Both
/// quads are parallelograms by the time they reach here: the canvas refuses
/// anything else, since a `cm` cannot express perspective, so the implied
/// corner is the one the map produces.
fn quad_transform(before: &[PdfCanvasPoint], after: &[PdfCanvasPoint]) -> Result<Matrix> {
    let (Some([from0, from1, _, from3]), Some([to0, to1, _, to3])) =
        (before.get(..4), after.get(..4))
    else {
        return Err(CoreError::Encode(
            "a PDF canvas object carries corner geometry that is not four points".to_string(),
        ));
    };
    // Each quad is its own frame: an origin and two edge vectors. The map is
    // "undo the old frame, then apply the new one".
    let source = Matrix {
        a: from1.x - from0.x,
        b: from1.y - from0.y,
        c: from3.x - from0.x,
        d: from3.y - from0.y,
        e: from0.x,
        f: from0.y,
    };
    let target = Matrix {
        a: to1.x - to0.x,
        b: to1.y - to0.y,
        c: to3.x - to0.x,
        d: to3.y - to0.y,
        e: to0.x,
        f: to0.y,
    };
    let transform = inverse(source)?.then(target);
    if [
        transform.a,
        transform.b,
        transform.c,
        transform.d,
        transform.e,
        transform.f,
    ]
    .iter()
    .any(|value| !value.is_finite())
    {
        return Err(CoreError::Encode(
            "moving that PDF object produced a transform that is not finite".to_string(),
        ));
    }
    Ok(transform)
}

fn bounds_transform(
    before: PdfCanvasBounds,
    after: PdfCanvasBounds,
    rotation_delta: f64,
) -> Result<Matrix> {
    if before.width <= 0.0 || before.height <= 0.0 {
        return Err(CoreError::Encode(
            "the source canvas object has empty geometry".to_string(),
        ));
    }
    let scale = Matrix {
        a: after.width / before.width,
        b: 0.0,
        c: 0.0,
        d: after.height / before.height,
        e: 0.0,
        f: 0.0,
    };
    let mut transform = Matrix::translate(-before.left, -before.top)
        .then(scale)
        .then(Matrix::translate(after.left, after.top));
    if rotation_delta.abs() > 0.000_001 {
        let center_x = after.left + after.width / 2.0;
        let center_y = after.top + after.height / 2.0;
        let radians = rotation_delta.to_radians();
        let rotation = Matrix {
            a: radians.cos(),
            b: radians.sin(),
            c: -radians.sin(),
            d: radians.cos(),
            e: 0.0,
            f: 0.0,
        };
        transform = transform
            .then(Matrix::translate(-center_x, -center_y))
            .then(rotation)
            .then(Matrix::translate(center_x, center_y));
    }
    Ok(transform)
}

pub(crate) fn display_matrix(page: &Page) -> Matrix {
    let crop = page.crop_box;
    let unit = page.user_unit;
    match page.rotate.rem_euclid(360) {
        90 => Matrix {
            a: 0.0,
            b: unit,
            c: unit,
            d: 0.0,
            e: -crop.y0 * unit,
            f: -crop.x0 * unit,
        },
        180 => Matrix {
            a: -unit,
            b: 0.0,
            c: 0.0,
            d: unit,
            e: crop.x1 * unit,
            f: -crop.y0 * unit,
        },
        270 => Matrix {
            a: 0.0,
            b: -unit,
            c: -unit,
            d: 0.0,
            e: crop.y1 * unit,
            f: crop.x1 * unit,
        },
        _ => Matrix {
            a: unit,
            b: 0.0,
            c: 0.0,
            d: -unit,
            e: -crop.x0 * unit,
            f: crop.y1 * unit,
        },
    }
}

fn resized_page(page: &Page, display_width: f64, display_height: f64) -> Page {
    let (user_width, user_height) = if page.rotate.rem_euclid(180) == 0 {
        (
            display_width / page.user_unit,
            display_height / page.user_unit,
        )
    } else {
        (
            display_height / page.user_unit,
            display_width / page.user_unit,
        )
    };
    let crop_box = Rect {
        x0: page.crop_box.x0,
        y0: page.crop_box.y0,
        x1: page.crop_box.x0 + user_width,
        y1: page.crop_box.y0 + user_height,
    };
    let media_box = Rect {
        x0: page.media_box.x0.min(crop_box.x0),
        y0: page.media_box.y0.min(crop_box.y0),
        x1: crop_box.x1 + (page.media_box.x1 - page.crop_box.x1).max(0.0),
        y1: crop_box.y1 + (page.media_box.y1 - page.crop_box.y1).max(0.0),
    };
    Page {
        index: page.index,
        id: page.id,
        dict: page.dict.clone(),
        media_box,
        crop_box,
        rotate: page.rotate,
        user_unit: page.user_unit,
        resources: page.resources.clone(),
    }
}

pub(crate) fn inverse(matrix: Matrix) -> Result<Matrix> {
    let determinant = matrix.a * matrix.d - matrix.b * matrix.c;
    if !determinant.is_finite() || determinant.abs() < 1e-12 {
        return Err(CoreError::Encode(
            "a PDF object uses a singular transform and cannot be moved".to_string(),
        ));
    }
    Ok(Matrix {
        a: matrix.d / determinant,
        b: -matrix.b / determinant,
        c: -matrix.c / determinant,
        d: matrix.a / determinant,
        e: (matrix.c * matrix.f - matrix.d * matrix.e) / determinant,
        f: (matrix.b * matrix.e - matrix.a * matrix.f) / determinant,
    })
}

fn wrap_graphics_transform(matrix: Matrix, statement: &[u8]) -> Vec<u8> {
    let mut out = format!(
        "q\n{} {} {} {} {} {} cm\n",
        pdf_number(matrix.a),
        pdf_number(matrix.b),
        pdf_number(matrix.c),
        pdf_number(matrix.d),
        pdf_number(matrix.e),
        pdf_number(matrix.f),
    )
    .into_bytes();
    out.extend_from_slice(statement);
    out.extend_from_slice(b"\nQ");
    out
}

fn isolate_original_content(content: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(content.len() + 5);
    out.extend_from_slice(b"q\n");
    out.extend_from_slice(content);
    if !out.ends_with(b"\n") {
        out.push(b'\n');
    }
    out.extend_from_slice(b"Q\n");
    out
}

fn validate_balanced_content(
    operations: &[super::content::Operation],
    page_index: usize,
) -> Result<()> {
    let mut graphics = 0i32;
    let mut text = 0i32;
    let mut marked = 0i32;
    for operation in operations {
        match operation.operator.as_str() {
            "q" => graphics += 1,
            "Q" => graphics -= 1,
            "BT" => text += 1,
            "ET" => text -= 1,
            "BMC" | "BDC" => marked += 1,
            "EMC" => marked -= 1,
            _ => {}
        }
        if graphics < 0 || !(0..=1).contains(&text) || marked < 0 {
            return Err(CoreError::Encode(format!(
                "page {} has an unbalanced PDF graphics program, so editing it could change unmodelled drawing state",
                page_index + 1
            )));
        }
    }
    if graphics != 0 || text != 0 || marked != 0 {
        return Err(CoreError::Encode(format!(
            "page {} has an unbalanced PDF graphics program, so editing it could change unmodelled drawing state",
            page_index + 1
        )));
    }
    Ok(())
}

/// Horizontal scale that fits embedded-font text into its box.
///
/// Mirrors `fit_text_scale` for the standard font: the canvas gives a width the
/// text has to sit inside, and squeezing is better than overflowing into the
/// neighbouring object.
fn embedded_text_scale(
    font: &EmbeddedFont,
    glyphs: &[ShapedGlyph],
    font_size: f64,
    box_width: f64,
) -> f64 {
    let natural: f64 = glyphs
        .iter()
        .map(|glyph| font.advance(glyph.glyph_id) / 1000.0 * font_size)
        .sum();
    if natural <= 0.0 || box_width <= 0.0 {
        return 100.0;
    }
    // A percentage, as `Tz` takes it and as `fit_text_scale` returns it. This
    // was a fraction, so text in an embedded font was written at `1 Tz`: one
    // hundredth of its width, a hairline, and read back perfectly while
    // drawing as nothing.
    (box_width / natural * 100.0).clamp(1.0, 10_000.0)
}

/// What one page's additions produced.
struct CanvasAdditions {
    bytes: Vec<u8>,
    needs_standard_font: bool,
    /// Standard faces other than Helvetica the additions draw with, and the
    /// resource name each is installed under.
    standard_fonts: Vec<(String, StandardFace)>,
    images: Vec<CanvasImageResource>,
    graphics_states: Vec<CanvasGraphicsState>,
}

#[allow(clippy::too_many_arguments)]
fn write_canvas_additions(
    document: &PdfDocument,
    page: &Page,
    canvas_page: &PdfCanvasPage,
    fonts: &HashMap<String, Font>,
    additions: &[&PdfCanvasElement],
    fallback_resource: &str,
    fallback_fonts: &mut Vec<(String, String)>,
    document_fonts: &mut Vec<DocumentFontUse>,
    unicode: &SaveFonts<'_>,
) -> Result<CanvasAdditions> {
    let mut out = Vec::new();
    let mut needs_standard_font = false;
    let mut standard_fonts: Vec<(String, StandardFace)> = Vec::new();
    let mut image_resources = Vec::new();
    let mut graphics_states = Vec::new();
    let mut additions = additions.to_vec();
    additions.sort_by_key(|element| element.z_index);
    for element in additions {
        let addition_start = out.len();
        match element.kind {
            PdfCanvasElementKind::Text | PdfCanvasElementKind::OcrText => {
                let visible_text = element.text.clone().unwrap_or_default();
                // Text is held in the order it was typed. A page draws glyphs
                // left to right, so a run that reads right to left goes down
                // last letter first.
                let mut emitted_text = super::bidi::visual(&visible_text).into_owned();
                // OCR separators are semantic, but whitespace has no painted
                // glyph. Emit it after the independently positioned word so
                // extraction survives reopen without fitting that advance
                // inside the word's bounding box.
                emitted_text.push_str(&element.text_suffix);
                let requested = element.font_name.as_deref();
                // `@` names a standard face rather than a resource: text a block
                // rewrite set in the face closest to a font whose subset could
                // not draw it.
                let standard = requested
                    .and_then(|name| name.strip_prefix('@'))
                    .and_then(StandardFace::from_base_font);
                // `+` names a face from the fonts the document falls back on:
                // the one the canvas measured the text with.
                let fallback = requested
                    .and_then(|name| name.strip_prefix('+'))
                    .and_then(|key| unicode.set().by_key(key));
                // `=` names one of the document's own fonts, by the key the
                // whole document knows it by: the font a paragraph was drawn
                // in, wherever the file declared it.
                let document_font = requested
                    .and_then(|name| name.strip_prefix('='))
                    .map(|key| document_font_use(document, &page.resources, document_fonts, key))
                    .transpose()?;
                let existing = if standard.is_some() || fallback.is_some() || document_font.is_some()
                {
                    None
                } else {
                    requested.and_then(|name| fonts.get(name).map(|font| (name, font)))
                };
                let font_size = element.font_size.unwrap_or(element.bounds.height).max(0.1);
                // What of the box the glyphs fill: the rest is the space set
                // after each letter and each word.
                let style = &element.text_style;
                let letters = visible_text.chars().count() as f64;
                let spaces = visible_text.chars().filter(|c| *c == ' ').count() as f64;
                let fit_width = (element.bounds.width
                    - letters * style.letter_spacing
                    - spaces * style.word_spacing)
                    .max(0.01);

                let (shown, resource, horizontal_scale) = if let Some(face) = standard {
                    let font = Font::standard(face);
                    let map = font.reverse_map();
                    let resource = if face == StandardFace::Helvetica {
                        needs_standard_font = true;
                        fallback_resource.to_string()
                    } else {
                        let name = standard_font_resource(document, &page.resources, face);
                        if !standard_fonts.iter().any(|(known, _)| *known == name) {
                            standard_fonts.push((name.clone(), face));
                        }
                        name
                    };
                    (
                        shown_string(encode_string(&font, &map, &emitted_text)?),
                        resource,
                        fit_text_scale(&font, &map, &visible_text, font_size, fit_width)?,
                    )
                } else if let Some(font) = &fallback {
                    fallback_text(
                        document,
                        page,
                        unicode,
                        fallback_fonts,
                        font,
                        &emitted_text,
                        &visible_text,
                        font_size,
                        fit_width,
                        style.letter_spacing,
                    )?
                } else if let Some(use_) = &document_font {
                    // Every character the font's own program draws, under the
                    // codes the save declares in the font for those it has not
                    // used before.
                    let map = if matches!(use_.value, Object::Reference(_)) {
                        use_.font.drawing_map()
                    } else {
                        use_.font.declared_drawing_map()
                    };
                    let undeclared: Vec<(u32, String)> = code_pieces(&map, &emitted_text)?
                        .into_iter()
                        .filter(|(code, _)| use_.font.undeclared(*code))
                        .collect();
                    unicode.declare(&use_.key, undeclared);
                    (
                        shown_string(encode_string(&use_.font, &map, &emitted_text)?),
                        use_.resource.clone(),
                        fit_text_scale(&use_.font, &map, &visible_text, font_size, fit_width)?,
                    )
                } else if let Some((resource, font)) = existing {
                    let map = font.reverse_map();
                    (
                        shown_string(encode_string(font, &map, &emitted_text)?),
                        resource.to_string(),
                        fit_text_scale(font, &map, &visible_text, font_size, fit_width)?,
                    )
                } else if Font::helvetica_win_ansi().covers(&emitted_text) {
                    needs_standard_font = true;
                    let fallback = Font::helvetica_win_ansi();
                    let map = fallback.reverse_map();
                    (
                        shown_string(encode_string(&fallback, &map, &emitted_text)?),
                        fallback_resource.to_string(),
                        fit_text_scale(&fallback, &map, &visible_text, font_size, fit_width)?,
                    )
                } else {
                    // Outside WinAnsi, and not in a face the canvas chose: text
                    // added or recognised as a whole, written as one string, so
                    // one face has to draw all of it. Writing `?` in place of
                    // what none can draw would lose exactly the text the user
                    // cannot retype.
                    let Some(font) = unicode.set().for_text(&emitted_text) else {
                        return Err(CoreError::Encode(format!(
                            "the text {visible_text:?} needs a font that covers it; the standard PDF font is Western European only and no registered or installed font has all of it, so register a font before saving"
                        )));
                    };
                    fallback_text(
                        document,
                        page,
                        unicode,
                        fallback_fonts,
                        &font,
                        &emitted_text,
                        &visible_text,
                        font_size,
                        fit_width,
                        style.letter_spacing,
                    )?
                };
                let state = element_graphics_state(
                    document,
                    page,
                    &graphics_states,
                    element,
                );
                if let Some(state) = state.clone() {
                    graphics_states.push(state);
                }
                out.extend_from_slice(&write_absolute_text(
                    page,
                    element,
                    &resource,
                    &shown,
                    horizontal_scale,
                    state.as_ref().map(|state| state.name.as_str()),
                )?);
            }
            PdfCanvasElementKind::Image if element.image.is_some() => {
                let image = element.image.as_ref().expect("kind was checked").clone();
                let name = unique_image_resource(document, page, &image_resources, element.id);
                image_resources.push(CanvasImageResource {
                    name: name.clone(),
                    image,
                });
                let state = element_graphics_state(
                    document,
                    page,
                    &graphics_states,
                    element,
                );
                if let Some(state) = state.clone() {
                    graphics_states.push(state);
                }
                write_image_drawing(
                    &mut out,
                    page,
                    element,
                    state.as_ref().map(|state| state.name.as_str()),
                    format!("{} Do", pdf_name_operand(&name)).as_bytes(),
                )?;
            }
            // Freehand strokes are written as vector paths, so they stay sharp
            // at any zoom and cost a few hundred bytes rather than a bitmap's
            // worth. The points are held normalized into the object's box, so
            // the same placement matrix an image uses puts them on the page,
            // which is what makes a drawing move and resize like everything
            // else. They are mapped here rather than by a `cm`, so the line
            // width stays the width the user asked for instead of being scaled
            // by the size of the box.
            PdfCanvasElementKind::VectorPath if element.ink.is_some() => {
                let ink = element.ink.as_ref().expect("kind was checked");
                let matrix = unit_to_canvas(page, element)?;
                let mut drawing = format!(
                    "q\n{} {} {} RG\n{} w\n1 J\n1 j\n",
                    pdf_number(ink.color.red),
                    pdf_number(ink.color.green),
                    pdf_number(ink.color.blue),
                    pdf_number(ink.width),
                );
                for stroke in &ink.strokes {
                    for (index, point) in stroke.iter().enumerate() {
                        let (x, y) = matrix.apply(point.x, point.y);
                        drawing.push_str(&format!(
                            "{} {} {}\n",
                            pdf_number(x),
                            pdf_number(y),
                            if index == 0 { "m" } else { "l" }
                        ));
                    }
                    // A tap is one point, and a path that goes nowhere paints
                    // nothing. Drawing it to itself gives the round cap
                    // something to put a dot on, which is what the dot on an
                    // "i" in a signature is.
                    if stroke.len() == 1 {
                        let (x, y) = matrix.apply(stroke[0].x, stroke[0].y);
                        drawing.push_str(&format!("{} {} l\n", pdf_number(x), pdf_number(y)));
                    }
                    drawing.push_str("S\n");
                }
                drawing.push_str("Q\n");
                out.extend_from_slice(drawing.as_bytes());
            }
            // A line a block rewrite drew with its words: an underline, a line
            // through them: is a filled shape in the words' own colour. It is
            // the only kind of path the canvas makes from points: a copied
            // path has curves this outline does not hold, and is refused below.
            PdfCanvasElementKind::VectorPath
                if element.ink.is_none()
                    && element.origin == PdfCanvasElementOrigin::User
                    && element.block_index.is_some()
                    && element.path_points.len() >= 3 =>
            {
                let fill = element
                    .path_paint
                    .as_ref()
                    .and_then(|paint| paint.fill)
                    .unwrap_or(super::canvas::PdfCanvasColor {
                        red: 0.0,
                        green: 0.0,
                        blue: 0.0,
                    });
                let to_page = inverse(display_matrix(page))?;
                let state = element_graphics_state(
                    document,
                    page,
                    &graphics_states,
                    element,
                );
                if let Some(state) = state.clone() {
                    graphics_states.push(state);
                }
                let mut drawing = format!(
                    "q\n{} {} {} rg\n",
                    pdf_number(fill.red),
                    pdf_number(fill.green),
                    pdf_number(fill.blue),
                );
                if let Some(state) = &state {
                    drawing.push_str(&format!("{} gs\n", pdf_name_operand(&state.name)));
                }
                for (index, point) in element.path_points.iter().enumerate() {
                    let (x, y) = to_page.apply(point.x, point.y);
                    drawing.push_str(&format!(
                        "{} {} {}\n",
                        pdf_number(x),
                        pdf_number(y),
                        if index == 0 { "m" } else { "l" }
                    ));
                }
                drawing.push_str("h\nf\nQ\n");
                out.extend_from_slice(drawing.as_bytes());
            }
            // An image written inline in the drawing program has no resource to
            // reference, so the copy re-emits the original `BI … EI` run under
            // a new placement. The bytes are passed through untouched: an
            // inline image carries its own format, and re-encoding a picture to
            // move it is how a copy stops looking like its original.
            PdfCanvasElementKind::Image if element.inline_image.is_some() => {
                let inline = element.inline_image.as_ref().expect("kind was checked");
                let state = element_graphics_state(
                    document,
                    page,
                    &graphics_states,
                    element,
                );
                if let Some(state) = state.clone() {
                    graphics_states.push(state);
                }
                write_image_drawing(
                    &mut out,
                    page,
                    element,
                    state.as_ref().map(|state| state.name.as_str()),
                    inline,
                )?;
            }
            PdfCanvasElementKind::Image | PdfCanvasElementKind::Form => {
                let name = element.resource_name.as_deref().ok_or_else(|| {
                    CoreError::Encode(
                        "a duplicated image or form has no PDF resource name".to_string(),
                    )
                })?;
                if document
                    .resolve_in(&page.resources, "XObject")
                    .and_then(Object::as_dict)
                    .and_then(|objects| objects.get(name))
                    .is_none()
                {
                    return Err(CoreError::Encode(format!(
                        "the page has no image or form resource /{name}"
                    )));
                }
                if element.kind == PdfCanvasElementKind::Image {
                    let state = element_graphics_state(
                        document,
                        page,
                        &graphics_states,
                        element,
                    );
                    if let Some(state) = state.clone() {
                        graphics_states.push(state);
                    }
                    write_image_drawing(
                        &mut out,
                        page,
                        element,
                        state.as_ref().map(|state| state.name.as_str()),
                        format!("{} Do", pdf_name_operand(name)).as_bytes(),
                    )?;
                } else {
                    let matrix = xobject_to_canvas(document, page, canvas_page, element, name)?;
                    out.extend_from_slice(
                        format!(
                            "q\n{} {} {} {} {} {} cm\n{} Do\nQ\n",
                            pdf_number(matrix.a),
                            pdf_number(matrix.b),
                            pdf_number(matrix.c),
                            pdf_number(matrix.d),
                            pdf_number(matrix.e),
                            pdf_number(matrix.f),
                            pdf_name_operand(name),
                        )
                        .as_bytes(),
                    );
                }
            }
            _ => {
                return Err(CoreError::Encode(
                    "that duplicated canvas object cannot be emitted independently from its original graphics state"
                        .to_string(),
                ))
            }
        }
        // Text a block rewrite set carries its frame, so the block reopens as
        // the same block with the same width instead of being guessed at again;
        // so do the scan's words a rewrite kept, written into the file's
        // searchable layer, so they reopen in the paragraph they were kept in.
        if (element.kind == PdfCanvasElementKind::Text
            && element.origin == PdfCanvasElementOrigin::User)
            || (element.kind == PdfCanvasElementKind::OcrText
                && element.origin == PdfCanvasElementOrigin::Ocr)
        {
            if let Some((tag, frame)) = element
                .block_index
                .and_then(|tag| canvas_page.text_frames.get(&tag).map(|frame| (tag, frame)))
            {
                let addition = out.split_off(addition_start);
                let breaks: Vec<String> = frame.hard_breaks.iter().map(u32::to_string).collect();
                // A block set at an angle keeps its frame in its own level
                // frame, and says how far it is turned.
                let turn = if frame.turn != 0.0 {
                    format!(" /TitanTurn {}", pdf_number(frame.turn))
                } else {
                    String::new()
                };
                out.extend_from_slice(
                    format!(
                        "/TitanTextBlock << /TitanBlock {} /TitanLine {} /TitanWord {} /TitanFrame [{} {} {} {} {}] /TitanAlign /{} /TitanBreaks [{}]{} >> BDC\n",
                        tag,
                        element.line_index.unwrap_or(0),
                        // The run's place in the order the text was typed. A
                        // line that reads right to left sits on the page in
                        // another order, and this is how it reads back as typed.
                        element.word_index.unwrap_or(0),
                        pdf_number(frame.left),
                        pdf_number(frame.baseline),
                        pdf_number(frame.width),
                        pdf_number(frame.line_height),
                        pdf_number(frame.first_line_indent),
                        frame.alignment.pdf_name(),
                        breaks.join(" "),
                        turn,
                    )
                    .as_bytes(),
                );
                out.extend_from_slice(&addition);
                out.extend_from_slice(b"EMC\n");
            }
        }
        if let Some(group_id) = element.group_id {
            let addition = out.split_off(addition_start);
            out.extend_from_slice(
                format!("/TitanGroup << /TitanGroupId {} >> BDC\n", group_id).as_bytes(),
            );
            out.extend_from_slice(&addition);
            out.extend_from_slice(b"EMC\n");
        }
        if let Some(kind) = element.decoration_kind {
            let addition = out.split_off(addition_start);
            let mut metadata = format!(
                "/TitanDecoration << /TitanKind /{} /TitanUnderlay {}",
                decoration_name(kind),
                if element.underlay { "true" } else { "false" },
            );
            if let Some(color) = element.color {
                metadata.push_str(&format!(
                    " /TitanColor [{} {} {}]",
                    pdf_number(color.red),
                    pdf_number(color.green),
                    pdf_number(color.blue),
                ));
            }
            metadata.push_str(" >> BDC\n");
            out.extend_from_slice(metadata.as_bytes());
            out.extend_from_slice(&addition);
            out.extend_from_slice(b"EMC\n");
        }
    }
    Ok(CanvasAdditions {
        bytes: out,
        needs_standard_font,
        standard_fonts,
        images: image_resources,
        graphics_states,
    })
}

fn decoration_name(kind: PdfDocumentDecorationKind) -> &'static str {
    match kind {
        PdfDocumentDecorationKind::Watermark => "Watermark",
        PdfDocumentDecorationKind::Header => "Header",
        PdfDocumentDecorationKind::Footer => "Footer",
        PdfDocumentDecorationKind::PageNumber => "PageNumber",
        PdfDocumentDecorationKind::BatesNumber => "BatesNumber",
        PdfDocumentDecorationKind::Background => "Background",
        PdfDocumentDecorationKind::OcrLayer => "OcrLayer",
    }
}

fn element_graphics_state(
    document: &PdfDocument,
    page: &Page,
    pending: &[CanvasGraphicsState],
    element: &PdfCanvasElement,
) -> Option<CanvasGraphicsState> {
    if element.opacity == 1.0 && element.blend_mode == PdfCanvasBlendMode::Normal {
        return None;
    }
    Some(CanvasGraphicsState {
        name: unique_graphics_state_resource(document, page, pending, element.id),
        opacity: element.opacity,
        blend_mode: element.blend_mode,
    })
}

fn unique_graphics_state_resource(
    document: &PdfDocument,
    page: &Page,
    pending: &[CanvasGraphicsState],
    element_id: u32,
) -> String {
    let existing = document
        .resolve_in(&page.resources, "ExtGState")
        .and_then(Object::as_dict);
    for suffix in 0u32..=u32::MAX {
        let candidate = if suffix == 0 {
            format!("TitanImageGS{element_id}")
        } else {
            format!("TitanImageGS{element_id}_{suffix}")
        };
        if existing.is_none_or(|items| !items.contains(&candidate))
            && pending.iter().all(|state| state.name != candidate)
        {
            return candidate;
        }
    }
    unreachable!("u32 graphics-state resource names cannot all exist on one page")
}

/// Draw one independently isolated image.
///
/// The source crop is fitted to the element's real quad, then clipped in page
/// space. The metadata wrapper is intentionally redundant with the clip: a
/// reader draws the clip, while Titan uses the normalized values on reopen to
/// recover the *visible* selection rather than the hidden full-image bounds.
fn write_image_drawing(
    out: &mut Vec<u8>,
    page: &Page,
    element: &PdfCanvasElement,
    graphics_state: Option<&str>,
    statement: &[u8],
) -> Result<()> {
    let carries_metadata = element.image_crop.is_some() || element.image_mask.is_some();
    if carries_metadata {
        let mut metadata = String::from("/TitanImage <<");
        if let Some(crop) = element.image_crop {
            metadata.push_str(&format!(
                " /TitanCrop [{} {} {} {}]",
                pdf_number(crop.left),
                pdf_number(crop.top),
                pdf_number(crop.width),
                pdf_number(crop.height),
            ));
        }
        if let Some(mask) = element.image_mask {
            metadata.push_str(&format!(" /TitanMask /{}", image_mask_name(mask)));
        }
        metadata.push_str(" >> BDC\n");
        out.extend_from_slice(metadata.as_bytes());
    }

    out.extend_from_slice(b"q\n");
    if element.image_crop.is_some() || element.image_mask.is_some() {
        out.extend_from_slice(image_clip_path(page, element)?.as_bytes());
    }
    if let Some(name) = graphics_state {
        out.extend_from_slice(format!("{} gs\n", pdf_name_operand(name)).as_bytes());
    }
    let matrix = image_to_canvas(page, element)?;
    out.extend_from_slice(
        format!(
            "{} {} {} {} {} {} cm\n",
            pdf_number(matrix.a),
            pdf_number(matrix.b),
            pdf_number(matrix.c),
            pdf_number(matrix.d),
            pdf_number(matrix.e),
            pdf_number(matrix.f),
        )
        .as_bytes(),
    );
    out.extend_from_slice(statement);
    if !statement.ends_with(b"\n") {
        out.push(b'\n');
    }
    out.extend_from_slice(b"Q\n");
    if carries_metadata {
        out.extend_from_slice(b"EMC\n");
    }
    Ok(())
}

fn image_to_canvas(page: &Page, element: &PdfCanvasElement) -> Result<Matrix> {
    let source = element.image_crop.map_or(
        Rect {
            x0: 0.0,
            y0: 0.0,
            x1: 1.0,
            y1: 1.0,
        },
        |crop| Rect {
            x0: crop.left,
            y0: 1.0 - crop.top - crop.height,
            x1: crop.left + crop.width,
            y1: 1.0 - crop.top,
        },
    );
    let placement = rect_to_canvas(page, element, source)?;

    // A phone writes the sensor's own pixels and a tag saying which way up the
    // camera was held. Re-encoding the pixels to match would throw away JPEG
    // quality for nothing, so the tag is carried to here and the page draws
    // the picture through it: the image's own square is turned upright first,
    // then placed. Without this a photo taken in portrait is drawn on its side.
    //
    // Only a picture this engine decoded carries one. An image already in the
    // document had its orientation settled by whoever wrote it, and turning it
    // again would be turning it twice.
    let Some(image) = element.image.as_ref() else {
        return Ok(placement);
    };
    if image.orientation.is_upright() {
        return Ok(placement);
    }
    let [a, b, c, d, e, f] = image.orientation.matrix();
    Ok(Matrix { a, b, c, d, e, f }.then(placement))
}

fn image_mask_name(mask: PdfCanvasImageMask) -> &'static str {
    match mask {
        PdfCanvasImageMask::Rectangle => "Rectangle",
        PdfCanvasImageMask::RoundedRectangle => "RoundedRectangle",
        PdfCanvasImageMask::Ellipse => "Ellipse",
    }
}

fn image_clip_path(page: &Page, element: &PdfCanvasElement) -> Result<String> {
    let matrix = unit_to_canvas(page, element)?;
    let mask = element.image_mask.unwrap_or(PdfCanvasImageMask::Rectangle);
    let mut path = String::new();
    let point = |x: f64, y: f64| matrix.apply(x, y);
    let move_to = |path: &mut String, x: f64, y: f64| {
        let (x, y) = point(x, y);
        path.push_str(&format!("{} {} m\n", pdf_number(x), pdf_number(y)));
    };
    let line_to = |path: &mut String, x: f64, y: f64| {
        let (x, y) = point(x, y);
        path.push_str(&format!("{} {} l\n", pdf_number(x), pdf_number(y)));
    };
    let curve_to = |path: &mut String, a: (f64, f64), b: (f64, f64), c: (f64, f64)| {
        let a = point(a.0, a.1);
        let b = point(b.0, b.1);
        let c = point(c.0, c.1);
        path.push_str(&format!(
            "{} {} {} {} {} {} c\n",
            pdf_number(a.0),
            pdf_number(a.1),
            pdf_number(b.0),
            pdf_number(b.1),
            pdf_number(c.0),
            pdf_number(c.1),
        ));
    };

    match mask {
        PdfCanvasImageMask::Rectangle => {
            move_to(&mut path, 0.0, 0.0);
            line_to(&mut path, 1.0, 0.0);
            line_to(&mut path, 1.0, 1.0);
            line_to(&mut path, 0.0, 1.0);
        }
        PdfCanvasImageMask::RoundedRectangle => {
            const RADIUS: f64 = 0.12;
            const KAPPA: f64 = 0.552_284_749_830_793_6;
            let control = RADIUS * KAPPA;
            move_to(&mut path, RADIUS, 0.0);
            line_to(&mut path, 1.0 - RADIUS, 0.0);
            curve_to(
                &mut path,
                (1.0 - RADIUS + control, 0.0),
                (1.0, RADIUS - control),
                (1.0, RADIUS),
            );
            line_to(&mut path, 1.0, 1.0 - RADIUS);
            curve_to(
                &mut path,
                (1.0, 1.0 - RADIUS + control),
                (1.0 - RADIUS + control, 1.0),
                (1.0 - RADIUS, 1.0),
            );
            line_to(&mut path, RADIUS, 1.0);
            curve_to(
                &mut path,
                (RADIUS - control, 1.0),
                (0.0, 1.0 - RADIUS + control),
                (0.0, 1.0 - RADIUS),
            );
            line_to(&mut path, 0.0, RADIUS);
            curve_to(
                &mut path,
                (0.0, RADIUS - control),
                (RADIUS - control, 0.0),
                (RADIUS, 0.0),
            );
        }
        PdfCanvasImageMask::Ellipse => {
            const KAPPA: f64 = 0.552_284_749_830_793_6;
            let control = 0.5 * KAPPA;
            move_to(&mut path, 1.0, 0.5);
            curve_to(
                &mut path,
                (1.0, 0.5 + control),
                (0.5 + control, 1.0),
                (0.5, 1.0),
            );
            curve_to(
                &mut path,
                (0.5 - control, 1.0),
                (0.0, 0.5 + control),
                (0.0, 0.5),
            );
            curve_to(
                &mut path,
                (0.0, 0.5 - control),
                (0.5 - control, 0.0),
                (0.5, 0.0),
            );
            curve_to(
                &mut path,
                (0.5 + control, 0.0),
                (1.0, 0.5 - control),
                (1.0, 0.5),
            );
        }
    }
    path.push_str("h\nW n\n");
    Ok(path)
}

fn write_absolute_text(
    page: &Page,
    element: &PdfCanvasElement,
    resource: &str,
    shown: &[u8],
    horizontal_scale: f64,
    graphics_state: Option<&str>,
) -> Result<Vec<u8>> {
    let font_size = element.font_size.unwrap_or(element.bounds.height).max(0.1);
    let pdf_font_size = font_size / page.user_unit;
    let baseline = (
        element.bounds.left,
        element.bounds.top + element.bounds.height * 0.78,
    );
    let angle = element.rotation_degrees.to_radians();
    let direction = (angle.cos(), angle.sin());
    // A faked italic is a sheared text matrix, not a font. Re-emitting the
    // shear is what keeps a rewritten sentence leaning exactly as it did.
    let skew = if element.skew.is_finite() {
        element.skew.clamp(-2.0, 2.0)
    } else {
        0.0
    };
    let display = display_matrix(page);
    let display_inverse = inverse(display)?;
    let start = display_inverse.apply(baseline.0, baseline.1);
    let end = display_inverse.apply(baseline.0 + direction.0, baseline.1 + direction.1);
    let dx = end.0 - start.0;
    let dy = end.1 - start.1;
    let length = dx.hypot(dy).max(1e-12);
    let (a, b) = (dx / length, dy / length);
    let color = element.color.unwrap_or(super::canvas::PdfCanvasColor {
        red: 0.0,
        green: 0.0,
        blue: 0.0,
    });
    // A run drawn heavier than its face is stroked round its fill, in the
    // fill's colour, with round joins so its corners keep the face's shape.
    let embolden = if element.invisible || !element.embolden.is_finite() {
        0.0
    } else {
        element.embolden.max(0.0) / page.user_unit
    };
    let (red, green, blue) = (
        pdf_number(color.red),
        pdf_number(color.green),
        pdf_number(color.blue),
    );
    // An outline in a colour of its own: outlined type, or type filled one
    // colour and edged in another. Clipping modes draw as their plain forms;
    // a run on its own clips nothing after it.
    let style = &element.text_style;
    let outline = match style.render_mode % 4 {
        mode @ (1 | 2) if !element.invisible && embolden <= 0.0 => {
            style.stroke_color.map(|stroke| (mode, stroke))
        }
        _ => None,
    };
    let mut out = if embolden > 0.0 {
        format!(
            "q\n{red} {green} {blue} rg\n{red} {green} {blue} RG\n{} w\n1 j\n",
            pdf_number(embolden)
        )
    } else if let Some((_, stroke)) = outline {
        format!(
            "q\n{red} {green} {blue} rg\n{} {} {} RG\n{} w\n",
            pdf_number(stroke.red),
            pdf_number(stroke.green),
            pdf_number(stroke.blue),
            pdf_number(style.stroke_width.max(0.0) / page.user_unit),
        )
    } else {
        format!("q\n{red} {green} {blue} rg\n0 G\n")
    }
    .into_bytes();
    if let Some(graphics_state) = graphics_state {
        out.extend_from_slice(format!("{} gs\n", pdf_name_operand(graphics_state)).as_bytes());
    }
    // `Tc` and `Tw` are in unscaled text space: `Tz` scales them with the
    // glyphs, so they are divided by it to add exactly the page's spacing.
    let scale = (horizontal_scale / 100.0).max(0.0001);
    let spacing = |points: f64| {
        if points.is_finite() {
            points / page.user_unit / scale
        } else {
            0.0
        }
    };
    out.extend_from_slice(
        format!(
            "BT\n{} {} Tf\n{} Tc\n{} Tw\n{} Tz\n0 Ts\n{} Tr\n{} {} {} {} {} {} Tm\n",
            pdf_name_operand(resource),
            pdf_number(pdf_font_size),
            pdf_number(spacing(style.letter_spacing)),
            pdf_number(spacing(style.word_spacing)),
            pdf_number(horizontal_scale),
            if element.invisible {
                3
            } else if embolden > 0.0 {
                2
            } else if let Some((mode, _)) = outline {
                mode
            } else {
                0
            },
            pdf_number(a),
            pdf_number(b),
            pdf_number(skew * a - b),
            pdf_number(skew * b + a),
            pdf_number(start.0),
            pdf_number(start.1),
        )
        .as_bytes(),
    );
    out.extend_from_slice(shown);
    out.extend_from_slice(b"\nET\nQ\n");
    Ok(out)
}

/// A string operand shown as it is: `<…> Tj`.
fn shown_string(mut operand: Vec<u8>) -> Vec<u8> {
    operand.extend_from_slice(b" Tj");
    operand
}

fn fit_text_scale(
    font: &Font,
    map: &HashMap<String, u32>,
    text: &str,
    font_size: f64,
    target_width: f64,
) -> Result<f64> {
    if text.is_empty() {
        return Ok(100.0);
    }
    let characters: Vec<char> = text.chars().collect();
    let mut index = 0usize;
    let mut glyph_width = 0.0;
    while index < characters.len() {
        let mut matched = None;
        for length in (1..=4.min(characters.len() - index)).rev() {
            let candidate: String = characters[index..index + length].iter().collect();
            if let Some(code) = map.get(&candidate) {
                matched = Some((*code, length));
                break;
            }
        }
        let Some((code, length)) = matched else {
            return Err(CoreError::Encode(format!(
                "the selected PDF font has no glyph for {:?}",
                characters[index]
            )));
        };
        glyph_width += font.drawing_width(code) / 1000.0 * font_size;
        index += length;
    }
    if glyph_width <= 0.0 {
        return Ok(100.0);
    }
    Ok((target_width / glyph_width * 100.0).clamp(1.0, 10_000.0))
}

fn unit_to_canvas(page: &Page, element: &PdfCanvasElement) -> Result<Matrix> {
    rect_to_canvas(
        page,
        element,
        Rect {
            x0: 0.0,
            y0: 0.0,
            x1: 1.0,
            y1: 1.0,
        },
    )
}

fn xobject_to_canvas(
    document: &PdfDocument,
    page: &Page,
    _canvas_page: &PdfCanvasPage,
    element: &PdfCanvasElement,
    name: &str,
) -> Result<Matrix> {
    let dict = document
        .resolve_in(&page.resources, "XObject")
        .and_then(Object::as_dict)
        .and_then(|objects| objects.get(name))
        .map(|value| document.resolve(value))
        .and_then(Object::as_dict)
        .ok_or_else(|| CoreError::Encode(format!("the page has no XObject resource /{name}")))?;
    if dict.get("Subtype").and_then(Object::as_name) != Some("Form") {
        return unit_to_canvas(page, element);
    }
    let bbox = dict
        .get("BBox")
        .and_then(|value| rect_from_pdf_object(document, value))
        .ok_or_else(|| CoreError::Encode(format!("form /{name} has no usable /BBox")))?;
    let form_matrix = dict
        .get("Matrix")
        .and_then(|value| matrix_from_pdf_object(document, value))
        .unwrap_or(Matrix::IDENTITY);
    let desired = rect_to_canvas(page, element, bbox)?;
    Ok(inverse(form_matrix)?.then(desired))
}

fn rect_to_canvas(page: &Page, element: &PdfCanvasElement, source: Rect) -> Result<Matrix> {
    if source.width().abs() < 1e-12 || source.height().abs() < 1e-12 {
        return Err(CoreError::Encode(
            "a PDF XObject has an empty source rectangle".to_string(),
        ));
    }
    let display_inverse = inverse(display_matrix(page))?;
    // The object's corners, preferring the ones discovery recorded. A bounding
    // box plus an angle cannot express shear, so an object read from the file
    // keeps its real quad and is placed from that; anything Titan created
    // itself is a rotated box and its quad is derived.
    let quad = canvas_quad(element)?;
    // `[0]` is the source rectangle's origin corner, `[1]` lies along its x
    // axis and `[3]` along its y axis. Source y points up while display y
    // points down, so `[0]` is the box's *bottom* left on screen; taking the
    // top corners instead writes a matrix with a negative vertical scale, which
    // mirrors every placed image while leaving its bounding box exactly right.
    let u0 = display_inverse.apply(quad[0].x, quad[0].y);
    let u1 = display_inverse.apply(quad[1].x, quad[1].y);
    let u3 = display_inverse.apply(quad[3].x, quad[3].y);
    let a = (u1.0 - u0.0) / source.width();
    let b = (u1.1 - u0.1) / source.width();
    let c = (u3.0 - u0.0) / source.height();
    let d = (u3.1 - u0.1) / source.height();
    Ok(Matrix {
        a,
        b,
        c,
        d,
        e: u0.0 - source.x0 * a - source.y0 * c,
        f: u0.1 - source.x0 * b - source.y0 * d,
    })
}

/// The four display-space corners to place an object at.
fn canvas_quad(element: &PdfCanvasElement) -> Result<Vec<PdfCanvasPoint>> {
    if let Some(quad) = element.source_quad.as_ref() {
        if quad.len() == 4
            && quad
                .iter()
                .all(|point| point.x.is_finite() && point.y.is_finite())
        {
            return Ok(quad.clone());
        }
        return Err(CoreError::Encode(
            "a PDF canvas object carries corner geometry that is not four finite points"
                .to_string(),
        ));
    }
    Ok(quad_from_bounds(element.bounds, element.rotation_degrees))
}

/// The standard-14 fallback Titan draws new canvas text through.
///
/// One definition, used both to *install* the resource and to recognise an
/// already-installed one. Two copies of this would drift and the recognition
/// would silently stop matching, which is exactly the bug it exists to prevent.
fn canvas_font_dictionary() -> Dictionary {
    let mut font = Dictionary::new();
    font.set("Type", Object::Name("Font".to_string()));
    font.set("Subtype", Object::Name("Type1".to_string()));
    font.set("BaseFont", Object::Name("Helvetica".to_string()));
    font.set("Encoding", Object::Name("WinAnsiEncoding".to_string()));
    font.set("FirstChar", Object::Integer(32));
    font.set("LastChar", Object::Integer(255));
    font.set(
        "Widths",
        Object::Array(
            (32u32..=255)
                .map(|code| Object::Real(Font::helvetica_width(code)))
                .collect(),
        ),
    );
    font
}

fn unique_canvas_font_resource(document: &PdfDocument, resources: &Dictionary) -> String {
    // Reuse before minting. See `existing_font_resource`.
    existing_font_resource(
        document,
        resources,
        "TitanCanvas",
        &canvas_font_dictionary(),
    )
    .unwrap_or_else(|| unique_font_resource(document, resources, "TitanCanvas"))
}

/// The name of an already-installed Titan font resource identical to `wanted`.
///
/// # Why this matters more than it looks
///
/// Without it, every appended text object minted a *fresh* resource:
/// `TitanCanvas`, `TitanCanvas1`, `TitanCanvas2`, …, each carrying its own
/// inline 224-entry `/Widths` array of about a kilobyte, all byte-identical.
/// The page's `/Resources` is rewritten in full on every incremental save, so
/// the cost was paid again by every later edit: **that**, not the uncompressed
/// content stream, was the dominant term in a fixture growing from 2,948 bytes
/// to 387,997 over 25 small edits.
///
/// Only Titan's own resources are candidates. A document's own `/F1` might
/// happen to be an identical Helvetica, and reusing it would save a little
/// more, but it would also mean an edit quietly depending on a resource the
/// file owns and may change, to save a kilobyte. Not worth it.
fn existing_font_resource(
    document: &PdfDocument,
    resources: &Dictionary,
    base: &str,
    wanted: &Dictionary,
) -> Option<String> {
    let fonts = document
        .resolve_in(resources, "Font")
        .and_then(Object::as_dict)?;
    fonts.iter().find_map(|(name, value)| {
        // `dictionaries_equivalent` rather than `==`: the copy in the file has
        // been through the writer and the parser, which turns every whole-number
        // `/Widths` entry from a `Real` into an `Integer`. Comparing variants
        // would never match and the deduplication would silently do nothing.
        let same = document
            .resolve(value)
            .as_dict()
            .is_some_and(|found| dictionaries_equivalent(found, wanted));
        (name.starts_with(base) && same).then(|| name.to_string())
    })
}

/// The resource name a page's content gives a fallback face, chosen the first
/// time the page draws with it.
///
/// Distinct from the page's own fonts, and from the names its other fallback
/// faces were given: a page can draw through several at once: an amount in
/// one face, a name in another, a line in a third script.
fn fallback_font_resource(
    document: &PdfDocument,
    resources: &Dictionary,
    taken: &mut Vec<(String, String)>,
    key: &str,
) -> String {
    if let Some((_, name)) = taken.iter().find(|(known, _)| known == key) {
        return name.clone();
    }
    let fonts = document
        .resolve_in(resources, "Font")
        .and_then(Object::as_dict);
    let name = (0u32..=u32::MAX)
        .map(|suffix| {
            if suffix == 0 {
                "TitanUnicode".to_string()
            } else {
                format!("TitanUnicode{suffix}")
            }
        })
        .find(|candidate| {
            fonts.is_none_or(|fonts| !fonts.contains(candidate))
                && taken.iter().all(|(_, name)| name != candidate)
        })
        .expect("a page cannot hold every possible resource name");
    taken.push((key.to_string(), name.clone()));
    name
}

/// The object a face's subset was written as.
///
/// Every face a page or mark names was drawn with during the same save, so a
/// miss here is a writer bug rather than something wrong with the document.
fn fallback_font_id(ids: &HashMap<String, ObjectId>, key: &str) -> Result<ObjectId> {
    ids.get(key).copied().ok_or_else(|| {
        CoreError::Encode(format!(
            "internal error: the font {key} was named on a page but never written"
        ))
    })
}

/// Encode text for a face the document falls back on, and name the face on
/// the page.
#[allow(clippy::too_many_arguments)]
fn fallback_text(
    document: &PdfDocument,
    page: &Page,
    unicode: &SaveFonts<'_>,
    fallback_fonts: &mut Vec<(String, String)>,
    font: &std::sync::Arc<EmbeddedFont>,
    emitted_text: &str,
    visible_text: &str,
    font_size: f64,
    box_width: f64,
    letter_spacing: f64,
) -> Result<(Vec<u8>, String, f64)> {
    let resource = fallback_font_resource(document, &page.resources, fallback_fonts, &font.key());
    // Drawn with the face's own shaping rules: joined letters, conjuncts,
    // ligatures: in the order the page shows them. Shaping works on the text
    // as typed and puts it in reading order itself.
    if let Some(run) = super::shape::shape(font, visible_text)
        .filter(|run| run.glyphs.iter().all(|glyph| glyph.glyph.glyph_id != 0))
    {
        let natural = run.width / 1000.0 * font_size;
        let shown = super::bidi::visual(visible_text);
        // Recognition's trailing space, which is text but no shape.
        let suffix = emitted_text
            .strip_prefix(shown.as_ref())
            .unwrap_or_default();
        let scale = if natural <= 0.0 || box_width <= 0.0 {
            100.0
        } else {
            (box_width / natural * 100.0).clamp(1.0, 10_000.0)
        };
        let tail = font.map_text(suffix)?;
        // Letter spacing is added after every glyph a viewer draws, marks
        // included, in thousandths of the scaled em the placements are in.
        let tracking = letter_spacing / (scale / 100.0) / font_size.max(0.01) * 1000.0;
        let shown = placed_show(
            unicode,
            font,
            &run.glyphs,
            &tail,
            font_size / page.user_unit,
            tracking,
        );
        return Ok((shown, resource, scale));
    }
    // A face shaping cannot load draws a character at a time.
    let glyphs = font.map_text(emitted_text)?;
    let scale = embedded_text_scale(font, &font.map_text(visible_text)?, font_size, box_width);
    Ok((shown_string(unicode.encode(font, &glyphs)), resource, scale))
}

/// Show shaped glyphs where shaping placed them.
///
/// A viewer sets each glyph where the last one's advance left the pen. That is
/// where most glyphs go; the ones that go elsewhere are what shaping is for. A
/// mark sits over its base, and over a capital higher than over a small letter:
/// shown at the pen, the grave of a Yoruba Ọ̀ sat at the height of a small
/// letter, inside the top of the O, and the letter read as a plain Ọ. A pair
/// the face kerns sits closer than its advances. So a glyph off the pen is
/// moved there first: across with an adjustment inside `TJ`, up or down with
/// a text rise. A run with every glyph on the pen is one plain string, as
/// before.
///
/// Positions are in thousandths of an em from the start of the run, `y`
/// upwards; `font_size` is the size in text space, which a rise is given in;
/// `tracking` is the letter spacing a viewer adds after each glyph, in the
/// same thousandths.
fn placed_show(
    unicode: &SaveFonts<'_>,
    font: &std::sync::Arc<EmbeddedFont>,
    placed: &[super::shape::PlacedGlyph],
    tail: &[ShapedGlyph],
    font_size: f64,
    tracking: f64,
) -> Vec<u8> {
    // Half a thousandth of an em is below anything a viewer can show.
    const NEAR: f64 = 0.5;
    let mut pen = 0.0;
    let on_pen = placed.iter().all(|glyph| {
        let here = (glyph.x - pen).abs() <= NEAR && glyph.y.abs() <= NEAR;
        pen = glyph.x + font.advance(glyph.glyph.glyph_id) + tracking;
        here
    });
    if on_pen {
        let mut glyphs: Vec<ShapedGlyph> = placed.iter().map(|glyph| glyph.glyph.clone()).collect();
        glyphs.extend(tail.iter().cloned());
        return shown_string(unicode.encode(font, &glyphs));
    }

    let mut out: Vec<u8> = Vec::new();
    let mut array: Vec<u8> = Vec::new();
    let mut together: Vec<ShapedGlyph> = Vec::new();
    let mut pen = 0.0;
    let mut rise = 0.0;
    let flush_string = |array: &mut Vec<u8>, together: &mut Vec<ShapedGlyph>| {
        if !together.is_empty() {
            array.extend_from_slice(&unicode.encode(font, together));
            together.clear();
        }
    };
    let flush_array = |out: &mut Vec<u8>, array: &mut Vec<u8>| {
        if !array.is_empty() {
            out.push(b'[');
            out.extend_from_slice(array);
            out.extend_from_slice(b"] TJ\n");
            array.clear();
        }
    };
    for glyph in placed {
        if (glyph.y - rise).abs() > NEAR {
            flush_string(&mut array, &mut together);
            flush_array(&mut out, &mut array);
            rise = glyph.y;
            out.extend_from_slice(
                format!("{} Ts\n", pdf_number(rise / 1000.0 * font_size)).as_bytes(),
            );
        }
        let across = glyph.x - pen;
        if across.abs() > NEAR {
            flush_string(&mut array, &mut together);
            // Inside `TJ` a number moves the pen left by that many thousandths.
            array.extend_from_slice(format!(" {} ", pdf_number(-across)).as_bytes());
        }
        together.push(glyph.glyph.clone());
        pen = glyph.x + font.advance(glyph.glyph.glyph_id) + tracking;
    }
    flush_string(&mut array, &mut together);
    flush_array(&mut out, &mut array);
    if rise.abs() > NEAR {
        out.extend_from_slice(b"0 Ts\n");
    }
    if !tail.is_empty() {
        out.extend_from_slice(&shown_string(unicode.encode(font, tail)));
    }
    out
}

fn unique_font_resource(document: &PdfDocument, resources: &Dictionary, base: &str) -> String {
    let fonts = document
        .resolve_in(resources, "Font")
        .and_then(Object::as_dict);
    for suffix in 0u32..=u32::MAX {
        let candidate = if suffix == 0 {
            base.to_string()
        } else {
            format!("{base}{suffix}")
        };
        if fonts.is_none_or(|fonts| !fonts.contains(&candidate)) {
            return candidate;
        }
    }
    unreachable!("u32 resource names cannot all exist in one PDF dictionary")
}

fn install_canvas_font(
    document: &PdfDocument,
    page_dict: &mut Dictionary,
    inherited: &Dictionary,
    resource_name: &str,
) {
    install_standard_font(
        document,
        page_dict,
        inherited,
        resource_name,
        StandardFace::Helvetica,
    );
}

/// The font dictionary for a standard face, with the widths every viewer lays
/// it out with.
///
/// Helvetica is the canvas dictionary itself, so text written before the other
/// faces existed still finds and reuses its resource.
fn standard_font_dictionary(face: StandardFace) -> Dictionary {
    if face == StandardFace::Helvetica {
        return canvas_font_dictionary();
    }
    let mut font = Dictionary::new();
    font.set("Type", Object::Name("Font".to_string()));
    font.set("Subtype", Object::Name("Type1".to_string()));
    font.set("BaseFont", Object::Name(face.base_font().to_string()));
    font.set("Encoding", Object::Name("WinAnsiEncoding".to_string()));
    font.set("FirstChar", Object::Integer(32));
    font.set("LastChar", Object::Integer(255));
    font.set(
        "Widths",
        Object::Array(
            (32u32..=255)
                .map(|code| Object::Real(face.width(code)))
                .collect(),
        ),
    );
    font
}

/// The resource name a standard face goes under on this page: its existing
/// Titan resource when one is already installed, a fresh name otherwise.
fn standard_font_resource(
    document: &PdfDocument,
    resources: &Dictionary,
    face: StandardFace,
) -> String {
    let stem = face.resource_stem();
    existing_font_resource(document, resources, stem, &standard_font_dictionary(face))
        .unwrap_or_else(|| unique_font_resource(document, resources, stem))
}

fn install_standard_font(
    document: &PdfDocument,
    page_dict: &mut Dictionary,
    inherited: &Dictionary,
    resource_name: &str,
    face: StandardFace,
) {
    let mut resources = page_dict
        .get("Resources")
        .map(|value| document.resolve(value))
        .and_then(Object::as_dict)
        .cloned()
        .unwrap_or_else(|| inherited.clone());
    let mut fonts = resources
        .get("Font")
        .map(|value| document.resolve(value))
        .and_then(Object::as_dict)
        .cloned()
        .unwrap_or_default();
    // Setting an existing name to an identical dictionary is a no-op, which is
    // what makes reusing one safe here rather than needing a second path.
    fonts.set(
        resource_name,
        Object::Dictionary(standard_font_dictionary(face)),
    );
    resources.set("Font", Object::Dictionary(fonts));
    page_dict.set("Resources", Object::Dictionary(resources));
}

/// Rewrite the catalog with a raised `/Version`, keeping every other key.
///
/// The whole dictionary is copied rather than rebuilt, so `/Names`, `/Outlines`,
/// `/AcroForm` and everything else Titan does not model survive into the new
/// revision: the newest catalog is the one a reader uses, so a key dropped
/// here is gone from the document even though the bytes above are untouched.
fn raise_catalog_version(document: &PdfDocument, version: (u8, u8)) -> Result<(ObjectId, Object)> {
    let catalog_id = document
        .trailer
        .get("Root")
        .and_then(Object::as_reference)
        .ok_or_else(|| {
            CoreError::Encode(
                "this PDF's catalogue is not an indirect object, so its version cannot be raised for the transparency this image needs"
                    .to_string(),
            )
        })?;
    let mut catalog = document
        .catalog()
        .cloned()
        .ok_or_else(|| CoreError::Encode("this PDF has no document catalogue".to_string()))?;
    catalog.set(
        "Version",
        Object::Name(format!("{}.{}", version.0, version.1)),
    );
    Ok((catalog_id, Object::Dictionary(catalog)))
}

/// A font of the document's own that new text on a page is drawn with, and
/// the name the page's content gives it.
#[derive(Debug, Clone)]
struct DocumentFontUse {
    key: String,
    resource: String,
    /// What the page's `/Font` entry holds: a reference to the font's own
    /// object, or a copy of a dictionary a form wrote straight into its
    /// resources.
    value: Object,
    font: Font,
}

/// The document font a [`super::text::font_key`] names: what a page's
/// resources hold to draw with it, and the font itself, loaded for encoding.
fn document_font(document: &PdfDocument, key: &str) -> Result<(Object, Font)> {
    let missing = || {
        CoreError::Encode(format!(
            "the document font {key} that new text is set in is no longer in the file"
        ))
    };
    let (owner, name) = super::text::parse_font_key(key).ok_or_else(missing)?;
    match name {
        None => {
            let value = Object::Reference(owner);
            let dict = document.resolve(&value).as_dict().ok_or_else(missing)?;
            let font = Font::load(document, dict, "");
            Ok((value, font))
        }
        Some(name) => {
            // The owner is a form, whose resources are its own, or a page,
            // whose resources may be inherited from the tree above it.
            let resources = match super::page::pages(document)
                .into_iter()
                .find(|page| page.id == Some(owner))
            {
                Some(page) => page.resources,
                None => document
                    .resolve(&Object::Reference(owner))
                    .as_dict()
                    .and_then(|owner| document.resolve_in(owner, "Resources"))
                    .and_then(Object::as_dict)
                    .cloned()
                    .ok_or_else(missing)?,
            };
            let dict = document
                .resolve_in(&resources, "Font")
                .and_then(Object::as_dict)
                .and_then(|fonts| fonts.get(name))
                .and_then(|entry| document.resolve(entry).as_dict())
                .cloned()
                .ok_or_else(missing)?;
            let font = Font::load(document, &dict, name);
            Ok((Object::Dictionary(dict), font))
        }
    }
}

/// The name a page's content draws a document font by: the name the page
/// already gives that very font, or a new one.
fn document_font_use(
    document: &PdfDocument,
    resources: &Dictionary,
    taken: &mut Vec<DocumentFontUse>,
    key: &str,
) -> Result<DocumentFontUse> {
    if let Some(known) = taken.iter().find(|known| known.key == key) {
        return Ok(known.clone());
    }
    let (value, font) = document_font(document, key)?;
    let fonts = document
        .resolve_in(resources, "Font")
        .and_then(Object::as_dict);
    let existing = match &value {
        Object::Reference(id) => fonts.and_then(|fonts| {
            fonts
                .iter()
                .find(|(_, entry)| entry.as_reference() == Some(*id))
                .map(|(name, _)| name.to_string())
        }),
        _ => None,
    };
    let resource = existing.unwrap_or_else(|| {
        (0u32..=u32::MAX)
            .map(|suffix| {
                if suffix == 0 {
                    "TitanDoc".to_string()
                } else {
                    format!("TitanDoc{suffix}")
                }
            })
            .find(|candidate| {
                fonts.is_none_or(|fonts| !fonts.contains(candidate))
                    && taken.iter().all(|known| known.resource != *candidate)
            })
            .expect("a page cannot hold every possible resource name")
    });
    let use_ = DocumentFontUse {
        key: key.to_string(),
        resource,
        value,
        font,
    };
    taken.push(use_.clone());
    Ok(use_)
}

/// Point a page's resources at the document fonts its new text draws with.
fn install_document_fonts(
    document: &PdfDocument,
    page_dict: &mut Dictionary,
    inherited: &Dictionary,
    uses: &[DocumentFontUse],
) {
    if uses.is_empty() {
        return;
    }
    let mut resources = page_dict
        .get("Resources")
        .map(|value| document.resolve(value))
        .and_then(Object::as_dict)
        .cloned()
        .unwrap_or_else(|| inherited.clone());
    let mut fonts = resources
        .get("Font")
        .map(|value| document.resolve(value))
        .and_then(Object::as_dict)
        .cloned()
        .unwrap_or_default();
    for use_ in uses {
        fonts.set(&use_.resource, use_.value.clone());
    }
    resources.set("Font", Object::Dictionary(fonts));
    page_dict.set("Resources", Object::Dictionary(resources));
}

/// Point a page's resource dictionary at an already-written font object.
///
/// Seeds from the effective resources for the same reason image installation
/// does: a page that inherits its fonts has no local dictionary to extend, and
/// building one from nothing would hide everything it used to inherit.
fn install_font_reference(
    document: &PdfDocument,
    page_dict: &mut Dictionary,
    inherited: &Dictionary,
    resource_name: &str,
    font_id: ObjectId,
) {
    let mut resources = page_dict
        .get("Resources")
        .map(|value| document.resolve(value))
        .and_then(Object::as_dict)
        .cloned()
        .unwrap_or_else(|| inherited.clone());
    let mut fonts = resources
        .get("Font")
        .map(|value| document.resolve(value))
        .and_then(Object::as_dict)
        .cloned()
        .unwrap_or_default();
    fonts.set(resource_name, Object::Reference(font_id));
    resources.set("Font", Object::Dictionary(fonts));
    page_dict.set("Resources", Object::Dictionary(resources));
}

fn pdf_name_operand(name: &str) -> String {
    let mut out = String::from("/");
    for byte in name.as_bytes() {
        if (0x21..=0x7e).contains(byte)
            && !matches!(
                *byte,
                b'#' | b'%' | b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/'
            )
        {
            out.push(*byte as char);
        } else {
            out.push_str(&format!("#{byte:02X}"));
        }
    }
    out
}

fn unique_image_resource(
    document: &PdfDocument,
    page: &Page,
    pending: &[CanvasImageResource],
    element_id: u32,
) -> String {
    let existing = document
        .resolve_in(&page.resources, "XObject")
        .and_then(Object::as_dict);
    for suffix in 0u32..=u32::MAX {
        let candidate = if suffix == 0 {
            format!("TitanImage{element_id}")
        } else {
            format!("TitanImage{element_id}_{suffix}")
        };
        if existing.is_none_or(|items| !items.contains(&candidate))
            && pending.iter().all(|asset| asset.name != candidate)
        {
            return candidate;
        }
    }
    unreachable!("u32 image resource names cannot all exist on one page")
}

fn install_image_resources(
    document: &PdfDocument,
    page_dict: &mut Dictionary,
    inherited: &Dictionary,
    assets: &[CanvasImageResource],
    next: &mut u32,
    objects: &mut Vec<(ObjectId, Object)>,
) -> Result<()> {
    if assets.is_empty() {
        return Ok(());
    }
    // Seed from the page's *effective* resources, never from an empty
    // dictionary. `/Resources` is inherited from the page tree, so a page that
    // has none of its own still has fonts and XObjects, and a local dictionary
    // built from nothing would replace the inherited one wholesale, making
    // every glyph on the page vanish while the file still looked valid.
    // Testing `page_dict.contains("Resources")` is not enough either: the key
    // can be present as `null` or as a reference to a free object, both of
    // which resolve to no dictionary at all.
    let mut resources = page_dict
        .get("Resources")
        .map(|value| document.resolve(value))
        .and_then(Object::as_dict)
        .cloned()
        .unwrap_or_else(|| inherited.clone());
    let mut xobjects = resources
        .get("XObject")
        .map(|value| document.resolve(value))
        .and_then(Object::as_dict)
        .cloned()
        .unwrap_or_default();

    for asset in assets {
        let id = canvas_image_objects(&asset.image, next, objects)?;
        xobjects.set(&asset.name, Object::Reference(id));
    }
    resources.set("XObject", Object::Dictionary(xobjects));
    page_dict.set("Resources", Object::Dictionary(resources));
    Ok(())
}

/// Write a decoded picture as an image XObject, with its alpha as a soft mask
/// and its colour profile as its own stream, and say which object it is.
///
/// Shared by every writer that puts a picture on a page: an edit to an
/// existing document, and a page composed from nothing, so a picture is
/// embedded one way wherever it comes from.
pub(crate) fn canvas_image_objects(
    image: &CanvasImage,
    next: &mut u32,
    objects: &mut Vec<(ObjectId, Object)>,
) -> Result<ObjectId> {
    let soft_mask = if let Some(alpha) = &image.alpha {
        let id = take_object_id(next)?;
        let stream = image_stream(
            image.width,
            image.height,
            8,
            CanvasImageColorSpace::Gray,
            "FlateDecode",
            alpha.as_ref().to_vec(),
            None,
            false,
            None,
            None,
        );
        objects.push((id, Object::Stream(stream)));
        Some(id)
    } else {
        None
    };
    // The picture's own profile goes down as its own stream, which the
    // image then names as its colour space.
    let profile_id = match &image.profile {
        Some(CanvasImageProfile::Icc(profile)) => {
            let id = take_object_id(next)?;
            let mut dict = Dictionary::new();
            dict.set("N", Object::Integer(image.color_space.channels() as i64));
            dict.set("Length", Object::Integer(profile.len() as i64));
            objects.push((
                id,
                Object::Stream(Stream {
                    dict,
                    raw: profile.as_ref().to_vec(),
                }),
            ));
            Some(id)
        }
        _ => None,
    };
    let id = take_object_id(next)?;
    let stream = image_stream(
        image.width,
        image.height,
        image.bits_per_component,
        image.color_space,
        image.filter.pdf_name(),
        image.data.as_ref().to_vec(),
        soft_mask,
        image.invert_components,
        image.profile.as_ref(),
        profile_id,
    );
    objects.push((id, Object::Stream(stream)));
    Ok(id)
}

fn install_graphics_state_resources(
    document: &PdfDocument,
    page_dict: &mut Dictionary,
    inherited: &Dictionary,
    states: &[CanvasGraphicsState],
) {
    if states.is_empty() {
        return;
    }
    let mut resources = page_dict
        .get("Resources")
        .map(|value| document.resolve(value))
        .and_then(Object::as_dict)
        .cloned()
        .unwrap_or_else(|| inherited.clone());
    let mut graphics = resources
        .get("ExtGState")
        .map(|value| document.resolve(value))
        .and_then(Object::as_dict)
        .cloned()
        .unwrap_or_default();
    for state in states {
        let mut dictionary = Dictionary::new();
        dictionary.set("Type", Object::Name("ExtGState".to_string()));
        dictionary.set("ca", Object::Real(state.opacity));
        dictionary.set("CA", Object::Real(state.opacity));
        dictionary.set("BM", Object::Name(state.blend_mode.pdf_name().to_string()));
        graphics.set(&state.name, Object::Dictionary(dictionary));
    }
    resources.set("ExtGState", Object::Dictionary(graphics));
    page_dict.set("Resources", Object::Dictionary(resources));
}

/// The `/ColorSpace` an image is drawn through.
///
/// A picture that says what its colours mean is written saying it: its own
/// profile as `/ICCBased`, or the calibration it describes as `/CalRGB` or
/// `/CalGray`. Only a picture that says nothing is left as device colour.
fn image_color_space(
    color_space: CanvasImageColorSpace,
    profile: Option<&CanvasImageProfile>,
    profile_id: Option<ObjectId>,
) -> Object {
    let reals =
        |values: &[f64]| Object::Array(values.iter().map(|value| Object::Real(*value)).collect());
    match profile {
        Some(CanvasImageProfile::Icc(_)) => match profile_id {
            Some(id) => Object::Array(vec![
                Object::Name("ICCBased".to_string()),
                Object::Reference(id),
            ]),
            // Without a stream to point at there is no ICC space to name.
            None => Object::Name(color_space.pdf_name().to_string()),
        },
        Some(CanvasImageProfile::Calibrated {
            gamma,
            white,
            matrix,
        }) => {
            let mut dict = Dictionary::new();
            dict.set("WhitePoint", reals(white));
            match matrix {
                Some(matrix) if color_space != CanvasImageColorSpace::Gray => {
                    dict.set("Gamma", reals(gamma));
                    dict.set("Matrix", reals(matrix));
                    Object::Array(vec![
                        Object::Name("CalRGB".to_string()),
                        Object::Dictionary(dict),
                    ])
                }
                _ => {
                    dict.set("Gamma", Object::Real(gamma[0]));
                    Object::Array(vec![
                        Object::Name("CalGray".to_string()),
                        Object::Dictionary(dict),
                    ])
                }
            }
        }
        None => Object::Name(color_space.pdf_name().to_string()),
    }
}

#[allow(clippy::too_many_arguments)]
fn image_stream(
    width: u32,
    height: u32,
    bits: u8,
    color_space: CanvasImageColorSpace,
    filter: &str,
    raw: Vec<u8>,
    soft_mask: Option<ObjectId>,
    invert_components: bool,
    profile: Option<&CanvasImageProfile>,
    profile_id: Option<ObjectId>,
) -> Stream {
    let mut dict = Dictionary::new();
    dict.set("Type", Object::Name("XObject".to_string()));
    dict.set("Subtype", Object::Name("Image".to_string()));
    dict.set("Width", Object::Integer(width as i64));
    dict.set("Height", Object::Integer(height as i64));
    dict.set("BitsPerComponent", Object::Integer(bits as i64));
    dict.set(
        "ColorSpace",
        image_color_space(color_space, profile, profile_id),
    );
    dict.set("Filter", Object::Name(filter.to_string()));
    if let Some(soft_mask) = soft_mask {
        dict.set("SMask", Object::Reference(soft_mask));
    }
    if invert_components {
        dict.set(
            "Decode",
            Object::Array(
                (0..color_space.channels())
                    .flat_map(|_| [Object::Integer(1), Object::Integer(0)])
                    .collect(),
            ),
        );
    }
    dict.set("Length", Object::Integer(raw.len() as i64));
    Stream { dict, raw }
}

fn rectangle_object(width: f64, height: f64) -> Object {
    rect_object(Rect {
        x0: 0.0,
        y0: 0.0,
        x1: width,
        y1: height,
    })
}

pub(crate) fn rect_object(rect: Rect) -> Object {
    Object::Array(vec![
        Object::Real(rect.x0),
        Object::Real(rect.y0),
        Object::Real(rect.x1),
        Object::Real(rect.y1),
    ])
}

fn rect_from_pdf_object(document: &PdfDocument, object: &Object) -> Option<Rect> {
    let values = document.resolve(object).as_array()?;
    if values.len() < 4 {
        return None;
    }
    let values: Vec<f64> = values
        .iter()
        .take(4)
        .map(|value| document.resolve(value).as_f64())
        .collect::<Option<_>>()?;
    Some(Rect {
        x0: values[0].min(values[2]),
        y0: values[1].min(values[3]),
        x1: values[0].max(values[2]),
        y1: values[1].max(values[3]),
    })
}

fn matrix_from_pdf_object(document: &PdfDocument, object: &Object) -> Option<Matrix> {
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

pub(crate) fn pdf_number(value: f64) -> String {
    if value.abs() < 0.000_000_1 {
        return "0".to_string();
    }
    let mut out = format!("{value:.8}");
    while out.ends_with('0') {
        out.pop();
    }
    if out.ends_with('.') {
        out.pop();
    }
    out
}

/// Rewrite `original` so its text reads `updated`, as an incremental update.
pub fn edit_text(original: &[u8], updated: &str) -> Result<Vec<u8>> {
    edit_text_with_password(original, updated, "")
}

pub fn edit_text_with_password(original: &[u8], updated: &str, password: &str) -> Result<Vec<u8>> {
    let document = PdfDocument::parse_with_password(original, password)?;
    ensure_incremental_source(&document)?;
    let pages = pages(&document);

    let extracted: Vec<PageText> = pages
        .iter()
        .map(|page| extract_page_text(&document, page))
        .collect();
    let page_texts: Vec<String> = extracted.iter().map(PageText::to_text).collect();
    let old_text = page_texts.join("\n");
    if old_text == updated {
        return Ok(original.to_vec());
    }

    let old_lines: Vec<&str> = old_text.split('\n').collect();
    let new_lines: Vec<&str> = updated.split('\n').collect();
    if old_lines.len() != new_lines.len() {
        return Err(CoreError::Encode(format!(
            "a PDF page has no paragraphs to re-wrap, so a line cannot be added or removed; \
             the text has {} lines and the document has {}",
            new_lines.len(),
            old_lines.len()
        )));
    }

    // Each page owns a contiguous run of lines.
    let mut first_line = Vec::with_capacity(pages.len() + 1);
    let mut cursor = 0usize;
    for text in &page_texts {
        first_line.push(cursor);
        cursor += text.split('\n').count();
    }
    first_line.push(cursor);
    if cursor != old_lines.len() {
        return Err(CoreError::Encode(
            "internal inconsistency: page line spans do not cover the document".to_string(),
        ));
    }

    let mut changed: Vec<PageEdit> = Vec::new();
    for (index, page) in pages.iter().enumerate() {
        let lines = &new_lines[first_line[index]..first_line[index + 1]];
        if let Some(edit) = edit_page(&document, page, &extracted[index], lines)? {
            changed.push(edit);
        }
    }

    if changed.is_empty() {
        return Ok(original.to_vec());
    }
    // The flat-text path only ever patches operands that are already in the
    // file, so it never introduces a glyph the document's own fonts lack.
    let navigation = PdfNavigation::read(&document);
    // The flat-text path only ever re-encodes text in the page's own fonts.
    let no_fonts = FontSet::only(std::iter::empty());
    append_update(
        &document,
        original,
        changed,
        &navigation,
        &navigation,
        &SaveFonts::new(&no_fonts),
    )
}

/// A page's rewritten content stream.
struct PageEdit {
    page_id: ObjectId,
    page_dict: Dictionary,
    /// The page's new drawing program, or `None` to leave `/Contents` alone.
    ///
    /// A change that touches only the page's annotations leaves the drawing
    /// program exactly as it was, and copying a scanned page's megabyte of
    /// content stream to record a highlight would be a waste twice over: of
    /// the file's size, and of the permission to rewrite that content, which
    /// the page may not have granted.
    content: Option<Vec<u8>>,
    /// The page's new `/Annots`, when the marks on it changed.
    annotations: Option<AnnotationEdit>,
    images: Vec<CanvasImageResource>,
    graphics_states: Vec<CanvasGraphicsState>,
    /// The fallback faces this page drew with, by key, and the resource name
    /// the content stream gave each. The subsets are written once per save.
    fallback_fonts: Vec<(String, String)>,
    /// The page's *effective* resources, inheritance already applied. Writing a
    /// new resource has to start from these: a page that inherits its fonts
    /// from the page tree has no local dictionary to extend, and building one
    /// from nothing would hide everything it used to inherit.
    resources: Dictionary,
    /// Replacement streams for Form XObjects this page's edits changed. Each is
    /// drawn exactly once in the document, so rewriting it affects nothing but
    /// this page.
    forms: Vec<(ObjectId, Object)>,
}

/// A page's `/Annots` after the marks the user made and removed.
struct AnnotationEdit {
    /// The array as it will be written, minus the entries for marks being
    /// added: those need object numbers only the save can hand out.
    entries: Vec<Object>,
    /// Existing annotation objects whose dictionaries changed.
    rewritten: Vec<(ObjectId, Object)>,
    added: Vec<PlannedAnnotation>,
    /// New links need an annotation object but no appearance stream.
    added_links: Vec<PlannedLink>,
    /// Existing links whose `/A` or `/Dest` is replaced after output page
    /// object numbers are known. New pages receive those numbers during a
    /// structural save, which is too late for annotation planning.
    retargeted_links: Vec<RetargetedLink>,
    /// Marks that came with the file and are being **drawn again**: what a
    /// restyle costs. Each replaces the entry it already occupies, keeping the
    /// keys Titan does not model.
    regenerated: Vec<(Dictionary, PlannedAnnotation)>,
    /// Where in `entries` each mark that came with the file sits, by canvas
    /// element id, so a reply can be pointed at one.
    slots: HashMap<u32, usize>,
}

struct PlannedLink {
    dict: Dictionary,
    target: PdfCanvasLinkTarget,
}

struct RetargetedLink {
    position: usize,
    object_id: Option<ObjectId>,
    target: PdfCanvasLinkTarget,
}

/// Work out what a page's `/Annots` should become.
///
/// Marks Titan made are planned from the canvas object every time, because the
/// canvas holds everything they are. Marks that came with the file are edited
/// **in place**: their dictionary is somebody else's, carrying replies, form
/// data and appearance streams Titan does not model, so a move rewrites the
/// keys that describe where the mark is and touches nothing else.
fn plan_annotation_edit(
    document: &PdfDocument,
    page: &Page,
    baseline: &PdfCanvasPage,
    current: &PdfCanvasPage,
    unicode: &SaveFonts<'_>,
) -> Result<Option<AnnotationEdit>> {
    let source: Vec<Object> = document
        .resolve_in(&page.dict, "Annots")
        .and_then(Object::as_array)
        .map(<[Object]>::to_vec)
        .unwrap_or_default();
    let current_by_id: HashMap<u32, &PdfCanvasElement> = current
        .elements
        .iter()
        .filter(|element| element.kind == PdfCanvasElementKind::Annotation)
        .map(|element| (element.id, element))
        .collect();

    let mut keep = vec![true; source.len()];
    let mut rewrite: HashMap<usize, Dictionary> = HashMap::new();
    let mut retarget: HashMap<usize, PdfCanvasLinkTarget> = HashMap::new();
    let mut removed: std::collections::HashSet<ObjectId> = std::collections::HashSet::new();
    let mut changed = false;

    for before in baseline
        .elements
        .iter()
        .filter(|element| element.origin == PdfCanvasElementOrigin::Annotation)
    {
        let Some(index) = before.annotation_index.map(|index| index as usize) else {
            continue;
        };
        let Some(entry) = source.get(index) else {
            return Err(CoreError::Encode(
                "this PDF's annotations no longer match the ones it was opened with, so the marks cannot be written back safely"
                    .to_string(),
            ));
        };
        match current_by_id.get(&before.id) {
            None => {
                keep[index] = false;
                changed = true;
                if let Some(id) = entry.as_reference() {
                    removed.insert(id);
                }
            }
            // A mark that has been taken into Titan's model is drawn again
            // wholesale, so patching its old dictionary here would be work the
            // regeneration throws away.
            Some(after) if after.annotation.is_some() => {}
            Some(after) => {
                let rewritten = rewritten_annotation(document, page, entry, before, after)?;
                if let Some(dict) = rewritten {
                    rewrite.insert(index, dict);
                    changed = true;
                }
                if after.link_target_modified {
                    let target = after.link_target.clone().ok_or_else(|| {
                        CoreError::Encode(
                            "a PDF link cannot be saved without a destination; retarget or remove it"
                                .to_string(),
                        )
                    })?;
                    rewrite.entry(index).or_insert_with(|| {
                        document
                            .resolve(entry)
                            .as_dict()
                            .cloned()
                            .unwrap_or_default()
                    });
                    retarget.insert(index, target);
                    changed = true;
                }
            }
        }
    }

    // A `/Popup` is the little window belonging to another annotation. Left
    // behind, it is a comment window for a comment that is gone.
    for (index, entry) in source.iter().enumerate() {
        if !keep[index] {
            continue;
        }
        // A `/Popup` belongs to the mark it points at, and a reply answers one.
        // Either left behind is a window, or an answer, for a comment that is
        // gone.
        let orphaned = document.resolve(entry).as_dict().is_some_and(|dict| {
            ["Parent", "IRT"].iter().any(|key| {
                dict.get(key)
                    .and_then(Object::as_reference)
                    .is_some_and(|target| removed.contains(&target))
            })
        });
        if orphaned {
            keep[index] = false;
            changed = true;
        }
    }

    let mut entries = Vec::with_capacity(source.len());
    let mut position_of_source: HashMap<usize, usize> = HashMap::new();
    for (index, entry) in source.iter().enumerate() {
        if !keep[index] {
            continue;
        }
        position_of_source.insert(index, entries.len());
        match (rewrite.get(&index), entry.as_reference()) {
            // An indirect annotation keeps its object number, so anything else
            // pointing at it, a reply, a form field, an outline, still finds
            // it. Only the object's contents are appended anew.
            (Some(_), Some(_)) | (None, _) => entries.push(entry.clone()),
            (Some(dict), None) => entries.push(Object::Dictionary(dict.clone())),
        }
    }
    let retargeted_links: Vec<RetargetedLink> = retarget
        .into_iter()
        .filter_map(|(index, target)| {
            position_of_source
                .get(&index)
                .copied()
                .map(|position| RetargetedLink {
                    position,
                    object_id: source.get(index).and_then(Object::as_reference),
                    target,
                })
        })
        .collect();
    let rewritten: Vec<(ObjectId, Object)> = rewrite
        .into_iter()
        .filter_map(|(index, dict)| {
            source
                .get(index)
                .and_then(Object::as_reference)
                .map(|id| (id, Object::Dictionary(dict)))
        })
        .collect();

    // A page's marks are stacked in `/Annots` order, so bringing one to the
    // front has to reach the array and not only the canvas.
    let mut new_marks: Vec<&PdfCanvasElement> = current
        .elements
        .iter()
        .filter(|element| element.kind == PdfCanvasElementKind::Annotation)
        // Only a mark Titan made carries its own description. One read from the
        // file is already in `/Annots` and is edited there.
        .filter(|element| element.annotation.is_some())
        .collect();
    new_marks.sort_by_key(|element| (element.z_index, element.id));
    let mut added = Vec::new();
    let mut regenerated = Vec::new();
    for element in new_marks {
        let annotation = element.annotation.as_ref().expect("filtered above");
        let planned = plan_annotation(page, element, annotation, unicode)?;
        match element.annotation_index.map(|index| index as usize) {
            // Already in `/Annots`: this is a mark that came with the file and
            // has been drawn again, so it replaces itself rather than arriving
            // a second time.
            Some(index) if index < source.len() => {
                let original = document
                    .resolve(&source[index])
                    .as_dict()
                    .cloned()
                    .unwrap_or_default();
                regenerated.push((original, planned));
                changed = true;
            }
            _ => added.push(planned),
        }
    }

    let mut new_links: Vec<&PdfCanvasElement> = current
        .elements
        .iter()
        .filter(|element| {
            element.kind == PdfCanvasElementKind::Annotation
                && element.annotation_kind.as_deref() == Some("Link")
                && element.annotation_index.is_none()
        })
        .collect();
    new_links.sort_by_key(|element| (element.z_index, element.id));
    let added_links: Vec<PlannedLink> = new_links
        .into_iter()
        .map(|element| plan_link(page, element))
        .collect::<Result<_>>()?;

    // Where each mark that came with the file ended up, so a reply can name it.
    let mut slots = HashMap::new();
    for element in current
        .elements
        .iter()
        .filter(|element| element.kind == PdfCanvasElementKind::Annotation)
    {
        if let Some(position) = element
            .annotation_index
            .map(|index| index as usize)
            .and_then(|index| position_of_source.get(&index))
        {
            slots.insert(element.id, *position);
        }
    }

    if added.is_empty() && added_links.is_empty() && !changed {
        return Ok(None);
    }
    Ok(Some(AnnotationEdit {
        entries,
        rewritten,
        added,
        added_links,
        retargeted_links,
        regenerated,
        slots,
    }))
}

fn plan_link(page: &Page, element: &PdfCanvasElement) -> Result<PlannedLink> {
    let target = element.link_target.clone().ok_or_else(|| {
        CoreError::Encode(
            "a PDF link cannot be saved without a destination; retarget or remove it".to_string(),
        )
    })?;
    let mut dict = Dictionary::new();
    dict.set("Type", Object::Name("Annot".to_string()));
    dict.set("Subtype", Object::Name("Link".to_string()));
    dict.set("Rect", rect_object(annotation_rect(page, element.bounds)?));
    if let Some(group_id) = element.group_id {
        dict.set("TitanGroupId", Object::Integer(group_id as i64));
    }
    // No visible border: the canvas draws its own selection affordance, while
    // a PDF reader should leave the linked content itself unchanged.
    dict.set(
        "Border",
        Object::Array(vec![
            Object::Integer(0),
            Object::Integer(0),
            Object::Integer(0),
        ]),
    );
    Ok(PlannedLink { dict, target })
}

/// The new dictionary for an annotation that came with the file, or `None` if
/// nothing about it changed.
fn rewritten_annotation(
    document: &PdfDocument,
    page: &Page,
    entry: &Object,
    before: &PdfCanvasElement,
    after: &PdfCanvasElement,
) -> Result<Option<Dictionary>> {
    let moved = before.bounds != after.bounds;
    let retyped = before.text != after.text;
    let regrouped = before.group_id != after.group_id;
    if !moved && !retyped && !regrouped {
        return Ok(None);
    }
    let mut dict = document
        .resolve(entry)
        .as_dict()
        .cloned()
        .ok_or_else(|| CoreError::Encode("that annotation is not a dictionary".to_string()))?;
    if moved {
        dict.set("Rect", rect_object(annotation_rect(page, after.bounds)?));
        transform_annotation_geometry(document, page, &mut dict, before.bounds, after.bounds)?;
    }
    if retyped {
        match after.text.as_deref() {
            Some(text) if !text.is_empty() => dict.set("Contents", text_string(text)),
            _ => dict.remove("Contents"),
        }
    }
    if regrouped {
        match after.group_id {
            Some(group_id) => dict.set("TitanGroupId", Object::Integer(group_id as i64)),
            None => dict.remove("TitanGroupId"),
        }
    }
    if let Some(now) = pdf_date_now() {
        dict.set("M", Object::String(now, StringFormat::Literal));
    }
    Ok(Some(dict))
}

/// Carry an annotation's own geometry along with its rectangle.
///
/// `/Rect` says where the annotation *is*, but several kinds also record where
/// their parts are, in the same user space: the pieces a highlight covers, a
/// line's two ends, a polygon's corners, a drawing's strokes. Moving the
/// rectangle and leaving those behind splits the annotation in two: the box in
/// the new place and the marks in the old one, and the readers that draw from
/// the properties rather than the appearance show the second.
fn transform_annotation_geometry(
    document: &PdfDocument,
    page: &Page,
    dict: &mut Dictionary,
    before: PdfCanvasBounds,
    after: PdfCanvasBounds,
) -> Result<()> {
    let display = display_matrix(page);
    let move_in_display = Matrix {
        a: after.width / before.width,
        b: 0.0,
        c: 0.0,
        d: after.height / before.height,
        e: after.left - before.left * (after.width / before.width),
        f: after.top - before.top * (after.height / before.height),
    };
    if !move_in_display.a.is_finite() || !move_in_display.d.is_finite() {
        return Err(CoreError::Encode(
            "that annotation has an empty box, so it cannot be moved".to_string(),
        ));
    }
    let transform = display.then(move_in_display).then(inverse(display)?);

    for key in ["QuadPoints", "Vertices", "L", "CL", "Path"] {
        let Some(values) = document
            .resolve_in(dict, key)
            .and_then(Object::as_array)
            .map(<[Object]>::to_vec)
        else {
            continue;
        };
        dict.set(key, Object::Array(map_points(document, &values, transform)));
    }
    // `/InkList` is a list of strokes, each its own flat list of coordinates.
    if let Some(strokes) = document
        .resolve_in(dict, "InkList")
        .and_then(Object::as_array)
        .map(<[Object]>::to_vec)
    {
        let mapped = strokes
            .iter()
            .map(|stroke| match document.resolve(stroke).as_array() {
                Some(points) => Object::Array(map_points(document, points, transform)),
                None => stroke.clone(),
            })
            .collect();
        dict.set("InkList", Object::Array(mapped));
    }
    // `/RD` is four inset distances from the rectangle's edges rather than a
    // point, so it scales without moving. The conjugated transform is diagonal
    // for every page rotation, which is what makes taking the scale off it
    // exact rather than an approximation.
    if let Some(values) = document
        .resolve_in(dict, "RD")
        .and_then(Object::as_array)
        .map(<[Object]>::to_vec)
    {
        if values.len() == 4 {
            let scale = [
                transform.a.abs(),
                transform.d.abs(),
                transform.a.abs(),
                transform.d.abs(),
            ];
            let scaled = values
                .iter()
                .zip(scale)
                .map(|(value, scale)| match document.resolve(value).as_f64() {
                    Some(number) => Object::Real(number * scale),
                    None => value.clone(),
                })
                .collect();
            dict.set("RD", Object::Array(scaled));
        }
    }
    Ok(())
}

/// Every consecutive pair of numbers in an array, mapped through a transform.
fn map_points(document: &PdfDocument, values: &[Object], transform: Matrix) -> Vec<Object> {
    let numbers: Option<Vec<f64>> = values
        .iter()
        .map(|value| document.resolve(value).as_f64())
        .collect();
    // Anything that is not a flat list of numbers is left exactly as it was:
    // guessing at a structure Titan does not recognise is how geometry gets
    // silently corrupted.
    let Some(numbers) = numbers.filter(|numbers| numbers.len() % 2 == 0) else {
        return values.to_vec();
    };
    numbers
        .chunks_exact(2)
        .flat_map(|pair| {
            let point = transform.apply(pair[0], pair[1]);
            [Object::Real(point.0), Object::Real(point.1)]
        })
        .collect()
}

#[derive(Debug, Clone)]
struct CanvasImageResource {
    name: String,
    image: CanvasImage,
}

#[derive(Debug, Clone)]
struct CanvasGraphicsState {
    name: String,
    opacity: f64,
    blend_mode: PdfCanvasBlendMode,
}

/// Work out the byte patches one page needs, if any.
fn edit_page(
    document: &PdfDocument,
    page: &Page,
    extracted: &PageText,
    new_lines: &[&str],
) -> Result<Option<PageEdit>> {
    let layout = extracted.layout();
    if layout.len() != new_lines.len() {
        return Err(CoreError::Encode(
            "internal inconsistency: a page's line count changed while editing".to_string(),
        ));
    }

    if layout
        .iter()
        .zip(new_lines)
        .all(|(line, updated)| line.text == **updated)
    {
        return Ok(None);
    }

    validate_page_content_replacement(page)?;
    let content = page_content_checked(document, page)?;
    let operations = parse_content_strict(&content)?;
    validate_balanced_content(&operations, page.index)?;
    let fonts = page_fonts(document, &page.resources);
    let mut reverse: HashMap<String, HashMap<String, u32>> = HashMap::new();

    // (start, end, replacement) into the content stream.
    let mut patches: Vec<(usize, usize, Vec<u8>)> = Vec::new();
    let mut advance_adjustments: HashMap<usize, f64> = HashMap::new();

    for (line, updated) in layout.iter().zip(new_lines.iter()) {
        if line.text == **updated {
            continue;
        }

        let old: Vec<u16> = line.text.encode_utf16().collect();
        let new: Vec<u16> = updated.encode_utf16().collect();
        let prefix = common_prefix(&old, &new) as u32;
        let suffix = common_suffix(&old, &new, prefix as usize);
        let old_end = (old.len() - suffix) as u32;
        let new_end = new.len() - suffix;
        let inserted = String::from_utf16(&new[prefix as usize..new_end])
            .map_err(|e| CoreError::Encode(format!("edited text is not valid UTF-16: {e}")))?;

        // Runs the change overlaps. A pure insertion at a boundary overlaps
        // none, so it attaches to the run ending there, which is also the only
        // sensible reading when the cursor sits in a reconstructed space, since
        // that space exists on the page but in no run.
        let mut affected: Vec<_> = line
            .segments
            .iter()
            .filter(|segment| segment.start < old_end && segment.end > prefix)
            .collect();
        if affected.is_empty() {
            if let Some(segment) = line
                .segments
                .iter()
                .rev()
                .find(|segment| segment.end <= prefix)
                .or_else(|| line.segments.first())
            {
                affected.push(segment);
            }
        }
        if affected.is_empty() {
            return Err(CoreError::Encode(
                "there is no text on that line to change".to_string(),
            ));
        }

        for (index, segment) in affected.iter().enumerate() {
            let keep_before = slice_utf16(&old, segment.start, prefix.min(segment.end))?;
            let keep_after = slice_utf16(&old, old_end.max(segment.start), segment.end)?;
            let mut text = keep_before;
            if index == 0 {
                text.push_str(&inserted);
            }
            text.push_str(&keep_after);

            // A run with no source was drawn from inside a Form XObject. Its
            // indices address the *form's* stream, so patching them as page
            // offsets would rewrite an unrelated stretch of the file, and the
            // form may be drawn on several pages, where editing one use would
            // silently change the others too.
            let Some((operation_index, string_index)) = segment.item.source else {
                return Err(CoreError::Encode(
                    "this text is drawn from a reusable form inside the PDF rather than by the page itself, so Titan cannot edit it in place without risking the other places that form is used"
                        .to_string(),
                ));
            };
            let Some(span) = operations
                .get(operation_index)
                .and_then(|operation| operation.string_spans.get(string_index))
            else {
                return Err(CoreError::Encode(
                    "internal error: the content stream changed while editing".to_string(),
                ));
            };

            let font = fonts.get(&segment.item.font).ok_or_else(|| {
                CoreError::Encode(
                    "that text uses a font the page does not declare, so it cannot be edited"
                        .to_string(),
                )
            })?;
            let map = reverse
                .entry(segment.item.font.clone())
                .or_insert_with(|| font.reverse_map());
            let codes = mapped_codes(map, &text)?;
            let new_advance = text_advance_for_codes(font, segment.item, &codes);
            let delta = new_advance - segment.item.text_advance;
            if delta.abs() > 0.000_001 {
                if operations[operation_index].string_spans.len() != 1 {
                    return Err(CoreError::Encode(
                        "several PDF strings share one text-showing operation, so changing one cannot preserve the placement of its neighbours"
                            .to_string(),
                    ));
                }
                if segment.item.adjustment_scale.abs() < f64::EPSILON {
                    return Err(CoreError::Encode(
                        "that text has no usable font scale for preserving neighbouring text placement"
                            .to_string(),
                    ));
                }
                advance_adjustments.insert(
                    operation_index,
                    delta / segment.item.adjustment_scale * 1000.0,
                );
            }
            patches.push((span.0, span.1, encode_string(font, map, &text)?));
        }
    }

    for (operation_index, adjustment) in advance_adjustments {
        let operation = &operations[operation_index];
        patches.push((
            operation.span.1,
            operation.span.1,
            format!("\n[() {}] TJ", pdf_number(adjustment)).into_bytes(),
        ));
    }

    if patches.is_empty() {
        return Ok(None);
    }

    let page_id = page.id.ok_or_else(|| {
        CoreError::Encode("that page is not an object Titan can replace".to_string())
    })?;

    let mut page_dict = page.dict.clone();
    update_page_for_new_content(&mut page_dict);
    Ok(Some(PageEdit {
        page_id,
        page_dict,
        content: Some(apply_patches(&content, patches)?),
        annotations: None,
        images: Vec::new(),
        graphics_states: Vec::new(),
        fallback_fonts: Vec::new(),
        resources: page.resources.clone(),
        // The flat-text path only ever patches the page's own stream.
        forms: Vec::new(),
    }))
}

/// Write `text` as a PDF string this font can draw.
fn encode_string(font: &Font, map: &HashMap<String, u32>, text: &str) -> Result<Vec<u8>> {
    let codes = mapped_codes(map, text)?;

    let mut out = Vec::new();
    if font.two_byte {
        // A hex string, because a two-byte code contains bytes that would need
        // escaping in a literal and are unreadable either way.
        out.push(b'<');
        for code in codes {
            if code > u16::MAX as u32 {
                return Err(CoreError::Encode(format!(
                    "the selected PDF font maps text to code {code}, which does not fit its two-byte encoding"
                )));
            }
            out.extend_from_slice(format!("{code:04X}").as_bytes());
        }
        out.push(b'>');
    } else {
        let bytes: Vec<u8> = codes
            .into_iter()
            .map(|code| {
                u8::try_from(code).map_err(|_| {
                    CoreError::Encode(format!(
                        "the selected PDF font maps text to code {code}, which does not fit its one-byte encoding"
                    ))
                })
            })
            .collect::<Result<_>>()?;
        write_literal_string(&bytes, &mut out);
    }
    Ok(out)
}

/// [`mapped_codes`], with the text each code was chosen for.
fn code_pieces(map: &HashMap<String, u32>, text: &str) -> Result<Vec<(u32, String)>> {
    let characters: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut index = 0usize;
    while index < characters.len() {
        let found = (1..=4.min(characters.len() - index))
            .rev()
            .find_map(|length| {
                let candidate: String = characters[index..index + length].iter().collect();
                map.get(&candidate).map(|code| (*code, candidate, length))
            });
        let Some((code, piece, length)) = found else {
            return Err(CoreError::Encode(format!(
                "the font used for that text has no glyph for {:?}",
                characters[index]
            )));
        };
        out.push((code, piece));
        index += length;
    }
    Ok(out)
}

/// A document font with codes new text drew through it declared: their
/// widths, from the font's own program, and, for a composite font, the text
/// each stands for, so the new text reads back.
///
/// The font dictionary comes back with its changes; a descendant font or a
/// `/ToUnicode` stream that has to change is written as `objects`: a
/// descendant that is an object of its own under its own number, so every
/// page and form drawing with the font sees the same declarations. Nothing
/// the font declared before changes, so text already drawn with it draws the
/// same.
fn declare_font_codes(
    document: &PdfDocument,
    font_dict: &Dictionary,
    codes: &BTreeMap<u32, String>,
    next: &mut u32,
    objects: &mut Vec<(ObjectId, Object)>,
) -> Result<Dictionary> {
    use super::font::ProgramMapping;

    let font = Font::load(document, font_dict, "");
    let Some(program) = font.program.as_ref() else {
        return Ok(font_dict.clone());
    };
    let new: Vec<(u32, &String)> = codes
        .iter()
        .filter(|(code, _)| font.undeclared(**code))
        .map(|(code, text)| (*code, text))
        .collect();
    if new.is_empty() {
        return Ok(font_dict.clone());
    }
    let mut out = font_dict.clone();
    match program.mapping {
        ProgramMapping::Identity => {
            let descendants = document
                .resolve_in(font_dict, "DescendantFonts")
                .and_then(Object::as_array)
                .ok_or_else(|| {
                    CoreError::Encode("a composite font has no descendant font".to_string())
                })?;
            let first = descendants.first().ok_or_else(|| {
                CoreError::Encode("a composite font has no descendant font".to_string())
            })?;
            let mut descendant = document.resolve(first).as_dict().cloned().ok_or_else(|| {
                CoreError::Encode("a composite font's descendant is not a font".to_string())
            })?;
            let mut widths: Vec<Object> = document
                .resolve_in(&descendant, "W")
                .and_then(Object::as_array)
                .map(<[Object]>::to_vec)
                .unwrap_or_default();
            for (code, _) in &new {
                if font
                    .declared_widths()
                    .get(code)
                    .is_none_or(|width| *width <= 0.0)
                {
                    widths.push(Object::Integer(*code as i64));
                    widths.push(Object::Array(vec![Object::Real(
                        (font.drawing_width(*code) * 1000.0).round() / 1000.0,
                    )]));
                }
            }
            descendant.set("W", Object::Array(widths));
            match first.as_reference() {
                Some(id) => objects.push((id, Object::Dictionary(descendant))),
                None => out.set(
                    "DescendantFonts",
                    Object::Array(vec![Object::Dictionary(descendant)]),
                ),
            }

            let mut text: BTreeMap<u32, String> = font
                .declared_text()
                .iter()
                .map(|(code, text)| (*code, text.clone()))
                .collect();
            for (code, piece) in &new {
                text.entry(*code).or_insert_with(|| (*piece).clone());
            }
            let cmap = super::embed::two_byte_to_unicode_cmap(&text);
            let id = take_object_id(next)?;
            let mut stream_dict = Dictionary::new();
            stream_dict.set("Length", Object::Integer(cmap.len() as i64));
            objects.push((
                id,
                Object::Stream(Stream {
                    dict: stream_dict,
                    raw: cmap,
                }),
            ));
            out.set("ToUnicode", Object::Reference(id));
        }
        ProgramMapping::Simple => {
            let first_char = document
                .resolve_in(font_dict, "FirstChar")
                .and_then(Object::as_i64)
                .unwrap_or(0)
                .clamp(0, 255) as u32;
            let mut widths: BTreeMap<u32, f64> = document
                .resolve_in(font_dict, "Widths")
                .and_then(Object::as_array)
                .map(|values| {
                    values
                        .iter()
                        .enumerate()
                        .filter_map(|(offset, value)| {
                            document
                                .resolve(value)
                                .as_f64()
                                .map(|width| (first_char + offset as u32, width))
                        })
                        .collect()
                })
                .unwrap_or_default();
            for (code, _) in &new {
                widths.insert(*code, (font.drawing_width(*code) * 1000.0).round() / 1000.0);
            }
            let (Some(low), Some(high)) = (
                widths.keys().next().copied(),
                widths.keys().next_back().copied(),
            ) else {
                return Ok(out);
            };
            out.set("FirstChar", Object::Integer(low as i64));
            out.set("LastChar", Object::Integer(high as i64));
            out.set(
                "Widths",
                Object::Array(
                    (low..=high)
                        .map(|code| Object::Real(widths.get(&code).copied().unwrap_or(0.0)))
                        .collect(),
                ),
            );
        }
    }
    Ok(out)
}

/// Every document font this save drew new codes through, declared in place:
/// each written again under its own object number.
fn write_font_declarations(
    document: &PdfDocument,
    unicode: &SaveFonts<'_>,
    next: &mut u32,
) -> Result<Vec<(ObjectId, Object)>> {
    let mut objects = Vec::new();
    for (key, codes) in unicode.undeclared() {
        let Some((id, None)) = super::text::parse_font_key(&key) else {
            // A font written straight into a form's resources is copied onto
            // each page that draws with it, and declared there.
            continue;
        };
        let Some(dict) = document.resolve(&Object::Reference(id)).as_dict().cloned() else {
            continue;
        };
        let declared = declare_font_codes(document, &dict, &codes, next, &mut objects)?;
        objects.push((id, Object::Dictionary(declared)));
    }
    Ok(objects)
}

fn mapped_codes(map: &HashMap<String, u32>, text: &str) -> Result<Vec<u32>> {
    let mut codes = Vec::new();
    let characters: Vec<char> = text.chars().collect();
    let mut index = 0usize;

    while index < characters.len() {
        // Longest match first: one code can stand for a ligature like "ffi",
        // and taking the single character would lose it.
        let mut matched = None;
        for length in (1..=4.min(characters.len() - index)).rev() {
            let candidate: String = characters[index..index + length].iter().collect();
            if let Some(code) = map.get(&candidate) {
                matched = Some((*code, length));
                break;
            }
        }
        match matched {
            Some((code, length)) => {
                codes.push(code);
                index += length;
            }
            None => {
                return Err(CoreError::Encode(format!(
                    "the font used for that text has no glyph for {:?}. PDF fonts are usually \
                     subsets containing only the characters the document already used, so this \
                     character cannot be drawn there",
                    characters[index]
                )))
            }
        }
    }
    Ok(codes)
}

pub(crate) fn text_advance_for_codes(font: &Font, item: &TextItem, codes: &[u32]) -> f64 {
    codes
        .iter()
        .map(|code| {
            let glyph = font.width(*code) / 1000.0 * item.font_size;
            let word = if !font.two_byte && *code == 32 {
                item.word_spacing
            } else {
                0.0
            };
            (glyph + item.character_spacing + word) * item.horizontal_scale
        })
        .sum()
}

/// Apply byte patches back-to-front so earlier offsets stay valid.
fn apply_patches(data: &[u8], mut patches: Vec<(usize, usize, Vec<u8>)>) -> Result<Vec<u8>> {
    patches.sort_by_key(|patch| std::cmp::Reverse(patch.0));

    let mut out = data.to_vec();
    let mut limit = data.len();
    for (start, end, replacement) in patches {
        if start > end || end > limit {
            return Err(CoreError::Encode(
                "internal error: two edits to the same text overlapped".to_string(),
            ));
        }
        out.splice(start..end, replacement);
        limit = start;
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// The incremental update
// ---------------------------------------------------------------------------

/// Append the changed objects and a new cross-reference section.
fn append_update(
    document: &PdfDocument,
    original: &[u8],
    changed: Vec<PageEdit>,
    baseline_navigation: &PdfNavigation,
    current_navigation: &PdfNavigation,
    unicode: &SaveFonts<'_>,
) -> Result<Vec<u8>> {
    let mut next = document.max_object_number() + 1;
    let mut objects = Vec::new();
    let page_ids: Vec<Option<ObjectId>> = pages(document).into_iter().map(|page| page.id).collect();

    // Each face's subset is written once for the whole update, however many
    // pages drew through it: writing it per page would multiply a CJK face by
    // the page count. Every page and mark was planned before this, so the
    // subsets hold every glyph the update draws.
    let (font_ids, font_objects) = unicode.write(&mut next)?;
    objects.extend(font_objects);
    // The document's own fonts, with the characters new text drew through
    // them declared.
    objects.extend(write_font_declarations(document, unicode, &mut next)?);

    // A soft mask is a PDF 1.4 feature. Emitting one into a file that declares
    // an older version leaves a reader entitled to ignore it and paint the
    // image opaque, losing the transparency the user asked for. The header
    // cannot be rewritten in an append-only update, so the catalog's /Version
    // carries the raise instead.
    // A highlighter blends with what is under it, which is the same 1.4
    // feature by another name: a reader entitled to ignore the blend paints the
    // mark opaque and hides the words it was drawn over.
    let needs_transparency = changed.iter().any(|edit| {
        edit.images.iter().any(|asset| asset.image.alpha.is_some())
            || !edit.graphics_states.is_empty()
            || edit.annotations.iter().any(|annotations| {
                annotations
                    .added
                    .iter()
                    .any(|annotation| annotation.uses_transparency)
            })
    });
    let raise_version = needs_transparency && document.effective_version() < (1, 4);
    if current_navigation.file_changed_from(baseline_navigation) {
        let root_id = document
            .trailer
            .get("Root")
            .and_then(Object::as_reference)
            .ok_or_else(|| CoreError::Encode("the PDF catalogue is not an object".to_string()))?;
        let mut catalog = document
            .catalog()
            .cloned()
            .ok_or_else(|| CoreError::Encode("the PDF has no catalogue".to_string()))?;
        if raise_version {
            catalog.set("Version", Object::Name("1.4".to_string()));
        }
        write_navigation(
            document,
            baseline_navigation,
            current_navigation,
            &page_ids,
            &mut catalog,
            &mut next,
            &mut objects,
        )?;
        objects.push((root_id, Object::Dictionary(catalog)));
    } else if raise_version {
        objects.push(raise_catalog_version(document, (1, 4))?);
    }

    for edit in changed {
        let mut page_dict = edit.page_dict;
        install_image_resources(
            document,
            &mut page_dict,
            &edit.resources,
            &edit.images,
            &mut next,
            &mut objects,
        )?;
        install_graphics_state_resources(
            document,
            &mut page_dict,
            &edit.resources,
            &edit.graphics_states,
        );
        for (key, resource) in &edit.fallback_fonts {
            install_font_reference(
                document,
                &mut page_dict,
                &edit.resources,
                resource,
                fallback_font_id(&font_ids, key)?,
            );
        }
        // Replacement streams for the forms this page's edits changed. These
        // *replace* an existing object rather than adding one, which is safe
        // only because each was drawn exactly once: the count that decided
        // that was taken across the whole document.
        for (form_id, object) in edit.forms {
            objects.push((form_id, object));
        }
        if let Some(annotations) = edit.annotations {
            write_annotations(
                &mut page_dict,
                annotations,
                &page_ids,
                current_navigation,
                &font_ids,
                &mut next,
                &mut objects,
            )?;
        }
        // `None` means the page's drawing program did not change, so its
        // `/Contents` is left pointing where it already pointed.
        if let Some(content) = edit.content {
            let content_id = take_object_id(&mut next)?;

            // A fresh, uncompressed stream: the page's *old* content object is
            // left in the file untouched, so nothing is lost by not reusing its
            // filter.
            let mut dict = Dictionary::new();
            dict.set("Length", Object::Integer(content.len() as i64));
            objects.push((content_id, Object::Stream(Stream { dict, raw: content })));
            page_dict.set("Contents", Object::Reference(content_id));
        }
        objects.push((edit.page_id, Object::Dictionary(page_dict)));
    }

    append_objects(document, original, objects)
}

/// Give the page's marks their object numbers and write them into `/Annots`.
///
/// A drawn mark costs an annotation object plus its Form XObject; an invisible
/// link needs only the annotation object. Existing ones that moved are
/// appended as replacements under the object numbers they already had, so a
/// reply, a form field or an outline entry pointing at one still finds it.
fn write_annotations(
    page_dict: &mut Dictionary,
    mut annotations: AnnotationEdit,
    page_ids: &[Option<ObjectId>],
    navigation: &PdfNavigation,
    font_ids: &HashMap<String, ObjectId>,
    next: &mut u32,
    objects: &mut Vec<(ObjectId, Object)>,
) -> Result<()> {
    let mut entries = std::mem::take(&mut annotations.entries);
    let mut rewritten = std::mem::take(&mut annotations.rewritten);
    for retargeted in annotations.retargeted_links.drain(..) {
        let object = match retargeted.object_id {
            Some(id) => rewritten
                .iter_mut()
                .find(|(candidate, _)| *candidate == id)
                .map(|(_, object)| object)
                .ok_or_else(|| {
                    CoreError::Encode(
                        "internal error: a retargeted link has no rewritten dictionary".to_string(),
                    )
                })?,
            None => entries.get_mut(retargeted.position).ok_or_else(|| {
                CoreError::Encode(
                    "internal error: a direct link has no place left in its page".to_string(),
                )
            })?,
        };
        let Object::Dictionary(dict) = object else {
            return Err(CoreError::Encode(
                "a retargeted PDF link is not an annotation dictionary".to_string(),
            ));
        };
        write_link_target(dict, &retargeted.target, page_ids, navigation)?;
    }
    objects.extend(rewritten);

    // Object numbers first, for every mark being written, so a reply can name
    // the mark it answers even when that mark is being written in the same
    // save, and even when it comes later in the array.
    let mut ids: HashMap<u32, ObjectId> = HashMap::new();
    let mut pending: Vec<(Option<usize>, ObjectId, ObjectId, PlannedAnnotation)> = Vec::new();
    for planned in annotations.added.drain(..) {
        let appearance_id = take_object_id(next)?;
        let annotation_id = take_object_id(next)?;
        ids.insert(planned.element_id, annotation_id);
        pending.push((None, appearance_id, annotation_id, planned));
    }
    let mut regenerated_originals: HashMap<u32, Dictionary> = HashMap::new();
    for (original, planned) in annotations.regenerated.drain(..) {
        let appearance_id = take_object_id(next)?;
        let position = *annotations.slots.get(&planned.element_id).ok_or_else(|| {
            CoreError::Encode(
                "internal error: a redrawn mark has no place left in its page".to_string(),
            )
        })?;
        // A mark already in the array keeps its object number when it has one,
        // so replies, form fields and outlines pointing at it still resolve.
        let annotation_id = match entries[position].as_reference() {
            Some(id) => id,
            None => take_object_id(next)?,
        };
        ids.insert(planned.element_id, annotation_id);
        regenerated_originals.insert(planned.element_id, original);
        pending.push((Some(position), appearance_id, annotation_id, planned));
    }

    for (position, appearance_id, annotation_id, planned) in pending {
        let mut resources = planned.resources;
        if let Some(key) = &planned.fallback_font {
            let font_id = fallback_font_id(font_ids, key)?;
            let mut fonts = resources
                .get("Font")
                .and_then(Object::as_dict)
                .cloned()
                .unwrap_or_default();
            fonts.set(EMBEDDED_FONT, Object::Reference(font_id));
            resources.set("Font", Object::Dictionary(fonts));
        }

        let mut form = Dictionary::new();
        form.set("Type", Object::Name("XObject".to_string()));
        form.set("Subtype", Object::Name("Form".to_string()));
        form.set("FormType", Object::Integer(1));
        form.set("BBox", rect_object(planned.bbox));
        form.set("Resources", Object::Dictionary(resources));
        form.set("Length", Object::Integer(planned.appearance.len() as i64));
        objects.push((
            appearance_id,
            Object::Stream(Stream {
                dict: form,
                raw: planned.appearance,
            }),
        ));

        // A mark drawn again keeps everything about it Titan does not model:
        // its replies, its popup, whoever it was addressed to, and takes only
        // the keys the new picture describes.
        let mut dict = match regenerated_originals.remove(&planned.element_id) {
            Some(mut original) => {
                for (key, value) in planned.dict.iter() {
                    // `/NM` is this annotation's name in the document; other
                    // tooling may address it by that, so it is not Titan's to
                    // rename.
                    if key == "NM" && original.contains("NM") {
                        continue;
                    }
                    original.set(key, value.clone());
                }
                original
            }
            None => planned.dict,
        };
        if let Some(parent) = planned.reply_to {
            let target = reply_target(
                parent,
                &ids,
                &annotations.slots,
                &mut entries,
                next,
                objects,
            )?;
            dict.set("IRT", Object::Reference(target));
        }
        let mut appearance = Dictionary::new();
        appearance.set("N", Object::Reference(appearance_id));
        dict.set("AP", Object::Dictionary(appearance));
        objects.push((annotation_id, Object::Dictionary(dict)));
        match position {
            Some(position) => entries[position] = Object::Reference(annotation_id),
            None => entries.push(Object::Reference(annotation_id)),
        }
    }

    for mut planned in annotations.added_links.drain(..) {
        write_link_target(&mut planned.dict, &planned.target, page_ids, navigation)?;
        let annotation_id = take_object_id(next)?;
        objects.push((annotation_id, Object::Dictionary(planned.dict)));
        entries.push(Object::Reference(annotation_id));
    }

    if entries.is_empty() {
        page_dict.remove("Annots");
    } else {
        page_dict.set("Annots", Object::Array(entries));
    }
    Ok(())
}

fn write_link_target(
    dict: &mut Dictionary,
    target: &PdfCanvasLinkTarget,
    page_ids: &[Option<ObjectId>],
    navigation: &PdfNavigation,
) -> Result<()> {
    match target {
        PdfCanvasLinkTarget::Url(url) => {
            let mut action = Dictionary::new();
            action.set("S", Object::Name("URI".to_string()));
            action.set("URI", text_string(url));
            dict.remove("Dest");
            dict.set("A", Object::Dictionary(action));
        }
        PdfCanvasLinkTarget::Page { page_index } => {
            let page_id = page_ids
                .get(*page_index as usize)
                .copied()
                .flatten()
                .ok_or_else(|| {
                    CoreError::Encode(format!(
                        "link destination page {} has no object of its own in the saved PDF",
                        page_index + 1
                    ))
                })?;
            dict.remove("A");
            dict.set(
                "Dest",
                Object::Array(vec![
                    Object::Reference(page_id),
                    Object::Name("Fit".to_string()),
                ]),
            );
        }
        PdfCanvasLinkTarget::Named(name) => {
            dict.remove("A");
            dict.set(
                "Dest",
                if navigation.named_target_uses_pdf_name(name) {
                    Object::Name(name.clone())
                } else {
                    text_string(name)
                },
            );
        }
    }
    Ok(())
}

/// The object a reply's `/IRT` should point at.
///
/// A mark written straight into `/Annots` as a dictionary has no object number
/// for anything to reference, so replying to one **hoists** it into an object
/// of its own. That is a change to the array Titan is already rewriting, and
/// the alternative: refusing to reply to a mark because of how its author
/// happened to serialise it: is a limit the user would have no way to
/// understand.
fn reply_target(
    parent: u32,
    ids: &HashMap<u32, ObjectId>,
    slots: &HashMap<u32, usize>,
    entries: &mut [Object],
    next: &mut u32,
    objects: &mut Vec<(ObjectId, Object)>,
) -> Result<ObjectId> {
    // A mark being written in this same save already has its number.
    if let Some(id) = ids.get(&parent) {
        return Ok(*id);
    }
    let position = *slots.get(&parent).ok_or_else(|| {
        CoreError::Encode("the mark this reply answers is no longer on the page".to_string())
    })?;
    let entry = entries.get_mut(position).ok_or_else(|| {
        CoreError::Encode("the mark this reply answers is no longer on the page".to_string())
    })?;
    if let Some(id) = entry.as_reference() {
        return Ok(id);
    }
    let hoisted = take_object_id(next)?;
    objects.push((hoisted, entry.clone()));
    *entry = Object::Reference(hoisted);
    Ok(hoisted)
}

/// Append arbitrary new or replacement indirect objects, followed by a cross
/// reference section matching the source file's newest style.
/// The bytes an append produced, and the span each object occupies in them.
pub(crate) type AppendedObjects = (Vec<u8>, Vec<(ObjectId, core::ops::Range<usize>)>);

pub(crate) fn append_objects(
    document: &PdfDocument,
    original: &[u8],
    objects: Vec<(ObjectId, Object)>,
) -> Result<Vec<u8>> {
    append_objects_located(document, original, objects).map(|(bytes, _)| bytes)
}

/// [`append_objects`], and where each object landed in the bytes it returns.
///
/// # Why anything needs to know
///
/// A cryptographic signature has to be written into the file twice: once as a
/// placeholder of a known size, and again: over exactly the same bytes, so no
/// offset moves, once the digest of the finished file is known. Finding the
/// placeholder by searching for it would work until a document happened to
/// contain the same bytes somewhere else, and "until" is not a property a
/// signature may have. So the writer reports where it put things instead.
///
/// The span reported for an object starts at its `N G obj` header and ends
/// just before the next thing written, which is everything a caller needs to
/// patch inside one object and nothing outside it.
pub(crate) fn append_objects_located(
    document: &PdfDocument,
    original: &[u8],
    objects: Vec<(ObjectId, Object)>,
) -> Result<AppendedObjects> {
    append_objects_full(document, original, objects, &[])
}

/// [`append_objects`], with entries added to the trailer of the new revision.
///
/// # Why a trailer needs adding to at all
///
/// Almost everything an edit writes is an object, and an object can be
/// replaced under its own number without the trailer changing. Two things are
/// not objects: `/Root` and `/Info`. A document with no `/Info` at all, which
/// is most of them: cannot be given a title by appending an object, because
/// nothing would point at it. That is what this is for.
///
/// Keys given here override the ones carried forward from the old trailer.
pub(crate) fn append_objects_with_trailer(
    document: &PdfDocument,
    original: &[u8],
    objects: Vec<(ObjectId, Object)>,
    trailer_extra: &[(String, Object)],
) -> Result<Vec<u8>> {
    append_objects_full(document, original, objects, trailer_extra).map(|(bytes, _)| bytes)
}

fn append_objects_full(
    document: &PdfDocument,
    original: &[u8],
    objects: Vec<(ObjectId, Object)>,
    trailer_extra: &[(String, Object)],
) -> Result<AppendedObjects> {
    let mut out = original.to_vec();
    // A new object must start on its own line, and some files end without one.
    if !out.ends_with(b"\n") {
        out.push(b'\n');
    }
    let mut written: Vec<(ObjectId, usize)> = Vec::with_capacity(objects.len());
    let mut spans: Vec<(ObjectId, core::ops::Range<usize>)> =
        Vec::with_capacity(written.capacity());
    for (id, mut object) in objects {
        // Compress *before* encrypting, which is the order the format
        // specifies: `/Filter` describes what to undo after decryption, so a
        // stream is deflated and then enciphered, never the other way round.
        // `encrypt_object` resets `/Length` after itself, so the length set
        // here is correct for a plain file and correctly overwritten for a
        // protected one.
        deflate_appended_stream(&mut object);
        // In a protected document every string and stream is ciphertext, so an
        // appended object has to be too. This is the single point every new
        // object passes through, which is why the encryption belongs here
        // rather than at each of the places that build one.
        if let Some(decryptor) = document.decryptor() {
            decryptor.encrypt_one(id, &mut object);
        }
        let start = out.len();
        written.push((id, start));
        write_indirect(&mut out, id, &object);
        spans.push((id, start..out.len()));
    }

    written.sort_by_key(|(id, _)| *id);
    for duplicate in written.windows(2) {
        if duplicate[0].0 == duplicate[1].0 {
            return Err(CoreError::Encode(format!(
                "internal error: PDF object {} {} was written twice",
                duplicate[0].0 .0, duplicate[0].0 .1
            )));
        }
    }
    let next = document.max_object_number().saturating_add(1).max(
        written
            .iter()
            .map(|((number, _), _)| number.saturating_add(1))
            .max()
            .unwrap_or(0),
    );
    let size = written
        .iter()
        .map(|((number, _), _)| *number + 1)
        .max()
        .unwrap_or(next)
        .max(next);

    if document.xref_is_stream {
        write_xref_stream(document, &mut out, &written, size, next, trailer_extra)?;
    } else {
        write_xref_table(document, &mut out, &written, size, trailer_extra)?;
    }

    Ok((out, spans))
}

/// Deflate a stream this edit is appending.
///
/// # Why this is not a micro-optimisation
///
/// A content-stream edit cannot be made *inside* a stream: the whole drawing
/// program has to be written again as a new object. So every save appends a
/// full copy of the page's content, and if that copy is plaintext while the
/// original was `FlateDecode`d, a single edit inflates the page several times
/// over and each later edit re-appends the larger version. Measured before this
/// existed: 25 short text additions took a 2,948-byte fixture to **387,997
/// bytes**, and one edit's appended revision compressed 57% smaller.
///
/// Growth is still quadratic in the number of saves: that is inherent to
/// incremental update, and `optimize_pdf` is the answer to it, but the
/// constant this removes is the one a user pays on every keystroke.
///
/// # What is deliberately left alone
///
/// * **A stream that already has a `/Filter`.** Re-encoding would mean
///   prepending to a filter array, and a stream that arrived encoded was not
///   built by this edit anyway.
/// * **`/Type /XRef`.** A reader has to parse the cross-reference table before
///   it knows how to decode anything, and Titan writes that table separately in
///   any case.
/// * **`/Type /Metadata`.** The spec asks for it to stay readable by tools that
///   do not implement the document's filters at all.
/// * **Anything deflate does not actually shrink**: already-compressed image
///   data is the common case, and growing it to claim a compression is worse
///   than leaving it.
fn deflate_appended_stream(object: &mut Object) {
    let Object::Stream(stream) = object else {
        return;
    };
    if stream.dict.get("Filter").is_some() {
        return;
    }
    if let Some(Object::Name(kind)) = stream.dict.get("Type") {
        if kind == "XRef" || kind == "Metadata" {
            return;
        }
    }
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    if encoder.write_all(&stream.raw).is_err() {
        return;
    }
    let Ok(deflated) = encoder.finish() else {
        return;
    };
    if deflated.len() >= stream.raw.len() {
        return;
    }
    stream.raw = deflated;
    stream
        .dict
        .set("Filter", Object::Name("FlateDecode".to_string()));
    stream
        .dict
        .set("Length", Object::Integer(stream.raw.len() as i64));
}

fn write_indirect(out: &mut Vec<u8>, id: ObjectId, object: &Object) {
    out.extend_from_slice(format!("{} {} obj\n", id.0, id.1).as_bytes());
    write_object(object, out);
    out.extend_from_slice(b"\nendobj\n");
}

/// Group consecutive object numbers, as an xref section's subsections.
fn subsections(written: &[(ObjectId, usize)]) -> Vec<Vec<&(ObjectId, usize)>> {
    let mut out: Vec<Vec<&(ObjectId, usize)>> = Vec::new();
    for entry in written {
        match out.last_mut() {
            Some(run) if run.last().is_some_and(|last| last.0 .0 + 1 == entry.0 .0) => {
                run.push(entry)
            }
            _ => out.push(vec![entry]),
        }
    }
    out
}

/// A classic entry's offset field is exactly ten digits, and readers seek into
/// the table by multiplying a fixed 20-byte stride. An eleventh digit would
/// shift every entry after it, so the size limit is a hard one.
///
/// Typed `u64` rather than `usize` deliberately: this does not fit in a 32-bit
/// `usize`, and Titan builds for 32-bit Android. A `usize` literal here is a
/// compile error on `armeabi-v7a` and `i686` while passing on the 64-bit host.
const MAX_CLASSIC_XREF_OFFSET: u64 = 9_999_999_999;

fn write_xref_table(
    document: &PdfDocument,
    out: &mut Vec<u8>,
    written: &[(ObjectId, usize)],
    size: u32,
    trailer_extra: &[(String, Object)],
) -> Result<()> {
    let xref_offset = out.len();
    if xref_offset as u64 > MAX_CLASSIC_XREF_OFFSET
        || written
            .iter()
            .any(|(_, offset)| *offset as u64 > MAX_CLASSIC_XREF_OFFSET)
    {
        return Err(CoreError::Encode(
            "this PDF has grown past 10 GB, which its cross-reference table cannot address"
                .to_string(),
        ));
    }

    out.extend_from_slice(b"xref\n");
    for run in subsections(written) {
        out.extend_from_slice(format!("{} {}\n", run[0].0 .0, run.len()).as_bytes());
        for ((_, generation), offset) in run {
            out.extend_from_slice(format!("{offset:010} {generation:05} n \n").as_bytes());
        }
    }

    out.extend_from_slice(b"trailer\n");
    let trailer = update_trailer(document, size, out, trailer_extra);
    write_object(&Object::Dictionary(trailer), out);
    out.extend_from_slice(format!("\nstartxref\n{xref_offset}\n%%EOF\n").as_bytes());
    Ok(())
}

/// The 1.5 equivalent: the same table, as a compressed stream object.
fn write_xref_stream(
    document: &PdfDocument,
    out: &mut Vec<u8>,
    written: &[(ObjectId, usize)],
    size: u32,
    stream_number: u32,
    trailer_extra: &[(String, Object)],
) -> Result<()> {
    let xref_offset = out.len();
    let stream_id = (stream_number, 0);

    // The cross-reference stream is itself an object, and must appear in its
    // own table.
    let mut entries: Vec<(ObjectId, usize)> = written.to_vec();
    entries.push((stream_id, xref_offset));
    entries.sort_by_key(|(id, _)| *id);

    // Pick the offset width from the file it actually describes. Four bytes is
    // the usual choice and stops addressing at 4 GiB: writing a larger offset
    // through `as u32` would truncate it silently and point the entry at the
    // wrong place, which is worse than a big file.
    let widest_offset = entries
        .iter()
        .map(|(_, offset)| *offset)
        .max()
        .unwrap_or(0)
        .max(xref_offset) as u64;
    // The `*width == 8` test comes first so the shift is never 64, which would
    // panic rather than saturate. Working in `u64` also keeps `1 << 32` legal
    // on the 32-bit Android targets, where a `usize` shift of 32 panics.
    let offset_width = (4..=8usize)
        .find(|width| *width == 8 || widest_offset < (1u64 << (width * 8)))
        .unwrap_or(8);

    let mut index = Vec::new();
    let mut rows: Vec<u8> = Vec::new();
    for run in subsections(&entries) {
        index.push(Object::Integer(run[0].0 .0 as i64));
        index.push(Object::Integer(run.len() as i64));
        for ((_, generation), offset) in run {
            rows.push(1);
            let bytes = (*offset as u64).to_be_bytes();
            rows.extend_from_slice(&bytes[bytes.len() - offset_width..]);
            rows.extend_from_slice(&generation.to_be_bytes());
        }
    }

    let mut dict = update_trailer(
        document,
        size.max(stream_number.saturating_add(1)),
        out,
        trailer_extra,
    );
    dict.set("Type", Object::Name("XRef".to_string()));
    dict.set(
        "W",
        Object::Array(vec![
            Object::Integer(1),
            Object::Integer(offset_width as i64),
            Object::Integer(2),
        ]),
    );
    dict.set("Index", Object::Array(index));
    dict.set("Length", Object::Integer(rows.len() as i64));

    write_indirect(out, stream_id, &Object::Stream(Stream { dict, raw: rows }));
    out.extend_from_slice(format!("startxref\n{xref_offset}\n%%EOF\n").as_bytes());
    Ok(())
}

/// The trailer for an update: the original's, plus `/Prev` and a new `/Size`.
///
/// `seed` is the file written so far. It only feeds the new `/ID` value, so
/// that two saves of different content cannot claim to be the same revision
/// while the same edit applied twice still produces the same bytes.
fn update_trailer(
    document: &PdfDocument,
    size: u32,
    seed: &[u8],
    extra: &[(String, Object)],
) -> Dictionary {
    let mut dict = Dictionary::new();
    // Every key of the newest trailer is repeated, not just the ones Titan
    // models: a reader takes the newest section's trailer whole and does not
    // merge it with the previous one, so anything dropped here is gone from the
    // file's newest revision even though the bytes above are untouched.
    for (key, value) in document.trailer.iter() {
        if matches!(key, "Prev" | "Size" | "XRefStm") {
            continue;
        }
        // A file whose newest section is a cross-reference *stream* reads its
        // trailer from that stream's dictionary, which also says how that
        // stream's own bytes are packed: its filter, predictor, widths, length.
        // Carried into the update's section, those described bytes this writer
        // did not pack that way, so every reader rejected the update and fell
        // back to the revision before it: a W-9 filled in and saved opened
        // blank. They describe a stream, never the document, so none is kept.
        if matches!(
            key,
            "Type" | "Length" | "Filter" | "DecodeParms" | "F" | "FFilter" | "FDecodeParms" | "DL" | "W" | "Index"
        ) {
            continue;
        }
        dict.set(key, value.clone());
    }
    for (key, value) in extra {
        dict.set(key.clone(), value.clone());
    }

    // `/ID` is a pair: the first element identifies the *file* and must never
    // change once assigned, so a reader can still recognise this as the same
    // document; the second identifies this *revision*. Copying both unchanged
    // claims nothing was written. One is only invented where the file already
    // has an `/ID` to update: a file without one is left without one rather
    // than gaining structure it never had.
    if let Some(original) = document.trailer.get("ID").and_then(Object::as_array) {
        let permanent = original
            .first()
            .cloned()
            .unwrap_or_else(|| Object::String(revision_identifier(seed), StringFormat::Hex));
        dict.set(
            "ID",
            Object::Array(vec![
                permanent,
                Object::String(revision_identifier(seed), StringFormat::Hex),
            ]),
        );
    }

    dict.set(
        "Size",
        Object::Integer(size.max(document.max_object_number() + 1) as i64),
    );
    if let Some(previous) = document.last_xref_offset {
        dict.set("Prev", Object::Integer(previous as i64));
    }
    dict
}

/// A 16-byte identifier for the revision being written.
fn revision_identifier(seed: &[u8]) -> Vec<u8> {
    crate::core::hash::sha256_bytes(seed)[..16].to_vec()
}

// ---------------------------------------------------------------------------
// UTF-16 helpers
// ---------------------------------------------------------------------------

fn slice_utf16(units: &[u16], start: u32, end: u32) -> Result<String> {
    if start >= end {
        return Ok(String::new());
    }
    let (start, end) = (
        (start as usize).min(units.len()),
        (end as usize).min(units.len()),
    );
    if start >= end {
        return Ok(String::new());
    }
    String::from_utf16(&units[start..end])
        .map_err(|e| CoreError::Encode(format!("invalid UTF-16 while editing a page: {e}")))
}

fn common_prefix(a: &[u16], b: &[u16]) -> usize {
    let limit = a.len().min(b.len());
    let mut i = 0;
    while i < limit && a[i] == b[i] {
        i += 1;
    }
    if i > 0 && i < a.len() && (0xDC00..=0xDFFF).contains(&a[i]) {
        i -= 1;
    }
    i
}

fn common_suffix(a: &[u16], b: &[u16], prefix: usize) -> usize {
    let limit = (a.len() - prefix).min(b.len() - prefix);
    let mut i = 0;
    while i < limit && a[a.len() - 1 - i] == b[b.len() - 1 - i] {
        i += 1;
    }
    if i > 0 && (0xD800..=0xDBFF).contains(&a[a.len() - i]) {
        i -= 1;
    }
    i
}
