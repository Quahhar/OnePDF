//! Drive paragraph editing end to end against a real PDF: detect, rewrite,
//! re-detect, save, reopen, render.

use std::future::Future;
use std::task::{Context, Poll, Waker};
use std::time::Instant;

use one_pdf::api::pdf_canvas::render_pdf_page_png;
use one_pdf::codec::pdf::canvas::PdfCanvasBounds;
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

fn render(bytes: &[u8], name: &str, out: &std::path::Path) {
    let png = block_on(render_pdf_page_png(bytes.to_vec(), 0, 1.5)).expect("render");
    std::fs::write(out.join(name), png).expect("write png");
}

fn short(text: &str) -> String {
    let head: String = text.chars().take(70).collect();
    if text.chars().count() > 70 {
        format!("{head}…")
    } else {
        head
    }
}

fn main() {
    let path = std::env::args().nth(1).expect("usage: edit <file.pdf> <out dir>");
    let out = std::path::PathBuf::from(std::env::args().nth(2).expect("out dir"));
    std::fs::create_dir_all(&out).unwrap();
    let source = std::fs::read(&path).unwrap();
    render(&source, "page1_before.png", &out);

    let mut document = Document::open(&source, FormatId::Pdf).expect("open");
    let blocks = document.pdf_text_blocks(0).expect("blocks");

    // 1. The justified paragraph: change a word, add letters the subset lacks.
    let paragraph = blocks
        .iter()
        .max_by_key(|block| block.lines.len())
        .unwrap()
        .clone();
    println!(
        "paragraph #{}: {} lines, {} runs, {:?}, width {:.1}, font {:?} {:.1}pt serif={} bold={}",
        paragraph.id,
        paragraph.lines.len(),
        paragraph.element_ids.len(),
        paragraph.alignment,
        paragraph.bounds.width,
        paragraph.font_name,
        paragraph.font_size,
        paragraph.serif,
        paragraph.bold
    );
    let rewritten = format!(
        "EDITED BY ONEPDF. {} Quick brown fox jumps over the lazy wizard's kayak.",
        paragraph.text.replacen("Vestibulum", "Welcome", 1)
    );
    let start = Instant::now();
    let outcome = document
        .replace_pdf_text_block(paragraph.element_ids.clone(), rewritten.clone())
        .expect("replace paragraph");
    let mut faces: std::collections::BTreeMap<String, usize> = Default::default();
    for element in &outcome.elements {
        *faces
            .entry(element.font_name.clone().unwrap_or_else(|| "<embedded>".into()))
            .or_default() += 1;
    }
    println!(
        "  replaced in {} ms -> {} runs, faces {:?}",
        start.elapsed().as_millis(),
        outcome.elements.len(),
        faces
    );
    let after = document.pdf_text_blocks(0).unwrap();
    let edited = after
        .iter()
        .find(|block| block.text.starts_with("EDITED BY ONEPDF."))
        .expect("edited block found again");
    println!(
        "  re-detected: {} lines, width {:.1}, {:?}, text round-trips: {}",
        edited.lines.len(),
        edited.bounds.width,
        edited.alignment,
        edited.text == rewritten
    );
    if edited.text != rewritten {
        println!("    wanted: {}\n    got:    {}", short(&rewritten), short(&edited.text));
    }

    // 2. Edit the same block again: it is framed now.
    let again = edited.text.replacen("EDITED BY ONEPDF. ", "", 1) + "\nA second paragraph after a hard break.";
    let outcome = document
        .replace_pdf_text_block(edited.element_ids.clone(), again.clone())
        .expect("second edit");
    let after = document.pdf_text_blocks(0).unwrap();
    let edited = after
        .iter()
        .find(|block| block.element_ids.contains(&outcome.elements[0].id))
        .expect("block after second edit");
    println!(
        "  second edit: {} lines, width {:.1}, round-trips: {}",
        edited.lines.len(),
        edited.bounds.width,
        edited.text == again
    );
    if edited.text != again {
        println!("    wanted: {}\n    got:    {}", short(&again), short(&edited.text));
    }
    let paragraph_ids = edited.element_ids.clone();

    // 3. The one-line title grows as it is typed into.
    let title = after
        .iter()
        .find(|block| block.lines.len() == 1 && block.font_size > 20.0)
        .unwrap()
        .clone();
    let outcome = document
        .replace_pdf_text_block(title.element_ids.clone(), "Lorem ipsum, edited on a phone".into())
        .expect("title");
    let after = document.pdf_text_blocks(0).unwrap();
    let grown = after
        .iter()
        .find(|block| block.element_ids.contains(&outcome.elements[0].id))
        .unwrap();
    println!(
        "title: width {:.1} -> {:.1}, lines {}, faces {:?}",
        title.bounds.width,
        grown.bounds.width,
        grown.lines.len(),
        outcome
            .elements
            .iter()
            .map(|element| element.font_name.clone().unwrap_or_default())
            .collect::<std::collections::BTreeSet<_>>()
    );

    // 4. Move a heading down and right.
    let heading = after
        .iter()
        .find(|block| block.lines.len() == 2 && block.font_size > 15.0)
        .unwrap()
        .clone();
    let moved = PdfCanvasBounds {
        left: heading.bounds.left + 20.0,
        top: heading.bounds.top + 6.0,
        width: heading.bounds.width - 60.0,
        height: heading.bounds.height,
    };
    match document.move_pdf_text_block(heading.element_ids.clone(), moved) {
        Ok(outcome) => {
            let after = document.pdf_text_blocks(0).unwrap();
            let block = after
                .iter()
                .find(|block| block.element_ids.contains(&outcome.elements[0].id))
                .unwrap();
            println!(
                "heading moved: left {:.1} -> {:.1}, width {:.1} -> {:.1}, lines {} -> {}",
                heading.bounds.left,
                block.bounds.left,
                heading.bounds.width,
                block.bounds.width,
                heading.lines.len(),
                block.lines.len()
            );
        }
        Err(error) => println!("heading move REFUSED: {error}"),
    }

    // 5. A character nothing can draw is refused, naming it.
    let bullet_item = document
        .pdf_text_blocks(0)
        .unwrap()
        .into_iter()
        .find(|block| block.text.starts_with("Maecenas non lorem"))
        .unwrap();
    match document.replace_pdf_text_block(
        bullet_item.element_ids.clone(),
        format!("{} Price: \u{20a6}5,000", bullet_item.text),
    ) {
        Ok(_) => println!("naira: ACCEPTED (unexpected without a registered font)"),
        Err(error) => println!("naira refused: {error}"),
    }

    // 6. Save, reopen, find the same blocks.
    let start = Instant::now();
    let saved = document.encode().expect("save");
    println!(
        "saved in {} ms: {} KB -> {} KB",
        start.elapsed().as_millis(),
        source.len() / 1024,
        saved.len() / 1024
    );
    std::fs::write(out.join("edited.pdf"), &saved).unwrap();
    render(&saved, "page1_after.png", &out);

    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    let blocks = reopened.pdf_text_blocks(0).unwrap();
    let paragraph = blocks
        .iter()
        .find(|block| block.text.starts_with("Welcome neque massa"))
        .expect("rewritten paragraph after reopen");
    println!(
        "reopened: paragraph {} lines, width {:.1}, {:?}, text round-trips: {}",
        paragraph.lines.len(),
        paragraph.bounds.width,
        paragraph.alignment,
        paragraph.text == again
    );
    if paragraph.text != again {
        println!("    wanted: {}\n    got:    {}", short(&again), short(&paragraph.text));
    }
    println!("  (session block had {} runs)", paragraph_ids.len());
    for block in blocks.iter().take(6) {
        println!(
            "  [{:>5}] {:>2} lines w{:>5.1} {:?} {}",
            block.id,
            block.lines.len(),
            block.bounds.width,
            block.alignment,
            short(&block.text)
        );
    }
}
