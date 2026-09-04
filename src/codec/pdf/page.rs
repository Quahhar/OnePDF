//! The page tree, flattened.
//!
//! Pages are leaves of a tree of `/Pages` nodes, and four attributes —
//! `/Resources`, `/MediaBox`, `/CropBox`, `/Rotate` — are **inheritable**: a
//! page that does not state one takes it from the nearest ancestor that does.
//! A reader that looks only at the page dictionary finds no resources on most
//! files produced by LaTeX, and therefore no fonts, and therefore no text.
//!
//! The tree is also not guaranteed to be a tree. A `/Kids` array can point back
//! at an ancestor, so the walk carries a visited set; without one a malformed
//! file hangs the app.

use super::document::PdfDocument;
use super::object::{Dictionary, Object, ObjectId};
use crate::core::error::{CoreError, Result};

/// A rectangle in PDF user space, normalised so `x0 <= x1` and `y0 <= y1`.
///
/// The origin is the **bottom** left and y grows upward — the opposite of every
/// screen coordinate system, which is the single most common source of
/// upside-down PDF rendering.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

impl Rect {
    pub const LETTER: Rect = Rect {
        x0: 0.0,
        y0: 0.0,
        x1: 612.0,
        y1: 792.0,
    };

    pub fn width(&self) -> f64 {
        self.x1 - self.x0
    }

    pub fn height(&self) -> f64 {
        self.y1 - self.y0
    }

    fn from_object(document: &PdfDocument, object: &Object) -> Option<Rect> {
        let items = document.resolve(object).as_array()?;
        if items.len() < 4 {
            return None;
        }
        let values: Vec<f64> = items
            .iter()
            .take(4)
            .map(|item| document.resolve(item).as_f64().unwrap_or(0.0))
            .collect();
        Some(Rect {
            x0: values[0].min(values[2]),
            y0: values[1].min(values[3]),
            x1: values[0].max(values[2]),
            y1: values[1].max(values[3]),
        })
    }
}

/// One page, with its inherited attributes already resolved.
#[derive(Debug, Clone)]
pub struct Page {
    /// Zero-based position in the document.
    pub index: usize,
    pub id: Option<ObjectId>,
    pub dict: Dictionary,
    /// The full sheet.
    pub media_box: Rect,
    /// The visible area, which is what a viewer shows. Defaults to the media
    /// box, and is what page size should be measured from.
    pub crop_box: Rect,
    /// Clockwise rotation in degrees, always a multiple of 90.
    pub rotate: i32,
    /// Scale from default user-space units to points (`/UserUnit`, default 1).
    pub user_unit: f64,
    pub resources: Dictionary,
}

impl Page {
    /// Displayed size, in points, after rotation.
    pub fn display_size(&self) -> (f64, f64) {
        let (width, height) = (
            self.crop_box.width() * self.user_unit,
            self.crop_box.height() * self.user_unit,
        );
        if self.rotate % 180 == 0 {
            (width, height)
        } else {
            (height, width)
        }
    }
}

/// Attributes carried down the tree.
#[derive(Debug, Clone, Default)]
struct Inherited {
    resources: Option<Dictionary>,
    media_box: Option<Rect>,
    crop_box: Option<Rect>,
    rotate: Option<i32>,
}

impl Inherited {
    fn extend(&self, document: &PdfDocument, node: &Dictionary) -> Inherited {
        Inherited {
            resources: document
                .resolve_in(node, "Resources")
                .and_then(Object::as_dict)
                .cloned()
                .or_else(|| self.resources.clone()),
            media_box: node
                .get("MediaBox")
                .and_then(|value| Rect::from_object(document, value))
                .or(self.media_box),
            crop_box: node
                .get("CropBox")
                .and_then(|value| Rect::from_object(document, value))
                .or(self.crop_box),
            rotate: document
                .resolve_in(node, "Rotate")
                .and_then(Object::as_i64)
                .map(|value| value as i32)
                .or(self.rotate),
        }
    }
}

/// Every page, in document order.
pub fn pages(document: &PdfDocument) -> Vec<Page> {
    let mut out = Vec::new();
    let Some(catalog) = document.catalog() else {
        return out;
    };
    let Some(root) = catalog.get("Pages") else {
        // Some damaged files have no page tree but do have page objects.
        return recover_pages(document);
    };
    let root_id = root.as_reference();
    let Some(root_dict) = document.resolve(root).as_dict().cloned() else {
        return recover_pages(document);
    };

    let mut visited = std::collections::HashSet::new();
    if let Some(id) = root_id {
        visited.insert(id);
    }
    walk(
        document,
        &root_dict,
        root_id,
        &Inherited::default(),
        &mut visited,
        0,
        &mut out,
    );

    if out.is_empty() {
        return recover_pages(document);
    }
    out
}

