//! Deleting, extracting, splitting and merging the pages of tagged PDFs.
//!
//! Every word processor tags what it exports, and these used to refuse any
//! tagged file. Now the structure tree follows the pages: what was on a
//! removed page leaves the tree, and merged pages bring their tags with them
//! under keys that cannot collide.

use std::collections::BTreeSet;

use one_pdf::codec::pdf::object::{Dictionary, Object, ObjectId};
use one_pdf::codec::pdf::page_ops::merge_documents;
use one_pdf::codec::pdf::writer::write_text_pdf;
use one_pdf::codec::pdf::{pages, PdfDocument};
use one_pdf::codec::FormatId;
use one_pdf::core::convert::{extract_pdf_pages, split_pdf_pages};
use one_pdf::core::document::Document;

/// A tagged PDF with one paragraph per page, each tagged as a `/P` inside one
/// `/Document`, and the file set to open on its last page.
fn tagged_pdf(words: &[&str]) -> Vec<u8> {
    let count = words.len();
    let page = |index: usize| 7 + 3 * index;
    let mut objects: Vec<String> = Vec::new();
    let kids: Vec<String> = (0..count).map(|index| format!("{} 0 R", page(index))).collect();
    let paragraphs: Vec<String> = (0..count).map(|index| format!("{} 0 R", page(index) + 2)).collect();
    let nums: Vec<String> = (0..count)
        .map(|index| format!("{index} [{} 0 R]", page(index) + 2))
        .collect();
    objects.push(format!(
        "<< /Type /Catalog /Pages 2 0 R /StructTreeRoot 3 0 R /MarkInfo << /Marked true >> /OpenAction [{} 0 R /Fit] >>",
        page(count - 1)
    ));
    objects.push(format!("<< /Type /Pages /Kids [{}] /Count {count} >>", kids.join(" ")));
    objects.push(format!(
        "<< /Type /StructTreeRoot /K 4 0 R /ParentTree 5 0 R /ParentTreeNextKey {count} >>"
    ));
    objects.push(format!("<< /Type /StructElem /S /Document /P 3 0 R /K [{}] >>", paragraphs.join(" ")));
    objects.push(format!("<< /Nums [{}] >>", nums.join(" ")));
    objects.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string());
    for (index, word) in words.iter().enumerate() {
        let content = format!("/P << /MCID 0 >> BDC BT /F1 18 Tf 20 100 Td ({word}) Tj ET EMC");
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 200] /Resources << /Font << /F1 6 0 R >> >> /Contents {} 0 R /StructParents {index} >>",
            page(index) + 1
        ));
        objects.push(format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()));
        objects.push(format!(
            "<< /Type /StructElem /S /P /P 4 0 R /Pg {} 0 R /K 0 >>",
            page(index)
        ));
    }
    assemble(&objects)
}

/// A classic cross-reference table over objects numbered from 1.
fn assemble(objects: &[String]) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::with_capacity(objects.len());
    for (index, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", index + 1).as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for offset in offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1).as_bytes(),
    );
    out
}

/// What a file's structure tree says, read back from the file.
struct Tags {
    /// Each `/P` element's page, as a page number from 0, in reading order.
    paragraphs: Vec<Option<usize>>,
    /// Every key in the parent tree.
    keys: BTreeSet<i64>,
    /// Each page's `/StructParents`.
    page_keys: Vec<Option<i64>>,
    /// For each page's key, the page the parent tree's element names.
    entry_pages: Vec<Option<usize>>,
    next_key: Option<i64>,
}

fn tags(bytes: &[u8]) -> Option<Tags> {
    let document = PdfDocument::parse(bytes).expect("reopen");
    let page_ids: Vec<ObjectId> = pages(&document).iter().map(|page| page.id.expect("page id")).collect();
    let index_of = |id: Option<ObjectId>| id.and_then(|id| page_ids.iter().position(|page| *page == id));
    let catalog = document.catalog().expect("catalogue");
    let root = document.resolve(catalog.get("StructTreeRoot")?).as_dict()?.clone();

    let mut paragraphs = Vec::new();
    let mut stack: Vec<Object> = vec![root.get("K").cloned().unwrap_or(Object::Null)];
    while let Some(next) = stack.pop() {
        match document.resolve(&next) {
            Object::Array(items) => stack.extend(items.iter().rev().cloned()),
            Object::Dictionary(dict) if dict.get("S").and_then(Object::as_name) == Some("P") => {
                paragraphs.push(index_of(dict.get("Pg").and_then(Object::as_reference)));
            }
            Object::Dictionary(dict) => {
                if let Some(kids) = dict.get("K") {
                    stack.push(kids.clone());
                }
            }
            _ => {}
        }
    }

    let mut entries: Vec<(i64, Object)> = Vec::new();
    let tree = document.resolve(root.get("ParentTree").expect("parent tree")).as_dict().expect("tree");
    let nums = document.resolve(tree.get("Nums").expect("flat tree")).as_array().expect("nums");
    for pair in nums.chunks_exact(2) {
        entries.push((pair[0].as_i64().expect("key"), pair[1].clone()));
    }
    let page_keys: Vec<Option<i64>> = pages(&document)
        .iter()
        .map(|page| page.dict.get("StructParents").and_then(Object::as_i64))
        .collect();
    let entry_pages = page_keys
        .iter()
        .map(|key| {
            let (_, value) = entries.iter().find(|(entry, _)| Some(*entry) == *key)?;
            let first = document.resolve(value).as_array()?.first()?.clone();
            let element: &Dictionary = document.resolve(&first).as_dict()?;
            index_of(element.get("Pg").and_then(Object::as_reference))
        })
        .collect();
    Some(Tags {
        paragraphs,
        keys: entries.iter().map(|(key, _)| *key).collect(),
        page_keys,
        entry_pages,
        next_key: root.get("ParentTreeNextKey").and_then(Object::as_i64),
    })
}

