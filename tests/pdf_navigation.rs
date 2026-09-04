//! P2 navigation: page links, bookmark trees and named destinations.

use one_pdf::codec::pdf::annot::{PdfAnnotationKind, PdfAnnotationStyle};
use one_pdf::codec::pdf::canvas::{
    PdfCanvasBounds, PdfCanvasColor, PdfCanvasLinkTarget, PdfCanvasPage,
};
use one_pdf::codec::pdf::document::PdfDocument;
use one_pdf::codec::pdf::object::{Dictionary, Object};
use one_pdf::codec::pdf::page::pages;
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

fn text(document: &PdfDocument, dict: &Dictionary, key: &str) -> String {
    let value = dict
        .get(key)
        .unwrap_or_else(|| panic!("/{key} is not a string"));
    object_text(document, value)
}

fn object_text(document: &PdfDocument, value: &Object) -> String {
    let bytes = document
        .resolve(value)
        .as_bytes()
        .expect("object is not a string");
    if let [0xfe, 0xff, rest @ ..] = bytes {
        let units: Vec<u16> = rest
            .chunks_exact(2)
            .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
            .collect();
        String::from_utf16(&units).expect("UTF-16 text string")
    } else {
        String::from_utf8(bytes.to_vec()).expect("ASCII text string")
    }
}

fn page_ids(pages: &[PdfCanvasPage]) -> Vec<u32> {
    pages.iter().map(|page| page.index).collect()
}

fn highlight_style() -> PdfAnnotationStyle {
    PdfAnnotationStyle {
        color: PdfCanvasColor {
            red: 1.0,
            green: 1.0,
            blue: 0.0,
        },
        fill: None,
        opacity: 1.0,
        border_width: 1.0,
        font_size: 12.0,
    }
}

#[test]
fn a_foreign_bookmark_tree_and_named_destination_are_exposed() {
    let document = Document::open(&fixture("titan-navigation.pdf"), FormatId::Pdf).expect("open");
    let bookmarks = document.pdf_bookmarks().expect("bookmarks");
    assert_eq!(bookmarks.len(), 3);
    assert_eq!(bookmarks[0].title, "Chapter one");
    assert_eq!(bookmarks[0].parent_id, None);
    assert_eq!(bookmarks[0].sibling_index, 0);
    assert_eq!(
        bookmarks[0].target,
        Some(PdfCanvasLinkTarget::Page { page_index: 0 })
    );
    assert_eq!(bookmarks[1].title, "Details");
    assert_eq!(bookmarks[1].parent_id, Some(bookmarks[0].id));
    assert_eq!(bookmarks[2].title, "Appendix");
    assert_eq!(bookmarks[2].sibling_index, 1);
    assert_eq!(
        bookmarks[2].target,
        Some(PdfCanvasLinkTarget::Named("appendix".to_string()))
    );

    let destinations = document
        .pdf_named_destinations()
        .expect("named destinations");
    assert_eq!(destinations.len(), 1);
    assert_eq!(destinations[0].name, "appendix");
    assert_eq!(destinations[0].page_index, Some(1));
}

