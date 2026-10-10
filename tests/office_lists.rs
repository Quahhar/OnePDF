//! Word lists set as PDF: each level indented by its own level, the marker
//! in the hanging space before the text rather than on top of it, and Word's
//! symbol-font bullets drawn as bullets rather than empty boxes.
//!
//! The file is the shape Word writes: List Paragraph carrying an indent of its
//! own (720 twips), and levels at 720, 1440 and 2160 with a 360 hanging
//! indent, the first two bullets in Symbol and Wingdings.

use std::io::{Cursor, Write};

use one_pdf::codec::ooxml::docx_format::{unicode_bullets, SymbolFont};
use one_pdf::codec::pdf::embed::EmbeddedFont;
use one_pdf::codec::pdf::fontset::FontSet;
use one_pdf::codec::FormatId;
use one_pdf::core::document::Document;
use one_pdf::office;

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn fonts() -> FontSet {
    FontSet::only(
        ["titan-text.ttf", "titan-text-bold.ttf", "titan-text-italic.ttf"]
            .into_iter()
            .map(|name| EmbeddedFont::parse(fixture(name)).unwrap()),
    )
}

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

fn item(level: u8, num: u32, text: &str, direct: &str) -> String {
    format!(
        r#"<w:p><w:pPr><w:pStyle w:val="ListParagraph"/><w:numPr><w:ilvl w:val="{level}"/><w:numId w:val="{num}"/></w:numPr>{direct}</w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>"#
    )
}

