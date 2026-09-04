//! Markdown (`.md`), as a *formatted* document rather than as plain text.
//!
//! **The editable text is the Markdown source itself**, byte for byte, exactly
//! as [`super::plain`] treats a `.txt`. That is deliberate and is the whole
//! reason the round trip is free: Markdown is a text format whose source is
//! what its author wrote and wants back, and an editor that showed rendered
//! prose would leave a user unable to type `**bold**`.
//!
//! What this module adds beyond plain text is a *reading* of that source into
//! [`FormattedParagraph`]s — the same model `docx_format.rs` produces — so the
//! renderer can show headings as headings, and so a `.md` can be converted to a
//! `.docx` and back without inventing a second document model.
//!
//! The subset is CommonMark's common core: ATX and Setext headings, emphasis
//! and strong emphasis, inline code, fenced and indented code, ordered and
//! unordered lists including nesting, block quotes, links, and thematic
//! breaks. Anything unrecognised stays as literal text, which is the correct
//! Markdown behaviour and means an unsupported extension is shown rather than
//! swallowed.

use super::ooxml::docx_format::{FormattedParagraph, FormattedRun, ParagraphFormat, RunFormat};
use super::{Codec, Decoded, FormatId, Residue};
use crate::core::encoding::{self, EncodingInfo, LineEnding};
use crate::core::error::Result;

/// Points, by heading level. Word's own Heading 1–6 sizes, so a converted
/// document looks like one a person made.
const HEADING_SIZES: [f32; 6] = [24.0, 18.0, 14.0, 12.0, 11.0, 10.0];
/// Points of indent per list nesting level.
const INDENT_STEP: f32 = 18.0;
/// The monospace face for code, chosen because it is the one Word uses and is
/// present on every platform Titan targets.
const CODE_FONT: &str = "Courier New";
/// Packed `0xRRGGBBAA`. The blue every reader expects a link to be.
const LINK_COLOR: u32 = 0x0563C1FF;

/// `frb(ignore)`: internal to the core, never crosses the bridge.
#[cfg_attr(feature = "bridge", flutter_rust_bridge::frb(ignore))]
pub struct MarkdownCodec;

impl Codec for MarkdownCodec {
    fn id(&self) -> FormatId {
        FormatId::Markdown
    }

    fn decode(&self, bytes: &[u8]) -> Result<Decoded> {
        let (text, encoding) = encoding::decode(bytes)?;
        let line_ending = encoding::detect_line_ending(&text);
        Ok(Decoded {
            text,
            encoding,
            line_ending,
            // The source *is* the model. Nothing is left unmodelled, so there
            // is nothing to preserve on the side.
            residue: Residue::empty(),
        })
    }

    fn encode(&self, text: &str, encoding: &EncodingInfo, _residue: &Residue) -> Result<Vec<u8>> {
        encoding::encode(text, encoding)
    }

    fn blank(&self) -> Result<Decoded> {
        Ok(Decoded {
            text: String::new(),
            encoding: EncodingInfo::utf8(),
            line_ending: LineEnding::Lf,
            residue: Residue::empty(),
        })
    }
}

/// Read Markdown source into formatted paragraphs.
///
/// The same model DOCX produces, which is what lets one renderer and one
/// converter serve both.
pub fn to_paragraphs(source: &str) -> Vec<FormattedParagraph> {
    let mut out = Vec::new();
    let lines: Vec<&str> = source.lines().collect();
    let mut index = 0;

    while index < lines.len() {
        let line = lines[index];

        // A fenced block ends at its matching fence, or at the end of the
        // document — an unterminated fence is common in a file still being
        // written, and swallowing the rest is what every reader does.
        if let Some(fence) = code_fence(line) {
            index += 1;
            while index < lines.len() && code_fence(lines[index]) != Some(fence) {
                out.push(code_paragraph(lines[index]));
                index += 1;
            }
            index += 1;
            continue;
        }

        if line.trim().is_empty() {
            index += 1;
            continue;
        }

        if is_thematic_break(line) {
            out.push(FormattedParagraph {
                runs: vec![FormattedRun {
                    // A rule has no text of its own; the style carries it. Kept
                    // as an empty paragraph so the block structure survives a
                    // round trip through the model.
                    text: String::new(),
                    format: RunFormat::default(),
                }],
                format: ParagraphFormat {
                    style_id: Some("HorizontalRule".to_string()),
                    ..Default::default()
                },
            });
            index += 1;
            continue;
        }

        // An indented code block: four spaces or a tab, and not a list
        // continuation.
        if line.starts_with("    ") || line.starts_with('\t') {
            out.push(code_paragraph(line.trim_start_matches(['\t', ' '])));
            index += 1;
            continue;
        }

        if let Some((level, content)) = atx_heading(line) {
            out.push(heading_paragraph(level, content));
            index += 1;
            continue;
        }

        // Setext: the underline decides, so it has to be looked at before the
        // line above is treated as a paragraph.
        if let Some(level) = lines.get(index + 1).and_then(|next| setext_level(next)) {
            out.push(heading_paragraph(level, line.trim()));
            index += 2;
            continue;
        }

        if let Some((depth, marker, content)) = list_item(line) {
            out.push(list_paragraph(depth, marker, content));
            index += 1;
            continue;
        }

        if let Some((depth, content)) = block_quote(line) {
            let mut paragraph = paragraph_of(content);
            paragraph.format.left_indent = Some(INDENT_STEP * depth as f32);
            paragraph.format.style_id = Some("Quote".to_string());
            for run in &mut paragraph.runs {
                run.format.italic = Some(true);
            }
            out.push(paragraph);
            index += 1;
            continue;
        }

        out.push(paragraph_of(line.trim_end()));
        index += 1;
    }

    out
}

