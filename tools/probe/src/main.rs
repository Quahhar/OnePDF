//! Drives the engine the way the app does, against one real PDF, and reports
//! what an editing user would run into.

use std::collections::BTreeMap;
use std::future::Future;
use std::task::{Context, Poll, Waker};
use std::time::Instant;

use one_pdf::api::document::{close_document, encode_document, open_document, TitanFormat};
use one_pdf::api::pdf_canvas::{
    pdf_canvas_page, pdf_canvas_page_count, render_pdf_page_png, replace_pdf_canvas_text,
    transform_pdf_canvas_elements, TitanPdfCanvasBounds,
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

fn ms(start: Instant) -> u128 {
    start.elapsed().as_millis()
}

fn render(bytes: &[u8], page: u32) -> String {
    let start = Instant::now();
    match block_on(render_pdf_page_png(bytes.to_vec(), page, 2.0)) {
        Ok(png) => format!("render p{} @2x {} ms ({} KB png)", page + 1, ms(start), png.len() / 1024),
        Err(error) => format!("render FAILED: {error}"),
    }
}

fn main() {
    let path = std::env::args().nth(1).expect("usage: onepdf_probe <file.pdf>");
    let source = std::fs::read(&path).unwrap();
    println!("file: {} KB", source.len() / 1024);

    let start = Instant::now();
    let id = open_document(source.clone(), TitanFormat::Pdf, None).unwrap();
    println!("open: {} ms", ms(start));
    let count = pdf_canvas_page_count(id).unwrap();
    println!("pages: {count}");
    println!("baseline {}", render(&source, 0));

    let mut target: Option<(u32, String)> = None;
    for index in 0..count.min(3) {
        let start = Instant::now();
        let page = pdf_canvas_page(id, index).unwrap();
        let read_ms = ms(start);
        let mut kinds = BTreeMap::new();
        for element in &page.elements {
            *kinds.entry(format!("{:?}", element.kind)).or_insert(0usize) += 1;
        }
        let texts: Vec<_> = page.elements.iter().filter(|e| e.text.is_some()).collect();
        let locked = texts.iter().filter(|e| e.locked).count();
        let mut lengths: Vec<usize> = texts
            .iter()
            .map(|e| e.text.as_ref().unwrap().chars().count())
            .collect();
        lengths.sort_unstable();
        let median = lengths.get(lengths.len() / 2).copied().unwrap_or(0);
        let mut lines = BTreeMap::new();
        for element in &texts {
            *lines.entry(element.bounds.top.round() as i64).or_insert(0usize) += 1;
        }
        let busiest = lines.values().max().copied().unwrap_or(0);

        println!(
            "\n== page {} ({:.0}x{:.0} pt), geometry read in {} ms: {} elements {:?}",
            index + 1,
            page.width,
            page.height,
            read_ms,
            page.elements.len(),
            kinds
        );
        println!(
            "   text objects: {} ({} locked), median {} chars, {} distinct lines, up to {} objects on one line",
            texts.len(),
            locked,
            median,
            lines.len(),
            busiest
        );
        for element in texts.iter().take(16) {
            let text: String = element.text.as_ref().unwrap().chars().take(64).collect();
            println!(
                "   #{:<4} x{:>6.1} y{:>6.1} w{:>6.1} h{:>5.1}  {:<26} {:>5.1}pt locked={:<5} {:?}",
                element.id,
                element.bounds.left,
                element.bounds.top,
                element.bounds.width,
                element.bounds.height,
                element.font_name.clone().unwrap_or_default(),
                element.font_size.unwrap_or(0.0),
                element.locked,
                text
            );
        }
        if target.is_none() {
            target = texts
                .iter()
                .find(|e| !e.locked && e.text.as_ref().unwrap().chars().count() >= 25)
                .map(|e| (e.id, e.text.clone().unwrap()));
        }
    }
    close_document(id).unwrap();

    let Some((element_id, original)) = target else {
        println!("\nno unlocked text object of 25+ characters on the first pages");
        return;
    };
    println!("\n== edits against #{element_id}: {original:?}");

    let swap_words = {
        let mut words: Vec<&str> = original.split(' ').collect();
        if words.len() > 1 {
            words.swap(0, 1);
        }
        words.join(" ")
    };
    let scenarios: Vec<(&str, String)> = vec![
        ("same text, two words swapped (only glyphs already embedded)", swap_words),
        ("delete the last word", original.rsplit_once(' ').map(|(head, _)| head.to_string()).unwrap_or_default()),
        ("append \" Quickly jump over the lazy wizard\"", format!("{original} Quickly jump over the lazy wizard")),
        ("replace with \"Invoice #2026-09: $1,250.00\"", "Invoice #2026-09: $1,250.00".to_string()),
        ("replace with \"Caf\u{e9} na\u{ef}ve \u{20a6}5,000\"", "Caf\u{e9} na\u{ef}ve \u{20a6}5,000".to_string()),
    ];

    for (label, replacement) in scenarios {
        let id = open_document(source.clone(), TitanFormat::Pdf, None).unwrap();
        let _ = pdf_canvas_page(id, 0);
        let start = Instant::now();
        match replace_pdf_canvas_text(id, element_id, replacement.clone()) {
            Ok(_) => {
                let edit_ms = ms(start);
                let start = Instant::now();
                match encode_document(id) {
                    Ok(encoded) => println!(
                        "   OK      {label}: edit {edit_ms} ms, encode {} ms (+{} KB), {}",
                        ms(start),
                        (encoded.bytes.len() as i64 - source.len() as i64) / 1024,
                        render(&encoded.bytes, 0)
                    ),
                    Err(error) => println!("   SAVE-REFUSED {label}: {error}"),
                }
            }
            Err(error) => println!("   REFUSED {label}: {error}"),
        }
        close_document(id).unwrap();
    }

    let id = open_document(source.clone(), TitanFormat::Pdf, None).unwrap();
    let page = pdf_canvas_page(id, 0).unwrap();
    let element = page.elements.iter().find(|e| e.id == element_id).unwrap();
    let moved = TitanPdfCanvasBounds {
        left: element.bounds.left + 30.0,
        top: element.bounds.top + 10.0,
        width: element.bounds.width,
        height: element.bounds.height,
    };
    let start = Instant::now();
    match transform_pdf_canvas_elements(id, vec![element_id], moved) {
        Ok(_) => {
            let edit_ms = ms(start);
            let start = Instant::now();
            let encoded = encode_document(id);
            println!(
                "   OK      move 30pt right/10pt down: edit {edit_ms} ms, encode {} ms, {}",
                ms(start),
                encoded.map(|e| render(&e.bytes, 0)).unwrap_or_else(|e| format!("SAVE-REFUSED {e}"))
            );
        }
        Err(error) => println!("   REFUSED move: {error}"),
    }
    close_document(id).unwrap();

    println!("\n== ten successive edits, encoding after each (what the app does to redraw)");
    let id = open_document(source.clone(), TitanFormat::Pdf, None).unwrap();
    let _ = pdf_canvas_page(id, 0);
    let mut text = original.clone();
    for step in 1..=10 {
        text = match text.rsplit_once(' ') {
            Some((head, _)) if head.contains(' ') => head.to_string(),
            _ => original.clone(),
        };
        let start = Instant::now();
        let edited = replace_pdf_canvas_text(id, element_id, text.clone());
        let edit_ms = ms(start);
        if let Err(error) = edited {
            println!("   step {step}: REFUSED {error}");
            break;
        }
        let start = Instant::now();
        let encoded = encode_document(id).unwrap();
        let encode_ms = ms(start);
        let start = Instant::now();
        let _ = block_on(render_pdf_page_png(encoded.bytes.clone(), 0, 2.0));
        println!(
            "   step {step:>2}: edit {edit_ms:>4} ms, encode {encode_ms:>4} ms, render {:>4} ms, file {} KB",
            ms(start),
            encoded.bytes.len() / 1024
        );
    }
    close_document(id).unwrap();
}
