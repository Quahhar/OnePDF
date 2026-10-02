//! Redacting what a box covers only part of.
//!
//! Redaction removes whole objects, and a box drawn over a few words covers
//! whole objects only on the simplest page. Everywhere else it covers part of
//! a line of text, part of the page's background, part of a scan, part of the
//! form a design tool wrapped the whole page in. Refusing those made the tool
//! fail on nearly every real file; covering them would leave what is under
//! the box in the file. So before the whole objects are removed, everything a
//! box covers part of is cut where the box is:
//!
//! * text loses the letters the box hides ([`super::redact_text`]);
//! * a filled or stroked shape loses the part inside the box
//!   ([`super::redact_path`]);
//! * a picture has the pixels under the box overwritten
//!   ([`super::redact_image`]);
//! * a form is walked into, and everything in it is treated the same way;
//!   what lies wholly under a box inside a form is removed there, because the
//!   canvas cannot delete inside a form;
//! * a smooth shading (`sh`) fills whatever its clip allows, so it is clipped
//!   out of the box.
//!
//! A form drawn in several places cannot be cut in place without cutting all
//! of them, so a first walk gives each partly covered use a copy of its own.
//!
//! What lies wholly under a box on the page itself is left for the canvas to
//! remove, as before. Anything this cannot cut it refuses, so that nothing
//! partly under a box is ever left there unexamined.

use std::collections::{HashMap, HashSet};

use super::canvas::{
    display_matrix, matrix_from_object, operation_matrix, text_run_bounds, transformed_unit_square,
    xobject_geometry_in, PdfCanvasBounds, PdfCanvasElementKind,
};
use super::content::{parse_content_strict, Operation};
use super::document::PdfDocument;
use super::edit::{append_objects, inverse, pdf_number, update_page_for_new_content};
use super::object::{write_object, Dictionary, Object, ObjectId, Stream};
use super::page::{page_content_checked, pages, Page};
use super::redact_image::{cut_picture, Decoders};
use super::redact_path::{Path, Point, StrokePiece};
use super::redact_text::{
    hidden_text, may_hide_letters, measurable, string_operand, string_patches,
    without_any_letters, without_hidden_letters,
};
use super::text::{extract_page_text_with_forms, form_use_counts, Matrix, PageText};
use crate::core::error::{CoreError, Result};

/// Forms nested deeper than this are a generated file, not a document.
const MAX_FORM_DEPTH: usize = 8;

/// An object closer to a box than this is not under it.
const TOUCH: f64 = 0.01;

/// Cut everything the regions cover only part of, on each page listed with
/// its regions (display space). Returns the document as an incremental update
/// of `bytes`, or `None` when nothing needed cutting.
pub(crate) fn cut_partly_covered(
    bytes: &[u8],
    password: &str,
    regions: &[(u32, Vec<PdfCanvasBounds>)],
) -> Result<Option<Vec<u8>>> {
    let document = PdfDocument::parse_with_password(bytes, password)?;
    let unshared = Walk::run(&document, bytes, password, regions, Mode::Unshare)?;
    let (source, document) = match &unshared {
        Some(unshared) => (unshared.as_slice(), PdfDocument::parse_with_password(unshared, password)?),
        None => (bytes, document),
    };
    let cut = Walk::run(&document, source, password, regions, Mode::Cut)?;
    Ok(cut.or(unshared))
}

/// Take every picture and form the redacted pages no longer draw out of their
/// resources, and out of the resources of the forms they draw, and drop their
/// thumbnails. Returns the
/// document as an incremental update of `bytes`, or `None` when nothing was
/// listed without being drawn.
///
/// A cut picture is drawn under a new name, and one wholly under a box is no
/// longer drawn at all, but the resources still name the original. Anything
/// named there is in use, so even rewriting the file without its history
/// would keep the original, whole, in the file.
pub(crate) fn drop_undrawn_xobjects(bytes: &[u8], password: &str, page_indices: &[u32]) -> Result<Option<Vec<u8>>> {
    let document = PdfDocument::parse_with_password(bytes, password)?;
    let mut objects: Vec<(ObjectId, Object)> = Vec::new();
    let mut visited: HashSet<ObjectId> = HashSet::new();
    for page in pages(&document).iter().filter(|page| page_indices.contains(&(page.index as u32))) {
        let content = page_content_checked(&document, page)?;
        let mut forms = Vec::new();
        let resources = without_undrawn(&document, &page.resources, &content, &mut forms)?;
        // A page's thumbnail is a picture of what it showed before.
        if resources.is_some() || page.dict.get("Thumb").is_some() {
            if let Some(page_id) = page.id {
                let mut dict = page.dict.clone();
                if let Some(resources) = resources {
                    dict.set("Resources", Object::Dictionary(resources));
                }
                update_page_for_new_content(&mut dict);
                objects.push((page_id, Object::Dictionary(dict)));
            }
        }
        // Each form a redacted page draws, at any depth, once.
        while let Some(id) = forms.pop() {
            if !visited.insert(id) {
                continue;
            }
            let Some(stream) = document.resolve(&Object::Reference(id)).as_stream().cloned() else {
                continue;
            };
            let Some(resources) = stream
                .dict
                .get("Resources")
                .map(|value| document.resolve(value))
                .and_then(Object::as_dict)
                .cloned()
            else {
                continue;
            };
            let content = document.stream_data_strict(&Object::Reference(id))?;
            if let Some(resources) = without_undrawn(&document, &resources, &content, &mut forms)? {
                let mut dict = stream.dict.clone();
                for key in ["Filter", "DecodeParms", "DL"] {
                    dict.remove(key);
                }
                dict.set("Resources", Object::Dictionary(resources));
                dict.set("Length", Object::Integer(content.len() as i64));
                objects.push((id, Object::Stream(Stream { dict, raw: content })));
            }
        }
    }
    if objects.is_empty() {
        return Ok(None);
    }
    append_objects(&document, bytes, objects).map(Some)
}