/// Write formatted paragraphs back out as Markdown source.
///
/// The inverse of [`to_paragraphs`] for everything Markdown can say. Formatting
/// with no Markdown spelling — a colour, a font size that is not a heading — is
/// dropped rather than approximated, because inventing syntax for it would
/// produce a file that says something its author did not write.
pub fn from_paragraphs(paragraphs: &[FormattedParagraph]) -> String {
    let mut out = String::new();
    for paragraph in paragraphs {
        let style = paragraph.format.style_id.as_deref().unwrap_or("");
        if style == "HorizontalRule" {
            out.push_str("---\n\n");
            continue;
        }

        let body: String = paragraph.runs.iter().map(inline_markdown).collect();
        let body = body.trim().to_string();

        if let Some(level) = heading_level(style, paragraph) {
            // A heading is bold because it is a heading, and `#` already says
            // so — re-emitting that weight gives `# **Title**`. When *every*
            // run is bold the weight belongs to the heading; when only some
            // are, the rest is real emphasis inside it and is kept.
            let uniform = paragraph.runs.iter().all(|run| run.format.is_bold());
            let body: String = paragraph
                .runs
                .iter()
                .map(|run| {
                    if !uniform {
                        return inline_markdown(run);
                    }
                    let mut plain = run.clone();
                    plain.format.bold = None;
                    inline_markdown(&plain)
                })
                .collect();
            out.push_str(&"#".repeat(level as usize));
            out.push(' ');
            out.push_str(body.trim());
            out.push_str("\n\n");
            continue;
        }

        if style == "Quote" {
            out.push_str("> ");
            out.push_str(&body);
            out.push_str("\n\n");
            continue;
        }

        if style == "ListParagraph" || style == "ListNumber" {
            let depth = paragraph
                .format
                .left_indent
                .map(|indent| (indent / INDENT_STEP).round().max(0.0) as usize)
                .unwrap_or(0)
                .saturating_sub(1);
            out.push_str(&"  ".repeat(depth));
            out.push_str(if style == "ListNumber" { "1. " } else { "- " });
            out.push_str(&body);
            out.push('\n');
            continue;
        }

        if body.is_empty() {
            continue;
        }
        out.push_str(&body);
        out.push_str("\n\n");
    }
    // One trailing newline, not the two the block separator leaves behind.
    while out.ends_with("\n\n") {
        out.pop();
    }
    out
}

/// How a single run spells itself in Markdown.
fn inline_markdown(run: &FormattedRun) -> String {
    if run.text.is_empty() {
        return String::new();
    }
    let is_code = run
        .format
        .font
        .as_deref()
        .is_some_and(|font| font == CODE_FONT);
    // Code spans are literal: emphasis inside one is not emphasis, so the
    // markers would be shown rather than applied.
    if is_code {
        return format!("`{}`", run.text);
    }

    let mut out = run.text.clone();
    if run.format.is_bold() {
        out = format!("**{out}**");
    }
    if run.format.is_italic() {
        out = format!("*{out}*");
    }
    if let Some(url) = &run.format.link {
        out = format!("[{out}]({url})");
    }
    out
}

