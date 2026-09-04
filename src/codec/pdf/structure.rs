//! Optional-content layers and tagged-PDF accessibility structure.
//!
//! These features are deliberately kept together. `/OCProperties` decides
//! whether a marked-content run is painted; `/StructTreeRoot` decides what the
//! same run means and where it is read. Both ultimately address scopes in a
//! page content stream, so implementing them as unrelated reparsers would let
//! one editor invalidate the other's source locations.
//!
//! Saving is still an incremental update. Foreign layer, structure-element and
//! number-tree dictionaries are cloned and overlaid; a page program is only
//! replaced after strict parsing, and only when membership or new tags actually
//! changed. Unsupported tree shapes remain readable and refuse mutation rather
//! than being normalised into something less expressive.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::annot::{read_text_string, text_string};
use super::content::{parse_content, parse_content_strict, Operation};
use super::document::PdfDocument;
use super::edit::{
    append_objects, ensure_incremental_source, page_content_refusal, update_page_for_new_content,
};
use super::object::{Dictionary, Object, ObjectId, Stream};
use super::page::{page_content, page_content_checked, pages, Page};
use crate::core::error::{CoreError, Result};

const MAX_LAYERS: usize = 100_000;
const MAX_STRUCTURE_NODES: usize = 250_000;
const MAX_STRUCTURE_DEPTH: usize = 128;
const MAX_ALT_TEXT_UTF16: usize = 1_000_000;

/// One optional-content group from the catalogue's `/OCProperties/OCGs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfLayer {
    pub id: u32,
    pub name: String,
    pub visible: bool,
    pub locked: bool,
}

/// A scope whose layer membership can be changed without guessing which
/// neighbouring operations belong together.
///
/// Existing `/OC ... BDC` scopes are returned as one membership even when they
/// contain many objects. An unlayered drawing operation is a one-object scope.
/// This distinction prevents changing one object from silently changing every
/// sibling that shares its marked-content boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfLayerMembership {
    pub id: u32,
    pub page_index: u32,
    pub layer_ids: Vec<u32>,
    pub content_ids: Vec<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfStructuredContentKind {
    Text,
    Image,
    Vector,
    Form,
    Shading,
}

/// A meaningful paint operation on a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfStructuredContent {
    pub id: u32,
    pub page_index: u32,
    pub operation_index: u32,
    pub kind: PdfStructuredContentKind,
    pub resource_name: Option<String>,
    pub layer_ids: Vec<u32>,
    pub membership_ids: Vec<u32>,
    pub structure_node_id: Option<u32>,
    pub alt_text: Option<String>,
    /// Zero-based order among the tagged items on this page. Untagged objects
    /// follow tagged ones in physical content order.
    pub reading_index: u32,
}

/// One `/StructElem`. Children are represented by `parent_id` and
/// `sibling_index` so the bridge does not recursively copy the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfStructureNode {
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
    /// Direct structure dictionaries can be read faithfully, but moving or
    /// patching one would require rewriting whichever arbitrary object embeds
    /// it. Indirect nodes have a stable identity and are editable.
    pub editable: bool,
}

#[derive(Debug, Clone, PartialEq)]
enum TreeChild {
    Node(u32),
    Leaf(Object),
}

#[derive(Debug, Clone)]
struct NodeSource {
    id: u32,
    source_id: Option<ObjectId>,
    source_object: Object,
    source_dict: Dictionary,
    original_children: Vec<TreeChild>,
    original_parent: Option<u32>,
}

#[derive(Debug, Clone)]
struct TreeSource {
    root_id: Option<ObjectId>,
    root_dict: Option<Dictionary>,
    original_root_children: Vec<TreeChild>,
    nodes: Vec<NodeSource>,
}

#[derive(Debug, Clone)]
enum MembershipSource {
    Existing { bdc: usize, emc: usize },
    Operation { operation: usize },
}

#[derive(Debug, Clone)]
struct MembershipInternal {
    public: PdfLayerMembership,
    source: MembershipSource,
    original_layers: Vec<u32>,
    /// The membership dictionary whose group list is being changed. Cloned so
    /// an explicit edit overlays `/OCGs` without dropping `/P` or vendor keys.
    source_ocmd: Option<Dictionary>,
}

#[derive(Debug, Clone)]
struct ContentInternal {
    public: PdfStructuredContent,
}

#[derive(Debug, Clone)]
struct LayerSource {
    public: PdfLayer,
    object: Object,
    source_id: Option<ObjectId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct EditorState {
    visibility: Vec<bool>,
    membership_layers: Vec<Vec<u32>>,
    node_alt: Vec<Option<String>>,
    node_parent: Vec<Option<u32>>,
    child_orders: HashMap<Option<u32>, Vec<u32>>,
    pending_alt: HashMap<u32, Option<String>>,
    page_reading_order: HashMap<u32, Vec<u32>>,
}

/// A session model for layers and accessibility.
///
/// Mutations are cheap and undoable; `encode` validates the original
/// fingerprint, preflights every changed page, then writes all changes as one
/// incremental revision.
#[derive(Debug, Clone)]
pub struct PdfStructureEditor {
    layers: Vec<LayerSource>,
    memberships: Vec<MembershipInternal>,
    contents: Vec<ContentInternal>,
    nodes: Vec<PdfStructureNode>,
    tree: TreeSource,
    pages: Vec<PageSource>,
    baseline: EditorState,
    state: EditorState,
    undo: Vec<EditorState>,
    redo: Vec<EditorState>,
    mutation_epoch: u64,
    source_fingerprint: String,
}

#[derive(Debug, Clone)]
struct PageSource {
    id: Option<ObjectId>,
    original_struct_parents: Option<i64>,
    max_mcid: Option<u32>,
    content_rewrite_refusal: Option<String>,
}

impl PdfStructureEditor {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        Self::from_bytes_with_password(bytes, "")
    }

    pub fn from_bytes_with_password(bytes: &[u8], password: &str) -> Result<Self> {
        let document = PdfDocument::parse_with_password(bytes, password)?;
        let parsed_pages = pages(&document);
        let page_by_id: HashMap<ObjectId, u32> = parsed_pages
            .iter()
            .filter_map(|page| page.id.map(|id| (id, page.index as u32)))
            .collect();
        let layers = read_layers(&document)?;
        let layer_by_object: HashMap<ObjectId, u32> = layers
            .iter()
            .filter_map(|layer| layer.source_id.map(|id| (id, layer.public.id)))
            .collect();
        let (tree, nodes, leaf_nodes, reading_positions) =
            read_structure_tree(&document, &page_by_id)?;
        let mut memberships = Vec::new();
        let mut contents = Vec::new();
        let mut page_sources = Vec::with_capacity(parsed_pages.len());
        let mut next_membership = 1u32;
        let mut next_content = 1u32;
        for page in &parsed_pages {
            let scan = scan_page(
                &document,
                page,
                &layer_by_object,
                &leaf_nodes,
                &reading_positions,
                &nodes,
                &mut next_membership,
                &mut next_content,
            )?;
            memberships.extend(scan.memberships);
            contents.extend(scan.contents);
            page_sources.push(PageSource {
                id: page.id,
                original_struct_parents: page
                    .dict
                    .get("StructParents")
                    .map(|value| document.resolve(value))
                    .and_then(Object::as_i64),
                max_mcid: scan.max_mcid,
                content_rewrite_refusal: content_rewrite_refusal(&document, page),
            });
        }

        let mut child_orders: HashMap<Option<u32>, Vec<u32>> = HashMap::new();
        child_orders.insert(None, node_children(&tree.original_root_children));
        for source in &tree.nodes {
            child_orders.insert(Some(source.id), node_children(&source.original_children));
        }
        let state = EditorState {
            visibility: layers.iter().map(|layer| layer.public.visible).collect(),
            membership_layers: memberships
                .iter()
                .map(|membership| membership.public.layer_ids.clone())
                .collect(),
            node_alt: nodes.iter().map(|node| node.alt_text.clone()).collect(),
            node_parent: nodes.iter().map(|node| node.parent_id).collect(),
            child_orders,
            pending_alt: HashMap::new(),
            page_reading_order: HashMap::new(),
        };
        Ok(Self {
            layers,
            memberships,
            contents,
            nodes,
            tree,
            pages: page_sources,
            baseline: state.clone(),
            state,
            undo: Vec::new(),
            redo: Vec::new(),
            mutation_epoch: 0,
            source_fingerprint: crate::core::hash::sha256_hex(bytes),
        })
    }

    pub fn layers(&self) -> Vec<PdfLayer> {
        self.layers
            .iter()
            .enumerate()
            .map(|(index, source)| {
                let mut layer = source.public.clone();
                layer.visible = self.state.visibility[index];
                layer
            })
            .collect()
    }

    pub fn memberships(&self) -> Vec<PdfLayerMembership> {
        self.memberships
            .iter()
            .enumerate()
            .map(|(index, source)| {
                let mut membership = source.public.clone();
                membership.layer_ids = self.state.membership_layers[index].clone();
                membership
            })
            .collect()
    }

    pub fn structure_nodes(&self) -> Vec<PdfStructureNode> {
        self.nodes
            .iter()
            .enumerate()
            .map(|(index, source)| {
                let mut node = source.clone();
                node.alt_text = self.state.node_alt[index].clone();
                node.parent_id = self.state.node_parent[index];
                node.sibling_index = self
                    .state
                    .child_orders
                    .get(&node.parent_id)
                    .and_then(|children| children.iter().position(|id| *id == node.id))
                    .and_then(|index| u32::try_from(index).ok())
                    .unwrap_or(node.sibling_index);
                node
            })
            .collect()
    }

