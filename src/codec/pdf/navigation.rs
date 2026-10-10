//! Links outside page content: outlines and named destinations.
//!
//! Both structures live in the catalogue rather than in a page's drawing
//! program. Editing them follows the same residue rule as annotations: source
//! dictionaries are cloned and only the keys Titan owns are overlaid, so
//! colour, style, vendor metadata and destination view parameters survive.

use std::collections::{HashMap, HashSet};

use super::annot::{read_text_string, text_string};
use super::canvas::PdfCanvasLinkTarget;
use super::document::PdfDocument;
use super::object::{Dictionary, Object, ObjectId};
use super::page::pages;
use crate::core::error::{CoreError, Result};

const MAX_BOOKMARKS: usize = 100_000;
const MAX_OUTLINE_DEPTH: usize = 64;
const MAX_DESTINATIONS: usize = 100_000;
const MAX_DESTINATION_DEPTH: usize = 64;
const MAX_NAVIGATION_TEXT_UTF16: usize = 4_096;

/// One row in the bookmark tree. `parent_id` and `sibling_index` describe the
/// tree without recursively copying every descendant across the bridge.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfBookmark {
    pub id: u32,
    pub parent_id: Option<u32>,
    pub sibling_index: u32,
    pub title: String,
    pub target: Option<PdfCanvasLinkTarget>,
    pub open: bool,
    pub(crate) source_id: Option<ObjectId>,
    pub(crate) source_dict: Option<Dictionary>,
    pub(crate) target_modified: bool,
}

/// A catalogue name that resolves to a page destination.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfNamedDestination {
    pub name: String,
    pub page_index: Option<u32>,
    /// The value used by the modern `/Names << /Dests ... >>` tree, or by a
    /// legacy `/Dests` dictionary when that is the only definition. It stays
    /// byte-for-byte intact until the user explicitly retargets the name.
    pub(crate) source_value: Option<Object>,
    /// A second copy is needed when a file defines this name in the legacy
    /// catalogue dictionary as well as in the modern name tree. Name objects
    /// resolve through the former and strings through the latter, so dropping
    /// either representation can break links that still exist elsewhere.
    pub(crate) legacy_source_value: Option<Object>,
    /// Whether the name exists in the modern `/Names/Dests` tree. A named
    /// target must be written as a string for that tree and as a PDF Name for
    /// a legacy-only catalogue dictionary.
    pub(crate) has_modern_source: bool,
    pub(crate) target_modified: bool,
}

/// Navigation state held beside the positioned page model.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfNavigation {
    pub bookmarks: Vec<PdfBookmark>,
    pub named_destinations: Vec<PdfNamedDestination>,
    next_bookmark_id: u32,
    outline_root_id: Option<ObjectId>,
    outline_root_dict: Option<Dictionary>,
    outline_edit_refusal: Option<String>,
    destination_edit_refusal: Option<String>,
    unknown_outline_targets: bool,
    unknown_destination_targets: bool,
    opaque_named_references: HashSet<String>,
}

impl PdfNavigation {
    /// Why this document's outline cannot be edited, if it cannot.
    ///
    /// A host asks *before* offering to add a bookmark. Without this the only
    /// way to find out was to try, and the refusal arrived wrapped in
    /// whatever the attempt was doing: "could not encode this document:
    /// could not decode this file: a PDF bookmark has no readable /Title",
    /// which names neither the bookmark nor anything the reader can do.
    pub fn outline_refusal(&self) -> Option<&str> {
        self.outline_edit_refusal.as_deref()
    }

    /// Why this document's named destinations cannot be edited, if they
    /// cannot.
    pub fn destination_refusal(&self) -> Option<&str> {
        self.destination_edit_refusal.as_deref()
    }

    pub fn read(document: &PdfDocument) -> Self {
        let page_indices: HashMap<ObjectId, u32> = pages(document)
            .into_iter()
            .filter_map(|page| page.id.map(|id| (id, page.index as u32)))
            .collect();
        let (bookmarks, next_bookmark_id, outline_root_id, outline_root_dict, outline_error) =
            read_outlines(document, &page_indices);
        let (named_destinations, destination_error) =
            read_named_destinations(document, &page_indices);
        let unknown_outline_targets = bookmarks.iter().any(|bookmark| {
            bookmark.target.is_none()
                && bookmark
                    .source_dict
                    .as_ref()
                    .is_some_and(|dict| dict.contains("Dest") || dict.contains("A"))
        });
        let unknown_destination_targets = named_destinations
            .iter()
            .any(|destination| destination.page_index.is_none());
        let opaque_named_references =
            opaque_named_references(document, &bookmarks, outline_error.is_none());
        Self {
            bookmarks,
            named_destinations,
            next_bookmark_id,
            outline_root_id,
            outline_root_dict,
            outline_edit_refusal: outline_error,
            destination_edit_refusal: destination_error,
            unknown_outline_targets,
            unknown_destination_targets,
            opaque_named_references,
        }
    }

    pub(crate) fn file_changed_from(&self, baseline: &Self) -> bool {
        bookmarks_changed(&baseline.bookmarks, &self.bookmarks)
            || destinations_changed(&baseline.named_destinations, &self.named_destinations)
    }

    pub(crate) fn remap_pages(&mut self, map: impl Fn(u32) -> u32 + Copy) {
        for bookmark in &mut self.bookmarks {
            if let Some(PdfCanvasLinkTarget::Page { page_index }) = &mut bookmark.target {
                *page_index = map(*page_index);
            }
        }
        for destination in &mut self.named_destinations {
            if let Some(page_index) = &mut destination.page_index {
                *page_index = map(*page_index);
            }
        }
    }

    pub(crate) fn page_delete_refusal(&self, page_index: u32) -> Option<String> {
        if self.outline_edit_refusal.is_some() || self.unknown_outline_targets {
            return Some(
                "page deletion is refused because the PDF has a bookmark destination Titan cannot resolve safely"
                    .to_string(),
            );
        }
        if self.destination_edit_refusal.is_some() || self.unknown_destination_targets {
            return Some(
                "page deletion is refused because the PDF has a named destination Titan cannot resolve safely"
                    .to_string(),
            );
        }
        if self.bookmarks.iter().any(|bookmark| {
            matches!(
                bookmark.target,
                Some(PdfCanvasLinkTarget::Page { page_index: target }) if target == page_index
            )
        }) {
            return Some(
                "that page is still the destination of a bookmark; retarget or remove the bookmark before deleting the page"
                    .to_string(),
            );
        }
        self.named_destinations
            .iter()
            .any(|destination| destination.page_index == Some(page_index))
            .then(|| {
                "that page is still a named destination; retarget or remove the destination before deleting the page"
                    .to_string()
            })
    }

