//! Cross-reference precedence and damaged-file recovery regressions.

use one_pdf::codec::pdf::document::PdfDocument;
use one_pdf::codec::pdf::object::Object;
use one_pdf::codec::pdf::page::pages;
use one_pdf::codec::pdf::read_pdf;
use one_pdf::codec::FormatId;
use one_pdf::core::document::Document;

fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|e| panic!("missing fixture {path}: {e}"))
}

fn utf16_index_of(text: &str, needle: &str) -> usize {
    let byte = text
        .find(needle)
        .unwrap_or_else(|| panic!("no {needle:?} in the document"));
    text[..byte].encode_utf16().count()
}

fn push_object(bytes: &mut Vec<u8>, number: u32, generation: u16, body: &[u8]) -> usize {
    let offset = bytes.len();
    bytes.extend_from_slice(format!("{number} {generation} obj\n").as_bytes());
    bytes.extend_from_slice(body);
    bytes.extend_from_slice(b"\nendobj\n");
    offset
}

fn push_xref(bytes: &mut Vec<u8>, entries: &[(u32, u16, usize, bool)], trailer: &str) -> usize {
    let offset = bytes.len();
    bytes.extend_from_slice(b"xref\n");
    for (number, generation, object_offset, live) in entries {
        bytes.extend_from_slice(format!("{number} 1\n").as_bytes());
        let kind = if *live { 'n' } else { 'f' };
        bytes
            .extend_from_slice(format!("{object_offset:010} {generation:05} {kind} \n").as_bytes());
    }
    bytes.extend_from_slice(b"trailer\n");
    bytes.extend_from_slice(trailer.as_bytes());
    bytes.push(b'\n');
    offset
}

fn finish_revision(bytes: &mut Vec<u8>, xref_offset: usize) {
    bytes.extend_from_slice(format!("startxref\n{xref_offset}\n%%EOF\n").as_bytes());
}

fn base_pdf(extra: &[(u32, u16, &[u8])]) -> (Vec<u8>, usize) {
    let mut bytes = b"%PDF-1.7\n%\x80\x81\x82\x83\n".to_vec();
    let mut entries = vec![
        (
            1,
            0,
            push_object(&mut bytes, 1, 0, b"<< /Type /Catalog /Pages 2 0 R >>"),
            true,
        ),
        (
            2,
            0,
            push_object(
                &mut bytes,
                2,
                0,
                b"<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
            ),
            true,
        ),
        (
            3,
            0,
            push_object(
                &mut bytes,
                3,
                0,
                b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Revision /Old >>",
            ),
            true,
        ),
    ];
    for (number, generation, body) in extra {
        let offset = push_object(&mut bytes, *number, *generation, body);
        entries.push((*number, *generation, offset, true));
    }
    let size = entries
        .iter()
        .map(|(number, ..)| *number)
        .max()
        .unwrap_or(0)
        + 1;
    let xref = push_xref(
        &mut bytes,
        &entries,
        &format!("<< /Size {size} /Root 1 0 R >>"),
    );
    finish_revision(&mut bytes, xref);
    (bytes, xref)
}

fn in_file_xref_stream_row(offset: usize) -> [u8; 7] {
    let offset = u32::try_from(offset).expect("test PDF offset fits in four bytes");
    xref_stream_row(1, offset, 0)
}

fn xref_stream_row(kind: u8, first: u32, second: u16) -> [u8; 7] {
    let [a, b, c, d] = first.to_be_bytes();
    let [e, f] = second.to_be_bytes();
    [kind, a, b, c, d, e, f]
}

fn compress(data: &[u8]) -> Vec<u8> {
    use std::io::Write;

    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(data).expect("compress xref rows");
    encoder.finish().expect("finish compressed rows")
}

fn last_startxref(bytes: &[u8]) -> usize {
    let marker = b"startxref";
    let hit = bytes
        .windows(marker.len())
        .rposition(|window| window == marker)
        .expect("startxref");
    let mut start = hit + marker.len();
    while bytes.get(start).is_some_and(u8::is_ascii_whitespace) {
        start += 1;
    }
    let mut end = start;
    while bytes.get(end).is_some_and(u8::is_ascii_digit) {
        end += 1;
    }
    std::str::from_utf8(&bytes[start..end])
        .expect("ASCII startxref")
        .parse()
        .expect("numeric startxref")
}