/// The heading level this paragraph represents, if it is one.
fn heading_level(style: &str, paragraph: &FormattedParagraph) -> Option<u8> {
    if let Some(digit) = style.strip_prefix("Heading") {
        if let Ok(level) = digit.trim().parse::<u8>() {
            if (1..=6).contains(&level) {
                return Some(level);
            }
        }
    }
    // A document that styles headings by size alone rather than by name is
    // common in files exported from design tools.
    let size = paragraph.runs.first()?.format.size?;
    if !paragraph.runs.iter().all(|run| run.format.is_bold()) {
        return None;
    }
    HEADING_SIZES
        .iter()
        .position(|heading| (heading - size).abs() < 0.5)
        .map(|index| index as u8 + 1)
}

fn heading_paragraph(level: u8, content: &str) -> FormattedParagraph {
    let mut paragraph = paragraph_of(content);
    let size = HEADING_SIZES[(level as usize - 1).min(HEADING_SIZES.len() - 1)];
    for run in &mut paragraph.runs {
        run.format.bold = Some(true);
        run.format.size = Some(size);
    }
    paragraph.format.style_id = Some(format!("Heading{level}"));
    paragraph.format.space_before = Some(size / 2.0);
    paragraph.format.space_after = Some(size / 4.0);
    paragraph
}

fn list_paragraph(depth: usize, ordered: bool, content: &str) -> FormattedParagraph {
    let mut paragraph = paragraph_of(content);
    paragraph.format.left_indent = Some(INDENT_STEP * (depth as f32 + 1.0));
    paragraph.format.style_id = Some(
        if ordered {
            "ListNumber"
        } else {
            "ListParagraph"
        }
        .to_string(),
    );
    paragraph
}

fn code_paragraph(line: &str) -> FormattedParagraph {
    FormattedParagraph {
        runs: vec![FormattedRun {
            text: line.to_string(),
            format: RunFormat {
                font: Some(CODE_FONT.to_string()),
                ..Default::default()
            },
        }],
        format: ParagraphFormat {
            style_id: Some("Code".to_string()),
            ..Default::default()
        },
    }
}

/// Split one line of Markdown into runs carrying emphasis, code and links.
fn paragraph_of(line: &str) -> FormattedParagraph {
    FormattedParagraph {
        runs: inline_runs(line),
        format: ParagraphFormat::default(),
    }
}

fn inline_runs(line: &str) -> Vec<FormattedRun> {
    let mut runs: Vec<FormattedRun> = Vec::new();
    let mut plain = String::new();
    let characters: Vec<char> = line.chars().collect();
    let mut index = 0;

    let flush = |plain: &mut String, runs: &mut Vec<FormattedRun>| {
        if !plain.is_empty() {
            runs.push(FormattedRun {
                text: std::mem::take(plain),
                format: RunFormat::default(),
            });
        }
    };

    while index < characters.len() {
        // Backslash escapes the next character, which is how a literal
        // asterisk is written.
        if characters[index] == '\\' && index + 1 < characters.len() {
            plain.push(characters[index + 1]);
            index += 2;
            continue;
        }

        if characters[index] == '`' {
            if let Some(end) = find_from(&characters, index + 1, '`') {
                flush(&mut plain, &mut runs);
                runs.push(FormattedRun {
                    text: characters[index + 1..end].iter().collect(),
                    format: RunFormat {
                        font: Some(CODE_FONT.to_string()),
                        ..Default::default()
                    },
                });
                index = end + 1;
                continue;
            }
        }

        if characters[index] == '[' {
            if let Some((text, url, next)) = link_at(&characters, index) {
                flush(&mut plain, &mut runs);
                for mut run in inline_runs(&text) {
                    run.format.link = Some(url.clone());
                    run.format.color = Some(LINK_COLOR);
                    runs.push(run);
                }
                index = next;
                continue;
            }
        }

        // Longest marker first: `**` must be tried before `*`, or strong
        // emphasis reads as emphasis wrapping an empty span.
        if let Some((inner, next, bold, italic)) = emphasis_at(&characters, index) {
            flush(&mut plain, &mut runs);
            for mut run in inline_runs(&inner) {
                // Only what this marker means is set, so nesting layers rather
                // than overwrites: the inner run keeps the emphasis it already
                // carries.
                if bold {
                    run.format.bold = Some(true);
                }
                if italic {
                    run.format.italic = Some(true);
                }
                runs.push(run);
            }
            index = next;
            continue;
        }

        plain.push(characters[index]);
        index += 1;
    }
    flush(&mut plain, &mut runs);
    runs
}