    pub(crate) fn add_bookmark(
        &mut self,
        parent_id: Option<u32>,
        sibling_index: u32,
        title: String,
        target: PdfCanvasLinkTarget,
        open: bool,
    ) -> Result<PdfBookmark> {
        self.require_outline_editable()?;
        validate_navigation_text(&title, "bookmark title")?;
        if let Some(parent) = parent_id {
            self.bookmark(parent)?;
        }
        let sibling_count = self.sibling_count(parent_id);
        if sibling_index > sibling_count {
            return Err(CoreError::OutOfBounds {
                start: sibling_index as usize,
                end: sibling_index as usize,
                len: sibling_count.saturating_add(1) as usize,
            });
        }
        let id = self.next_bookmark_id;
        self.next_bookmark_id = self.next_bookmark_id.checked_add(1).ok_or_else(|| {
            CoreError::Encode("this PDF has no bookmark ids left in this session".to_string())
        })?;
        self.shift_siblings(parent_id, sibling_index, 1);
        let bookmark = PdfBookmark {
            id,
            parent_id,
            sibling_index,
            title,
            target: Some(target),
            open,
            source_id: None,
            source_dict: None,
            target_modified: true,
        };
        self.bookmarks.push(bookmark.clone());
        Ok(bookmark)
    }

    pub(crate) fn rename_bookmark(&mut self, id: u32, title: String) -> Result<PdfBookmark> {
        self.require_outline_editable()?;
        validate_navigation_text(&title, "bookmark title")?;
        let bookmark = self.bookmark_mut(id)?;
        bookmark.title = title;
        Ok(bookmark.clone())
    }

    pub(crate) fn set_bookmark_target(
        &mut self,
        id: u32,
        target: PdfCanvasLinkTarget,
    ) -> Result<PdfBookmark> {
        self.require_outline_editable()?;
        if self.bookmark(id)?.target.as_ref() == Some(&target) {
            return Ok(self.bookmark(id)?.clone());
        }
        let bookmark = self.bookmark_mut(id)?;
        bookmark.target = Some(target);
        bookmark.target_modified = true;
        Ok(bookmark.clone())
    }

    pub(crate) fn set_bookmark_open(&mut self, id: u32, open: bool) -> Result<PdfBookmark> {
        self.require_outline_editable()?;
        let bookmark = self.bookmark_mut(id)?;
        bookmark.open = open;
        Ok(bookmark.clone())
    }

    pub(crate) fn reorder_bookmark(
        &mut self,
        id: u32,
        parent_id: Option<u32>,
        sibling_index: u32,
    ) -> Result<PdfBookmark> {
        self.require_outline_editable()?;
        let bookmark = self.bookmark(id)?.clone();
        if parent_id == Some(id) || parent_id.is_some_and(|parent| self.is_descendant(parent, id)) {
            return Err(CoreError::Encode(
                "a bookmark cannot be moved inside itself or one of its descendants".to_string(),
            ));
        }
        if let Some(parent) = parent_id {
            self.bookmark(parent)?;
        }
        let target_count = self
            .sibling_count(parent_id)
            .saturating_sub(u32::from(bookmark.parent_id == parent_id));
        if sibling_index > target_count {
            return Err(CoreError::OutOfBounds {
                start: sibling_index as usize,
                end: sibling_index as usize,
                len: target_count.saturating_add(1) as usize,
            });
        }
        if bookmark.parent_id == parent_id && bookmark.sibling_index == sibling_index {
            return Ok(bookmark);
        }
        self.close_sibling_gap(bookmark.parent_id, bookmark.sibling_index);
        self.shift_siblings(parent_id, sibling_index, 1);
        let moved = self.bookmark_mut(id)?;
        moved.parent_id = parent_id;
        moved.sibling_index = sibling_index;
        Ok(moved.clone())
    }

    pub(crate) fn delete_bookmark(&mut self, id: u32) -> Result<()> {
        self.require_outline_editable()?;
        let bookmark = self.bookmark(id)?.clone();
        let mut removed = HashSet::from([id]);
        loop {
            let before = removed.len();
            for child in &self.bookmarks {
                if child
                    .parent_id
                    .is_some_and(|parent| removed.contains(&parent))
                {
                    removed.insert(child.id);
                }
            }
            if removed.len() == before {
                break;
            }
        }
        self.bookmarks
            .retain(|candidate| !removed.contains(&candidate.id));
        self.close_sibling_gap(bookmark.parent_id, bookmark.sibling_index);
        Ok(())
    }

    pub(crate) fn add_named_destination(
        &mut self,
        name: String,
        page_index: u32,
    ) -> Result<PdfNamedDestination> {
        self.require_destinations_editable()?;
        validate_navigation_text(&name, "destination name")?;
        if self
            .named_destinations
            .iter()
            .any(|destination| destination.name == name)
        {
            return Err(CoreError::Encode(format!(
                "a named destination called {name:?} already exists"
            )));
        }
        let destination = PdfNamedDestination {
            name,
            page_index: Some(page_index),
            source_value: None,
            legacy_source_value: None,
            has_modern_source: true,
            target_modified: true,
        };
        self.named_destinations.push(destination.clone());
        Ok(destination)
    }

    pub(crate) fn rename_named_destination(
        &mut self,
        old_name: &str,
        new_name: String,
    ) -> Result<PdfNamedDestination> {
        self.require_destinations_editable()?;
        validate_navigation_text(&new_name, "destination name")?;
        if old_name != new_name && self.opaque_named_references.contains(old_name) {
            return Err(CoreError::Encode(format!(
                "named destination {old_name:?} is used by another PDF action or structure Titan cannot rewrite safely"
            )));
        }
        if old_name != new_name
            && self
                .named_destinations
                .iter()
                .any(|destination| destination.name == new_name)
        {
            return Err(CoreError::Encode(format!(
                "a named destination called {new_name:?} already exists"
            )));
        }
        let destination = self.named_destination_mut(old_name)?;
        if destination.name == new_name {
            return Ok(destination.clone());
        }
        destination.name = new_name;
        destination.has_modern_source = true;
        Ok(destination.clone())
    }

