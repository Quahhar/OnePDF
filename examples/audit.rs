//! Audit how faithfully paragraphs are rewritten on a real document.
//!
//! For every page: list the blocks the engine finds, then rewrite every
//! editable block with exactly the text it already has, save, reopen, and draw
//! each page before and after. A faithful rewrite changes nothing a reader can
//! see, so any difference between `before-pN.png` and `identity-pN.png` is a
//! defect — a substituted face, a lost colour or weight, a line that moved or
//! wrapped — and every refusal or regrouping is printed with the block's text.
//!
//! Usage: `audit <file.pdf> <outdir>`

use std::collections::HashMap;
use std::future::Future;
use std::task::{Context, Poll, Waker};
use std::time::Instant;

use one_pdf::api::document::{encode_document, open_document, TitanFormat};
use one_pdf::api::pdf_canvas::{
    pdf_canvas_page_count, pdf_canvas_text_blocks, render_pdf_page_png,
    replace_pdf_canvas_text_block, TitanPdfTextBlock,
};

fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(value) = future.as_mut().poll(&mut cx) {
            return value;
        }
    }
}

fn png(bytes: &[u8], page: u32, path: &str) {
    match block_on(render_pdf_page_png(bytes.to_vec(), page, 2.0)) {
        Ok(image) => std::fs::write(path, image).unwrap(),
        Err(error) => println!("   render of page {} FAILED: {error}", page + 1),
    }
}

fn describe(block: &TitanPdfTextBlock) -> String {
    let style = [
        (block.bold, "bold"),
        (block.italic, "italic"),
        (block.serif, "serif"),
        (block.monospace, "mono"),
    ]
    .iter()
    .filter(|(on, _)| *on)
    .map(|(_, name)| *name)
    .collect::<Vec<_>>()
    .join("+");
    let colour = block
        .color
        .as_ref()
        .map(|c| format!("{:.2},{:.2},{:.2}", c.red, c.green, c.blue))
        .unwrap_or_else(|| "-".to_string());
    let text: String = block.text.chars().take(56).collect();
    format!(
        "[{:>4}] at {:>5.1},{:>5.1} {:>5.1}x{:<5.1} {}L {:>4.1}pt {:?} {} col={} font={:?}{} {:?}",
        block.id,
        block.bounds.left,
        block.bounds.top,
        block.bounds.width,
        block.bounds.height,
        block.lines.len(),
        block.font_size,
        block.alignment,
        if style.is_empty() { "regular" } else { &style },
        colour,
        block.font_name,
        block
            .refusal
            .as_deref()
            .map(|reason| format!(" REFUSED({reason})"))
            .unwrap_or_default(),
        text,
    )
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("usage: audit <file.pdf> <outdir>");
    let out = args.next().unwrap_or_else(|| ".".to_string());
    std::fs::create_dir_all(&out).unwrap();
    let source = std::fs::read(&path).unwrap();
    let id = open_document(source.clone(), TitanFormat::Pdf, None).unwrap();
    let pages = pdf_canvas_page_count(id).unwrap();

    let mut original: HashMap<u32, Vec<TitanPdfTextBlock>> = HashMap::new();
    for page in 0..pages {
        png(&source, page, &format!("{out}/before-p{}.png", page + 1));
        let blocks = pdf_canvas_text_blocks(id, page).unwrap();
        println!("\n== page {}: {} blocks", page + 1, blocks.len());
        for block in &blocks {
            println!("  {}", describe(block));
        }
        original.insert(page, blocks);
    }

    // Rewrite every block with its own text. The ids come from the snapshot
    // taken before any edit: rewriting one block replaces only its own runs, so
    // every other block's ids should still name it. One that no longer does has
    // been regrouped by the edits around it, and that is reported, not skipped
    // silently.
    println!("\n== identity rewrite");
    let started = Instant::now();
    let mut rewritten = 0usize;
    for page in 0..pages {
        for block in &original[&page] {
            if block.refusal.is_some() {
                continue;
            }
            match replace_pdf_canvas_text_block(id, block.element_ids.clone(), block.text.clone()) {
                Ok(_) => rewritten += 1,
                Err(error) => println!(
                    "  page {} [{:>4}] {:?}: {error}",
                    page + 1,
                    block.id,
                    block.text.chars().take(40).collect::<String>()
                ),
            }
        }
    }
    println!(
        "  {rewritten} blocks rewritten in {} ms",
        started.elapsed().as_millis()
    );

    let started = Instant::now();
    let encoded = encode_document(id).unwrap();
    println!(
        "  encoded in {} ms, {} KB",
        started.elapsed().as_millis(),
        encoded.bytes.len() / 1024
    );
    std::fs::write(format!("{out}/identity.pdf"), &encoded.bytes).unwrap();

    let reopened = open_document(encoded.bytes.clone(), TitanFormat::Pdf, None).unwrap();
    for page in 0..pages {
        png(
            &encoded.bytes,
            page,
            &format!("{out}/identity-p{}.png", page + 1),
        );
        let after = pdf_canvas_text_blocks(reopened, page).unwrap();
        let before = &original[&page];
        println!(
            "\n== page {} after save and reopen: {} blocks (was {})",
            page + 1,
            after.len(),
            before.len()
        );
        // Text that no longer comes back as a block of its own, or comes back
        // different, is where to look first.
        for block in before {
            if !after.iter().any(|other| other.text == block.text) {
                println!("  LOST OR CHANGED: {}", describe(block));
            }
        }
        for block in &after {
            if !before.iter().any(|other| other.text == block.text) {
                println!("  NEW: {}", describe(block));
            }
        }
    }
}
