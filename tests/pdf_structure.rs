//! P2 H: optional-content layers and tagged-PDF accessibility.

#[cfg(feature = "bridge")]
use one_pdf::api::{document as document_api, pdf_canvas as pdf_api};
use one_pdf::codec::pdf::document::PdfDocument;
use one_pdf::codec::pdf::object::{Dictionary, Object};
use one_pdf::codec::pdf::structure::{
    PdfStructureEditor, PdfStructuredContent, PdfStructuredContentKind,
};
use one_pdf::codec::FormatId;
use one_pdf::core::document::Document;

fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|error| panic!("missing fixture {path}: {error}"))
}

fn object_dict(document: &PdfDocument, number: u32) -> Dictionary {
    document
        .resolve(&Object::Reference((number, 0)))
        .as_dict()
        .cloned()
        .unwrap_or_else(|| panic!("object {number} is not a dictionary"))
}

fn object_text(document: &PdfDocument, dictionary: &Dictionary, key: &str) -> String {
    let bytes = dictionary
        .get(key)
        .map(|value| document.resolve(value))
        .and_then(Object::as_bytes)
        .unwrap_or_else(|| panic!("/{key} is not a string"));
    if let [0xfe, 0xff, rest @ ..] = bytes {
        let units: Vec<u16> = rest
            .chunks_exact(2)
            .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
            .collect();
        String::from_utf16(&units).expect("UTF-16 PDF string")
    } else {
        String::from_utf8(bytes.to_vec()).expect("ASCII PDF string")
    }
}

fn images(content: &[PdfStructuredContent]) -> Vec<PdfStructuredContent> {
    content
        .iter()
        .filter(|content| content.kind == PdfStructuredContentKind::Image)
        .cloned()
        .collect()
}

#[test]
fn layers_structure_alt_text_and_reading_order_are_exposed_together() {
    let editor = PdfStructureEditor::from_bytes(&fixture("titan-structure.pdf")).expect("read");
    assert_eq!(
        editor
            .layers()
            .iter()
            .map(|layer| (layer.name.as_str(), layer.visible, layer.locked))
            .collect::<Vec<_>>(),
        vec![("Foreground", true, false), ("Background", false, true)]
    );

    let memberships = editor.memberships();
    let foreground = memberships
        .iter()
        .find(|membership| membership.layer_ids == [1])
        .expect("foreground scope");
    assert_eq!(
        foreground.content_ids.len(),
        2,
        "text and image share one scope"
    );
    assert!(memberships
        .iter()
        .any(|membership| membership.layer_ids == [1, 2]));
    assert!(memberships
        .iter()
        .any(|membership| membership.layer_ids.is_empty()));

    let nodes = editor.structure_nodes();
    assert_eq!(nodes.len(), 2);
    assert_eq!(nodes[0].role, "CustomP");
    assert_eq!(nodes[0].mapped_role, "P");
    assert_eq!(nodes[0].actual_text.as_deref(), Some("Layered text"));
    assert_eq!(nodes[0].language.as_deref(), Some("en-GB"));
    assert_eq!(nodes[1].role, "Figure");
    assert_eq!(nodes[1].alt_text.as_deref(), Some("Old image description"));
    assert_eq!(nodes[1].title.as_deref(), Some("Chart"));

    let content = editor.content();
    assert_eq!(content.len(), 5);
    let images = images(&content);
    assert_eq!(images.len(), 2);
    assert!(images[0].structure_node_id.is_some());
    assert_eq!(images[0].alt_text.as_deref(), Some("Old image description"));
    assert!(images[1].structure_node_id.is_none());
    assert!(images[1].alt_text.is_none());
}

#[test]
fn layer_visibility_and_membership_round_trip_without_rebuilding_foreign_dictionaries() {
    let original = fixture("titan-structure.pdf");
    let mut editor = PdfStructureEditor::from_bytes(&original).expect("read");
    editor.set_layer_visible(1, false).expect("hide foreground");
    let foreground = editor
        .memberships()
        .into_iter()
        .find(|membership| membership.layer_ids == [1])
        .expect("foreground membership");
    editor
        .set_membership_layers(foreground.id, vec![2])
        .expect("move scope to background");
    assert!(editor.can_undo());
    assert!(editor.undo());
    assert_eq!(
        editor
            .memberships()
            .into_iter()
            .find(|membership| membership.id == foreground.id)
            .unwrap()
            .layer_ids,
        [1]
    );
    assert!(editor.redo());

    let saved = editor.encode(&original, "").expect("save");
    assert!(
        saved.starts_with(&original),
        "the source revision was rewritten"
    );
    let reopened = PdfStructureEditor::from_bytes(&saved).expect("reopen");
    assert!(!reopened.layers()[0].visible);
    assert!(reopened
        .memberships()
        .iter()
        .any(|membership| membership.layer_ids == [2] && membership.content_ids.len() == 2));

    let document = PdfDocument::parse(&saved).expect("parse saved PDF");
    assert_eq!(
        object_text(&document, &object_dict(&document, 8), "CustomOC"),
        "keep-oc"
    );
    assert_eq!(
        object_text(&document, &object_dict(&document, 14), "CustomConfig"),
        "keep-config"
    );
    assert_eq!(
        object_dict(&document, 9)
            .get("VendorLayer")
            .and_then(Object::as_i64),
        Some(9)
    );
}

