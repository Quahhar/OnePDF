//! Page-level operations whose inputs or outputs are whole PDF byte strings.
//!
//! Import and merge cross document boundaries, so they cannot be canvas-only
//! mutations: Flutter owns both source byte strings and Rust returns a new
//! target revision. Every target save is still an incremental update; source
//! objects are deep-cloned under fresh numbers so no reference can collide with
//! an object that was already in the target.

use std::collections::{HashMap, HashSet};

use super::canvas::PdfCanvasBounds;
use super::document::PdfDocument;
use super::object::{Dictionary, Object, ObjectId, Stream};
use super::page::{pages, Page, Rect};
use crate::core::error::{CoreError, Result};

const MAX_IMPORTED_OBJECTS: usize = 250_000;
const MAX_IMPORT_DEPTH: usize = 128;
const MAX_IMPORTED_STREAM_BYTES: usize = 512 * 1024 * 1024;

/// Crop a page to a rectangle in its current displayed coordinate space.
pub fn crop_page(
    bytes: &[u8],
    password: &str,
    page_index: u32,
    bounds: PdfCanvasBounds,
) -> Result<Vec<u8>> {
    validate_crop(bounds)?;
    let document = PdfDocument::parse_with_password(bytes, password)?;
    super::edit::ensure_incremental_source(&document)?;
    let page = pages(&document)
        .into_iter()
        .find(|page| page.index as u32 == page_index)
        .ok_or_else(|| CoreError::OutOfBounds {
            start: page_index as usize,
            end: page_index as usize + 1,
            len: pages(&document).len(),
        })?;
    let (width, height) = page.display_size();
    if bounds.left < 0.0
        || bounds.top < 0.0
        || bounds.left + bounds.width > width
        || bounds.top + bounds.height > height
    {
        return Err(CoreError::Encode(format!(
            "the crop rectangle must stay inside the displayed page ({width:.2} × {height:.2} points)"
        )));
    }
    let page_id = page.id.ok_or_else(|| {
        CoreError::Encode(
            "that page has no object of its own in the PDF, so its crop box cannot be replaced"
                .to_string(),
        )
    })?;
    let corners = [
        display_to_user(&page, bounds.left, bounds.top),
        display_to_user(&page, bounds.left + bounds.width, bounds.top),
        display_to_user(
            &page,
            bounds.left + bounds.width,
            bounds.top + bounds.height,
        ),
        display_to_user(&page, bounds.left, bounds.top + bounds.height),
    ];
    let crop = Rect {
        x0: corners
            .iter()
            .map(|point| point.0)
            .fold(f64::INFINITY, f64::min),
        y0: corners
            .iter()
            .map(|point| point.1)
            .fold(f64::INFINITY, f64::min),
        x1: corners
            .iter()
            .map(|point| point.0)
            .fold(f64::NEG_INFINITY, f64::max),
        y1: corners
            .iter()
            .map(|point| point.1)
            .fold(f64::NEG_INFINITY, f64::max),
    };
    let mut dictionary = page.dict.clone();
    dictionary.set("CropBox", rect_object(crop));
    // The thumbnail is a cached rendering of the old visible rectangle. Its
    // target object remains in the old revision, but the new page must not keep
    // pointing at a picture of the wrong crop.
    dictionary.remove("Thumb");
    super::edit::append_objects(
        &document,
        bytes,
        vec![(page_id, Object::Dictionary(dictionary))],
    )
}

/// Copy one page within a document and insert the copy at `at`.
pub fn duplicate_page(bytes: &[u8], password: &str, page_index: u32, at: u32) -> Result<Vec<u8>> {
    import_pages(bytes, password, bytes, password, &[page_index], at)
}