fn replace_last_startxref(bytes: &mut Vec<u8>, replacement: usize) {
    let marker = b"startxref";
    let hit = bytes
        .windows(marker.len())
        .rposition(|window| window == marker)
        .expect("startxref");
    let mut start = hit + marker.len();
    while bytes.get(start).is_some_and(u8::is_ascii_whitespace) {
        start += 1;
    }
    let mut end = start;
    while bytes.get(end).is_some_and(u8::is_ascii_digit) {
        end += 1;
    }
    bytes.splice(start..end, replacement.to_string().bytes());
}

#[test]
fn hybrid_xref_stream_entry_beats_the_older_prev_revision() {
    let (mut bytes, previous_xref) = base_pdf(&[]);

    let current_page = push_object(
        &mut bytes,
        3,
        0,
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Revision /New >>",
    );
    let row = in_file_xref_stream_row(current_page);
    let stream_offset = bytes.len();
    let stream_dict = format!(
        "<< /Type /XRef /Size 6 /W [1 4 2] /Index [3 1] /Length {} >>\nstream\n",
        row.len()
    );
    let mut stream_body = stream_dict.into_bytes();
    stream_body.extend_from_slice(&row);
    stream_body.extend_from_slice(b"\nendstream");
    push_object(&mut bytes, 5, 0, &stream_body);

    let current_xref = push_xref(
        &mut bytes,
        &[(5, 0, stream_offset, true)],
        &format!("<< /Size 6 /Root 1 0 R /Prev {previous_xref} /XRefStm {stream_offset} >>"),
    );
    finish_revision(&mut bytes, current_xref);

    let document = PdfDocument::parse(&bytes).expect("hybrid PDF");
    assert!(!document.recovered, "healthy hybrid file needed recovery");
    let page = document
        .get((3, 0))
        .and_then(Object::as_dict)
        .expect("current page object");
    assert_eq!(page.get("Revision").and_then(Object::as_name), Some("New"));
    assert_eq!(pages(&document)[0].media_box.width(), 200.0);
}

#[test]
fn a_free_entry_stops_an_older_live_generation_from_returning() {
    let (mut bytes, previous_xref) = base_pdf(&[(4, 0, b"(obsolete)")]);
    let current_xref = push_xref(
        &mut bytes,
        &[(4, 1, 0, false), (4_000, 1, 0, false)],
        &format!("<< /Size 5 /Root 1 0 R /Prev {previous_xref} >>"),
    );
    finish_revision(&mut bytes, current_xref);

    let document = PdfDocument::parse(&bytes).expect("incremental PDF");
    assert!(!document.recovered);
    assert!(document.get((4, 0)).is_none(), "obsolete object came back");
    assert!(
        document.get((4, 1)).is_none(),
        "a free entry became an object"
    );
    assert_eq!(
        document.max_object_number(),
        4_000,
        "a malformed /Size must not hide a high free object number"
    );
}

#[test]
fn an_indirect_reference_requires_the_exact_generation() {
    let mut exact = b"%PDF-1.7\n".to_vec();
    let catalog = push_object(
        &mut exact,
        1,
        0,
        b"<< /Type /Catalog /Pages 2 0 R /Probe 4 1 R >>",
    );
    let tree = push_object(
        &mut exact,
        2,
        0,
        b"<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
    );
    let page = push_object(
        &mut exact,
        3,
        0,
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] >>",
    );
    let target = push_object(&mut exact, 4, 0, b"42");
    let xref = push_xref(
        &mut exact,
        &[
            (1, 0, catalog, true),
            (2, 0, tree, true),
            (3, 0, page, true),
            (4, 0, target, true),
        ],
        "<< /Size 5 /Root 1 0 R >>",
    );
    finish_revision(&mut exact, xref);

    let document = PdfDocument::parse(&exact).expect("PDF with dangling reference");
    assert_eq!(document.get((4, 0)).and_then(Object::as_i64), Some(42));
    assert!(document.get((4, 1)).is_none());
    let probe = document.catalog().unwrap().get("Probe").unwrap();
    assert!(document.resolve(probe).is_null());
}

