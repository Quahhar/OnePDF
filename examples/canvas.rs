//! What a page offers an editor: the paragraphs it can move or retype, and
//! every element on it by kind.
//!
//! One line per block, where it is, whether it can be edited or moved, and
//! why not when it cannot, then a tally of the page's elements, so a page
//! that looks like text but is a picture says so.
//!
//! Usage: `canvas <file.pdf> [page] [move <block-id> <dx> <dy>]`
//!
//! `move` carries one block by `dx`,`dy` points and prints the page's blocks
//! before and after, so a move that regroups the page, or does nothing, shows
//! up as itself rather than as a UI mystery. Page numbers count from 1.

use std::collections::BTreeMap;

use one_pdf::api::document::{open_document, TitanFormat};
use one_pdf::api::pdf_canvas::{
    move_pdf_canvas_text_block, pdf_canvas_elements_in, pdf_canvas_page, pdf_canvas_page_count,
    pdf_canvas_text_blocks, TitanPdfCanvasBounds, TitanPdfTextBlock,
};

fn show(block: &TitanPdfTextBlock) -> String {
    let text: String = block.text.chars().take(44).collect();
    format!(
        "[{:>4}] at {:>6.1},{:>6.1} {:>6.1}x{:<6.1} {:>4.1}pt {}L {text:?}{}",
        block.id,
        block.bounds.left,
        block.bounds.top,
        block.bounds.width,
        block.bounds.height,
        block.font_size,
        block.lines.len(),
        block
            .refusal
            .as_deref()
            .map_or(String::new(), |why| format!("  REFUSED: {why}")),
    )
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("usage: canvas <file.pdf> [page]");
    let rest: Vec<String> = args.collect();
    let only: Option<u32> = rest
        .first()
        .filter(|value| value.parse::<u32>().is_ok())
        .map(|value| value.parse::<u32>().unwrap() - 1);
    let carry = rest.iter().position(|value| value == "move").map(|at| {
        (
            rest[at + 1].parse::<u32>().expect("block id"),
            rest[at + 2].parse::<f64>().expect("dx"),
            rest[at + 3].parse::<f64>().expect("dy"),
        )
    });
    let bytes = std::fs::read(&path).unwrap();
    let handle = open_document(bytes, TitanFormat::Pdf, None).expect("open");
    let pages = pdf_canvas_page_count(handle).expect("page count");
    println!("{path}: {pages} page(s)");

    for index in 0..pages {
        if only.is_some_and(|wanted| wanted != index) {
            continue;
        }
        let page = pdf_canvas_page(handle, index).expect("page");
        println!("\n=== page {}: {:.0} x {:.0} pt", index + 1, page.width, page.height);

        let whole = TitanPdfCanvasBounds {
            left: 0.0,
            top: 0.0,
            width: page.width,
            height: page.height,
        };
        let elements = pdf_canvas_elements_in(handle, index, whole, 0, 20_000).expect("elements");
        let mut tally: BTreeMap<String, usize> = BTreeMap::new();
        for element in &elements {
            *tally.entry(format!("{:?}", element.kind)).or_default() += 1;
        }
        println!("  elements: {}",
            tally.iter().map(|(kind, count)| format!("{kind} x{count}")).collect::<Vec<_>>().join(", "));
        for element in &elements {
            if format!("{:?}", element.kind) != "Image" {
                continue;
            }
            println!(
                "  image [{}] at {:>6.1},{:>6.1} {:>6.1}x{:<6.1} locked={}",
                element.id,
                element.bounds.left,
                element.bounds.top,
                element.bounds.width,
                element.bounds.height,
                element.locked,
            );
        }

        let blocks = pdf_canvas_text_blocks(handle, index).expect("blocks");
        let movable = blocks.iter().filter(|block| block.refusal.is_none()).count();
        println!("  blocks: {} ({movable} editable and movable)", blocks.len());

        if let Some((wanted, dx, dy)) = carry {
            let block = blocks
                .iter()
                .find(|block| block.id == wanted)
                .expect("no block with that id on this page");
            println!("
  carrying {dx},{dy}:
    before {}", show(block));
            let to = TitanPdfCanvasBounds {
                left: block.bounds.left + dx,
                top: block.bounds.top + dy,
                width: block.bounds.width,
                height: block.bounds.height,
            };
            match move_pdf_canvas_text_block(handle, block.element_ids.clone(), to) {
                Err(why) => println!("    REFUSED: {why}"),
                Ok(_) => {
                    let after = pdf_canvas_text_blocks(handle, index).expect("blocks after");
                    println!("    blocks after: {} (was {})", after.len(), blocks.len());
                    // Whatever now holds the text that was carried.
                    let start: String = block.text.chars().take(24).collect();
                    for block in after.iter().filter(|block| block.text.starts_with(&start)) {
                        println!("    after  {}", show(block));
                    }
                }
            }
            continue;
        }
        for block in &blocks {
            println!("    {}", show(block));
        }
    }
}
