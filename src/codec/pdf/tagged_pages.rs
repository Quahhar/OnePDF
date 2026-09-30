//! A tagged PDF's structure tree, kept true when pages leave the document or
//! arrive from another one.
//!
//! The tree says what each run of a page's content *is*, a heading, a table
//! cell, a figure's description, and the order it is read in. It points at
//! pages, and pages point back into it through the parent tree, keyed by each
//! page's `/StructParents`. Removing or bringing in a page without doing the
//! same to the tree leaves it describing pages that are not there, or leaves
//! the new pages out of it.
//!
//! Page deletion, extraction, splitting and merging used to refuse any tagged
//! file instead. That did no harm to the tree, but every word processor tags
//! what it exports, so it refused nearly every real document.
//!
//! **Removing pages** prunes: content items on the removed pages leave the
//! elements that held them, an element left holding nothing leaves its parent,
//! and the removed pages' parent-tree entries go. Nothing about the pages that
//! stay changes, so their meaning and reading order survive exactly.
//!
//! **Bringing pages in** carries the source's elements for those pages across
//! with them, pruned the same way to the pages that came, and moves their
//! parent-tree keys above every key the target already uses, so the two files'
//! keys cannot collide. The source's elements join the end of the target's
//! tree, where the pages join the end of the document.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::document::PdfDocument;
use super::object::{Dictionary, Object, ObjectId, Stream};
use super::page::pages;
use crate::core::error::{CoreError, Result};

const MAX_DEPTH: usize = 128;
const MAX_NODES: usize = 250_000;

/// What an update writes so a structure tree matches its pages.
pub(crate) struct StructurePatch {
    /// Rewritten elements, copied elements, a new parent tree, the root.
    pub objects: Vec<(ObjectId, Object)>,
    /// The catalogue's new `/StructTreeRoot` value, when the catalogue itself
    /// has to change: a root held directly in it rather than as an object.
    pub catalog_value: Option<Object>,
}

/// The document's structure tree root, if it is tagged.
pub(crate) fn structure_root(document: &PdfDocument) -> Option<&Dictionary> {
    let catalog = document.catalog()?;
    document.resolve_in(catalog, "StructTreeRoot")?.as_dict()
}

// ---------------------------------------------------------------------------
// Removing pages

/// The structure tree with every content item on `removed` pages taken out.
///
/// `None` when the document is not tagged, or nothing in its tree is on those
/// pages.
pub(crate) fn prune_removed_pages(
    document: &PdfDocument,
    catalog: &Dictionary,
    removed: &HashSet<ObjectId>,
    next: &mut u32,
) -> Result<Option<StructurePatch>> {
    let Some(root_value) = catalog.get("StructTreeRoot") else {
        return Ok(None);
    };
    let Some(root) = document.resolve(root_value).as_dict() else {
        return Ok(None);
    };
    let mut pruner = Pruner::new(document, removed);
    let kids = pruner.root_kids(root)?;
    let parent_tree = parent_tree_without(document, root, removed, &pruner.removed_elements)?;
    if kids.is_none() && parent_tree.is_none() && pruner.rewritten.is_empty() {
        return Ok(None);
    }

    let mut objects: Vec<(ObjectId, Object)> = pruner.rewritten.into_iter().collect();
    let mut new_root = root.clone();
    if let Some(kids) = kids {
        new_root.set("K", kids);
    }
    if let Some(tree) = parent_tree {
        let id = take_object_id(next)?;
        objects.push((id, Object::Dictionary(tree)));
        new_root.set("ParentTree", Object::Reference(id));
    }
    Ok(Some(match root_value.as_reference() {
        Some(id) => {
            objects.push((id, Object::Dictionary(new_root)));
            StructurePatch {
                objects,
                catalog_value: None,
            }
        }
        None => StructurePatch {
            objects,
            catalog_value: Some(Object::Dictionary(new_root)),
        },
    }))
}

/// What becomes of one entry in an element's `/K`.
enum Kid {
    Keep,
    Replace(Object),
    Drop,
}