    pub fn content(&self) -> Vec<PdfStructuredContent> {
        self.contents
            .iter()
            .map(|source| {
                let mut content = source.public.clone();
                content.layer_ids.clear();
                for membership_id in &content.membership_ids {
                    for layer_id in &self.state.membership_layers[(*membership_id - 1) as usize] {
                        if !content.layer_ids.contains(layer_id) {
                            content.layer_ids.push(*layer_id);
                        }
                    }
                }
                if let Some(value) = self.state.pending_alt.get(&content.id) {
                    content.alt_text = value.clone();
                } else if let Some(node_id) = content.structure_node_id {
                    content.alt_text = self.state.node_alt[(node_id - 1) as usize].clone();
                }
                if let Some(order) = self.state.page_reading_order.get(&content.page_index) {
                    if let Some(position) = order.iter().position(|id| *id == content.id) {
                        content.reading_index = u32::try_from(position).unwrap_or(u32::MAX);
                    }
                }
                content
            })
            .collect()
    }

    pub fn has_changes(&self) -> bool {
        self.state != self.baseline
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn mutation_epoch(&self) -> u64 {
        self.mutation_epoch
    }

    pub fn set_layer_visible(&mut self, layer_id: u32, visible: bool) -> Result<PdfLayer> {
        let index = self.layer_index(layer_id)?;
        if self.layers[index].public.locked {
            return Err(CoreError::Encode(
                "that PDF layer is locked by the document and cannot be toggled".to_string(),
            ));
        }
        if self.state.visibility[index] != visible {
            self.record();
            self.state.visibility[index] = visible;
        }
        Ok(self.layers()[index].clone())
    }

    pub fn set_membership_layers(
        &mut self,
        membership_id: u32,
        layer_ids: Vec<u32>,
    ) -> Result<PdfLayerMembership> {
        let index = self.membership_index(membership_id)?;
        validate_layer_id_set(&layer_ids, &self.layers)?;
        if layer_ids.len() > 1
            && layer_ids
                .iter()
                .any(|id| self.layers[(*id - 1) as usize].source_id.is_none())
        {
            return Err(CoreError::Encode(
                "direct optional-content groups cannot be combined into one membership dictionary because they have no object references"
                    .to_string(),
            ));
        }
        if self.state.membership_layers[index] != layer_ids {
            if self.memberships[index]
                .source_ocmd
                .as_ref()
                .is_some_and(|dict| dict.contains("VE"))
            {
                return Err(CoreError::Encode(
                    "that layer membership uses a visibility expression Titan cannot rewrite when its layers change"
                        .to_string(),
                ));
            }
            self.require_page_content_rewrite(self.memberships[index].public.page_index)?;
            self.record();
            self.state.membership_layers[index] = layer_ids;
        }
        Ok(self.memberships()[index].clone())
    }

    /// Set an image/Form alternative description. An already-tagged object
    /// patches its owning `/StructElem`; an untagged one is given a standard
    /// `/Figure` tag, page parent-tree entry and MCID when encoded.
    pub fn set_content_alt_text(
        &mut self,
        content_id: u32,
        alt_text: Option<String>,
    ) -> Result<PdfStructuredContent> {
        validate_optional_text(alt_text.as_deref(), "alternative text")?;
        let index = self.content_index(content_id)?;
        if !matches!(
            self.contents[index].public.kind,
            PdfStructuredContentKind::Image | PdfStructuredContentKind::Form
        ) {
            return Err(CoreError::Encode(
                "alternative text belongs to an image or figure, not that page object".to_string(),
            ));
        }
        if let Some(node_id) = self.contents[index].public.structure_node_id {
            let node_index = self.node_index(node_id)?;
            if !self.nodes[node_index].editable {
                return Err(CoreError::Encode(
                    "that figure is described by a direct structure dictionary with no object Titan can patch safely"
                        .to_string(),
                ));
            }
            if self.state.node_alt[node_index] != alt_text {
                self.record();
                self.state.node_alt[node_index] = alt_text;
            }
        } else if alt_text.is_none() && !self.state.pending_alt.contains_key(&content_id) {
            return Ok(self.content()[index].clone());
        } else if self.state.pending_alt.get(&content_id) != Some(&alt_text) {
            self.require_page_content_rewrite(self.contents[index].public.page_index)?;
            self.record();
            self.state.pending_alt.insert(content_id, alt_text);
        }
        Ok(self.content()[index].clone())
    }

    pub fn set_node_alt_text(
        &mut self,
        node_id: u32,
        alt_text: Option<String>,
    ) -> Result<PdfStructureNode> {
        validate_optional_text(alt_text.as_deref(), "alternative text")?;
        let index = self.node_index(node_id)?;
        if !self.nodes[index].editable {
            return Err(CoreError::Encode(
                "that structure element has no indirect object Titan can patch safely".to_string(),
            ));
        }
        if self.state.node_alt[index] != alt_text {
            self.record();
            self.state.node_alt[index] = alt_text;
        }
        Ok(self.structure_nodes()[index].clone())
    }

    /// Move one indirect `/StructElem` while preserving its complete source
    /// dictionary and updating `/P` together with both parents' `/K` arrays.
    pub fn reorder_structure_node(
        &mut self,
        node_id: u32,
        parent_id: Option<u32>,
        sibling_index: u32,
    ) -> Result<PdfStructureNode> {
        let index = self.node_index(node_id)?;
        if !self.nodes[index].editable || self.tree.root_id.is_none() {
            return Err(CoreError::Encode(
                "that structure element has no stable indirect parent and cannot be moved safely"
                    .to_string(),
            ));
        }
        if let Some(parent) = parent_id {
            let parent_index = self.node_index(parent)?;
            if !self.nodes[parent_index].editable {
                return Err(CoreError::Encode(
                    "the target structure element has no indirect object children can point to"
                        .to_string(),
                ));
            }
            if parent == node_id || self.is_descendant(parent, node_id) {
                return Err(CoreError::Encode(
                    "a tagged-PDF structure element cannot be moved inside itself".to_string(),
                ));
            }
        }
        let old_parent = self.state.node_parent[index];
        let mut target_len = self.state.child_orders.get(&parent_id).map_or(0, Vec::len);
        if old_parent == parent_id {
            target_len = target_len.saturating_sub(1);
        }
        if sibling_index as usize > target_len {
            return Err(CoreError::OutOfBounds {
                start: sibling_index as usize,
                end: sibling_index as usize,
                len: target_len + 1,
            });
        }
        let current_position = self
            .state
            .child_orders
            .get(&old_parent)
            .and_then(|items| items.iter().position(|id| *id == node_id));
        if old_parent == parent_id && current_position == Some(sibling_index as usize) {
            return Ok(self.structure_nodes()[index].clone());
        }
        self.record();
        if let Some(children) = self.state.child_orders.get_mut(&old_parent) {
            children.retain(|id| *id != node_id);
        }
        self.state
            .child_orders
            .entry(parent_id)
            .or_default()
            .insert(sibling_index as usize, node_id);
        self.state.node_parent[index] = parent_id;
        Ok(self.structure_nodes()[index].clone())
    }

    /// Define the assistive-technology order of every meaningful paint
    /// operation on one page. Untagged operations are tagged during save.
    /// Existing tags can be reordered when their owning structure elements are
    /// siblings; a hierarchy with headings/tables is refused rather than
    /// flattened.
    pub fn set_page_reading_order(&mut self, page_index: u32, content_ids: Vec<u32>) -> Result<()> {
        let expected: Vec<u32> = self
            .contents
            .iter()
            .filter(|content| content.public.page_index == page_index)
            .map(|content| content.public.id)
            .collect();
        if expected.is_empty() {
            if page_index as usize >= self.pages.len() {
                return Err(CoreError::OutOfBounds {
                    start: page_index as usize,
                    end: page_index as usize,
                    len: self.pages.len(),
                });
            }
            return Err(CoreError::Encode(
                "that PDF page has no paint operations to put in a reading order".to_string(),
            ));
        }
        let supplied: HashSet<u32> = content_ids.iter().copied().collect();
        let wanted: HashSet<u32> = expected.iter().copied().collect();
        if supplied.len() != content_ids.len() || supplied != wanted {
            return Err(CoreError::Encode(
                "a page reading order must contain every page object exactly once".to_string(),
            ));
        }
        let tagged_nodes: Vec<u32> = content_ids
            .iter()
            .filter_map(|id| {
                self.contents
                    .iter()
                    .find(|content| content.public.id == *id)
                    .and_then(|content| content.public.structure_node_id)
            })
            .collect();
        let unique: HashSet<u32> = tagged_nodes.iter().copied().collect();
        if unique.len() != tagged_nodes.len() {
            return Err(CoreError::Encode(
                "two page objects share one structure element, so they cannot be ordered independently without changing that element's meaning"
                    .to_string(),
            ));
        }
        let parents: HashSet<Option<u32>> = tagged_nodes
            .iter()
            .map(|id| self.state.node_parent[(id - 1) as usize])
            .collect();
        if parents.len() > 1 || parents.iter().next().copied().flatten().is_some() {
            return Err(CoreError::Encode(
                "this page's tags belong to a nested heading, list, or table hierarchy; flattening that hierarchy to force a visual order would damage its accessibility meaning"
                    .to_string(),
            ));
        }
        if self.state.page_reading_order.get(&page_index) != Some(&content_ids) {
            if content_ids.iter().any(|id| {
                self.contents[(*id - 1) as usize]
                    .public
                    .structure_node_id
                    .is_none()
            }) {
                self.require_page_content_rewrite(page_index)?;
            }
            self.record();
            self.state
                .page_reading_order
                .insert(page_index, content_ids);
        }
        Ok(())
    }

    pub fn undo(&mut self) -> bool {
        let Some(previous) = self.undo.pop() else {
            return false;
        };
        self.redo.push(std::mem::replace(&mut self.state, previous));
        self.mutation_epoch = self.mutation_epoch.saturating_add(1);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.undo.push(std::mem::replace(&mut self.state, next));
        self.mutation_epoch = self.mutation_epoch.saturating_add(1);
        true
    }

    pub fn encode(&self, original: &[u8], password: &str) -> Result<Vec<u8>> {
        if !self.has_changes() {
            return Ok(original.to_vec());
        }
        if crate::core::hash::sha256_hex(original) != self.source_fingerprint {
            return Err(CoreError::Encode(
                "the PDF bytes changed after its layer and accessibility model was opened; reopen it before saving structure edits"
                    .to_string(),
            ));
        }
        let document = PdfDocument::parse_with_password(original, password)?;
        ensure_incremental_source(&document)?;
        encode_editor(self, &document, original)
    }

    fn record(&mut self) {
        self.undo.push(self.state.clone());
        if self.undo.len() > 1_000 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.mutation_epoch = self.mutation_epoch.saturating_add(1);
    }

    fn layer_index(&self, id: u32) -> Result<usize> {
        index_by_id(id, self.layers.len(), "PDF layer")
    }

    fn membership_index(&self, id: u32) -> Result<usize> {
        index_by_id(id, self.memberships.len(), "PDF layer membership")
    }

    fn content_index(&self, id: u32) -> Result<usize> {
        index_by_id(id, self.contents.len(), "PDF page object")
    }

    fn node_index(&self, id: u32) -> Result<usize> {
        index_by_id(id, self.nodes.len(), "tagged-PDF structure element")
    }

    fn require_page_content_rewrite(&self, page_index: u32) -> Result<()> {
        let page = self
            .pages
            .get(page_index as usize)
            .ok_or(CoreError::OutOfBounds {
                start: page_index as usize,
                end: page_index as usize,
                len: self.pages.len(),
            })?;
        match &page.content_rewrite_refusal {
            Some(reason) => Err(CoreError::Encode(reason.clone())),
            None => Ok(()),
        }
    }

    fn is_descendant(&self, mut candidate: u32, ancestor: u32) -> bool {
        for _ in 0..=self.nodes.len() {
            if candidate == ancestor {
                return true;
            }
            let Some(parent) = self.state.node_parent[(candidate - 1) as usize] else {
                return false;
            };
            candidate = parent;
        }
        true
    }
}

fn index_by_id(id: u32, len: usize, label: &str) -> Result<usize> {
    let Some(index) = id.checked_sub(1).map(|value| value as usize) else {
        return Err(CoreError::Encode(format!("{label} id 0 does not exist")));
    };
    if index >= len {
        return Err(CoreError::Encode(format!("{label} id {id} does not exist")));
    }
    Ok(index)
}

fn validate_optional_text(text: Option<&str>, label: &str) -> Result<()> {
    if let Some(text) = text {
        if text.contains('\0') || text.encode_utf16().count() > MAX_ALT_TEXT_UTF16 {
            return Err(CoreError::Encode(format!(
                "PDF {label} contains a NUL or is too long"
            )));
        }
    }
    Ok(())
}

fn validate_layer_id_set(ids: &[u32], layers: &[LayerSource]) -> Result<()> {
    let mut seen = HashSet::new();
    for id in ids {
        if !seen.insert(*id) {
            return Err(CoreError::Encode(
                "a PDF layer membership cannot name the same layer twice".to_string(),
            ));
        }
        index_by_id(*id, layers.len(), "PDF layer")?;
    }
    Ok(())
}

fn content_rewrite_refusal(document: &PdfDocument, page: &Page) -> Option<String> {
    if let Some(reason) = page_content_refusal(page) {
        return Some(reason);
    }
    let content = match page_content_checked(document, page) {
        Ok(content) => content,
        Err(error) => return Some(error.to_string()),
    };
    parse_content_strict(&content)
        .err()
        .map(|error| error.to_string())
}

fn node_children(children: &[TreeChild]) -> Vec<u32> {
    children
        .iter()
        .filter_map(|child| match child {
            TreeChild::Node(id) => Some(*id),
            TreeChild::Leaf(_) => None,
        })
        .collect()
}

fn read_layers(document: &PdfDocument) -> Result<Vec<LayerSource>> {
    let Some(catalog) = document.catalog() else {
        return Ok(Vec::new());
    };
    let Some(properties) = catalog.get("OCProperties") else {
        return Ok(Vec::new());
    };
    let properties = document.resolve(properties).as_dict().ok_or_else(|| {
        CoreError::Decode("the PDF catalogue's /OCProperties is not a dictionary".to_string())
    })?;
    let Some(groups) = document
        .resolve_in(properties, "OCGs")
        .and_then(Object::as_array)
    else {
        return Err(CoreError::Decode(
            "the PDF /OCProperties has no usable /OCGs array".to_string(),
        ));
    };
    if groups.len() > MAX_LAYERS {
        return Err(CoreError::Decode(
            "the PDF declares too many optional-content layers".to_string(),
        ));
    }
    let default = properties
        .get("D")
        .map(|value| document.resolve(value))
        .and_then(Object::as_dict);
    let base_on = default
        .and_then(|dict| dict.get("BaseState"))
        .map(|value| document.resolve(value))
        .and_then(Object::as_name)
        != Some("OFF");
    let on: HashSet<ObjectId> = default
        .and_then(|dict| dict.get("ON"))
        .map(|value| document.resolve(value))
        .and_then(Object::as_array)
        .into_iter()
        .flatten()
        .filter_map(Object::as_reference)
        .collect();
    let off: HashSet<ObjectId> = default
        .and_then(|dict| dict.get("OFF"))
        .map(|value| document.resolve(value))
        .and_then(Object::as_array)
        .into_iter()
        .flatten()
        .filter_map(Object::as_reference)
        .collect();
    let locked: HashSet<ObjectId> = default
        .and_then(|dict| dict.get("Locked"))
        .map(|value| document.resolve(value))
        .and_then(Object::as_array)
        .into_iter()
        .flatten()
        .filter_map(Object::as_reference)
        .collect();

    let mut out = Vec::with_capacity(groups.len());
    for (position, object) in groups.iter().enumerate() {
        let dictionary = document.resolve(object).as_dict().ok_or_else(|| {
            CoreError::Decode(format!(
                "optional-content layer {} is not a dictionary",
                position + 1
            ))
        })?;
        if dictionary.type_name().is_some_and(|name| name != "OCG") {
            return Err(CoreError::Decode(format!(
                "optional-content layer {} is not an /OCG",
                position + 1
            )));
        }
        let name = dictionary
            .get("Name")
            .map(|value| document.resolve(value))
            .and_then(Object::as_bytes)
            .and_then(read_text_string)
            .unwrap_or_else(|| format!("Layer {}", position + 1));
        let source_id = object.as_reference();
        let visible = source_id.map_or(base_on, |id| {
            if off.contains(&id) {
                false
            } else if on.contains(&id) {
                true
            } else {
                base_on
            }
        });
        out.push(LayerSource {
            public: PdfLayer {
                id: u32::try_from(position + 1).unwrap_or(u32::MAX),
                name,
                visible,
                locked: source_id.is_some_and(|id| locked.contains(&id)),
            },
            object: object.clone(),
            source_id,
        });
    }
    Ok(out)
}

/// Every optional-content group in the catalogue, keyed by the object a page's
/// `/OC` scope names, carrying the visibility the default configuration gives
/// it.
///
/// The ids are the ones [`PdfStructureEditor::layers`] reports, because both
/// come from the position of the group in `/OCProperties/OCGs`. That shared id
/// space is the point: a render payload built from this joins directly to the
/// layer list a UI already shows. `PdfLayerMembership::content_ids` cannot do
/// that job — those are structure-editor session ids and do not address a
/// canvas element.
///
/// A document whose `/OCProperties` does not parse yields an empty map rather
/// than an error. Reading a page in order to draw it must not fail over a
/// catalogue key that only decides visibility, and the structure editor still
/// refuses the same file loudly when it is opened for editing.
pub(crate) fn layer_index(document: &PdfDocument) -> HashMap<ObjectId, PdfLayer> {
    read_layers(document)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|layer| layer.source_id.map(|id| (id, layer.public)))
        .collect()
}

