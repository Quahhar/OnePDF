//! The open font library: faces fetched only when text needs them.
//!
//! A test binary of its own: the library is chosen once per process, like the
//! device's fonts. Every test here uses the library [`library`] makes from
//! fixture faces, none of them handed over at first, the way an app starts
//! with none fetched; each test fetches (installs) a family no other test
//! touches, so they can run in any order.

use std::sync::Once;

use one_pdf::codec::pdf::blocks::PdfTextFormat;
use one_pdf::codec::pdf::canvas::{
    PdfCanvasBounds, PdfFontSource, PdfOcrBlock, PdfOcrBox, PdfOcrLine, PdfOcrPageResult,
    PdfOcrWord,
};
use one_pdf::codec::pdf::library::FontLibrary;
use one_pdf::codec::pdf::raster::render_page;
use one_pdf::codec::FormatId;
use one_pdf::core::document::Document;

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!(
        "{}/tests/fixtures/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap_or_else(|error| panic!("{name}: {error}"))
}

/// The library every test here uses: a blackletter, a sans with bold and
/// italic, a second sans, and a face whose letters fill their boxes; none of
/// them fetched yet.
fn library() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let family = |name: &str, category: &str, faces: Vec<(u16, bool, &str)>| {
            (
                name.to_string(),
                category.to_string(),
                Vec::<String>::new(),
                faces
                    .into_iter()
                    .map(|(weight, italic, file)| (weight, italic, fixture(file)))
                    .collect::<Vec<_>>(),
            )
        };
        let library = FontLibrary::from_programs_uninstalled([
            family(
                "UnifrakturMaguntia",
                "Display",
                vec![(400, false, "unifraktur-maguntia.ttf")],
            ),
            family(
                "Titan Text",
                "Sans Serif",
                vec![
                    (400, false, "titan-text.ttf"),
                    (700, false, "titan-text-bold.ttf"),
                    (400, true, "titan-text-italic.ttf"),
                ],
            ),
            family(
                "Noto Sans",
                "Sans Serif",
                vec![(400, false, "noto-sans-marks.ttf")],
            ),
            family(
                "Titan Block",
                "Display",
                vec![(400, false, "titan-text-bold.ttf")],
            ),
            // The same sans again, which no test fetches.
            family(
                "Noto Sans Twin",
                "Sans Serif",
                vec![(400, false, "noto-sans-marks.ttf")],
            ),
        ])
        .expect("the fixture faces make a library");
        assert!(
            FontLibrary::replace(library),
            "nothing may ask for the library before it is chosen"
        );
    });
}

/// A 400 by 120 point page with nothing on it.
fn blank_page() -> Vec<u8> {
    one_page("")
}

/// A 400 by 120 point page drawing `content`, with the standard sans as `/F1`.
fn one_page(content: &str) -> Vec<u8> {
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 400 120] >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>"
            .to_string(),
        format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_string(),
    ];
    pdf_of(objects.iter().map(|object| object.as_bytes().to_vec()))
}

fn pdf_of(objects: impl IntoIterator<Item = Vec<u8>>) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets = Vec::new();
    for (index, body) in objects.into_iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
        out.extend_from_slice(&body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let start = out.len();
    let size = offsets.len() + 1;
    out.extend_from_slice(format!("xref\n0 {size}\n0000000000 65535 f \n").as_bytes());
    for offset in &offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n").as_bytes(),
    );
    out
}

/// A document of one line of `text` set in `font` (registered first) at
/// `size`, saved, and opened again: what a file made elsewhere in that face
/// looks like, its font embedded as a subset of the letters it used.
fn document_set_in(font: &str, key: &str, text: &str, size: f64) -> Vec<u8> {
    let mut document = Document::open(&blank_page(), FormatId::Pdf).expect("open");
    document
        .register_pdf_font(fixture(font))
        .expect("register the face");
    document
        .add_pdf_canvas_text(
            0,
            PdfCanvasBounds {
                left: 30.0,
                top: 30.0,
                width: 340.0,
                height: size * 1.4,
            },
            text.to_string(),
            Some(format!("+{key}")),
            size,
            0.0,
            None,
        )
        .expect("set the line");
    document.encode().expect("save")
}