/// `resources` without the pictures and forms `content` does not draw, or
/// `None` when it draws all it names. The forms it draws are added to
/// `forms`.
///
/// Left as they are when something else could draw through them: a form
/// drawn here without resources of its own, or a Type 3 font without its own.
fn without_undrawn(
    document: &PdfDocument,
    resources: &Dictionary,
    content: &[u8],
    forms: &mut Vec<ObjectId>,
) -> Result<Option<Dictionary>> {
    let Some(xobjects) = document.resolve_in(resources, "XObject").and_then(Object::as_dict) else {
        return Ok(None);
    };
    let operations = parse_content_strict(content)?;
    let drawn: HashSet<&str> = operations
        .iter()
        .filter(|operation| operation.operator == "Do")
        .filter_map(|operation| operation.name(0))
        .collect();
    let has_own_resources = |dict: &Dictionary| dict.get("Resources").is_some();
    for name in &drawn {
        let Some(entry) = xobjects.get(name) else {
            continue;
        };
        let Some(dict) = document.resolve(entry).as_dict() else {
            continue;
        };
        if dict.get("Subtype").and_then(Object::as_name) == Some("Form") {
            if !has_own_resources(dict) {
                return Ok(None);
            }
            if let Some(id) = entry.as_reference() {
                forms.push(id);
            }
        }
    }
    let type3_without_resources = document
        .resolve_in(resources, "Font")
        .and_then(Object::as_dict)
        .is_some_and(|fonts| {
            fonts.iter().any(|(_, font)| {
                document.resolve(font).as_dict().is_some_and(|font| {
                    font.get("Subtype").and_then(Object::as_name) == Some("Type3") && !has_own_resources(font)
                })
            })
        });
    if type3_without_resources {
        return Ok(None);
    }
    let undrawn: Vec<String> = xobjects
        .iter()
        .map(|(name, _)| name.to_string())
        .filter(|name| !drawn.contains(name.as_str()))
        .collect();
    if undrawn.is_empty() {
        return Ok(None);
    }
    let mut kept = xobjects.clone();
    for name in &undrawn {
        kept.remove(name);
    }
    let mut resources = resources.clone();
    resources.set("XObject", Object::Dictionary(kept));
    Ok(Some(resources))
}

/// The first page on which a letter a region hides can still be read from
/// `bytes`, the redaction's result: the last check before it is handed back.
///
/// Everything partly under a box is cut before the canvas removes what is
/// wholly under one, and the canvas then leaves partly covered objects alone.
/// A run the two passes each judged the other's, or one the cut could not
/// address, would stay readable under the cover; this reads every run on
/// the redacted pages again, forms included, and measures it letter by
/// letter as the cut does.
pub(crate) fn letters_left_under(
    bytes: &[u8],
    password: &str,
    regions: &[(u32, Vec<PdfCanvasBounds>)],
) -> Result<Option<u32>> {
    let document = PdfDocument::parse_with_password(bytes, password)?;
    let counts = form_use_counts(&document);
    let all_pages = pages(&document);
    for (page_index, page_regions) in regions {
        let Some(page) = all_pages.iter().find(|page| page.index as u32 == *page_index) else {
            continue;
        };
        let text = extract_page_text_with_forms(&document, page, &counts);
        let mut streams: HashMap<Option<ObjectId>, Vec<Operation>> = HashMap::new();
        for item in &text.items {
            if item.text.trim().is_empty() {
                continue;
            }
            let whole = text_run_bounds(page, item, 0.0, 1.0);
            if !may_hide_any(page_regions, whole) {
                continue;
            }
            let font = item.font_key.as_deref().and_then(|key| text.fonts.get(key));
            let string = match (item.source, font) {
                (Some((operation_index, string_index)), Some(_)) => {
                    if !streams.contains_key(&item.source_stream) {
                        let content = match item.source_stream {
                            None => page_content_checked(&document, page)?,
                            Some(id) => document.stream_data_strict(&Object::Reference(id))?,
                        };
                        streams.insert(item.source_stream, parse_content_strict(&content)?);
                    }
                    streams[&item.source_stream]
                        .get(operation_index)
                        .and_then(|operation| string_operand(operation, string_index))
                }
                _ => None,
            };
            let hidden = match (string, font) {
                (Some(string), Some(font)) => hidden_text(page, item, font, &string, page_regions),
                _ => None,
            };
            // A run that cannot be measured counts as hidden: the cut
            // refuses those rather than leave them, so one here was missed.
            if hidden.is_none_or(|hidden| !hidden.is_empty()) {
                return Ok(Some(*page_index));
            }
        }
    }
    Ok(None)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Give every partly covered use of a shared form its own copy.
    Unshare,
    /// Cut what is partly covered.
    Cut,
}

