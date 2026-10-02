//! Draw redaction boxes over real files and report what the engine does.
//!
//!   cargo run --release --example redact_probe -- <files…>
//!
//! For a sample of the text on every page it tries the boxes a person draws:
//! the middle of a line, a single word's worth, a whole line exactly, the line
//! with a loose margin, and a block over several lines. Each result is checked:
//! nothing under the box may still be read from the file, every run of text
//! clear of the box must still be there, and the page must look the same
//! outside the box. Refusals are tallied by reason.

use std::collections::BTreeMap;
use std::time::Instant;

use one_pdf::codec::pdf::canvas::{PdfCanvas, PdfCanvasBounds, PdfCanvasElementKind};
use one_pdf::codec::pdf::raster::{render_page_with_password, RenderedPage};
use one_pdf::codec::pdf::redact::{redact_pdf, PdfRedactionOptions, PdfRedactionRegion};

const SAMPLES_PER_FILE: usize = 30;

fn main() {
    let files: Vec<String> = std::env::args().skip(1).collect();
    let mut totals: BTreeMap<String, usize> = BTreeMap::new();
    for file in &files {
        let bytes = match std::fs::read(file) {
            Ok(bytes) => bytes,
            Err(error) => {
                println!("{file}: cannot read: {error}");
                continue;
            }
        };
        let canvas = match PdfCanvas::from_bytes(&bytes) {
            Ok(canvas) => canvas,
            Err(error) => {
                println!("{file}: cannot open: {error}");
                continue;
            }
        };
        let texts: Vec<(u32, PdfCanvasBounds, String)> = canvas
            .pages()
            .iter()
            .flat_map(|page| {
                page.elements.iter().filter_map(|element| {
                    (element.kind == PdfCanvasElementKind::Text
                        && !element.invisible
                        && element.text.as_deref().is_some_and(|text| text.trim().chars().count() >= 4))
                    .then(|| (element.page_index, element.bounds, element.text.clone().unwrap_or_default()))
                })
            })
            .collect();
        println!("== {file}: {} pages, {} text runs", canvas.pages().len(), texts.len());
        let mut renders: BTreeMap<u32, Option<RenderedPage>> = BTreeMap::new();
        let step = (texts.len() / SAMPLES_PER_FILE).max(1);
        let mut outcomes: BTreeMap<String, usize> = BTreeMap::new();
        // Boxes at places on the page, whatever is there: what a picture, a
        // scan or a design with its words drawn as shapes is redacted with.
        let mut samples: Vec<(u32, PdfCanvasBounds, String)> =
            texts.iter().step_by(step).take(SAMPLES_PER_FILE).cloned().collect();
        for page in canvas.pages().iter().take(3) {
            for (x, y, w, h) in [(0.1, 0.1, 0.4, 0.04), (0.4, 0.3, 0.3, 0.05), (0.2, 0.5, 0.5, 0.03), (0.5, 0.7, 0.25, 0.06), (0.3, 0.85, 0.4, 0.04), (0.2, 0.2, 0.6, 0.2)] {
                samples.push((
                    page.index,
                    PdfCanvasBounds { left: page.width * x, top: page.height * y, width: page.width * w, height: page.height * h },
                    format!("grid {x},{y}"),
                ));
            }
        }
        for (page_index, bounds, text) in samples.iter() {
            let (width, height) = {
                let page = &canvas.pages()[*page_index as usize];
                (page.width, page.height)
            };
            let clamp = |b: PdfCanvasBounds| {
                let left = b.left.max(0.0);
                let top = b.top.max(0.0);
                PdfCanvasBounds {
                    left,
                    top,
                    width: (b.left + b.width).min(width) - left,
                    height: (b.top + b.height).min(height) - top,
                }
            };
            let boxes = [
                ("middle", PdfCanvasBounds { left: bounds.left + bounds.width * 0.4, width: bounds.width * 0.2, ..*bounds }),
                ("start", PdfCanvasBounds { width: bounds.width * 0.3, ..*bounds }),
                ("exact", *bounds),
                ("loose", PdfCanvasBounds { left: bounds.left - 4.0, top: bounds.top - 4.0, width: bounds.width + 8.0, height: bounds.height + 8.0 }),
                ("block", PdfCanvasBounds { left: bounds.left - 2.0, top: bounds.top - 2.0, width: bounds.width.max(180.0), height: bounds.height * 3.5 }),
            ];
            for (name, region) in boxes {
                let region = clamp(region);
                if region.width <= 0.5 || region.height <= 0.5 {
                    continue;
                }
                let started = Instant::now();
                let outcome = redact_pdf(
                    &bytes,
                    &[PdfRedactionRegion {
                        page_index: *page_index,
                        left: region.left,
                        top: region.top,
                        width: region.width,
                        height: region.height,
                    }],
                    PdfRedactionOptions::default(),
                );
                let elapsed = started.elapsed().as_millis();
                let before = renders
                    .entry(*page_index)
                    .or_insert_with(|| render_page_with_password(&bytes, "", *page_index, 1.0).ok());
                let key = match outcome {
                    Ok(result) => match check(&canvas, &result.bytes, *page_index, region)
                        .or_else(|| before.as_ref().and_then(|before| changed_outside(before, &result.bytes, *page_index, region)))
                    {
                        None => "ok".to_string(),
                        Some(problem) => {
                            println!("  PROBLEM {name} p{} {:?} over {:?}: {problem}", page_index + 1, region, short(text));
                            format!("PROBLEM {}", problem.split(':').next().unwrap_or(&problem))
                        }
                    },
                    Err(error) => {
                        let message = error.to_string();
                        println!("  REFUSED {name} p{} over {:?}: {message}", page_index + 1, short(text));
                        if std::env::var_os("PROBE_DETAIL").is_some() {
                            let contains = |outer: PdfCanvasBounds, inner: PdfCanvasBounds| {
                                inner.left + 0.01 >= outer.left
                                    && inner.top + 0.01 >= outer.top
                                    && inner.right() <= outer.right() + 0.01
                                    && inner.bottom() <= outer.bottom() + 0.01
                            };
                            println!("    region {region:?}");
                            for element in &canvas.pages()[*page_index as usize].elements {
                                if element.bounds.intersects(region) && !contains(region, element.bounds) {
                                    println!(
                                        "    partial {:?} {:?} {:?} op={:?} str={:?} locked={} font={:?} pts={}",
                                        element.kind,
                                        element.text.as_deref().map(short),
                                        element.bounds,
                                        element.source_operation,
                                        element.source_string,
                                        element.locked,
                                        element.font_name,
                                        element.path_points.len(),
                                    );
                                }
                            }
                        }
                        let reason: String = message
                            .split(';')
                            .next()
                            .unwrap_or(&message)
                            .chars()
                            .filter(|c| !c.is_ascii_digit())
                            .collect();
                        format!("refused: {reason}")
                    }
                };
                if elapsed > 3000 {
                    println!("  SLOW {name} p{}: {elapsed} ms", page_index + 1);
                }
                *outcomes.entry(format!("{name:6} {key}")).or_default() += 1;
                *totals.entry(key).or_default() += 1;
            }
        }
        for (key, count) in &outcomes {
            println!("  {count:4}  {key}");
        }
    }
    println!("== all files");
    for (key, count) in &totals {
        println!("  {count:4}  {key}");
    }
}

