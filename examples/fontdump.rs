//! Show what a saved PDF says about its embedded CID fonts.
//!
//! For each Type0 font: its descendant's subtype, `/CIDToGIDMap`, `/W`, and the
//! font program's kind, size, tables and glyph count. Then every content stream
//! that selects one of those fonts, decoded, so the codes and the operators
//! around them can be read.
//!
//! Usage: `fontdump <file.pdf>`

use one_pdf::codec::pdf::document::PdfDocument;
use one_pdf::codec::pdf::object::{Dictionary, Object};

fn dict<'a>(document: &'a PdfDocument, object: &'a Object) -> Option<&'a Dictionary> {
    document.resolve(object).as_dict()
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*data.get(at)?, *data.get(at + 1)?]))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

/// The table tags of a font program, and `maxp.numGlyphs`.
fn tables(program: &[u8]) -> (Vec<String>, Option<u16>) {
    let count = u16_at(program, 4).unwrap_or(0) as usize;
    let mut tags = Vec::new();
    let mut glyphs = None;
    for index in 0..count {
        let record = 12 + index * 16;
        let Some(tag) = program.get(record..record + 4) else {
            break;
        };
        let tag = String::from_utf8_lossy(tag).into_owned();
        if tag == "maxp" {
            glyphs =
                u32_at(program, record + 8).and_then(|offset| u16_at(program, offset as usize + 4));
        }
        tags.push(tag);
    }
    (tags, glyphs)
}

fn main() {
    let path = std::env::args().nth(1).expect("usage: fontdump <file.pdf>");
    let bytes = std::fs::read(&path).unwrap();
    let document = PdfDocument::parse(&bytes).expect("parse");

    for (id, object) in document.objects() {
        let Some(font) = object.as_dict() else {
            continue;
        };
        if font.get("Subtype").and_then(Object::as_name) != Some("Type0") {
            continue;
        }
        let base = font
            .get("BaseFont")
            .and_then(Object::as_name)
            .unwrap_or("?");
        println!("\n== Type0 {base} (object {})", id.0);
        println!(
            "  Encoding {:?}, ToUnicode {:?}",
            font.get("Encoding"),
            font.get("ToUnicode")
        );
        let Some(descendant) = font
            .get("DescendantFonts")
            .and_then(|value| document.resolve(value).as_array())
            .and_then(|array| array.first())
            .and_then(|value| dict(&document, value))
        else {
            println!("  no descendant");
            continue;
        };
        println!(
            "  descendant {:?}, CIDToGIDMap {:?}, DW {:?}",
            descendant.get("Subtype").and_then(Object::as_name),
            descendant.get("CIDToGIDMap"),
            descendant.get("DW")
        );
        println!("  W {:?}", descendant.get("W"));
        let Some(descriptor) = descendant
            .get("FontDescriptor")
            .and_then(|value| dict(&document, value))
        else {
            println!("  no descriptor");
            continue;
        };
        println!(
            "  descriptor FontName {:?}, Flags {:?}, keys {:?}",
            descriptor.get("FontName"),
            descriptor.get("Flags"),
            ["FontFile", "FontFile2", "FontFile3"]
                .into_iter()
                .filter(|key| descriptor.contains(key))
                .collect::<Vec<_>>()
        );
        for key in ["FontFile", "FontFile2", "FontFile3"] {
            let Some(reference) = descriptor.get(key) else {
                continue;
            };
            let stream = document.resolve(reference);
            let subtype = stream
                .as_stream()
                .and_then(|s| s.dict.get("Subtype").and_then(Object::as_name));
            match document.stream_data(stream) {
                Some(data) => {
                    let (tags, glyphs) = tables(&data);
                    println!(
                        "  {key} subtype {subtype:?}: {} bytes, magic {:02X?}, {glyphs:?} glyphs, tables {tags:?}",
                        data.len(),
                        &data[..4.min(data.len())]
                    );
                }
                None => println!("  {key}: stream does not decode"),
            }
        }
    }

    println!("\n== content drawing with fallback fonts");
    for (id, object) in document.objects() {
        if object.as_stream().is_none() {
            continue;
        }
        let Some(data) = document.stream_data(object) else {
            continue;
        };
        let text = String::from_utf8_lossy(&data);
        if !text.contains("TitanUnicode") {
            continue;
        }
        println!("-- stream object {}", id.0);
        let mut near = 0;
        for line in text.lines() {
            if line.contains("TitanUnicode") {
                near = 6;
            }
            if near > 0 {
                println!("   {line}");
                near -= 1;
            }
        }
    }
}