/// The page a walk is on: its regions, how its user space is shown, and its
/// text.
struct OnPage<'a> {
    page: &'a Page,
    regions: &'a [PdfCanvasBounds],
    display: Matrix,
    text: Option<PageText>,
}

/// A stream rewritten: its new content (if any changed) and the pictures and
/// forms it now draws under new names.
#[derive(Default)]
struct Rewrite {
    content: Option<Vec<u8>>,
    names: Vec<(String, ObjectId)>,
}

impl Rewrite {
    fn is_empty(&self) -> bool {
        self.content.is_none() && self.names.is_empty()
    }
}

struct Walk<'a> {
    document: &'a PdfDocument,
    mode: Mode,
    counts: HashMap<ObjectId, usize>,
    next: u32,
    objects: Vec<(ObjectId, Object)>,
    decoders: Decoders,
}

impl<'a> Walk<'a> {
    fn run(
        document: &'a PdfDocument,
        bytes: &[u8],
        password: &str,
        regions: &[(u32, Vec<PdfCanvasBounds>)],
        mode: Mode,
    ) -> Result<Option<Vec<u8>>> {
        let mut walk = Walk {
            document,
            mode,
            counts: form_use_counts(document),
            next: document.max_object_number().saturating_add(1),
            objects: Vec::new(),
            decoders: Decoders::new(bytes, password),
        };
        let all_pages = pages(document);
        for (page_index, page_regions) in regions {
            let page = all_pages
                .iter()
                .find(|page| page.index as u32 == *page_index)
                .ok_or_else(|| CoreError::Decode(format!("PDF has no page {}", page_index + 1)))?;
            let mut on_page = OnPage {
                page,
                regions: page_regions,
                display: display_matrix(page),
                text: (mode == Mode::Cut).then(|| extract_page_text_with_forms(document, page, &walk.counts)),
            };
            if mode == Mode::Cut {
                refuse_unaddressed_text(&on_page)?;
            }
            let content = page_content_checked(document, page)?;
            let rewrite = walk.stream(&mut on_page, None, &content, &page.resources, Matrix::IDENTITY, 0)?;
            if rewrite.is_empty() {
                continue;
            }
            let page_id = page.id.ok_or_else(|| {
                CoreError::Encode("that page has no object of its own to point at its new content".to_string())
            })?;
            let mut page_dict = page.dict.clone();
            if let Some(content) = rewrite.content {
                let content_id = walk.new_id()?;
                walk.objects.push((content_id, plain_stream(Dictionary::new(), content)));
                page_dict.set("Contents", Object::Reference(content_id));
            }
            if !rewrite.names.is_empty() {
                let resources = with_xobjects(document, &page.resources, &rewrite.names);
                page_dict.set("Resources", Object::Dictionary(resources));
            }
            update_page_for_new_content(&mut page_dict);
            walk.objects.push((page_id, Object::Dictionary(page_dict)));
        }
        if walk.objects.is_empty() {
            return Ok(None);
        }
        append_objects(document, bytes, walk.objects).map(Some)
    }

    fn new_id(&mut self) -> Result<ObjectId> {
        let id = (self.next, 0);
        self.next = self.next.checked_add(1).ok_or_else(|| {
            CoreError::Encode("PDF has no object numbers left for an incremental update".to_string())
        })?;
        Ok(id)
    }

