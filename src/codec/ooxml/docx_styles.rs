//! `word/styles.xml`: named styles and document defaults.
//!
//! Most real documents carry very little direct formatting. A heading is not
//! bold-24pt in the body XML; it is `<w:pStyle w:val="Heading1"/>`, and the
//! appearance lives in `styles.xml`. Without resolving that, every document
//! built the way Word intends renders as undifferentiated body text.
//!
//! # Resolution order
//!
//! Lowest priority first, each layer overriding the one before:
//!
//! 1. `w:docDefaults`: the document-wide baseline
//! 2. the named style's **`w:basedOn` ancestors**, outermost first
//! 3. the named style itself
//! 4. direct formatting on the paragraph or run
//!
//! Step 2 is why a style table cannot be a flat lookup: `Heading1` is typically
//! based on `Normal`, and a chain several deep is common.

use std::collections::HashMap;

use quick_xml::events::Event;
use quick_xml::Reader;

use super::docx_format::{apply_run_property, ParagraphFormat, RunFormat};
use crate::core::error::{CoreError, Result};

/// The part holding named styles.
pub const STYLES_PART: &str = "word/styles.xml";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Style {
    pub id: String,
    /// Human-readable name, e.g. "heading 1".
    pub name: Option<String>,
    /// The style this one inherits from.
    pub based_on: Option<String>,
    pub run: RunFormat,
    pub paragraph: ParagraphFormat,
}

#[derive(Debug, Clone, Default)]
pub struct StyleTable {
    pub default_run: RunFormat,
    pub default_paragraph: ParagraphFormat,
    styles: HashMap<String, Style>,
}

impl StyleTable {
    pub fn get(&self, id: &str) -> Option<&Style> {
        self.styles.get(id)
    }

    pub fn len(&self) -> usize {
        self.styles.len()
    }

    pub fn is_empty(&self) -> bool {
        self.styles.is_empty()
    }

    /// Fully resolved formatting for a style id, following `basedOn`.
    ///
    /// Cycles are possible in malformed files, so the walk is depth-limited
    /// rather than recursive-until-it-stops: a corrupt document should render
    /// oddly, not hang the app.
    pub fn resolve(&self, style_id: Option<&str>) -> (RunFormat, ParagraphFormat) {
        let mut chain: Vec<&Style> = Vec::new();
        let mut current = style_id.and_then(|id| self.styles.get(id));
        let mut guard = 0;

        while let Some(style) = current {
            if chain.iter().any(|s| s.id == style.id) {
                break; // cycle
            }
            chain.push(style);
            guard += 1;
            if guard > 32 {
                break;
            }
            current = style.based_on.as_deref().and_then(|id| self.styles.get(id));
        }

        // Ancestors first, so nearer styles override further ones.
        let mut run = self.default_run.clone();
        let mut paragraph = self.default_paragraph.clone();
        for style in chain.iter().rev() {
            run = style.run.over(&run);
            paragraph = style.paragraph.over(&paragraph);
        }
        (run, paragraph)
    }
}

