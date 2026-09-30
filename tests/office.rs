//! Word, Excel and PowerPoint to and from PDF.
//!
//! Every file here is made by a real writer: `docx-rs`, `rust_xlsxwriter`,
//! or the engine's own exporters: converted, and read back by a real reader:
//! the engine's own PDF reading, `calamine`, the Word body reader. Nothing is
//! checked by looking at the bytes a converter happened to write.

use std::io::{Cursor, Read};

use calamine::{open_workbook_auto_from_rs, Data, Reader};
use docx_rs::{BreakType, Docx, Paragraph, Pic, Run, Table, TableCell, TableRow};
use one_pdf::codec::ooxml::docx_body::{parse_body, WordBlock};
use one_pdf::codec::pdf::embed::EmbeddedFont;
use one_pdf::codec::pdf::fontset::FontSet;
use one_pdf::codec::pdf::raster::{to_png, RenderedPage};
use one_pdf::codec::FormatId;
use one_pdf::core::document::Document;
use one_pdf::office::{self, OfficeFormat, PdfExport};

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

/// The fixture faces: a regular, a bold and an italic of one family.
fn fonts() -> FontSet {
    FontSet::only(
        ["titan-text.ttf", "titan-text-bold.ttf", "titan-text-italic.ttf"]
            .into_iter()
            .map(|name| EmbeddedFont::parse(fixture(name)).unwrap()),
    )
}

fn pdf_text(bytes: &[u8]) -> (usize, String) {
    let document = Document::open(bytes, FormatId::Pdf).expect("the converted PDF opens");
    let pages = document.pdf_canvas_pages().unwrap();
    let text = pages.iter().map(|page| page.text().to_string()).collect::<Vec<_>>().join("\n");
    (pages.len(), text)
}

fn squash(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut pixels = Vec::new();
    for y in 0..height {
        for x in 0..width {
            pixels.extend_from_slice(&[(x * 255 / width) as u8, (y * 255 / height) as u8, 160, 255]);
        }
    }
    to_png(&RenderedPage { width, height, pixels }).unwrap()
}

fn word_file() -> Vec<u8> {
    let cell = |text: &str| TableCell::new().add_paragraph(Paragraph::new().add_run(Run::new().add_text(text)));
    let docx = Docx::new()
        .add_paragraph(Paragraph::new().add_run(Run::new().add_text("Quarterly report").bold().size(48)))
        .add_paragraph(Paragraph::new().add_run(Run::new().add_text("Revenue grew in every region this quarter.")))
        .add_table(Table::new(vec![
            TableRow::new(vec![cell("Region"), cell("Sales")]),
            TableRow::new(vec![cell("North"), cell("1200")]),
        ]))
        .add_paragraph(Paragraph::new().add_run(Run::new().add_image(Pic::new_with_dimensions(png(40, 20), 40, 20))))
        .add_paragraph(Paragraph::new().add_run(Run::new().add_break(BreakType::Page)))
        .add_paragraph(Paragraph::new().add_run(Run::new().add_text("Second page").italic()));
    let mut out = Cursor::new(Vec::new());
    docx.build().pack(&mut out).unwrap();
    out.into_inner()
}

fn excel_file() -> Vec<u8> {
    let mut workbook = rust_xlsxwriter::Workbook::new();
    let sheet = workbook.add_worksheet();
    sheet.write_string(0, 0, "Item").unwrap();
    sheet.write_string(0, 1, "Amount").unwrap();
    sheet.write_string(1, 0, "Paper").unwrap();
    sheet.write_number(1, 1, 1234.5).unwrap();
    sheet.write_string(2, 0, "Ink").unwrap();
    sheet.write_number(2, 1, 42.0).unwrap();
    let date = rust_xlsxwriter::ExcelDateTime::from_ymd(2024, 1, 15).unwrap();
    let format = rust_xlsxwriter::Format::new().set_num_format("yyyy-mm-dd");
    sheet.write_datetime_with_format(3, 0, &date, &format).unwrap();
    workbook.save_to_buffer().unwrap()
}

fn markdown_pdf(markdown: &str) -> Vec<u8> {
    one_pdf::core::convert::convert(markdown.as_bytes(), FormatId::Markdown, FormatId::Pdf)
        .unwrap()
        .bytes
}

fn document_xml(docx: &[u8]) -> Vec<u8> {
    let mut archive = zip::ZipArchive::new(Cursor::new(docx)).unwrap();
    let mut file = archive.by_name("word/document.xml").unwrap();
    let mut xml = Vec::new();
    file.read_to_end(&mut xml).unwrap();
    xml
}

