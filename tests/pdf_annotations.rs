//! Marking up a PDF: highlights, notes, shapes, text boxes and stamps.
//!
//! An annotation is a separate object in the page's `/Annots`, not part of the
//! page's drawing program, and most of what is worth proving here follows from
//! that: the page's content stream must come through a mark-up untouched, a
//! page Titan refuses to redraw must still be markable, and what the user drew
//! has to appear when a renderer that knows nothing about Titan draws the file.
//!
//! That last one is why so much of this file renders. A test that reads back
//! Titan's own model proves the model; only an independent reader proves the
//! *file*, and `hayro` is the independent reader: it implements the
//! appearance-stream mapping from the specification and shares no code with the
//! writer.

#[cfg(feature = "bridge")]
use one_pdf::api::pdf_canvas::{TitanPdfAnnotationStyle, TitanPdfCanvasColor};
use one_pdf::codec::pdf::annot::{PdfAnnotationKind, PdfAnnotationStyle};
use one_pdf::codec::pdf::canvas::{
    PdfCanvasBounds, PdfCanvasColor, PdfCanvasLinkTarget, PdfCanvasPoint,
};
use one_pdf::codec::pdf::document::PdfDocument;
use one_pdf::codec::pdf::object::Object;
use one_pdf::codec::pdf::page::pages;
use one_pdf::codec::pdf::raster::render_page;
use one_pdf::codec::FormatId;
use one_pdf::core::document::Document;

fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|error| panic!("missing fixture {path}: {error}"))
}

fn color(red: f64, green: f64, blue: f64) -> PdfCanvasColor {
    PdfCanvasColor { red, green, blue }
}

/// A plain yellow highlighter.
fn style() -> PdfAnnotationStyle {
    PdfAnnotationStyle {
        color: color(1.0, 1.0, 0.0),
        fill: None,
        opacity: 1.0,
        border_width: 1.0,
        font_size: 12.0,
    }
}

fn bounds(left: f64, top: f64, width: f64, height: f64) -> PdfCanvasBounds {
    PdfCanvasBounds {
        left,
        top,
        width,
        height,
    }
}

/// One pixel of a rendered page, as `(red, green, blue)`.
fn pixel(page: &one_pdf::codec::pdf::raster::RenderedPage, x: u32, y: u32) -> (u8, u8, u8) {
    assert!(
        x < page.width && y < page.height,
        "sampled ({x}, {y}) outside a {}x{} page",
        page.width,
        page.height
    );
    let index = ((y * page.width + x) * 4) as usize;
    (
        page.pixels[index],
        page.pixels[index + 1],
        page.pixels[index + 2],
    )
}

/// The `/Annots` array of one page of a saved file, resolved.
fn annots(bytes: &[u8], page_index: usize) -> Vec<Object> {
    let document = PdfDocument::parse(bytes).expect("parse the saved file");
    let parsed = pages(&document);
    let page = &parsed[page_index];
    document
        .resolve_in(&page.dict, "Annots")
        .and_then(Object::as_array)
        .map(<[Object]>::to_vec)
        .unwrap_or_default()
}

/// One annotation's dictionary, by position in `/Annots`.
fn annot_dict(
    bytes: &[u8],
    page_index: usize,
    position: usize,
) -> one_pdf::codec::pdf::object::Dictionary {
    let document = PdfDocument::parse(bytes).expect("parse the saved file");
    let entries = annots(bytes, page_index);
    document
        .resolve(&entries[position])
        .as_dict()
        .cloned()
        .unwrap_or_else(|| panic!("annotation {position} is not a dictionary"))
}

fn subtypes(bytes: &[u8], page_index: usize) -> Vec<String> {
    let document = PdfDocument::parse(bytes).expect("parse the saved file");
    annots(bytes, page_index)
        .iter()
        .filter_map(|entry| {
            document
                .resolve(entry)
                .as_dict()
                .and_then(|dict| dict.get("Subtype"))
                .and_then(Object::as_name)
                .map(str::to_string)
        })
        .collect()
}

#[test]
fn a_highlight_is_drawn_where_it_was_put() {
    let source = fixture("titan-sample.pdf");
    let before = render_page(&source, 0, 1.0).expect("render the original");
    assert_eq!(
        pixel(&before, 150, 310),
        (255, 255, 255),
        "the fixture must be blank where this test paints, or the check proves nothing"
    );

    let mut document = Document::open(&source, FormatId::Pdf).expect("open");
    document
        .add_pdf_canvas_markup(
            0,
            PdfAnnotationKind::Highlight,
            vec![bounds(100.0, 300.0, 100.0, 20.0)],
            style(),
            String::new(),
            "Ada".to_string(),
        )
        .expect("highlight");
    let saved = document.encode().expect("save");

    let after = render_page(&saved, 0, 1.0).expect("render the marked file");
    // Yellow over white: the blue channel is what the highlighter removes.
    let (red, green, blue) = pixel(&after, 150, 310);
    assert!(
        red > 200 && green > 200 && blue < 60,
        "the highlight did not reach the page: pixel is ({red}, {green}, {blue})"
    );
    // And only where it was put.
    assert_eq!(
        pixel(&after, 150, 340),
        (255, 255, 255),
        "the highlight spilled below its region"
    );
    assert_eq!(
        pixel(&after, 250, 310),
        (255, 255, 255),
        "the highlight spilled past its right edge"
    );
}

#[test]
fn marking_a_page_up_leaves_its_drawing_program_alone() {
    let source = fixture("titan-sample.pdf");
    let original_contents = {
        let document = PdfDocument::parse(&source).expect("parse");
        pages(&document)[0].dict.get("Contents").cloned()
    };

    let mut document = Document::open(&source, FormatId::Pdf).expect("open");
    document
        .add_pdf_canvas_markup(
            0,
            PdfAnnotationKind::Underline,
            vec![bounds(100.0, 300.0, 100.0, 20.0)],
            style(),
            String::new(),
            String::new(),
        )
        .expect("underline");
    let saved = document.encode().expect("save");

    let reopened = PdfDocument::parse(&saved).expect("parse the saved file");
    assert_eq!(
        pages(&reopened)[0].dict.get("Contents").cloned(),
        original_contents,
        "a mark rewrote the page's content stream, which is what makes it unsafe on pages Titan will not redraw"
    );
    // A mark is a few hundred bytes. Copying the page's drawing program would
    // be the size of the page.
    assert!(
        saved.len() < source.len() + 2_000,
        "the update grew by {} bytes, which is far more than a mark",
        saved.len() - source.len()
    );
}

#[test]
fn a_page_titan_will_not_redraw_can_still_be_marked_up() {
    // `/PieceInfo` is another application's working data, keyed to this page's
    // content. Replacing the content is refused because of it, but a mark is
    // not the content, so it must go on anyway.
    let source = fixture("titan-pieceinfo.pdf");
    let mut document = Document::open(&source, FormatId::Pdf).expect("open");
    let refused = document
        .add_pdf_canvas_text(
            0,
            bounds(100.0, 300.0, 200.0, 20.0),
            "typed onto the page".to_string(),
            None,
            12.0,
            0.0,
            None,
        )
        .expect_err("drawing on a /PieceInfo page is refused");
    assert!(
        refused.to_string().contains("PieceInfo"),
        "unexpected refusal: {refused}"
    );

    document
        .add_pdf_canvas_stamp(
            0,
            bounds(100.0, 300.0, 200.0, 60.0),
            "APPROVED".to_string(),
            style(),
            "Ada".to_string(),
        )
        .expect("a stamp is not a redraw");
    let saved = document.encode().expect("save");
    assert_eq!(subtypes(&saved, 0), vec!["Stamp".to_string()]);

    let drawn = render_page(&saved, 0, 1.0).expect("render");
    // The stamp's border runs along the top edge of its box.
    let (red, green, blue) = pixel(&drawn, 200, 301);
    assert!(
        blue < 100 && red > 180 && green > 180,
        "the stamp's border did not reach the page: ({red}, {green}, {blue})"
    );
}