type LeafNodeMap = HashMap<(ObjectId, u32), u32>;
type ReadingPositionMap = HashMap<(ObjectId, u32), u32>;

fn read_structure_tree(
    document: &PdfDocument,
    page_by_id: &HashMap<ObjectId, u32>,
) -> Result<(
    TreeSource,
    Vec<PdfStructureNode>,
    LeafNodeMap,
    ReadingPositionMap,
)> {
    let Some(root_object) = document
        .catalog()
        .and_then(|catalog| catalog.get("StructTreeRoot"))
    else {
        return Ok((
            TreeSource {
                root_id: None,
                root_dict: None,
                original_root_children: Vec::new(),
                nodes: Vec::new(),
            },
            Vec::new(),
            HashMap::new(),
            HashMap::new(),
        ));
    };
    let root_dict = document.resolve(root_object).as_dict().ok_or_else(|| {
        CoreError::Decode("the PDF /StructTreeRoot is not a dictionary".to_string())
    })?;
    let role_map: HashMap<String, String> = document
        .resolve_in(root_dict, "RoleMap")
        .and_then(Object::as_dict)
        .map(|dict| {
            dict.iter()
                .filter_map(|(key, value)| {
                    document
                        .resolve(value)
                        .as_name()
                        .map(|role| (key.to_string(), role.to_string()))
                })
                .collect()
        })
        .unwrap_or_default();
    let mut context = TreeReadContext {
        document,
        page_by_id,
        role_map: &role_map,
        sources: Vec::new(),
        public: Vec::new(),
        leaf_nodes: HashMap::new(),
        reading_positions: HashMap::new(),
        page_reading_counts: HashMap::new(),
        visited: HashSet::new(),
    };
    let root_children = match root_dict.get("K") {
        Some(children) => read_tree_children(&mut context, children, None, None, 0)?,
        None => Vec::new(),
    };
    Ok((
        TreeSource {
            root_id: root_object.as_reference(),
            root_dict: Some(root_dict.clone()),
            original_root_children: root_children,
            nodes: context.sources,
        },
        context.public,
        context.leaf_nodes,
        context.reading_positions,
    ))
}