    /// Walk one content stream: the page's own (`form` is `None`) or a form's.
    fn stream(
        &mut self,
        on_page: &mut OnPage<'_>,
        form: Option<ObjectId>,
        content: &[u8],
        resources: &Dictionary,
        base: Matrix,
        depth: usize,
    ) -> Result<Rewrite> {
        let operations = parse_content_strict(content)?;
        let inside_form = form.is_some();
        let page_number = on_page.page.index + 1;
        let mut patches: Vec<(usize, usize, Vec<u8>)> = Vec::new();
        let mut names: Vec<(String, ObjectId)> = Vec::new();
        let mut used: HashSet<String> = self
            .document
            .resolve_in(resources, "XObject")
            .and_then(Object::as_dict)
            .map(|xobjects| xobjects.iter().map(|(name, _)| name.to_string()).collect())
            .unwrap_or_default();

        if self.mode == Mode::Cut {
            patches.extend(self.text(on_page, form, &operations, inside_form)?);
        }

        let mut ctm = base;
        let mut dash: Option<(Object, f64)> = None;
        let mut saved: Vec<(Matrix, Option<(Object, f64)>)> = Vec::new();
        let mut path_start: Option<usize> = None;
        let mut clipping = false;
        for (index, operation) in operations.iter().enumerate() {
            match operation.operator.as_str() {
                "q" => saved.push((ctm, dash.clone())),
                "Q" => {
                    if let Some((matrix, pattern)) = saved.pop() {
                        ctm = matrix;
                        dash = pattern;
                    }
                }
                "cm" => {
                    if let Some(matrix) = operation_matrix(operation) {
                        ctm = matrix.then(ctm);
                    }
                }
                "d" => {
                    dash = match (operation.operands.first(), operation.number(1)) {
                        (Some(Object::Array(pattern)), Some(phase)) if !pattern.is_empty() => {
                            Some((Object::Array(pattern.clone()), phase))
                        }
                        _ => None,
                    };
                }
                "m" | "l" | "c" | "v" | "y" | "h" | "re" => {
                    path_start.get_or_insert(index);
                }
                "W" | "W*" => clipping = true,
                "S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" => {
                    if let (Mode::Cut, Some(start)) = (self.mode, path_start) {
                        let shape = Shape {
                            operations: &operations,
                            start,
                            paint: index,
                            ctm,
                            dash: dash.as_ref(),
                            clipping,
                        };
                        patches.extend(self.shape(on_page, shape, inside_form)?);
                    }
                    path_start = None;
                    clipping = false;
                }
                "n" => {
                    path_start = None;
                    clipping = false;
                }
                "Do" => {
                    let Some(name) = operation.name(0) else {
                        continue;
                    };
                    let placed = Placed {
                        operation,
                        name,
                        ctm,
                        resources,
                        inside_form,
                        depth,
                    };
                    if let Some((patch, new_name)) = self.xobject(on_page, placed, &mut used)? {
                        patches.push(patch);
                        names.extend(new_name);
                    }
                }
                "BI" if self.mode == Mode::Cut => {
                    let bounds = display_bounds(on_page.display, &transformed_unit_square(ctm));
                    match coverage(bounds, on_page.regions) {
                        Coverage::Clear => {}
                        Coverage::Whole if inside_form => patches.push((operation.span.0, operation.span.1, Vec::new())),
                        Coverage::Whole => {}
                        Coverage::Part => {
                            return Err(CoreError::Encode(format!(
                                "page {page_number}: a small picture is partly under the box and can't be cut; draw the box over all of it"
                            )))
                        }
                    }
                }
                "sh" if self.mode == Mode::Cut => {
                    patches.push(shading_clipped_out(operation, ctm, on_page)?);
                }
                _ => {}
            }
        }

        let content = if patches.is_empty() {
            None
        } else {
            Some(apply(content, patches)?)
        };
        Ok(Rewrite { content, names })
    }

    /// The patches that take the hidden letters out of every run of text this
    /// stream draws, for the runs the regions reach.
    fn text(
        &self,
        on_page: &OnPage<'_>,
        form: Option<ObjectId>,
        operations: &[Operation],
        inside_form: bool,
    ) -> Result<Vec<(usize, usize, Vec<u8>)>> {
        let Some(text) = on_page.text.as_ref() else {
            return Ok(Vec::new());
        };
        let mut strings: HashMap<usize, HashMap<usize, Vec<u8>>> = HashMap::new();
        for item in text.items.iter().filter(|item| item.source_stream == form) {
            let Some((operation_index, string_index)) = item.source else {
                continue;
            };
            let whole = text_run_bounds(on_page.page, item, 0.0, 1.0);
            let coverage = coverage(whole, on_page.regions);
            if coverage == Coverage::Clear || (coverage == Coverage::Whole && !inside_form) {
                continue;
            }
            let Some(operation) = operations.get(operation_index) else {
                continue;
            };
            if !matches!(operation.operator.as_str(), "Tj" | "TJ" | "'" | "\"") {
                continue;
            }
            let (Some(bytes), Some(font)) = (
                string_operand(operation, string_index),
                item.font_key.as_deref().and_then(|key| text.fonts.get(key)),
            ) else {
                continue;
            };
            if !measurable(item, font, &bytes) {
                if coverage == Coverage::Whole || may_hide_any(on_page.regions, whole) {
                    return Err(uncuttable_text(on_page));
                }
                continue;
            }
            let replacement = if coverage == Coverage::Whole {
                without_any_letters(item, font, &bytes)
            } else {
                without_hidden_letters(on_page.page, item, font, &bytes, on_page.regions)
            };
            let Some(replacement) = replacement else {
                continue;
            };
            strings.entry(operation_index).or_default().insert(string_index, replacement);
        }
        string_patches(operations, &strings)
    }

