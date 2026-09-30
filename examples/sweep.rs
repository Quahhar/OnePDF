//! Put every paragraph of real documents through every edit an editor sends,
//! and report anything a person would see as an error.
//!
//! For each file: open it, draw every page, list its paragraphs and the fonts
//! it offers. Then, paragraph by paragraph, send what the phone and the web
//! editors send — retype it, lengthen it, type ₦ and Yoruba into it, shorten
//! it, make it bold, italic, underlined and struck through, change its font,
//! size, colour, spacing and alignment, move it, delete it — and undo each
//! one, checking the page reads as it did before. Last, lengthen every
//! paragraph at once, save, open what was saved and check every paragraph
//! reads back as typed, and add a new paragraph.
//!
//! Every refused edit, failed undo, panic, render failure and paragraph that
//! reads back different is printed as a `PROBLEM` line, and counted at the
//! end. A paragraph the engine will not rewrite at all (`refusal`) is a
//! problem too: the editor shows that reason instead of opening it.
//!
//! Usage: `sweep [--fonts <dir>] [--out <dir>] [--ocr <words.tsv>] <file.pdf>…`.
//! `--fonts` gives the engine a directory's fonts to fall back on, as `retype`
//! does. `--ocr` is what a recogniser read on the next file's scanned page, as
//! the app hands it over after "Recognise text": a row `image <width>
//! <height> <engine>`, then a row per word: block, line, text, its box as
//! shares of the page (left, top, right, bottom), angle and confidence, all
//! tab-separated.

use std::collections::BTreeMap;
use std::future::Future;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::task::{Context, Poll, Waker};
use std::time::Instant;