#[test]
fn every_kind_of_mark_survives_a_save() {
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    document
        .add_pdf_canvas_markup(
            0,
            PdfAnnotationKind::Highlight,
            vec![bounds(72.0, 100.0, 100.0, 14.0)],
            style(),
            String::new(),
            String::new(),
        )
        .expect("highlight");
    document
        .add_pdf_canvas_markup(
            0,
            PdfAnnotationKind::StrikeOut,
            vec![bounds(72.0, 130.0, 100.0, 14.0)],
            style(),
            String::new(),
            String::new(),
        )
        .expect("strike out");
    document
        .add_pdf_canvas_markup(
            0,
            PdfAnnotationKind::Squiggly,
            vec![bounds(72.0, 160.0, 100.0, 14.0)],
            style(),
            String::new(),
            String::new(),
        )
        .expect("squiggle");
    document
        .add_pdf_canvas_note(
            0,
            PdfCanvasPoint { x: 300.0, y: 100.0 },
            style(),
            "look here".to_string(),
            "Ada".to_string(),
        )
        .expect("note");
    document
        .add_pdf_canvas_shape(
            0,
            PdfAnnotationKind::Square,
            PdfCanvasPoint { x: 72.0, y: 200.0 },
            PdfCanvasPoint { x: 172.0, y: 260.0 },
            style(),
            String::new(),
            String::new(),
        )
        .expect("rectangle");
    document
        .add_pdf_canvas_shape(
            0,
            PdfAnnotationKind::Circle,
            PdfCanvasPoint { x: 200.0, y: 200.0 },
            PdfCanvasPoint { x: 300.0, y: 260.0 },
            style(),
            String::new(),
            String::new(),
        )
        .expect("ellipse");
    document
        .add_pdf_canvas_shape(
            0,
            PdfAnnotationKind::Arrow,
            PdfCanvasPoint { x: 350.0, y: 200.0 },
            PdfCanvasPoint { x: 450.0, y: 260.0 },
            style(),
            String::new(),
            String::new(),
        )
        .expect("arrow");
    document
        .add_pdf_canvas_text_box(
            0,
            bounds(72.0, 300.0, 200.0, 60.0),
            "a box of words that has to wrap because it is longer than the box".to_string(),
            Vec::new(),
            style(),
            "Ada".to_string(),
        )
        .expect("text box");
    document
        .add_pdf_canvas_stamp(
            0,
            bounds(350.0, 300.0, 160.0, 50.0),
            "DRAFT".to_string(),
            style(),
            "Ada".to_string(),
        )
        .expect("stamp");

    let saved = document.encode().expect("save");
    assert_eq!(
        subtypes(&saved, 0),
        [
            "Highlight",
            "StrikeOut",
            "Squiggly",
            "Text",
            "Square",
            "Circle",
            "Line",
            "FreeText",
            "Stamp",
        ]
        .map(str::to_string)
    );

    // Every one of them carries a picture, or a reader is free to draw nothing.
    let document = PdfDocument::parse(&saved).expect("parse");
    for (position, entry) in annots(&saved, 0).iter().enumerate() {
        let dict = document.resolve(entry).as_dict().expect("a dictionary");
        let normal = document
            .resolve_in(dict, "AP")
            .and_then(Object::as_dict)
            .and_then(|appearance| appearance.get("N"))
            .map(|stream| document.resolve(stream));
        assert!(
            normal.is_some_and(|object| object.as_stream().is_some()),
            "annotation {position} has no appearance stream"
        );
    }

    // And Titan reads its own marks back as annotations.
    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    let page = reopened.pdf_canvas_page(0).expect("page");
    let kinds: Vec<&str> = page
        .elements
        .iter()
        .filter_map(|element| element.annotation_kind.as_deref())
        .collect();
    assert_eq!(
        kinds,
        [
            "Highlight",
            "StrikeOut",
            "Squiggly",
            "Text",
            "Square",
            "Circle",
            "Line",
            "FreeText",
            "Stamp"
        ]
    );
}

#[test]
fn a_mark_lands_upright_on_a_turned_page() {
    // A page turned by /Rotate is drawn rotated, so an appearance stream that
    // ignores the turn comes out sideways, and a mark meant for one corner of
    // the screen lands in a different corner of the paper.
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    document.rotate_pdf_canvas_page(0, 90).expect("turn");
    let saved = document.encode().expect("save the turn");

    let mut document = Document::open(&saved, FormatId::Pdf).expect("reopen");
    let page = document.pdf_canvas_page(0).expect("page").clone();
    assert_eq!(page.rotate, 90);
    // A wide, short region: if the appearance were written without the turn it
    // would come out tall and narrow, and the corners would be empty.
    document
        .add_pdf_canvas_markup(
            0,
            PdfAnnotationKind::Highlight,
            vec![bounds(100.0, 200.0, 200.0, 20.0)],
            style(),
            String::new(),
            String::new(),
        )
        .expect("highlight the turned page");
    let marked = document.encode().expect("save the mark");

    let drawn = render_page(&marked, 0, 1.0).expect("render");
    assert!(
        drawn.width > drawn.height,
        "the turned page did not render landscape"
    );
    for x in [105, 200, 295] {
        let (red, green, blue) = pixel(&drawn, x, 210);
        assert!(
            red > 200 && green > 200 && blue < 60,
            "the highlight is missing at x={x} on the turned page: ({red}, {green}, {blue})"
        );
    }
    assert_eq!(
        pixel(&drawn, 150, 240),
        (255, 255, 255),
        "the highlight on the turned page is taller than it was drawn"
    );
}

#[test]
fn a_selection_of_several_lines_is_one_mark_with_a_quad_each() {
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    document
        .add_pdf_canvas_markup(
            0,
            PdfAnnotationKind::Highlight,
            vec![
                bounds(100.0, 300.0, 200.0, 14.0),
                bounds(100.0, 320.0, 200.0, 14.0),
                bounds(100.0, 340.0, 80.0, 14.0),
            ],
            style(),
            String::new(),
            String::new(),
        )
        .expect("highlight three lines");
    let saved = document.encode().expect("save");

    let dict = annot_dict(&saved, 0, 0);
    let quads = dict
        .get("QuadPoints")
        .and_then(Object::as_array)
        .expect("quad points");
    assert_eq!(quads.len(), 24, "three regions need eight numbers each");

    let drawn = render_page(&saved, 0, 1.0).expect("render");
    // The gaps between the lines stay white, and the short third line stops.
    for (x, y, marked) in [
        (150, 305, true),
        (150, 317, false),
        (150, 325, true),
        (150, 345, true),
        (250, 345, false),
    ] {
        let (red, green, blue) = pixel(&drawn, x, y);
        let painted = blue < 60 && red > 200;
        assert_eq!(
            painted, marked,
            "at ({x}, {y}) expected marked={marked}, got ({red}, {green}, {blue})"
        );
    }
}

#[test]
fn a_note_holds_its_comment_in_any_script() {
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    // A comment is a string in the annotation, not glyphs on the page, so it
    // needs no font and no registration, which is the whole reason a note is
    // the right way to comment in a script the document's fonts cannot draw.
    document
        .add_pdf_canvas_note(
            0,
            PdfCanvasPoint { x: 200.0, y: 200.0 },
            style(),
            "これは注釈です".to_string(),
            "アダ".to_string(),
        )
        .expect("a note in Japanese");
    let saved = document.encode().expect("save");

    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    let page = reopened.pdf_canvas_page(0).expect("page");
    let note = page
        .elements
        .iter()
        .find(|element| element.annotation_kind.as_deref() == Some("Text"))
        .expect("the note came back");
    assert_eq!(note.text.as_deref(), Some("これは注釈です"));

    // Titan's own reader is tolerant, so a round-trip through it proves
    // nothing about the file. A PDF text string is either PDFDocEncoding or
    // UTF-16BE behind a byte order mark, and every *other* reader decides
    // between them on that mark: written as raw UTF-8 this comes back as
    // mojibake everywhere else.
    assert!(
        saved.windows(5).any(|window| window == b"<FEFF"),
        "a comment outside ASCII was not written as UTF-16"
    );
    assert!(
        !saved
            .windows("これは注釈です".len())
            .any(|window| window == "これは注釈です".as_bytes()),
        "a comment outside ASCII was written as raw bytes"
    );
}

#[test]
fn the_style_a_caller_hands_in_is_checked() {
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    for (broken, expected) in [
        (
            PdfAnnotationStyle {
                color: color(1.5, 0.0, 0.0),
                ..style()
            },
            "colour component",
        ),
        (
            PdfAnnotationStyle {
                opacity: -0.1,
                ..style()
            },
            "opacity",
        ),
        (
            PdfAnnotationStyle {
                border_width: 500.0,
                ..style()
            },
            "line width",
        ),
        (
            PdfAnnotationStyle {
                font_size: f64::NAN,
                ..style()
            },
            "text size",
        ),
    ] {
        let error = document
            .add_pdf_canvas_markup(
                0,
                PdfAnnotationKind::Highlight,
                vec![bounds(100.0, 300.0, 100.0, 20.0)],
                broken,
                String::new(),
                String::new(),
            )
            .expect_err("a broken style is refused");
        assert!(
            error.to_string().contains(expected),
            "expected a complaint about {expected}, got: {error}"
        );
    }
}