    pub(crate) fn set_named_destination_page(
        &mut self,
        name: &str,
        page_index: u32,
    ) -> Result<PdfNamedDestination> {
        self.require_destinations_editable()?;
        if self
            .named_destinations
            .iter()
            .find(|destination| destination.name == name)
            .is_some_and(|destination| destination.page_index == Some(page_index))
        {
            return self
                .named_destinations
                .iter()
                .find(|destination| destination.name == name)
                .cloned()
                .ok_or_else(|| {
                    CoreError::Decode(format!("PDF has no named destination called {name:?}"))
                });
        }
        let destination = self.named_destination_mut(name)?;
        destination.page_index = Some(page_index);
        destination.has_modern_source = true;
        destination.target_modified = true;
        Ok(destination.clone())
    }

    pub(crate) fn delete_named_destination(&mut self, name: &str) -> Result<()> {
        self.require_destinations_editable()?;
        if self.opaque_named_references.contains(name) {
            return Err(CoreError::Encode(format!(
                "named destination {name:?} is used by another PDF action or structure Titan cannot rewrite safely"
            )));
        }
        let position = self
            .named_destinations
            .iter()
            .position(|destination| destination.name == name)
            .ok_or_else(|| {
                CoreError::Decode(format!("PDF has no named destination called {name:?}"))
            })?;
        self.named_destinations.remove(position);
        Ok(())
    }

    fn require_outline_editable(&self) -> Result<()> {
        match &self.outline_edit_refusal {
            Some(reason) => Err(CoreError::Encode(reason.clone())),
            None => Ok(()),
        }
    }

    fn require_destinations_editable(&self) -> Result<()> {
        match &self.destination_edit_refusal {
            Some(reason) => Err(CoreError::Encode(reason.clone())),
            None => Ok(()),
        }
    }

    pub(crate) fn named_target_uses_pdf_name(&self, name: &str) -> bool {
        self.named_destinations
            .iter()
            .find(|destination| destination.name == name)
            .is_some_and(|destination| {
                destination.legacy_source_value.is_some() && !destination.has_modern_source
            })
    }

    fn bookmark(&self, id: u32) -> Result<&PdfBookmark> {
        self.bookmarks
            .iter()
            .find(|bookmark| bookmark.id == id)
            .ok_or_else(|| CoreError::Decode(format!("PDF has no bookmark with id {id}")))
    }

    fn bookmark_mut(&mut self, id: u32) -> Result<&mut PdfBookmark> {
        self.bookmarks
            .iter_mut()
            .find(|bookmark| bookmark.id == id)
            .ok_or_else(|| CoreError::Decode(format!("PDF has no bookmark with id {id}")))
    }

    fn named_destination_mut(&mut self, name: &str) -> Result<&mut PdfNamedDestination> {
        self.named_destinations
            .iter_mut()
            .find(|destination| destination.name == name)
            .ok_or_else(|| {
                CoreError::Decode(format!("PDF has no named destination called {name:?}"))
            })
    }

    fn sibling_count(&self, parent_id: Option<u32>) -> u32 {
        self.bookmarks
            .iter()
            .filter(|bookmark| bookmark.parent_id == parent_id)
            .count()
            .try_into()
            .unwrap_or(u32::MAX)
    }

    fn shift_siblings(&mut self, parent_id: Option<u32>, from: u32, by: u32) {
        for sibling in &mut self.bookmarks {
            if sibling.parent_id == parent_id && sibling.sibling_index >= from {
                sibling.sibling_index = sibling.sibling_index.saturating_add(by);
            }
        }
    }

    fn close_sibling_gap(&mut self, parent_id: Option<u32>, removed: u32) {
        for sibling in &mut self.bookmarks {
            if sibling.parent_id == parent_id && sibling.sibling_index > removed {
                sibling.sibling_index -= 1;
            }
        }
    }

    fn is_descendant(&self, candidate: u32, ancestor: u32) -> bool {
        let mut cursor = Some(candidate);
        let mut visited = HashSet::new();
        while let Some(id) = cursor {
            if id == ancestor {
                return true;
            }
            if !visited.insert(id) {
                return true;
            }
            cursor = self
                .bookmarks
                .iter()
                .find(|bookmark| bookmark.id == id)
                .and_then(|bookmark| bookmark.parent_id);
        }
        false
    }
}

fn validate_navigation_text(text: &str, what: &str) -> Result<()> {
    if text.is_empty()
        || text.contains('\0')
        || text.encode_utf16().count() > MAX_NAVIGATION_TEXT_UTF16
    {
        return Err(CoreError::Decode(format!(
            "a PDF {what} must be between 1 and {MAX_NAVIGATION_TEXT_UTF16} UTF-16 code units and contain no null character"
        )));
    }
    Ok(())
}

fn bookmarks_changed(before: &[PdfBookmark], after: &[PdfBookmark]) -> bool {
    if before.len() != after.len() {
        return true;
    }
    before.iter().any(|left| {
        let Some(right) = after.iter().find(|right| right.id == left.id) else {
            return true;
        };
        left.parent_id != right.parent_id
            || left.sibling_index != right.sibling_index
            || left.title != right.title
            || left.open != right.open
            || left.target_modified != right.target_modified
            || (right.target_modified && left.target != right.target)
    })
}

fn destinations_changed(before: &[PdfNamedDestination], after: &[PdfNamedDestination]) -> bool {
    if before.len() != after.len() {
        return true;
    }
    before.iter().zip(after).any(|(left, right)| {
        left.name != right.name
            || left.target_modified != right.target_modified
            || left.has_modern_source != right.has_modern_source
            || (right.target_modified && left.page_index != right.page_index)
    })
}

fn read_outlines(
    document: &PdfDocument,
    page_indices: &HashMap<ObjectId, u32>,
) -> (
    Vec<PdfBookmark>,
    u32,
    Option<ObjectId>,
    Option<Dictionary>,
    Option<String>,
) {
    let Some(root_object) = document
        .catalog()
        .and_then(|catalog| catalog.get("Outlines"))
    else {
        return (Vec::new(), 1, None, None, None);
    };
    let root_id = root_object.as_reference();
    let Some(root) = document.resolve(root_object).as_dict().cloned() else {
        return (
            Vec::new(),
            1,
            root_id,
            None,
            Some("this PDF's /Outlines entry is not a dictionary".to_string()),
        );
    };
    let Some(first) = root.get("First") else {
        return (Vec::new(), 1, root_id, Some(root), None);
    };
    let mut reader = OutlineReader {
        document,
        page_indices,
        bookmarks: Vec::new(),
        visited: HashSet::new(),
        next_id: 1,
    };
    let result = reader.read_siblings(first, None, root_id, 0);
    let error = result.err().map(|error| error.to_string());
    if error.is_some() {
        return (Vec::new(), 1, root_id, Some(root), error);
    }
    (reader.bookmarks, reader.next_id, root_id, Some(root), None)
}