/// An emphasis span beginning at `index`: its content, where it ends, and what
/// it means.
fn emphasis_at(characters: &[char], index: usize) -> Option<(String, usize, bool, bool)> {
    for (marker, bold, italic) in [
        ("***", true, true),
        ("___", true, true),
        ("**", true, false),
        ("__", true, false),
        ("*", false, true),
        ("_", false, true),
    ] {
        if !starts_with_at(characters, index, marker) {
            continue;
        }
        let width = marker.chars().count();
        let Some(end) = find_marker(characters, index + width, marker) else {
            continue;
        };
        if end == index + width {
            // `**` immediately followed by `**` is empty, not emphasis.
            continue;
        }
        let inner: String = characters[index + width..end].iter().collect();
        return Some((inner, end + width, bold, italic));
    }
    None
}

fn starts_with_at(characters: &[char], index: usize, marker: &str) -> bool {
    let marker: Vec<char> = marker.chars().collect();
    characters.len() >= index + marker.len()
        && characters[index..index + marker.len()] == marker[..]
}

fn find_marker(characters: &[char], from: usize, marker: &str) -> Option<usize> {
    let width = marker.chars().count();
    (from..characters.len().saturating_sub(width - 1))
        .find(|&index| starts_with_at(characters, index, marker))
}

fn find_from(characters: &[char], from: usize, needle: char) -> Option<usize> {
    (from..characters.len()).find(|&index| characters[index] == needle)
}

/// A `[text](url)` beginning at `index`, and where it ends.
fn link_at(characters: &[char], index: usize) -> Option<(String, String, usize)> {
    let close = find_from(characters, index + 1, ']')?;
    if characters.get(close + 1) != Some(&'(') {
        return None;
    }
    let end = find_from(characters, close + 2, ')')?;
    let text: String = characters[index + 1..close].iter().collect();
    let url: String = characters[close + 2..end].iter().collect();
    Some((text, url, end + 1))
}

fn atx_heading(line: &str) -> Option<(u8, &str)> {
    let trimmed = line.trim_start();
    let hashes = trimmed.chars().take_while(|c| *c == '#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = &trimmed[hashes..];
    // `#hashtag` is not a heading: ATX requires a space after the hashes.
    if !rest.starts_with(' ') && !rest.is_empty() {
        return None;
    }
    // A closing run of hashes is decoration, not content.
    Some((hashes as u8, rest.trim().trim_end_matches('#').trim_end()))
}

fn setext_level(line: &str) -> Option<u8> {
    let trimmed = line.trim();
    if trimmed.len() >= 2 && trimmed.chars().all(|c| c == '=') {
        return Some(1);
    }
    if trimmed.len() >= 2 && trimmed.chars().all(|c| c == '-') {
        return Some(2);
    }
    None
}

fn is_thematic_break(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.len() < 3 {
        return false;
    }
    ['-', '*', '_']
        .iter()
        .any(|marker| trimmed.chars().all(|c| c == *marker))
}

/// A list item: its nesting depth, whether it is numbered, and its content.
fn list_item(line: &str) -> Option<(usize, bool, &str)> {
    let indent = line.len() - line.trim_start().len();
    let trimmed = line.trim_start();
    // Two spaces per level is the common convention; four is also seen, and
    // dividing by two treats it as two levels, which nests the same way.
    let depth = indent / 2;

    for marker in ['-', '*', '+'] {
        if let Some(rest) = trimmed.strip_prefix(marker) {
            if rest.starts_with(' ') {
                return Some((depth, false, rest.trim_start()));
            }
        }
    }

    let digits = trimmed.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 {
        let rest = &trimmed[digits..];
        for separator in [". ", ") "] {
            if let Some(content) = rest.strip_prefix(separator) {
                return Some((depth, true, content));
            }
        }
    }
    None
}

/// A block quote's nesting depth and its content.
fn block_quote(line: &str) -> Option<(usize, &str)> {
    let mut rest = line.trim_start();
    let mut depth = 0;
    while let Some(inner) = rest.strip_prefix('>') {
        depth += 1;
        rest = inner.trim_start();
    }
    (depth > 0).then_some((depth, rest))
}

/// The fence character and length, if this line opens or closes a code fence.
fn code_fence(line: &str) -> Option<(char, usize)> {
    let trimmed = line.trim_start();
    for marker in ['`', '~'] {
        let count = trimmed.chars().take_while(|c| *c == marker).count();
        if count >= 3 {
            return Some((marker, count));
        }
    }
    None
}