fn walk(
    document: &PdfDocument,
    node: &Dictionary,
    id: Option<ObjectId>,
    inherited: &Inherited,
    visited: &mut std::collections::HashSet<ObjectId>,
    depth: usize,
    out: &mut Vec<Page>,
) {
    // A page tree deeper than this is a loop or an attack, not a document.
    if depth > 64 {
        return;
    }
    let inherited = inherited.extend(document, node);

    let kids = document.resolve_in(node, "Kids").and_then(Object::as_array);
    let is_page = node.type_name() == Some("Page") || (kids.is_none() && node.contains("Contents"));

    if is_page {
        out.push(finish_page(node.clone(), id, &inherited, out.len()));
        return;
    }

    let Some(kids) = kids else {
        return;
    };
    for kid in kids {
        let kid_id = kid.as_reference();
        if let Some(kid_id) = kid_id {
            if !visited.insert(kid_id) {
                continue;
            }
        }
        let Some(kid_dict) = document.resolve(kid).as_dict().cloned() else {
            continue;
        };
        walk(
            document,
            &kid_dict,
            kid_id,
            &inherited,
            visited,
            depth + 1,
            out,
        );
    }
}

/// Collect `/Type /Page` objects directly when the tree is unusable.
///
/// Order is by object number, which is what the producer almost always used,
/// and is far better than reporting a document with no pages at all.
fn recover_pages(document: &PdfDocument) -> Vec<Page> {
    let mut found: Vec<(ObjectId, Dictionary)> = Vec::new();
    for (id, object) in document.objects() {
        let Some(dict) = object.as_dict() else {
            continue;
        };
        if dict.type_name() == Some("Page") {
            found.push((id, dict.clone()));
        }
    }
    found.sort_by_key(|(id, _)| *id);

    found
        .into_iter()
        .enumerate()
        .map(|(index, (id, dict))| {
            let inherited = Inherited::default().extend(document, &dict);
            finish_page(dict, Some(id), &inherited, index)
        })
        .collect()
}

fn finish_page(
    dict: Dictionary,
    id: Option<ObjectId>,
    inherited: &Inherited,
    index: usize,
) -> Page {
    let media_box = inherited.media_box.unwrap_or(Rect::LETTER);
    // A crop box larger than the media box is meaningless; the spec says to
    // intersect them.
    let crop_box = inherited
        .crop_box
        .map(|crop| Rect {
            x0: crop.x0.max(media_box.x0),
            y0: crop.y0.max(media_box.y0),
            x1: crop.x1.min(media_box.x1),
            y1: crop.y1.min(media_box.y1),
        })
        .filter(|crop| crop.width() > 0.0 && crop.height() > 0.0)
        .unwrap_or(media_box);
    let user_unit = dict
        .get("UserUnit")
        .and_then(Object::as_f64)
        .filter(|value| value.is_finite() && (1.0..=75_000.0).contains(value))
        .unwrap_or(1.0);

    Page {
        index,
        id,
        dict,
        media_box,
        crop_box,
        // Normalise to 0/90/180/270: negative and out-of-range values occur.
        rotate: inherited.rotate.unwrap_or(0).rem_euclid(360) / 90 * 90,
        user_unit,
        resources: inherited.resources.clone().unwrap_or_default(),
    }
}

/// A page's content, with its several streams concatenated.
///
/// `/Contents` may be an array, and the split between its parts is arbitrary —
/// an operator's operands can even straddle two of them. Joining with a newline
/// before parsing is what the spec requires and what makes such files work.
pub fn page_content(document: &PdfDocument, page: &Page) -> Vec<u8> {
    let Some(contents) = page.dict.get("Contents") else {
        return Vec::new();
    };
    let resolved = document.resolve(contents);

    match resolved {
        Object::Array(items) => {
            let mut out = Vec::new();
            for item in items {
                if let Some(data) = document.stream_data(item) {
                    out.extend_from_slice(&data);
                    out.push(b'\n');
                }
            }
            out
        }
        _ => document.stream_data(contents).unwrap_or_default(),
    }
}

/// A page's complete decoded content for an operation that will replace its
/// `/Contents`. Viewing remains tolerant through [`page_content`], but editing
/// must fail if even one stream cannot be decoded: otherwise the replacement
/// would make that unrecognised drawing program disappear from the newest
/// revision.
pub fn page_content_checked(document: &PdfDocument, page: &Page) -> Result<Vec<u8>> {
    let Some(contents) = page.dict.get("Contents") else {
        return Ok(Vec::new());
    };
    match document.resolve(contents) {
        Object::Array(items) => {
            let mut out = Vec::new();
            for item in items {
                let data = document.stream_data_strict(item).map_err(|_| {
                    CoreError::Encode(format!(
                        "page {} contains an incomplete or unsupported content stream, so editing it could hide unmodelled page data",
                        page.index + 1
                    ))
                })?;
                out.extend_from_slice(&data);
                out.push(b'\n');
            }
            Ok(out)
        }
        _ => document.stream_data_strict(contents).map_err(|_| {
            CoreError::Encode(format!(
                "page {} contains an incomplete or unsupported content stream, so editing it could hide unmodelled page data",
                page.index + 1
            ))
        }),
    }
}
