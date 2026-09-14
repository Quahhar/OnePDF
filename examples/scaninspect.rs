//! List what a page holds, as the canvas reads it, and draw the page.
//!
//! For every text and image object: its origin (from the file, recognised, or
//! added), what it says, where it is, its size and font, and whether it is
//! invisible. Then the paragraph blocks the editor would offer. Written to find
//! what a save put on a scanned page when a retyped word came out wrong.
//!
//! Usage: `scaninspect <file.pdf> <out.png> [page]`

use std::future::Future;
use std::task::{Context, Poll, Waker};

use one_pdf::api::pdf_canvas::render_pdf_page_png;
use one_pdf::codec::pdf::canvas::PdfCanvasElementKind;
use one_pdf::codec::FormatId;
use one_pdf::core::document::Document;

fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(value) = future.as_mut().poll(&mut cx) {
            return value;
        }
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args
        .next()
        .expect("usage: scaninspect <file.pdf> <out.png> [page]");
    let out = args
        .next()
        .expect("usage: scaninspect <file.pdf> <out.png> [page]");
    let page_index: u32 = args
        .next()
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    let bytes = std::fs::read(&path).unwrap();
    let document = Document::open(&bytes, FormatId::Pdf).expect("open");
    let page = document.pdf_canvas_page(page_index).expect("page");
    println!(
        "page {} x {} pt, mode {:?}, {} objects",
        page.width,
        page.height,
        page.mode,
        page.elements.len()
    );
    for element in &page.elements {
        if !matches!(
            element.kind,
            PdfCanvasElementKind::Text
                | PdfCanvasElementKind::OcrText
                | PdfCanvasElementKind::Image
        ) {
            continue;
        }
        let b = element.bounds;
        println!(
            "[{:>4}] {:?}/{:?} at {:>6.1},{:>6.1} {:>6.1}x{:<5.1} size {:>5.2?} font {:?} inv {} z {} block {:?} line {:?} word {:?} color {:?} resource {:?} {:?}",
            element.id,
            element.kind,
            element.origin,
            b.left,
            b.top,
            b.width,
            b.height,
            element.font_size,
            element.font_name,
            element.invisible,
            element.z_index,
            element.block_index,
            element.line_index,
            element.word_index,
            element.color.map(|c| (
                (c.red * 255.0).round() as u8,
                (c.green * 255.0).round() as u8,
                (c.blue * 255.0).round() as u8
            )),
            element.resource_name,
            element.text,
        );
    }
    println!("\n== blocks");
    for block in document.pdf_text_blocks(page_index).expect("blocks") {
        println!(
            "  [{:>4}] at {:>6.1},{:>6.1} {:>6.1}x{:<5.1} {}L size {:.2} {:?} refusal {:?} {:?}",
            block.id,
            block.bounds.left,
            block.bounds.top,
            block.bounds.width,
            block.bounds.height,
            block.lines.len(),
            block.font_size,
            block.alignment,
            block.refusal,
            block.text
        );
    }
    match block_on(render_pdf_page_png(bytes, page_index, 2.0)) {
        Ok(png) => std::fs::write(&out, png).unwrap(),
        Err(error) => println!("render failed: {error}"),
    }
}
