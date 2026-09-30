//! PDF: object syntax, filters, cross-references, page tree, text extraction,
//! the OCR routing decision, and creation.

use one_pdf::codec::pdf::content::parse_content_strict;
use one_pdf::codec::pdf::document::PdfDocument;
use one_pdf::codec::pdf::filter::decode_stream;
use one_pdf::codec::pdf::object::{Dictionary, Lexer, Object, StringFormat};
use one_pdf::codec::pdf::page::pages;
use one_pdf::codec::pdf::text::extract_page_text;
use one_pdf::codec::pdf::{read_pdf, PdfSummary, Stream};
use one_pdf::codec::{Codec, FormatId};
use one_pdf::core::document::Document;

/// The checked-in samples, so this suite runs identically everywhere.
///
/// They are assembled by `tests/fixtures/make_fixtures.py` rather than written
/// by hand, because a PDF's cross-reference table holds byte offsets: one
/// edited character would shift them all and quietly turn the healthy fixture
/// into a second damaged one.
fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|e| panic!("missing fixture {path}: {e}"))
}

/// The UTF-16 offset of `needle`: the unit every edit API uses.
///
/// `str::find` reports *bytes*, and the fixture's second page holds a curly
/// quote and a bullet, so the two disagree there. Using the byte offset would
/// silently edit the wrong characters on exactly the page that matters.
fn utf16_index_of(text: &str, needle: &str) -> usize {
    let byte = text
        .find(needle)
        .unwrap_or_else(|| panic!("no {needle:?} in the document"));
    text[..byte].encode_utf16().count()
}

fn sample() -> PdfSummary {
    read_pdf(&fixture("titan-sample.pdf")).expect("the sample PDF should parse")
}

// ---------------------------------------------------------------------------
// Object syntax
// ---------------------------------------------------------------------------

#[test]
fn numbers_cover_the_forms_pdf_actually_writes() {
    let cases: Vec<(&[u8], Object)> = vec![
        (b"42", Object::Integer(42)),
        (b"-17", Object::Integer(-17)),
        (b"+9", Object::Integer(9)),
        (b"2.75", Object::Real(2.75)),
        (b".5", Object::Real(0.5)),
        (b"-.002", Object::Real(-0.002)),
        // `4.` with nothing after the point is legal PDF and breaks a naive
        // `parse::<f64>()`.
        (b"4.", Object::Real(4.0)),
        // Repeated signs occur in files produced by older tools.
        (b"--5", Object::Integer(5)),
    ];
    for (input, expected) in cases {
        let mut lexer = Lexer::new(input);
        assert_eq!(
            lexer.read_object(),
            expected,
            "{}",
            String::from_utf8_lossy(input)
        );
    }
}

#[test]
fn a_reference_is_three_tokens_not_one() {
    let mut lexer = Lexer::new(b"12 0 R");
    assert_eq!(lexer.read_object(), Object::Reference((12, 0)));

    // Two integers that are *not* a reference must stay two integers.
    let mut lexer = Lexer::new(b"12 0 obj");
    assert_eq!(lexer.read_object(), Object::Integer(12));
    assert_eq!(lexer.read_object(), Object::Integer(0));

    // A number followed by a number followed by something else.
    let mut lexer = Lexer::new(b"[1 2 3]");
    assert_eq!(
        lexer.read_object(),
        Object::Array(vec![
            Object::Integer(1),
            Object::Integer(2),
            Object::Integer(3)
        ])
    );
}

#[test]
fn names_resolve_hash_escapes() {
    let mut lexer = Lexer::new(b"/A#20Name#2Fwith#23escapes");
    assert_eq!(
        lexer.read_object(),
        Object::Name("A Name/with#escapes".to_string())
    );
}

#[test]
fn literal_strings_handle_escapes_and_nesting() {
    let mut lexer = Lexer::new(br"(a\(nested\) one \\ \101 \n end)");
    let Object::String(bytes, StringFormat::Literal) = lexer.read_object() else {
        panic!("expected a literal string");
    };
    assert_eq!(bytes, b"a(nested) one \\ A \n end");

    // Balanced parentheses need no escaping at all.
    let mut lexer = Lexer::new(b"(outer (inner) outer)");
    let Object::String(bytes, _) = lexer.read_object() else {
        panic!("expected a literal string");
    };
    assert_eq!(bytes, b"outer (inner) outer");
}

#[test]
fn a_backslash_before_a_newline_continues_the_line() {
    let mut lexer = Lexer::new(b"(one \\\ntwo)");
    let Object::String(bytes, _) = lexer.read_object() else {
        panic!("expected a literal string");
    };
    assert_eq!(bytes, b"one two");
}

#[test]
fn hex_strings_pad_an_odd_final_digit() {
    let mut lexer = Lexer::new(b"<48656C6C6F>");
    let Object::String(bytes, StringFormat::Hex) = lexer.read_object() else {
        panic!("expected a hex string");
    };
    assert_eq!(bytes, b"Hello");

    // `<7>` is 0x70, not 0x07: the missing digit is a trailing zero.
    let mut lexer = Lexer::new(b"<7>");
    let Object::String(bytes, _) = lexer.read_object() else {
        panic!("expected a hex string");
    };
    assert_eq!(bytes, vec![0x70]);
}

#[test]
fn dictionaries_keep_their_keys() {
    let mut lexer = Lexer::new(b"<< /Type /Page /Count 3 /Kids [1 0 R] >>");
    let Object::Dictionary(dict) = lexer.read_object() else {
        panic!("expected a dictionary");
    };
    assert_eq!(dict.type_name(), Some("Page"));
    assert_eq!(dict.get("Count").and_then(Object::as_i64), Some(3));
    assert_eq!(
        dict.get("Kids").and_then(Object::as_array),
        Some(&[Object::Reference((1, 0))][..])
    );
}