/// `pdf`'s first page drawn at three pixels a point and made a picture: a
/// scan of it, with what recognition would read off it: each word of
/// `words` over its ink, read `tilt` degrees off level.
fn scan_of(pdf: &[u8], words: &[&str], tilt: f64) -> (Vec<u8>, PdfOcrPageResult) {
    const SCALE: f64 = 3.0;
    let drawn = render_page(pdf, 0, SCALE as f32).expect("render");
    let (columns, rows) = (drawn.width as usize, drawn.height as usize);
    let mut rgb = Vec::with_capacity(columns * rows * 3);
    let mut inked = vec![false; columns * rows];
    for (index, pixel) in drawn.pixels.chunks_exact(4).enumerate() {
        let over_white = |channel: u8| (u32::from(channel) + 255 - u32::from(pixel[3])).min(255);
        let lightness =
            f64::from(over_white(pixel[0]) + over_white(pixel[1]) + over_white(pixel[2]))
                / (3.0 * 255.0);
        inked[index] = lightness < 0.6;
        // Navy ink on cream paper.
        for (paper, ink) in [232u8, 228, 218].into_iter().zip([35u8, 40, 70]) {
            rgb.push(
                (f64::from(paper) * lightness + f64::from(ink) * (1.0 - lightness)).round() as u8,
            );
        }
    }
    // Words of ink: columns with ink, parted by more than a third of the
    // line's height.
    let line_rows: Vec<usize> = (0..rows)
        .filter(|&y| (0..columns).any(|x| inked[y * columns + x]))
        .collect();
    let (top, bottom) = (line_rows[0], *line_rows.last().unwrap() + 1);
    let gap = (bottom - top) / 3;
    let mut boxes: Vec<[usize; 4]> = Vec::new();
    for x in (0..columns).filter(|&x| (top..bottom).any(|y| inked[y * columns + x])) {
        match boxes.last_mut() {
            Some(word) if x - word[2] <= gap => word[2] = x + 1,
            _ => boxes.push([x, top, x + 1, bottom]),
        }
    }
    assert_eq!(
        boxes.len(),
        words.len(),
        "a box of ink for each word: {boxes:?}"
    );
    let normal = |b: [usize; 4]| PdfOcrBox {
        left: b[0] as f64 / columns as f64,
        top: b[1] as f64 / rows as f64,
        right: b[2] as f64 / columns as f64,
        bottom: b[3] as f64 / rows as f64,
    };
    let every = [boxes[0][0], top, boxes.last().unwrap()[2], bottom];
    let result = PdfOcrPageResult {
        page_index: 0,
        image_width: columns as u32,
        image_height: rows as u32,
        engine: "test-engine".to_string(),
        script: Some("latin".to_string()),
        blocks: vec![PdfOcrBlock {
            bounds: normal(every),
            lines: vec![PdfOcrLine {
                text: words.join(" "),
                bounds: normal(every),
                confidence: Some(0.95),
                language: Some("en".to_string()),
                rotation_degrees: Some(tilt),
                words: words
                    .iter()
                    .zip(&boxes)
                    .map(|(text, bounds)| PdfOcrWord {
                        text: text.to_string(),
                        bounds: normal(*bounds),
                        confidence: Some(0.95),
                        language: Some("en".to_string()),
                        rotation_degrees: Some(tilt),
                    })
                    .collect(),
            }],
        }],
    };
    let picture = pdf_of([
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 400 120] >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Resources << /XObject << /Im1 5 0 R >> >> >>"
            .to_vec(),
        {
            let content = b"q\n400 0 0 120 0 0 cm\n/Im1 Do\nQ";
            let mut out = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
            out.extend_from_slice(content);
            out.extend_from_slice(b"\nendstream");
            out
        },
        {
            let mut out = format!(
                "<< /Type /XObject /Subtype /Image /Width {columns} /Height {rows} \
                 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Length {} >>\nstream\n",
                rgb.len()
            )
            .into_bytes();
            out.extend_from_slice(&rgb);
            out.extend_from_slice(b"\nendstream");
            out
        },
    ]);
    (picture, result)
}