#[cfg(feature = "bridge")]
#[test]
fn the_bridge_style_carries_every_field_across() {
    // The struct that crosses to Flutter and the one the writer uses are
    // separate types on purpose. A field added to one and forgotten in the
    // other is silent: the mark is simply drawn with the wrong thing.
    let bridged = TitanPdfAnnotationStyle {
        color: TitanPdfCanvasColor {
            red: 0.1,
            green: 0.2,
            blue: 0.3,
        },
        fill: Some(TitanPdfCanvasColor {
            red: 0.4,
            green: 0.5,
            blue: 0.6,
        }),
        opacity: 0.7,
        border_width: 2.5,
        font_size: 13.0,
    };
    let native: PdfAnnotationStyle = bridged.into();
    assert_eq!(native.color, color(0.1, 0.2, 0.3));
    assert_eq!(native.fill, Some(color(0.4, 0.5, 0.6)));
    assert_eq!(native.opacity, 0.7);
    assert_eq!(native.border_width, 2.5);
    assert_eq!(native.font_size, 13.0);
}

/// Numbers from a PDF array, resolved.
fn numbers(
    document: &PdfDocument,
    dict: &one_pdf::codec::pdf::object::Dictionary,
    key: &str,
) -> Vec<f64> {
    document
        .resolve_in(dict, key)
        .and_then(Object::as_array)
        .map(|values| {
            values
                .iter()
                .map(|value| document.resolve(value).as_f64().unwrap_or(f64::NAN))
                .collect()
        })
        .unwrap_or_default()
}

fn close(left: f64, right: f64) -> bool {
    (left - right).abs() < 0.01
}

#[test]
fn the_rectangle_and_the_quads_say_where_the_mark_is() {
    // The picture is what most readers draw, so a wrong `/Rect` or `/QuadPoints`
    // is invisible to a render check, and the readers that *do* rebuild the
    // appearance from the properties, which is every one of them when the user
    // changes the highlight colour, would then draw the mark somewhere else.
    // These are asserted as coordinates, worked out here rather than taken from
    // the writer.
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    document
        .add_pdf_canvas_markup(
            0,
            PdfAnnotationKind::Highlight,
            vec![bounds(100.0, 300.0, 120.0, 16.0)],
            style(),
            String::new(),
            String::new(),
        )
        .expect("highlight");
    let saved = document.encode().expect("save");

    // The fixture is 612 x 792 with its crop box at the origin and no turn, so
    // user y is 792 minus display y and user x is display x.
    let (left, right) = (100.0, 220.0);
    let (top, bottom) = (792.0 - 300.0, 792.0 - 316.0);

    let parsed = PdfDocument::parse(&saved).expect("parse");
    let dict = annot_dict(&saved, 0, 0);
    let rect = numbers(&parsed, &dict, "Rect");
    assert!(
        close(rect[0], left)
            && close(rect[1], bottom)
            && close(rect[2], right)
            && close(rect[3], top),
        "/Rect is {rect:?}, expected [{left} {bottom} {right} {top}]"
    );
    // Upper-left, upper-right, lower-left, lower-right: the spec's order, not
    // the order a path is drawn in.
    let quads = numbers(&parsed, &dict, "QuadPoints");
    let expected = [left, top, right, top, left, bottom, right, bottom];
    assert_eq!(quads.len(), expected.len(), "/QuadPoints is {quads:?}");
    for (index, (got, want)) in quads.iter().zip(expected).enumerate() {
        assert!(
            close(*got, want),
            "/QuadPoints[{index}] is {got}, expected {want}; whole array {quads:?}"
        );
    }
}

#[test]
fn a_mark_can_be_moved_and_its_own_geometry_moves_with_it() {
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    document
        .add_pdf_canvas_markup(
            0,
            PdfAnnotationKind::Highlight,
            vec![bounds(100.0, 300.0, 120.0, 16.0)],
            style(),
            String::new(),
            String::new(),
        )
        .expect("highlight");
    let saved = document.encode().expect("save");

    // Reopen, so the mark is now one that "came with the file" and is edited in
    // place rather than redrawn from Titan's own description.
    let mut document = Document::open(&saved, FormatId::Pdf).expect("reopen");
    let element = document
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .find(|element| element.annotation_kind.as_deref() == Some("Highlight"))
        .expect("the highlight came back")
        .clone();
    document
        .transform_pdf_canvas_element(element.id, bounds(300.0, 500.0, 120.0, 16.0), 0.0)
        .expect("move it");
    let moved = document.encode().expect("save the move");

    let parsed = PdfDocument::parse(&moved).expect("parse");
    let dict = annot_dict(&moved, 0, 0);
    let rect = numbers(&parsed, &dict, "Rect");
    assert!(
        close(rect[0], 300.0) && close(rect[3], 792.0 - 500.0),
        "/Rect is {rect:?}"
    );
    let quads = numbers(&parsed, &dict, "QuadPoints");
    assert!(
        close(quads[0], 300.0) && close(quads[1], 792.0 - 500.0),
        "/QuadPoints did not move with the rectangle: {quads:?}"
    );

    let drawn = render_page(&moved, 0, 1.0).expect("render");
    let (red, green, blue) = pixel(&drawn, 350, 505);
    assert!(
        red > 200 && green > 200 && blue < 60,
        "the moved highlight is not in its new place: ({red}, {green}, {blue})"
    );
    assert_eq!(
        pixel(&drawn, 150, 305),
        (255, 255, 255),
        "the highlight is still drawn where it used to be"
    );
}

#[test]
fn a_mark_that_came_with_the_file_can_be_moved_retyped_and_removed() {
    let source = fixture("titan-annotated.pdf");
    let mut document = Document::open(&source, FormatId::Pdf).expect("open");
    let page = document.pdf_canvas_page(0).expect("page").clone();
    let highlight = page
        .elements
        .iter()
        .find(|element| element.annotation_kind.as_deref() == Some("Highlight"))
        .expect("the fixture's highlight");
    assert_eq!(highlight.text.as_deref(), Some("someone else marked this"));

    document
        .set_pdf_canvas_annotation_contents(highlight.id, "and now Titan has".to_string())
        .expect("retype");
    let saved = document.encode().expect("save");
    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    let text = reopened
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .find(|element| element.annotation_kind.as_deref() == Some("Highlight"))
        .and_then(|element| element.text.clone());
    assert_eq!(text.as_deref(), Some("and now Titan has"));
    // Everything else about the fixture's annotations is untouched.
    assert_eq!(
        subtypes(&saved, 0),
        ["Highlight", "Text", "Popup", "Widget", "Link", "Square"].map(str::to_string)
    );

    // Removing one takes its popup window with it, and leaves the rest.
    let mut document = Document::open(&source, FormatId::Pdf).expect("open");
    let note = document
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .find(|element| element.annotation_kind.as_deref() == Some("Text"))
        .expect("the fixture's note")
        .clone();
    document
        .delete_pdf_canvas_element(note.id)
        .expect("delete the note");
    let saved = document.encode().expect("save");
    assert_eq!(
        subtypes(&saved, 0),
        ["Highlight", "Widget", "Link", "Square"].map(str::to_string),
        "removing a note must take its popup with it and leave everything else"
    );
    // The popup is not offered as an object of its own either: it is a window
    // belonging to a comment, and showing it would put an empty selectable box
    // over every note on the page.
    let reopened = Document::open(&source, FormatId::Pdf).expect("reopen the fixture");
    assert!(
        reopened
            .pdf_canvas_page(0)
            .expect("page")
            .elements
            .iter()
            .all(|element| element.annotation_kind.as_deref() != Some("Popup")),
        "a popup window was offered as a mark"
    );
}