struct OutlineReader<'a> {
    document: &'a PdfDocument,
    page_indices: &'a HashMap<ObjectId, u32>,
    bookmarks: Vec<PdfBookmark>,
    visited: HashSet<ObjectId>,
    next_id: u32,
}

impl OutlineReader<'_> {
    fn read_siblings(
        &mut self,
        first: &Object,
        parent_id: Option<u32>,
        expected_parent: Option<ObjectId>,
        depth: usize,
    ) -> Result<()> {
        if depth > MAX_OUTLINE_DEPTH {
            return Err(CoreError::Decode(
                "the PDF bookmark tree is nested too deeply to edit safely".to_string(),
            ));
        }
        let mut current = Some(first.clone());
        let mut sibling_index = 0u32;
        while let Some(object) = current {
            if self.bookmarks.len() >= MAX_BOOKMARKS {
                return Err(CoreError::Decode(
                    "the PDF has too many bookmarks to edit safely".to_string(),
                ));
            }
            let source_id = object.as_reference();
            if let Some(id) = source_id {
                if !self.visited.insert(id) {
                    return Err(CoreError::Decode(
                        "the PDF bookmark tree contains a cycle".to_string(),
                    ));
                }
            }
            let dict = self
                .document
                .resolve(&object)
                .as_dict()
                .cloned()
                .ok_or_else(|| {
                    CoreError::Decode("a PDF bookmark is not a dictionary".to_string())
                })?;
            if let (Some(expected), Some(actual)) = (
                expected_parent,
                dict.get("Parent").and_then(Object::as_reference),
            ) {
                if expected != actual {
                    return Err(CoreError::Decode(
                        "the PDF bookmark tree has a child whose /Parent points somewhere else"
                            .to_string(),
                    ));
                }
            }
            let title = dict
                .get("Title")
                .map(|value| self.document.resolve(value))
                .and_then(Object::as_bytes)
                .and_then(read_text_string)
                .ok_or_else(|| {
                    // Name the object. A refusal a user cannot act on is a
                    // refusal they can only report, and "a PDF bookmark" in a
                    // file with two hundred of them names none of them.
                    let which = match source_id {
                        Some((number, generation)) => format!("{number} {generation} R"),
                        None => "written inline".to_string(),
                    };
                    let has = match dict.get("Title") {
                        None => "it has no /Title at all".to_string(),
                        Some(value) => format!(
                            "its /Title is {}",
                            match self.document.resolve(value) {
                                Object::String(..) => "a string this engine could not decode",
                                Object::Null => "null",
                                Object::Name(..) => "a name, not a string",
                                _ => "not a string",
                            }
                        ),
                    };
                    CoreError::Decode(format!(
                        "the bookmark at {which} has no readable /Title: {has}"
                    ))
                })?;
            let id = self.next_id;
            self.next_id = self.next_id.checked_add(1).ok_or_else(|| {
                CoreError::Decode("the PDF has too many bookmark ids".to_string())
            })?;
            let target = dictionary_target(self.document, &dict, self.page_indices);
            let open = dict.get("Count").and_then(Object::as_i64).unwrap_or(0) >= 0;
            self.bookmarks.push(PdfBookmark {
                id,
                parent_id,
                sibling_index,
                title,
                target,
                open,
                source_id,
                source_dict: Some(dict.clone()),
                target_modified: false,
            });
            if let Some(child) = dict.get("First") {
                self.read_siblings(child, Some(id), source_id, depth + 1)?;
            }
            current = dict.get("Next").cloned();
            sibling_index = sibling_index.saturating_add(1);
        }
        Ok(())
    }
}

fn read_named_destinations(
    document: &PdfDocument,
    page_indices: &HashMap<ObjectId, u32>,
) -> (Vec<PdfNamedDestination>, Option<String>) {
    let Some(catalog) = document.catalog() else {
        return (Vec::new(), None);
    };
    let mut out = Vec::new();
    let mut error = None;
    if let Some(legacy_object) = catalog.get("Dests") {
        match document.resolve(legacy_object).as_dict() {
            Some(legacy) => {
                for (name, value) in legacy.iter() {
                    if out.len() >= MAX_DESTINATIONS {
                        error = Some(
                            "the PDF has too many named destinations to edit safely".to_string(),
                        );
                        break;
                    }
                    out.push(PdfNamedDestination {
                        name: name.to_string(),
                        page_index: destination_page(document, value, page_indices),
                        source_value: Some(value.clone()),
                        legacy_source_value: Some(value.clone()),
                        has_modern_source: false,
                        target_modified: false,
                    });
                }
            }
            None => {
                error = Some("this PDF's catalogue /Dests entry is not a dictionary".to_string());
            }
        }
    }
    let mut modern_destinations = Vec::new();
    if let Some(names_object) = catalog.get("Names") {
        match document.resolve(names_object).as_dict() {
            Some(names) => {
                if let Some(root) = names.get("Dests") {
                    let mut visited = HashSet::new();
                    if let Err(reason) = read_destination_node(
                        document,
                        root,
                        page_indices,
                        0,
                        &mut visited,
                        &mut modern_destinations,
                    ) {
                        error = Some(reason.to_string());
                    }
                }
            }
            None => {
                error = Some("this PDF's catalogue /Names entry is not a dictionary".to_string());
            }
        }
    }
    for modern in modern_destinations {
        if let Some(existing) = out
            .iter_mut()
            .find(|destination| destination.name == modern.name)
        {
            if existing.has_modern_source {
                error = Some(
                    "the PDF defines the same modern named destination more than once, so editing it would be ambiguous"
                        .to_string(),
                );
                continue;
            }
            if existing.page_index.is_none()
                || modern.page_index.is_none()
                || existing.page_index != modern.page_index
            {
                error = Some(format!(
                    "the PDF's legacy and modern definitions of named destination {:?} do not resolve to the same page",
                    modern.name
                ));
            }
            existing.source_value = modern.source_value;
            existing.has_modern_source = true;
        } else if out.len() >= MAX_DESTINATIONS {
            error = Some("the PDF has too many named destinations to edit safely".to_string());
            break;
        } else {
            out.push(modern);
        }
    }
    out.sort_by(|left, right| left.name.cmp(&right.name));
    (out, error)
}

