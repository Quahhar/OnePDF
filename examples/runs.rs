//! Print every text run a page draws, with what styles it.
//!
//! One line per run: its text, font resource and base font, size, where it
//! starts and ends, the gap to the next run on the same baseline, and the text
//! state it was drawn with (`Tc`, `Tw`, `Tz`, fill). Then every thin path on
//! the page: the rules an underline or a line through text is drawn as.
//!
//! Usage: `runs <file.pdf> [page]` (page counts from 1)

use one_pdf::codec::pdf::document::PdfDocument;
use one_pdf::codec::pdf::font::page_fonts;
use one_pdf::codec::pdf::page::pages;
use one_pdf::codec::pdf::text::{extract_page_text_with_forms, form_use_counts};

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("usage: runs <file.pdf> [page]");
    let page_number: usize = args.next().map_or(1, |value| value.parse().unwrap());
    let bytes = std::fs::read(&path).unwrap();
    let document = PdfDocument::parse(&bytes).expect("parse");
    let counts = form_use_counts(&document);
    let all = pages(&document);
    let page = &all[page_number - 1];
    let text = extract_page_text_with_forms(&document, page, &counts);
    let page_level = page_fonts(&document, &page.resources);

    let mut items: Vec<_> = text.items.iter().collect();
    items.sort_by(|a, b| {
        (-a.y)
            .partial_cmp(&-b.y)
            .unwrap()
            .then(a.x.partial_cmp(&b.x).unwrap())
    });
    for (index, item) in items.iter().enumerate() {
        let next = items
            .get(index + 1)
            .filter(|next| (next.y - item.y).abs() < 0.5);
        let gap = next.map(|next| next.x - item.end_x());
        let base = page_level
            .get(&item.font)
            .map(|font| font.base_font.clone())
            .unwrap_or_else(|| "(form font)".to_string());
        println!(
            "{:>8.2} {:>8.2}..{:<8.2} gap={:<7} {:>5.2}pt Tc={:<6.3} Tw={:<6.3} Tz={:<4.2} fill={:?} {}/{} {:?}",
            item.y,
            item.x,
            item.end_x(),
            gap.map_or("-".to_string(), |gap| format!("{gap:.2}")),
            item.size,
            item.character_spacing,
            item.word_spacing,
            item.horizontal_scale,
            item.fill.map(|fill| fill.map(|channel| (channel * 100.0).round() / 100.0)),
            item.font,
            base,
            item.text,
        );
    }
}