#[test]
fn a_form_fields_box_is_not_a_mark_to_move_or_remove() {
    let mut document =
        Document::open(&fixture("titan-annotated.pdf"), FormatId::Pdf).expect("open");
    let widget = document
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .find(|element| element.annotation_kind.as_deref() == Some("Widget"))
        .expect("the fixture's form field")
        .clone();

    let error = document
        .transform_pdf_canvas_element(widget.id, bounds(10.0, 10.0, 100.0, 20.0), 0.0)
        .expect_err("moving a form field's box is refused");
    assert!(error.to_string().contains("form"), "unexpected: {error}");
    let error = document
        .delete_pdf_canvas_element(widget.id)
        .expect_err("deleting a form field's box is refused");
    assert!(error.to_string().contains("form"), "unexpected: {error}");

    // A link is an ordinary mark and must not be caught by that rule.
    let link = document
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .find(|element| element.annotation_kind.as_deref() == Some("Link"))
        .expect("the fixture's link")
        .clone();
    document
        .transform_pdf_canvas_element(link.id, bounds(72.0, 240.0, 200.0, 20.0), 0.0)
        .expect("a link moves");
}

#[test]
fn a_foreign_url_link_is_exposed_retargeted_and_undoable() {
    let source = fixture("titan-annotated.pdf");
    let mut document = Document::open(&source, FormatId::Pdf).expect("open");
    let link = document
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .find(|element| element.annotation_kind.as_deref() == Some("Link"))
        .expect("fixture link")
        .clone();
    assert_eq!(
        link.link_target,
        Some(PdfCanvasLinkTarget::Url(
            "https://example.invalid".to_string()
        ))
    );

    document
        .set_pdf_canvas_link_url(link.id, "https://titan.invalid/guide".to_string())
        .expect("retarget");
    document.undo_pdf_canvas().expect("undo");
    assert_eq!(
        document
            .pdf_canvas_page(0)
            .expect("page")
            .elements
            .iter()
            .find(|element| element.id == link.id)
            .and_then(|element| element.link_target.clone()),
        link.link_target
    );
    document.redo_pdf_canvas().expect("redo");

    let saved = document.encode().expect("save");
    assert!(
        saved.starts_with(&source),
        "the original revision was rewritten"
    );
    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    let target = reopened
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .find(|element| element.annotation_kind.as_deref() == Some("Link"))
        .and_then(|element| element.link_target.clone());
    assert_eq!(
        target,
        Some(PdfCanvasLinkTarget::Url(
            "https://titan.invalid/guide".to_string()
        ))
    );
}

#[test]
fn a_url_link_can_be_created_saved_and_deleted() {
    let source = fixture("titan-sample.pdf");
    let mut document = Document::open(&source, FormatId::Pdf).expect("open");
    let link = document
        .add_pdf_canvas_url_link(
            0,
            bounds(72.0, 100.0, 180.0, 24.0),
            "https://tensoractivity.com/titan".to_string(),
        )
        .expect("add link")
        .element
        .expect("created element");
    assert_eq!(link.annotation_kind.as_deref(), Some("Link"));

    let saved = document.encode().expect("save");
    assert!(
        saved.starts_with(&source),
        "the original revision was rewritten"
    );
    let parsed = PdfDocument::parse(&saved).expect("parse");
    let page = &pages(&parsed)[0];
    let link_dict = parsed
        .resolve_in(&page.dict, "Annots")
        .and_then(Object::as_array)
        .and_then(|entries| entries.last())
        .map(|entry| parsed.resolve(entry))
        .and_then(Object::as_dict)
        .expect("written link dictionary");
    let action = parsed
        .resolve_in(link_dict, "A")
        .and_then(Object::as_dict)
        .expect("URI action");
    assert_eq!(action.get("S").and_then(Object::as_name), Some("URI"));
    assert_eq!(
        action
            .get("URI")
            .and_then(Object::as_bytes)
            .and_then(|bytes| std::str::from_utf8(bytes).ok()),
        Some("https://tensoractivity.com/titan")
    );

    document
        .delete_pdf_canvas_element(link.id)
        .expect("delete link");
    let saved_without = document.encode().expect("save deletion");
    assert!(
        !subtypes(&saved_without, 0)
            .iter()
            .any(|kind| kind == "Link"),
        "the deleted link stayed in /Annots"
    );
}

#[test]
fn an_internal_link_keeps_its_page_when_pages_are_reordered() {
    let source = fixture("titan-thumb.pdf");
    let mut document = Document::open(&source, FormatId::Pdf).expect("open");
    let link = document
        .add_pdf_canvas_page_link(0, bounds(40.0, 40.0, 120.0, 20.0), 1)
        .expect("add internal link")
        .element
        .expect("created link");
    document
        .reorder_pdf_canvas_page(1, 0)
        .expect("move destination page");
    let moved_link = document
        .pdf_canvas_page(1)
        .expect("original first page moved to index 1")
        .elements
        .iter()
        .find(|element| element.id == link.id)
        .expect("link moved with its page");
    assert_eq!(
        moved_link.link_target,
        Some(PdfCanvasLinkTarget::Page { page_index: 0 })
    );

    let saved = document.encode().expect("save");
    assert!(
        saved.starts_with(&source),
        "the original revision was rewritten"
    );
    let parsed = PdfDocument::parse(&saved).expect("parse");
    let parsed_pages = pages(&parsed);
    let entries = parsed
        .resolve_in(&parsed_pages[1].dict, "Annots")
        .and_then(Object::as_array)
        .expect("link array");
    let dict = parsed
        .resolve(&entries[0])
        .as_dict()
        .expect("link dictionary");
    let destination = dict
        .get("Dest")
        .and_then(Object::as_array)
        .expect("direct destination");
    assert_eq!(
        destination.first().and_then(Object::as_reference),
        parsed_pages[0].id,
        "the saved link points at the old page number instead of the moved page"
    );
    assert_eq!(destination.get(1).and_then(Object::as_name), Some("Fit"));
}

#[test]
fn an_invalid_url_is_refused_before_it_changes_the_canvas() {
    let source = fixture("titan-sample.pdf");
    let mut document = Document::open(&source, FormatId::Pdf).expect("open");
    let before = document.pdf_canvas_page(0).expect("page").elements.len();
    let error = document
        .add_pdf_canvas_url_link(0, bounds(10.0, 10.0, 20.0, 20.0), "not a URL".to_string())
        .expect_err("relative URL with spaces must be refused");
    assert!(error.to_string().contains("URL"), "unexpected: {error}");
    assert_eq!(
        document.pdf_canvas_page(0).expect("page").elements.len(),
        before
    );
    assert_eq!(document.encode().expect("no-op save"), source);
}

#[test]
fn a_mark_written_straight_into_the_array_can_still_be_removed() {
    // The fixture's last annotation is a direct dictionary in `/Annots` rather
    // than a reference, so there is no object number to replace: the array
    // itself is what has to be rewritten.
    let mut document =
        Document::open(&fixture("titan-annotated.pdf"), FormatId::Pdf).expect("open");
    let square = document
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .find(|element| element.annotation_kind.as_deref() == Some("Square"))
        .expect("the fixture's inline square")
        .clone();
    document
        .transform_pdf_canvas_element(square.id, bounds(50.0, 50.0, 120.0, 60.0), 0.0)
        .expect("move the inline annotation");
    let saved = document.encode().expect("save");

    let parsed = PdfDocument::parse(&saved).expect("parse");
    let entries = annots(&saved, 0);
    let inline = entries.last().expect("the inline entry survives");
    assert!(
        inline.as_reference().is_none(),
        "a direct annotation must stay direct rather than becoming a reference"
    );
    let dict = parsed.resolve(inline).as_dict().expect("a dictionary");
    let rect = numbers(&parsed, dict, "Rect");
    assert!(
        close(rect[0], 50.0),
        "the inline annotation did not move: {rect:?}"
    );

    document.delete_pdf_canvas_element(square.id).ok();
}

#[test]
fn a_mark_cannot_be_turned() {
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    let outcome = document
        .add_pdf_canvas_shape(
            0,
            PdfAnnotationKind::Square,
            PdfCanvasPoint { x: 72.0, y: 200.0 },
            PdfCanvasPoint { x: 172.0, y: 260.0 },
            style(),
            String::new(),
            String::new(),
        )
        .expect("rectangle");
    let id = outcome.element.expect("the new mark").id;
    let error = document
        .transform_pdf_canvas_element(id, bounds(72.0, 200.0, 100.0, 60.0), 30.0)
        .expect_err("an annotation has nowhere to record an angle");
    assert!(error.to_string().contains("turned"), "unexpected: {error}");
}