    /// The patch for a painted path the regions reach.
    fn shape(&mut self, on_page: &OnPage<'_>, shape: Shape<'_>, inside_form: bool) -> Result<Option<(usize, usize, Vec<u8>)>> {
        let construction: Vec<Operation> = shape.operations[shape.start..shape.paint]
            .iter()
            .filter(|operation| !matches!(operation.operator.as_str(), "W" | "W*"))
            .cloned()
            .collect();
        let bounds = display_bounds(on_page.display, &path_points(&construction, shape.ctm));
        let paint = &shape.operations[shape.paint];
        let page_number = on_page.page.index + 1;
        let coverage = coverage(bounds, on_page.regions);
        if coverage == Coverage::Clear {
            return Ok(None);
        }
        if shape.clipping {
            return Err(CoreError::Encode(format!(
                "page {page_number}: a shape under the box also clips what is around it, so it can't be cut; draw the box over all of it"
            )));
        }
        if coverage == Coverage::Whole {
            // On the page, the canvas removes it; inside a form, nothing
            // else can, so its painting becomes `n`, which paints nothing.
            return Ok(inside_form.then(|| (paint.span.0, paint.span.1, b"n".to_vec())));
        }
        let Some(path) = Path::from_operations(&construction) else {
            return Err(CoreError::Encode(format!(
                "page {page_number}: a shape under the box can't be read, so it can't be cut"
            )));
        };
        let quads = quads_in(shape.ctm.then(on_page.display), on_page.regions, bounds)?;
        let operator = paint.operator.as_str();
        let path = if matches!(operator, "s" | "b" | "b*") { path.closed() } else { path };
        let fills = matches!(operator, "f" | "F" | "f*" | "B" | "B*" | "b" | "b*");
        let strokes = matches!(operator, "S" | "s" | "B" | "B*" | "b" | "b*");
        let even_odd = matches!(operator, "f*" | "B*" | "b*");

        let mut out = Vec::new();
        if fills {
            let mut filled = path.clone();
            for quad in &quads {
                filled = filled.fill_outside(quad);
            }
            if !filled.is_empty() {
                filled.write(&mut out);
                out.extend_from_slice(if even_odd { b"f*\n" } else { b"f\n" });
            }
        }
        if strokes {
            let mut pieces = StrokePiece::whole(&path);
            for quad in &quads {
                pieces = pieces.iter().flat_map(|piece| piece.outside(quad)).collect();
            }
            match shape.dash {
                // Each piece starts its dashes where the original was at
                // that point, so the rhythm outside the box is unchanged.
                Some((pattern, phase)) => {
                    for piece in &pieces {
                        out.extend_from_slice(b"q ");
                        write_object(pattern, &mut out);
                        out.extend_from_slice(format!(" {} d\n", pdf_number(phase + piece.offset)).as_bytes());
                        piece.write(&mut out);
                        out.extend_from_slice(b"S Q\n");
                    }
                }
                None if !pieces.is_empty() => {
                    for piece in &pieces {
                        piece.write(&mut out);
                    }
                    out.extend_from_slice(b"S\n");
                }
                None => {}
            }
        }
        if out.is_empty() {
            out.extend_from_slice(b"n");
        }
        Ok(Some((shape.operations[shape.start].span.0, paint.span.1, out)))
    }

    /// The patch (and new name) for a picture or form a `Do` draws, if the
    /// regions reach it.
    fn xobject(
        &mut self,
        on_page: &mut OnPage<'_>,
        placed: Placed<'_>,
        used: &mut HashSet<String>,
    ) -> Result<Option<((usize, usize, Vec<u8>), Option<(String, ObjectId)>)>> {
        let document = self.document;
        let page_number = on_page.page.index + 1;
        let (kind, points) = xobject_geometry_in(document, placed.resources, Some(placed.name), placed.ctm);
        let bounds = display_bounds(on_page.display, &points);
        let coverage = coverage(bounds, on_page.regions);
        let span = placed.operation.span;
        let removal = || Ok(Some(((span.0, span.1, Vec::new()), None)));
        match (kind, coverage) {
            (_, Coverage::Clear) => Ok(None),
            (PdfCanvasElementKind::Image | PdfCanvasElementKind::Form, Coverage::Whole) => {
                if placed.inside_form && self.mode == Mode::Cut {
                    removal()
                } else {
                    Ok(None)
                }
            }
            (PdfCanvasElementKind::Image, Coverage::Part) => {
                if self.mode != Mode::Cut {
                    return Ok(None);
                }
                let id = xobject_id(document, placed.resources, placed.name).ok_or_else(|| {
                    CoreError::Encode(format!("page {page_number}: a picture under the box could not be found"))
                })?;
                let quads = quads_in(placed.ctm.then(on_page.display), on_page.regions, bounds)?;
                let Some(cut) = cut_picture(document, &mut self.decoders, id, &quads)? else {
                    return Ok(None);
                };
                let mut image = cut.image;
                for (key, mask) in cut.masks {
                    let mask_id = self.new_id()?;
                    self.objects.push((mask_id, Object::Stream(mask)));
                    image.dict.set(key, Object::Reference(mask_id));
                }
                let image_id = self.new_id()?;
                self.objects.push((image_id, Object::Stream(image)));
                let name = fresh_name(used, "RedactedImage");
                Ok(Some((
                    (span.0, span.1, format!("/{name} Do").into_bytes()),
                    Some((name, image_id)),
                )))
            }
            (PdfCanvasElementKind::Form, Coverage::Part) => {
                if placed.depth >= MAX_FORM_DEPTH {
                    return Err(CoreError::Encode(format!(
                        "page {page_number}: drawings under the box are nested too deeply to cut"
                    )));
                }
                let id = xobject_id(document, placed.resources, placed.name).ok_or_else(|| {
                    CoreError::Encode(format!("page {page_number}: a drawing under the box could not be found"))
                })?;
                let stream = document
                    .resolve(&Object::Reference(id))
                    .as_stream()
                    .cloned()
                    .ok_or_else(|| CoreError::Encode(format!("page {page_number}: a drawing under the box is damaged")))?;
                let content = document.stream_data_strict(&Object::Reference(id))?;
                let form_resources = stream
                    .dict
                    .get("Resources")
                    .map(|value| document.resolve(value))
                    .and_then(Object::as_dict)
                    .cloned()
                    .unwrap_or_else(|| on_page.page.resources.clone());
                let matrix = stream
                    .dict
                    .get("Matrix")
                    .and_then(|value| matrix_from_object(document, value))
                    .unwrap_or(Matrix::IDENTITY);
                let shared = self.counts.get(&id).copied().unwrap_or(0) > 1;
                if shared && self.mode == Mode::Cut {
                    return Err(CoreError::Encode(format!(
                        "page {page_number}: a drawing used in several places is under the box and can't be separated"
                    )));
                }
                // A form drawn elsewhere too is copied, and this use draws
                // the copy, so cutting it changes nothing anywhere else.
                let target = if shared { self.new_id()? } else { id };
                let rewrite = self.stream(on_page, Some(id), &content, &form_resources, matrix.then(placed.ctm), placed.depth + 1)?;
                if rewrite.is_empty() && !shared {
                    return Ok(None);
                }
                let mut dict = stream.dict.clone();
                let raw = match rewrite.content {
                    Some(content) => {
                        for key in ["Filter", "DecodeParms", "DL"] {
                            dict.remove(key);
                        }
                        content
                    }
                    None => stream.raw.clone(),
                };
                if !rewrite.names.is_empty() {
                    dict.set("Resources", Object::Dictionary(with_xobjects(document, &form_resources, &rewrite.names)));
                }
                dict.set("Length", Object::Integer(raw.len() as i64));
                self.objects.push((target, Object::Stream(Stream { dict, raw })));
                if !shared {
                    return Ok(None);
                }
                let name = fresh_name(used, "RedactedForm");
                Ok(Some((
                    (span.0, span.1, format!("/{name} Do").into_bytes()),
                    Some((name, target)),
                )))
            }
            // A name with no picture or form behind it draws nothing.
            _ => Ok(None),
        }
    }
}