struct Children {
    changed: bool,
    /// Every kid it had is gone: an element in this state goes too.
    emptied: bool,
    value: Object,
}

struct Pruner<'a> {
    document: &'a PdfDocument,
    removed: &'a HashSet<ObjectId>,
    /// Elements that are objects of their own, rewritten where they stand.
    rewritten: BTreeMap<ObjectId, Object>,
    /// Elements that held only content on removed pages, and went with it.
    removed_elements: HashSet<ObjectId>,
    visited: HashSet<ObjectId>,
    nodes: usize,
}

impl<'a> Pruner<'a> {
    fn new(document: &'a PdfDocument, removed: &'a HashSet<ObjectId>) -> Self {
        Self {
            document,
            removed,
            rewritten: BTreeMap::new(),
            removed_elements: HashSet::new(),
            visited: HashSet::new(),
            nodes: 0,
        }
    }

    /// The root's new `/K`, if anything under it changed.
    fn root_kids(&mut self, root: &Dictionary) -> Result<Option<Object>> {
        let Some(kids) = root.get("K") else {
            return Ok(None);
        };
        let children = self.children(kids, None, 0)?;
        Ok(children.changed.then_some(children.value))
    }

    fn on_removed(&self, page: Option<ObjectId>) -> bool {
        page.is_some_and(|page| self.removed.contains(&page))
    }

    fn children(&mut self, kids: &Object, page: Option<ObjectId>, depth: usize) -> Result<Children> {
        let (items, listed) = match self.document.resolve(kids) {
            Object::Array(items) => (items.clone(), true),
            Object::Null => (Vec::new(), true),
            _ => (vec![kids.clone()], false),
        };
        let mut kept = Vec::with_capacity(items.len());
        let mut changed = false;
        for item in &items {
            match self.kid(item, page, depth + 1)? {
                Kid::Keep => kept.push(item.clone()),
                Kid::Replace(value) => {
                    changed = true;
                    kept.push(value);
                }
                Kid::Drop => changed = true,
            }
        }
        let emptied = kept.is_empty() && !items.is_empty();
        let value = if !listed && kept.len() == 1 {
            kept.remove(0)
        } else {
            Object::Array(kept)
        };
        Ok(Children {
            changed,
            emptied,
            value,
        })
    }

    fn kid(&mut self, kid: &Object, page: Option<ObjectId>, depth: usize) -> Result<Kid> {
        match kid {
            // A marked-content id, on the page its element names.
            Object::Integer(_) => Ok(if self.on_removed(page) { Kid::Drop } else { Kid::Keep }),
            Object::Reference(id) => {
                let Some(dict) = self.document.resolve(kid).as_dict() else {
                    return Ok(Kid::Keep);
                };
                if is_content_item(dict) {
                    Ok(self.item(dict, page))
                } else if is_element(dict) {
                    self.element(Some(*id), dict, page, depth)
                } else {
                    Ok(Kid::Keep)
                }
            }
            Object::Dictionary(dict) => {
                if is_content_item(dict) {
                    Ok(self.item(dict, page))
                } else if is_element(dict) {
                    self.element(None, dict, page, depth)
                } else {
                    Ok(Kid::Keep)
                }
            }
            _ => Ok(Kid::Keep),
        }
    }

    /// A marked-content or object reference: on its own page, or else its
    /// element's.
    fn item(&self, dict: &Dictionary, page: Option<ObjectId>) -> Kid {
        let own = dict.get("Pg").and_then(Object::as_reference).or(page);
        if self.on_removed(own) {
            Kid::Drop
        } else {
            Kid::Keep
        }
    }