struct TreeReadContext<'a> {
    document: &'a PdfDocument,
    page_by_id: &'a HashMap<ObjectId, u32>,
    role_map: &'a HashMap<String, String>,
    sources: Vec<NodeSource>,
    public: Vec<PdfStructureNode>,
    leaf_nodes: LeafNodeMap,
    reading_positions: ReadingPositionMap,
    page_reading_counts: HashMap<ObjectId, u32>,
    visited: HashSet<ObjectId>,
}

fn read_tree_children(
    context: &mut TreeReadContext<'_>,
    source: &Object,
    parent_id: Option<u32>,
    inherited_page: Option<ObjectId>,
    depth: usize,
) -> Result<Vec<TreeChild>> {
    if depth > MAX_STRUCTURE_DEPTH {
        return Err(CoreError::Decode(
            "the tagged-PDF structure tree is nested too deeply".to_string(),
        ));
    }
    let resolved = context.document.resolve(source);
    if let Some(items) = resolved.as_array() {
        let mut out = Vec::new();
        for item in items {
            out.extend(read_tree_children(
                context,
                item,
                parent_id,
                inherited_page,
                depth + 1,
            )?);
        }
        return Ok(out);
    }
    if let Some(mcid) = resolved
        .as_i64()
        .and_then(|value| u32::try_from(value).ok())
    {
        register_structure_leaf(context, inherited_page, mcid, parent_id);
        return Ok(vec![TreeChild::Leaf(source.clone())]);
    }
    let Some(dict) = resolved.as_dict() else {
        return Ok(vec![TreeChild::Leaf(source.clone())]);
    };
    let is_struct = dict.type_name() == Some("StructElem") || dict.contains("S");
    if !is_struct {
        if let Some(mcid) = dict
            .get("MCID")
            .map(|value| context.document.resolve(value))
            .and_then(Object::as_i64)
            .and_then(|value| u32::try_from(value).ok())
        {
            let page = dict
                .get("Pg")
                .and_then(Object::as_reference)
                .or(inherited_page);
            register_structure_leaf(context, page, mcid, parent_id);
        }
        return Ok(vec![TreeChild::Leaf(source.clone())]);
    }
    if context.sources.len() >= MAX_STRUCTURE_NODES {
        return Err(CoreError::Decode(
            "the PDF has too many tagged structure elements".to_string(),
        ));
    }
    if let Some(id) = source.as_reference() {
        if !context.visited.insert(id) {
            return Err(CoreError::Decode(
                "the tagged-PDF structure tree contains a cycle".to_string(),
            ));
        }
    }
    let id = u32::try_from(context.sources.len() + 1).unwrap_or(u32::MAX);
    let page = dict
        .get("Pg")
        .and_then(Object::as_reference)
        .or(inherited_page);
    let role = dict
        .get("S")
        .map(|value| context.document.resolve(value))
        .and_then(Object::as_name)
        .unwrap_or("Unknown")
        .to_string();
    let mapped_role = resolve_role(&role, context.role_map);
    let sibling_index = context
        .sources
        .iter()
        .filter(|node| node.original_parent == parent_id)
        .count() as u32;
    context.sources.push(NodeSource {
        id,
        source_id: source.as_reference(),
        source_object: source.clone(),
        source_dict: dict.clone(),
        original_children: Vec::new(),
        original_parent: parent_id,
    });
    context.public.push(PdfStructureNode {
        id,
        parent_id,
        sibling_index,
        role,
        mapped_role,
        alt_text: dict_text(context.document, dict, "Alt"),
        actual_text: dict_text(context.document, dict, "ActualText"),
        language: dict_text(context.document, dict, "Lang"),
        title: dict_text(context.document, dict, "T"),
        page_index: page.and_then(|page| context.page_by_id.get(&page).copied()),
        mcids: Vec::new(),
        editable: source.as_reference().is_some(),
    });
    let children = match dict.get("K") {
        Some(children) => read_tree_children(context, children, Some(id), page, depth + 1)?,
        None => Vec::new(),
    };
    context.sources[(id - 1) as usize].original_children = children;
    Ok(vec![TreeChild::Node(id)])
}

fn register_structure_leaf(
    context: &mut TreeReadContext<'_>,
    page: Option<ObjectId>,
    mcid: u32,
    parent_id: Option<u32>,
) {
    let (Some(page), Some(parent_id)) = (page, parent_id) else {
        return;
    };
    context.leaf_nodes.entry((page, mcid)).or_insert(parent_id);
    let next = context.page_reading_counts.entry(page).or_insert(0);
    context
        .reading_positions
        .entry((page, mcid))
        .or_insert(*next);
    *next = next.saturating_add(1);
    if let Some(node) = context.public.get_mut((parent_id - 1) as usize) {
        if !node.mcids.contains(&mcid) {
            node.mcids.push(mcid);
        }
    }
}

fn resolve_role(role: &str, map: &HashMap<String, String>) -> String {
    let mut current = role;
    let mut seen = HashSet::new();
    for _ in 0..32 {
        if !seen.insert(current.to_string()) {
            break;
        }
        let Some(next) = map.get(current) else {
            break;
        };
        current = next;
    }
    current.to_string()
}

fn dict_text(document: &PdfDocument, dict: &Dictionary, key: &str) -> Option<String> {
    dict.get(key)
        .map(|value| document.resolve(value))
        .and_then(Object::as_bytes)
        .and_then(read_text_string)
}

struct PageScan {
    memberships: Vec<MembershipInternal>,
    contents: Vec<ContentInternal>,
    max_mcid: Option<u32>,
}

// The two id counters are document-wide while the maps are read-only context;
// keeping them explicit makes accidental per-page id reuse impossible.
#[allow(clippy::too_many_arguments)]
fn scan_page(
    document: &PdfDocument,
    page: &Page,
    layer_by_object: &HashMap<ObjectId, u32>,
    leaf_nodes: &LeafNodeMap,
    reading_positions: &ReadingPositionMap,
    nodes: &[PdfStructureNode],
    next_membership: &mut u32,
    next_content: &mut u32,
) -> Result<PageScan> {
    let data = page_content(document, page);
    let operations = parse_content(&data);
    let mut memberships: Vec<MembershipInternal> = Vec::new();
    let mut contents = Vec::new();
    let mut marked: Vec<(Option<usize>, Option<u32>)> = Vec::new();
    let mut max_mcid = None;
    let mut untagged_position = reading_positions
        .iter()
        .filter(|((page_id, _), _)| Some(*page_id) == page.id)
        .map(|(_, position)| position.saturating_add(1))
        .max()
        .unwrap_or(0);

    for (operation_index, operation) in operations.iter().enumerate() {
        match operation.operator.as_str() {
            "BMC" => marked.push((None, None)),
            "BDC" => {
                let mcid = property_dictionary(document, page, operation)
                    .and_then(|dict| dict.get("MCID"))
                    .map(|value| document.resolve(value))
                    .and_then(Object::as_i64)
                    .and_then(|value| u32::try_from(value).ok());
                if let Some(mcid) = mcid {
                    max_mcid = Some(max_mcid.map_or(mcid, |old: u32| old.max(mcid)));
                }
                let layers = if operation.name(0) == Some("OC") {
                    property_layer_ids(document, page, operation, layer_by_object)
                } else {
                    Vec::new()
                };
                let membership = if operation.name(0) == Some("OC") && !layers.is_empty() {
                    let position = memberships.len();
                    memberships.push(MembershipInternal {
                        public: PdfLayerMembership {
                            id: *next_membership,
                            page_index: page.index as u32,
                            layer_ids: layers.clone(),
                            content_ids: Vec::new(),
                        },
                        source: MembershipSource::Existing {
                            bdc: operation_index,
                            emc: usize::MAX,
                        },
                        original_layers: layers,
                        source_ocmd: property_dictionary(document, page, operation)
                            .filter(|dict| dict.type_name() == Some("OCMD"))
                            .cloned(),
                    });
                    *next_membership = next_membership.saturating_add(1);
                    Some(position)
                } else {
                    None
                };
                marked.push((membership, mcid));
            }
            "EMC" => {
                if let Some((Some(position), _)) = marked.pop() {
                    if let MembershipSource::Existing { emc, .. } =
                        &mut memberships[position].source
                    {
                        *emc = operation_index;
                    }
                }
            }
            _ => {}
        }
        let Some((kind, resource_name)) = operation_content_kind(document, page, operation) else {
            continue;
        };
        let content_id = *next_content;
        *next_content = next_content.saturating_add(1);
        let membership_positions: Vec<usize> = marked
            .iter()
            .filter_map(|(membership, _)| *membership)
            .collect();
        let membership_ids: Vec<u32> = membership_positions
            .iter()
            .map(|position| memberships[*position].public.id)
            .collect();
        let mut layer_ids = Vec::new();
        for position in &membership_positions {
            for id in &memberships[*position].public.layer_ids {
                if !layer_ids.contains(id) {
                    layer_ids.push(*id);
                }
            }
            memberships[*position].public.content_ids.push(content_id);
        }
        let membership_ids = if membership_ids.is_empty() {
            let id = *next_membership;
            *next_membership = next_membership.saturating_add(1);
            memberships.push(MembershipInternal {
                public: PdfLayerMembership {
                    id,
                    page_index: page.index as u32,
                    layer_ids: Vec::new(),
                    content_ids: vec![content_id],
                },
                source: MembershipSource::Operation {
                    operation: operation_index,
                },
                original_layers: Vec::new(),
                source_ocmd: None,
            });
            vec![id]
        } else {
            membership_ids
        };
        let source_mcid = marked.iter().rev().find_map(|(_, mcid)| *mcid);
        let structure_node_id = match (page.id, source_mcid) {
            (Some(page_id), Some(mcid)) => leaf_nodes.get(&(page_id, mcid)).copied(),
            _ => None,
        };
        let reading_index = match (page.id, source_mcid) {
            (Some(page_id), Some(mcid)) => reading_positions
                .get(&(page_id, mcid))
                .copied()
                .unwrap_or_else(|| {
                    let out = untagged_position;
                    untagged_position = untagged_position.saturating_add(1);
                    out
                }),
            _ => {
                let out = untagged_position;
                untagged_position = untagged_position.saturating_add(1);
                out
            }
        };
        let alt_text = structure_node_id
            .and_then(|id| nodes.get((id - 1) as usize))
            .and_then(|node| node.alt_text.clone());
        contents.push(ContentInternal {
            public: PdfStructuredContent {
                id: content_id,
                page_index: page.index as u32,
                operation_index: u32::try_from(operation_index).unwrap_or(u32::MAX),
                kind,
                resource_name,
                layer_ids,
                membership_ids,
                structure_node_id,
                alt_text,
                reading_index,
            },
        });
    }
    if memberships.iter().any(|membership| {
        matches!(
            membership.source,
            MembershipSource::Existing {
                emc: usize::MAX,
                ..
            }
        )
    }) {
        // Viewing uses the tolerant parser, but an unterminated scope has no
        // boundary that a membership editor could replace honestly.
        memberships.retain(|membership| {
            !matches!(
                membership.source,
                MembershipSource::Existing {
                    emc: usize::MAX,
                    ..
                }
            )
        });
    }
    Ok(PageScan {
        memberships,
        contents,
        max_mcid,
    })
}