fn read_destination_node(
    document: &PdfDocument,
    object: &Object,
    page_indices: &HashMap<ObjectId, u32>,
    depth: usize,
    visited: &mut HashSet<ObjectId>,
    out: &mut Vec<PdfNamedDestination>,
) -> Result<()> {
    if depth > MAX_DESTINATION_DEPTH {
        return Err(CoreError::Decode(
            "the PDF named-destination tree is nested too deeply to edit safely".to_string(),
        ));
    }
    if out.len() > MAX_DESTINATIONS {
        return Err(CoreError::Decode(
            "the PDF has too many named destinations to edit safely".to_string(),
        ));
    }
    if let Some(id) = object.as_reference() {
        if !visited.insert(id) {
            return Err(CoreError::Decode(
                "the PDF named-destination tree contains a cycle".to_string(),
            ));
        }
    }
    let dict = document.resolve(object).as_dict().ok_or_else(|| {
        CoreError::Decode("a PDF named-destination node is not a dictionary".to_string())
    })?;
    if depth > 0
        && dict
            .iter()
            .any(|(key, _)| !matches!(key, "Kids" | "Names" | "Limits"))
    {
        return Err(CoreError::Encode(
            "a child of this PDF's named-destination tree carries private keys Titan cannot relocate safely"
                .to_string(),
        ));
    }
    if let Some(names) = document
        .resolve_in(dict, "Names")
        .and_then(Object::as_array)
    {
        if names.len() % 2 != 0 {
            return Err(CoreError::Decode(
                "a PDF named-destination leaf has an odd /Names array".to_string(),
            ));
        }
        for pair in names.chunks_exact(2) {
            let name = document
                .resolve(&pair[0])
                .as_bytes()
                .and_then(read_text_string)
                .ok_or_else(|| {
                    CoreError::Decode(
                        "a PDF named destination has no readable string name".to_string(),
                    )
                })?;
            out.push(PdfNamedDestination {
                name,
                page_index: destination_page(document, &pair[1], page_indices),
                source_value: Some(pair[1].clone()),
                legacy_source_value: None,
                has_modern_source: true,
                target_modified: false,
            });
        }
    }
    if let Some(kids) = document.resolve_in(dict, "Kids").and_then(Object::as_array) {
        for kid in kids {
            read_destination_node(document, kid, page_indices, depth + 1, visited, out)?;
        }
    }
    Ok(())
}

/// Find name-based destinations used outside the links and outline rows Titan
/// models. Renaming a catalogue entry without rewriting one of these would
/// leave a valid-looking action aimed at a name that no longer exists.
fn opaque_named_references(
    document: &PdfDocument,
    bookmarks: &[PdfBookmark],
    outlines_were_read: bool,
) -> HashSet<String> {
    let outline_ids: HashSet<ObjectId> = bookmarks
        .iter()
        .filter_map(|bookmark| bookmark.source_id)
        .collect();
    let direct_outlines: Vec<&Dictionary> = bookmarks
        .iter()
        .filter(|bookmark| bookmark.source_id.is_none())
        .filter_map(|bookmark| bookmark.source_dict.as_ref())
        .collect();

    let mut modeled_action_uses: HashMap<ObjectId, usize> = HashMap::new();
    if outlines_were_read {
        for bookmark in bookmarks {
            collect_supported_action_reference(
                document,
                bookmark.source_dict.as_ref(),
                &mut modeled_action_uses,
            );
        }
    }
    for (_, object) in document.objects() {
        collect_link_action_references(document, object, 0, &mut modeled_action_uses);
    }

    // An indirect action may be shared. Replacing the `/A` in one modeled link
    // makes the old object unreachable from that link, but it is still live if
    // anything else points at it, so only wholly modeled uses may be skipped.
    let mut reference_counts = HashMap::new();
    for (_, object) in document.objects() {
        count_references(object, 0, &mut reference_counts);
    }
    for (_, value) in document.trailer.iter() {
        count_references(value, 0, &mut reference_counts);
    }
    let modeled_action_ids: HashSet<ObjectId> = modeled_action_uses
        .into_iter()
        .filter_map(|(id, uses)| (reference_counts.get(&id).copied() == Some(uses)).then_some(id))
        .collect();

    let mut out = HashSet::new();
    for (id, object) in document.objects() {
        if outline_ids.contains(&id) || modeled_action_ids.contains(&id) {
            continue;
        }
        scan_opaque_navigation_object(document, object, &direct_outlines, 0, &mut out);
    }
    out
}

fn collect_supported_action_reference(
    document: &PdfDocument,
    dict: Option<&Dictionary>,
    uses: &mut HashMap<ObjectId, usize>,
) {
    let Some(action) = dict.and_then(|dict| dict.get("A")) else {
        return;
    };
    let Some(id) = action.as_reference() else {
        return;
    };
    if supported_primary_action(document, action) {
        *uses.entry(id).or_default() += 1;
    }
}

fn collect_link_action_references(
    document: &PdfDocument,
    object: &Object,
    depth: usize,
    uses: &mut HashMap<ObjectId, usize>,
) {
    if depth > 64 {
        return;
    }
    match object {
        Object::Array(values) => {
            for value in values {
                collect_link_action_references(document, value, depth + 1, uses);
            }
        }
        Object::Dictionary(dict) => {
            if dict.get("Subtype").and_then(Object::as_name) == Some("Link") {
                collect_supported_action_reference(document, Some(dict), uses);
            }
            for (_, value) in dict.iter() {
                collect_link_action_references(document, value, depth + 1, uses);
            }
        }
        Object::Stream(stream) => {
            for (_, value) in stream.dict.iter() {
                collect_link_action_references(document, value, depth + 1, uses);
            }
        }
        _ => {}
    }
}

fn count_references(object: &Object, depth: usize, counts: &mut HashMap<ObjectId, usize>) {
    if depth > 64 {
        return;
    }
    match object {
        Object::Reference(id) => *counts.entry(*id).or_default() += 1,
        Object::Array(values) => {
            for value in values {
                count_references(value, depth + 1, counts);
            }
        }
        Object::Dictionary(dict) => {
            for (_, value) in dict.iter() {
                count_references(value, depth + 1, counts);
            }
        }
        Object::Stream(stream) => {
            for (_, value) in stream.dict.iter() {
                count_references(value, depth + 1, counts);
            }
        }
        _ => {}
    }
}