    fn element(
        &mut self,
        id: Option<ObjectId>,
        dict: &Dictionary,
        inherited: Option<ObjectId>,
        depth: usize,
    ) -> Result<Kid> {
        if depth > MAX_DEPTH {
            return Err(CoreError::Encode(
                "the tagged-PDF structure tree is nested too deeply to update for a page change"
                    .to_string(),
            ));
        }
        if let Some(id) = id {
            // Reached twice, through sharing or a cycle: left as it is the
            // second time, rather than walked forever.
            if !self.visited.insert(id) {
                return Ok(Kid::Keep);
            }
        }
        self.nodes += 1;
        if self.nodes > MAX_NODES {
            return Err(CoreError::Encode(
                "the tagged-PDF structure tree is too large to update for a page change"
                    .to_string(),
            ));
        }
        let own = dict.get("Pg").and_then(Object::as_reference);
        let Some(kids) = dict.get("K") else {
            // Nothing inside it: it goes only with a page it names.
            return Ok(if self.on_removed(own) {
                self.drop_element(id)
            } else {
                Kid::Keep
            });
        };
        let children = self.children(kids, own.or(inherited), depth)?;
        if children.emptied {
            return Ok(self.drop_element(id));
        }
        if !children.changed {
            return Ok(Kid::Keep);
        }
        let mut rewritten = dict.clone();
        rewritten.set("K", children.value);
        Ok(match id {
            Some(id) => {
                self.rewritten.insert(id, Object::Dictionary(rewritten));
                Kid::Keep
            }
            None => Kid::Replace(Object::Dictionary(rewritten)),
        })
    }

    fn drop_element(&mut self, id: Option<ObjectId>) -> Kid {
        if let Some(id) = id {
            self.removed_elements.insert(id);
        }
        Kid::Drop
    }
}

fn is_content_item(dict: &Dictionary) -> bool {
    matches!(dict.type_name(), Some("MCR" | "OBJR"))
}

fn is_element(dict: &Dictionary) -> bool {
    dict.contains("S") && matches!(dict.type_name(), None | Some("StructElem"))
}

/// The parent tree without the removed pages' entries, and with every
/// reference to a removed element made null. `None` if nothing changed.
fn parent_tree_without(
    document: &PdfDocument,
    root: &Dictionary,
    removed_pages: &HashSet<ObjectId>,
    removed_elements: &HashSet<ObjectId>,
) -> Result<Option<Dictionary>> {
    let Some(tree) = root.get("ParentTree") else {
        return Ok(None);
    };
    let mut entries = BTreeMap::new();
    number_tree_entries(document, tree, 0, &mut entries)?;
    let mut changed = false;
    for page in removed_pages {
        for key in structure_keys_of_page(document, *page) {
            changed |= entries.remove(&key).is_some();
        }
    }
    for value in entries.values_mut() {
        if let Some(cleaned) = without_elements(document, value, removed_elements) {
            *value = cleaned;
            changed = true;
        }
    }
    Ok(changed.then(|| number_tree(entries)))
}

/// The parent-tree keys a page holds: its own, and its annotations'.
fn structure_keys_of_page(document: &PdfDocument, page: ObjectId) -> Vec<i64> {
    let Some(dict) = document.get(page).map(|object| document.resolve(object)).and_then(Object::as_dict)
    else {
        return Vec::new();
    };
    let mut keys: Vec<i64> = document
        .resolve_in(dict, "StructParents")
        .and_then(Object::as_i64)
        .into_iter()
        .collect();
    if let Some(annotations) = document.resolve_in(dict, "Annots").and_then(Object::as_array) {
        for annotation in annotations {
            if let Some(key) = document
                .resolve(annotation)
                .as_dict()
                .and_then(|annotation| document.resolve_in(annotation, "StructParent"))
                .and_then(Object::as_i64)
            {
                keys.push(key);
            }
        }
    }
    keys
}