/// Import selected source pages into a target PDF.
///
/// `source_pages` are inserted in caller order and may repeat. Repetition is a
/// real duplicate here, unlike extraction's set-selection contract.
pub fn import_pages(
    target: &[u8],
    target_password: &str,
    source: &[u8],
    source_password: &str,
    source_pages: &[u32],
    at: u32,
) -> Result<Vec<u8>> {
    if source_pages.is_empty() {
        return Err(CoreError::Encode(
            "at least one source page is required for an import".to_string(),
        ));
    }
    let target_document = PdfDocument::parse_with_password(target, target_password)?;
    super::edit::ensure_incremental_source(&target_document)?;
    if let Some(reason) = super::edit::page_restructure_refusal(&target_document) {
        return Err(CoreError::Encode(reason));
    }
    let mut source_bytes = std::borrow::Cow::Borrowed(source);
    let mut source_document = PdfDocument::parse_with_password(&source_bytes, source_password)?;
    if source_document.recovered || source_document.last_xref_offset.is_none() {
        // A damaged file is repaired first, as one opened to be edited is
        // (`Document::open_with_password`), and its pages come from the repair.
        if let Ok(Some(repaired)) = super::optimize::repair_pdf(&source_bytes, source_password) {
            source_document = PdfDocument::parse_with_password(&repaired, source_password)?;
            source_bytes = std::borrow::Cow::Owned(repaired);
        }
    }
    // A form's fields live in its catalogue, which pages copied into another
    // file cannot bring. Its pages come flattened instead, the fields drawn as
    // they are filled in, rather than not at all.
    let has_widgets = pages(&source_document)
        .iter()
        .any(|page| validate_importable_page(&source_document, page).is_err());
    if has_widgets {
        if let Ok(flat) = super::flatten::flatten_pdf_with_password(&source_bytes, source_password) {
            source_document = PdfDocument::parse_with_password(&flat.bytes, source_password)?;
        }
    }
    if source_document.recovered || source_document.last_xref_offset.is_none() {
        return Err(CoreError::Encode(
            "pages cannot be imported from a damaged PDF opened through object recovery"
                .to_string(),
        ));
    }
    let target_pages = pages(&target_document);
    if at as usize > target_pages.len() {
        return Err(CoreError::OutOfBounds {
            start: at as usize,
            end: at as usize,
            len: target_pages.len() + 1,
        });
    }
    let source_all_pages = pages(&source_document);
    let selected: Vec<&Page> = source_pages
        .iter()
        .map(|index| {
            source_all_pages
                .get(*index as usize)
                .ok_or_else(|| CoreError::OutOfBounds {
                    start: *index as usize,
                    end: *index as usize + 1,
                    len: source_all_pages.len(),
                })
        })
        .collect::<Result<_>>()?;
    for page in &selected {
        validate_importable_page(&source_document, page)?;
    }
    // Tags travel with the pages when both files are tagged: the copies'
    // parent-tree keys move above every key the target uses. Into an untagged
    // file the copies go untagged, as the rest of that file is.
    let carry_tags = super::tagged_pages::structure_root(&target_document).is_some()
        && super::tagged_pages::structure_root(&source_document).is_some();
    let offset = match super::tagged_pages::structure_root(&target_document) {
        Some(root) if carry_tags => super::tagged_pages::next_structure_key(&target_document, root)?,
        _ => 0,
    };
    let mut copied: HashMap<ObjectId, ObjectId> = HashMap::new();
    let mut tagged_copies: HashSet<ObjectId> = HashSet::new();

    let root_id = target_document
        .trailer
        .get("Root")
        .and_then(Object::as_reference)
        .ok_or_else(|| {
            CoreError::Encode("the target PDF catalogue is not an object".to_string())
        })?;
    let mut catalog = target_document
        .catalog()
        .cloned()
        .ok_or_else(|| CoreError::Encode("the target PDF has no catalogue".to_string()))?;
    let mut page_tree = catalog
        .get("Pages")
        .map(|value| target_document.resolve(value))
        .and_then(Object::as_dict)
        .cloned()
        .ok_or_else(|| CoreError::Encode("the target PDF has no usable page tree".to_string()))?;

    let mut next = target_document
        .max_object_number()
        .checked_add(1)
        .ok_or_else(|| {
            CoreError::Encode(
                "the target PDF has no object numbers left for imported pages".to_string(),
            )
        })?;
    let page_tree_id = take_object_id(&mut next)?;
    let source_page_ids: HashSet<ObjectId> =
        source_all_pages.iter().filter_map(|page| page.id).collect();
    let mut objects = Vec::new();
    let imported_page_ids: Vec<ObjectId> = (0..selected.len())
        .map(|_| take_object_id(&mut next))
        .collect::<Result<_>>()?;
    let mut selected_page_mapping = HashMap::new();
    for (page, target_id) in selected.iter().zip(&imported_page_ids) {
        if let Some(source_id) = page.id {
            selected_page_mapping.entry(source_id).or_insert(*target_id);
        }
    }

    // What the pages share, their fonts and pictures, is copied once: the
    // first copy of every page clones through one mapping. Each page cloning
    // its own made a 12-page document's fonts arrive 12 times, and a merge of
    // three CVs and a proposal weigh 1.6 MB where its sources were 450 KB. A
    // repeated source page is a separate copy, so a repeat gets an independent
    // clone context and object graph.
    let mut shared: HashMap<ObjectId, ObjectId> = HashMap::new();
    for (source_page, page_id) in selected.into_iter().zip(imported_page_ids.iter().copied()) {
        // Only a page's first copy is in the carried tree; a repeat would
        // claim the same content twice, so it goes untagged.
        let first_copy = source_page
            .id
            .is_some_and(|id| selected_page_mapping.get(&id) == Some(&page_id));
        let structure = if carry_tags && first_copy {
            StructureKeys::MoveBy(offset)
        } else {
            StructureKeys::Strip
        };
        let mut context = CloneContext {
            source: &source_document,
            source_page_ids: &source_page_ids,
            selected_page_mapping: &selected_page_mapping,
            current_source_page: source_page.id,
            current_target_page: page_id,
            mapping: if first_copy {
                std::mem::take(&mut shared)
            } else {
                HashMap::new()
            },
            objects: Vec::new(),
            next: &mut next,
            stream_bytes: 0,
            structure,
        };
        if let Some(source_id) = source_page.id {
            context.mapping.insert(source_id, page_id);
        }
        let mut source_dictionary = source_page.dict.clone();
        super::edit::materialize_inherited_page_values(
            &source_document,
            &mut source_dictionary,
            source_page,
        );
        source_dictionary.remove("Parent");
        let mut cloned = context.clone_dictionary(&source_dictionary, 0)?;
        cloned.set("Type", Object::Name("Page".to_string()));
        cloned.set("Parent", Object::Reference(page_tree_id));
        if matches!(structure, StructureKeys::MoveBy(_)) {
            tagged_copies.insert(page_id);
        }
        if first_copy {
            shared = std::mem::take(&mut context.mapping);
        }
        objects.append(&mut context.objects);
        objects.push((page_id, Object::Dictionary(cloned)));
    }
    if carry_tags {
        // Every object the first copies brought, for the tags to point at.
        copied = shared;
    }

    let mut page_ids = Vec::with_capacity(target_pages.len() + imported_page_ids.len());
    for (position, page) in target_pages.iter().enumerate() {
        if position == at as usize {
            page_ids.extend(imported_page_ids.iter().copied());
        }
        let id = page.id.ok_or_else(|| {
            CoreError::Encode(
                "the target page tree contains a direct page that cannot be reparented safely"
                    .to_string(),
            )
        })?;
        let mut dictionary = page.dict.clone();
        super::edit::materialize_inherited_page_values(&target_document, &mut dictionary, page);
        dictionary.set("Parent", Object::Reference(page_tree_id));
        objects.push((id, Object::Dictionary(dictionary)));
        page_ids.push(id);
    }
    if at as usize == target_pages.len() {
        page_ids.extend(imported_page_ids.iter().copied());
    }
    page_tree.set("Type", Object::Name("Pages".to_string()));
    page_tree.set("Count", Object::Integer(page_ids.len() as i64));
    page_tree.set(
        "Kids",
        Object::Array(page_ids.iter().copied().map(Object::Reference).collect()),
    );
    objects.push((page_tree_id, Object::Dictionary(page_tree)));
    catalog.set("Pages", Object::Reference(page_tree_id));
    if carry_tags {
        let pages: HashMap<ObjectId, ObjectId> = selected_page_mapping
            .iter()
            .filter(|(_, target)| tagged_copies.contains(target))
            .map(|(source, target)| (*source, *target))
            .collect();
        let import = super::tagged_pages::Import {
            source: &source_document,
            target: &target_document,
            target_catalog: &catalog,
            pages: &pages,
            copied: &copied,
            offset,
        };
        if let Some(patch) = super::tagged_pages::import_structure(&import, &mut next)? {
            objects.extend(patch.objects);
            if let Some(value) = patch.catalog_value {
                catalog.set("StructTreeRoot", value);
            }
        }
    }
    // The target's pages keep their labels; the pages brought in continue the
    // numbering of the page before them (page_labels.rs).
    if catalog.contains("PageLabels") {
        if let Some(before) = super::page_labels::read(&target_document, target_pages.len()) {
            let at = at as usize;
            let order: Vec<Option<usize>> = (0..at)
                .map(Some)
                .chain(std::iter::repeat_n(None, imported_page_ids.len()))
                .chain((at..target_pages.len()).map(Some))
                .collect();
            catalog.set(
                "PageLabels",
                super::page_labels::tree(&super::page_labels::moved(&before, &order)),
            );
        }
    }
    objects.push((root_id, Object::Dictionary(catalog)));
    objects.sort_by_key(|(id, _)| *id);
    super::edit::append_objects(&target_document, target, objects)
}