fn scan_opaque_navigation_object(
    document: &PdfDocument,
    object: &Object,
    direct_outlines: &[&Dictionary],
    depth: usize,
    out: &mut HashSet<String>,
) {
    if depth > 64 {
        return;
    }
    match object {
        Object::Array(values) => {
            for value in values {
                scan_opaque_navigation_object(document, value, direct_outlines, depth + 1, out);
            }
        }
        Object::Dictionary(dict) => {
            scan_opaque_navigation_dictionary(document, dict, direct_outlines, depth, out)
        }
        Object::Stream(stream) => {
            scan_opaque_navigation_dictionary(document, &stream.dict, direct_outlines, depth, out)
        }
        // Indirect objects are scanned once from the object table. Following a
        // reference here would count the same action through every owner and
        // turn cycles in damaged files into recursion.
        _ => {}
    }
}

fn scan_opaque_navigation_dictionary(
    document: &PdfDocument,
    dict: &Dictionary,
    direct_outlines: &[&Dictionary],
    depth: usize,
    out: &mut HashSet<String>,
) {
    if direct_outlines.contains(&dict) {
        return;
    }
    let link = dict.get("Subtype").and_then(Object::as_name) == Some("Link");
    let go_to_action = dict.get("S").and_then(Object::as_name) == Some("GoTo");
    for (key, value) in dict.iter() {
        let modeled_link_entry =
            link && (key == "Dest" || (key == "A" && supported_primary_action(document, value)));
        if modeled_link_entry {
            continue;
        }
        if matches!(key, "Dest" | "OpenAction")
            || (key == "D" && (go_to_action || !dict.contains("S")))
        {
            if let Some(name) = named_reference(document, value) {
                out.insert(name);
            }
        }
        scan_opaque_navigation_object(document, value, direct_outlines, depth + 1, out);
    }
}

fn supported_primary_action(document: &PdfDocument, object: &Object) -> bool {
    document
        .resolve(object)
        .as_dict()
        .and_then(|dict| dict.get("S"))
        .and_then(Object::as_name)
        .is_some_and(|kind| matches!(kind, "GoTo" | "URI"))
}

fn named_reference(document: &PdfDocument, object: &Object) -> Option<String> {
    match document.resolve(object) {
        Object::Name(name) => Some(name.clone()),
        Object::String(bytes, _) => read_text_string(bytes),
        _ => None,
    }
}

fn dictionary_target(
    document: &PdfDocument,
    dict: &Dictionary,
    page_indices: &HashMap<ObjectId, u32>,
) -> Option<PdfCanvasLinkTarget> {
    if let Some(action) = dict
        .get("A")
        .map(|value| document.resolve(value))
        .and_then(Object::as_dict)
    {
        return match action.get("S").and_then(Object::as_name) {
            Some("URI") => action
                .get("URI")
                .map(|value| document.resolve(value))
                .and_then(Object::as_bytes)
                .and_then(read_text_string)
                .map(PdfCanvasLinkTarget::Url),
            Some("GoTo") => action
                .get("D")
                .and_then(|value| destination_target(document, value, page_indices)),
            _ => None,
        };
    }
    dict.get("Dest")
        .and_then(|value| destination_target(document, value, page_indices))
}

fn destination_target(
    document: &PdfDocument,
    object: &Object,
    page_indices: &HashMap<ObjectId, u32>,
) -> Option<PdfCanvasLinkTarget> {
    match document.resolve(object) {
        Object::Array(values) => values
            .first()
            .and_then(Object::as_reference)
            .and_then(|id| page_indices.get(&id).copied())
            .map(|page_index| PdfCanvasLinkTarget::Page { page_index }),
        Object::Dictionary(dict) => dict
            .get("D")
            .and_then(|value| destination_target(document, value, page_indices)),
        Object::Name(name) => Some(PdfCanvasLinkTarget::Named(name.clone())),
        Object::String(bytes, _) => read_text_string(bytes).map(PdfCanvasLinkTarget::Named),
        _ => None,
    }
}

fn destination_page(
    document: &PdfDocument,
    object: &Object,
    page_indices: &HashMap<ObjectId, u32>,
) -> Option<u32> {
    match destination_target(document, object, page_indices) {
        Some(PdfCanvasLinkTarget::Page { page_index }) => Some(page_index),
        _ => None,
    }
}

/// Overlay navigation changes onto the newest catalogue and append only the
/// outline/name-tree objects that revision needs.
pub(crate) fn write_navigation(
    document: &PdfDocument,
    baseline: &PdfNavigation,
    current: &PdfNavigation,
    page_ids: &[Option<ObjectId>],
    catalog: &mut Dictionary,
    next: &mut u32,
    objects: &mut Vec<(ObjectId, Object)>,
) -> Result<bool> {
    let bookmark_change = bookmarks_changed(&baseline.bookmarks, &current.bookmarks);
    let destination_change =
        destinations_changed(&baseline.named_destinations, &current.named_destinations);
    if bookmark_change {
        current.require_outline_editable()?;
        write_outlines(current, page_ids, catalog, next, objects)?;
    }
    if destination_change {
        current.require_destinations_editable()?;
        write_destinations(document, current, page_ids, catalog, next, objects)?;
    }
    Ok(bookmark_change || destination_change)
}