#[test]
fn an_existing_figure_alt_description_is_patched_in_place() {
    let original = fixture("titan-structure.pdf");
    let mut editor = PdfStructureEditor::from_bytes(&original).expect("read");
    let image = images(&editor.content())[0].clone();
    editor
        .set_content_alt_text(image.id, Some("Revenue, rising from 4 to 12".to_string()))
        .expect("describe figure");
    assert!(editor.undo());
    assert_eq!(
        images(&editor.content())[0].alt_text.as_deref(),
        Some("Old image description")
    );
    assert!(editor.redo());

    let saved = editor.encode(&original, "").expect("save");
    let document = PdfDocument::parse(&saved).expect("parse");
    let figure = object_dict(&document, 16);
    assert_eq!(
        object_text(&document, &figure, "Alt"),
        "Revenue, rising from 4 to 12"
    );
    assert_eq!(
        object_text(&document, &figure, "CustomNode"),
        "keep-figure-node"
    );
    let reopened = PdfStructureEditor::from_bytes(&saved).expect("reopen");
    assert_eq!(
        images(&reopened.content())[0].alt_text.as_deref(),
        Some("Revenue, rising from 4 to 12")
    );
}

#[test]
fn an_untagged_image_gets_a_figure_mcid_parent_tree_entry_and_alt_text() {
    let original = fixture("titan-structure.pdf");
    let mut editor = PdfStructureEditor::from_bytes(&original).expect("read");
    let image = images(&editor.content())[1].clone();
    editor
        .set_content_alt_text(image.id, Some("Red and green sample".to_string()))
        .expect("tag and describe image");
    let saved = editor.encode(&original, "").expect("save");
    assert!(saved.starts_with(&original));

    let reopened = PdfStructureEditor::from_bytes(&saved).expect("reopen");
    let untagged_source_image = images(&reopened.content())[1].clone();
    assert!(untagged_source_image.structure_node_id.is_some());
    assert_eq!(
        untagged_source_image.alt_text.as_deref(),
        Some("Red and green sample")
    );

    let document = PdfDocument::parse(&saved).expect("parse");
    let page = object_dict(&document, 3);
    assert_eq!(page.get("StructParents").and_then(Object::as_i64), Some(7));
    assert_eq!(object_text(&document, &page, "CustomPage"), "keep-page");
    let root = object_dict(&document, 12);
    assert_eq!(object_text(&document, &root, "CustomRoot"), "keep-root");
    assert!(root.get("ParentTree").is_some());
    let parent_tree = object_dict(&document, 13);
    assert_eq!(
        object_text(&document, &parent_tree, "CustomTree"),
        "keep-tree"
    );
}

#[test]
fn page_reading_order_tags_missing_objects_and_survives_reopen() {
    let original = fixture("titan-structure.pdf");
    let mut editor = PdfStructureEditor::from_bytes(&original).expect("read");
    let mut desired = editor.content();
    desired.reverse();
    let desired_ids: Vec<u32> = desired.iter().map(|content| content.id).collect();
    editor
        .set_page_reading_order(0, desired_ids)
        .expect("set complete reading order");
    let saved = editor.encode(&original, "").expect("save");

    let reopened = PdfStructureEditor::from_bytes(&saved).expect("reopen");
    let physical = reopened.content();
    let physical_positions: std::collections::HashMap<u32, usize> = physical
        .iter()
        .enumerate()
        .map(|(position, content)| (content.id, position))
        .collect();
    let mut content = physical;
    assert!(content
        .iter()
        .all(|content| content.structure_node_id.is_some()));
    content.sort_by_key(|content| content.reading_index);
    assert_eq!(
        content
            .iter()
            .map(|content| physical_positions[&content.id])
            .collect::<Vec<_>>(),
        vec![4, 3, 2, 1, 0]
    );
}

#[test]
fn an_existing_structure_tree_can_be_reordered_and_undone_as_a_tree() {
    let original = fixture("titan-structure.pdf");
    let mut editor = PdfStructureEditor::from_bytes(&original).expect("read");
    let nodes = editor.structure_nodes();
    editor
        .reorder_structure_node(nodes[1].id, None, 0)
        .expect("move figure first");
    assert_eq!(editor.structure_nodes()[1].sibling_index, 0);
    assert!(editor.undo());
    assert_eq!(editor.structure_nodes()[1].sibling_index, 1);
    assert!(editor.redo());

    let saved = editor.encode(&original, "").expect("save");
    let reopened = PdfStructureEditor::from_bytes(&saved).expect("reopen");
    assert_eq!(reopened.structure_nodes()[0].role, "Figure");
    assert_eq!(reopened.structure_nodes()[1].role, "CustomP");
    let document = PdfDocument::parse(&saved).expect("parse");
    assert_eq!(
        object_text(&document, &object_dict(&document, 15), "CustomNode"),
        "keep-text-node"
    );
}