fn property_dictionary<'a>(
    document: &'a PdfDocument,
    page: &'a Page,
    operation: &'a Operation,
) -> Option<&'a Dictionary> {
    let property = operation.operands.get(1)?;
    let object = match property {
        Object::Name(name) => document
            .resolve_in(&page.resources, "Properties")
            .and_then(Object::as_dict)?
            .get(name)?,
        object => object,
    };
    document.resolve(object).as_dict()
}

/// The object a marked-content operator's property operand names: either an
/// inline dictionary, or a name looked up in the page's `/Properties`.
pub(crate) fn property_source<'a>(
    document: &'a PdfDocument,
    page: &'a Page,
    operation: &'a Operation,
) -> Option<&'a Object> {
    let property = operation.operands.get(1)?;
    match property {
        Object::Name(name) => document
            .resolve_in(&page.resources, "Properties")
            .and_then(Object::as_dict)?
            .get(name),
        object => Some(object),
    }
}

fn property_layer_ids(
    document: &PdfDocument,
    page: &Page,
    operation: &Operation,
    layer_by_object: &HashMap<ObjectId, u32>,
) -> Vec<u32> {
    let Some(source) = property_source(document, page, operation) else {
        return Vec::new();
    };
    if let Some(id) = source
        .as_reference()
        .and_then(|id| layer_by_object.get(&id))
    {
        return vec![*id];
    }
    let Some(dict) = document.resolve(source).as_dict() else {
        return Vec::new();
    };
    if dict.type_name() == Some("OCG") {
        return source
            .as_reference()
            .and_then(|id| layer_by_object.get(&id).copied())
            .into_iter()
            .collect();
    }
    let mut out = Vec::new();
    if let Some(groups) = dict
        .get("OCGs")
        .map(|value| document.resolve(value))
        .and_then(Object::as_array)
    {
        for group in groups {
            if let Some(id) = group
                .as_reference()
                .and_then(|id| layer_by_object.get(&id).copied())
            {
                if !out.contains(&id) {
                    out.push(id);
                }
            }
        }
    }
    out
}

fn operation_content_kind(
    document: &PdfDocument,
    page: &Page,
    operation: &Operation,
) -> Option<(PdfStructuredContentKind, Option<String>)> {
    match operation.operator.as_str() {
        "Tj" | "TJ" | "'" | "\"" => Some((PdfStructuredContentKind::Text, None)),
        "BI" => Some((PdfStructuredContentKind::Image, None)),
        "sh" => Some((
            PdfStructuredContentKind::Shading,
            operation.name(0).map(str::to_string),
        )),
        "S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" => {
            Some((PdfStructuredContentKind::Vector, None))
        }
        "Do" => {
            let name = operation.name(0)?.to_string();
            let subtype = document
                .resolve_in(&page.resources, "XObject")
                .and_then(Object::as_dict)
                .and_then(|objects| objects.get(&name))
                .map(|value| document.resolve(value))
                .and_then(Object::as_dict)
                .and_then(|dict| dict.get("Subtype"))
                .map(|value| document.resolve(value))
                .and_then(Object::as_name);
            match subtype {
                Some("Image") => Some((PdfStructuredContentKind::Image, Some(name))),
                Some("Form") => Some((PdfStructuredContentKind::Form, Some(name))),
                _ => None,
            }
        }
        _ => None,
    }
}

#[derive(Debug, Clone)]
struct NewTag {
    content_id: u32,
    page_index: u32,
    mcid: u32,
    object_id: ObjectId,
    role: String,
    alt_text: Option<String>,
}

#[derive(Debug, Clone)]
enum WriteChild {
    ExistingNode(u32),
    Leaf(Object),
    NewTag(NewTag),
}

fn encode_editor(
    editor: &PdfStructureEditor,
    document: &PdfDocument,
    original: &[u8],
) -> Result<Vec<u8>> {
    let parsed_pages = pages(document);
    if parsed_pages.len() != editor.pages.len()
        || parsed_pages
            .iter()
            .zip(&editor.pages)
            .any(|(page, source)| page.id != source.id)
    {
        return Err(CoreError::Encode(
            "the PDF page tree no longer matches the accessibility session".to_string(),
        ));
    }
    let catalog_id = document
        .trailer
        .get("Root")
        .and_then(Object::as_reference)
        .ok_or_else(|| CoreError::Encode("the PDF catalogue is not an object".to_string()))?;
    let mut catalog = document
        .catalog()
        .cloned()
        .ok_or_else(|| CoreError::Encode("the PDF has no catalogue".to_string()))?;
    let original_catalog = catalog.clone();
    let mut next = document.max_object_number().checked_add(1).ok_or_else(|| {
        CoreError::Encode("the PDF has no object numbers left for structure edits".to_string())
    })?;
    let mut replacements: BTreeMap<ObjectId, Object> = BTreeMap::new();

    if editor.state.visibility != editor.baseline.visibility {
        write_layer_visibility(editor, document, &mut catalog, &mut replacements)?;
    }

    let tag_content_ids = content_requiring_tags(editor);
    let needs_new_tags = !tag_content_ids.is_empty();
    let tree_changed = tree_state_changed(editor) || needs_new_tags;
    let mut root_id = editor.tree.root_id;
    let mut root_dict = editor.tree.root_dict.clone();
    if tree_changed && root_id.is_none() {
        let id = take_object_id(&mut next)?;
        root_id = Some(id);
        let mut dictionary = root_dict.unwrap_or_default();
        dictionary.set("Type", Object::Name("StructTreeRoot".to_string()));
        root_dict = Some(dictionary);
        catalog.set("StructTreeRoot", Object::Reference(id));
    }
    if tree_changed && root_id.is_none() {
        return Err(CoreError::Encode(
            "the tagged-PDF structure root has no indirect object children can point to"
                .to_string(),
        ));
    }

    let mut new_tags = Vec::new();
    let mut next_mcid_by_page: HashMap<u32, u32> = editor
        .pages
        .iter()
        .enumerate()
        .map(|(index, page)| {
            (
                index as u32,
                page.max_mcid.map_or(0, |mcid| mcid.saturating_add(1)),
            )
        })
        .collect();
    for content_id in tag_content_ids {
        let content = &editor.contents[editor.content_index(content_id)?];
        let mcid = *next_mcid_by_page
            .get(&content.public.page_index)
            .unwrap_or(&0);
        next_mcid_by_page.insert(content.public.page_index, mcid.saturating_add(1));
        let role = match content.public.kind {
            PdfStructuredContentKind::Text => "P",
            PdfStructuredContentKind::Image
            | PdfStructuredContentKind::Vector
            | PdfStructuredContentKind::Form
            | PdfStructuredContentKind::Shading => "Figure",
        }
        .to_string();
        new_tags.push(NewTag {
            content_id,
            page_index: content.public.page_index,
            mcid,
            object_id: take_object_id(&mut next)?,
            role,
            alt_text: editor.state.pending_alt.get(&content_id).cloned().flatten(),
        });
    }

    let mut assigned_parent_keys = HashMap::new();
    if tree_changed {
        let root_id = root_id.expect("tree changes established an indirect root");
        let mut root = root_dict.unwrap_or_default();
        write_existing_structure_nodes(editor, root_id, &mut replacements)?;
        let mut root_children =
            materialize_children(&editor.tree.original_root_children, None, editor)?;
        root_children.extend(new_tags.iter().cloned().map(WriteChild::NewTag));
        apply_page_reading_orders(editor, &mut root_children)?;
        if root_children_changed(editor, &root_children) || needs_new_tags {
            root.set("K", write_children_object(editor, &root_children)?);
        }

        assigned_parent_keys = write_tagged_pages(
            editor,
            document,
            &parsed_pages,
            root_id,
            &new_tags,
            &mut root,
            &mut catalog,
            &mut next,
            &mut replacements,
        )?;
        replacements.insert(root_id, Object::Dictionary(root));
        mark_catalog_tagged(document, &mut catalog, &mut replacements)?;
    }

    write_changed_page_programs(
        editor,
        document,
        &parsed_pages,
        &new_tags,
        &assigned_parent_keys,
        &mut next,
        &mut replacements,
    )?;

    if catalog != original_catalog {
        replacements.insert(catalog_id, Object::Dictionary(catalog));
    }
    if replacements.is_empty() {
        return Ok(original.to_vec());
    }
    append_objects(document, original, replacements.into_iter().collect())
}

