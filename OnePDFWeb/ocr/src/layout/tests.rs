use super::*;
use crate::geometry::{Homography, Quad};
use crate::image::RgbImage;

/// A white crop with dark boxes for letters: `(left, top, right, bottom)`,
/// exclusive: placed on the page at (`dx`, `dy`) without turning.
fn crop_with(width: u32, height: u32, ink: &[(u32, u32, u32, u32)], dx: f64, dy: f64) -> LineCrop {
    let mut image = RgbImage {
        width,
        height,
        data: vec![255; (width * height * 3) as usize],
    };
    for &(left, top, right, bottom) in ink {
        for y in top..bottom {
            for x in left..right {
                let at = ((y * width + x) * 3) as usize;
                image.data[at..at + 3].copy_from_slice(&[20, 20, 20]);
            }
        }
    }
    let (w, h) = (f64::from(width), f64::from(height));
    let crop: Quad = [Point::new(0.0, 0.0), Point::new(w, 0.0), Point::new(w, h), Point::new(0.0, h)];
    let page: Quad = crop.map(|p| Point::new(p.x + dx, p.y + dy));
    LineCrop {
        image,
        to_page: Homography::between(&crop, &page).unwrap(),
        turned: false,
    }
}

/// A reading: each character with the crop span it was read across.
fn reading(characters: &[(&str, f64, f64)]) -> Reading {
    Reading {
        characters: characters
            .iter()
            .map(|&(text, start, end)| ReadCharacter {
                text: text.to_string(),
                start,
                end,
                probability: 0.9,
            })
            .collect(),
        score: 0.9,
        pixels_per_step: 8.0,
        recognizer: "test".to_string(),
    }
}

const PAGE: (f64, f64) = (400.0, 300.0);

/// A box back in page pixels.
fn pixels(bounds: OcrBox) -> (f64, f64, f64, f64) {
    let round = |v: f64| (v * 1000.0).round() / 1000.0;
    (
        round(bounds.left * PAGE.0),
        round(bounds.top * PAGE.1),
        round(bounds.right * PAGE.0),
        round(bounds.bottom * PAGE.1),
    )
}

fn laid_out(crop: &LineCrop, reading: &Reading) -> OcrLine {
    let input = LineInput {
        crop,
        reading,
        language: None,
    };
    line(&input, PAGE).expect("a line").1
}

#[test]
fn words_are_boxed_to_their_ink() {
    let crop = crop_with(200, 40, &[(10, 10, 60, 30), (80, 12, 150, 34)], 100.0, 200.0);
    // Readings a few pixels off either way, as CTC places them.
    let reading = reading(&[
        ("a", 6.0, 30.0),
        ("b", 30.0, 66.0),
        (" ", 66.0, 74.0),
        ("c", 74.0, 100.0),
        ("d", 100.0, 125.0),
        ("e", 125.0, 144.0),
    ]);
    let input = LineInput {
        crop: &crop,
        reading: &reading,
        language: Some("en".to_string()),
    };
    let (_, line) = line(&input, PAGE).unwrap();
    assert_eq!(line.text, "ab cde");
    assert_eq!(line.words.len(), 2);
    assert_eq!(pixels(line.words[0].bounds), (110.0, 210.0, 160.0, 230.0));
    assert_eq!(
        pixels(line.words[1].bounds),
        (180.0, 212.0, 250.0, 234.0),
        "the reading stopped short of the ink"
    );
    assert_eq!(pixels(line.bounds), (110.0, 210.0, 250.0, 234.0));
    assert_eq!(line.words[0].language.as_deref(), Some("en"));
    assert_eq!(line.rotation_degrees, Some(0.0));
}

#[test]
fn the_line_ends_where_its_ink_ends_not_where_it_was_read() {
    // Wide first and last letters: read at their middles, 20 pixels in from
    // their outer edges: more than a step.
    let crop = crop_with(200, 40, &[(10, 10, 70, 30), (90, 10, 190, 30)], 0.0, 0.0);
    let line = laid_out(&crop, &reading(&[("W", 30.0, 60.0), (" ", 60.0, 90.0), ("M", 100.0, 170.0)]));
    assert_eq!(pixels(line.words[0].bounds).0, 10.0);
    assert_eq!(pixels(line.words[1].bounds).2, 190.0);
}