/// A parent-tree value with references to removed elements made null, if it
/// had any.
fn without_elements(
    document: &PdfDocument,
    value: &Object,
    removed: &HashSet<ObjectId>,
) -> Option<Object> {
    if removed.is_empty() {
        return None;
    }
    let nulled = |items: &[Object]| -> Option<Object> {
        items
            .iter()
            .any(|item| item.as_reference().is_some_and(|id| removed.contains(&id)))
            .then(|| {
                Object::Array(
                    items
                        .iter()
                        .map(|item| match item.as_reference() {
                            Some(id) if removed.contains(&id) => Object::Null,
                            _ => item.clone(),
                        })
                        .collect(),
                )
            })
    };
    match value {
        Object::Reference(id) if removed.contains(id) => Some(Object::Null),
        // A page's entry is usually an array held as an object of its own.
        Object::Reference(_) => document.resolve(value).as_array().and_then(nulled),
        Object::Array(items) => nulled(items),
        _ => None,
    }
}

/// Every entry of a number tree, however many levels it has.
fn number_tree_entries(
    document: &PdfDocument,
    source: &Object,
    depth: usize,
    out: &mut BTreeMap<i64, Object>,
) -> Result<()> {
    if depth > MAX_DEPTH {
        return Err(CoreError::Decode(
            "the tagged-PDF parent tree is nested too deeply".to_string(),
        ));
    }
    let Some(dict) = document.resolve(source).as_dict() else {
        return Ok(());
    };
    if let Some(nums) = document.resolve_in(dict, "Nums").and_then(Object::as_array) {
        for pair in nums.chunks_exact(2) {
            if let Some(key) = pair[0].as_i64() {
                out.insert(key, pair[1].clone());
            }
        }
    }
    if let Some(kids) = document.resolve_in(dict, "Kids").and_then(Object::as_array) {
        for kid in kids {
            number_tree_entries(document, kid, depth + 1, out)?;
        }
    }
    Ok(())
}

/// A one-level number tree: correct for any size, and what every reader reads.
fn number_tree(entries: BTreeMap<i64, Object>) -> Dictionary {
    let mut nums = Vec::with_capacity(entries.len() * 2);
    for (key, value) in entries {
        nums.push(Object::Integer(key));
        nums.push(value);
    }
    let mut tree = Dictionary::new();
    tree.set("Nums", Object::Array(nums));
    tree
}

// ---------------------------------------------------------------------------
// Bringing pages in

/// The first parent-tree key nothing in `root`'s tree uses: where keys
/// brought in from another file start.
pub(crate) fn next_structure_key(document: &PdfDocument, root: &Dictionary) -> Result<i64> {
    let declared = document
        .resolve_in(root, "ParentTreeNextKey")
        .and_then(Object::as_i64)
        .unwrap_or(0);
    let mut entries = BTreeMap::new();
    if let Some(tree) = root.get("ParentTree") {
        number_tree_entries(document, tree, 0, &mut entries)?;
    }
    let used = entries.keys().next_back().map_or(0, |key| key + 1);
    Ok(declared.max(used).max(0))
}

/// The pages brought in, and where their tags go.
pub(crate) struct Import<'a> {
    pub source: &'a PdfDocument,
    pub target: &'a PdfDocument,
    pub target_catalog: &'a Dictionary,
    /// Each imported source page, and its (first) copy in the target.
    pub pages: &'a HashMap<ObjectId, ObjectId>,
    /// Every other object the pages' copies brought: annotations, forms.
    pub copied: &'a HashMap<ObjectId, ObjectId>,
    /// Added to every parent-tree key the copies carry.
    pub offset: i64,
}