#[test]
fn a_dangling_page_generation_is_recovered_for_viewing_and_repaired_for_editing() {
    let mut bytes = b"%PDF-1.7\n".to_vec();
    let catalog = push_object(&mut bytes, 1, 0, b"<< /Type /Catalog /Pages 2 0 R >>");
    let tree = push_object(
        &mut bytes,
        2,
        0,
        b"<< /Type /Pages /Count 1 /Kids [3 1 R] >>",
    );
    let page = push_object(
        &mut bytes,
        3,
        0,
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] >>",
    );
    let xref = push_xref(
        &mut bytes,
        &[
            (1, 0, catalog, true),
            (2, 0, tree, true),
            (3, 0, page, true),
        ],
        "<< /Size 4 /Root 1 0 R >>",
    );
    finish_revision(&mut bytes, xref);

    let document = PdfDocument::parse(&bytes).expect("recover dangling page");
    assert!(document.recovered);
    let kid = document
        .get((2, 0))
        .and_then(Object::as_dict)
        .and_then(|tree| tree.get("Kids"))
        .and_then(Object::as_array)
        .and_then(|kids| kids.first())
        .expect("page-tree kid");
    assert!(document.resolve(kid).is_null());
    assert_eq!(pages(&document)[0].id, Some((3, 0)));

    // Opened to be edited, it is repaired first: a whole file with a table of
    // its own, the dangling reference pointed at the page that is there. (The
    // page has no words, so the edits it can take are tested elsewhere.)
    let opened = Document::open(&bytes, FormatId::Pdf).expect("open recovered page");
    let saved = opened.encode().expect("a repaired file saves");
    let reopened = PdfDocument::parse(&saved).expect("reopen the saved file");
    assert!(!reopened.recovered, "the saved file still needs recovery");
    assert_eq!(pages(&reopened).len(), 1);
}

#[test]
fn scanning_keeps_only_the_newest_generation_of_an_object_number() {
    let mut bytes = b"%PDF-1.7\n".to_vec();
    push_object(
        &mut bytes,
        1,
        0,
        b"<< /Type /Catalog /Pages 2 0 R /Probe 4 0 R >>",
    );
    push_object(
        &mut bytes,
        2,
        0,
        b"<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
    );
    push_object(
        &mut bytes,
        3,
        0,
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] >>",
    );
    push_object(&mut bytes, 4, 0, b"(obsolete)");
    push_object(&mut bytes, 4, 1, b"(current)");
    bytes.extend_from_slice(b"trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n1\n%%EOF\n");

    let document = PdfDocument::parse(&bytes).expect("recover generations");
    assert!(document.recovered);
    assert!(document.get((4, 0)).is_none());
    assert!(document.get((4, 1)).is_some());
    let probe = document.catalog().unwrap().get("Probe").unwrap();
    assert!(
        document.resolve(probe).is_null(),
        "recovery resurrected an obsolete exact generation"
    );
}

#[test]
fn an_indirect_stream_length_is_resolved_after_its_object_stream_loads() {
    let mut bytes = b"%PDF-1.7\n".to_vec();
    let catalog = push_object(&mut bytes, 1, 0, b"<< /Type /Catalog /Pages 2 0 R >>");
    let tree = push_object(
        &mut bytes,
        2,
        0,
        b"<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
    );
    let page = push_object(
        &mut bytes,
        3,
        0,
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Contents 5 0 R >>",
    );

    let content = b"prefix endstream suffix";
    let mut content_body = b"<< /Length 6 0 R >>\nstream\n".to_vec();
    content_body.extend_from_slice(content);
    content_body.extend_from_slice(b"\nendstream");
    let content_offset = push_object(&mut bytes, 5, 0, &content_body);

    let object_stream_data = format!("6 0 {}", content.len()).into_bytes();
    let mut object_stream_body = format!(
        "<< /Type /ObjStm /N 1 /First 4 /Length {} >>\nstream\n",
        object_stream_data.len()
    )
    .into_bytes();
    object_stream_body.extend_from_slice(&object_stream_data);
    object_stream_body.extend_from_slice(b"\nendstream");
    let object_stream_offset = push_object(&mut bytes, 7, 0, &object_stream_body);

    let xref_offset = bytes.len();
    let mut rows = Vec::new();
    rows.extend_from_slice(&in_file_xref_stream_row(catalog));
    rows.extend_from_slice(&in_file_xref_stream_row(tree));
    rows.extend_from_slice(&in_file_xref_stream_row(page));
    rows.extend_from_slice(&xref_stream_row(0, 0, 0));
    rows.extend_from_slice(&in_file_xref_stream_row(content_offset));
    rows.extend_from_slice(&xref_stream_row(2, 7, 0));
    rows.extend_from_slice(&in_file_xref_stream_row(object_stream_offset));
    rows.extend_from_slice(&in_file_xref_stream_row(xref_offset));
    let mut xref_body = format!(
        "<< /Type /XRef /Size 9 /Root 1 0 R /W [1 4 2] /Index [1 8] /Length {} >>\nstream\n",
        rows.len()
    )
    .into_bytes();
    xref_body.extend_from_slice(&rows);
    xref_body.extend_from_slice(b"\nendstream");
    assert_eq!(push_object(&mut bytes, 8, 0, &xref_body), xref_offset);
    finish_revision(&mut bytes, xref_offset);

    let document = PdfDocument::parse(&bytes).expect("PDF with packed /Length");
    assert!(
        !document.recovered,
        "valid indirect /Length needed recovery"
    );
    assert_eq!(
        document.stream_data(&Object::Reference((5, 0))).as_deref(),
        Some(content.as_slice())
    );
}