fn texts(bytes: &[u8]) -> Vec<String> {
    let document = Document::open(bytes, FormatId::Pdf).expect("open");
    document
        .pdf_canvas_pages()
        .expect("pages")
        .iter()
        .map(|page| page.text().trim().to_string())
        .collect()
}

fn opens_on(bytes: &[u8]) -> Option<usize> {
    let document = PdfDocument::parse(bytes).expect("reopen");
    let page_ids: Vec<ObjectId> = pages(&document).iter().map(|page| page.id.expect("id")).collect();
    let action = document.catalog()?.get("OpenAction")?;
    let first = document.resolve(action).as_array()?.first()?.as_reference()?;
    page_ids.iter().position(|page| *page == first)
}

#[test]
fn the_fixture_is_what_it_says() {
    let original = tagged_pdf(&["one", "two", "three"]);
    let tags = tags(&original).expect("tagged");
    assert_eq!(tags.paragraphs, [Some(0), Some(1), Some(2)]);
    assert_eq!(tags.entry_pages, [Some(0), Some(1), Some(2)]);
    assert_eq!(texts(&original), ["one", "two", "three"]);
    assert_eq!(opens_on(&original), Some(2));
}

#[test]
fn deleting_a_page_of_a_tagged_pdf_takes_its_tags_with_it() {
    let mut document = Document::open(&tagged_pdf(&["one", "two", "three"]), FormatId::Pdf).expect("open");
    document.delete_pdf_canvas_page(1).expect("a tagged page can be deleted");
    let saved = document.encode().expect("save");
    assert_eq!(texts(&saved), ["one", "three"]);
    let tags = tags(&saved).expect("still tagged");
    assert_eq!(tags.paragraphs, [Some(0), Some(1)], "the removed page's paragraph left the tree");
    assert_eq!(tags.keys, BTreeSet::from([0, 2]), "and its parent-tree entry went");
    assert_eq!(tags.entry_pages, [Some(0), Some(1)], "each page still finds its own tags");
    assert_eq!(opens_on(&saved), Some(1), "an open action onto a page that stays is kept");
}

#[test]
fn an_open_action_onto_a_removed_page_goes_with_it() {
    let mut document = Document::open(&tagged_pdf(&["one", "two", "three"]), FormatId::Pdf).expect("open");
    document.delete_pdf_canvas_page(2).expect("delete the page it opens on");
    let saved = document.encode().expect("save");
    assert_eq!(opens_on(&saved), None, "it opens at the start instead of on a page that is gone");
    assert_eq!(tags(&saved).expect("tagged").paragraphs, [Some(0), Some(1)]);
}

#[test]
fn extracting_and_splitting_a_tagged_pdf_keep_each_pages_tags() {
    let original = tagged_pdf(&["one", "two", "three"]);
    let extracted = extract_pdf_pages(&original, &[0, 2]).expect("extract from a tagged file");
    assert_eq!(texts(&extracted), ["one", "three"]);
    let tags_kept = tags(&extracted).expect("tagged");
    assert_eq!(tags_kept.paragraphs, [Some(0), Some(1)]);
    assert_eq!(tags_kept.entry_pages, [Some(0), Some(1)]);

    let parts = split_pdf_pages(&original).expect("split a tagged file");
    assert_eq!(parts.len(), 3);
    for (index, part) in parts.iter().enumerate() {
        assert_eq!(texts(part), [["one", "two", "three"][index]]);
        let tags = tags(part).expect("each part tagged");
        assert_eq!(tags.paragraphs, [Some(0)], "part {index} holds only its own paragraph");
        assert_eq!(tags.keys, BTreeSet::from([index as i64]), "and only its own entry");
    }
}

#[test]
fn merging_tagged_pdfs_carries_every_tree_under_keys_that_do_not_collide() {
    let merged = merge_documents(&[tagged_pdf(&["one", "two"]), tagged_pdf(&["three"]), tagged_pdf(&["four", "five"])])
        .expect("merge tagged files");
    assert_eq!(texts(&merged), ["one", "two", "three", "four", "five"]);
    let tags = tags(&merged).expect("the merged file is tagged");
    assert_eq!(
        tags.paragraphs,
        [Some(0), Some(1), Some(2), Some(3), Some(4)],
        "every page's paragraph, in reading order"
    );
    let keys: BTreeSet<i64> = tags.page_keys.iter().map(|key| key.expect("every page keyed")).collect();
    assert_eq!(keys.len(), 5, "no two pages share a parent-tree key: {:?}", tags.page_keys);
    assert_eq!(tags.keys, keys);
    assert_eq!(tags.entry_pages, [Some(0), Some(1), Some(2), Some(3), Some(4)], "each key leads to its own page's tags");
    assert!(tags.next_key.is_some_and(|next| next > *keys.iter().max().expect("keys")));
}

#[test]
fn merging_into_an_untagged_pdf_brings_the_pages_untagged() {
    let merged = merge_documents(&[write_text_pdf("Plain").expect("plain"), tagged_pdf(&["tagged"])]).expect("merge");
    assert_eq!(texts(&merged), ["Plain", "tagged"]);
    assert!(tags(&merged).is_none(), "the target stays untagged");
    let document = PdfDocument::parse(&merged).expect("reopen");
    assert!(
        pages(&document).iter().all(|page| !page.dict.contains("StructParents")),
        "a copied page does not point into a tree the file does not have"
    );
}