/// Append every page of each later document to the first document.
pub fn merge_documents(documents: &[Vec<u8>]) -> Result<Vec<u8>> {
    let inputs: Vec<(Vec<u8>, String)> = documents
        .iter()
        .cloned()
        .map(|bytes| (bytes, String::new()))
        .collect();
    merge_documents_with_passwords(&inputs)
}

pub fn merge_documents_with_passwords(documents: &[(Vec<u8>, String)]) -> Result<Vec<u8>> {
    let Some((first, first_password)) = documents.first() else {
        return Err(CoreError::Encode(
            "at least one PDF is required for a merge".to_string(),
        ));
    };
    let mut merged = first.clone();
    for (source, source_password) in &documents[1..] {
        let target_count =
            pages(&PdfDocument::parse_with_password(&merged, first_password)?).len() as u32;
        let source_count =
            pages(&PdfDocument::parse_with_password(source, source_password)?).len() as u32;
        let selection: Vec<u32> = (0..source_count).collect();
        merged = import_pages(
            &merged,
            first_password,
            source,
            source_password,
            &selection,
            target_count,
        )?;
    }
    Ok(merged)
}

fn validate_crop(bounds: PdfCanvasBounds) -> Result<()> {
    if !bounds.left.is_finite()
        || !bounds.top.is_finite()
        || !bounds.width.is_finite()
        || !bounds.height.is_finite()
        || bounds.width <= 0.0
        || bounds.height <= 0.0
    {
        return Err(CoreError::Encode(
            "a PDF crop rectangle must have finite coordinates and positive width and height"
                .to_string(),
        ));
    }
    Ok(())
}