fn content_requiring_tags(editor: &PdfStructureEditor) -> Vec<u32> {
    let mut ids = Vec::new();
    for (content_id, alt) in &editor.state.pending_alt {
        if alt.is_some()
            && editor
                .contents
                .get((*content_id - 1) as usize)
                .is_some_and(|content| content.public.structure_node_id.is_none())
        {
            ids.push(*content_id);
        }
    }
    for order in editor.state.page_reading_order.values() {
        for id in order {
            if editor
                .contents
                .get((*id - 1) as usize)
                .is_some_and(|content| content.public.structure_node_id.is_none())
                && !ids.contains(id)
            {
                ids.push(*id);
            }
        }
    }
    ids.sort_unstable();
    ids
}

fn tree_state_changed(editor: &PdfStructureEditor) -> bool {
    editor.state.node_alt != editor.baseline.node_alt
        || editor.state.node_parent != editor.baseline.node_parent
        || editor.state.child_orders != editor.baseline.child_orders
        || !editor.state.page_reading_order.is_empty()
}

fn write_layer_visibility(
    editor: &PdfStructureEditor,
    document: &PdfDocument,
    catalog: &mut Dictionary,
    replacements: &mut BTreeMap<ObjectId, Object>,
) -> Result<()> {
    let properties_source = catalog.get("OCProperties").cloned().ok_or_else(|| {
        CoreError::Encode("this PDF has no optional-content properties to edit".to_string())
    })?;
    let mut properties = resolve_with_pending(document, replacements, &properties_source)
        .as_dict()
        .cloned()
        .ok_or_else(|| {
            CoreError::Encode("the PDF /OCProperties is not a dictionary".to_string())
        })?;
    let default_source = properties
        .get("D")
        .cloned()
        .unwrap_or_else(|| Object::Dictionary(Dictionary::new()));
    let mut default = resolve_with_pending(document, replacements, &default_source)
        .as_dict()
        .cloned()
        .unwrap_or_default();
    let mut on: Vec<Object> = default
        .get("ON")
        .map(|value| resolve_with_pending(document, replacements, value))
        .and_then(Object::as_array)
        .map(<[Object]>::to_vec)
        .unwrap_or_default();
    let mut off: Vec<Object> = default
        .get("OFF")
        .map(|value| resolve_with_pending(document, replacements, value))
        .and_then(Object::as_array)
        .map(<[Object]>::to_vec)
        .unwrap_or_default();
    for (index, layer) in editor.layers.iter().enumerate() {
        if editor.state.visibility[index] == editor.baseline.visibility[index] {
            continue;
        }
        on.retain(|object| !same_reference_or_value(object, &layer.object));
        off.retain(|object| !same_reference_or_value(object, &layer.object));
        if editor.state.visibility[index] {
            on.push(layer.object.clone());
        } else {
            off.push(layer.object.clone());
        }
    }
    default.set("ON", Object::Array(on));
    default.set("OFF", Object::Array(off));
    let default_object = Object::Dictionary(default);
    if let Some(id) = default_source.as_reference() {
        replacements.insert(id, default_object);
    } else {
        properties.set("D", default_object);
    }
    let properties_object = Object::Dictionary(properties);
    if let Some(id) = properties_source.as_reference() {
        if default_source.as_reference().is_none() {
            replacements.insert(id, properties_object);
        }
    } else {
        catalog.set("OCProperties", properties_object);
    }
    Ok(())
}

fn same_reference_or_value(left: &Object, right: &Object) -> bool {
    match (left.as_reference(), right.as_reference()) {
        (Some(left), Some(right)) => left == right,
        _ => left == right,
    }
}

fn write_existing_structure_nodes(
    editor: &PdfStructureEditor,
    root_id: ObjectId,
    replacements: &mut BTreeMap<ObjectId, Object>,
) -> Result<()> {
    for (index, source) in editor.tree.nodes.iter().enumerate() {
        let alt_changed = editor.state.node_alt[index] != editor.baseline.node_alt[index];
        let parent_changed = editor.state.node_parent[index] != editor.baseline.node_parent[index];
        let children_changed = editor.state.child_orders.get(&Some(source.id))
            != editor.baseline.child_orders.get(&Some(source.id))
            || editor
                .state
                .node_parent
                .iter()
                .zip(&editor.baseline.node_parent)
                .any(|(after, before)| {
                    (*after == Some(source.id) || *before == Some(source.id)) && after != before
                });
        if !alt_changed && !parent_changed && !children_changed {
            continue;
        }
        let source_id = source.source_id.ok_or_else(|| {
            CoreError::Encode(
                "a direct tagged-PDF structure dictionary cannot be patched safely".to_string(),
            )
        })?;
        let mut dict = source.source_dict.clone();
        if alt_changed {
            match &editor.state.node_alt[index] {
                Some(text) => dict.set("Alt", text_string(text)),
                None => dict.remove("Alt"),
            }
        }
        if parent_changed {
            let parent = match editor.state.node_parent[index] {
                Some(parent) => editor.tree.nodes[(parent - 1) as usize]
                    .source_id
                    .ok_or_else(|| {
                        CoreError::Encode(
                            "a moved structure element's new parent has no PDF object".to_string(),
                        )
                    })?,
                None => root_id,
            };
            dict.set("P", Object::Reference(parent));
        }
        if children_changed {
            let children =
                materialize_children(&source.original_children, Some(source.id), editor)?;
            if children.is_empty() {
                dict.remove("K");
            } else {
                dict.set("K", write_children_object(editor, &children)?);
            }
        }
        replacements.insert(source_id, Object::Dictionary(dict));
    }
    Ok(())
}

fn materialize_children(
    original: &[TreeChild],
    parent: Option<u32>,
    editor: &PdfStructureEditor,
) -> Result<Vec<WriteChild>> {
    let ordered = editor
        .state
        .child_orders
        .get(&parent)
        .cloned()
        .unwrap_or_default();
    for id in &ordered {
        if editor.state.node_parent[(*id - 1) as usize] != parent {
            return Err(CoreError::Encode(
                "internal tagged-PDF parent and child order disagree".to_string(),
            ));
        }
    }
    let mut next_node = 0usize;
    let mut out = Vec::new();
    for child in original {
        match child {
            TreeChild::Node(_) => {
                if let Some(id) = ordered.get(next_node) {
                    out.push(WriteChild::ExistingNode(*id));
                    next_node += 1;
                }
            }
            TreeChild::Leaf(object) => out.push(WriteChild::Leaf(object.clone())),
        }
    }
    out.extend(
        ordered[next_node..]
            .iter()
            .copied()
            .map(WriteChild::ExistingNode),
    );
    Ok(out)
}

fn write_children_object(editor: &PdfStructureEditor, children: &[WriteChild]) -> Result<Object> {
    let objects: Vec<Object> = children
        .iter()
        .map(|child| match child {
            WriteChild::ExistingNode(id) => editor.tree.nodes[(*id - 1) as usize]
                .source_id
                .map(Object::Reference)
                .unwrap_or_else(|| editor.tree.nodes[(*id - 1) as usize].source_object.clone()),
            WriteChild::Leaf(object) => object.clone(),
            WriteChild::NewTag(tag) => Object::Reference(tag.object_id),
        })
        .collect();
    Ok(if objects.len() == 1 {
        objects
            .into_iter()
            .next()
            .unwrap_or(Object::Array(Vec::new()))
    } else {
        Object::Array(objects)
    })
}

fn root_children_changed(editor: &PdfStructureEditor, children: &[WriteChild]) -> bool {
    let current: Vec<u32> = children
        .iter()
        .filter_map(|child| match child {
            WriteChild::ExistingNode(id) => Some(*id),
            _ => None,
        })
        .collect();
    current != node_children(&editor.tree.original_root_children)
}