fn write_outlines(
    navigation: &PdfNavigation,
    page_ids: &[Option<ObjectId>],
    catalog: &mut Dictionary,
    next: &mut u32,
    objects: &mut Vec<(ObjectId, Object)>,
) -> Result<()> {
    if navigation.bookmarks.is_empty() {
        catalog.remove("Outlines");
        return Ok(());
    }
    validate_bookmark_tree(&navigation.bookmarks)?;
    let root_id = match navigation.outline_root_id {
        Some(id) => id,
        None => take_object_id(next)?,
    };
    let mut ids = HashMap::new();
    for bookmark in &navigation.bookmarks {
        ids.insert(
            bookmark.id,
            match bookmark.source_id {
                Some(id) => id,
                None => take_object_id(next)?,
            },
        );
    }
    let children = bookmark_children(&navigation.bookmarks);
    for bookmark in &navigation.bookmarks {
        let mut dict = bookmark.source_dict.clone().unwrap_or_default();
        dict.set("Title", text_string(&bookmark.title));
        let parent = bookmark
            .parent_id
            .and_then(|id| ids.get(&id).copied())
            .unwrap_or(root_id);
        dict.set("Parent", Object::Reference(parent));
        write_sibling_pointers(&mut dict, bookmark, &children, &ids);
        write_child_pointers(&mut dict, bookmark, &children, &ids, &navigation.bookmarks);
        if bookmark.source_id.is_none() || bookmark.target_modified {
            match bookmark.target.as_ref() {
                Some(target) => write_action_target(&mut dict, target, page_ids, navigation)?,
                // A bookmark into a page that is gone keeps its title and its
                // children and leads nowhere: a heading, which the PDF standard
                // allows. Refusing it made every split of a file with a table
                // of contents fail.
                None => {
                    dict.remove("Dest");
                    dict.remove("A");
                }
            }
        }
        objects.push((ids[&bookmark.id], Object::Dictionary(dict)));
    }
    let roots = children.get(&None).cloned().unwrap_or_default();
    let mut root = navigation.outline_root_dict.clone().unwrap_or_default();
    root.set("Type", Object::Name("Outlines".to_string()));
    set_first_last(&mut root, &roots, &ids);
    root.set(
        "Count",
        Object::Integer(visible_rows(None, &children, &navigation.bookmarks) as i64),
    );
    objects.push((root_id, Object::Dictionary(root)));
    catalog.set("Outlines", Object::Reference(root_id));
    Ok(())
}

fn validate_bookmark_tree(bookmarks: &[PdfBookmark]) -> Result<()> {
    let ids: HashSet<u32> = bookmarks.iter().map(|bookmark| bookmark.id).collect();
    if ids.len() != bookmarks.len() {
        return Err(CoreError::Encode(
            "the PDF bookmark model contains duplicate ids".to_string(),
        ));
    }
    for bookmark in bookmarks {
        if bookmark
            .parent_id
            .is_some_and(|parent| !ids.contains(&parent))
        {
            return Err(CoreError::Encode(
                "a PDF bookmark's parent is no longer in the tree".to_string(),
            ));
        }
        let mut cursor = bookmark.parent_id;
        let mut visited = HashSet::new();
        while let Some(id) = cursor {
            if id == bookmark.id || !visited.insert(id) {
                return Err(CoreError::Encode(
                    "the PDF bookmark model contains a cycle".to_string(),
                ));
            }
            cursor = bookmarks
                .iter()
                .find(|candidate| candidate.id == id)
                .and_then(|candidate| candidate.parent_id);
        }
    }
    let children = bookmark_children(bookmarks);
    for siblings in children.values() {
        for (expected, id) in siblings.iter().enumerate() {
            let actual = bookmarks
                .iter()
                .find(|bookmark| bookmark.id == *id)
                .map(|bookmark| bookmark.sibling_index as usize)
                .unwrap_or(usize::MAX);
            if expected != actual {
                return Err(CoreError::Encode(
                    "the PDF bookmark model has a gap in its sibling order".to_string(),
                ));
            }
        }
    }
    Ok(())
}

fn bookmark_children(bookmarks: &[PdfBookmark]) -> HashMap<Option<u32>, Vec<u32>> {
    let mut children: HashMap<Option<u32>, Vec<&PdfBookmark>> = HashMap::new();
    for bookmark in bookmarks {
        children
            .entry(bookmark.parent_id)
            .or_default()
            .push(bookmark);
    }
    children
        .into_iter()
        .map(|(parent, mut values)| {
            values.sort_by_key(|bookmark| bookmark.sibling_index);
            (
                parent,
                values.into_iter().map(|bookmark| bookmark.id).collect(),
            )
        })
        .collect()
}

fn write_sibling_pointers(
    dict: &mut Dictionary,
    bookmark: &PdfBookmark,
    children: &HashMap<Option<u32>, Vec<u32>>,
    ids: &HashMap<u32, ObjectId>,
) {
    let siblings = &children[&bookmark.parent_id];
    let position = siblings
        .iter()
        .position(|id| *id == bookmark.id)
        .expect("validated bookmark is in its sibling list");
    match position
        .checked_sub(1)
        .and_then(|index| siblings.get(index))
    {
        Some(previous) => dict.set("Prev", Object::Reference(ids[previous])),
        None => dict.remove("Prev"),
    }
    match siblings.get(position + 1) {
        Some(next) => dict.set("Next", Object::Reference(ids[next])),
        None => dict.remove("Next"),
    }
}

fn write_child_pointers(
    dict: &mut Dictionary,
    bookmark: &PdfBookmark,
    children: &HashMap<Option<u32>, Vec<u32>>,
    ids: &HashMap<u32, ObjectId>,
    bookmarks: &[PdfBookmark],
) {
    let descendants = children
        .get(&Some(bookmark.id))
        .cloned()
        .unwrap_or_default();
    set_first_last(dict, &descendants, ids);
    if descendants.is_empty() {
        dict.remove("Count");
        return;
    }
    let visible = visible_rows(Some(bookmark.id), children, bookmarks) as i64;
    dict.set(
        "Count",
        Object::Integer(if bookmark.open { visible } else { -visible }),
    );
}

fn set_first_last(dict: &mut Dictionary, children: &[u32], ids: &HashMap<u32, ObjectId>) {
    match children.first() {
        Some(first) => dict.set("First", Object::Reference(ids[first])),
        None => dict.remove("First"),
    }
    match children.last() {
        Some(last) => dict.set("Last", Object::Reference(ids[last])),
        None => dict.remove("Last"),
    }
}

fn visible_rows(
    parent: Option<u32>,
    children: &HashMap<Option<u32>, Vec<u32>>,
    bookmarks: &[PdfBookmark],
) -> usize {
    children
        .get(&parent)
        .into_iter()
        .flatten()
        .map(|id| {
            let bookmark = bookmarks
                .iter()
                .find(|bookmark| bookmark.id == *id)
                .expect("child id came from bookmarks");
            1 + usize::from(bookmark.open) * visible_rows(Some(*id), children, bookmarks)
        })
        .sum()
}