use one_pdf::api::document::{encode_document, open_document, TitanFormat};
use one_pdf::api::pdf_canvas::{
    add_pdf_canvas_text, apply_pdf_ocr, move_pdf_canvas_text_block, pdf_canvas_fonts,
    pdf_canvas_page, pdf_canvas_page_count, pdf_canvas_text_blocks, pdf_document_font_program,
    pdf_ocr_plan, persist_pdf_ocr_layer, render_pdf_page_png, replace_pdf_canvas_text_block,
    replace_pdf_canvas_text_block_formatted, undo_pdf_canvas, TitanPdfCanvasBounds,
    TitanPdfCanvasColor, TitanPdfFontSource, TitanPdfOcrBlock, TitanPdfOcrBox, TitanPdfOcrLine,
    TitanPdfOcrPageResult, TitanPdfOcrWord, TitanPdfTextAlignment, TitanPdfTextBlock,
    TitanPdfTextFormat, TitanPdfTextLayout,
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

/// Runs `call`, turning a panic into an error so one bad paragraph does not end
/// the sweep — and so a panic, which is a crash in the apps, is reported.
fn guarded<T>(call: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    match catch_unwind(AssertUnwindSafe(call)) {
        Ok(result) => result,
        Err(panic) => Err(format!(
            "PANIC: {}",
            panic
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_default()
        )),
    }
}

struct Report {
    file: String,
    problems: BTreeMap<String, Vec<String>>,
    edits: usize,
}

impl Report {
    fn problem(&mut self, kind: &str, detail: String) {
        println!("  PROBLEM {kind}: {detail}");
        self.problems
            .entry(kind.to_string())
            .or_default()
            .push(detail);
    }
}

fn short(text: &str) -> String {
    let flat: String = text.replace('\n', "⏎");
    let mut out: String = flat.chars().take(40).collect();
    if flat.chars().count() > 40 {
        out.push('…');
    }
    out
}

fn utf16_len(text: &str) -> u32 {
    text.encode_utf16().count() as u32
}

fn format(start: u32, end: u32) -> TitanPdfTextFormat {
    TitanPdfTextFormat {
        start,
        end,
        bold: None,
        italic: None,
        underline: None,
        strikethrough: None,
        font_family: None,
        font_size: None,
        color: None,
        letter_spacing: None,
        horizontal_scale: None,
        rise: None,
        opacity: None,
        outline_width: None,
        outline_color: None,
    }
}

/// The page's paragraphs as text, to compare before an edit and after its undo.
fn page_texts(id: u32, page: u32) -> Result<Vec<String>, String> {
    guarded(|| pdf_canvas_text_blocks(id, page))
        .map(|blocks| blocks.into_iter().map(|block| block.text).collect())
}

/// The edits an editor sends for one paragraph: a name, the text, the
/// formatting and the layout.
fn edits_for(
    block: &TitanPdfTextBlock,
    families: &[String],
) -> Vec<(
    String,
    String,
    Vec<TitanPdfTextFormat>,
    Option<TitanPdfTextLayout>,
)> {
    let text = block.text.clone();
    let whole = utf16_len(&text);
    let first_word = text.split_whitespace().next().unwrap_or("").to_string();
    let first_end = utf16_len(&first_word);
    // A bullet or a list number on its own is a paragraph only as wide as
    // itself: it is swapped for another marker or restyled, not written in.
    if block.list_marker {
        let mut edits = vec![
            ("identity".to_string(), text.clone(), vec![], None),
            (
                "other marker".to_string(),
                "\u{2013}".to_string(),
                vec![],
                None,
            ),
            (
                "bold".to_string(),
                text.clone(),
                vec![TitanPdfTextFormat {
                    bold: Some(!block.bold),
                    ..format(0, whole)
                }],
                None,
            ),
            ("delete".to_string(), String::new(), vec![], None),
        ];
        for family in families {
            edits.push((
                format!("font {family}"),
                text.clone(),
                vec![TitanPdfTextFormat {
                    font_family: Some(family.clone()),
                    ..format(0, whole)
                }],
                None,
            ));
        }
        return edits;
    }
    let mut edits = vec![
        ("identity".to_string(), text.clone(), vec![], None),
        (
            "lengthen".to_string(),
            format!("{text} and a few more words typed"),
            vec![],
            None,
        ),
        (
            "naira+yoruba".to_string(),
            format!("{text} ₦5,000 Olúyẹdé Ọ̀dà"),
            vec![],
            None,
        ),
        ("shorten".to_string(), first_word.clone(), vec![], None),
        (
            "bold".to_string(),
            text.clone(),
            vec![TitanPdfTextFormat {
                bold: Some(!block.bold),
                ..format(0, whole)
            }],
            None,
        ),
        (
            "italic first word".to_string(),
            text.clone(),
            vec![TitanPdfTextFormat {
                italic: Some(!block.italic),
                ..format(0, first_end)
            }],
            None,
        ),
        (
            "underline+strike".to_string(),
            text.clone(),
            vec![TitanPdfTextFormat {
                underline: Some(true),
                strikethrough: Some(true),
                ..format(0, whole)
            }],
            None,
        ),
        (
            "bigger, red, spaced".to_string(),
            text.clone(),
            vec![TitanPdfTextFormat {
                font_size: Some(block.font_size * 1.5),
                color: Some(TitanPdfCanvasColor {
                    red: 0.8,
                    green: 0.1,
                    blue: 0.1,
                }),
                letter_spacing: Some(0.5),
                ..format(0, whole)
            }],
            None,
        ),
        (
            "superscript, outline, faint".to_string(),
            text.clone(),
            vec![TitanPdfTextFormat {
                rise: Some(block.font_size * 0.3),
                font_size: Some(block.font_size * 0.6),
                outline_width: Some(0.5),
                opacity: Some(0.5),
                horizontal_scale: Some(0.8),
                ..format(0, first_end)
            }],
            None,
        ),
        (
            "centre, looser lines, indent".to_string(),
            text.clone(),
            vec![],
            Some(TitanPdfTextLayout {
                alignment: Some(TitanPdfTextAlignment::Center),
                line_height: Some(block.font_size * 1.8),
                first_line_indent: Some(12.0),
            }),
        ),
        ("delete".to_string(), String::new(), vec![], None),
    ];
    for family in families {
        edits.push((
            format!("font {family}"),
            text.clone(),
            vec![TitanPdfTextFormat {
                font_family: Some(family.clone()),
                ..format(0, whole)
            }],
            None,
        ));
    }
    edits
}

/// A recognition result written out as `--ocr` describes, for page 0.
fn recognition(tsv: &str) -> TitanPdfOcrPageResult {
    let mut rows = tsv.lines().filter(|row| !row.trim().is_empty());
    let head: Vec<&str> = rows.next().expect("an image row").split('\t').collect();
    let mut blocks: Vec<TitanPdfOcrBlock> = Vec::new();
    let union = |a: &TitanPdfOcrBox, b: &TitanPdfOcrBox| TitanPdfOcrBox {
        left: a.left.min(b.left),
        top: a.top.min(b.top),
        right: a.right.max(b.right),
        bottom: a.bottom.max(b.bottom),
    };
    let mut at: Vec<(usize, usize)> = Vec::new();
    for row in rows {
        let cells: Vec<&str> = row.split('\t').collect();
        let number = |index: usize| cells[index].trim().parse::<f64>().unwrap();
        let (block, line) = (number(0) as usize, number(1) as usize);
        let word = TitanPdfOcrWord {
            text: cells[2].to_string(),
            bounds: TitanPdfOcrBox {
                left: number(3),
                top: number(4),
                right: number(5),
                bottom: number(6),
            },
            confidence: Some(number(8)),
            language: None,
            rotation_degrees: Some(number(7)),
        };
        if at.last() != Some(&(block, line)) {
            if at.last().map(|(known, _)| *known) != Some(block) {
                blocks.push(TitanPdfOcrBlock {
                    bounds: word.bounds,
                    lines: Vec::new(),
                });
            }
            let target = blocks.last_mut().unwrap();
            target.lines.push(TitanPdfOcrLine {
                text: String::new(),
                bounds: word.bounds,
                confidence: word.confidence,
                language: None,
                rotation_degrees: word.rotation_degrees,
                words: Vec::new(),
            });
            at.push((block, line));
        }
        let target = blocks.last_mut().unwrap();
        target.bounds = union(&target.bounds, &word.bounds);
        let line = target.lines.last_mut().unwrap();
        line.bounds = union(&line.bounds, &word.bounds);
        if !line.text.is_empty() {
            line.text.push(' ');
        }
        line.text.push_str(&word.text);
        line.words.push(word);
    }
    TitanPdfOcrPageResult {
        page_index: 0,
        image_width: head[1].trim().parse().unwrap(),
        image_height: head[2].trim().parse().unwrap(),
        engine: head.get(3).unwrap_or(&"sweep").to_string(),
        script: None,
        blocks,
    }
}

fn sweep(path: &str, out: Option<&str>, ocr: Option<TitanPdfOcrPageResult>) -> Report {
    let mut report = Report {
        file: path.to_string(),
        problems: BTreeMap::new(),
        edits: 0,
    };
    println!("\n##### {path}");
    let started = Instant::now();
    let source = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) => {
            report.problem("read", error.to_string());
            return report;
        }
    };
    let id = match guarded(|| open_document(source.clone(), TitanFormat::Pdf, None)) {
        Ok(id) => id,
        Err(error) => {
            report.problem("open", error);
            return report;
        }
    };
    let recognised = ocr.is_some();
    if let Some(result) = ocr {
        let applied = guarded(|| pdf_ocr_plan(id)).and_then(|plan| {
            guarded(|| {
                apply_pdf_ocr(
                    id,
                    plan.document_revision,
                    plan.source_fingerprint.clone(),
                    vec![result.clone()],
                )
            })
        });
        match applied {
            Ok(outcome) => println!("  recognition applied: {} words", outcome.words_added),
            Err(error) => report.problem("recognition", error),
        }
    }
    let pages = match guarded(|| pdf_canvas_page_count(id)) {
        Ok(pages) => pages,
        Err(error) => {
            report.problem("page count", error);
            return report;
        }
    };
    println!(
        "  {pages} pages, opened in {} ms",
        started.elapsed().as_millis()
    );

    let fonts = match guarded(|| pdf_canvas_fonts(id)) {
        Ok(fonts) => fonts,
        Err(error) => {
            report.problem("fonts", error);
            Vec::new()
        }
    };
    // Every face the document, the standard set and the host offer; of the
    // open font library, one family of each kind: the sweep fetches none, and
    // a family not fetched leaves text in the face it had, which a hundred and
    // eighty more of them say nothing more about.
    let mut kinds: Vec<Option<String>> = Vec::new();
    let families: Vec<String> = fonts
        .iter()
        .filter(|font| {
            font.source != TitanPdfFontSource::Library || {
                let fresh = !kinds.contains(&font.category);
                if fresh {
                    kinds.push(font.category.clone());
                }
                fresh
            }
        })
        .map(|font| font.family.clone())
        .collect();
    println!("  fonts offered: {}", families.join(", "));
    if let Err(error) = guarded(|| pdf_ocr_plan(id)) {
        report.problem("ocr plan", error);
    }

    let stem = std::path::Path::new(path)
        .file_stem()
        .map(|stem| stem.to_string_lossy().replace(' ', "_"))
        .unwrap_or_default();
    let draw = |bytes: &[u8], page: u32, name: &str, report: &mut Report| match guarded(|| {
        block_on(render_pdf_page_png(bytes.to_vec(), page, 1.5))
    }) {
        Ok(image) => {
            if let Some(out) = out {
                let _ = std::fs::write(format!("{out}/{stem}-{name}-p{}.png", page + 1), image);
            }
        }
        Err(error) => report.problem("render", format!("page {}: {error}", page + 1)),
    };

    for page in 0..pages {
        draw(&source, page, "before", &mut report);
        if let Err(error) = guarded(|| pdf_canvas_page(id, page)) {
            report.problem("page model", format!("page {}: {error}", page + 1));
        }
        let blocks = match guarded(|| pdf_canvas_text_blocks(id, page)) {
            Ok(blocks) => blocks,
            Err(error) => {
                report.problem("paragraphs", format!("page {}: {error}", page + 1));
                continue;
            }
        };
        println!("  page {}: {} paragraphs", page + 1, blocks.len());
        // What the web editor fetches to show a paragraph in its own face.
        let mut keys: Vec<String> = blocks
            .iter()
            .flat_map(|block| block.spans.iter().filter_map(|span| span.font_key.clone()))
            .collect();
        keys.sort();
        keys.dedup();
        for key in keys {
            if let Err(error) = guarded(|| pdf_document_font_program(id, key.clone())) {
                report.problem("font program", format!("{key}: {error}"));
            }
        }
        let original = page_texts(id, page).unwrap_or_default();

        for block in &blocks {
            if let Some(reason) = &block.refusal {
                report.problem(
                    "paragraph refused",
                    format!("page {} {:?}: {reason}", page + 1, short(&block.text)),
                );
                continue;
            }
            // Ids are the page's as read now; every edit is undone before the
            // next, so they keep naming this paragraph.
            let current = match guarded(|| pdf_canvas_text_blocks(id, page)) {
                Ok(current) => current,
                Err(error) => {
                    report.problem("paragraphs", error);
                    break;
                }
            };
            let Some(block) = current.iter().find(|other| other.text == block.text) else {
                report.problem(
                    "paragraph lost",
                    format!("page {} {:?} no longer found", page + 1, short(&block.text)),
                );
                continue;
            };
            let mut all = edits_for(block, &families);
            all.push(("move".to_string(), String::new(), vec![], None));
            for (name, text, formats, layout) in all {
                report.edits += 1;
                let result = if name == "move" {
                    let bounds = TitanPdfCanvasBounds {
                        left: block.bounds.left + 7.0,
                        top: block.bounds.top + 5.0,
                        width: block.bounds.width,
                        height: block.bounds.height,
                    };
                    guarded(|| move_pdf_canvas_text_block(id, block.element_ids.clone(), bounds))
                } else if formats.is_empty() && layout.is_none() {
                    guarded(|| {
                        replace_pdf_canvas_text_block(id, block.element_ids.clone(), text.clone())
                    })
                } else {
                    guarded(|| {
                        replace_pdf_canvas_text_block_formatted(
                            id,
                            block.element_ids.clone(),
                            text.clone(),
                            formats.clone(),
                            layout,
                        )
                    })
                };
                match result {
                    Ok(outcome) => {
                        // What the edit left must read back as typed.
                        if !text.is_empty() && name != "move" {
                            match guarded(|| pdf_canvas_text_blocks(id, page)) {
                                Ok(after) => {
                                    let want =
                                        text.split_whitespace().collect::<Vec<_>>().join(" ");
                                    let found = after.iter().any(|other| {
                                        other.text.split_whitespace().collect::<Vec<_>>().join(" ")
                                            == want
                                    });
                                    if !found {
                                        // What the page reads where the text went.
                                        let first = want.split(' ').next().unwrap_or("");
                                        let near: Vec<String> = after
                                            .iter()
                                            .filter(|other| other.text.contains(first))
                                            .map(|other| format!("{:?}", other.text))
                                            .take(3)
                                            .collect();
                                        report.problem(
                                            "reads back different",
                                            format!(
                                                "page {} {:?} after {name}; reads {}",
                                                page + 1,
                                                short(&text),
                                                near.join(" | ")
                                            ),
                                        );
                                    }
                                }
                                Err(error) => report.problem("paragraphs", error),
                            }
                        }
                        if !outcome.can_undo {
                            report.problem(
                                "no undo",
                                format!("page {} {:?} after {name}", page + 1, short(&block.text)),
                            );
                            continue;
                        }
                        if let Err(error) = guarded(|| undo_pdf_canvas(id)) {
                            report.problem(
                                "undo failed",
                                format!(
                                    "page {} {:?} {name}: {error}",
                                    page + 1,
                                    short(&block.text)
                                ),
                            );
                        }
                        let now = page_texts(id, page).unwrap_or_default();
                        if now != original {
                            report.problem(
                                "undo left the page changed",
                                format!("page {} {:?} {name}", page + 1, short(&block.text)),
                            );
                        }
                    }
                    Err(error) => report.problem(
                        &format!("edit refused ({})", name.split(' ').next().unwrap_or("")),
                        format!("page {} {:?} {name}: {error}", page + 1, short(&block.text)),
                    ),
                }
            }
        }
    }

    // Everything at once, then through a save.
    let mut typed: Vec<(u32, String)> = Vec::new();
    for page in 0..pages {
        let blocks = page_texts(id, page).unwrap_or_default();
        for text in blocks {
            let Ok(current) = guarded(|| pdf_canvas_text_blocks(id, page)) else {
                break;
            };
            let Some(block) = current.iter().find(|other| other.text == text) else {
                continue;
            };
            if block.refusal.is_some() {
                continue;
            }
            let new = if block.list_marker {
                "\u{2013}".to_string()
            } else {
                format!("{text} ✓ edited")
            };
            report.edits += 1;
            match guarded(|| {
                replace_pdf_canvas_text_block(id, block.element_ids.clone(), new.clone())
            }) {
                Ok(_) => typed.push((page, new)),
                Err(error) => report.problem(
                    "edit refused (all at once)",
                    format!("page {} {:?}: {error}", page + 1, short(&text)),
                ),
            }
        }
        let new_text = "A new paragraph, ₦1,200 for Ọ̀dà.".to_string();
        report.edits += 1;
        match guarded(|| {
            add_pdf_canvas_text(
                id,
                page,
                TitanPdfCanvasBounds {
                    left: 36.0,
                    top: 36.0,
                    width: 220.0,
                    height: 40.0,
                },
                new_text.clone(),
                None,
                11.0,
                0.0,
                None,
            )
        }) {
            Ok(_) => typed.push((page, new_text)),
            Err(error) => report.problem("add text", format!("page {}: {error}", page + 1)),
        }
    }
    // As the web app saves: words recognised on a scan are written into the
    // file as its text layer, so what a retype kept of them stays text.
    if recognised {
        if let Err(error) = guarded(|| persist_pdf_ocr_layer(id, (0..pages).collect())) {
            report.problem("save recognised words", error);
        }
    }
    let saved = match guarded(|| encode_document(id)) {
        Ok(encoded) => encoded.bytes,
        Err(error) => {
            report.problem("save", error);
            return report;
        }
    };
    if let Some(out) = out {
        let _ = std::fs::write(format!("{out}/{stem}-edited.pdf"), &saved);
    }
    let reopened = match guarded(|| open_document(saved.clone(), TitanFormat::Pdf, None)) {
        Ok(id) => id,
        Err(error) => {
            report.problem("reopen", error);
            return report;
        }
    };
    for page in 0..pages {
        draw(&saved, page, "after", &mut report);
        let after = page_texts(reopened, page).unwrap_or_default();
        let flat: Vec<String> = after
            .iter()
            .map(|text| text.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect();
        for (_, text) in typed.iter().filter(|(on, _)| *on == page) {
            let want = text.split_whitespace().collect::<Vec<_>>().join(" ");
            if !flat.iter().any(|have| have == &want) {
                report.problem(
                    "lost through save",
                    format!("page {} {:?}", page + 1, short(text)),
                );
            }
        }
    }
    println!(
        "  {} edits in {:.1} s, {} problems",
        report.edits,
        started.elapsed().as_secs_f64(),
        report.problems.values().map(Vec::len).sum::<usize>()
    );
    report
}