#[test]
fn a_foreign_bookmark_can_be_renamed_reordered_and_saved_without_losing_its_keys() {
    let source = fixture("titan-navigation.pdf");
    let mut document = Document::open(&source, FormatId::Pdf).expect("open");
    let bookmarks = document.pdf_bookmarks().expect("bookmarks").to_vec();
    let chapter = bookmarks[0].id;
    let details = bookmarks[1].id;

    document
        .rename_pdf_bookmark(chapter, "Chapter Ⅰ É".to_string())
        .expect("rename");
    document
        .reorder_pdf_bookmark(details, None, 1)
        .expect("promote child between roots");
    document.undo_pdf_canvas().expect("undo reorder");
    document.redo_pdf_canvas().expect("redo reorder");

    let saved = document.encode().expect("save");
    assert!(
        saved.starts_with(&source),
        "the original revision was rewritten"
    );
    let parsed = PdfDocument::parse(&saved).expect("parse");
    let chapter_dict = object_dict(&parsed, 10);
    assert_eq!(text(&parsed, &chapter_dict, "Title"), "Chapter Ⅰ É");
    assert_eq!(chapter_dict.get("F").and_then(Object::as_i64), Some(2));
    assert!(chapter_dict.contains("C"));
    assert_eq!(
        text(&parsed, &chapter_dict, "TitanKeep"),
        "outline metadata"
    );
    let destination = chapter_dict
        .get("Dest")
        .and_then(Object::as_array)
        .expect("original destination array");
    assert_eq!(destination.get(1).and_then(Object::as_name), Some("XYZ"));
    assert_eq!(destination.get(2).and_then(Object::as_f64), Some(72.0));
    assert_eq!(destination.get(3).and_then(Object::as_f64), Some(700.0));
    assert_eq!(destination.get(4).and_then(Object::as_f64), Some(1.25));
    assert!(
        !chapter_dict.contains("First"),
        "the promoted child stayed nested"
    );

    let root = object_dict(&parsed, 9);
    assert_eq!(
        root.get("First").and_then(Object::as_reference),
        Some((10, 0))
    );
    assert_eq!(
        root.get("Last").and_then(Object::as_reference),
        Some((11, 0))
    );
    let promoted = object_dict(&parsed, 12);
    assert_eq!(
        promoted.get("Prev").and_then(Object::as_reference),
        Some((10, 0))
    );
    assert_eq!(
        promoted.get("Next").and_then(Object::as_reference),
        Some((11, 0))
    );

    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    let titles: Vec<&str> = reopened
        .pdf_bookmarks()
        .expect("bookmarks")
        .iter()
        .filter(|bookmark| bookmark.parent_id.is_none())
        .map(|bookmark| bookmark.title.as_str())
        .collect();
    assert_eq!(titles, ["Chapter Ⅰ É", "Details", "Appendix"]);
}

#[test]
fn bookmarks_can_be_created_deleted_as_a_subtree_and_restored_in_one_undo() {
    let source = fixture("titan-sample.pdf");
    let mut document = Document::open(&source, FormatId::Pdf).expect("open");
    let root = document
        .add_pdf_bookmark(
            None,
            0,
            "Start".to_string(),
            PdfCanvasLinkTarget::Page { page_index: 0 },
            true,
        )
        .expect("add root");
    document
        .add_pdf_bookmark(
            Some(root.id),
            0,
            "Website".to_string(),
            PdfCanvasLinkTarget::Url("https://tensoractivity.com".to_string()),
            false,
        )
        .expect("add child");
    assert_eq!(document.pdf_bookmarks().expect("bookmarks").len(), 2);
    document
        .delete_pdf_bookmark(root.id)
        .expect("delete subtree");
    assert!(document.pdf_bookmarks().expect("bookmarks").is_empty());
    document
        .undo_pdf_canvas()
        .expect("one undo restores subtree");
    assert_eq!(document.pdf_bookmarks().expect("bookmarks").len(), 2);

    let saved = document.encode().expect("save");
    assert!(saved.starts_with(&source));
    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    assert_eq!(reopened.pdf_bookmarks().expect("bookmarks").len(), 2);
}