#[test]
fn a_dot_stays_with_its_letters_and_the_next_line_does_not() {
    // The body is rows 14–29, so gaps of up to 8 rows are bridged: the dot
    // four rows up is taken, the next line's top ten rows down is not.
    let crop = crop_with(100, 44, &[(10, 14, 60, 30), (20, 8, 24, 10), (10, 40, 60, 44)], 0.0, 0.0);
    let line = laid_out(&crop, &reading(&[("i", 8.0, 40.0), ("t", 40.0, 62.0)]));
    assert_eq!(pixels(line.words[0].bounds), (10.0, 8.0, 60.0, 30.0));
}

#[test]
fn the_line_is_the_band_in_the_middle_not_the_densest() {
    // The line above is cut by the crop's top edge but carries more ink.
    let crop = crop_with(100, 50, &[(0, 0, 100, 12), (10, 20, 50, 32)], 0.0, 0.0);
    let line = laid_out(&crop, &reading(&[("x", 8.0, 52.0)]));
    assert_eq!(pixels(line.words[0].bounds), (10.0, 20.0, 50.0, 32.0));
}

#[test]
fn touching_words_part_between_their_readings() {
    let crop = crop_with(120, 30, &[(10, 5, 110, 25)], 0.0, 0.0);
    let line = laid_out(&crop, &reading(&[("a", 10.0, 50.0), (" ", 50.0, 58.0), ("b", 70.0, 110.0)]));
    assert_eq!(line.text, "a b");
    assert_eq!(pixels(line.words[0].bounds), (10.0, 5.0, 60.0, 25.0));
    assert_eq!(pixels(line.words[1].bounds), (60.0, 5.0, 110.0, 25.0));
}

#[test]
fn ideographs_are_words_of_their_own() {
    let crop = crop_with(200, 40, &[(5, 5, 35, 35), (45, 5, 75, 35), (100, 10, 150, 30)], 0.0, 0.0);
    let line = laid_out(
        &crop,
        &reading(&[
            ("中", 0.0, 40.0),
            ("文", 40.0, 80.0),
            (" ", 80.0, 96.0),
            ("a", 96.0, 124.0),
            ("b", 124.0, 152.0),
        ]),
    );
    let words: Vec<&str> = line.words.iter().map(|w| w.text.as_str()).collect();
    assert_eq!(words, ["中", "文", "ab"]);
    assert_eq!(line.text, "中文 ab", "ideographs follow each other without a space");
    assert_eq!(pixels(line.words[0].bounds), (5.0, 5.0, 35.0, 35.0));
    assert_eq!(pixels(line.words[1].bounds), (45.0, 5.0, 75.0, 35.0));
}

#[test]
fn right_to_left_lines_are_given_in_typed_order() {
    // Seen left to right: "abc 123 (<shalom reversed>)"; typed, the Hebrew
    // word comes first, its brackets the right way round.
    let crop = crop_with(300, 30, &[(10, 5, 50, 25), (70, 5, 110, 25), (130, 5, 290, 25)], 0.0, 0.0);
    let seen: Vec<(String, f64, f64)> = vec![
        ("a", 10.0, 23.0),
        ("b", 23.0, 36.0),
        ("c", 36.0, 50.0),
        (" ", 50.0, 70.0),
        ("1", 70.0, 83.0),
        ("2", 83.0, 96.0),
        ("3", 96.0, 110.0),
        (" ", 110.0, 130.0),
        ("(", 130.0, 140.0),
        ("\u{05DD}", 140.0, 170.0),
        ("\u{05D5}", 170.0, 200.0),
        ("\u{05DC}", 200.0, 230.0),
        ("\u{05E9}", 230.0, 280.0),
        (")", 280.0, 290.0),
    ]
    .into_iter()
    .map(|(text, start, end)| (text.to_string(), start, end))
    .collect();
    let borrowed: Vec<(&str, f64, f64)> = seen.iter().map(|(t, s, e)| (t.as_str(), *s, *e)).collect();
    let line = laid_out(&crop, &reading(&borrowed));
    let shalom = "(\u{05E9}\u{05DC}\u{05D5}\u{05DD})";
    let words: Vec<&str> = line.words.iter().map(|w| w.text.as_str()).collect();
    assert_eq!(words, [shalom, "123", "abc"]);
    assert_eq!(line.text, format!("{shalom} 123 abc"));
    assert_eq!(pixels(line.words[0].bounds).0, 130.0, "the first word typed is the rightmost");
}