/// Parse `word/styles.xml`.
pub fn parse_styles(styles_xml: &[u8]) -> Result<StyleTable> {
    let mut reader = Reader::from_reader(styles_xml);
    reader.config_mut().trim_text(false);

    let mut table = StyleTable::default();
    let mut buffer = Vec::new();

    let mut current: Option<Style> = None;
    let mut in_doc_defaults = false;
    let mut in_run_properties = false;
    let mut in_paragraph_properties = false;

    loop {
        match reader.read_event_into(&mut buffer) {
            Ok(ref event @ (Event::Start(ref element) | Event::Empty(ref element))) => {
                let self_closing = matches!(event, Event::Empty(_));
                let name = local_name(element.name().as_ref()).to_vec();

                // Where do parsed properties land: a named style, or the
                // document defaults?
                match name.as_slice() {
                    b"docDefaults" if !self_closing => in_doc_defaults = true,
                    b"style" if !self_closing => {
                        current = Some(Style {
                            id: attribute_string(element, b"styleId").unwrap_or_default(),
                            ..Default::default()
                        });
                    }
                    b"name" => {
                        if let Some(style) = current.as_mut() {
                            style.name = attribute_string(element, b"val");
                        }
                    }
                    b"basedOn" => {
                        if let Some(style) = current.as_mut() {
                            style.based_on = attribute_string(element, b"val");
                        }
                    }
                    b"rPr" if !self_closing => in_run_properties = true,
                    b"pPr" if !self_closing => in_paragraph_properties = true,
                    _ => {
                        let run = match (current.as_mut(), in_doc_defaults) {
                            (Some(style), _) => Some(&mut style.run),
                            (None, true) => Some(&mut table.default_run),
                            _ => None,
                        };
                        if in_run_properties {
                            if let Some(run) = run {
                                apply_run_property(run, &name, element);
                            }
                        } else if in_paragraph_properties {
                            let paragraph = match (current.as_mut(), in_doc_defaults) {
                                (Some(style), _) => Some(&mut style.paragraph),
                                (None, true) => Some(&mut table.default_paragraph),
                                _ => None,
                            };
                            if let Some(paragraph) = paragraph {
                                apply_paragraph_property(paragraph, &name, element);
                            }
                        }
                    }
                }
            }
            Ok(Event::End(element)) => match local_name(element.name().as_ref()) {
                b"docDefaults" => in_doc_defaults = false,
                b"rPr" => in_run_properties = false,
                b"pPr" => in_paragraph_properties = false,
                b"style" => {
                    if let Some(style) = current.take() {
                        if !style.id.is_empty() {
                            table.styles.insert(style.id.clone(), style);
                        }
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(CoreError::Decode(format!(
                    "malformed styles.xml at byte {}: {e}",
                    reader.buffer_position()
                )))
            }
            _ => {}
        }
        buffer.clear();
    }

    Ok(table)
}

pub(super) fn apply_paragraph_property(
    paragraph: &mut ParagraphFormat,
    name: &[u8],
    element: &quick_xml::events::BytesStart<'_>,
) {
    match name {
        // Without it no paragraph of a converted Word file knew its style,
        // and every heading came out as body text (until 2026-10-10).
        b"pStyle" => paragraph.style_id = attribute_string(element, b"val"),
        b"jc" => {
            paragraph.align = attribute_string(element, b"val").and_then(|v| match v.as_str() {
                "center" => Some(crate::render::TextAlign::Center),
                "right" | "end" => Some(crate::render::TextAlign::End),
                "both" | "distribute" => Some(crate::render::TextAlign::Justified),
                "left" | "start" => Some(crate::render::TextAlign::Start),
                _ => None,
            });
        }
        b"ind" => {
            if let Some(v) =
                attribute_f32(element, b"left").or_else(|| attribute_f32(element, b"start"))
            {
                paragraph.left_indent = Some(v / 20.0);
            }
            if let Some(v) =
                attribute_f32(element, b"right").or_else(|| attribute_f32(element, b"end"))
            {
                paragraph.right_indent = Some(v / 20.0);
            }
            if let Some(v) = attribute_f32(element, b"firstLine") {
                paragraph.first_line_indent = Some(v / 20.0);
            }
            if let Some(v) = attribute_f32(element, b"hanging") {
                paragraph.hanging_indent = Some(v / 20.0);
            }
        }
        b"ilvl" => {
            let numbering = paragraph.numbering.get_or_insert_default();
            numbering.level =
                attribute_string(element, b"val").and_then(|value| value.parse::<u8>().ok());
        }
        b"numId" => {
            let numbering = paragraph.numbering.get_or_insert_default();
            numbering.num_id =
                attribute_string(element, b"val").and_then(|value| value.parse::<i64>().ok());
        }
        b"spacing" => {
            if let Some(v) = attribute_f32(element, b"before") {
                paragraph.space_before = Some(v / 20.0);
            }
            if let Some(v) = attribute_f32(element, b"after") {
                paragraph.space_after = Some(v / 20.0);
            }
            if let Some(line) = attribute_f32(element, b"line") {
                let rule =
                    attribute_string(element, b"lineRule").unwrap_or_else(|| "auto".to_string());
                if rule == "auto" {
                    paragraph.line_multiple = Some(line / 240.0);
                } else {
                    paragraph.line_exact = Some(line / 20.0);
                }
            }
        }
        _ => {}
    }
}

fn attribute_string(element: &quick_xml::events::BytesStart<'_>, name: &[u8]) -> Option<String> {
    element.attributes().flatten().find_map(|attribute| {
        (local_name(attribute.key.as_ref()) == name)
            .then(|| String::from_utf8_lossy(&attribute.value).into_owned())
    })
}

fn attribute_f32(element: &quick_xml::events::BytesStart<'_>, name: &[u8]) -> Option<f32> {
    attribute_string(element, name).and_then(|v| v.parse().ok())
}

fn local_name(qualified: &[u8]) -> &[u8] {
    match qualified.iter().position(|b| *b == b':') {
        Some(i) => &qualified[i + 1..],
        None => qualified,
    }
}