fn display_to_user(page: &Page, x: f64, y: f64) -> (f64, f64) {
    let crop = page.crop_box;
    let unit = page.user_unit;
    let crop_width = crop.width() * unit;
    let crop_height = crop.height() * unit;
    let (horizontal, vertical) = match page.rotate.rem_euclid(360) {
        90 => (y, crop_height - x),
        180 => (crop_width - x, crop_height - y),
        270 => (crop_width - y, x),
        _ => (x, y),
    };
    (crop.x0 + horizontal / unit, crop.y1 - vertical / unit)
}

fn validate_importable_page(document: &PdfDocument, page: &Page) -> Result<()> {
    if let Some(annotations) = document
        .resolve_in(&page.dict, "Annots")
        .and_then(Object::as_array)
    {
        for annotation in annotations {
            if document
                .resolve(annotation)
                .as_dict()
                .and_then(|dictionary| dictionary.get("Subtype"))
                .and_then(Object::as_name)
                == Some("Widget")
            {
                return Err(CoreError::Encode(
                    "that source page contains form widgets; import the flattened form so its catalogue field tree cannot be left behind"
                        .to_string(),
                ));
            }
        }
    }
    Ok(())
}

/// What a copied page does with its parent-tree keys (`/StructParents` on the
/// page and its forms, `/StructParent` on its annotations).
#[derive(Clone, Copy)]
enum StructureKeys {
    /// Its tags come too: every key moves up by this much.
    MoveBy(i64),
    /// It arrives untagged: the keys would point into a tree it is not in.
    Strip,
}