/// A painted path: its construction runs from `start` to `paint`.
struct Shape<'a> {
    operations: &'a [Operation],
    start: usize,
    paint: usize,
    ctm: Matrix,
    dash: Option<&'a (Object, f64)>,
    clipping: bool,
}

/// A `Do` and the state it draws in.
struct Placed<'a> {
    operation: &'a Operation,
    name: &'a str,
    ctm: Matrix,
    resources: &'a Dictionary,
    inside_form: bool,
    depth: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Coverage {
    /// No box reaches it.
    Clear,
    /// A box holds all of it.
    Whole,
    /// Boxes reach part of it.
    Part,
}

fn coverage(bounds: PdfCanvasBounds, regions: &[PdfCanvasBounds]) -> Coverage {
    if !regions.iter().any(|region| reaches(bounds, *region)) {
        Coverage::Clear
    } else if regions.iter().any(|region| holds(*region, bounds)) {
        Coverage::Whole
    } else {
        Coverage::Part
    }
}

/// Whether an object's bounds reach into a region by more than a touch. A
/// hairline has no extent across itself, so it reaches a region it runs
/// through, but not one whose edge it lies on.
fn reaches(bounds: PdfCanvasBounds, region: PdfCanvasBounds) -> bool {
    let overlaps = |low: f64, high: f64, region_low: f64, region_high: f64| {
        if high - low < TOUCH {
            low > region_low + TOUCH && high < region_high - TOUCH
        } else {
            high.min(region_high) - low.max(region_low) > TOUCH
        }
    };
    overlaps(bounds.left, bounds.right(), region.left, region.right())
        && overlaps(bounds.top, bounds.bottom(), region.top, region.bottom())
}

/// The redaction's own test for a region holding an object whole.
fn holds(region: PdfCanvasBounds, bounds: PdfCanvasBounds) -> bool {
    bounds.left + TOUCH >= region.left
        && bounds.top + TOUCH >= region.top
        && bounds.right() <= region.right() + TOUCH
        && bounds.bottom() <= region.bottom() + TOUCH
}

fn may_hide_any(regions: &[PdfCanvasBounds], bounds: PdfCanvasBounds) -> bool {
    regions.iter().any(|region| may_hide_letters(*region, bounds))
}

fn uncuttable_text(on_page: &OnPage<'_>) -> CoreError {
    CoreError::Encode(format!(
        "page {}: some text under the box can't be cut letter by letter; draw the box over the whole line",
        on_page.page.index + 1
    ))
}

/// Text with no address in any stream (inside a form drawn in several places
/// that no box covers part of) cannot be cut; if a box hides part of it, the
/// redaction cannot go ahead.
fn refuse_unaddressed_text(on_page: &OnPage<'_>) -> Result<()> {
    let Some(text) = on_page.text.as_ref() else {
        return Ok(());
    };
    for item in text.items.iter().filter(|item| item.source.is_none()) {
        let bounds = text_run_bounds(on_page.page, item, 0.0, 1.0);
        if coverage(bounds, on_page.regions) == Coverage::Part && may_hide_any(on_page.regions, bounds) {
            return Err(uncuttable_text(on_page));
        }
    }
    Ok(())
}

/// The points the canvas measures a path's bounds by, in user space: every
/// operand point, control points included.
fn path_points(construction: &[Operation], ctm: Matrix) -> Vec<(f64, f64)> {
    let mut points = Vec::new();
    for operation in construction {
        let at = |index: usize| Some(ctm.apply(operation.number(index)?, operation.number(index + 1)?));
        match operation.operator.as_str() {
            "m" | "l" => points.extend(at(0)),
            "c" => points.extend([at(0), at(2), at(4)].into_iter().flatten()),
            "v" | "y" => points.extend([at(0), at(2)].into_iter().flatten()),
            "re" => {
                if let (Some(x), Some(y), Some(width), Some(height)) = (
                    operation.number(0),
                    operation.number(1),
                    operation.number(2),
                    operation.number(3),
                ) {
                    points.extend(
                        [(x, y), (x + width, y), (x + width, y + height), (x, y + height)]
                            .into_iter()
                            .map(|(x, y)| ctm.apply(x, y)),
                    );
                }
            }
            _ => {}
        }
    }
    points
}