fn main() {
    let mut args = std::env::args().skip(1).peekable();
    let mut out: Option<String> = None;
    let mut files: Vec<(String, Option<TitanPdfOcrPageResult>)> = Vec::new();
    let mut ocr: Option<TitanPdfOcrPageResult> = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--fonts" => {
                let dir = std::path::PathBuf::from(args.next().expect("a fonts directory"));
                let manifest =
                    std::fs::read_to_string(dir.join("manifest.json")).expect("manifest.json");
                let files: Vec<String> = manifest
                    .split("\"file\":")
                    .skip(1)
                    .filter_map(|rest| rest.split('"').nth(1).map(str::to_string))
                    .collect();
                one_pdf::codec::pdf::fontset::SystemFonts::install(
                    one_pdf::codec::pdf::fontset::SystemFonts::from_faces(
                        files.iter().map(|file| (dir.join(file), 0, Vec::new())),
                    ),
                );
                println!("fallback fonts: {} faces", files.len());
            }
            "--out" => {
                let dir = args.next().expect("an output directory");
                std::fs::create_dir_all(&dir).unwrap();
                out = Some(dir);
            }
            "--ocr" => {
                let tsv = std::fs::read_to_string(args.next().expect("a words file")).unwrap();
                ocr = Some(recognition(&tsv));
            }
            _ => files.push((arg, ocr.take())),
        }
    }
    // A panic is reported by `guarded`; the default hook would print it again.
    std::panic::set_hook(Box::new(|_| {}));
    let reports: Vec<Report> = files
        .iter()
        .map(|(file, ocr)| sweep(file, out.as_deref(), ocr.clone()))
        .collect();

    println!("\n##### summary");
    let mut total = 0;
    for report in &reports {
        let count: usize = report.problems.values().map(Vec::len).sum();
        total += count;
        println!("{} — {} edits, {count} problems", report.file, report.edits);
        for (kind, details) in &report.problems {
            println!("    {kind}: {}", details.len());
        }
    }
    println!("TOTAL PROBLEMS: {total}");
}
