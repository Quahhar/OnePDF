//! Retype every amount on a real document with text its own fonts and the
//! standard PDF fonts may not have — a currency sign, a name in another
//! alphabet, a line in another script — and check it all comes back.
//!
//! For every block holding a digit: insert the given text in front of its
//! first number, save, reopen, and count how many blocks read back with it.
//! Each page is drawn before and after so the result can be looked at.
//!
//! The fonts are the ones the engine would use on a phone: any font files
//! given with `--font`, then — with `--android-fonts <dir>` — the faces an
//! Android font configuration in that directory lists, in its order. Nothing
//! here names a character or a font.
//!
//! Usage: `currency <file.pdf> <outdir> <text to insert> [--font file]...
//!         [--android-fonts dir-holding-fonts.xml-and-the-fonts]`

use std::future::Future;
use std::path::Path;
use std::task::{Context, Poll, Waker};

use one_pdf::api::document::{encode_document, open_document, TitanFormat};
use one_pdf::api::pdf_canvas::{
    pdf_canvas_page_count, pdf_canvas_text_blocks, register_pdf_font, render_pdf_page_png,
    replace_pdf_canvas_text_block,
};
use one_pdf::codec::pdf::fontset::SystemFonts;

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

/// The text with `insert` in front of its first run of digits.
fn with_inserted(text: &str, insert: &str) -> Option<String> {
    let at = text.find(|c: char| c.is_ascii_digit())?;
    Some(format!("{}{insert}{}", &text[..at], &text[at..]))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage =
        "usage: currency <file.pdf> <outdir> <text> [--font file]... [--android-fonts dir]";
    let (path, out, insert) = match args.as_slice() {
        [path, out, insert, ..] => (path.clone(), out.clone(), insert.clone()),
        _ => panic!("{usage}"),
    };
    let mut fonts = Vec::new();
    let mut rest = args[3..].iter();
    while let Some(flag) = rest.next() {
        let value = rest.next().expect(usage);
        match flag.as_str() {
            "--font" => fonts.push(value.clone()),
            "--android-fonts" => {
                let dir = Path::new(value);
                let config = ["font_fallback.xml", "fonts.xml"]
                    .iter()
                    .find_map(|name| std::fs::read_to_string(dir.join(name)).ok())
                    .expect("no fonts.xml in that directory");
                let system = SystemFonts::from_android_config(&config, dir);
                println!("{} faces from the Android configuration", system.len());
                assert!(
                    SystemFonts::install(system),
                    "the device's fonts were asked for before they were installed"
                );
            }
            other => panic!("unknown flag {other}; {usage}"),
        }
    }

    std::fs::create_dir_all(&out).unwrap();
    let source = std::fs::read(&path).unwrap();
    let id = open_document(source.clone(), TitanFormat::Pdf, None).unwrap();
    for font in &fonts {
        match register_pdf_font(id, std::fs::read(font).unwrap()) {
            Ok(()) => println!("registered {font}"),
            Err(error) => println!("REGISTER FAILED {font}: {error}"),
        }
    }

    let pages = pdf_canvas_page_count(id).unwrap();
    let (mut accepted, mut refused) = (0usize, 0usize);
    for page in 0..pages {
        png(&source, page, &format!("{out}/before-p{}.png", page + 1));
        for block in pdf_canvas_text_blocks(id, page).unwrap() {
            if block.refusal.is_some() {
                continue;
            }
            let Some(text) = with_inserted(&block.text, &insert) else {
                continue;
            };
            match replace_pdf_canvas_text_block(id, block.element_ids.clone(), text.clone()) {
                Ok(_) => accepted += 1,
                Err(error) => {
                    refused += 1;
                    if refused <= 3 {
                        println!("  refused {text:?}: {error}");
                    }
                }
            }
        }
    }
    println!("{accepted} accepted, {refused} refused");
    if accepted == 0 {
        return;
    }

    let encoded = match encode_document(id) {
        Ok(encoded) => encoded,
        Err(error) => {
            println!("SAVE FAILED: {error}");
            return;
        }
    };
    std::fs::write(format!("{out}/inserted.pdf"), &encoded.bytes).unwrap();
    let reopened = open_document(encoded.bytes.clone(), TitanFormat::Pdf, None).unwrap();
    let mut back = 0usize;
    for page in 0..pages {
        png(
            &encoded.bytes,
            page,
            &format!("{out}/inserted-p{}.png", page + 1),
        );
        back += pdf_canvas_text_blocks(reopened, page)
            .unwrap()
            .iter()
            .filter(|block| block.text.contains(insert.as_str()))
            .count();
    }
    println!(
        "saved {} KB; {back} blocks read back with the inserted text (inserted into {accepted})",
        encoded.bytes.len() / 1024
    );
}
