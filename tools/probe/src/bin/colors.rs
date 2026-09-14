//! What style does the block detector actually recover? Colour first: a
//! paragraph rewritten in the wrong colour is a paragraph the page rejects.

use one_pdf::api::document::{open_document, TitanFormat};
use one_pdf::api::pdf_canvas::{pdf_canvas_page, pdf_canvas_text_blocks};

fn main() {
    let path = std::env::args().nth(1).expect("usage: colors <file.pdf>");
    let source = std::fs::read(&path).unwrap();
    let id = open_document(source, TitanFormat::Pdf, None).unwrap();

    println!("== blocks");
    for block in pdf_canvas_text_blocks(id, 0).unwrap() {
        println!(
            "  [{:>4}] color={:?} font={:?} size={:.1} bold={} italic={} serif={} mono={} {:?}",
            block.id,
            block.color.map(|c| (c.red, c.green, c.blue)),
            block.font_name,
            block.font_size,
            block.bold,
            block.italic,
            block.serif,
            block.monospace,
            block.text.chars().take(34).collect::<String>()
        );
    }

    println!("\n== the runs underneath (first 14 text elements)");
    let page = pdf_canvas_page(id, 0).unwrap();
    let mut shown = 0;
    for element in &page.elements {
        let Some(text) = &element.text else { continue };
        if text.trim().is_empty() {
            continue;
        }
        println!(
            "  [{:>4}] color={:?} font={:?} size={:?} {:?}",
            element.id,
            element.color.map(|c| (c.red, c.green, c.blue)),
            element.font_name,
            element.font_size,
            text.chars().take(28).collect::<String>()
        );
        shown += 1;
        if shown == 14 {
            break;
        }
    }
}