#[test]
fn a_comment_is_whitespace() {
    let mut lexer = Lexer::new(b"% a comment\n42");
    assert_eq!(lexer.read_object(), Object::Integer(42));
}

// ---------------------------------------------------------------------------
// Filters
// ---------------------------------------------------------------------------

fn filtered(filter: &str, data: &[u8]) -> Vec<u8> {
    let mut dict = Dictionary::new();
    dict.set("Filter", Object::Name(filter.to_string()));
    decode_stream(&Stream {
        dict,
        raw: data.to_vec(),
    })
    .expect("the filter should decode")
    .data
}

#[test]
fn ascii_hex_decodes_and_stops_at_the_terminator() {
    assert_eq!(filtered("ASCIIHexDecode", b"48 65 6C 6C 6F>"), b"Hello");
    assert_eq!(filtered("ASCIIHexDecode", b"7>"), vec![0x70]);
}

#[test]
fn ascii85_decodes_including_the_zero_shortcut() {
    assert_eq!(
        filtered("ASCII85Decode", b"87cURD]i,\"Ebo80~>"),
        b"Hello World!"
    );
    // `z` stands for four zero bytes.
    assert_eq!(filtered("ASCII85Decode", b"z~>"), vec![0, 0, 0, 0]);
}

#[test]
fn run_length_decodes_both_run_kinds() {
    // 2 -> three literal bytes; 254 -> the next byte three times; 128 ends.
    let encoded = [2u8, b'a', b'b', b'c', 254, b'z', 128];
    assert_eq!(filtered("RunLengthDecode", &encoded), b"abczzz");
}

#[test]
fn flate_decodes_and_survives_a_truncated_tail() {
    let data = b"Titan reads compressed streams";
    let compressed = compress(data);
    assert_eq!(filtered("FlateDecode", &compressed), data);

    // A file cut short still yields the bytes that did decode, which is what
    // makes a partially-recovered PDF readable at all.
    let truncated = &compressed[..compressed.len() - 4];
    let recovered = filtered("FlateDecode", truncated);
    assert!(
        !recovered.is_empty() && data.starts_with(&recovered[..recovered.len().min(10)]),
        "a truncated stream produced nothing usable"
    );
}

#[test]
fn a_png_predictor_is_undone() {
    // Two rows of four bytes, filter type 2 (Up) on the second.
    let rows: Vec<u8> = vec![0, 10, 20, 30, 40, 2, 1, 1, 1, 1];
    let compressed = compress(&rows);

    let mut parms = Dictionary::new();
    parms.set("Predictor", Object::Integer(12));
    parms.set("Columns", Object::Integer(4));
    let mut dict = Dictionary::new();
    dict.set("Filter", Object::Name("FlateDecode".to_string()));
    dict.set("DecodeParms", Object::Dictionary(parms));

    let decoded = decode_stream(&Stream {
        dict,
        raw: compressed,
    })
    .expect("decode");
    assert_eq!(decoded.data, vec![10, 20, 30, 40, 11, 21, 31, 41]);
}

#[test]
fn an_image_filter_stops_the_chain_instead_of_producing_noise() {
    let jpeg = b"\xff\xd8\xff\xe0 not really a jpeg";
    let mut dict = Dictionary::new();
    dict.set("Filter", Object::Name("DCTDecode".to_string()));
    let decoded = decode_stream(&Stream {
        dict,
        raw: jpeg.to_vec(),
    })
    .expect("decode");
    assert!(decoded.is_image());
    assert_eq!(decoded.data, jpeg);
}

fn compress(data: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(data).unwrap();
    encoder.finish().unwrap()
}

// ---------------------------------------------------------------------------
// File structure
// ---------------------------------------------------------------------------

#[test]
fn a_classic_cross_reference_table_is_read() {
    let deck = sample();
    assert_eq!(deck.page_count(), 3);
    assert!(!deck.recovered, "the healthy fixture needed recovery");
}

#[test]
fn a_cross_reference_stream_and_object_stream_are_read() {
    // Everything current versions of Word, Acrobat and LibreOffice write looks
    // like this. A reader that only understands the 1.4 table finds no pages.
    let summary = read_pdf(&fixture("titan-xrefstream.pdf")).expect("parse");
    assert_eq!(summary.page_count(), 1);
    assert_eq!(summary.pages[0].text, "Compressed cross references");
    assert!(!summary.recovered);
}

#[test]
fn a_file_with_a_lying_startxref_is_recovered_by_scanning() {
    let summary = read_pdf(&fixture("titan-damaged.pdf")).expect("parse");
    assert!(summary.recovered, "the damage was not detected");
    assert_eq!(summary.page_count(), 3);
    assert_eq!(summary.pages[0].text, sample().pages[0].text);
}

#[test]
fn something_that_is_not_a_pdf_is_refused() {
    let error = read_pdf(b"this is not a PDF at all").expect_err("not a PDF");
    assert!(error.to_string().contains("not a PDF"));
}

#[test]
fn an_encrypted_pdf_says_so_rather_than_returning_noise() {
    let mut bytes = fixture("titan-sample.pdf");
    // Add an /Encrypt to the trailer, as a password-protected file has.
    let marker = b"/Root 1 0 R";
    let at = bytes
        .windows(marker.len())
        .position(|w| w == marker)
        .expect("the trailer");
    bytes.splice(at + marker.len()..at + marker.len(), *b" /Encrypt 99 0 R");

    let error = read_pdf(&bytes).expect_err("an encrypted file cannot be read");
    assert!(
        error.to_string().contains("encrypted"),
        "unhelpful error: {error}"
    );
}

// ---------------------------------------------------------------------------
// Page tree
// ---------------------------------------------------------------------------