#[test]
fn a_named_destination_can_be_renamed_retargeted_and_keeps_name_tree_metadata() {
    let source = fixture("titan-navigation.pdf");
    let mut document = Document::open(&source, FormatId::Pdf).expect("open");
    document
        .rename_pdf_named_destination("appendix", "annex é".to_string())
        .expect("rename destination and modeled references");
    document
        .set_pdf_named_destination_page("annex é", 0)
        .expect("retarget");

    let appendix = document
        .pdf_bookmarks()
        .expect("bookmarks")
        .iter()
        .find(|bookmark| bookmark.title == "Appendix")
        .expect("appendix bookmark");
    assert_eq!(
        appendix.target,
        Some(PdfCanvasLinkTarget::Named("annex é".to_string()))
    );

    let saved = document.encode().expect("save");
    assert!(saved.starts_with(&source));
    let parsed = PdfDocument::parse(&saved).expect("parse");
    let name_root = object_dict(&parsed, 13);
    assert_eq!(text(&parsed, &name_root, "TitanKeep"), "name tree metadata");
    let pairs = name_root
        .get("Names")
        .and_then(Object::as_array)
        .expect("name pairs");
    assert_eq!(pairs.len(), 2);
    let name = pairs[0]
        .as_bytes()
        .and_then(|bytes| {
            if let [0xfe, 0xff, rest @ ..] = bytes {
                Some(
                    String::from_utf16(
                        &rest
                            .chunks_exact(2)
                            .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
                            .collect::<Vec<_>>(),
                    )
                    .expect("destination name"),
                )
            } else {
                String::from_utf8(bytes.to_vec()).ok()
            }
        })
        .expect("name string");
    assert_eq!(name, "annex é");
    let target = pairs[1].as_array().expect("retargeted destination");
    assert_eq!(target.get(1).and_then(Object::as_name), Some("Fit"));
    assert_eq!(target.first().and_then(Object::as_reference), Some((3, 0)));

    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    assert_eq!(
        reopened.pdf_named_destinations().expect("destinations")[0].page_index,
        Some(0)
    );
}

#[test]
fn renaming_a_legacy_destination_keeps_both_resolution_tables() {
    let source = fixture("titan-dests.pdf");
    let mut document = Document::open(&source, FormatId::Pdf).expect("open");
    document
        .rename_pdf_named_destination("Chapter2", "SecondChapter".to_string())
        .expect("rename");

    let saved = document.encode().expect("save");
    assert!(saved.starts_with(&source));
    let parsed = PdfDocument::parse(&saved).expect("parse");
    let catalog = parsed.catalog().expect("catalog");
    let legacy = catalog
        .get("Dests")
        .map(|value| parsed.resolve(value))
        .and_then(Object::as_dict)
        .expect("legacy destination table");
    assert!(!legacy.contains("Chapter2"));
    let target = legacy
        .get("SecondChapter")
        .and_then(Object::as_array)
        .expect("renamed legacy destination");
    assert_eq!(target.get(1).and_then(Object::as_name), Some("XYZ"));
    assert_eq!(target.get(2).and_then(Object::as_f64), Some(72.0));
    assert_eq!(target.get(3).and_then(Object::as_f64), Some(700.0));

    let modern = catalog
        .get("Names")
        .map(|value| parsed.resolve(value))
        .and_then(Object::as_dict)
        .and_then(|names| names.get("Dests"))
        .map(|value| parsed.resolve(value))
        .and_then(Object::as_dict)
        .expect("modern destination table");
    let pairs = modern
        .get("Names")
        .and_then(Object::as_array)
        .expect("modern destination pairs");
    let limits = modern
        .get("Limits")
        .and_then(Object::as_array)
        .expect("modern destination limits");
    assert_eq!(object_text(&parsed, &limits[0]), "SecondChapter");
    assert_eq!(object_text(&parsed, &limits[1]), "SecondChapter");
    assert_eq!(object_text(&parsed, &pairs[0]), "SecondChapter");
    assert_eq!(pairs.len(), 2);

    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen both tables");
    let destinations = reopened
        .pdf_named_destinations()
        .expect("merged destinations");
    assert_eq!(destinations.len(), 1);
    assert_eq!(destinations[0].name, "SecondChapter");
}