fn apply_page_reading_orders(
    editor: &PdfStructureEditor,
    children: &mut Vec<WriteChild>,
) -> Result<()> {
    for (page_index, order) in &editor.state.page_reading_order {
        let mut desired = Vec::with_capacity(order.len());
        for content_id in order {
            let content = &editor.contents[editor.content_index(*content_id)?];
            if content.public.page_index != *page_index {
                return Err(CoreError::Encode(
                    "a page reading order contains an object from another page".to_string(),
                ));
            }
            if let Some(node_id) = content.public.structure_node_id {
                desired.push(WriteChild::ExistingNode(node_id));
            } else {
                let tag = children
                    .iter()
                    .find_map(|child| match child {
                        WriteChild::NewTag(tag) if tag.content_id == *content_id => {
                            Some(tag.clone())
                        }
                        _ => None,
                    })
                    .ok_or_else(|| {
                        CoreError::Encode(
                            "an untagged reading-order object has no pending structure element"
                                .to_string(),
                        )
                    })?;
                desired.push(WriteChild::NewTag(tag));
            }
        }
        let belongs = |candidate: &WriteChild| {
            match candidate {
            WriteChild::ExistingNode(id) => desired.iter().any(
                |wanted| matches!(wanted, WriteChild::ExistingNode(wanted) if wanted == id),
            ),
            WriteChild::NewTag(tag) => desired.iter().any(|wanted| {
                matches!(wanted, WriteChild::NewTag(wanted) if wanted.content_id == tag.content_id)
            }),
            WriteChild::Leaf(_) => false,
        }
        };
        let insertion = children.iter().position(&belongs).unwrap_or(children.len());
        children.retain(|child| !belongs(child));
        children.splice(insertion..insertion, desired);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn write_tagged_pages(
    editor: &PdfStructureEditor,
    document: &PdfDocument,
    parsed_pages: &[Page],
    root_id: ObjectId,
    tags: &[NewTag],
    root: &mut Dictionary,
    _catalog: &mut Dictionary,
    _next: &mut u32,
    replacements: &mut BTreeMap<ObjectId, Object>,
) -> Result<HashMap<u32, i64>> {
    let mut assigned = HashMap::new();
    if tags.is_empty() {
        return Ok(assigned);
    }
    let mut parent_tree = root.get("ParentTree").cloned();
    let mut next_key = root
        .get("ParentTreeNextKey")
        .map(|value| resolve_with_pending(document, replacements, value))
        .and_then(Object::as_i64)
        .unwrap_or(0)
        .max(
            max_number_tree_key(document, replacements, parent_tree.as_ref(), 0)?.saturating_add(1),
        );
    for (page_index, page) in parsed_pages.iter().enumerate() {
        let page_tags: Vec<&NewTag> = tags
            .iter()
            .filter(|tag| tag.page_index as usize == page_index)
            .collect();
        if page_tags.is_empty() {
            continue;
        }
        let page_id = page.id.ok_or_else(|| {
            CoreError::Encode(
                "a direct PDF page cannot receive tagged content because `/Pg` needs an object reference"
                    .to_string(),
            )
        })?;
        let key = editor.pages[page_index]
            .original_struct_parents
            .unwrap_or_else(|| {
                let key = next_key;
                next_key = next_key.saturating_add(1);
                key
            });
        assigned.insert(page_index as u32, key);
        let mut parent_array = match parent_tree.as_ref() {
            Some(tree) => find_number_tree_value(document, replacements, tree, key, 0)?
                .map(|value| resolve_with_pending(document, replacements, &value).clone())
                .and_then(|value| value.as_array().map(<[Object]>::to_vec))
                .unwrap_or_default(),
            None => Vec::new(),
        };
        for tag in &page_tags {
            let mcid = tag.mcid as usize;
            if parent_array.len() <= mcid {
                parent_array.resize(mcid + 1, Object::Null);
            }
            if !matches!(parent_array[mcid], Object::Null) {
                return Err(CoreError::Encode(format!(
                    "page {} already has a structure parent at MCID {}",
                    page_index + 1,
                    mcid
                )));
            }
            parent_array[mcid] = Object::Reference(tag.object_id);
            let mut node = Dictionary::new();
            node.set("Type", Object::Name("StructElem".to_string()));
            node.set("S", Object::Name(tag.role.clone()));
            node.set("P", Object::Reference(root_id));
            node.set("Pg", Object::Reference(page_id));
            node.set("K", Object::Integer(tag.mcid as i64));
            if let Some(alt) = &tag.alt_text {
                node.set("Alt", text_string(alt));
            }
            replacements.insert(tag.object_id, Object::Dictionary(node));
        }
        parent_tree = Some(update_number_tree_value(
            document,
            replacements,
            parent_tree,
            key,
            Object::Array(parent_array),
            0,
        )?);
    }
    if let Some(parent_tree) = parent_tree {
        root.set("ParentTree", parent_tree);
    }
    root.set("ParentTreeNextKey", Object::Integer(next_key));
    Ok(assigned)
}

fn mark_catalog_tagged(
    document: &PdfDocument,
    catalog: &mut Dictionary,
    replacements: &mut BTreeMap<ObjectId, Object>,
) -> Result<()> {
    let source = catalog.get("MarkInfo").cloned();
    let mut mark = source
        .as_ref()
        .map(|value| resolve_with_pending(document, replacements, value))
        .and_then(Object::as_dict)
        .cloned()
        .unwrap_or_default();
    mark.set("Marked", Object::Boolean(true));
    match source.and_then(|value| value.as_reference()) {
        Some(id) => {
            replacements.insert(id, Object::Dictionary(mark));
        }
        None => catalog.set("MarkInfo", Object::Dictionary(mark)),
    }
    Ok(())
}

fn write_changed_page_programs(
    editor: &PdfStructureEditor,
    document: &PdfDocument,
    parsed_pages: &[Page],
    tags: &[NewTag],
    assigned_parent_keys: &HashMap<u32, i64>,
    next: &mut u32,
    replacements: &mut BTreeMap<ObjectId, Object>,
) -> Result<()> {
    for page in parsed_pages {
        let page_memberships: Vec<(usize, &MembershipInternal)> = editor
            .memberships
            .iter()
            .enumerate()
            .filter(|(_, membership)| membership.public.page_index == page.index as u32)
            .filter(|(index, membership)| {
                editor.state.membership_layers[*index] != membership.original_layers
            })
            .collect();
        let page_tags: Vec<&NewTag> = tags
            .iter()
            .filter(|tag| tag.page_index == page.index as u32)
            .collect();
        if page_memberships.is_empty() && page_tags.is_empty() {
            continue;
        }
        if let Some(reason) = page_content_refusal(page) {
            return Err(CoreError::Encode(reason));
        }
        let page_id = page.id.ok_or_else(|| {
            CoreError::Encode("that PDF page has no object Titan can replace".to_string())
        })?;
        let content = page_content_checked(document, page)?;
        let operations = parse_content_strict(&content)?;
        let mut patches: Vec<(usize, usize, Vec<u8>)> = Vec::new();
        let mut wrappers: HashMap<usize, (Vec<u8>, Vec<u8>)> = HashMap::new();
        let mut page_dict = page.dict.clone();
        let mut resources = page.resources.clone();
        let mut properties = resources
            .get("Properties")
            .map(|value| document.resolve(value))
            .and_then(Object::as_dict)
            .cloned()
            .unwrap_or_default();
        let mut properties_changed = false;

        for (index, membership) in page_memberships {
            let layers = &editor.state.membership_layers[index];
            match membership.source {
                MembershipSource::Existing { bdc, emc } => {
                    let bdc_operation = operations.get(bdc).ok_or_else(|| {
                        CoreError::Encode(
                            "a PDF layer marker no longer matches its page program".to_string(),
                        )
                    })?;
                    let emc_operation = operations.get(emc).ok_or_else(|| {
                        CoreError::Encode(
                            "a PDF layer marker has no matching end marker".to_string(),
                        )
                    })?;
                    if layers.is_empty() {
                        patches.push((bdc_operation.span.0, bdc_operation.span.1, Vec::new()));
                        patches.push((emc_operation.span.0, emc_operation.span.1, Vec::new()));
                    } else {
                        let (name, object) =
                            membership_property(editor, &properties, layers, membership)?;
                        properties.set(&name, object);
                        properties_changed = true;
                        patches.push((
                            bdc_operation.span.0,
                            bdc_operation.span.1,
                            format!("/OC /{name} BDC").into_bytes(),
                        ));
                    }
                }
                MembershipSource::Operation { operation } => {
                    if !layers.is_empty() {
                        let (name, object) =
                            membership_property(editor, &properties, layers, membership)?;
                        properties.set(&name, object);
                        properties_changed = true;
                        let wrapper = wrappers.entry(operation).or_default();
                        wrapper
                            .0
                            .extend_from_slice(format!("/OC /{name} BDC\n").as_bytes());
                        wrapper.1.splice(0..0, b"\nEMC".iter().copied());
                    }
                }
            }
        }
        for tag in &page_tags {
            let content = &editor.contents[editor.content_index(tag.content_id)?];
            let operation = content.public.operation_index as usize;
            let wrapper = wrappers.entry(operation).or_default();
            wrapper.0.extend_from_slice(
                format!("/{} << /MCID {} >> BDC\n", tag.role, tag.mcid).as_bytes(),
            );
            wrapper.1.splice(0..0, b"\nEMC".iter().copied());
        }
        for (operation, (prefix, suffix)) in wrappers {
            let source = operations.get(operation).ok_or_else(|| {
                CoreError::Encode(
                    "a tagged page object no longer matches its content operation".to_string(),
                )
            })?;
            let bytes = content.get(source.span.0..source.span.1).ok_or_else(|| {
                CoreError::Encode("a PDF operation has invalid source coordinates".to_string())
            })?;
            let mut replacement = prefix;
            replacement.extend_from_slice(bytes);
            replacement.extend_from_slice(&suffix);
            patches.push((source.span.0, source.span.1, replacement));
        }
        patches.sort_by_key(|(start, _, _)| *start);
        for pair in patches.windows(2) {
            if pair[0].1 > pair[1].0 {
                return Err(CoreError::Encode(
                    "two PDF layer or tagging edits overlap in the same content scope".to_string(),
                ));
            }
        }
        let mut rewritten = content;
        for (start, end, replacement) in patches.into_iter().rev() {
            rewritten.splice(start..end, replacement);
        }
        if properties_changed {
            resources.set("Properties", Object::Dictionary(properties));
            page_dict.set("Resources", Object::Dictionary(resources));
        }
        if editor.pages[page.index].original_struct_parents.is_none() && !page_tags.is_empty() {
            let key = *assigned_parent_keys
                .get(&(page.index as u32))
                .ok_or_else(|| {
                    CoreError::Encode(
                        "a newly tagged page has no assigned structure-parent key".to_string(),
                    )
                })?;
            page_dict.set("StructParents", Object::Integer(key));
        }
        let content_id = take_object_id(next)?;
        let mut stream_dict = Dictionary::new();
        stream_dict.set("Length", Object::Integer(rewritten.len() as i64));
        replacements.insert(
            content_id,
            Object::Stream(Stream {
                dict: stream_dict,
                raw: rewritten,
            }),
        );
        page_dict.set("Contents", Object::Reference(content_id));
        update_page_for_new_content(&mut page_dict);
        replacements.insert(page_id, Object::Dictionary(page_dict));
    }
    Ok(())
}

fn membership_property(
    editor: &PdfStructureEditor,
    existing: &Dictionary,
    layer_ids: &[u32],
    membership: &MembershipInternal,
) -> Result<(String, Object)> {
    let name = unique_property_name(existing, membership.public.id);
    if layer_ids.len() == 1 && membership.source_ocmd.is_none() {
        return Ok((
            name,
            editor.layers[editor.layer_index(layer_ids[0])?]
                .object
                .clone(),
        ));
    }
    let mut dictionary = membership.source_ocmd.clone().unwrap_or_default();
    dictionary.set("Type", Object::Name("OCMD".to_string()));
    dictionary.set(
        "OCGs",
        Object::Array(
            layer_ids
                .iter()
                .map(|layer| {
                    editor.layers[editor.layer_index(*layer)?]
                        .source_id
                        .map(Object::Reference)
                        .ok_or_else(|| {
                            CoreError::Encode(
                                "a direct optional-content group cannot be combined into a membership dictionary"
                                    .to_string(),
                            )
                        })
                })
                .collect::<Result<Vec<_>>>()?,
        ),
    );
    if !dictionary.contains("P") {
        dictionary.set("P", Object::Name("AllOn".to_string()));
    }
    Ok((name, Object::Dictionary(dictionary)))
}

fn unique_property_name(existing: &Dictionary, membership_id: u32) -> String {
    for suffix in 0u32..=u32::MAX {
        let candidate = if suffix == 0 {
            format!("TitanLayer{membership_id}")
        } else {
            format!("TitanLayer{membership_id}_{suffix}")
        };
        if !existing.contains(&candidate) {
            return candidate;
        }
    }
    unreachable!("a page cannot contain every u32 layer property name")
}

fn resolve_with_pending<'a>(
    document: &'a PdfDocument,
    replacements: &'a BTreeMap<ObjectId, Object>,
    object: &'a Object,
) -> &'a Object {
    let mut current = object;
    for _ in 0..32 {
        let Object::Reference(id) = current else {
            return current;
        };
        current = replacements
            .get(id)
            .or_else(|| document.get(*id))
            .unwrap_or(&Object::Null);
    }
    &Object::Null
}