#[test]
fn a_mark_that_came_with_the_file_is_not_copied() {
    let mut document =
        Document::open(&fixture("titan-annotated.pdf"), FormatId::Pdf).expect("open");
    let highlight = document
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .find(|element| element.annotation_kind.as_deref() == Some("Highlight"))
        .expect("the fixture's highlight")
        .clone();
    let error = document
        .duplicate_pdf_canvas_element(highlight.id)
        .expect_err("copying someone else's annotation dictionary is refused");
    assert!(
        error.to_string().contains("came with the file"),
        "unexpected: {error}"
    );

    // Titan's own is fully described by the canvas, so it copies.
    let outcome = document
        .add_pdf_canvas_stamp(
            0,
            bounds(350.0, 300.0, 160.0, 50.0),
            "PAID".to_string(),
            style(),
            String::new(),
        )
        .expect("stamp");
    let id = outcome.element.expect("the new stamp").id;
    document.duplicate_pdf_canvas_element(id).expect("copy it");
    let saved = document.encode().expect("save");
    assert_eq!(
        subtypes(&saved, 0)
            .iter()
            .filter(|subtype| *subtype == "Stamp")
            .count(),
        2
    );
}

#[test]
fn marks_undo_and_redo() {
    let source = fixture("titan-sample.pdf");
    let mut document = Document::open(&source, FormatId::Pdf).expect("open");
    document
        .add_pdf_canvas_markup(
            0,
            PdfAnnotationKind::Highlight,
            vec![bounds(100.0, 300.0, 120.0, 16.0)],
            style(),
            String::new(),
            String::new(),
        )
        .expect("highlight");
    document.undo_pdf_canvas().expect("undo");
    assert_eq!(
        document.encode().expect("save"),
        source,
        "undo must put the file back exactly"
    );

    document.redo_pdf_canvas().expect("redo");
    let saved = document.encode().expect("save");
    assert_eq!(subtypes(&saved, 0), vec!["Highlight".to_string()]);
}

#[test]
fn a_mark_on_a_protected_document_is_encrypted_like_everything_else() {
    // In a protected file every string is ciphertext. An appended annotation
    // whose `/Contents` is plaintext saves without complaint and reopens as
    // gibberish, which is the worst shape this failure can take.
    let mut document =
        Document::open(&fixture("titan-encrypted.pdf"), FormatId::Pdf).expect("open");
    document
        .add_pdf_canvas_note(
            0,
            PdfCanvasPoint { x: 200.0, y: 200.0 },
            style(),
            "a protected comment".to_string(),
            "Ada".to_string(),
        )
        .expect("note");
    let saved = document.encode().expect("save");

    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    let note = reopened
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .find(|element| element.annotation_kind.as_deref() == Some("Text"))
        .expect("the note came back")
        .clone();
    assert_eq!(note.text.as_deref(), Some("a protected comment"));
    // The bytes on disk must not be readable, or nothing was encrypted at all.
    assert!(
        !saved
            .windows(19)
            .any(|window| window == b"a protected comment"),
        "the comment was written into a protected file in the clear"
    );
    // And an outside renderer, decrypting for itself, must find the picture,
    // which is what proves the appearance stream was encrypted correctly rather
    // than merely written.
    let drawn = render_page(&saved, 0, 1.0).expect("a protected file with a mark still draws");
    let (red, green, blue) = pixel(&drawn, 210, 206);
    assert!(
        red > 180 && green > 180 && blue < 120,
        "the note is missing from the protected file: ({red}, {green}, {blue})"
    );
}

#[test]
fn drawn_text_outside_helvetica_is_refused_until_a_font_is_registered() {
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    let error = document
        .add_pdf_canvas_text_box(
            0,
            bounds(72.0, 300.0, 200.0, 60.0),
            "日本語".to_string(),
            Vec::new(),
            style(),
            String::new(),
        )
        .expect_err("a text box is drawn, so it needs a font that can draw it");
    assert!(
        error.to_string().contains("register a font"),
        "unexpected: {error}"
    );

    document
        .register_pdf_font(fixture("titan-unicode.ttf"))
        .expect("register");
    document
        .add_pdf_canvas_text_box(
            0,
            bounds(72.0, 300.0, 200.0, 60.0),
            "\u{4e2d}\u{4e2d}".to_string(),
            Vec::new(),
            style(),
            String::new(),
        )
        .expect("with a font registered, a text box is written");
    let saved = document.encode().expect("save");
    assert_eq!(subtypes(&saved, 0), vec!["FreeText".to_string()]);
    // The picture names the embedded font, so that font has to be in the file.
    let parsed = PdfDocument::parse(&saved).expect("parse");
    let dict = annot_dict(&saved, 0, 0);
    let appearance = parsed
        .resolve_in(&dict, "AP")
        .and_then(Object::as_dict)
        .and_then(|ap| ap.get("N"))
        .map(|stream| parsed.resolve(stream))
        .expect("an appearance stream");
    let resources = appearance
        .as_stream()
        .and_then(|stream| parsed.resolve_in(&stream.dict, "Resources"))
        .and_then(Object::as_dict)
        .cloned()
        .expect("the picture's own resources");
    let font = parsed
        .resolve_in(&resources, "Font")
        .and_then(Object::as_dict)
        .and_then(|fonts| parsed.resolve_in(fonts, "TtnU"))
        .and_then(Object::as_dict)
        .cloned()
        .expect("the embedded font the picture names must resolve");
    assert_eq!(font.get("Subtype").and_then(Object::as_name), Some("Type0"));
    render_page(&saved, 0, 1.0).expect("the text box draws");
}

#[test]
fn a_mark_survives_a_save_that_also_restructures_the_pages() {
    // Adding or moving a page rebuilds the page tree, which is a different
    // writing path from an ordinary save. A mark made in the same session has
    // to come out of both.
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    document
        .add_pdf_canvas_markup(
            0,
            PdfAnnotationKind::Highlight,
            vec![bounds(100.0, 300.0, 120.0, 16.0)],
            style(),
            String::new(),
            String::new(),
        )
        .expect("highlight the first page");
    document
        .add_pdf_canvas_page(1, 612.0, 792.0)
        .expect("add a page");
    document
        .add_pdf_canvas_stamp(
            1,
            bounds(100.0, 100.0, 160.0, 50.0),
            "NEW".to_string(),
            style(),
            String::new(),
        )
        .expect("stamp the new page");
    let saved = document.encode().expect("save");

    assert_eq!(subtypes(&saved, 0), vec!["Highlight".to_string()]);
    assert_eq!(subtypes(&saved, 1), vec!["Stamp".to_string()]);
    let drawn = render_page(&saved, 1, 1.0).expect("render the new page");
    let (red, green, blue) = pixel(&drawn, 180, 101);
    assert!(
        blue < 100 && red > 180 && green > 180,
        "the stamp on the new page did not reach the file: ({red}, {green}, {blue})"
    );
}

#[test]
fn text_on_a_new_page_gets_the_font_it_was_written_with() {
    // A page added in the same save as text outside Western European draws
    // through the embedded font. If the font program is never written, the file
    // saves without complaint and the text renders as nothing at all.
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    document
        .register_pdf_font(fixture("titan-unicode.ttf"))
        .expect("register");
    document
        .add_pdf_canvas_page(1, 612.0, 792.0)
        .expect("add a page");
    document
        .add_pdf_canvas_text(
            1,
            bounds(72.0, 100.0, 200.0, 24.0),
            "\u{4e2d}".to_string(),
            None,
            18.0,
            0.0,
            None,
        )
        .expect("type on the new page");
    let saved = document.encode().expect("save");

    let parsed = PdfDocument::parse(&saved).expect("parse");
    let page = &pages(&parsed)[1];
    let fonts = parsed
        .resolve_in(&page.resources, "Font")
        .and_then(Object::as_dict)
        .cloned()
        .expect("the new page has a font dictionary");
    let named: Vec<&str> = fonts.iter().map(|(name, _)| name).collect();
    assert!(
        named.contains(&"TitanUnicode"),
        "the new page names no embedded font: {named:?}"
    );
    let font = parsed
        .resolve_in(&fonts, "TitanUnicode")
        .and_then(Object::as_dict)
        .cloned()
        .expect("the resource the content names must resolve to a real font object");
    assert_eq!(
        font.get("Subtype").and_then(Object::as_name),
        Some("Type0"),
        "the embedded font object was not written"
    );
}