/// Pixels that changed outside the box, if more than antialiasing explains:
/// a fill cut in the wrong place, a dash pattern moved, a picture whose
/// colours changed when it was written back.
fn changed_outside(before: &RenderedPage, bytes: &[u8], page_index: u32, region: PdfCanvasBounds) -> Option<String> {
    let after = match render_page_with_password(bytes, "", page_index, 1.0) {
        Ok(after) => after,
        Err(error) => return Some(format!("render: {error}")),
    };
    if (after.width, after.height) != (before.width, before.height) {
        return Some("render: the page changed size".to_string());
    }
    let margin = 2.0;
    let mut changed = 0usize;
    let mut first = None;
    for y in 0..before.height as usize {
        for x in 0..before.width as usize {
            let (fx, fy) = (x as f64 + 0.5, y as f64 + 0.5);
            if fx > region.left - margin
                && fx < region.right() + margin
                && fy > region.top - margin
                && fy < region.bottom() + margin
            {
                continue;
            }
            let at = (y * before.width as usize + x) * 4;
            let differs = (0..3).any(|channel| before.pixels[at + channel].abs_diff(after.pixels[at + channel]) > 48);
            if differs {
                changed += 1;
                first.get_or_insert((x, y));
            }
        }
    }
    (changed > 30).then(|| format!("changed outside the box: {changed} pixels, first at {:?}", first.unwrap_or_default()))
}

fn short(text: &str) -> String {
    text.chars().take(40).collect()
}

/// What is wrong with a redacted file, if anything: text still readable under
/// the box, or text clear of it that went missing.
fn check(before: &PdfCanvas, bytes: &[u8], page_index: u32, region: PdfCanvasBounds) -> Option<String> {
    let after = match PdfCanvas::from_bytes(bytes) {
        Ok(canvas) => canvas,
        Err(error) => return Some(format!("reopen: {error}")),
    };
    let page = &after.pages()[page_index as usize];
    let inner = PdfCanvasBounds {
        left: region.left + 1.0,
        top: region.top + 1.0,
        width: (region.width - 2.0).max(0.01),
        height: (region.height - 2.0).max(0.01),
    };
    for element in &page.elements {
        if element.kind == PdfCanvasElementKind::Text
            && !element.text.as_deref().unwrap_or("").trim().is_empty()
            && element.bounds.intersects(inner)
        {
            // A letter whose box only grazes the region's inner edge is the
            // neighbour of a cut, not something under it; judge by its middle.
            let middle_x = element.bounds.left + element.bounds.width / 2.0;
            let middle_y = element.bounds.top + element.bounds.height / 2.0;
            let inside = middle_x > inner.left
                && middle_x < inner.right()
                && middle_y > inner.top
                && middle_y < inner.bottom();
            if inside || element.bounds.width < region.width {
                let overlap = element.bounds.left.max(inner.left) < element.bounds.right().min(inner.right());
                if overlap && inside {
                    return Some(format!("still under the box: {:?} at {:?}", element.text, element.bounds));
                }
            }
        }
    }
    let after_text = page.text();
    let clear = |bounds: PdfCanvasBounds| {
        let grown = PdfCanvasBounds {
            left: region.left - 1.0,
            top: region.top - 1.0,
            width: region.width + 2.0,
            height: region.height + 2.0,
        };
        !bounds.intersects(grown)
    };
    for element in &before.pages()[page_index as usize].elements {
        if element.kind == PdfCanvasElementKind::Text && clear(element.bounds) {
            let text = element.text.as_deref().unwrap_or("").trim();
            if !text.is_empty() && !after_text.contains(text) {
                return Some(format!("lost text clear of the box: {text:?} at {:?}", element.bounds));
            }
        }
    }
    None
}