fn display_bounds(display: Matrix, points: &[(f64, f64)]) -> PdfCanvasBounds {
    let shown: Vec<(f64, f64)> = points.iter().map(|(x, y)| display.apply(*x, *y)).collect();
    let left = shown.iter().map(|point| point.0).fold(f64::INFINITY, f64::min);
    let right = shown.iter().map(|point| point.0).fold(f64::NEG_INFINITY, f64::max);
    let top = shown.iter().map(|point| point.1).fold(f64::INFINITY, f64::min);
    let bottom = shown.iter().map(|point| point.1).fold(f64::NEG_INFINITY, f64::max);
    if !(left.is_finite() && right.is_finite() && top.is_finite() && bottom.is_finite()) {
        return PdfCanvasBounds {
            left: 0.0,
            top: 0.0,
            width: 0.0,
            height: 0.0,
        };
    }
    PdfCanvasBounds {
        left,
        top,
        width: right - left,
        height: bottom - top,
    }
}

/// The regions that reach `bounds`, as quads in the space `to_display` maps
/// to the display.
fn quads_in(to_display: Matrix, regions: &[PdfCanvasBounds], bounds: PdfCanvasBounds) -> Result<Vec<[Point; 4]>> {
    let from_display = inverse(to_display)?;
    Ok(regions
        .iter()
        .filter(|region| reaches(bounds, **region))
        .map(|region| {
            let corner = |x: f64, y: f64| {
                let (x, y) = from_display.apply(x, y);
                Point { x, y }
            };
            [
                corner(region.left, region.top),
                corner(region.right(), region.top),
                corner(region.right(), region.bottom()),
                corner(region.left, region.bottom()),
            ]
        })
        .collect())
}

/// A shading fills everything its clip allows, so the boxes are clipped out
/// of it: the page less each box, one even-odd clip per box.
fn shading_clipped_out(operation: &Operation, ctm: Matrix, on_page: &OnPage<'_>) -> Result<(usize, usize, Vec<u8>)> {
    let from_display = inverse(ctm.then(on_page.display))?;
    let (width, height) = on_page.page.display_size();
    let polygon = |out: &mut Vec<u8>, corners: [(f64, f64); 4]| {
        for (index, (x, y)) in corners.into_iter().enumerate() {
            let (x, y) = from_display.apply(x, y);
            out.extend_from_slice(format!("{} {} {}\n", pdf_number(x), pdf_number(y), if index == 0 { "m" } else { "l" }).as_bytes());
        }
        out.extend_from_slice(b"h\n");
    };
    let mut out = b"q\n".to_vec();
    let margin = width.max(height);
    for region in on_page.regions {
        polygon(&mut out, [(-margin, -margin), (width + margin, -margin), (width + margin, height + margin), (-margin, height + margin)]);
        polygon(
            &mut out,
            [
                (region.left, region.top),
                (region.right(), region.top),
                (region.right(), region.bottom()),
                (region.left, region.bottom()),
            ],
        );
        out.extend_from_slice(b"W* n\n");
    }
    out.extend_from_slice(&operation_bytes(operation));
    out.extend_from_slice(b"\nQ");
    Ok((operation.span.0, operation.span.1, out))
}

fn operation_bytes(operation: &Operation) -> Vec<u8> {
    let mut out = Vec::new();
    for operand in &operation.operands {
        write_object(operand, &mut out);
        out.push(b' ');
    }
    out.extend_from_slice(operation.operator.as_bytes());
    out
}

fn xobject_id(document: &PdfDocument, resources: &Dictionary, name: &str) -> Option<ObjectId> {
    document
        .resolve_in(resources, "XObject")
        .and_then(Object::as_dict)
        .and_then(|xobjects| xobjects.get(name))
        .and_then(Object::as_reference)
}

fn fresh_name(used: &mut HashSet<String>, prefix: &str) -> String {
    let mut number = 1;
    loop {
        let name = format!("{prefix}{number}");
        if used.insert(name.clone()) {
            return name;
        }
        number += 1;
    }
}

/// `resources`, resolved into a dictionary of its own, with `names` added to
/// its pictures and forms. Written inline, so a dictionary other pages or
/// forms share is never changed.
fn with_xobjects(document: &PdfDocument, resources: &Dictionary, names: &[(String, ObjectId)]) -> Dictionary {
    let mut resources = resources.clone();
    let mut xobjects = document
        .resolve_in(&resources, "XObject")
        .and_then(Object::as_dict)
        .cloned()
        .unwrap_or_default();
    for (name, id) in names {
        xobjects.set(name.clone(), Object::Reference(*id));
    }
    resources.set("XObject", Object::Dictionary(xobjects));
    resources
}

fn plain_stream(mut dict: Dictionary, raw: Vec<u8>) -> Object {
    dict.set("Length", Object::Integer(raw.len() as i64));
    Object::Stream(Stream { dict, raw })
}