fn recognise(pdf: &[u8], result: PdfOcrPageResult) -> Document {
    let mut document = Document::open(pdf, FormatId::Pdf).expect("open");
    let plan = document.pdf_ocr_plan().expect("OCR plan");
    document
        .apply_pdf_ocr(
            plan.document_revision,
            &plan.source_fingerprint,
            vec![result],
        )
        .expect("apply OCR");
    document
}

#[test]
fn a_scan_printed_in_a_blackletter_is_retyped_in_that_blackletter() {
    // The user's certificate names them in UnifrakturMaguntia. Only the
    // twelve standard faces and the device's could be chosen, so the retype
    // came out in Helvetica. The library's faces are matched against the
    // scan by the pictures of their letters, before any is fetched; the one
    // that matches is asked for, and the retype is set in it.
    library();
    let printed = document_set_in(
        "unifraktur-maguntia.ttf",
        "UnifrakturMaguntia",
        "Alayande Quahhar",
        36.0,
    );
    // Read a fraction of a degree off level, as PP-OCR reads almost every
    // word: the certificate's name at 0.22°. Words read so were never
    // compared with any face, and the retype stayed in Helvetica.
    let (scan, recognition) = scan_of(&printed, &["Alayande", "Quahhar"], 0.3);
    let mut document = recognise(&scan, recognition);
    let block = document.pdf_text_blocks(0).expect("blocks").remove(0);
    assert_eq!(block.text, "Alayande Quahhar");

    let wanted = document
        .pdf_fonts_wanted(
            block.element_ids.clone(),
            "Alayande Quahhar Jr".to_string(),
            Vec::new(),
        )
        .expect("ask what the retype needs");
    let ids: Vec<&str> = wanted.iter().map(|face| face.id.as_str()).collect();
    assert_eq!(
        ids.first().copied(),
        Some("UnifrakturMaguntia:400"),
        "the blackletter is the face the scan looks like: {ids:?}"
    );

    FontLibrary::current()
        .install_face("UnifrakturMaguntia:400", fixture("unifraktur-maguntia.ttf"))
        .expect("fetched");
    let outcome = document
        .replace_pdf_text_block(block.element_ids.clone(), "Alayande Quahhar Jr".to_string())
        .expect("retype");
    let faces: Vec<Option<String>> = outcome
        .elements
        .iter()
        .filter(|element| {
            element
                .text
                .as_deref()
                .is_some_and(|text| !text.trim().is_empty())
        })
        .filter(|element| {
            element.origin != one_pdf::codec::pdf::canvas::PdfCanvasElementOrigin::Ocr
        })
        .map(|element| element.font_name.clone())
        .collect();
    assert!(!faces.is_empty(), "new words were set");
    assert!(
        faces
            .iter()
            .all(|face| face.as_deref() == Some("+UnifrakturMaguntia")),
        "set in the blackletter: {faces:?}"
    );
    // And it is in the saved file, embedded.
    let saved = document.encode().expect("save");
    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    let text = reopened.pdf_canvas_pages().expect("pages")[0]
        .text()
        .to_string();
    assert!(text.contains("Jr"), "{text:?}");
    assert!(
        String::from_utf8_lossy(&saved).contains("UnifrakturMaguntia"),
        "the face is embedded"
    );
}

#[test]
fn letters_a_documents_font_lacks_are_drawn_in_the_same_family_from_the_library() {
    // A PDF's fonts are subsets: this one's Titan Text holds only the
    // letters of "Draft". Typing an "e" and a "d" drew them in the standard
    // face it resembles. The library has the whole family, so they are drawn
    // in it: fetched when the edit asks for it.
    library();
    let file = document_set_in("titan-text.ttf", "TitanText-Regular", "Draft", 24.0);
    let mut document = Document::open(&file, FormatId::Pdf).expect("open");
    let block = document.pdf_text_blocks(0).expect("blocks").remove(0);
    assert_eq!(block.text, "Draft");

    let wanted = document
        .pdf_fonts_wanted(block.element_ids.clone(), "Drafted".to_string(), Vec::new())
        .expect("ask");
    assert!(
        wanted.iter().any(|face| face.id == "Titan Text:400"),
        "the family's regular is asked for: {wanted:?}"
    );
    // Nothing the edit does not need: not the bold, not another family.
    assert!(
        wanted
            .iter()
            .all(|face| face.family == "Titan Text" && !face.italic && face.weight == 400),
        "{wanted:?}"
    );

    FontLibrary::current()
        .install_face("Titan Text:400", fixture("titan-text.ttf"))
        .expect("fetched");
    let outcome = document
        .replace_pdf_text_block(block.element_ids.clone(), "Drafted".to_string())
        .expect("retype");
    let face_of = |needle: char| {
        outcome
            .elements
            .iter()
            .find(|element| {
                element
                    .text
                    .as_deref()
                    .is_some_and(|text| text.contains(needle))
            })
            .and_then(|element| element.font_name.clone())
    };
    assert_eq!(face_of('e').as_deref(), Some("+TitanText-Regular"));
    let saved = document.encode().expect("save");
    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    assert_eq!(
        reopened.pdf_text_blocks(0).expect("blocks")[0].text,
        "Drafted"
    );
}