fn find_number_tree_value(
    document: &PdfDocument,
    replacements: &BTreeMap<ObjectId, Object>,
    source: &Object,
    key: i64,
    depth: usize,
) -> Result<Option<Object>> {
    if depth > MAX_STRUCTURE_DEPTH {
        return Err(CoreError::Decode(
            "the tagged-PDF parent tree is nested too deeply".to_string(),
        ));
    }
    let Some(dict) = resolve_with_pending(document, replacements, source).as_dict() else {
        return Ok(None);
    };
    if let Some(nums) = dict
        .get("Nums")
        .map(|value| resolve_with_pending(document, replacements, value))
        .and_then(Object::as_array)
    {
        for pair in nums.chunks_exact(2) {
            if pair[0].as_i64() == Some(key) {
                return Ok(Some(pair[1].clone()));
            }
        }
    }
    if let Some(kids) = dict
        .get("Kids")
        .map(|value| resolve_with_pending(document, replacements, value))
        .and_then(Object::as_array)
    {
        for kid in kids {
            if let Some(value) =
                find_number_tree_value(document, replacements, kid, key, depth + 1)?
            {
                return Ok(Some(value));
            }
        }
    }
    Ok(None)
}

fn max_number_tree_key(
    document: &PdfDocument,
    replacements: &BTreeMap<ObjectId, Object>,
    source: Option<&Object>,
    depth: usize,
) -> Result<i64> {
    let Some(source) = source else {
        return Ok(-1);
    };
    if depth > MAX_STRUCTURE_DEPTH {
        return Err(CoreError::Decode(
            "the tagged-PDF parent tree is nested too deeply".to_string(),
        ));
    }
    let Some(dict) = resolve_with_pending(document, replacements, source).as_dict() else {
        return Ok(-1);
    };
    let mut maximum = dict
        .get("Nums")
        .map(|value| resolve_with_pending(document, replacements, value))
        .and_then(Object::as_array)
        .into_iter()
        .flatten()
        .step_by(2)
        .filter_map(Object::as_i64)
        .max()
        .unwrap_or(-1);
    if let Some(kids) = dict
        .get("Kids")
        .map(|value| resolve_with_pending(document, replacements, value))
        .and_then(Object::as_array)
    {
        for kid in kids {
            maximum = maximum.max(max_number_tree_key(
                document,
                replacements,
                Some(kid),
                depth + 1,
            )?);
        }
    }
    Ok(maximum)
}

fn update_number_tree_value(
    document: &PdfDocument,
    replacements: &mut BTreeMap<ObjectId, Object>,
    source: Option<Object>,
    key: i64,
    value: Object,
    depth: usize,
) -> Result<Object> {
    let Some(source) = source else {
        let mut dict = Dictionary::new();
        dict.set("Nums", Object::Array(vec![Object::Integer(key), value]));
        return Ok(Object::Dictionary(dict));
    };
    if depth > MAX_STRUCTURE_DEPTH {
        return Err(CoreError::Encode(
            "the tagged-PDF parent tree is nested too deeply to update safely".to_string(),
        ));
    }
    let mut dict = resolve_with_pending(document, replacements, &source)
        .as_dict()
        .cloned()
        .ok_or_else(|| CoreError::Encode("the PDF parent tree is not a dictionary".to_string()))?;
    if let Some(nums_source) = dict.get("Nums").cloned() {
        let mut nums = resolve_with_pending(document, replacements, &nums_source)
            .as_array()
            .map(<[Object]>::to_vec)
            .unwrap_or_default();
        for pair in nums.chunks_exact_mut(2) {
            if pair[0].as_i64() == Some(key) {
                pair[1] = value;
                dict.set("Nums", Object::Array(nums));
                return persist_number_tree_node(source, dict, replacements);
            }
        }
    }
    if let Some(kids_source) = dict.get("Kids").cloned() {
        let mut kids = resolve_with_pending(document, replacements, &kids_source)
            .as_array()
            .map(<[Object]>::to_vec)
            .unwrap_or_default();
        for position in 0..kids.len() {
            if find_number_tree_value(document, replacements, &kids[position], key, depth + 1)?
                .is_some()
            {
                kids[position] = update_number_tree_value(
                    document,
                    replacements,
                    Some(kids[position].clone()),
                    key,
                    value,
                    depth + 1,
                )?;
                dict.set("Kids", Object::Array(kids));
                return persist_number_tree_node(source, dict, replacements);
            }
        }
    }
    // New keys are always allocated above every existing key. Keeping the old
    // tree as the first child preserves every foreign leaf and its dictionary;
    // the new one-entry leaf is the only structure Titan invents.
    let mut leaf = Dictionary::new();
    leaf.set("Nums", Object::Array(vec![Object::Integer(key), value]));
    let limits = Object::Array(vec![Object::Integer(key), Object::Integer(key)]);
    leaf.set("Limits", limits.clone());
    let mut root = Dictionary::new();
    root.set(
        "Kids",
        Object::Array(vec![source, Object::Dictionary(leaf)]),
    );
    let minimum = max_number_tree_key(document, replacements, root.get("Kids"), depth + 1)?;
    root.set(
        "Limits",
        Object::Array(vec![
            Object::Integer(minimum.min(key)),
            Object::Integer(key),
        ]),
    );
    Ok(Object::Dictionary(root))
}

fn persist_number_tree_node(
    source: Object,
    dict: Dictionary,
    replacements: &mut BTreeMap<ObjectId, Object>,
) -> Result<Object> {
    if let Some(id) = source.as_reference() {
        replacements.insert(id, Object::Dictionary(dict));
        Ok(source)
    } else {
        Ok(Object::Dictionary(dict))
    }
}

fn take_object_id(next: &mut u32) -> Result<ObjectId> {
    let id = (*next, 0);
    *next = next.checked_add(1).ok_or_else(|| {
        CoreError::Encode("the PDF has no object numbers left for this edit".to_string())
    })?;
    Ok(id)
}