fn word_text(docx: &[u8]) -> String {
    let body = parse_body(&document_xml(docx)).unwrap();
    fn walk(blocks: &[WordBlock], out: &mut String) {
        for block in blocks {
            match block {
                WordBlock::Paragraph(paragraph) => {
                    out.push_str(&paragraph.text());
                    out.push('\n');
                }
                WordBlock::Table(table) => {
                    for row in &table.rows {
                        for cell in &row.cells {
                            walk(&cell.blocks, out);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = String::new();
    for section in &body.sections {
        walk(&section.blocks, &mut out);
    }
    out
}

#[test]
fn formats_are_told_apart_by_what_the_files_say() {
    assert_eq!(office::detect(&word_file()), Some(OfficeFormat::Word));
    assert_eq!(office::detect(&excel_file()), Some(OfficeFormat::Excel));
    assert_eq!(office::detect(b"%PDF-1.7"), None);
    assert_eq!(office::detect(b"PK\x03\x04 not really a zip"), None);
}

#[test]
fn a_word_document_becomes_its_pages() {
    let converted = office::to_pdf(&word_file(), fonts()).unwrap();
    let (pages, text) = pdf_text(&converted.bytes);
    assert_eq!(pages, 2, "the page break starts a second page");
    let text = squash(&text);
    for words in ["Quarterly report", "Revenue grew in every region this quarter.", "Region", "Sales", "North", "1200", "Second page"] {
        assert!(text.contains(words), "{words:?} is on the pages: {text}");
    }
}

#[test]
fn a_spreadsheet_prints_as_a_grid() {
    let converted = office::to_pdf(&excel_file(), fonts()).unwrap();
    let (_, text) = pdf_text(&converted.bytes);
    let text = squash(&text);
    for words in ["Item", "Amount", "Paper", "1234.5", "Ink", "42", "2024-01-15"] {
        assert!(text.contains(words), "{words:?} is printed: {text}");
    }
    assert!(!converted.notes.is_empty(), "what formatting was not carried is said");
}

#[test]
fn a_pdf_becomes_a_word_document_that_reads_back() {
    let pdf = markdown_pdf("# Annual summary\n\nThe board met **four** times.\n\nNext year the plan is to grow.\n");
    let document = Document::open(&pdf, FormatId::Pdf).unwrap();
    let converted = office::from_pdf(&document, PdfExport::Word).unwrap();
    assert_eq!(office::detect(&converted.bytes), Some(OfficeFormat::Word));
    let text = squash(&word_text(&converted.bytes));
    assert!(text.contains("Annual summary"), "{text}");
    assert!(text.contains("The board met four times."), "{text}");
    assert!(text.contains("Next year the plan is to grow."), "{text}");

    // And back again: the Word file converts to a PDF with the same words.
    let again = office::to_pdf(&converted.bytes, fonts()).unwrap();
    let (_, text) = pdf_text(&again.bytes);
    assert!(squash(&text).contains("The board met four times."), "{text}");
}

#[test]
fn bold_survives_into_word() {
    let pdf = markdown_pdf("Plain and **strong** words.\n");
    let document = Document::open(&pdf, FormatId::Pdf).unwrap();
    let converted = office::from_pdf(&document, PdfExport::Word).unwrap();
    let xml = String::from_utf8(document_xml(&converted.bytes)).unwrap();
    let strong = xml.find("strong").expect("the bold word is in the document");
    let run_start = xml[..strong].rfind("<w:r>").unwrap();
    assert!(xml[run_start..strong].contains("<w:b"), "the run holding the bold word is bold: {}", &xml[run_start..strong]);
}

#[test]
fn a_spreadsheet_round_trips_with_its_numbers() {
    let pdf = office::to_pdf(&excel_file(), fonts()).unwrap().bytes;
    let document = Document::open(&pdf, FormatId::Pdf).unwrap();
    let converted = office::from_pdf(&document, PdfExport::Excel).unwrap();
    assert_eq!(office::detect(&converted.bytes), Some(OfficeFormat::Excel));
    let mut workbook = open_workbook_auto_from_rs(Cursor::new(converted.bytes)).unwrap();
    let name = workbook.sheet_names()[0].clone();
    let range = workbook.worksheet_range(&name).unwrap();
    let cells: Vec<&Data> = range.used_cells().map(|(_, _, value)| value).collect();
    assert!(cells.iter().any(|value| **value == Data::Float(1234.5)), "1234.5 is a number again: {cells:?}");
    assert!(cells.iter().any(|value| **value == Data::String("Paper".to_string())), "{cells:?}");
    // The number sits in the column right of its label, as on the page.
    let paper = range.used_cells().find(|(_, _, value)| **value == Data::String("Paper".to_string())).unwrap();
    let amount = range.used_cells().find(|(_, _, value)| **value == Data::Float(1234.5)).unwrap();
    assert_eq!(paper.0, amount.0, "same row");
    assert!(amount.1 > paper.1, "a column to the right");
}

#[test]
fn a_pdf_becomes_slides_that_read_back() {
    let pdf = markdown_pdf("# Launch plan\n\nShip the beta in March.\n\n- Hire two engineers\n- Open the waitlist\n");
    let document = Document::open(&pdf, FormatId::Pdf).unwrap();
    let converted = office::from_pdf(&document, PdfExport::PowerPoint).unwrap();
    assert_eq!(office::detect(&converted.bytes), Some(OfficeFormat::PowerPoint));
    let again = office::to_pdf(&converted.bytes, fonts()).unwrap();
    let (pages, text) = pdf_text(&again.bytes);
    assert_eq!(pages, 1);
    let text = squash(&text);
    for words in ["Launch plan", "Ship the beta in March.", "Hire two engineers", "Open the waitlist"] {
        assert!(text.contains(words), "{words:?} is on the slide: {text}");
    }
}

#[test]
fn text_and_markdown_keep_the_reading_order_and_the_headings() {
    let pdf = markdown_pdf("# Findings\n\nFirst paragraph here.\n\nSecond paragraph here.\n");
    let document = Document::open(&pdf, FormatId::Pdf).unwrap();
    let text = String::from_utf8(office::from_pdf(&document, PdfExport::PlainText).unwrap().bytes).unwrap();
    let first = text.find("First paragraph").unwrap();
    let second = text.find("Second paragraph").unwrap();
    assert!(text.find("Findings").unwrap() < first && first < second, "{text}");
    let markdown = String::from_utf8(office::from_pdf(&document, PdfExport::Markdown).unwrap().bytes).unwrap();
    assert!(markdown.lines().any(|line| line.starts_with('#') && line.contains("Findings")), "{markdown}");
}

#[test]
fn an_old_binary_word_file_is_refused_with_what_to_do() {
    let mut compound = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    compound.resize(4096, 0);
    let error = office::to_pdf(&compound, fonts()).unwrap_err().to_string();
    assert!(error.contains(".docx"), "{error}");
}

/// LibreOffice's Word export regression corpus: 350 documents Word wrote.
/// Every one converts or is refused with a reason, never a panic, and the
/// page counts are compared with LibreOffice's own rendering of each.
#[test]
fn every_document_in_the_word_corpus_converts() {
    let corpus = fixture("docx-conformance/corpus.zip");
    let manifest = String::from_utf8(fixture("docx-conformance/manifest.tsv")).unwrap();
    let mut archive = zip::ZipArchive::new(Cursor::new(corpus)).unwrap();
    let mut converted = 0usize;
    let mut refused = Vec::new();
    let mut close = 0usize;
    let mut compared = 0usize;
    for line in manifest.lines().skip(1) {
        let fields: Vec<&str> = line.split('\t').collect();
        let (name, reference_pages) = (fields[0], fields[4].parse::<usize>().ok());
        let mut bytes = Vec::new();
        archive.by_name(&format!("source/{name}")).unwrap().read_to_end(&mut bytes).unwrap();
        let outcome = std::panic::catch_unwind(|| office::to_pdf(&bytes, fonts()));
        match outcome {
            Err(_) => panic!("{name} panicked"),
            Ok(Err(error)) => refused.push(format!("{name}: {error}")),
            Ok(Ok(result)) => {
                converted += 1;
                let (pages, _) = pdf_text(&result.bytes);
                if let Some(reference) = reference_pages {
                    compared += 1;
                    if pages.abs_diff(reference) <= 1 {
                        close += 1;
                    }
                }
            }
        }
    }
    eprintln!(
        "Word corpus: {converted} converted, {} refused; page count within one of LibreOffice's for {close} of {compared}",
        refused.len()
    );
    for reason in &refused {
        eprintln!("  refused {reason}");
    }
    assert!(converted >= 340, "nearly every document converts ({converted})");
}