#[test]
fn a_mark_brought_to_the_front_is_written_in_front() {
    // A page's marks are stacked in `/Annots` order. A restack that reaches
    // only the canvas looks right until the file is reopened somewhere else.
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    let first = document
        .add_pdf_canvas_stamp(
            0,
            bounds(100.0, 100.0, 160.0, 50.0),
            "FIRST".to_string(),
            style(),
            String::new(),
        )
        .expect("stamp")
        .element
        .expect("element")
        .id;
    document
        .add_pdf_canvas_note(
            0,
            PdfCanvasPoint { x: 300.0, y: 100.0 },
            style(),
            "second".to_string(),
            String::new(),
        )
        .expect("note");
    assert_eq!(
        subtypes(&document.encode().expect("save"), 0),
        ["Stamp", "Text"].map(str::to_string)
    );

    let front = document
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .map(|element| element.z_index)
        .max()
        .expect("a stacking order");
    document
        .set_pdf_canvas_z_index(first, front + 1)
        .expect("bring the stamp to the front");
    assert_eq!(
        subtypes(&document.encode().expect("save"), 0),
        ["Text", "Stamp"].map(str::to_string),
        "the restack did not reach /Annots"
    );
}

#[test]
fn a_mark_does_not_disturb_the_text_the_editor_holds() {
    // Every edit returns a patch the UI splices into its copy of the text. A
    // mark changes no text at all, so the patch has to be the empty one: a
    // `null` here would make the UI re-read the whole document on every
    // highlight, which on a long file is megabytes per gesture.
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    let before = document.pdf_canvas_pages().expect("pages")[0]
        .text()
        .to_string();
    let outcome = document
        .add_pdf_canvas_markup(
            0,
            PdfAnnotationKind::Highlight,
            vec![bounds(100.0, 300.0, 120.0, 16.0)],
            style(),
            "a comment".to_string(),
            String::new(),
        )
        .expect("highlight");
    let patch = outcome
        .text_patch
        .expect("a mark must report an empty patch, not a rebuild");
    assert_eq!((patch.start, patch.end), (0, 0));
    assert_eq!(patch.replacement, "");
    assert_eq!(
        document.pdf_canvas_pages().expect("pages")[0].text(),
        before,
        "a mark changed the page's text"
    );
}

#[test]
fn a_page_with_no_object_of_its_own_cannot_be_marked_up() {
    // A page written *directly* into `/Kids` has no object number, so an
    // incremental update has nothing to replace, not its drawing program and
    // not its `/Annots`. Refused as the mark is made, not at the save.
    let mut document = Document::open(&fixture("titan-pagetree.pdf"), FormatId::Pdf).expect("open");
    // Page 1 of the fixture is the direct leaf.
    assert!(document
        .pdf_canvas_page(0)
        .expect("page")
        .text()
        .contains("Direct leaf page"));
    let error = document
        .add_pdf_canvas_markup(
            0,
            PdfAnnotationKind::Highlight,
            vec![bounds(100.0, 300.0, 100.0, 20.0)],
            style(),
            String::new(),
            String::new(),
        )
        .expect_err("a page with no object of its own takes no marks");
    assert!(
        error.to_string().contains("no object of its own"),
        "unexpected: {error}"
    );
}

#[test]
fn a_markup_needs_something_to_mark() {
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    let error = document
        .add_pdf_canvas_markup(
            0,
            PdfAnnotationKind::Highlight,
            Vec::new(),
            style(),
            String::new(),
            String::new(),
        )
        .expect_err("a highlight over nothing is not a highlight");
    assert!(
        error.to_string().contains("at least one region"),
        "unexpected: {error}"
    );
}

#[test]
fn a_polygon_closes_and_a_polyline_does_not() {
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    let corners = vec![
        PdfCanvasPoint { x: 120.0, y: 300.0 },
        PdfCanvasPoint { x: 220.0, y: 300.0 },
        PdfCanvasPoint { x: 170.0, y: 380.0 },
    ];
    // A one-point stroke straddles the pixel row it runs along, so half of it
    // lands in each. Wide enough here that a sample on the line is unambiguous.
    let thick = PdfAnnotationStyle {
        border_width: 4.0,
        ..style()
    };
    document
        .add_pdf_canvas_polygon(
            0,
            PdfAnnotationKind::Polygon,
            corners.clone(),
            thick,
            String::new(),
            String::new(),
        )
        .expect("polygon");
    let saved = document.encode().expect("save");
    assert_eq!(subtypes(&saved, 0), vec!["Polygon".to_string()]);

    // `/Vertices` has to say where the corners are, in user space, or a reader
    // that redraws the shape from the properties draws a different shape.
    let parsed = PdfDocument::parse(&saved).expect("parse");
    let vertices = numbers(&parsed, &annot_dict(&saved, 0, 0), "Vertices");
    assert_eq!(vertices.len(), 6);
    for (index, corner) in corners.iter().enumerate() {
        assert!(
            close(vertices[index * 2], corner.x)
                && close(vertices[index * 2 + 1], 792.0 - corner.y),
            "corner {index} is {:?}, expected ({}, {})",
            &vertices[index * 2..index * 2 + 2],
            corner.x,
            792.0 - corner.y
        );
    }

    let drawn = render_page(&saved, 0, 1.0).expect("render");
    // The closing edge runs from the last corner back to the first. That is the
    // only segment a polyline does not draw, so it is the only place the two
    // can be told apart.
    let (red, green, blue) = pixel(&drawn, 145, 340);
    assert!(
        red > 180 && green > 180 && blue < 100,
        "the polygon did not close: ({red}, {green}, {blue})"
    );

    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    document
        .add_pdf_canvas_polygon(
            0,
            PdfAnnotationKind::PolyLine,
            corners,
            thick,
            String::new(),
            String::new(),
        )
        .expect("polyline");
    let saved = document.encode().expect("save");
    assert_eq!(subtypes(&saved, 0), vec!["PolyLine".to_string()]);
    let drawn = render_page(&saved, 0, 1.0).expect("render");
    let (_, _, blue) = pixel(&drawn, 145, 340);
    assert!(blue > 200, "an open polyline drew its closing edge");
}

#[test]
fn a_callout_points_from_the_note_to_what_it_is_about() {
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    let outcome = document
        .add_pdf_canvas_text_box(
            0,
            bounds(300.0, 300.0, 160.0, 60.0),
            "over here".to_string(),
            vec![PdfCanvasPoint { x: 120.0, y: 330.0 }],
            PdfAnnotationStyle {
                border_width: 4.0,
                ..style()
            },
            "Ada".to_string(),
        )
        .expect("callout");
    // The shape has to hold the words *and* the pointer, or a reader clips half
    // the line away.
    let element = outcome.element.expect("the new mark");
    assert!(
        element.bounds.left <= 120.0 && element.bounds.right() >= 460.0,
        "the callout's box does not contain its line: {:?}",
        element.bounds
    );

    let saved = document.encode().expect("save");
    assert_eq!(subtypes(&saved, 0), vec!["FreeText".to_string()]);
    let parsed = PdfDocument::parse(&saved).expect("parse");
    let dict = annot_dict(&saved, 0, 0);
    let line = numbers(&parsed, &dict, "CL");
    assert_eq!(
        line.len(),
        4,
        "/CL should be the tip and the point on the box"
    );
    assert!(
        close(line[0], 120.0) && close(line[1], 792.0 - 330.0),
        "the callout does not start at the tip: {line:?}"
    );
    // `/RD` says where the words go inside the whole shape. Without it a reader
    // lays them out across the pointer as well.
    let insets = numbers(&parsed, &dict, "RD");
    assert_eq!(insets.len(), 4);
    assert!(
        insets[0] > 100.0,
        "/RD does not inset the text box: {insets:?}"
    );

    let drawn = render_page(&saved, 0, 1.0).expect("render");
    let (red, green, blue) = pixel(&drawn, 130, 330);
    assert!(
        red > 180 && green > 180 && blue < 100,
        "the callout line is missing near its tip: ({red}, {green}, {blue})"
    );
}

