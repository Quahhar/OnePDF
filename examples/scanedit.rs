//! Replay edits to recognised words on a scanned page, the way the phone makes
//! them, and draw the result.
//!
//! Recognition on a phone is ML Kit; here it is supplied as a file of words — one
//! row per word: line number, text, and the word's box in pixels of an image of
//! the page — so the same page and the same words can be edited again on this
//! machine, and the engine's part of a bug on the phone looked at directly.
//!
//! Each edit is `find=>replace`: the first block whose text contains `find` has
//! that part replaced, the rest kept. `@reopen` saves and opens what was saved,
//! as the app does between sessions. `--android-fonts <dir>` installs the faces
//! an Android font configuration there lists, as a phone has them. The page is
//! drawn before and after, the blocks are listed, and the saved file is written.
//!
//! Usage: `scanedit <file.pdf> <words.tsv> <outdir> [--android-fonts dir]
//!         [find=>replace | @reopen]...`

use std::future::Future;
use std::task::{Context, Poll, Waker};

use one_pdf::api::pdf_canvas::render_pdf_page_png;
use one_pdf::codec::pdf::canvas::{
    PdfCanvasElementKind, PdfOcrBlock, PdfOcrBox, PdfOcrLine, PdfOcrPageResult, PdfOcrWord,
};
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

fn png(bytes: &[u8], path: &str) {
    match block_on(render_pdf_page_png(bytes.to_vec(), 0, 3.0)) {
        Ok(image) => std::fs::write(path, image).unwrap(),
        Err(error) => println!("render of {path} FAILED: {error}"),
    }
}

fn union(boxes: &[PdfOcrBox]) -> PdfOcrBox {
    PdfOcrBox {
        left: boxes.iter().map(|b| b.left).fold(f64::INFINITY, f64::min),
        top: boxes.iter().map(|b| b.top).fold(f64::INFINITY, f64::min),
        right: boxes
            .iter()
            .map(|b| b.right)
            .fold(f64::NEG_INFINITY, f64::max),
        bottom: boxes
            .iter()
            .map(|b| b.bottom)
            .fold(f64::NEG_INFINITY, f64::max),
    }
}

/// The words file as one recognised page, one block per line.
fn recognition(tsv: &str) -> PdfOcrPageResult {
    let mut rows = tsv.lines().filter(|row| !row.trim().is_empty());
    let size: Vec<&str> = rows.next().expect("a size row").split('\t').collect();
    let (width, height): (f64, f64) = (
        size[1].trim().parse().unwrap(),
        size[2].trim().parse().unwrap(),
    );
    let mut lines: Vec<(u32, Vec<PdfOcrWord>)> = Vec::new();
    for row in rows {
        let cells: Vec<&str> = row.split('\t').collect();
        let line: u32 = cells[0].trim().parse().unwrap();
        let number = |at: usize| cells[at].trim().parse::<f64>().unwrap();
        let (x, y, w, h) = (number(2), number(3), number(4), number(5));
        let word = PdfOcrWord {
            text: cells[1].to_string(),
            bounds: PdfOcrBox {
                left: x / width,
                top: y / height,
                right: (x + w) / width,
                bottom: (y + h) / height,
            },
            confidence: Some(0.9),
            language: None,
            rotation_degrees: Some(0.0),
        };
        match lines.iter_mut().find(|(index, _)| *index == line) {
            Some((_, words)) => words.push(word),
            None => lines.push((line, vec![word])),
        }
    }
    let blocks = lines
        .into_iter()
        .map(|(_, words)| {
            let bounds = union(&words.iter().map(|word| word.bounds).collect::<Vec<_>>());
            PdfOcrBlock {
                bounds,
                lines: vec![PdfOcrLine {
                    text: words
                        .iter()
                        .map(|word| word.text.as_str())
                        .collect::<Vec<_>>()
                        .join(" "),
                    bounds,
                    confidence: Some(0.9),
                    language: None,
                    rotation_degrees: Some(0.0),
                    words,
                }],
            }
        })
        .collect();
    PdfOcrPageResult {
        page_index: 0,
        image_width: width as u32,
        image_height: height as u32,
        engine: "words-file".to_string(),
        script: Some("latin".to_string()),
        blocks,
    }
}