fn list_docx(body: &str) -> Vec<u8> {
    let level = |ilvl: u8, format: &str, text: &str, font: &str| {
        let left = 720 * (u32::from(ilvl) + 1);
        let fonts = if font.is_empty() { String::new() } else { format!(r#"<w:rPr><w:rFonts w:ascii="{font}" w:hAnsi="{font}"/></w:rPr>"#) };
        format!(
            r#"<w:lvl w:ilvl="{ilvl}"><w:start w:val="1"/><w:numFmt w:val="{format}"/><w:lvlText w:val="{text}"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="{left}" w:hanging="360"/></w:pPr>{fonts}</w:lvl>"#
        )
    };
    let numbering = format!(
        r#"<w:numbering xmlns:w="{W}"><w:abstractNum w:abstractNumId="0">{}{}{}</w:abstractNum><w:abstractNum w:abstractNumId="1">{}</w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="1"/></w:num></w:numbering>"#,
        level(0, "bullet", "\u{f0b7}", "Symbol"),
        level(1, "bullet", "\u{f0a7}", "Wingdings"),
        level(2, "bullet", "o", "Courier New"),
        level(0, "decimal", "%1.", ""),
    );
    let styles = format!(
        r#"<w:styles xmlns:w="{W}"><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style><w:style w:type="paragraph" w:styleId="ListParagraph"><w:name w:val="List Paragraph"/><w:basedOn w:val="Normal"/><w:pPr><w:ind w:left="720"/><w:contextualSpacing/></w:pPr></w:style></w:styles>"#
    );
    let document = format!(
        r#"<w:document xmlns:w="{W}"><w:body>{body}<w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/></w:sectPr></w:body></w:document>"#
    );
    let rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let parts = [
        (
            "[Content_Types].xml",
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#.to_string(),
        ),
        (
            "_rels/.rels",
            format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{rel}/officeDocument" Target="word/document.xml"/></Relationships>"#),
        ),
        (
            "word/_rels/document.xml.rels",
            format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{rel}/styles" Target="styles.xml"/><Relationship Id="rId2" Type="{rel}/numbering" Target="numbering.xml"/></Relationships>"#),
        ),
        ("word/document.xml", document),
        ("word/styles.xml", styles),
        ("word/numbering.xml", numbering),
    ];
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, data) in parts {
        zip.start_file(name, options).unwrap();
        zip.write_all(data.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// Every text element on page 1: its text and its left edge, in points from the page's left.
fn texts(pdf: &[u8]) -> Vec<(String, f64)> {
    let document = Document::open(pdf, FormatId::Pdf).unwrap();
    let pages = document.pdf_canvas_pages().unwrap();
    pages[0]
        .elements
        .iter()
        .filter_map(|element| element.text.clone().map(|text| (text, element.bounds.left)))
        .collect()
}

fn left_of(texts: &[(String, f64)], wanted: &str) -> f64 {
    texts
        .iter()
        .filter(|(text, _)| text.contains(wanted))
        .map(|(_, left)| *left)
        .fold(f64::INFINITY, f64::min)
}

#[test]
fn each_level_is_indented_by_its_own_level_and_its_marker_hangs_before_it() {
    let body = [item(0, 1, "Alpha", ""), item(1, 1, "Bravo", ""), item(2, 1, "Charlie", ""), item(0, 2, "Delta", "")].concat();
    let pdf = office::to_pdf(&list_docx(&body), fonts()).unwrap().bytes;
    let texts = texts(&pdf);
    let margin = 72.0;
    let (alpha, bravo, charlie, delta) = (left_of(&texts, "Alpha"), left_of(&texts, "Bravo"), left_of(&texts, "Charlie"), left_of(&texts, "Delta"));
    // Level 0 at 36 pt, level 1 at 72, level 2 at 108: List Paragraph's own
    // 36 pt does not flatten the deeper levels to it.
    assert!((alpha - (margin + 36.0)).abs() < 1.5, "level 0 text at {alpha}");
    assert!((bravo - (margin + 72.0)).abs() < 1.5, "level 1 text at {bravo}");
    assert!((charlie - (margin + 108.0)).abs() < 1.5, "level 2 text at {charlie}");
    assert!((delta - (margin + 36.0)).abs() < 1.5, "a numbered item at {delta}");
    // The markers sit in the hanging 18 pt before their text, not on it.
    let markers: Vec<&(String, f64)> = texts.iter().filter(|(text, _)| ["\u{2022}", "\u{25aa}", "o", "1."].iter().any(|m| text.trim() == *m || text.starts_with(m) && text.len() <= 4)).collect();
    assert!(!markers.is_empty(), "no marker found among {texts:?}");
    for (text, left) in &texts {
        if text.contains("Alpha") || text.contains("Bravo") || text.contains("Charlie") || text.contains("Delta") {
            continue;
        }
        assert!(
            [alpha - 18.0, bravo - 18.0, charlie - 18.0].iter().any(|start| (left - start).abs() < 1.5),
            "a marker {text:?} at {left}, not in a hanging indent"
        );
    }
}

#[test]
fn the_paragraphs_own_indent_still_wins_over_its_level() {
    let body = item(0, 1, "Echo", r#"<w:ind w:left="2880" w:hanging="360"/>"#);
    let pdf = office::to_pdf(&list_docx(&body), fonts()).unwrap().bytes;
    let echo = left_of(&texts(&pdf), "Echo");
    assert!((echo - (72.0 + 144.0)).abs() < 1.5, "direct indent ignored: text at {echo}");
}

#[test]
fn words_symbol_bullets_become_the_bullets_they_look_like() {
    assert_eq!(unicode_bullets("\u{f0b7} ", Some(SymbolFont::Symbol)), "\u{2022} ");
    assert_eq!(unicode_bullets("\u{f0b7}", None), "\u{2022}");
    assert_eq!(unicode_bullets("\u{f0a7} ", Some(SymbolFont::Wingdings)), "\u{25aa} ");
    assert_eq!(unicode_bullets("\u{f0d8}", Some(SymbolFont::Wingdings)), "\u{27a2}");
    assert_eq!(unicode_bullets("\u{f0fc}", Some(SymbolFont::Wingdings)), "\u{2714}");
    assert_eq!(unicode_bullets("q", Some(SymbolFont::Wingdings)), "\u{2751}");
    assert_eq!(unicode_bullets("\u{b7}", Some(SymbolFont::Symbol)), "\u{2022}");
    // Courier New's "o", a number, an unknown private-use code.
    assert_eq!(unicode_bullets("o ", None), "o ");
    assert_eq!(unicode_bullets("3.", None), "3.");
    assert_eq!(unicode_bullets("\u{f034}", None), "\u{2022}");
    assert_eq!(SymbolFont::named("Wingdings 2"), Some(SymbolFont::Wingdings));
    assert_eq!(SymbolFont::named("Calibri"), None);
}

// ---------------------------------------------------------------------------
// Telling the formats apart

fn with_types(types: &str, main_target: &str) -> Vec<u8> {
    let rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let parts = [
        ("[Content_Types].xml", types.to_string()),
        (
            "_rels/.rels",
            format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="R1" Type="{rel}/officeDocument" Target="{main_target}"/></Relationships>"#),
        ),
        ("word/document.xml", format!(r#"<w:document xmlns:w="{W}"><w:body><w:p><w:r><w:t>Hello</w:t></w:r></w:p></w:body></w:document>"#)),
    ];
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, data) in parts {
        zip.start_file(name, options).unwrap();
        zip.write_all(data.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

#[test]
fn a_main_part_typed_by_its_extension_is_still_a_word_document() {
    // As .NET's packaging library writes it: no Override for the main part.
    let types = r#"<?xml version="1.0" encoding="utf-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml" /><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml" /></Types>"#;
    let file = with_types(types, "/word/document.xml");
    assert_eq!(office::detect(&file), Some(office::OfficeFormat::Word));
    let pdf = office::to_pdf(&file, fonts()).unwrap().bytes;
    assert!(texts(&pdf).iter().any(|(text, _)| text.contains("Hello")));
}

#[test]
fn macro_enabled_documents_are_recognised() {
    let typed = |content_type: &str| {
        format!(
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/word/document.xml" ContentType="{content_type}"/></Types>"#
        )
    };
    let docm = with_types(&typed("application/vnd.ms-word.document.macroEnabled.main+xml"), "word/document.xml");
    assert_eq!(office::detect(&docm), Some(office::OfficeFormat::Word));
    let pptm = with_types(&typed("application/vnd.ms-powerpoint.presentation.macroEnabled.main+xml"), "word/document.xml");
    assert_eq!(office::detect(&pptm), Some(office::OfficeFormat::PowerPoint));
}

#[test]
fn a_password_protected_document_says_so() {
    // The start of a compound file, and a directory entry naming the stream.
    let mut file = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    file.resize(512, 0);
    file.extend("EncryptedPackage".encode_utf16().flat_map(u16::to_le_bytes));
    file.resize(2048, 0);
    let error = office::to_pdf(&file, fonts()).unwrap_err().to_string();
    assert!(error.contains("protected with a password"), "{error}");
}

// ---------------------------------------------------------------------------
// Links

fn linked_docx() -> Vec<u8> {
    let rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let document = format!(
        r#"<w:document xmlns:w="{W}" xmlns:r="{rel}"><w:body><w:p><w:r><w:t xml:space="preserve">Visit </w:t></w:r><w:hyperlink r:id="rIdWeb"><w:r><w:t>our site</w:t></w:r></w:hyperlink><w:r><w:t xml:space="preserve">, </w:t></w:r><w:hyperlink r:id="rIdFile"><w:r><w:t>a file</w:t></w:r></w:hyperlink><w:r><w:t xml:space="preserve"> or </w:t></w:r><w:hyperlink w:anchor="top"><w:r><w:t>the top</w:t></w:r></w:hyperlink><w:r><w:t>.</w:t></w:r></w:p></w:body></w:document>"#
    );
    let parts = [
        (
            "[Content_Types].xml",
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#.to_string(),
        ),
        (
            "_rels/.rels",
            format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{rel}/officeDocument" Target="word/document.xml"/></Relationships>"#),
        ),
        (
            "word/_rels/document.xml.rels",
            format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rIdWeb" Type="{rel}/hyperlink" Target="https://tensoractivity.com/onepdf/?q=Ọlá (1)" TargetMode="External"/><Relationship Id="rIdFile" Type="{rel}/hyperlink" Target="file:///C:/secret.doc" TargetMode="External"/></Relationships>"#),
        ),
        ("word/document.xml", document),
    ];
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, data) in parts {
        zip.start_file(name, options).unwrap();
        zip.write_all(data.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

#[test]
fn a_hyperlink_becomes_a_link_a_reader_can_follow() {
    use one_pdf::codec::pdf::document::PdfDocument;
    use one_pdf::codec::pdf::object::Object;
    use one_pdf::codec::pdf::page::pages;

    let pdf = office::to_pdf(&linked_docx(), fonts()).unwrap().bytes;
    let text: String = texts(&pdf).into_iter().map(|(text, _)| text).collect::<Vec<_>>().join(" ");
    assert!(text.contains("our site") && text.contains("the top"), "{text}");

    let document = PdfDocument::parse(&pdf).unwrap();
    let page = &pages(&document)[0];
    let annotations: Vec<_> = page
        .dict
        .get("Annots")
        .and_then(|annots| document.resolve(annots).as_array())
        .unwrap_or(&[])
        .iter()
        .filter_map(|annotation| document.resolve(annotation).as_dict().cloned())
        .collect();
    // The web address only: a file on the author's machine and a bookmark
    // inside the document are not links a PDF reader may follow.
    assert_eq!(annotations.len(), 1, "{annotations:?}");
    let link = &annotations[0];
    assert_eq!(link.get("Subtype").and_then(Object::as_name), Some("Link"));
    let action = document.resolve(link.get("A").unwrap()).as_dict().unwrap();
    let Some(Object::String(uri, _)) = action.get("URI") else { panic!("no URI") };
    // Seven-bit ASCII, the non-ASCII name and the space percent-encoded.
    assert_eq!(String::from_utf8_lossy(uri), "https://tensoractivity.com/onepdf/?q=%E1%BB%8Cl%C3%A1%20(1)");
    let Some(Object::Array(rect)) = link.get("Rect") else { panic!("no Rect") };
    let numbers: Vec<f64> = rect.iter().filter_map(|n| n.as_f64()).collect();
    assert!(numbers[2] > numbers[0] + 10.0 && numbers[3] > numbers[1] + 5.0, "a link too small to press: {numbers:?}");
}

#[test]
fn a_lists_numbers_do_not_take_the_spaces_and_digits_out_of_the_text() {
    // A numbered list, then words and a number. The numbers' glyphs (and the
    // space after each) used to be the first the font met, with no text of
    // their own, and every later space and digit read back as nothing:
    // "Hiretwopeople", "₦,50,000".
    let body = [
        item(0, 2, "Hire two people", ""),
        item(0, 2, "Open the Lagos office", ""),
        r#"<w:p><w:r><w:t>Total 1,250,000 naira</w:t></w:r></w:p>"#.to_string(),
    ]
    .concat();
    let pdf = office::to_pdf(&list_docx(&body), fonts()).unwrap().bytes;
    let document = Document::open(&pdf, FormatId::Pdf).unwrap();
    let text = document.pdf_canvas_pages().unwrap()[0].text().to_string();
    let squashed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(squashed.contains("Hire two people"), "{text:?}");
    assert!(squashed.contains("Open the Lagos office"), "{text:?}");
    assert!(squashed.contains("Total 1,250,000 naira"), "{text:?}");
    // And the numbers themselves read as what they are.
    assert!(squashed.contains("1. Hire two people") || squashed.contains("1.Hire two people"), "{text:?}");
    assert!(squashed.contains("2."), "{text:?}");
}