#[test]
fn a_named_target_uses_a_pdf_name_for_a_legacy_only_destination() {
    let source = fixture("titan-dests.pdf");
    let mut document = Document::open(&source, FormatId::Pdf).expect("open");
    document
        .add_pdf_bookmark(
            None,
            0,
            "Legacy target".to_string(),
            PdfCanvasLinkTarget::Named("Chapter2".to_string()),
            true,
        )
        .expect("bookmark");
    let link = document
        .add_pdf_canvas_url_link(
            0,
            PdfCanvasBounds {
                left: 20.0,
                top: 20.0,
                width: 100.0,
                height: 20.0,
            },
            "https://tensoractivity.com".to_string(),
        )
        .expect("link")
        .element
        .expect("created link");
    document
        .set_pdf_canvas_link_named_destination(link.id, "Chapter2".to_string())
        .expect("retarget link");

    let saved = document.encode().expect("save");
    let parsed = PdfDocument::parse(&saved).expect("parse");
    let catalog = parsed.catalog().expect("catalog");
    assert!(catalog.contains("Dests"));
    assert!(!catalog.contains("Names"));
    let outline_root = catalog
        .get("Outlines")
        .map(|value| parsed.resolve(value))
        .and_then(Object::as_dict)
        .expect("outline root");
    let bookmark = outline_root
        .get("First")
        .map(|value| parsed.resolve(value))
        .and_then(Object::as_dict)
        .expect("bookmark");
    assert_eq!(
        bookmark.get("Dest").and_then(Object::as_name),
        Some("Chapter2")
    );
    let page = &pages(&parsed)[0];
    let link = parsed
        .resolve_in(&page.dict, "Annots")
        .and_then(Object::as_array)
        .and_then(|entries| entries.last())
        .map(|entry| parsed.resolve(entry))
        .and_then(Object::as_dict)
        .expect("saved link");
    assert_eq!(link.get("Dest").and_then(Object::as_name), Some("Chapter2"));

    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    assert_eq!(
        reopened
            .pdf_named_destinations()
            .expect("destinations")
            .len(),
        1
    );
    assert_eq!(
        reopened.pdf_bookmarks().expect("bookmarks")[0].target,
        Some(PdfCanvasLinkTarget::Named("Chapter2".to_string()))
    );
}

#[test]
fn an_opaque_named_destination_reference_blocks_rename_and_delete() {
    let source = fixture("titan-dests-open-action.pdf");
    let mut document = Document::open(&source, FormatId::Pdf).expect("open");
    let rename = document
        .rename_pdf_named_destination("Start", "Elsewhere".to_string())
        .expect_err("the catalogue launch action is not modeled");
    assert!(rename.to_string().contains("another PDF action"));
    let delete = document
        .delete_pdf_named_destination("Start")
        .expect_err("the catalogue launch action is not modeled");
    assert!(delete.to_string().contains("another PDF action"));
    assert_eq!(document.encode().expect("unchanged save"), source);
}

#[test]
fn a_page_without_an_object_refuses_navigation_targets_before_mutation() {
    let source = fixture("titan-pagetree.pdf");
    let mut document = Document::open(&source, FormatId::Pdf).expect("open");
    let bookmark = document
        .add_pdf_bookmark(
            None,
            0,
            "Direct page".to_string(),
            PdfCanvasLinkTarget::Page { page_index: 0 },
            true,
        )
        .expect_err("a direct page cannot be written into a destination array");
    assert!(bookmark.to_string().contains("no PDF object"));
    let destination = document
        .add_pdf_named_destination("DirectPage".to_string(), 0)
        .expect_err("a direct page cannot be written into a destination array");
    assert!(destination.to_string().contains("no PDF object"));
    let link = document
        .add_pdf_canvas_page_link(
            1,
            PdfCanvasBounds {
                left: 20.0,
                top: 20.0,
                width: 100.0,
                height: 20.0,
            },
            0,
        )
        .expect_err("a direct page cannot be written into a destination array");
    assert!(link.to_string().contains("no PDF object"));
    assert!(document.pdf_bookmarks().expect("bookmarks").is_empty());
    assert!(document
        .pdf_named_destinations()
        .expect("destinations")
        .is_empty());
    assert_eq!(document.encode().expect("unchanged save"), source);
}

#[test]
fn selecting_the_existing_navigation_targets_does_not_normalize_their_views() {
    let source = fixture("titan-navigation.pdf");
    let mut document = Document::open(&source, FormatId::Pdf).expect("open");
    let chapter = document.pdf_bookmarks().expect("bookmarks")[0].id;
    document
        .set_pdf_bookmark_target(chapter, PdfCanvasLinkTarget::Page { page_index: 0 })
        .expect("same bookmark target");
    document
        .set_pdf_named_destination_page("appendix", 1)
        .expect("same named target");
    let link = document
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .find(|element| element.annotation_kind.as_deref() == Some("Link"))
        .expect("link")
        .id;
    document
        .set_pdf_canvas_link_page(link, 1)
        .expect("same link target");
    assert_eq!(document.encode().expect("save"), source);
}