#[test]
fn locked_layers_bad_orders_stale_inputs_and_unsafe_page_rewrites_refuse_before_mutation() {
    let original = fixture("titan-structure.pdf");
    let mut editor = PdfStructureEditor::from_bytes(&original).expect("read");
    assert!(editor.set_layer_visible(2, true).is_err());
    assert!(!editor.can_undo(), "locked-layer refusal mutated history");

    let ids: Vec<u32> = editor.content().iter().map(|content| content.id).collect();
    let duplicate = vec![ids[0]; ids.len()];
    assert!(editor.set_page_reading_order(0, duplicate).is_err());
    assert!(!editor.can_undo(), "invalid order mutated history");

    editor.set_layer_visible(1, false).expect("valid edit");
    let changed_source = fixture("titan-sample.pdf");
    let error = editor
        .encode(&changed_source, "")
        .expect_err("stale bytes must refuse")
        .to_string();
    assert!(error.contains("changed"), "unexpected refusal: {error}");

    let piece_info = fixture("titan-pieceinfo.pdf");
    let mut unsafe_editor = PdfStructureEditor::from_bytes(&piece_info).expect("read unsafe page");
    let content_ids: Vec<u32> = unsafe_editor
        .content()
        .iter()
        .map(|content| content.id)
        .collect();
    let error = unsafe_editor
        .set_page_reading_order(0, content_ids)
        .expect_err("tagging rewrites /PieceInfo content")
        .to_string();
    assert!(error.contains("PieceInfo"), "unexpected refusal: {error}");
    assert!(!unsafe_editor.can_undo(), "refusal changed editor state");
}

#[test]
fn no_op_structure_session_returns_the_exact_source_bytes() {
    let original = fixture("titan-structure.pdf");
    let mut editor = PdfStructureEditor::from_bytes(&original).expect("read");
    editor
        .set_layer_visible(1, true)
        .expect("same visibility is a no-op");
    let image = images(&editor.content())[0].clone();
    editor
        .set_content_alt_text(image.id, Some("Old image description".to_string()))
        .expect("same alt text is a no-op");
    assert!(!editor.has_changes());
    assert!(!editor.can_undo());
    assert_eq!(editor.encode(&original, "").expect("encode"), original);
}

#[test]
fn document_handle_surface_tracks_revision_history_and_encodes_structure_edits() {
    let original = fixture("titan-structure.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open document");
    assert_eq!(document.pdf_layers().expect("layers").len(), 2);
    assert_eq!(document.pdf_structure_nodes().expect("tree").len(), 2);
    assert_eq!(document.pdf_structured_content().expect("content").len(), 5);
    let revision = document.stats().revision;
    document
        .set_pdf_layer_visible(1, false)
        .expect("hide layer through document surface");
    assert_eq!(document.stats().revision, revision + 1);
    assert!(document.stats().can_undo);
    assert!(document.stats().dirty);
    document.undo_pdf_structure().expect("undo structure");
    assert!(
        !document.stats().dirty,
        "undo returned to the open revision"
    );
    document.redo_pdf_structure().expect("redo structure");
    let saved = document
        .encode()
        .expect("encode structure through document");
    assert!(saved.starts_with(&original));
    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen document");
    assert!(!reopened.pdf_layers().expect("layers")[0].visible);
}

#[test]
fn document_refuses_mixing_structure_and_canvas_modes_before_mutation() {
    let original = fixture("titan-structure.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open document");
    document
        .set_pdf_layer_visible(1, false)
        .expect("structure edit");
    let before = document.stats();
    let error = document
        .add_pdf_canvas_page(1, 612.0, 792.0)
        .expect_err("canvas edit after structure must refuse")
        .to_string();
    assert!(
        error.contains("accessibility"),
        "unexpected refusal: {error}"
    );
    let after = document.stats();
    assert_eq!(after.revision, before.revision);
    assert_eq!(document.pdf_canvas_pages().expect("pages").len(), 1);
}

#[cfg(feature = "bridge")]
#[test]
fn bridge_shaped_structure_calls_execute_against_an_opaque_document_handle() {
    let original = fixture("titan-structure.pdf");
    let handle =
        document_api::open_document(original.clone(), document_api::TitanFormat::Pdf, None)
            .expect("open bridge document");
    let layers = pdf_api::pdf_layers(handle).expect("bridge layers");
    assert_eq!(layers.len(), 2);
    let content = pdf_api::pdf_structured_content(handle).expect("bridge content");
    assert_eq!(content.len(), 5);
    pdf_api::set_pdf_layer_visible(handle, layers[0].id, false).expect("bridge toggle");
    let encoded = document_api::encode_document(handle).expect("bridge encode");
    assert!(encoded.bytes.starts_with(&original));
    pdf_api::undo_pdf_structure(handle).expect("bridge undo");
    pdf_api::redo_pdf_structure(handle).expect("bridge redo");
    document_api::close_document(handle).expect("close bridge document");
}