#[test]
fn reading_order_keeps_letter_runs_and_numbers_apart() {
    use Direction::*;
    assert_eq!(reading_order(&[Ltr, Neutral, Ltr]), [0, 1, 2], "no right-to-left text");
    assert_eq!(reading_order(&[Ltr, Neutral, Ltr, Rtl]), [3, 0, 1, 2]);
    assert_eq!(reading_order(&[Number, Number, Rtl]), [2, 1, 0]);
    assert_eq!(reading_order(&[Ltr, Number, Rtl]), [2, 1, 0]);
    assert_eq!(reading_order(&[Rtl, Neutral, Rtl]), [2, 1, 0]);
}

#[test]
fn a_blank_reading_is_no_line() {
    let crop = crop_with(50, 20, &[], 0.0, 0.0);
    let reading = reading(&[(" ", 0.0, 10.0)]);
    let input = LineInput {
        crop: &crop,
        reading: &reading,
        language: None,
    };
    assert!(line(&input, PAGE).is_none());
}

#[test]
fn lines_group_into_blocks_in_reading_order() {
    let line_at = |text: &str, left: f64, top: f64, right: f64, bottom: f64| {
        let rect = Rect {
            left,
            top,
            right,
            bottom,
        };
        (
            rect,
            OcrLine {
                text: text.to_string(),
                bounds: normalized(rect, PAGE).unwrap(),
                confidence: None,
                language: None,
                rotation_degrees: None,
                words: Vec::new(),
            },
        )
    };
    let blocks = blocks(
        vec![
            line_at("second", 20.0, 46.0, 200.0, 58.0),
            line_at("heading", 20.0, 5.0, 120.0, 25.0),
            line_at("first", 20.0, 30.0, 210.0, 42.0),
            line_at("aside", 300.0, 30.0, 380.0, 42.0),
            line_at("later", 20.0, 120.0, 200.0, 132.0),
        ],
        PAGE,
    );
    let texts: Vec<Vec<&str>> = blocks
        .iter()
        .map(|block| block.lines.iter().map(|line| line.text.as_str()).collect())
        .collect();
    assert_eq!(texts, [vec!["heading"], vec!["first", "second"], vec!["aside"], vec!["later"]]);
}

#[test]
fn a_page_is_exactly_what_the_engine_reads() {
    let crop = crop_with(200, 40, &[(10, 10, 60, 30), (80, 12, 150, 34)], 100.0, 200.0);
    let reading = reading(&[("a", 6.0, 30.0), ("b", 30.0, 66.0), (" ", 66.0, 74.0), ("c", 74.0, 144.0)]);
    let page = page(
        3,
        400,
        300,
        "test-engine".to_string(),
        Some("latin".to_string()),
        &[LineInput {
            crop: &crop,
            reading: &reading,
            language: None,
        }],
    );
    let ours = serde_json::to_value(&page).unwrap();
    let theirs: one_pdf::api::pdf_canvas::TitanPdfOcrPageResult = serde_json::from_value(ours.clone()).unwrap();
    assert_eq!(
        serde_json::to_value(&theirs).unwrap(),
        ours,
        "every field the engine has, and nothing else"
    );
    assert_eq!(theirs.page_index, 3);
    assert_eq!(theirs.blocks[0].lines[0].text, "ab c");
}
