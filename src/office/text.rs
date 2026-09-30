//! A PDF's words as plain text or Markdown, in reading order.

use super::reading::{body_size, Item, Page, TextBlock};
use crate::core::convert::Converted;

/// How much larger than the body text a short block has to be to read as a
/// heading, per level.
const HEADING_STEPS: [f64; 3] = [1.6, 1.3, 1.12];
/// A heading is a line or two, not a paragraph set large.
const HEADING_MAX_CHARACTERS: usize = 200;

fn scanned_note(pages: &[Page]) -> Option<String> {
    let scans: Vec<String> = pages
        .iter()
        .filter(|page| page.unrecognised_scan)
        .map(|page| (page.index + 1).to_string())
        .collect();
    (!scans.is_empty()).then(|| {
        format!(
            "{} {} a picture of text whose words have not been recognised, so {} no text here. Run OCR first to include {}.",
            if scans.len() == 1 { "Page" } else { "Pages" },
            if scans.len() == 1 {
                format!("{} is", scans[0])
            } else {
                format!("{} are", super::name_list(&scans, 8))
            },
            if scans.len() == 1 { "it has" } else { "they have" },
            if scans.len() == 1 { "its words" } else { "their words" },
        )
    })
}

fn picture_note(pages: &[Page]) -> Option<String> {
    let count: usize = pages.iter().map(|page| page.pictures.len()).sum();
    (count > 0).then(|| {
        format!(
            "{} {} left out: text holds only words.",
            count,
            if count == 1 { "picture was" } else { "pictures were" }
        )
    })
}

/// The words of every page, a blank line between paragraphs and a form feed
/// between pages: the character that means "new page" in a text file.
pub fn plain(pages: &[Page]) -> Converted {
    let mut out = String::new();
    for (number, page) in pages.iter().enumerate() {
        if number > 0 {
            out.push_str("\n\u{000C}\n");
        }
        let mut first = true;
        for band in page.arrange() {
            for column in band {
                for item in column {
                    if let Item::Block(index) = item {
                        let block = &page.blocks[index];
                        if !first {
                            out.push_str("\n\n");
                        }
                        first = false;
                        if let Some(marker) = &block.marker {
                            out.push_str(marker);
                            out.push(' ');
                        }
                        out.push_str(block.text.trim_end());
                    }
                }
            }
        }
    }
    out.push('\n');
    let mut notes = vec!["Plain text has no fonts, sizes or positions, so only the words were kept.".to_string()];
    notes.extend(picture_note(pages));
    notes.extend(scanned_note(pages));
    Converted {
        bytes: out.into_bytes(),
        notes,
    }
}

/// The document as Markdown: headings from text set larger than the body,
/// bold and italic kept, lists as lists, and cells side by side as tables.
pub fn markdown(pages: &[Page]) -> Converted {
    let body = body_size(pages.iter().flat_map(|page| page.blocks.iter()));
    let mut out = String::new();
    let mut table_width: Option<usize> = None;
    for page in pages {
        for band in page.arrange() {
            // A row of cells, each one block: one line of a table.
            let cells: Option<Vec<&TextBlock>> = (band.len() >= 2)
                .then(|| {
                    band.iter()
                        .map(|column| match column.as_slice() {
                            [Item::Block(index)] => Some(&page.blocks[*index]),
                            _ => None,
                        })
                        .collect()
                })
                .flatten();
            if let Some(cells) = cells {
                if table_width != Some(cells.len()) {
                    if table_width.is_some() {
                        out.push('\n');
                    }
                    out.push('\n');
                    out.push_str(&table_row(&cells));
                    out.push_str(&format!("|{}\n", " --- |".repeat(cells.len())));
                    table_width = Some(cells.len());
                } else {
                    out.push_str(&table_row(&cells));
                }
                continue;
            }
            if table_width.take().is_some() {
                out.push('\n');
            }
            for column in band {
                for item in column {
                    let Item::Block(index) = item else {
                        continue;
                    };
                    out.push('\n');
                    out.push_str(&markdown_block(&page.blocks[index], body));
                    out.push('\n');
                }
            }
        }
    }
    let mut notes = vec![
        "Markdown keeps headings, bold, italic, lists and simple tables; fonts, colours and positions on the page are not kept."
            .to_string(),
    ];
    notes.extend(picture_note(pages));
    notes.extend(scanned_note(pages));
    Converted {
        bytes: out.trim_start().to_string().into_bytes(),
        notes,
    }
}

fn table_row(cells: &[&TextBlock]) -> String {
    let mut row = String::from("|");
    for cell in cells {
        row.push(' ');
        row.push_str(&inline(cell).replace('\n', " ").replace('|', "\\|"));
        row.push_str(" |");
    }
    row.push('\n');
    row
}

fn markdown_block(block: &TextBlock, body: f64) -> String {
    if let Some(marker) = &block.marker {
        let ordered = marker
            .trim_end_matches(['.', ')'])
            .chars()
            .all(|character| character.is_ascii_digit())
            && !marker.is_empty();
        let prefix = if ordered { format!("{} ", normalise_number(marker)) } else { "- ".to_string() };
        return format!("{prefix}{}", inline(block).replace('\n', " "));
    }
    let characters = block.text.chars().count();
    if characters <= HEADING_MAX_CHARACTERS {
        let ratio = block.font_size / body.max(1.0);
        if let Some(level) = HEADING_STEPS.iter().position(|step| ratio >= *step) {
            let text: String = block.text.split_whitespace().collect::<Vec<_>>().join(" ");
            return format!("{} {}", "#".repeat(level + 1), escape(&text));
        }
    }
    inline(block).replace('\n', "  \n")
}

/// `3)` and `3.` both become `3.`, the one ordered-list form every reader of
/// Markdown agrees on.
fn normalise_number(marker: &str) -> String {
    format!("{}.", marker.trim_end_matches(['.', ')']))
}

/// A block's runs with bold and italic marked.
fn inline(block: &TextBlock) -> String {
    let mut out = String::new();
    for run in &block.runs {
        let text = escape(&run.text);
        let trimmed = text.trim();
        if trimmed.is_empty() || (!run.bold && !run.italic) {
            out.push_str(&text);
            continue;
        }
        let mark = match (run.bold, run.italic) {
            (true, true) => "***",
            (true, false) => "**",
            _ => "*",
        };
        // Emphasis has to hug the words: `** word**` is not bold.
        let leading = &text[..text.len() - text.trim_start().len()];
        let trailing = &text[text.trim_end().len()..];
        out.push_str(leading);
        out.push_str(mark);
        out.push_str(trimmed);
        out.push_str(mark);
        out.push_str(trailing);
    }
    out
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (index, character) in text.chars().enumerate() {
        match character {
            '\\' | '*' | '_' | '`' | '[' | ']' | '<' | '>' => {
                out.push('\\');
                out.push(character);
            }
            '#' | '-' | '+' if index == 0 => {
                out.push('\\');
                out.push(character);
            }
            other => out.push(other),
        }
    }
    out
}