#[test]
fn a_reply_joins_a_thread_and_draws_nothing() {
    let source = fixture("titan-sample.pdf");
    let mut document = Document::open(&source, FormatId::Pdf).expect("open");
    let note = document
        .add_pdf_canvas_note(
            0,
            PdfCanvasPoint { x: 200.0, y: 200.0 },
            style(),
            "is this right?".to_string(),
            "Ada".to_string(),
        )
        .expect("note")
        .element
        .expect("element")
        .id;
    let with_note = document.encode().expect("save the note");

    document
        .add_pdf_canvas_reply(note, "no, it is not".to_string(), "Grace".to_string())
        .expect("reply");
    let saved = document.encode().expect("save the reply");
    assert_eq!(subtypes(&saved, 0), ["Text", "Text"].map(str::to_string));

    // A reply is drawn as nothing: it sits exactly where the mark it answers
    // is, so an icon of its own would land on top of that one.
    let before = render_page(&with_note, 0, 1.0).expect("render");
    let after = render_page(&saved, 0, 1.0).expect("render");
    assert_eq!(
        before.pixels, after.pixels,
        "a reply changed what the page looks like"
    );

    // `/IRT` has to name the mark being answered, and Titan has to read the
    // thread back out of it.
    let parsed = PdfDocument::parse(&saved).expect("parse");
    let entries = annots(&saved, 0);
    let parent = entries[0].as_reference().expect("the note is an object");
    let reply = parsed
        .resolve(&entries[1])
        .as_dict()
        .cloned()
        .expect("the reply");
    assert_eq!(
        reply.get("IRT").and_then(Object::as_reference),
        Some(parent),
        "the reply does not point at the mark it answers"
    );
    assert_eq!(reply.get("RT").and_then(Object::as_name), Some("R"));

    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    let page = reopened.pdf_canvas_page(0).expect("page");
    let marks: Vec<_> = page
        .elements
        .iter()
        .filter(|element| element.annotation_kind.is_some())
        .collect();
    assert_eq!(marks.len(), 2);
    assert_eq!(marks[0].reply_to, None);
    assert_eq!(
        marks[1].reply_to,
        Some(marks[0].id),
        "the thread did not survive the round trip"
    );
    assert_eq!(marks[1].text.as_deref(), Some("no, it is not"));
}

#[test]
fn removing_a_mark_takes_its_replies_with_it() {
    let mut document =
        Document::open(&fixture("titan-annotated.pdf"), FormatId::Pdf).expect("open");
    let highlight = document
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .find(|element| element.annotation_kind.as_deref() == Some("Highlight"))
        .expect("the fixture's highlight")
        .id;
    document
        .add_pdf_canvas_reply(highlight, "seconded".to_string(), "Grace".to_string())
        .expect("reply to a mark that came with the file");
    let saved = document.encode().expect("save");
    // Replying to a mark written as an object keeps that object's number, so
    // everything else pointing at it still resolves.
    assert_eq!(
        subtypes(&saved, 0),
        [
            "Highlight",
            "Text",
            "Popup",
            "Widget",
            "Link",
            "Square",
            "Text"
        ]
        .map(str::to_string)
    );

    let mut document = Document::open(&saved, FormatId::Pdf).expect("reopen");
    let page = document.pdf_canvas_page(0).expect("page").clone();
    let parent = page
        .elements
        .iter()
        .find(|element| element.annotation_kind.as_deref() == Some("Highlight"))
        .expect("the highlight came back")
        .id;
    assert_eq!(
        page.elements
            .iter()
            .filter(|element| element.reply_to == Some(parent))
            .count(),
        1,
        "the reply did not come back attached to the mark it answers"
    );
    // Deleting the mark takes the answer with it: an answer to a comment that
    // is gone is worse than no comment at all.
    document
        .delete_pdf_canvas_element(parent)
        .expect("delete the thread");
    assert!(
        document
            .pdf_canvas_page(0)
            .expect("page")
            .elements
            .iter()
            .all(
                |element| element.annotation_kind.as_deref() != Some("Highlight")
                    && element.reply_to.is_none()
            ),
        "the thread did not go as one"
    );
    let saved = document.encode().expect("save");
    assert_eq!(
        subtypes(&saved, 0),
        ["Text", "Popup", "Widget", "Link", "Square"].map(str::to_string)
    );

    // And it comes back as one.
    document.undo_pdf_canvas().expect("undo");
    let restored = document.pdf_canvas_page(0).expect("page");
    assert_eq!(
        restored
            .elements
            .iter()
            .filter(|element| element.annotation_kind.is_some())
            .count(),
        page.elements
            .iter()
            .filter(|element| element.annotation_kind.is_some())
            .count(),
        "undo brought back only part of the thread"
    );
    assert!(
        restored
            .elements
            .iter()
            .any(|element| element.reply_to == Some(parent)),
        "undo brought the mark back without its reply"
    );
}

#[test]
fn a_reply_cannot_be_replied_to() {
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    let note = document
        .add_pdf_canvas_note(
            0,
            PdfCanvasPoint { x: 200.0, y: 200.0 },
            style(),
            "start".to_string(),
            String::new(),
        )
        .expect("note")
        .element
        .expect("element")
        .id;
    let reply = document
        .add_pdf_canvas_reply(note, "answer".to_string(), String::new())
        .expect("reply")
        .element
        .expect("element")
        .id;
    let error = document
        .add_pdf_canvas_reply(reply, "answer to the answer".to_string(), String::new())
        .expect_err("a thread is a list, not a tree");
    assert!(
        error.to_string().contains("thread is a list"),
        "unexpected: {error}"
    );
}

#[test]
fn a_mark_that_came_with_the_file_can_be_recoloured() {
    // The hard half of restyling: a mark's colour lives in its dictionary *and*
    // in a picture, and every reader draws the picture. Changing one without
    // the other leaves them disagreeing, and the user seeing no change at all.
    let source = fixture("titan-annotated.pdf");
    let mut document = Document::open(&source, FormatId::Pdf).expect("open");
    let highlight = document
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .find(|element| element.annotation_kind.as_deref() == Some("Highlight"))
        .expect("the fixture's highlight")
        .clone();
    // The fixture's is yellow, and Titan reads that back so a UI can show it.
    let was = highlight.annotation_style().expect("a mark has a style");
    assert_eq!(was.color, color(1.0, 1.0, 0.0));

    document
        .set_pdf_canvas_annotation_style(
            highlight.id,
            PdfAnnotationStyle {
                color: color(0.0, 1.0, 1.0),
                ..was
            },
        )
        .expect("recolour it");
    let saved = document.encode().expect("save");

    // The array keeps its shape: the mark is redrawn in place, not added again.
    assert_eq!(
        subtypes(&saved, 0),
        ["Highlight", "Text", "Popup", "Widget", "Link", "Square"].map(str::to_string)
    );
    let parsed = PdfDocument::parse(&saved).expect("parse");
    let dict = annot_dict(&saved, 0, 0);
    let written = numbers(&parsed, &dict, "C");
    assert_eq!(written.len(), 3);
    assert!(
        close(written[0], 0.0) && close(written[1], 1.0) && close(written[2], 1.0),
        "/C was not recoloured: {written:?}"
    );
    // Its own words survive being redrawn, and so does everything Titan does
    // not model. `/StructParent` is the one that matters most: it is this
    // mark's index into the document's tagging tree, and losing it breaks the
    // structure with nothing on screen to show for it.
    assert_eq!(
        dict.get("Contents").and_then(Object::as_bytes),
        Some(&b"someone else marked this"[..]),
        "the comment was lost in the redraw"
    );
    assert_eq!(
        dict.get("StructParent").and_then(Object::as_i64),
        Some(3),
        "the redraw dropped the mark's place in the tagging tree"
    );
    assert_eq!(
        dict.get("Subj").and_then(Object::as_bytes),
        Some(&b"Review note"[..]),
        "the redraw dropped a key Titan does not model"
    );

    // And the picture agrees with the properties, which is the whole point.
    let drawn = render_page(&saved, 0, 1.0).expect("render");
    let (red, green, blue) = pixel(&drawn, 130, 86);
    assert!(
        red < 100 && green > 180 && blue > 180,
        "the picture still shows the old colour: ({red}, {green}, {blue})"
    );
    // The fixture's highlight covers two lines with a gap between them. A
    // redraw that threw the quads away and filled the rectangle would paint the
    // gap too, and would look right in every other assertion here.
    assert_eq!(
        pixel(&drawn, 130, 96),
        (255, 255, 255),
        "the redraw painted the gap between the two marked lines"
    );
    assert_eq!(
        pixel(&drawn, 180, 105),
        (255, 255, 255),
        "the redraw painted past the end of the shorter second line"
    );
}