#[test]
fn pages_inherit_resources_and_media_box_from_their_parent() {
    // The fixture states neither on the page objects, exactly as everything
    // LaTeX produces does. Without inheritance there are no fonts, and
    // therefore no text.
    let document = PdfDocument::parse(&fixture("titan-sample.pdf")).expect("parse");
    let pages = pages(&document);
    assert_eq!(pages.len(), 3);
    for page in &pages[..2] {
        assert!(
            !page.dict.contains("Resources"),
            "the fixture is not testing inheritance"
        );
        assert!(
            page.resources.contains("Font"),
            "page {} lost its fonts",
            page.index
        );
        assert_eq!(page.media_box.width(), 612.0);
        assert_eq!(page.media_box.height(), 792.0);
    }
}

#[test]
fn rotation_swaps_the_displayed_size() {
    let deck = sample();
    assert_eq!(deck.pages[0].rotate, 0);
    assert_eq!((deck.pages[0].width, deck.pages[0].height), (612.0, 792.0));

    assert_eq!(deck.pages[1].rotate, 90);
    assert_eq!((deck.pages[1].width, deck.pages[1].height), (792.0, 612.0));
}

// ---------------------------------------------------------------------------
// Text extraction
// ---------------------------------------------------------------------------

#[test]
fn text_comes_out_in_reading_order() {
    let deck = sample();
    let lines: Vec<&str> = deck.pages[0].text.split('\n').collect();
    assert_eq!(
        lines,
        vec![
            "Titan reads PDFs",
            "Words without spaces",
            "Escaped ( parens ) and a backslash \\",
            "After the inline image",
        ]
    );
}

#[test]
fn spaces_are_reconstructed_from_positioning() {
    // The fixture's second line contains no space character anywhere: the gaps
    // are `TJ` adjustments. This is normal: a producer may place every word
    // individually and never emit 0x20, and getting it wrong yields
    // "Wordswithoutspaces".
    let deck = sample();
    assert!(deck.pages[0].text.contains("Words without spaces"));
}

#[test]
fn an_inline_image_containing_ei_does_not_derail_the_parser() {
    // The image data holds the bytes `EI` preceded by a space. Stopping there
    // would read the remaining pixels as operators and lose everything after.
    let deck = sample();
    assert!(
        deck.pages[0].text.contains("After the inline image"),
        "the parser stopped inside the inline image: {:?}",
        deck.pages[0].text
    );
}

#[test]
fn a_differences_encoding_remaps_codes_to_glyph_names() {
    // Codes 65..67 are `/A /quotedblleft /bullet`, so "ABC" is not "ABC".
    let deck = sample();
    assert!(
        deck.pages[1].text.starts_with("A\u{201c}\u{2022}"),
        "{:?}",
        deck.pages[1].text
    );
}

#[test]
fn a_subset_font_is_read_through_its_to_unicode_map() {
    // The codes are 0x0001..0x0006: glyph indices into a subset, meaningless
    // without the map. This is what most text in a modern PDF looks like.
    let deck = sample();
    assert!(
        deck.pages[1].text.contains("Subset"),
        "{:?}",
        deck.pages[1].text
    );
}

#[test]
fn invisible_text_is_extracted_because_that_is_where_ocr_layers_live() {
    let deck = sample();
    assert!(deck.pages[1].text.contains("Invisible but searchable"));

    let document = PdfDocument::parse(&fixture("titan-sample.pdf")).expect("parse");
    let page = &pages(&document)[1];
    let extracted = extract_page_text(&document, page);
    assert!(
        extracted.items.iter().any(|item| item.invisible),
        "render mode 3 was not recorded"
    );
}

#[test]
fn text_is_positioned_where_the_content_stream_puts_it() {
    let document = PdfDocument::parse(&fixture("titan-sample.pdf")).expect("parse");
    let page = &pages(&document)[0];
    let extracted = extract_page_text(&document, page);

    let title = extracted
        .items
        .iter()
        .find(|item| item.text.starts_with("Titan"))
        .expect("the title");
    assert!((title.x - 72.0).abs() < 0.01, "x was {}", title.x);
    assert!((title.y - 720.0).abs() < 0.01, "y was {}", title.y);
    assert!((title.size - 24.0).abs() < 0.01, "size was {}", title.size);
    // Helvetica at 24pt: "Titan reads PDFs" is about 180pt wide.
    assert!(
        title.width > 150.0 && title.width < 220.0,
        "width was {}",
        title.width
    );
}

// ---------------------------------------------------------------------------
// The OCR routing decision
// ---------------------------------------------------------------------------

#[test]
fn a_page_that_is_an_image_is_routed_to_ocr() {
    // This is the decision the whole PDF pipeline hinges on: born-digital pages
    // already carry exact text, and running OCR over them would replace correct
    // characters with a guess.
    let deck = sample();
    assert_eq!(deck.scanned_pages(), vec![2]);
    assert!(deck.pages[2].needs_ocr);
    assert!(deck.pages[2].text.is_empty());
}

#[test]
fn a_page_with_text_is_never_routed_to_ocr() {
    let deck = sample();
    assert!(!deck.pages[0].needs_ocr);
    assert!(!deck.pages[1].needs_ocr);
}

// ---------------------------------------------------------------------------
// Form XObjects
//
// A `Do` on a Form runs a second content stream with its own resources and its
// own /Matrix. Producers wrap entire pages in one, so a reader that stops at
// the Form reports an ordinary page as empty, and misses the scan inside it.
// ---------------------------------------------------------------------------

fn forms() -> PdfDocument {
    PdfDocument::parse(&fixture("titan-forms.pdf")).expect("the forms PDF should parse")
}

fn forms_page(index: usize) -> one_pdf::codec::pdf::text::PageText {
    let document = forms();
    let page = &pages(&document)[index];
    extract_page_text(&document, page)
}

