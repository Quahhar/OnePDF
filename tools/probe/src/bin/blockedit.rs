//! Drive a real edit the way the app now does: find the paragraph, rewrite it,
//! save, reopen, and draw the page before and after.

use std::future::Future;
use std::task::{Context, Poll, Waker};
use std::time::Instant;

use one_pdf::api::document::{encode_document, open_document, TitanFormat};
use one_pdf::api::pdf_canvas::{
    move_pdf_canvas_text_block, pdf_canvas_text_blocks, render_pdf_page_png,
    replace_pdf_canvas_text_block, TitanPdfCanvasBounds,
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

fn png(bytes: &[u8], out: &str) {
    match block_on(render_pdf_page_png(bytes.to_vec(), 0, 2.0)) {
        Ok(image) => {
            std::fs::write(out, image).unwrap();
            println!("   wrote {out}");
        }
        Err(error) => println!("   render FAILED: {error}"),
    }
}

fn main() {
    let path = std::env::args().nth(1).expect("usage: blockedit <file.pdf>");
    let out_dir = std::env::args().nth(2).unwrap_or_else(|| ".".to_string());
    let source = std::fs::read(&path).unwrap();
    let id = open_document(source.clone(), TitanFormat::Pdf, None).unwrap();

    let blocks = pdf_canvas_text_blocks(id, 0).unwrap();
    println!("{} blocks on page 1", blocks.len());
    for block in &blocks {
        println!(
            "  [{:>4}] {:>7.1}pt {:?} refusal={:?} {:?}",
            block.id,
            block.font_size,
            block.alignment,
            block.refusal,
            block.text.chars().take(52).collect::<String>()
        );
    }
    png(&source, &format!("{out_dir}/before.png"));

    // 1. Rewrite the longest paragraph: the one that took 205 runs to draw.
    let target = blocks
        .iter()
        .max_by_key(|block| block.text.len())
        .expect("a paragraph");
    println!(
        "\n== rewriting block {} ({} runs, {} chars)",
        target.id,
        target.element_ids.len(),
        target.text.len()
    );
    let start = Instant::now();
    let outcome = replace_pdf_canvas_text_block(
        id,
        target.element_ids.clone(),
        "This paragraph was rewritten by OnePDF. It is longer than the line it \
         replaced, so the words after it have to move down and the frame has to \
         re-wrap them rather than letting the text run off the edge of the page."
            .to_string(),
    );
    match &outcome {
        Ok(_) => println!("   replaced in {} ms", start.elapsed().as_millis()),
        Err(error) => println!("   REFUSED: {error}"),
    }

    // 2. Retype a short, centred line.
    let blocks = pdf_canvas_text_blocks(id, 0).unwrap();
    if let Some(short) = blocks
        .iter()
        .filter(|block| block.refusal.is_none() && block.lines.len() == 1)
        .min_by_key(|block| block.text.len())
    {
        println!(
            "\n== retyping short block {} {:?} -> \"Reversed\"",
            short.id, short.text
        );
        let start = Instant::now();
        match replace_pdf_canvas_text_block(id, short.element_ids.clone(), "Reversed".to_string()) {
            Ok(_) => println!("   replaced in {} ms", start.elapsed().as_millis()),
            Err(error) => println!("   REFUSED: {error}"),
        }
    }

    // 3. Narrow a paragraph's frame, which should re-wrap it.
    let blocks = pdf_canvas_text_blocks(id, 0).unwrap();
    if let Some(wide) = blocks
        .iter()
        .filter(|block| block.refusal.is_none())
        .max_by_key(|block| block.bounds.width as i64)
    {
        let bounds = TitanPdfCanvasBounds {
            left: wide.bounds.left,
            top: wide.bounds.top,
            width: wide.bounds.width * 0.6,
            height: wide.bounds.height,
        };
        println!(
            "\n== narrowing block {} from {:.0}pt to {:.0}pt ({} lines now)",
            wide.id,
            wide.bounds.width,
            bounds.width,
            wide.lines.len()
        );
        match move_pdf_canvas_text_block(id, wide.element_ids.clone(), bounds) {
            Ok(_) => {
                let after = pdf_canvas_text_blocks(id, 0).unwrap();
                let lines = after
                    .iter()
                    .find(|block| block.bounds.top == wide.bounds.top)
                    .map(|block| block.lines.len());
                println!("   re-wrapped to {lines:?} lines");
            }
            Err(error) => println!("   REFUSED: {error}"),
        }
    }

    let start = Instant::now();
    let encoded = encode_document(id).unwrap();
    println!(
        "\nencoded in {} ms, {} KB",
        start.elapsed().as_millis(),
        encoded.bytes.len() / 1024
    );
    std::fs::write(format!("{out_dir}/edited.pdf"), &encoded.bytes).unwrap();
    png(&encoded.bytes, &format!("{out_dir}/after.png"));

    // Reopen the saved bytes: what the user gets when they open the file again.
    let reopened = open_document(encoded.bytes.clone(), TitanFormat::Pdf, None).unwrap();
    let blocks = pdf_canvas_text_blocks(reopened, 0).unwrap();
    println!("\n{} blocks after reopening:", blocks.len());
    for block in &blocks {
        println!(
            "  [{:>4}] {} lines {:?}",
            block.id,
            block.lines.len(),
            block.text.chars().take(52).collect::<String>()
        );
    }
}