#[test]
fn a_truncated_flate_xref_stream_is_not_trusted_for_editing() {
    let mut bytes = b"%PDF-1.7\n".to_vec();
    let catalog = push_object(&mut bytes, 1, 0, b"<< /Type /Catalog /Pages 2 0 R >>");
    let tree = push_object(
        &mut bytes,
        2,
        0,
        b"<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
    );
    let page = push_object(
        &mut bytes,
        3,
        0,
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] >>",
    );
    let xref_offset = bytes.len();
    let mut rows = Vec::new();
    rows.extend_from_slice(&in_file_xref_stream_row(catalog));
    rows.extend_from_slice(&in_file_xref_stream_row(tree));
    rows.extend_from_slice(&in_file_xref_stream_row(page));
    rows.extend_from_slice(&in_file_xref_stream_row(xref_offset));
    let mut compressed = compress(&rows);
    compressed.truncate(compressed.len() - 4);
    let mut xref_body = format!(
        "<< /Type /XRef /Size 5 /Root 1 0 R /W [1 4 2] /Index [1 4] /Filter /FlateDecode /Length {} >>\nstream\n",
        compressed.len()
    )
    .into_bytes();
    xref_body.extend_from_slice(&compressed);
    xref_body.extend_from_slice(b"\nendstream");
    assert_eq!(push_object(&mut bytes, 4, 0, &xref_body), xref_offset);
    finish_revision(&mut bytes, xref_offset);

    let document = PdfDocument::parse(&bytes).expect("recover truncated xref stream");
    assert!(
        document.recovered,
        "a partial xref stream was treated as an editable revision"
    );
    assert_eq!(pages(&document).len(), 1);
}

#[test]
fn a_stale_but_valid_startxref_recovers_viewing_and_is_repaired_for_editing() {
    let original = fixture("titan-sample.pdf");
    let old_xref = last_startxref(&original);
    let mut first_edit = Document::open(&original, FormatId::Pdf).expect("open");
    let at = utf16_index_of(&first_edit.text(), "reads");
    first_edit.replace(at, at + 5, "opens").expect("edit");
    let mut stale = first_edit.encode().expect("first incremental update");
    replace_last_startxref(&mut stale, old_xref);

    let summary = read_pdf(&stale).expect("recover the appended revision");
    assert!(summary.recovered, "stale startxref was trusted");
    assert!(summary.pages[0].text.starts_with("Titan opens PDFs"));

    // Editing it starts from the repaired file, which holds the newest
    // revision whole: an update appended to the stale table would have hidden
    // the later objects.
    let mut document = Document::open(&stale, FormatId::Pdf).expect("open recovered PDF");
    let at = utf16_index_of(&document.text(), "opens");
    document.replace(at, at + 5, "shows").expect("edit buffer");
    let saved = document.encode().expect("a repaired file saves");
    let summary = read_pdf(&saved).expect("reopen the saved file");
    assert!(!summary.recovered, "the saved file still needs recovery");
    assert!(
        summary.pages[0].text.starts_with("Titan shows PDFs"),
        "the edit was lost: {}",
        summary.pages[0].text
    );
}