#[test]
fn the_library_is_in_the_font_list_and_text_is_set_in_a_family_once_fetched() {
    library();
    let file = one_page("BT /F1 18 Tf 1 0 0 1 30 60 Tm (Signed by the owner) Tj ET");
    let mut document = Document::open(&file, FormatId::Pdf).expect("open");
    let choice = document
        .pdf_available_fonts()
        .expect("fonts")
        .into_iter()
        .find(|choice| choice.family == "Noto Sans")
        .expect("the library's families are offered");
    assert_eq!(choice.source, PdfFontSource::Library);
    assert!(choice.needs_download, "not fetched yet");
    assert_eq!(choice.category.as_deref(), Some("Sans Serif"));

    let block = document.pdf_text_blocks(0).expect("blocks").remove(0);
    let formats = vec![PdfTextFormat {
        start: 0,
        end: block.text.encode_utf16().count() as u32,
        font_family: Some("Noto Sans".to_string()),
        ..PdfTextFormat::default()
    }];
    let wanted = document
        .pdf_fonts_wanted(
            block.element_ids.clone(),
            block.text.clone(),
            formats.clone(),
        )
        .expect("ask");
    assert_eq!(
        wanted
            .iter()
            .map(|face| face.id.as_str())
            .collect::<Vec<_>>(),
        ["Noto Sans:400"]
    );

    FontLibrary::current()
        .install_face("Noto Sans:400", fixture("noto-sans-marks.ttf"))
        .expect("fetched");
    let choice = document
        .pdf_available_fonts()
        .expect("fonts")
        .into_iter()
        .find(|choice| choice.family == "Noto Sans")
        .expect("still offered");
    assert!(!choice.needs_download, "fetched now");
    let outcome = document
        .replace_pdf_text_block_formatted(
            block.element_ids.clone(),
            block.text.clone(),
            formats,
            None,
        )
        .expect("set in the library's family");
    assert!(
        outcome
            .elements
            .iter()
            .filter(|element| element
                .text
                .as_deref()
                .is_some_and(|text| !text.trim().is_empty()))
            .all(|element| element.font_name.as_deref() == Some("+NotoSans-Regular")),
        "{:?}",
        outcome
            .elements
            .iter()
            .map(|element| &element.font_name)
            .collect::<Vec<_>>()
    );
}

#[test]
fn a_face_is_taken_only_when_it_is_the_file_the_library_names() {
    library();
    let error = FontLibrary::current()
        .install_face("Titan Text:400i", fixture("titan-text.ttf"))
        .expect_err("another face's file is refused");
    assert!(error.to_string().contains("SHA-256"), "{error}");
    assert!(!FontLibrary::current()
        .face("Titan Text:400i")
        .expect("listed")
        .is_installed());
}