struct CloneContext<'a> {
    source: &'a PdfDocument,
    source_page_ids: &'a HashSet<ObjectId>,
    selected_page_mapping: &'a HashMap<ObjectId, ObjectId>,
    current_source_page: Option<ObjectId>,
    current_target_page: ObjectId,
    mapping: HashMap<ObjectId, ObjectId>,
    objects: Vec<(ObjectId, Object)>,
    next: &'a mut u32,
    stream_bytes: usize,
    structure: StructureKeys,
}

impl CloneContext<'_> {
    fn clone_object(&mut self, object: &Object, depth: usize) -> Result<Object> {
        if depth > MAX_IMPORT_DEPTH {
            return Err(CoreError::Encode(
                "the imported page's object graph is too deeply nested".to_string(),
            ));
        }
        match object {
            Object::Array(values) => Ok(Object::Array(
                values
                    .iter()
                    .map(|value| self.clone_object(value, depth + 1))
                    .collect::<Result<_>>()?,
            )),
            Object::Dictionary(dictionary) => Ok(Object::Dictionary(
                self.clone_dictionary(dictionary, depth + 1)?,
            )),
            Object::Stream(stream) => {
                self.stream_bytes =
                    self.stream_bytes
                        .checked_add(stream.raw.len())
                        .ok_or_else(|| {
                            CoreError::Encode("imported stream sizes overflow".to_string())
                        })?;
                if self.stream_bytes > MAX_IMPORTED_STREAM_BYTES {
                    return Err(CoreError::Encode(format!(
                        "the imported page references more than {} MiB of stream data",
                        MAX_IMPORTED_STREAM_BYTES / (1024 * 1024)
                    )));
                }
                Ok(Object::Stream(Stream {
                    dict: self.clone_dictionary(&stream.dict, depth + 1)?,
                    raw: stream.raw.clone(),
                }))
            }
            Object::Reference(source_id) => self.clone_reference(*source_id, depth + 1),
            value => Ok(value.clone()),
        }
    }

    fn clone_dictionary(&mut self, dictionary: &Dictionary, depth: usize) -> Result<Dictionary> {
        let mut cloned = Dictionary::new();
        for (name, value) in dictionary.iter() {
            if matches!(name, "StructParents" | "StructParent") {
                if let (StructureKeys::MoveBy(offset), Some(key)) = (self.structure, value.as_i64()) {
                    cloned.set(name, Object::Integer(key + offset));
                }
                continue;
            }
            cloned.set(name, self.clone_object(value, depth + 1)?);
        }
        Ok(cloned)
    }

    fn clone_reference(&mut self, source_id: ObjectId, depth: usize) -> Result<Object> {
        if self.source_page_ids.contains(&source_id) {
            if self.current_source_page == Some(source_id) {
                return Ok(Object::Reference(self.current_target_page));
            }
            if let Some(target_id) = self.selected_page_mapping.get(&source_id) {
                return Ok(Object::Reference(*target_id));
            }
            return Err(CoreError::Encode(
                "the imported page contains an action or annotation targeting a source page that is not part of this copy"
                    .to_string(),
            ));
        }
        if let Some(target_id) = self.mapping.get(&source_id) {
            return Ok(Object::Reference(*target_id));
        }
        if self.mapping.len() >= MAX_IMPORTED_OBJECTS {
            return Err(CoreError::Encode(format!(
                "the imported page references more than {MAX_IMPORTED_OBJECTS} PDF objects"
            )));
        }
        let target_id = take_object_id(self.next)?;
        self.mapping.insert(source_id, target_id);
        let source = self.source.get(source_id).ok_or_else(|| {
            CoreError::Encode(format!(
                "the imported page references missing object {} {}",
                source_id.0, source_id.1
            ))
        })?;
        let cloned = self.clone_object(source, depth + 1)?;
        self.objects.push((target_id, cloned));
        Ok(Object::Reference(target_id))
    }
}

fn take_object_id(next: &mut u32) -> Result<ObjectId> {
    let id = (*next, 0);
    *next = next.checked_add(1).ok_or_else(|| {
        CoreError::Encode(
            "the target PDF has no object numbers left for this page operation".to_string(),
        )
    })?;
    Ok(id)
}

fn rect_object(rect: Rect) -> Object {
    Object::Array(vec![
        Object::Real(rect.x0),
        Object::Real(rect.y0),
        Object::Real(rect.x1),
        Object::Real(rect.y1),
    ])
}