/// The source's structure for the imported pages, copied into the target's
/// tree. `None` when there is nothing to carry.
pub(crate) fn import_structure(import: &Import<'_>, next: &mut u32) -> Result<Option<StructurePatch>> {
    let (Some(source_catalog), Some(target_root_value)) =
        (import.source.catalog(), import.target_catalog.get("StructTreeRoot"))
    else {
        return Ok(None);
    };
    let Some(source_root_value) = source_catalog.get("StructTreeRoot") else {
        return Ok(None);
    };
    let (Some(source_root), Some(target_root)) = (
        import.source.resolve(source_root_value).as_dict(),
        import.target.resolve(target_root_value).as_dict(),
    ) else {
        return Ok(None);
    };

    // The source's tree, pruned to the pages that came.
    let not_imported: HashSet<ObjectId> = pages(import.source)
        .iter()
        .filter_map(|page| page.id)
        .filter(|id| !import.pages.contains_key(id))
        .collect();
    let mut pruner = Pruner::new(import.source, &not_imported);
    let kids = match pruner.root_kids(source_root)? {
        Some(kids) => kids,
        None => source_root.get("K").cloned().unwrap_or(Object::Array(Vec::new())),
    };

    let mut catalog_value = None;
    let target_root_id = match target_root_value.as_reference() {
        Some(id) => id,
        None => {
            // A root held in the catalogue cannot be pointed at by the
            // elements' `/P`; it becomes an object of its own.
            let id = take_object_id(next)?;
            catalog_value = Some(Object::Reference(id));
            id
        }
    };
    let mut mapping: HashMap<ObjectId, ObjectId> = import.copied.clone();
    mapping.extend(import.pages.iter().map(|(source, target)| (*source, *target)));
    if let Some(source_root_id) = source_root_value.as_reference() {
        mapping.insert(source_root_id, target_root_id);
    }
    let mut cloner = StructureCloner {
        source: import.source,
        overrides: &pruner.rewritten,
        removed: &pruner.removed_elements,
        not_imported: &not_imported,
        offset: import.offset,
        mapping,
        objects: Vec::new(),
        next,
        nodes: 0,
    };
    let copied_kids: Vec<Object> = match import.source.resolve(&kids) {
        Object::Array(items) => items.clone(),
        Object::Null => Vec::new(),
        _ => vec![kids.clone()],
    }
    .iter()
    .map(|kid| cloner.clone_object(kid, 0))
    .collect::<Result<_>>()?;

    // The imported copies' parent-tree entries, moved up by the offset.
    let mut source_entries = BTreeMap::new();
    if let Some(tree) = source_root.get("ParentTree") {
        number_tree_entries(import.source, tree, 0, &mut source_entries)?;
    }
    let mut imported_keys: HashSet<i64> = HashSet::new();
    for source_page in import.pages.keys() {
        imported_keys.extend(structure_keys_of_page(import.source, *source_page));
    }
    for source_id in import.copied.keys() {
        if let Some(key) = import
            .source
            .get(*source_id)
            .and_then(|object| match import.source.resolve(object) {
                Object::Dictionary(dict) => Some(dict),
                Object::Stream(stream) => Some(&stream.dict),
                _ => None,
            })
            .and_then(|dict| {
                dict.get("StructParents")
                    .or_else(|| dict.get("StructParent"))
                    .and_then(Object::as_i64)
            })
        {
            imported_keys.insert(key);
        }
    }
    let mut target_entries = BTreeMap::new();
    if let Some(tree) = target_root.get("ParentTree") {
        number_tree_entries(import.target, tree, 0, &mut target_entries)?;
    }
    let mut highest = next_structure_key(import.target, target_root)? - 1;
    for (key, value) in source_entries {
        if !imported_keys.contains(&key) {
            continue;
        }
        let moved = key.checked_add(import.offset).ok_or_else(|| {
            CoreError::Encode("the merged structure tree has run out of parent-tree keys".to_string())
        })?;
        highest = highest.max(moved);
        target_entries.insert(moved, cloner.clone_object(&value, 0)?);
    }

    // Role and class maps: the target's own names win where both define one.
    let mut new_root = target_root.clone();
    for key in ["RoleMap", "ClassMap"] {
        let Some(source_map) = import.source.resolve_in(source_root, key).and_then(Object::as_dict)
        else {
            continue;
        };
        let mut merged = import
            .target
            .resolve_in(target_root, key)
            .and_then(Object::as_dict)
            .cloned()
            .unwrap_or_default();
        for (name, value) in source_map.iter() {
            if !merged.contains(name) {
                merged.set(name, cloner.clone_object(value, 0)?);
            }
        }
        new_root.set(key, Object::Dictionary(merged));
    }
    let mut objects = cloner.objects;

    let mut all_kids: Vec<Object> = match import.target.resolve_in(target_root, "K") {
        Some(Object::Array(items)) => items.clone(),
        Some(_) => target_root.get("K").cloned().into_iter().collect(),
        None => Vec::new(),
    };
    all_kids.extend(copied_kids);
    new_root.set("K", Object::Array(all_kids));
    let tree_id = take_object_id(next)?;
    objects.push((tree_id, Object::Dictionary(number_tree(target_entries))));
    new_root.set("ParentTree", Object::Reference(tree_id));
    new_root.set("ParentTreeNextKey", Object::Integer(highest + 1));
    objects.push((target_root_id, Object::Dictionary(new_root)));
    Ok(Some(StructurePatch {
        objects,
        catalog_value,
    }))
}

