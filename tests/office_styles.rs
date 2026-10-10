//! Word paragraph styles set as PDF: a paragraph in Heading 1 takes the
//! style's size and spacing from `styles.xml`.
//!
//! Until 2026-10-10 the body reader never read `w:pStyle`, so every heading of
//! every converted Word file, the writer's "Create PDF" included, came out as
//! body text.

use std::io::{Cursor, Write};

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

/// The shape the writer makes (`OnePDFWeb/web/src/app/writer/docx.ts`): an
/// 11 pt default and Heading 1 at 20 pt, bold, with space above and below.
fn styled_docx() -> Vec<u8> {
    let styles = format!(
        r#"<w:styles xmlns:w="{W}"><w:docDefaults><w:rPrDefault><w:rPr><w:sz w:val="22"/></w:rPr></w:rPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:pPr><w:keepNext/><w:spacing w:before="240" w:after="120"/></w:pPr><w:rPr><w:b/><w:sz w:val="40"/></w:rPr></w:style></w:styles>"#
    );
    let document = format!(
        r#"<w:document xmlns:w="{W}"><w:body><w:p><w:r><w:t>Opening</w:t></w:r></w:p><w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Summary</w:t></w:r></w:p><w:p><w:r><w:t>Body</w:t></w:r></w:p><w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/></w:sectPr></w:body></w:document>"#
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
            format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{rel}/styles" Target="styles.xml"/></Relationships>"#),
        ),
        ("word/document.xml", document),
        ("word/styles.xml", styles),
    ];
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, data) in parts {
        zip.start_file(name, options).unwrap();
        zip.write_all(data.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// Each text element on page 1: its text, its size and its top.
fn texts(pdf: &[u8]) -> Vec<(String, f64, f64)> {
    let document = Document::open(pdf, FormatId::Pdf).unwrap();
    let pages = document.pdf_canvas_pages().unwrap();
    pages[0]
        .elements
        .iter()
        .filter_map(|element| {
            let text = element.text.clone()?;
            Some((text, element.font_size.unwrap_or(0.0), element.bounds.top))
        })
        .collect()
}

fn find<'a>(texts: &'a [(String, f64, f64)], wanted: &str) -> &'a (String, f64, f64) {
    texts.iter().find(|(text, _, _)| text.contains(wanted)).unwrap_or_else(|| panic!("no {wanted:?} in {texts:?}"))
}

#[test]
fn a_heading_takes_its_styles_size_and_space() {
    let pdf = office::to_pdf(&styled_docx(), fonts()).unwrap().bytes;
    let texts = texts(&pdf);
    let (_, opening, opening_top) = find(&texts, "Opening");
    let (_, summary, summary_top) = find(&texts, "Summary");
    let (_, body, _) = find(&texts, "Body");
    assert!((opening - 11.0).abs() < 0.1, "body text at {opening} pt");
    assert!((body - 11.0).abs() < 0.1, "the paragraph after the heading at {body} pt");
    assert!((summary - 20.0).abs() < 0.1, "Heading 1 at {summary} pt, not its style's 20");
    // The style's 12 pt before, on top of the line before it.
    let gap = (summary_top - opening_top).abs();
    assert!(gap > 11.0 * 1.15 + 12.0, "only {gap} pt from the line above the heading");
}