/// Apply byte patches back to front, so the earlier offsets still hold.
fn apply(content: &[u8], mut patches: Vec<(usize, usize, Vec<u8>)>) -> Result<Vec<u8>> {
    patches.sort_by_key(|patch| std::cmp::Reverse(patch.0));
    let mut out = content.to_vec();
    let mut limit = content.len();
    for (start, end, replacement) in patches {
        if start > end || end > limit {
            return Err(CoreError::Encode(
                "internal error: two redaction cuts overlapped".to_string(),
            ));
        }
        out.splice(start..end, replacement);
        limit = start;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One 200 × 200 page showing `content` with Helvetica as `/F1`.
    fn page_with(content: &[u8]) -> Vec<u8> {
        pdf_of(&[
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>".to_vec(),
            [format!("<< /Length {} >>\nstream\n", content.len()).into_bytes(), content.to_vec(), b"\nendstream".to_vec()].concat(),
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
        ])
    }

    /// A file of `objects`, numbered from 1.
    fn pdf_of(objects: &[Vec<u8>]) -> Vec<u8> {
        let mut out = b"%PDF-1.7\n".to_vec();
        let mut offsets = Vec::new();
        for (index, object) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
            out.extend_from_slice(object);
            out.extend_from_slice(b"\nendobj\n");
        }
        let xref = out.len();
        out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
        for offset in offsets {
            out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(
            format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1).as_bytes(),
        );
        out
    }

    fn bounds(left: f64, top: f64, width: f64, height: f64) -> PdfCanvasBounds {
        PdfCanvasBounds { left, top, width, height }
    }

    #[test]
    fn a_picture_the_page_no_longer_draws_is_no_longer_named() {
        // What a cut leaves: the page draws the cut copy, and still names the
        // original it replaced.
        let content = b"q 200 0 0 200 0 0 cm /Cut Do Q";
        let objects: [Vec<u8>; 6] = [
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Thumb 6 0 R /Resources << /XObject << /Original 5 0 R /Cut 6 0 R >> >> /Contents 4 0 R >>".to_vec(),
            [format!("<< /Length {} >>\nstream\n", content.len()).into_bytes(), content.to_vec(), b"\nendstream".to_vec()].concat(),
            b"<< /Type /XObject /Subtype /Image /Width 1 /Height 1 /ColorSpace /DeviceGray /BitsPerComponent 8 /Length 1 >>\nstream\n\x80\nendstream".to_vec(),
            b"<< /Type /XObject /Subtype /Image /Width 1 /Height 1 /ColorSpace /DeviceGray /BitsPerComponent 8 /Length 1 >>\nstream\n\x00\nendstream".to_vec(),
        ];
        let bytes = pdf_of(&objects);
        let pruned = drop_undrawn_xobjects(&bytes, "", &[0]).unwrap().expect("the original is dropped");
        assert!(pruned.starts_with(&bytes), "an incremental update");
        let document = PdfDocument::parse(&pruned).unwrap();
        let page = &pages(&document)[0];
        let xobjects = document.resolve_in(&page.resources, "XObject").and_then(Object::as_dict).unwrap();
        assert!(xobjects.get("Original").is_none(), "{xobjects:?}");
        assert!(xobjects.get("Cut").is_some(), "{xobjects:?}");
        assert!(page.dict.get("Thumb").is_none(), "the thumbnail shows the page as it was");
        // Once nothing is left to drop, nothing is written.
        assert!(drop_undrawn_xobjects(&pruned, "", &[0]).unwrap().is_none());
    }

    #[test]
    fn a_letter_still_under_a_box_is_found() {
        // "Call 0803" in Helvetica 12 from (20, 100): the digits run from x 44.
        let bytes = page_with(b"BT /F1 12 Tf 20 100 Td (Call 0803) Tj ET");
        let over_digits = [(0, vec![bounds(45.0, 90.0, 20.0, 14.0)])];
        assert_eq!(letters_left_under(&bytes, "", &over_digits).unwrap(), Some(0));
        // Invisible text is still in the file.
        let hidden = page_with(b"BT 3 Tr /F1 12 Tf 20 100 Td (Call 0803) Tj ET");
        assert_eq!(letters_left_under(&hidden, "", &over_digits).unwrap(), Some(0));
    }

    #[test]
    fn letters_clear_of_the_box_and_gaps_under_it_pass() {
        let bytes = page_with(b"BT /F1 12 Tf 20 100 Td (Call 0803) Tj ET");
        assert_eq!(letters_left_under(&bytes, "", &[(0, vec![bounds(100.0, 90.0, 50.0, 14.0)])]).unwrap(), None);
        // What a cut leaves: the digits are a gap of their width.
        let cut = page_with(b"BT /F1 12 Tf 20 100 Td [(Call ) -2780] TJ ET");
        assert_eq!(letters_left_under(&cut, "", &[(0, vec![bounds(45.0, 90.0, 20.0, 14.0)])]).unwrap(), None);
        // A line the box only grazes stays: 0.05 pt into the "C".
        assert_eq!(letters_left_under(&bytes, "", &[(0, vec![bounds(0.0, 90.0, 20.05, 14.0)])]).unwrap(), None);
    }
}