#[test]
fn a_navigation_edit_and_transparent_mark_share_one_catalog_update() {
    let source = fixture("titan-legacy13.pdf");
    let mut document = Document::open(&source, FormatId::Pdf).expect("open");
    document
        .add_pdf_bookmark(
            None,
            0,
            "Start".to_string(),
            PdfCanvasLinkTarget::Page { page_index: 0 },
            true,
        )
        .expect("bookmark");
    document
        .add_pdf_canvas_markup(
            0,
            PdfAnnotationKind::Highlight,
            vec![PdfCanvasBounds {
                left: 70.0,
                top: 80.0,
                width: 120.0,
                height: 20.0,
            }],
            highlight_style(),
            String::new(),
            String::new(),
        )
        .expect("highlight");

    let saved = document.encode().expect("save");
    let parsed = PdfDocument::parse(&saved).expect("parse");
    let catalog = parsed.catalog().expect("catalog");
    assert_eq!(
        catalog.get("Version").and_then(Object::as_name),
        Some("1.4")
    );
    assert!(catalog.contains("Outlines"));
    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    assert_eq!(reopened.pdf_bookmarks().expect("bookmarks").len(), 1);
}

#[test]
fn removing_a_named_destination_unblocks_deleting_its_page() {
    let source = fixture("titan-dests.pdf");
    let mut document = Document::open(&source, FormatId::Pdf).expect("open");
    let error = document
        .delete_pdf_canvas_page(1)
        .expect_err("the live destination must block page deletion");
    assert!(
        error.to_string().contains("destination"),
        "unexpected: {error}"
    );
    document
        .delete_pdf_named_destination("Chapter2")
        .expect("remove destination");
    document
        .delete_pdf_canvas_page(1)
        .expect("delete the now-unreferenced page");
    assert_eq!(page_ids(document.pdf_canvas_pages().expect("pages")), [0]);

    let saved = document.encode().expect("save");
    assert!(saved.starts_with(&source));
    let parsed = PdfDocument::parse(&saved).expect("parse");
    assert!(!parsed.catalog().expect("catalog").contains("Dests"));
    assert_eq!(pages(&parsed).len(), 1);
}

#[test]
fn reordering_pages_preserves_a_foreign_link_view_instead_of_normalizing_it() {
    let source = fixture("titan-navigation.pdf");
    let mut document = Document::open(&source, FormatId::Pdf).expect("open");
    document
        .reorder_pdf_canvas_page(1, 0)
        .expect("reorder pages");
    let link = document
        .pdf_canvas_page(1)
        .expect("link page moved to index 1")
        .elements
        .iter()
        .find(|element| element.annotation_kind.as_deref() == Some("Link"))
        .expect("foreign link");
    assert_eq!(
        link.link_target,
        Some(PdfCanvasLinkTarget::Page { page_index: 0 })
    );

    let saved = document.encode().expect("save");
    let parsed = PdfDocument::parse(&saved).expect("parse");
    let link = object_dict(&parsed, 14);
    let destination = link
        .get("Dest")
        .and_then(Object::as_array)
        .expect("link destination");
    assert_eq!(destination.get(1).and_then(Object::as_name), Some("XYZ"));
    assert_eq!(destination.get(2).and_then(Object::as_f64), Some(33.0));
    assert_eq!(destination.get(3).and_then(Object::as_f64), Some(44.0));
    assert_eq!(destination.get(4).and_then(Object::as_f64), Some(2.0));
    assert_eq!(text(&parsed, &link, "TitanKeep"), "link metadata");
    assert_eq!(
        destination.first().and_then(Object::as_reference),
        pages(&parsed)[0].id
    );
}
