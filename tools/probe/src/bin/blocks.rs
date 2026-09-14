//! Print what a page holds: every kind of object on it, and the paragraphs the
//! block detector finds.

use std::collections::BTreeMap;

use one_pdf::codec::pdf::blocks::detect_text_blocks;
use one_pdf::PdfCanvas;

fn main() {
    let path = std::env::args().nth(1).expect("usage: blocks <file.pdf> [pages]");
    let pages: usize = std::env::args()
        .nth(2)
        .and_then(|value| value.parse().ok())
        .unwrap_or(3);
    let canvas = PdfCanvas::from_bytes(&std::fs::read(path).unwrap()).unwrap();
    for page in canvas.pages().iter().take(pages) {
        let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
        let mut invisible = 0usize;
        let mut locked = 0usize;
        let mut blank_text = 0usize;
        let mut tiny_paths = 0usize;
        for element in &page.elements {
            *kinds.entry(format!("{:?}", element.kind)).or_default() += 1;
            if element.invisible {
                invisible += 1;
            }
            if element.locked {
                locked += 1;
            }
            if element
                .text
                .as_deref()
                .is_some_and(|text| text.trim().is_empty())
            {
                blank_text += 1;
            }
            if format!("{:?}", element.kind) == "VectorPath"
                && (element.bounds.height <= 3.0 || element.bounds.width <= 3.0)
            {
                tiny_paths += 1;
            }
        }
        let start = std::time::Instant::now();
        let blocks = detect_text_blocks(page);
        println!(
            "\n== page {} ({:.0}x{:.0}pt): {} objects {:?}",
            page.index + 1,
            page.width,
            page.height,
            page.elements.len(),
            kinds
        );
        println!(
            "   invisible {invisible}, locked {locked}, whitespace-only runs {blank_text}, hairline paths {tiny_paths}"
        );
        println!(
            "   {} text blocks in {} ms",
            blocks.len(),
            start.elapsed().as_millis()
        );
        for block in &blocks {
            let text: String = block.text.chars().take(60).collect();
            println!(
                "  [{:>4}] x{:>5.1} y{:>5.1} w{:>5.1} h{:>5.1} lines {:>2} runs {:>3} {:>4.1}pt {:?}{}{} {:?}",
                block.id,
                block.bounds.left,
                block.bounds.top,
                block.bounds.width,
                block.bounds.height,
                block.lines.len(),
                block.element_ids.len(),
                block.font_size,
                block.alignment,
                if block.list_marker { " MARKER" } else { "" },
                if block.refusal.is_some() { " LOCKED" } else { "" },
                text
            );
        }
    }
}
