//! Retype paragraphs of a real document and look at the result.
//!
//! Each `old=>new` finds the block whose text is exactly `old` (or, failing
//! that, the first that contains it) and replaces its whole text with `new`.
//! The document is then saved, opened again and drawn, and every block of the
//! page is listed after the save with its face, weight and slant, so a retype
//! that changed how the text looks shows up both in `after-pN.png` and here.
//!
//! Usage: `retype <file.pdf> <outdir> <page> [--fonts <dir>] "old=>new"…`
//! (page counts from 1). `--fonts` gives the engine a directory's fonts to
//! fall back on, in the order `manifest.json` there lists them: the web
//! app's `public/fonts`, as a browser or a phone would have them.

use std::future::Future;
use std::task::{Context, Poll, Waker};

use one_pdf::api::document::{encode_document, open_document, TitanFormat};
use one_pdf::api::pdf_canvas::{
    pdf_canvas_text_blocks, render_pdf_page_png, replace_pdf_canvas_text_block, TitanPdfTextBlock,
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
        Err(error) => println!("render FAILED: {error}"),
    }
}

fn describe(block: &TitanPdfTextBlock) -> String {
    format!(
        "{:>5.1},{:>5.1} {:>5.1}x{:<5.1} {:?} {}{}{} {:.1}pt {:?}",
        block.bounds.left,
        block.bounds.top,
        block.bounds.width,
        block.bounds.height,
        block.alignment,
        if block.bold { "bold " } else { "" },
        if block.italic { "italic " } else { "" },
        block.font_name.as_deref().unwrap_or("-"),
        block.font_size,
        block.text.chars().take(60).collect::<String>(),
    )
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args
        .next()
        .expect("usage: retype <file.pdf> <outdir> <page> \"old=>new\"…");
    let out = args.next().expect("an output directory");
    let page: u32 = args.next().expect("a page").parse::<u32>().unwrap() - 1;
    let mut args = args.peekable();
    if args.peek().map(String::as_str) == Some("--fonts") {
        args.next();
        let dir = std::path::PathBuf::from(args.next().expect("a fonts directory"));
        let manifest = std::fs::read_to_string(dir.join("manifest.json")).expect("manifest.json");
        // The manifest is the web app's: `{"faces": [{"file": …}, …]}`, in order.
        let files: Vec<String> = manifest
            .split("\"file\":")
            .skip(1)
            .filter_map(|rest| rest.split('"').nth(1).map(str::to_string))
            .collect();
        let installed = one_pdf::codec::pdf::fontset::SystemFonts::install(
            one_pdf::codec::pdf::fontset::SystemFonts::from_faces(
                files.iter().map(|file| (dir.join(file), 0, Vec::new())),
            ),
        );
        println!(
            "fallback fonts: {} faces ({})",
            files.len(),
            if installed {
                "installed"
            } else {
                "NOT installed"
            }
        );
    }
    std::fs::create_dir_all(&out).unwrap();
    let source = std::fs::read(&path).unwrap();
    let id = open_document(source.clone(), TitanFormat::Pdf, None).unwrap();
    png(&source, page, &format!("{out}/before-p{}.png", page + 1));

    for edit in args {
        let (old, new) = edit.split_once("=>").expect("each edit is old=>new");
        let blocks = pdf_canvas_text_blocks(id, page).unwrap();
        let block = blocks
            .iter()
            .find(|block| block.text == old)
            .or_else(|| blocks.iter().find(|block| block.text.contains(old)))
            .unwrap_or_else(|| panic!("no block reads {old:?}"));
        println!(
            "retype {:?} -> {new:?}\n  was {}",
            block.text,
            describe(block)
        );
        match replace_pdf_canvas_text_block(id, block.element_ids.clone(), new.to_string()) {
            Ok(_) => {}
            Err(error) => println!("  REFUSED: {error}"),
        }
    }

    let saved = encode_document(id).unwrap().bytes;
    std::fs::write(format!("{out}/retyped.pdf"), &saved).unwrap();
    png(&saved, page, &format!("{out}/after-p{}.png", page + 1));
    let reopened = open_document(saved, TitanFormat::Pdf, None).unwrap();
    println!("\nafter save and reopen:");
    for block in pdf_canvas_text_blocks(reopened, page).unwrap() {
        println!("  {}", describe(&block));
    }
}
