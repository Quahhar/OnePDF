//! Page labels kept right when pages are deleted, extracted, split off or
//! brought in: each page keeps the label it had (page_labels.rs). Every one
//! of these operations used to refuse a file with labels, which is most books,
//! journals and reports.

use one_pdf::codec::pdf::document::PdfDocument;
use one_pdf::codec::pdf::object::Object;
use one_pdf::codec::pdf::page_ops::duplicate_page;
use one_pdf::codec::FormatId;
use one_pdf::core::convert::{extract_pdf_pages, split_pdf_pages};
use one_pdf::core::document::Document;

/// A PDF of `count` pages, each saying its index, labelled i, ii, then 1, 2, 3…
fn labelled(count: usize) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    let object = |out: &mut Vec<u8>, offsets: &mut Vec<usize>, body: String| {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n{body}\nendobj\n", offsets.len()).into_bytes());
    };
    // 1 catalog, 2 pages, 3 font, then a page and its content per page.
    let kids: Vec<String> = (0..count).map(|i| format!("{} 0 R", 4 + 2 * i)).collect();
    object(&mut out, &mut offsets, "<< /Type /Catalog /Pages 2 0 R /PageLabels << /Nums [0 << /S /r >> 2 << /S /D >>] >> >>".to_string());
    object(&mut out, &mut offsets, format!("<< /Type /Pages /Kids [{}] /Count {count} >>", kids.join(" ")));
    object(&mut out, &mut offsets, "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string());
    for i in 0..count {
        object(
            &mut out,
            &mut offsets,
            format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents {} 0 R >>", 5 + 2 * i),
        );
        let content = format!("BT /F1 24 Tf 72 700 Td (Index {i}) Tj ET");
        object(&mut out, &mut offsets, format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()));
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).into_bytes());
    for offset in &offsets {
        out.extend(format!("{offset:010} 00000 n \n").into_bytes());
    }
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", offsets.len() + 1).into_bytes());
    out
}

/// The `/PageLabels` ranges: (first page index, style, start).
fn ranges(bytes: &[u8]) -> Vec<(i64, Option<String>, i64)> {
    let document = PdfDocument::parse(bytes).expect("reopens");
    let catalog = document.catalog().expect("catalogue").clone();
    let labels = document.resolve(catalog.get("PageLabels").expect("labels kept")).as_dict().expect("a tree").clone();
    let nums = document.resolve(labels.get("Nums").expect("ranges")).as_array().expect("an array").to_vec();
    nums.chunks(2)
        .map(|pair| {
            let range = document.resolve(&pair[1]).as_dict().unwrap().clone();
            (
                pair[0].as_i64().unwrap(),
                range.get("S").and_then(Object::as_name).map(str::to_string),
                range.get("St").and_then(Object::as_i64).unwrap_or(1),
            )
        })
        .collect()
}

fn texts(bytes: &[u8]) -> Vec<String> {
    Document::open(bytes, FormatId::Pdf)
        .unwrap()
        .pdf_canvas_pages()
        .unwrap()
        .iter()
        .map(|page| page.text().trim().to_string())
        .collect()
}

#[test]
fn the_fixture_reads_as_labelled() {
    assert_eq!(ranges(&labelled(5)), vec![(0, Some("r".into()), 1), (2, Some("D".into()), 1)]);
}

#[test]
fn a_deleted_page_takes_only_its_own_label() {
    // i, ii, 1, 2, 3 without "ii": i, 1, 2, 3.
    let mut document = Document::open(&labelled(5), FormatId::Pdf).unwrap();
    document.delete_pdf_canvas_page(1).unwrap();
    let saved = document.encode().unwrap();
    assert_eq!(texts(&saved), vec!["Index 0", "Index 2", "Index 3", "Index 4"]);
    assert_eq!(ranges(&saved), vec![(0, Some("r".into()), 1), (1, Some("D".into()), 1)]);
}

#[test]
fn extracted_pages_keep_their_labels() {
    // Pages i, 1 and 3.
    let extracted = extract_pdf_pages(&labelled(5), &[0, 2, 4]).unwrap();
    assert_eq!(texts(&extracted), vec!["Index 0", "Index 2", "Index 4"]);
    assert_eq!(ranges(&extracted), vec![(0, Some("r".into()), 1), (1, Some("D".into()), 1), (2, Some("D".into()), 3)]);
}

#[test]
fn every_page_splits_off_with_its_label() {
    let parts = split_pdf_pages(&labelled(4)).unwrap();
    assert_eq!(parts.len(), 4);
    assert_eq!(ranges(&parts[1]), vec![(0, Some("r".into()), 2)]);
    assert_eq!(ranges(&parts[3]), vec![(0, Some("D".into()), 2)]);
}

#[test]
fn a_duplicated_page_continues_the_numbering() {
    // A copy of page 1 ("1") inserted after it: i, ii, 1, 2, 2, 3 — the pages
    // after keep their own labels, the copy continues from the page before.
    let duplicated = duplicate_page(&labelled(4), "", 2, 3).unwrap();
    assert_eq!(texts(&duplicated), vec!["Index 0", "Index 1", "Index 2", "Index 2", "Index 3"]);
    assert_eq!(
        ranges(&duplicated),
        vec![(0, Some("r".into()), 1), (2, Some("D".into()), 1), (4, Some("D".into()), 2)]
    );
}