fn list_blocks(document: &Document) {
    for block in document.pdf_text_blocks(0).expect("blocks") {
        println!(
            "  [{:>4}] at {:>6.1},{:>6.1} {:>6.1}x{:<5.1} {}L size {:>5.2} {:?} {:?}",
            block.id,
            block.bounds.left,
            block.bounds.top,
            block.bounds.width,
            block.bounds.height,
            block.lines.len(),
            block.font_size,
            block.alignment,
            block.text
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: scanedit <file.pdf> <words.tsv> <outdir> [--android-fonts dir] \
                 [find=>replace | @reopen]...";
    let [path, words, out, steps @ ..] = args.as_slice() else {
        panic!("{usage}");
    };
    // The device's fonts, as the phone would have them; then the edits, in order.
    let mut edits: Vec<&String> = Vec::new();
    let mut steps = steps.iter();
    while let Some(step) = steps.next() {
        if step == "--android-fonts" {
            let dir = std::path::Path::new(steps.next().expect(usage));
            let config = ["font_fallback.xml", "fonts.xml"]
                .iter()
                .find_map(|name| std::fs::read_to_string(dir.join(name)).ok())
                .expect("no fonts.xml in that directory");
            let system =
                one_pdf::codec::pdf::fontset::SystemFonts::from_android_config(&config, dir);
            println!("{} faces from the Android configuration", system.len());
            assert!(one_pdf::codec::pdf::fontset::SystemFonts::install(system));
        } else {
            edits.push(step);
        }
    }
    std::fs::create_dir_all(out).unwrap();
    let source = std::fs::read(path).unwrap();
    let mut document = Document::open(&source, FormatId::Pdf).expect("open");
    let plan = document.pdf_ocr_plan().expect("plan");
    let outcome = document
        .apply_pdf_ocr(
            plan.document_revision,
            &plan.source_fingerprint,
            vec![recognition(&std::fs::read_to_string(words).unwrap())],
        )
        .expect("apply recognition");
    println!("recognised {} words", outcome.words_added);
    println!("== blocks after recognition");
    list_blocks(&document);
    png(&source, &format!("{out}/before.png"));

    for edit in edits {
        if edit == "@reopen" {
            // As the app does between sessions: save, and open what was saved.
            let saved = document.encode().expect("save");
            document = Document::open(&saved, FormatId::Pdf).expect("reopen");
            println!("== saved and reopened");
            list_blocks(&document);
            continue;
        }
        let (find, replace) = edit.split_once("=>").expect("an edit is find=>replace");
        let Some(block) = document
            .pdf_text_blocks(0)
            .expect("blocks")
            .into_iter()
            .find(|block| block.text.contains(find))
        else {
            println!("NO BLOCK HOLDS {find:?}");
            continue;
        };
        let text = block.text.replacen(find, replace, 1);
        match document.replace_pdf_text_block(block.element_ids.clone(), text.clone()) {
            Ok(_) => println!("retyped {:?} -> {text:?}", block.text),
            Err(error) => println!("REFUSED {:?} -> {text:?}: {error}", block.text),
        }
    }
    println!("== blocks after the edits");
    list_blocks(&document);
    println!("== the faces the edits set");
    for element in &document.pdf_canvas_page(0).expect("page").elements {
        if element.kind == PdfCanvasElementKind::Text
            && element.origin == one_pdf::codec::pdf::canvas::PdfCanvasElementOrigin::User
        {
            println!(
                "  {:?} in {:?} at {:.1}pt, ink {:?}",
                element.text,
                element.font_name,
                element.font_size.unwrap_or_default(),
                element.color
            );
        }
    }

    let saved = document.encode().expect("save");
    std::fs::write(format!("{out}/edited.pdf"), &saved).unwrap();
    png(&saved, &format!("{out}/after.png"));
    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    println!("== what the save drew");
    for element in &reopened.pdf_canvas_page(0).expect("page").elements {
        if matches!(
            element.kind,
            PdfCanvasElementKind::Text | PdfCanvasElementKind::Image
        ) {
            let b = element.bounds;
            println!(
                "  {:?} at {:>6.1},{:>6.1} {:>6.1}x{:<5.1} size {:?} {:?}",
                element.kind, b.left, b.top, b.width, b.height, element.font_size, element.text
            );
        }
    }
}