#[test]
fn the_library_the_engine_carries_holds_every_kind_of_face() {
    let carried = FontLibrary::carried().expect("the catalogue reads");
    let families = carried.families();
    assert!(families.len() >= 150, "{} families", families.len());
    let of_class = |class: &str| {
        families
            .iter()
            .filter(|family| family.classes.iter().any(|known| known.contains(class)))
            .count()
    };
    assert!(of_class("Blackletter") >= 3, "blackletter faces");
    assert!(of_class("/Script/") >= 10, "script faces");
    for category in ["Sans Serif", "Serif", "Display", "Handwriting", "Monospace"] {
        assert!(
            families
                .iter()
                .filter(|family| family.category == category)
                .count()
                >= 5,
            "{category}"
        );
    }
    for family in families {
        assert!(
            family.faces.iter().any(|face| !face.italic),
            "{} has an upright face",
            family.name
        );
        for face in &family.faces {
            assert!(face.url.starts_with("https://"), "{}", face.url);
            assert_eq!(face.sha256.len(), 64, "{}", face.id);
            assert!(face.covers('a') || !face.covers('A'), "{}", face.id);
        }
        let regular = family.face_for(false, false).expect("a regular");
        assert!(
            carried.has_shapes(&regular.id),
            "{} has its letters pictured",
            family.name
        );
    }
    // Faces drawn to commercial families' widths stand in for them.
    for name in [
        "Arial",
        "Times New Roman",
        "Calibri",
        "Cambria",
        "Courier New",
    ] {
        assert!(carried.family(name).is_some(), "a stand-in for {name}");
    }
    // The fixture is Google's own file, so it is the face the catalogue names.
    carried
        .install_face("UnifrakturMaguntia:400", fixture("unifraktur-maguntia.ttf"))
        .expect("the catalogue's blackletter is the fixture");
}

#[test]
fn light_type_on_a_scan_is_not_retyped_in_a_face_heavier_than_it() {
    // The certificate's light sans was retyped in Titan One. Letters compared
    // with either side thickened to meet the other say nothing about weight,
    // and a face whose letters fill their boxes matched small type as well as
    // any. Type is thickened to meet a heavier scan, never thinned to meet a
    // lighter one: a face heavier than the scan's type is not the one it was
    // printed in.
    library();
    FontLibrary::current()
        .install_face("Titan Block:400", fixture("titan-text-bold.ttf"))
        .expect("fetched");
    let printed = one_page("BT /F1 16 Tf 1 0 0 1 30 60 Tm (Invoice total) Tj ET");
    let (scan, recognition) = scan_of(&printed, &["Invoice", "total"], 0.0);
    let mut document = recognise(&scan, recognition);
    let block = document.pdf_text_blocks(0).expect("blocks").remove(0);
    assert_eq!(block.text, "Invoice total");
    let outcome = document
        .replace_pdf_text_block(block.element_ids.clone(), "Invoice paid".to_string())
        .expect("retype");
    let faces: Vec<Option<String>> = outcome
        .elements
        .iter()
        .filter(|element| {
            element
                .text
                .as_deref()
                .is_some_and(|text| !text.trim().is_empty())
        })
        .filter(|element| {
            element.origin != one_pdf::codec::pdf::canvas::PdfCanvasElementOrigin::Ocr
        })
        .map(|element| element.font_name.clone())
        .collect();
    assert!(!faces.is_empty(), "new words were set");
    assert!(
        faces.iter().all(|face| face
            .as_deref()
            .is_some_and(|name| !name.contains("TitanText"))),
        "set in the face that fills its letters: {faces:?}"
    );
}

#[test]
fn a_face_already_to_hand_is_not_sent_for_again() {
    // What is sent for is chosen from pictures of the faces' letters, then
    // the retype draws the candidates and chooses. It chose among the faces
    // the device and the document offer too, but the pictures were weighed
    // against the standard faces only: a face already to hand was fetched
    // again from the library, and the certificate's small type sent for
    // families the retype then passed over.
    library();
    let printed = document_set_in(
        "noto-sans-marks.ttf",
        "NotoSans-Regular",
        "Invoice total",
        16.0,
    );
    let (scan, recognition) = scan_of(&printed, &["Invoice", "total"], 0.0);
    let mut document = recognise(&scan, recognition);
    document
        .register_pdf_font(fixture("noto-sans-marks.ttf"))
        .expect("the host hands the face over");
    let block = document.pdf_text_blocks(0).expect("blocks").remove(0);
    assert_eq!(block.text, "Invoice total");
    let wanted = document
        .pdf_fonts_wanted(
            block.element_ids.clone(),
            "Invoice paid".to_string(),
            Vec::new(),
        )
        .expect("ask what the retype needs");
    let families: Vec<&str> = wanted.iter().map(|face| face.family.as_str()).collect();
    assert!(
        !families.contains(&"Noto Sans Twin"),
        "sent for a face the document already has: {families:?}"
    );
}