#[test]
fn text_inside_a_form_is_read_with_its_own_resources() {
    // The form declares /FA itself; the page has never heard of that name.
    let extracted = forms_page(0);
    assert!(
        extracted.to_text().contains("Nested form text"),
        "the form's text was not read: {:?}",
        extracted.to_text()
    );
    // The page's own text is still there, exactly once: recursing must not
    // replay the operations that drew it.
    assert_eq!(
        extracted
            .items
            .iter()
            .filter(|item| item.text.contains("Direct page text"))
            .count(),
        1
    );
}

#[test]
fn a_forms_matrix_composes_with_the_invoking_transform() {
    // Drawn at (0,300) in form space, shifted by /Matrix [1 0 0 1 10 20] to
    // (10,320), then placed by the page's `2 0 0 2 100 50 cm` at (120,690),
    // and the 12pt font is drawn at an effective 24pt. Multiplying the two
    // matrices the other way round, or dropping the scale, lands elsewhere.
    let extracted = forms_page(0);
    let item = extracted
        .items
        .iter()
        .find(|item| item.text.contains("Nested form text"))
        .expect("the form's text");

    assert!(
        (item.x - 120.0).abs() < 0.001 && (item.y - 690.0).abs() < 0.001,
        "nested text is at ({}, {}), expected (120, 690)",
        item.x,
        item.y
    );
    assert!(
        (item.size - 24.0).abs() < 0.001,
        "nested text is {}pt, expected 24pt",
        item.size
    );
}

#[test]
fn an_image_inside_a_form_still_routes_the_page_to_ocr() {
    // The page draws neither text nor image directly. Miss the recursion and it
    // looks blank rather than scanned, and OCR never runs on it.
    let extracted = forms_page(1);
    assert!(extracted.has_images, "the nested image was not seen");
    assert!(
        extracted.needs_ocr(),
        "a scanned page wrapped in a form was not routed to OCR"
    );
}

#[test]
fn forms_that_invoke_each_other_terminate() {
    // Nothing legitimate does this, but a file that does must not hang the app.
    // The text drawn before the cycle closes is real content and still comes out.
    let extracted = forms_page(2);
    let text = extracted.to_text();
    assert!(text.contains("Cycle A"), "{text:?}");
    assert!(text.contains("Cycle B"), "{text:?}");
    assert_eq!(
        extracted
            .items
            .iter()
            .filter(|item| item.text.contains("Cycle"))
            .count(),
        2,
        "the cycle guard let a form draw twice on one path"
    );
}

#[test]
fn a_form_used_twice_draws_twice_and_inherits_page_resources() {
    // The guard covers the *active* path, not the object: a logo drawn in two
    // corners is ordinary. This form also carries no /Resources of its own, so
    // /F1 has to come from the page.
    let extracted = forms_page(3);
    let drawn: Vec<&one_pdf::codec::pdf::text::TextItem> = extracted
        .items
        .iter()
        .filter(|item| item.text.contains("Twice"))
        .collect();

    assert_eq!(drawn.len(), 2, "the second use of the form was dropped");
    let mut xs: Vec<f64> = drawn.iter().map(|item| item.x).collect();
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert!(
        (xs[0] - 0.0).abs() < 0.001 && (xs[1] - 200.0).abs() < 0.001,
        "the two copies are at {xs:?}, expected 0 and 200"
    );
}

#[test]
fn text_inside_a_form_is_not_editable() {
    // Its operation index addresses the *form's* stream. Patching it as if it
    // were a page offset would rewrite an unrelated stretch of the file, so a
    // nested run carries no source and every edit path has to refuse it.
    let extracted = forms_page(0);
    for item in &extracted.items {
        if item.text.contains("Nested form text") {
            assert!(item.source.is_none(), "nested text was offered as editable");
        }
        if item.text.contains("Direct page text") {
            assert!(item.source.is_some(), "direct text lost its source");
        }
    }
}

#[test]
fn an_edit_to_text_inside_a_form_is_refused() {
    let mut document =
        Document::open(&fixture("titan-forms.pdf"), FormatId::Pdf).expect("open forms");
    let at = utf16_index_of(&document.text(), "Nested");
    document.replace(at, at + 6, "Edited").expect("stage");

    let error = document
        .encode()
        .expect_err("text inside a form cannot be patched through page offsets");
    let message = error.to_string();
    assert!(
        !message.contains("internal error"),
        "the refusal is not user-facing: {message}"
    );
}

#[test]
fn an_empty_page_with_no_images_is_not_a_scan() {
    // Nothing to OCR is not the same as "OCR would find something".
    let document = PdfDocument::parse(&fixture("titan-xrefstream.pdf")).expect("parse");
    let page = &pages(&document)[0];
    let mut extracted = extract_page_text(&document, page);
    extracted.items.clear();
    assert!(!extracted.needs_ocr());
}

// ---------------------------------------------------------------------------
// Saving
// ---------------------------------------------------------------------------

#[test]
fn an_unedited_save_returns_the_original_bytes_exactly() {
    let original = fixture("titan-sample.pdf");
    let document = Document::open(&original, FormatId::Pdf).expect("open");
    assert_eq!(document.encode().expect("encode"), original);
}

#[test]
fn a_pdf_titan_created_can_be_edited() {
    let mut document = Document::blank(FormatId::Pdf).expect("blank");
    document.insert(0, "First line\nSecond line").expect("type");
    let bytes = document.encode().expect("encode");

    let mut reopened = Document::open(&bytes, FormatId::Pdf).expect("reopen");
    assert_eq!(reopened.text(), "First line\nSecond line");

    reopened.insert(10, " (edited)").expect("edit");
    let again = reopened.encode().expect("a Titan PDF is editable");
    assert_eq!(
        Document::open(&again, FormatId::Pdf)
            .expect("reopen")
            .text(),
        "First line (edited)\nSecond line"
    );
}