/// Copies the source's structure elements, and whatever they reach, into the
/// target: pages and objects the page copies already brought map to those
/// copies, removed elements and pages that did not come become null, and
/// every parent-tree key moves up by the offset.
struct StructureCloner<'a> {
    source: &'a PdfDocument,
    overrides: &'a BTreeMap<ObjectId, Object>,
    removed: &'a HashSet<ObjectId>,
    not_imported: &'a HashSet<ObjectId>,
    offset: i64,
    mapping: HashMap<ObjectId, ObjectId>,
    objects: Vec<(ObjectId, Object)>,
    next: &'a mut u32,
    nodes: usize,
}

impl StructureCloner<'_> {
    fn clone_object(&mut self, object: &Object, depth: usize) -> Result<Object> {
        if depth > MAX_DEPTH {
            return Err(CoreError::Encode(
                "the tagged-PDF structure being merged is nested too deeply".to_string(),
            ));
        }
        match object {
            Object::Array(items) => Ok(Object::Array(
                items
                    .iter()
                    .map(|item| self.clone_object(item, depth + 1))
                    .collect::<Result<_>>()?,
            )),
            Object::Dictionary(dict) => Ok(Object::Dictionary(self.clone_dictionary(dict, depth + 1)?)),
            Object::Stream(stream) => Ok(Object::Stream(Stream {
                dict: self.clone_dictionary(&stream.dict, depth + 1)?,
                raw: stream.raw.clone(),
            })),
            Object::Reference(id) => self.clone_reference(*id, depth + 1),
            other => Ok(other.clone()),
        }
    }

    fn clone_dictionary(&mut self, dict: &Dictionary, depth: usize) -> Result<Dictionary> {
        let mut cloned = Dictionary::new();
        for (key, value) in dict.iter() {
            let value = match (key, value.as_i64()) {
                ("StructParents" | "StructParent", Some(parent)) => Object::Integer(parent + self.offset),
                _ => self.clone_object(value, depth + 1)?,
            };
            cloned.set(key, value);
        }
        Ok(cloned)
    }

    fn clone_reference(&mut self, id: ObjectId, depth: usize) -> Result<Object> {
        if let Some(target) = self.mapping.get(&id) {
            return Ok(Object::Reference(*target));
        }
        if self.removed.contains(&id) || self.not_imported.contains(&id) {
            return Ok(Object::Null);
        }
        self.nodes += 1;
        if self.nodes > MAX_NODES {
            return Err(CoreError::Encode(
                "the tagged-PDF structure being merged is too large".to_string(),
            ));
        }
        let target = take_object_id(self.next)?;
        self.mapping.insert(id, target);
        let source = self
            .overrides
            .get(&id)
            .or_else(|| self.source.get(id))
            .cloned()
            .unwrap_or(Object::Null);
        let cloned = self.clone_object(&source, depth + 1)?;
        self.objects.push((target, cloned));
        Ok(Object::Reference(target))
    }
}

fn take_object_id(next: &mut u32) -> Result<ObjectId> {
    let id = (*next, 0);
    *next = next.checked_add(1).ok_or_else(|| {
        CoreError::Encode("the PDF has no object numbers left for this page change".to_string())
    })?;
    Ok(id)
}