fn write_destinations(
    document: &PdfDocument,
    navigation: &PdfNavigation,
    page_ids: &[Option<ObjectId>],
    catalog: &mut Dictionary,
    next: &mut u32,
    objects: &mut Vec<(ObjectId, Object)>,
) -> Result<()> {
    let legacy_source = catalog.get("Dests").cloned();
    let names_source = catalog.get("Names").cloned();
    let names_id = names_source.as_ref().and_then(Object::as_reference);
    let mut names = names_source
        .as_ref()
        .map(|value| document.resolve(value))
        .and_then(Object::as_dict)
        .cloned()
        .unwrap_or_default();
    if navigation.named_destinations.is_empty() {
        catalog.remove("Dests");
        names.remove("Dests");
        if names.is_empty() {
            catalog.remove("Names");
        } else if let Some(id) = names_id {
            objects.push((id, Object::Dictionary(names)));
            catalog.set("Names", Object::Reference(id));
        } else {
            catalog.set("Names", Object::Dictionary(names));
        }
        return Ok(());
    }

    let mut modern_destinations: Vec<&PdfNamedDestination> = navigation
        .named_destinations
        .iter()
        .filter(|destination| destination.has_modern_source)
        .collect();
    modern_destinations.sort_by_key(|destination| destination_name_bytes(&destination.name));
    let mut modern_values = HashMap::new();
    if modern_destinations.is_empty() {
        names.remove("Dests");
    } else {
        let destination_source = names.get("Dests").cloned();
        let destination_id = match destination_source.as_ref().and_then(Object::as_reference) {
            Some(id) => id,
            None => take_object_id(next)?,
        };
        let mut root = destination_source
            .as_ref()
            .map(|value| document.resolve(value))
            .and_then(Object::as_dict)
            .cloned()
            .unwrap_or_default();
        root.remove("Kids");
        let mut pairs = Vec::with_capacity(modern_destinations.len() * 2);
        for destination in &modern_destinations {
            let value = destination_value(
                document,
                destination,
                destination.source_value.as_ref(),
                page_ids,
                objects,
            )?;
            pairs.push(text_string(&destination.name));
            pairs.push(value.clone());
            modern_values.insert(destination.name.clone(), value);
        }
        root.set("Names", Object::Array(pairs));
        let first = text_string(&modern_destinations[0].name);
        let last = text_string(&modern_destinations[modern_destinations.len() - 1].name);
        root.set("Limits", Object::Array(vec![first, last]));
        objects.push((destination_id, Object::Dictionary(root)));
        names.set("Dests", Object::Reference(destination_id));
    }
    if names.is_empty() {
        catalog.remove("Names");
    } else if let Some(id) = names_id {
        objects.push((id, Object::Dictionary(names)));
        catalog.set("Names", Object::Reference(id));
    } else {
        catalog.set("Names", Object::Dictionary(names));
    }

    // Keep a legacy `/Dests` dictionary when the file had one. A PDF Name
    // destination resolves through this dictionary, while a string resolves
    // through the modern tree above; migrating the values and deleting the old
    // dictionary silently breaks the former even though the destination still
    // appears in Titan's model.
    let mut legacy_destinations: Vec<&PdfNamedDestination> = navigation
        .named_destinations
        .iter()
        .filter(|destination| destination.legacy_source_value.is_some())
        .collect();
    legacy_destinations.sort_by(|left, right| left.name.cmp(&right.name));
    if legacy_destinations.is_empty() {
        catalog.remove("Dests");
    } else {
        let legacy_id = legacy_source.as_ref().and_then(Object::as_reference);
        let mut legacy = Dictionary::new();
        for destination in legacy_destinations {
            let source = destination
                .legacy_source_value
                .as_ref()
                .expect("filtered legacy destination has its source value");
            let value = if destination.target_modified
                && destination.source_value.as_ref() != Some(source)
            {
                destination_value(document, destination, Some(source), page_ids, objects)?
            } else if destination.target_modified {
                modern_values
                    .get(&destination.name)
                    .cloned()
                    .ok_or_else(|| {
                        CoreError::Encode(format!(
                            "named destination {:?} has no modern value for its rewritten legacy entry",
                            destination.name
                        ))
                    })?
            } else {
                source.clone()
            };
            legacy.set(destination.name.clone(), value);
        }
        if let Some(id) = legacy_id {
            objects.push((id, Object::Dictionary(legacy)));
            catalog.set("Dests", Object::Reference(id));
        } else {
            catalog.set("Dests", Object::Dictionary(legacy));
        }
    }
    Ok(())
}

fn destination_name_bytes(name: &str) -> Vec<u8> {
    match text_string(name) {
        Object::String(bytes, _) => bytes,
        _ => unreachable!("text_string always returns a string"),
    }
}

fn destination_value(
    document: &PdfDocument,
    destination: &PdfNamedDestination,
    source_value: Option<&Object>,
    page_ids: &[Option<ObjectId>],
    objects: &mut Vec<(ObjectId, Object)>,
) -> Result<Object> {
    if !destination.target_modified {
        return source_value.cloned().ok_or_else(|| {
            CoreError::Encode("a named destination has no source value or new target".to_string())
        });
    }
    let page_index = destination.page_index.ok_or_else(|| {
        CoreError::Encode(format!(
            "named destination {:?} has no page target",
            destination.name
        ))
    })?;
    let page_id = output_page_id(page_ids, page_index)?;
    let target = Object::Array(vec![
        Object::Reference(page_id),
        Object::Name("Fit".to_string()),
    ]);
    match source_value.and_then(Object::as_reference) {
        Some(id) => {
            let replacement = match document.resolve(&Object::Reference(id)) {
                Object::Dictionary(dict) => {
                    let mut dict = dict.clone();
                    dict.set("D", target);
                    Object::Dictionary(dict)
                }
                _ => target,
            };
            objects.push((id, replacement));
            Ok(Object::Reference(id))
        }
        None => match source_value {
            Some(Object::Dictionary(dict)) => {
                let mut dict = dict.clone();
                dict.set("D", target);
                Ok(Object::Dictionary(dict))
            }
            _ => Ok(target),
        },
    }
}

fn write_action_target(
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
            dict.remove("A");
            dict.set(
                "Dest",
                Object::Array(vec![
                    Object::Reference(output_page_id(page_ids, *page_index)?),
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

fn output_page_id(page_ids: &[Option<ObjectId>], page_index: u32) -> Result<ObjectId> {
    page_ids
        .get(page_index as usize)
        .copied()
        .flatten()
        .ok_or_else(|| {
            CoreError::Encode(format!(
                "navigation destination page {} has no object of its own in the saved PDF",
                page_index + 1
            ))
        })
}

fn take_object_id(next: &mut u32) -> Result<ObjectId> {
    let id = (*next, 0);
    *next = next.checked_add(1).ok_or_else(|| {
        CoreError::Encode("PDF has no object numbers left for navigation".to_string())
    })?;
    Ok(id)
}