#[test]
fn a_created_pdf_keeps_its_blank_lines() {
    // A blank line draws nothing, and something that draws nothing does not
    // exist to a reader. The writer emits a space so the line survives.
    let mut document = Document::blank(FormatId::Pdf).expect("blank");
    document.insert(0, "One\n\n\nFour").expect("type");
    let bytes = document.encode().expect("encode");
    assert_eq!(
        Document::open(&bytes, FormatId::Pdf)
            .expect("reopen")
            .text(),
        "One\n\n\nFour"
    );
}

#[test]
fn a_created_pdf_declares_exactly_the_objects_it_contains() {
    // The table's length is the highest object number plus one. One spare slot
    // is still written out as an *in-use* entry at offset 0: the file header,
    // so a reader loads a nonexistent object, falls back to scanning, and marks
    // the file damaged. Titan then refuses every edit to its own output, which
    // is how this last escaped: opening still worked, only saving broke. The
    // slot count scales with the page count, so check a paginated file too.
    for lines in [1usize, 200] {
        let text: String = (1..=lines)
            .map(|n| format!("Line {n}"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut document = Document::blank(FormatId::Pdf).expect("blank");
        document.insert(0, &text).expect("type");
        let bytes = document.encode().expect("encode");

        let table_at = bytes
            .windows(6)
            .rposition(|window| window == b"\nxref\n")
            .expect("a created PDF writes a classic table")
            + 1;
        let table = String::from_utf8_lossy(&bytes[table_at..]).into_owned();
        let count: usize = table
            .lines()
            .nth(1)
            .and_then(|header| header.split_whitespace().nth(1)?.parse().ok())
            .expect("subsection header");

        for (number, entry) in table.lines().skip(2).take(count).enumerate() {
            let mut fields = entry.split_whitespace();
            let offset: usize = fields.next().expect("offset").parse().expect("offset");
            let kind = fields.nth(1).expect("entry kind");
            if kind == "f" {
                continue;
            }
            let header = format!("{number} 0 obj");
            assert!(
                bytes[offset..].starts_with(header.as_bytes()),
                "{lines}-line document: xref entry {number} points at byte {offset}, \
                 which is not {header:?}"
            );
        }

        assert!(
            !PdfDocument::parse(&bytes).expect("parse").recovered,
            "{lines}-line document: a freshly created PDF was read back as damaged"
        );
    }
}

#[test]
fn a_created_pdf_paginates() {
    let mut document = Document::blank(FormatId::Pdf).expect("blank");
    let text: String = (1..=120)
        .map(|n| format!("Line {n}"))
        .collect::<Vec<_>>()
        .join("\n");
    document.insert(0, &text).expect("type");

    let bytes = document.encode().expect("encode");
    let summary = read_pdf(&bytes).expect("reopen");
    assert!(
        summary.page_count() >= 3,
        "120 lines fitted on {} page(s)",
        summary.page_count()
    );
    assert_eq!(summary.to_text(), text);
}

#[test]
fn a_created_pdf_refuses_text_it_cannot_draw() {
    // Substituting `?` for a character the font has no glyph for would be a
    // silent, permanent loss of the user's content.
    let mut document = Document::blank(FormatId::Pdf).expect("blank");
    document.insert(0, "Kanji: 日本語").expect("type");
    let error = document
        .encode()
        .expect_err("this must not be written lossily");
    assert!(
        error.to_string().contains("cannot encode"),
        "unhelpful error: {error}"
    );
}

#[test]
fn cp1252_punctuation_round_trips() {
    let mut document = Document::blank(FormatId::Pdf).expect("blank");
    document
        .insert(
            0,
            "\u{201c}Smart quotes\u{201d} \u{2014} and an em dash\u{2026}",
        )
        .expect("type");
    let bytes = document.encode().expect("encode");
    assert_eq!(
        Document::open(&bytes, FormatId::Pdf)
            .expect("reopen")
            .text(),
        "\u{201c}Smart quotes\u{201d} \u{2014} and an em dash\u{2026}"
    );
}

// ---------------------------------------------------------------------------
// The text view
// ---------------------------------------------------------------------------

#[test]
fn page_text_ranges_locate_a_cursor() {
    let deck = sample();
    // The ranges are UTF-16 code units, matching Dart's string indices, not
    // bytes. Page 2 of the fixture holds a curly quote and a bullet, each one
    // unit but three bytes, so slicing by byte would silently pass on ASCII
    // documents and truncate on real ones.
    let units: Vec<u16> = deck.to_text().encode_utf16().collect();
    for page in &deck.pages {
        let (start, end) = (page.text_start as usize, page.text_end as usize);
        assert_eq!(String::from_utf16_lossy(&units[start..end]), page.text);
    }
    assert_eq!(deck.page_at(0).map(|page| page.index), Some(0));
    let second = deck.pages[1].text_start;
    assert_eq!(deck.page_at(second).map(|page| page.index), Some(1));
}

#[test]
fn the_document_text_is_every_page_in_order() {
    let deck = sample();
    let document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    assert_eq!(document.text(), deck.to_text());
    assert!(document.text().starts_with("Titan reads PDFs"));
}

#[test]
fn the_codec_reports_its_format() {
    use one_pdf::codec::pdf::PdfCodec;
    assert_eq!(PdfCodec.id(), FormatId::Pdf);
    assert_eq!(FormatId::Pdf.name(), "PDF document");
}

// ---------------------------------------------------------------------------
// Editing a PDF Titan did not write
// ---------------------------------------------------------------------------

#[test]
fn a_word_can_be_replaced_in_place() {
    let original = fixture("titan-sample.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    let at = utf16_index_of(&document.text(), "reads");
    document.replace(at, at + 5, "opens").expect("edit");

    let edited = document
        .encode()
        .expect("a foreign PDF is editable in place");
    let summary = read_pdf(&edited).expect("reopen");
    assert_eq!(
        summary.pages[0].text.split('\n').next(),
        Some("Titan opens PDFs")
    );
    // Nothing else moved.
    assert_eq!(summary.pages[1].text, sample().pages[1].text);
    assert_eq!(summary.page_count(), 3);
}

#[test]
fn an_edit_is_appended_and_never_rewrites_the_original_bytes() {
    // This is what keeps a file's annotations, form fields and signatures on
    // earlier revisions intact: the original is still there, byte for byte,
    // with the change after it.
    let original = fixture("titan-sample.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    let at = utf16_index_of(&document.text(), "reads");
    document.replace(at, at + 5, "opens").expect("edit");
    let edited = document.encode().expect("edit");

    assert!(
        edited.starts_with(&original),
        "the update rewrote the original instead of appending to it"
    );
    assert!(edited.len() > original.len());
    // The appended section points back at the old table.
    let tail = String::from_utf8_lossy(&edited[original.len()..]).into_owned();
    assert!(tail.contains("/Prev"), "no /Prev in the update: {tail}");
}

#[test]
fn an_edit_inside_a_tj_array_is_refused_rather_than_moving_its_neighbours() {
    // The second line's words are separate strings in one `TJ` array, with the
    // spaces coming from the numbers between them. Each string is placed by the
    // advance accumulated from the ones before it, so giving "without" a
    // different width slides "spaces" sideways. Titan compensates a changed
    // advance by appending an adjustment *after* the text-showing operation,
    // which cannot reach a neighbour inside the same array, so this refuses
    // instead of writing a line whose spacing has silently shifted.
    let original = fixture("titan-sample.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    let at = utf16_index_of(&document.text(), "without");
    document.replace(at, at + 7, "lacking").expect("edit");

    let error = document
        .encode()
        .expect_err("a width change inside a TJ array moves the strings after it");
    assert!(
        error
            .to_string()
            .contains("share one text-showing operation"),
        "unhelpful error: {error}"
    );
}

#[test]
fn a_subset_font_refuses_a_character_it_has_no_glyph_for() {
    // The Type0 font on page 2 was subsetted to six glyphs. Substituting a
    // similar character, or drawing a blank box, would be a silent corruption.
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    let at = utf16_index_of(&document.text(), "Subset");
    document.replace(at, at + 6, "Subsex").expect("edit");

    let error = document
        .encode()
        .expect_err("that glyph is not in the font");
    assert!(
        error.to_string().contains("no glyph"),
        "unhelpful error: {error}"
    );
}

#[test]
fn adding_a_line_to_a_fixed_page_is_refused() {
    // A PDF has no paragraphs to re-wrap: an inserted line would be drawn on
    // top of what is already there.
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    document.insert(0, "New heading\n").expect("edit");
    let error = document.encode().expect_err("a page cannot gain a line");
    assert!(
        error.to_string().contains("no paragraphs to re-wrap"),
        "unhelpful error: {error}"
    );
}

#[test]
fn an_edited_file_survives_a_second_edit() {
    // The second update must chain onto the first, not replace it.
    let original = fixture("titan-sample.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    let at = utf16_index_of(&document.text(), "reads");
    document.replace(at, at + 5, "opens").expect("edit");
    let once = document.encode().expect("edit");

    let mut again = Document::open(&once, FormatId::Pdf).expect("reopen");
    let at = utf16_index_of(&again.text(), "opens");
    again.replace(at, at + 5, "shows").expect("edit");
    let twice = again.encode().expect("edit");

    assert!(twice.starts_with(&once), "the second update lost the first");
    let summary = read_pdf(&twice).expect("reopen");
    assert!(summary.pages[0].text.starts_with("Titan shows PDFs"));
}

#[test]
fn an_edit_to_a_cross_reference_stream_file_appends_one_too() {
    // A 1.4 table appended to a 1.5 file is outside the spec, and readers that
    // follow it strictly see the update as not being there at all.
    let original = fixture("titan-xrefstream.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    let at = utf16_index_of(&document.text(), "Compressed");
    document.replace(at, at + 10, "Referenced").expect("edit");
    let edited = document.encode().expect("edit");

    let tail = String::from_utf8_lossy(&edited[original.len()..]).into_owned();
    assert!(
        tail.contains("/Type /XRef"),
        "a classic table was appended: {tail}"
    );
    assert!(
        !tail.contains("\ntrailer"),
        "a classic trailer was appended"
    );

    let summary = read_pdf(&edited).expect("reopen");
    assert_eq!(summary.pages[0].text, "Referenced cross references");
}

#[test]
fn an_unchanged_page_is_not_rewritten_at_all() {
    let original = fixture("titan-sample.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    let at = utf16_index_of(&document.text(), "reads");
    document.replace(at, at + 5, "opens").expect("edit");
    let edited = document.encode().expect("edit");

    // The appended revision is Flate-encoded, so its text is not readable in
    // the raw bytes. Checking for a literal string here would make the
    // *negative* assertion below pass for the wrong reason: page 2 would look
    // absent merely because it was compressed. So decode instead.
    let tail = &edited[original.len()..];
    let appended = appended_object_numbers(tail);
    let document = PdfDocument::parse(&edited).expect("reopen");
    let pages = pages(&document);

    let content_of = |page: &one_pdf::codec::pdf::Page| -> String {
        String::from_utf8_lossy(&one_pdf::codec::pdf::page_content(&document, page)).into_owned()
    };
    // Page 1 was rewritten, and the rewrite carries the edit.
    assert!(content_of(&pages[0]).contains("Titan opens PDFs"));
    // Page 2 is untouched: neither its page object nor its content stream is
    // among the objects this update appended.
    let page_two = pages[1].id.expect("page 2 is an indirect object");
    assert!(
        !appended.contains(&page_two.0),
        "page 2's object was rewritten: appended {appended:?}"
    );
    assert!(
        !content_of(&pages[1]).is_empty(),
        "page 2 still has content"
    );
}

/// The object numbers an appended revision defines, read off its `N G obj`
/// headers.
fn appended_object_numbers(tail: &[u8]) -> Vec<u32> {
    let text = String::from_utf8_lossy(tail);
    text.lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let number: u32 = parts.next()?.parse().ok()?;
            let _generation: u32 = parts.next()?.parse().ok()?;
            (parts.next()? == "obj").then_some(number)
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Content-program integrity: tolerant to view, strict to rewrite
// ---------------------------------------------------------------------------

/// Build a one-page PDF whose content stream is exactly `content`.
///
/// Written here rather than in `make_fixtures.py` because each case is one
/// deliberately broken program, and the point is the program, not the file.
fn pdf_with_content(content: &[u8]) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets = vec![0usize; 6];
    let add = |out: &mut Vec<u8>, number: usize, body: Vec<u8>, offsets: &mut Vec<usize>| {
        offsets[number] = out.len();
        out.extend_from_slice(format!("{number} 0 obj\n").as_bytes());
        out.extend_from_slice(&body);
        out.extend_from_slice(b"\nendobj\n");
    };
    add(
        &mut out,
        1,
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        &mut offsets,
    );
    add(
        &mut out,
        2,
        b"<< /Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 612 792] \
          /Resources << /Font << /F1 5 0 R >> >> >>"
            .to_vec(),
        &mut offsets,
    );
    add(
        &mut out,
        3,
        b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>".to_vec(),
        &mut offsets,
    );
    let mut stream = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
    stream.extend_from_slice(content);
    stream.extend_from_slice(b"\nendstream");
    add(&mut out, 4, stream, &mut offsets);
    add(
        &mut out,
        5,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_vec(),
        &mut offsets,
    );

    let start = out.len();
    out.extend_from_slice(b"xref\n0 6\n0000000000 65535 f \n");
    for offset in offsets.iter().skip(1) {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n").as_bytes(),
    );
    out
}

/// The text-drawing operation that must survive, or be reported as lost.
const AFTER_IMAGE: &[u8] = b"BT /F1 12 Tf 72 650 Td (Text after the image) Tj ET\n";

#[test]
fn an_unterminated_inline_image_still_opens() {
    // Viewing stays tolerant: a reader that refuses to show a page the user can
    // open elsewhere is useless, and recovery is what every real viewer does.
    let mut content = b"BI /W 4 /H 1 /CS /RGB /BPC 8 ID \x00\x01\x02\x03".to_vec();
    content.extend_from_slice(AFTER_IMAGE);
    let bytes = pdf_with_content(&content);
    let document = Document::open(&bytes, FormatId::Pdf).expect("a damaged page must still open");
    let _ = document.text();
}

#[test]
fn an_unterminated_inline_image_refuses_a_rewrite() {
    // The tolerant parse takes everything after `ID` as pixel data, including
    // the text operation. Rewriting the stream on that reading would delete it
    // from the new revision while the save reported success.
    let mut content = b"BI /W 4 /H 1 /CS /RGB /BPC 8 ID \x00\x01\x02\x03".to_vec();
    content.extend_from_slice(AFTER_IMAGE);
    let error = parse_content_strict(&content)
        .expect_err("an unterminated inline image must not be rewritten");
    assert!(
        error.to_string().contains("inline image"),
        "the refusal does not name the problem: {error}"
    );

    // And the same program is still readable, so viewing keeps working.
    let bytes = pdf_with_content(&content);
    Document::open(&bytes, FormatId::Pdf).expect("a damaged page must still open");
}

#[test]
fn a_correctly_terminated_inline_image_is_not_refused() {
    // The guard must not fire on the ordinary case, including pixel data that
    // happens to contain `EI`, which is what the sample fixture carries.
    let mut content = b"BI /W 4 /H 1 /CS /RGB /BPC 8 ID \x00\x01\x02 EI\x80\x90 EI\n".to_vec();
    content.extend_from_slice(AFTER_IMAGE);
    parse_content_strict(&content).expect("a terminated inline image must still be rewritable");
}

#[test]
fn a_stream_ending_mid_operation_refuses_a_rewrite() {
    // Operands with no operator after them are a statement cut in half, which
    // is what a stream truncated mid-write looks like.
    let content = b"BT /F1 12 Tf 72 650 Td (Half written) Tj ET\n1 0 0 1 72".to_vec();
    let bytes = pdf_with_content(&content);
    let mut document = Document::open(&bytes, FormatId::Pdf).expect("open");
    let at = utf16_index_of(&document.text(), "Half");
    document.replace(at, at + 4, "Full").expect("stage");

    let error = document
        .encode()
        .expect_err("a truncated program must not be rewritten");
    assert!(
        error.to_string().contains("part-way"),
        "the refusal does not name the problem: {error}"
    );
}

#[test]
fn a_healthy_program_is_still_rewritten() {
    // The strict check must not refuse ordinary files, including one with a
    // *properly terminated* inline image, which the sample already exercises.
    let mut document =
        Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open sample");
    let at = utf16_index_of(&document.text(), "Titan");
    document.replace(at, at + 5, "Titan").expect("stage");
    document
        .encode()
        .expect("a healthy program must still save");
}

#[test]
fn a_page_with_last_modified_has_it_updated_rather_than_refused() {
    // The spec defines /LastModified as when the page's contents last changed.
    // A save that rewrites the content should move it forward; refusing the
    // edit outright costs the user the page for no gain.
    let original = fixture("titan-lastmodified.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    let at = utf16_index_of(&document.text(), "Dependent");
    document.replace(at, at + 9, "Rewritten").expect("stage");
    let saved = document
        .encode()
        .expect("a /LastModified page must still save");

    let reopened = PdfDocument::parse(&saved).expect("reopen");
    let page = &pages(&reopened)[0];
    let value = page
        .dict
        .get("LastModified")
        .and_then(Object::as_bytes)
        .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
        .expect("/LastModified survived the rewrite");

    assert!(value.starts_with("D:"), "not a PDF date: {value:?}");
    assert_ne!(value, "D:20200101000000Z", "the stale date was kept");
    // D: + 14 digits + Z
    assert_eq!(value.len(), 17, "unexpected date shape: {value:?}");
    assert!(
        value[2..16].chars().all(|c| c.is_ascii_digit()),
        "date is not all digits: {value:?}"
    );
    let year: i32 = value[2..6].parse().expect("year");
    assert!((2020..=2200).contains(&year), "implausible year: {value:?}");
}

#[test]
fn a_page_with_piece_info_still_refuses_a_content_rewrite() {
    // Another application's private working data, keyed to the drawing program
    // being replaced. Titan cannot regenerate it, and dropping it silently
    // would lose whatever that application depends on.
    let mut document =
        Document::open(&fixture("titan-pieceinfo.pdf"), FormatId::Pdf).expect("open");
    let at = utf16_index_of(&document.text(), "Dependent");
    document.replace(at, at + 9, "Rewritten").expect("stage");

    let error = document
        .encode()
        .expect_err("a /PieceInfo page must not be rewritten");
    assert!(
        error.to_string().contains("PieceInfo"),
        "the refusal does not name the problem: {error}"
    );
}

// ---------------------------------------------------------------------------
// Appended revisions are compressed, and do not duplicate what they installed
// ---------------------------------------------------------------------------

#[test]
fn an_appended_content_stream_is_compressed() {
    let original = fixture("titan-sample.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    let at = utf16_index_of(&document.text(), "reads");
    document.replace(at, at + 5, "opens").expect("edit");
    let edited = document.encode().expect("save");

    // The page's own content stream arrived `FlateDecode`d. Writing the
    // replacement as plaintext inflates the page several times over, and every
    // later edit re-appends the larger version, so the encoding has to
    // survive the rewrite.
    let tail = String::from_utf8_lossy(&edited[original.len()..]).into_owned();
    assert!(
        tail.contains("/Filter /FlateDecode"),
        "the appended revision is uncompressed:\n{tail}"
    );
    // And it still reads back, which is the half a compression bug breaks.
    let summary = read_pdf(&edited).expect("reopen");
    assert!(summary.pages[0].text.contains("Titan opens PDFs"));
}

#[test]
fn repeated_edits_do_not_grow_the_file_quadratically() {
    // Each save appends a whole new content stream: that is inherent to
    // incremental update. What is *not* inherent is re-installing an identical
    // fallback font on every one of them, each with its own inline 224-entry
    // `/Widths` array. That made every later edit pay for every earlier one:
    // 25 short additions took this fixture from 2,948 bytes to 387,997.
    let original = fixture("titan-sample.pdf");
    let mut bytes = original.clone();
    let mut deltas = Vec::new();
    for round in 0..12 {
        let mut document = Document::open(&bytes, FormatId::Pdf).expect("open");
        document
            .add_pdf_canvas_text(
                0,
                one_pdf::codec::pdf::canvas::PdfCanvasBounds {
                    left: 60.0,
                    top: 60.0 + f64::from(round) * 6.0,
                    width: 200.0,
                    height: 10.0,
                },
                format!("r{round}"),
                None,
                8.0,
                0.0,
                None,
            )
            .expect("add text");
        let before = bytes.len();
        bytes = document.encode().expect("save");
        assert!(
            bytes.starts_with(&original),
            "round {round} lost the prefix"
        );
        deltas.push(bytes.len() - before);
    }

    // The test that matters: the cost of the last edit is about the cost of
    // the first. Quadratic growth showed up here as the twelfth costing eight
    // times the first.
    let (first, last) = (deltas[0], deltas[deltas.len() - 1]);
    assert!(
        last < first * 2,
        "per-save cost is growing: {deltas:?} (first {first}, last {last})"
    );

    // Every edit is still there and the file still renders.
    let canvas = one_pdf::codec::pdf::canvas::PdfCanvas::from_bytes(&bytes).expect("reopen");
    let kept = canvas.pages()[0]
        .elements
        .iter()
        .filter(|element| {
            element
                .text
                .as_deref()
                .is_some_and(|text| text.starts_with('r'))
        })
        .count();
    assert_eq!(kept, 12, "an edit was lost across successive saves");
    assert!(one_pdf::codec::pdf::raster::render_page(&bytes, 0, 1.0).is_ok());
}

#[test]
fn the_fallback_font_is_installed_once_however_many_edits() {
    let mut bytes = fixture("titan-sample.pdf");
    for round in 0..5 {
        let mut document = Document::open(&bytes, FormatId::Pdf).expect("open");
        document
            .add_pdf_canvas_text(
                0,
                one_pdf::codec::pdf::canvas::PdfCanvasBounds {
                    left: 60.0,
                    top: 60.0 + f64::from(round) * 6.0,
                    width: 200.0,
                    height: 10.0,
                },
                format!("r{round}"),
                None,
                8.0,
                0.0,
                None,
            )
            .expect("add text");
        bytes = document.encode().expect("save");
    }
    let document = PdfDocument::parse(&bytes).expect("reopen");
    let page = pages(&document).into_iter().next().expect("a page");
    let resources = &page.resources;
    let fonts = document
        .resolve_in(resources, "Font")
        .and_then(Object::as_dict)
        .expect("the page has fonts");
    let titan: Vec<&str> = fonts
        .iter()
        .map(|(name, _)| name)
        .filter(|name| name.starts_with("TitanCanvas"))
        .collect();
    assert_eq!(
        titan.len(),
        1,
        "five edits installed {} fallback fonts: {titan:?}",
        titan.len()
    );
}