#[test]
fn sparse_high_numbered_pages_are_found_during_recovery() {
    const PAGE_NUMBER: u32 = 1_000_000;
    let mut bytes = b"%PDF-1.7\n".to_vec();
    let catalog = push_object(&mut bytes, 1, 0, b"<< /Type /Catalog /Pages 2 0 R >>");
    let page = push_object(
        &mut bytes,
        PAGE_NUMBER,
        0,
        b"<< /Type /Page /MediaBox [0 0 321 123] >>",
    );
    let xref = push_xref(
        &mut bytes,
        &[(1, 0, catalog, true), (PAGE_NUMBER, 0, page, true)],
        &format!("<< /Size {} /Root 1 0 R >>", PAGE_NUMBER + 1),
    );
    finish_revision(&mut bytes, xref);

    let document = PdfDocument::parse(&bytes).expect("recover sparse PDF");
    assert!(document.recovered);
    let recovered = pages(&document);
    assert_eq!(recovered.len(), 1);
    assert_eq!(recovered[0].id, Some((PAGE_NUMBER, 0)));
    assert_eq!(recovered[0].media_box.width(), 321.0);
}

#[test]
fn an_edit_saved_onto_a_compressed_xref_stream_is_what_reopens() {
    // The update's own cross-reference stream is written unfiltered. Copying
    // the old stream's `/Filter` into it made every reader reject the update
    // and quietly read the revision before it: the edit was saved, and gone.
    let original = fixture("titan-xrefstream.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    document.rotate_pdf_canvas_page(0, 90).expect("turn the page");
    let saved = document.encode().expect("save");
    assert!(saved.starts_with(&original), "an incremental update");

    let reopened = PdfDocument::parse(&saved).expect("reopen");
    assert!(!reopened.recovered, "the update's cross-reference stream is readable");
    assert_eq!(pages(&reopened)[0].rotate, 90, "and the edit is what reopens");
    // The update's own section, as written: it may not claim a packing its
    // bytes do not have. (The parsed trailer is not the place to look: it can
    // carry keys over from the sections before.)
    let update = String::from_utf8_lossy(&saved[original.len()..]);
    let section = update
        .rfind("/Type /XRef")
        .or_else(|| update.rfind("/Type/XRef"))
        .map(|at| &update[update[..at].rfind("<<").unwrap_or(0)..])
        .expect("the update ends in a cross-reference stream, as the file did");
    let dictionary = &section[..section.find("stream").unwrap_or(section.len())];
    for key in ["/Filter", "/DecodeParms"] {
        assert!(!dictionary.contains(key), "the update's section claims {key}: {dictionary}");
    }
}

/// A one-page file written the way Pillow writes one: the free list's head,
/// object 0, at `head_generation`. Pillow, Python's imaging library and behind
/// many pictures-to-PDF tools, writes 65536, one past the maximum.
fn pillow_style(head_generation: &str) -> Vec<u8> {
    let mut bytes = b"%PDF-1.4\n".to_vec();
    let catalog = push_object(&mut bytes, 1, 0, b"<< /Type /Catalog /Pages 2 0 R >>");
    let pages = push_object(&mut bytes, 2, 0, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    let page = push_object(&mut bytes, 3, 0, b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] >>");
    let xref = bytes.len();
    bytes.extend_from_slice(b"xref\n0 4\n");
    bytes.extend_from_slice(format!("0000000000 {head_generation} f \n").as_bytes());
    for offset in [catalog, pages, page] {
        bytes.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    bytes.extend_from_slice(b"trailer\n<< /Size 4 /Root 1 0 R >>\n");
    finish_revision(&mut bytes, xref);
    bytes
}

#[test]
fn pillows_free_list_head_one_past_the_maximum_is_not_damage() {
    // Read as damage, every such file opened as recovered: read-only.
    let pillow = PdfDocument::parse(&pillow_style("65536")).expect("Pillow's file parses");
    assert!(!pillow.recovered, "Pillow's free-list head was read as damage");
    assert!(pillow.get((3, 0)).and_then(Object::as_dict).is_some(), "the page is read through the table");
    // Further out is still damage, and still recovered by scanning.
    let further = PdfDocument::parse(&pillow_style("65537")).expect("the damaged file is recovered");
    assert!(further.recovered, "a generation two past the maximum was trusted");
}