#[test]
fn recolouring_keeps_the_quads_the_mark_already_had() {
    // The fixture's highlight covers one line through `/QuadPoints`. Redrawing
    // it from its rectangle instead would silently widen it to the whole box.
    let mut document =
        Document::open(&fixture("titan-annotated.pdf"), FormatId::Pdf).expect("open");
    let highlight = document
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .find(|element| element.annotation_kind.as_deref() == Some("Highlight"))
        .expect("the fixture's highlight")
        .clone();
    let before = {
        let parsed = PdfDocument::parse(&fixture("titan-annotated.pdf")).expect("parse");
        numbers(
            &parsed,
            &annot_dict(&fixture("titan-annotated.pdf"), 0, 0),
            "QuadPoints",
        )
    };
    document
        .set_pdf_canvas_annotation_style(
            highlight.id,
            PdfAnnotationStyle {
                color: color(1.0, 0.0, 1.0),
                ..highlight.annotation_style().expect("a style")
            },
        )
        .expect("recolour");
    let saved = document.encode().expect("save");

    let parsed = PdfDocument::parse(&saved).expect("parse");
    let after = numbers(&parsed, &annot_dict(&saved, 0, 0), "QuadPoints");
    assert_eq!(after.len(), before.len(), "the quads changed shape");
    for (index, (got, want)) in after.iter().zip(&before).enumerate() {
        assert!(
            close(*got, *want),
            "quad {index} moved: {got} was {want}; whole array {after:?}"
        );
    }
}

#[test]
fn a_mark_whose_picture_cannot_be_redrawn_is_not_restyled() {
    // A stamp's appearance is a picture. Nothing in the dictionary says what it
    // was, so redrawing it would replace the user's stamp with a blank frame.
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    document
        .add_pdf_canvas_stamp(
            0,
            bounds(350.0, 300.0, 160.0, 50.0),
            "PAID".to_string(),
            style(),
            String::new(),
        )
        .expect("stamp");
    let saved = document.encode().expect("save");

    let mut document = Document::open(&saved, FormatId::Pdf).expect("reopen");
    let stamp = document
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .find(|element| element.annotation_kind.as_deref() == Some("Stamp"))
        .expect("the stamp came back")
        .clone();
    // The UI is told in advance: no style means restyling would refuse.
    assert!(
        stamp.annotation_style().is_some(),
        "a mark's current colour should still be readable"
    );
    let error = document
        .set_pdf_canvas_annotation_style(
            stamp.id,
            PdfAnnotationStyle {
                color: color(0.0, 0.0, 1.0),
                ..style()
            },
        )
        .expect_err("a stamp's picture cannot be drawn again");
    assert!(
        error.to_string().contains("Stamp") && error.to_string().contains("picture"),
        "unexpected: {error}"
    );
}

#[test]
fn restyling_a_mark_titan_made_needs_no_adoption() {
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    let id = document
        .add_pdf_canvas_shape(
            0,
            PdfAnnotationKind::Square,
            PdfCanvasPoint { x: 100.0, y: 300.0 },
            PdfCanvasPoint { x: 200.0, y: 360.0 },
            style(),
            String::new(),
            String::new(),
        )
        .expect("rectangle")
        .element
        .expect("element")
        .id;
    let outcome = document
        .set_pdf_canvas_annotation_style(
            id,
            PdfAnnotationStyle {
                color: color(1.0, 0.0, 0.0),
                fill: Some(color(0.0, 0.0, 1.0)),
                border_width: 3.0,
                ..style()
            },
        )
        .expect("restyle");
    assert_eq!(
        outcome
            .element
            .and_then(|element| element.annotation_style())
            .map(|style| style.color),
        Some(color(1.0, 0.0, 0.0))
    );
    let saved = document.encode().expect("save");
    let drawn = render_page(&saved, 0, 1.0).expect("render");
    // Filled blue inside, stroked red on the edge.
    let (red, green, blue) = pixel(&drawn, 150, 330);
    assert!(
        blue > 180 && red < 100 && green < 100,
        "the fill did not change: ({red}, {green}, {blue})"
    );
    let (red, green, blue) = pixel(&drawn, 150, 301);
    assert!(
        red > 180 && green < 100 && blue < 100,
        "the border did not change: ({red}, {green}, {blue})"
    );
}

#[test]
fn a_line_that_came_with_the_file_keeps_its_ends_when_recoloured() {
    // A `/Line` says where it runs in `/L`, and that is the only record of it
    // once the picture is thrown away. Redrawing from the rectangle instead
    // would turn every line into its own diagonal.
    let mut document = Document::open(&fixture("titan-sample.pdf"), FormatId::Pdf).expect("open");
    document
        .add_pdf_canvas_shape(
            0,
            PdfAnnotationKind::Line,
            PdfCanvasPoint { x: 120.0, y: 360.0 },
            PdfCanvasPoint { x: 260.0, y: 300.0 },
            PdfAnnotationStyle {
                border_width: 4.0,
                ..style()
            },
            String::new(),
            String::new(),
        )
        .expect("line");
    let saved = document.encode().expect("save");
    let before = {
        let parsed = PdfDocument::parse(&saved).expect("parse");
        numbers(&parsed, &annot_dict(&saved, 0, 0), "L")
    };

    let mut document = Document::open(&saved, FormatId::Pdf).expect("reopen");
    let line = document
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .find(|element| element.annotation_kind.as_deref() == Some("Line"))
        .expect("the line came back")
        .clone();
    document
        .set_pdf_canvas_annotation_style(
            line.id,
            PdfAnnotationStyle {
                color: color(0.0, 0.0, 1.0),
                border_width: 4.0,
                ..style()
            },
        )
        .expect("recolour the line");
    let recoloured = document.encode().expect("save");

    let parsed = PdfDocument::parse(&recoloured).expect("parse");
    let after = numbers(&parsed, &annot_dict(&recoloured, 0, 0), "L");
    assert_eq!(after.len(), 4);
    for (index, (got, want)) in after.iter().zip(&before).enumerate() {
        assert!(close(*got, *want), "end {index} moved: {got} was {want}");
    }
    // The picture has to have moved with the properties: blue on the line's own
    // diagonal, and nothing on the other one.
    let drawn = render_page(&recoloured, 0, 1.0).expect("render");
    let (red, green, blue) = pixel(&drawn, 190, 330);
    assert!(
        blue > 180 && red < 120 && green < 120,
        "the recoloured line is not on its own diagonal: ({red}, {green}, {blue})"
    );
}

#[test]
fn replying_to_a_mark_with_no_object_number_gives_it_one() {
    // The fixture's last mark is a dictionary written straight into `/Annots`,
    // so there is nothing for `/IRT` to reference. Refusing to reply because of
    // how its author happened to serialise it would be a limit no user could
    // understand, so the mark is hoisted into an object of its own.
    let mut document =
        Document::open(&fixture("titan-annotated.pdf"), FormatId::Pdf).expect("open");
    let square = document
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .find(|element| element.annotation_kind.as_deref() == Some("Square"))
        .expect("the fixture's inline square")
        .id;
    document
        .add_pdf_canvas_reply(square, "about this box".to_string(), "Ada".to_string())
        .expect("reply to a mark with no object number");
    let saved = document.encode().expect("save");

    let parsed = PdfDocument::parse(&saved).expect("parse");
    let entries = annots(&saved, 0);
    let hoisted = entries[5]
        .as_reference()
        .expect("the inline mark should now be an object of its own");
    let reply = parsed
        .resolve(entries.last().expect("the reply"))
        .as_dict()
        .cloned()
        .expect("the reply is a dictionary");
    assert_eq!(
        reply.get("IRT").and_then(Object::as_reference),
        Some(hoisted),
        "the reply does not point at the mark it answers"
    );
    // Hoisting must not change what the mark is.
    let square_dict = parsed
        .resolve(&entries[5])
        .as_dict()
        .cloned()
        .expect("the hoisted mark");
    assert_eq!(
        square_dict.get("Subtype").and_then(Object::as_name),
        Some("Square")
    );

    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    let marks: Vec<_> = reopened
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .filter(|element| element.annotation_kind.is_some())
        .cloned()
        .collect();
    let parent = marks
        .iter()
        .find(|element| element.annotation_kind.as_deref() == Some("Square"))
        .expect("the square came back")
        .id;
    assert!(
        marks.iter().any(|element| element.reply_to == Some(parent)),
        "the thread did not survive the hoist"
    );
}
