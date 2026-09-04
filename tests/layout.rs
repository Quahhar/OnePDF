//! Render core: shaping, wrapping and — above all — offset mapping.
//!
//! Most of these use the machine's installed fonts. Assertions are therefore
//! about *relationships* (this line wraps, this offset maps here, x increases
//! across a line) rather than exact pixel values, which legitimately differ
//! between font sets.
//!
//! Where a *specific* face is required, it comes from a checked-in fixture and
//! the system fonts are left out of the stack entirely. These tests used to
//! skip when the machine had no CJK font and no DejaVu — which meant the only
//! coverage of font fallback and of loading an embedded face quietly vanished
//! on a clean checkout while the suite still reported green. See `AGENTS.md`
//! §6: a missing fixture must panic, never skip.

use one_pdf::render::{
    layout_text, FontFamily, FontStack, LayoutOptions, TextAlign, TextStyle, WrapMode,
};

fn stack() -> FontStack {
    FontStack::with_system_fonts()
}

/// A checked-in font fixture. Anything a layout test needs a *specific* face
/// for comes from here, never from the machine's font directories.
fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|error| panic!("missing fixture {path}: {error}"))
}

fn style() -> TextStyle {
    TextStyle {
        family: FontFamily::SansSerif,
        size: 16.0,
        line_height: 20.0,
        weight: 400,
        italic: false,
        color: None,
        ..TextStyle::default()
    }
}

fn unbounded() -> LayoutOptions {
    LayoutOptions {
        width: None,
        align: TextAlign::Start,
        wrap: WrapMode::None,
    }
}

fn wrapped(width: f32) -> LayoutOptions {
    LayoutOptions {
        width: Some(width),
        align: TextAlign::Start,
        wrap: WrapMode::Word,
    }
}

// ---------------------------------------------------------------------------
// Basics
// ---------------------------------------------------------------------------

#[test]
fn fonts_are_available_on_this_machine() {
    // Everything else is meaningless without this, so assert it loudly once.
    let fonts = stack();
    assert!(
        fonts.face_count() > 0,
        "no system fonts found — layout tests cannot be meaningful"
    );
}

#[test]
fn lays_out_a_single_line() {
    let mut fonts = stack();
    let list = layout_text(&mut fonts, "Hello world", &style(), &unbounded());

    assert_eq!(list.lines.len(), 1);
    assert!(list.glyph_count() >= 11, "one glyph per character at least");
    assert!(list.content_width > 0.0);
    assert!(list.content_height > 0.0);
    assert_eq!(list.lines[0].start, 0);
    assert_eq!(list.lines[0].end, 11);
}

#[test]
fn empty_text_produces_no_glyphs_but_stays_addressable() {
    let mut fonts = stack();
    let list = layout_text(&mut fonts, "", &style(), &unbounded());
    assert_eq!(list.glyph_count(), 0);
    // A caret must still have somewhere to go in an empty document.
    assert_eq!(list.offset_at_point(0.0, 0.0), 0);
}

#[test]
fn glyph_x_increases_across_an_ltr_line() {
    let mut fonts = stack();
    let list = layout_text(&mut fonts, "abcdef", &style(), &unbounded());
    let xs: Vec<f32> = list.lines[0]
        .runs
        .iter()
        .flat_map(|r| r.glyphs.iter().map(|g| g.x))
        .collect();
    assert!(
        xs.windows(2).all(|w| w[1] >= w[0]),
        "left-to-right glyphs must not go backwards: {xs:?}"
    );
}

// ---------------------------------------------------------------------------
// Line breaking
// ---------------------------------------------------------------------------

#[test]
fn hard_newlines_create_lines() {
    let mut fonts = stack();
    let list = layout_text(&mut fonts, "one\ntwo\nthree", &style(), &unbounded());
    assert_eq!(list.lines.len(), 3);
    assert_eq!(list.lines[0].source_line, 0);
    assert_eq!(list.lines[2].source_line, 2);
}

#[test]
fn lines_advance_down_the_page() {
    let mut fonts = stack();
    let list = layout_text(&mut fonts, "one\ntwo\nthree", &style(), &unbounded());
    for pair in list.lines.windows(2) {
        assert!(
            pair[1].top > pair[0].top,
            "each line must sit below the previous"
        );
    }
}

#[test]
fn text_wraps_within_a_width() {
    let mut fonts = stack();
    let text = "The quick brown fox jumps over the lazy dog again and again";

    let unwrapped = layout_text(&mut fonts, text, &style(), &unbounded());
    assert_eq!(unwrapped.lines.len(), 1);

    let wrapped_list = layout_text(&mut fonts, text, &style(), &wrapped(120.0));
    assert!(
        wrapped_list.lines.len() > 1,
        "narrow width must produce multiple visual lines"
    );
    // Every wrapped line came from the same logical paragraph.
    assert!(wrapped_list.lines.iter().all(|l| l.source_line == 0));
}

#[test]
fn wrapping_off_means_no_wrapping() {
    let mut fonts = stack();
    let text = "The quick brown fox jumps over the lazy dog again and again";
    let list = layout_text(
        &mut fonts,
        text,
        &style(),
        &LayoutOptions {
            width: Some(80.0),
            align: TextAlign::Start,
            wrap: WrapMode::None,
        },
    );
    assert_eq!(list.lines.len(), 1, "WrapMode::None must not break lines");
}

#[test]
fn wrapped_lines_cover_the_text_without_gaps_or_overlap() {
    let mut fonts = stack();
    let text = "alpha beta gamma delta epsilon zeta eta theta iota kappa";
    let list = layout_text(&mut fonts, text, &style(), &wrapped(100.0));

    assert!(list.lines.len() > 1);
    for pair in list.lines.windows(2) {
        assert!(
            pair[1].start >= pair[0].end,
            "visual lines must not overlap: {:?} then {:?}",
            (pair[0].start, pair[0].end),
            (pair[1].start, pair[1].end)
        );
    }
    let last = list.lines.last().unwrap();
    assert!(
        last.end <= text.encode_utf16().count() as u32,
        "no line may claim offsets past the end of the text"
    );
}

// ---------------------------------------------------------------------------
// Offset mapping — the part most likely to be subtly wrong
// ---------------------------------------------------------------------------

#[test]
fn cluster_offsets_are_utf16_document_offsets() {
    let mut fonts = stack();
    // "𐐷" is 2 UTF-16 units; a byte-based mapping would report 4 and a
    // char-based one 1. Only UTF-16 matches what Dart will send us.
    let list = layout_text(&mut fonts, "a𐐷b", &style(), &unbounded());

    let mut clusters: Vec<(u32, u32)> = list.lines[0]
        .runs
        .iter()
        .flat_map(|r| r.glyphs.iter().map(|g| (g.cluster_start, g.cluster_end)))
        .collect();
    clusters.sort();
    clusters.dedup();

    assert_eq!(
        clusters,
        vec![(0, 1), (1, 3), (3, 4)],
        "a=[0,1), astral=[1,3), b=[3,4)"
    );
    assert_eq!(list.lines[0].end, 4);
}

#[test]
fn offsets_on_later_lines_account_for_preceding_text() {
    let mut fonts = stack();
    let list = layout_text(&mut fonts, "ab\ncd", &style(), &unbounded());

    assert_eq!(list.lines[0].start, 0);
    assert_eq!(list.lines[0].end, 2);
    // Line 2 starts after "ab" plus the newline.
    assert_eq!(list.lines[1].start, 3);
    assert_eq!(list.lines[1].end, 5);
}

#[test]
fn crlf_advances_offsets_by_two() {
    let mut fonts = stack();
    let list = layout_text(&mut fonts, "ab\r\ncd", &style(), &unbounded());
    assert_eq!(list.lines.len(), 2);
    assert_eq!(list.lines[1].start, 4, "CR and LF are one unit each");
}

#[test]
fn non_ascii_on_an_earlier_line_shifts_later_offsets_correctly() {
    let mut fonts = stack();
    // "𐐷" (2 units) + "é" (1 unit) = 3 units, then the newline = 4.
    let list = layout_text(&mut fonts, "𐐷é\nx", &style(), &unbounded());
    assert_eq!(list.lines[1].start, 4);
}

#[test]
fn a_trailing_newline_opens_an_empty_final_line() {
    // Pins cosmic-text's actual behaviour, which the offset mapping must track.
    // The caret has to be placeable on that empty last line, and its offset must
    // be past the terminator rather than defaulting to 0.
    let mut fonts = stack();
    let list = layout_text(&mut fonts, "one\n", &style(), &unbounded());
    assert_eq!(list.lines.len(), 2);

    let last = list.lines.last().unwrap();
    assert_eq!(last.start, 4, "the empty line begins after 'one' + newline");
    assert_eq!(last.end, 4);
    assert_eq!(
        list.offset_at_point(0.0, last.top + last.height / 2.0),
        4,
        "tapping the empty final line puts the caret at the end of the document"
    );
}

// ---------------------------------------------------------------------------
// Hit testing — tap to caret, caret to pixel
// ---------------------------------------------------------------------------

#[test]
fn tapping_before_the_first_glyph_gives_offset_zero() {
    let mut fonts = stack();
    let list = layout_text(&mut fonts, "hello", &style(), &unbounded());
    assert_eq!(list.offset_at_point(-50.0, 5.0), 0);
}

#[test]
fn tapping_past_the_end_gives_the_last_offset() {
    let mut fonts = stack();
    let list = layout_text(&mut fonts, "hello", &style(), &unbounded());
    assert_eq!(list.offset_at_point(10_000.0, 5.0), 5);
}

#[test]
fn hit_testing_moves_forward_as_x_increases() {
    let mut fonts = stack();
    let list = layout_text(&mut fonts, "abcdefghij", &style(), &unbounded());
    let width = list.content_width;

    let mut previous = 0;
    for step in 0..=10 {
        let x = width * (step as f32) / 10.0;
        let offset = list.offset_at_point(x, 5.0);
        assert!(
            offset >= previous,
            "offset went backwards as x increased ({previous} then {offset})"
        );
        previous = offset;
    }
    assert_eq!(previous, 10, "the far right edge is the end of the text");
}

#[test]
fn tapping_a_lower_line_selects_that_line() {
    let mut fonts = stack();
    let list = layout_text(&mut fonts, "one\ntwo\nthree", &style(), &unbounded());
    let second = &list.lines[1];
    let offset = list.offset_at_point(0.0, second.top + second.height / 2.0);
    assert_eq!(offset, second.start);
}

#[test]
fn caret_and_hit_test_round_trip() {
    let mut fonts = stack();
    let text = "hello world";
    let list = layout_text(&mut fonts, text, &style(), &unbounded());

    for offset in 0..text.len() as u32 {
        let (x, top, height) = list
            .caret_at_offset(offset)
            .unwrap_or_else(|| panic!("no caret for offset {offset}"));
        let back = list.offset_at_point(x, top + height / 2.0);
        assert_eq!(
            back, offset,
            "caret at {offset} landed at x={x}, which hit-tested back to {back}"
        );
    }
}

#[test]
fn caret_is_addressable_at_the_very_end() {
    let mut fonts = stack();
    let list = layout_text(&mut fonts, "abc", &style(), &unbounded());
    assert!(
        list.caret_at_offset(3).is_some(),
        "caret after the last char"
    );
}

// ---------------------------------------------------------------------------
// Fonts and fallback
// ---------------------------------------------------------------------------

#[test]
fn a_font_is_reported_for_laid_out_text() {
    let mut fonts = stack();
    let list = layout_text(&mut fonts, "hello", &style(), &unbounded());
    assert!(!list.fonts.is_empty());
    assert!(!list.fonts[0].family.is_empty());
    assert!(
        !list.fonts[0].is_fallback,
        "the primary face is not fallback"
    );
}

#[test]
fn cjk_falls_back_to_a_font_that_covers_it() {
    // Both faces are checked-in fixtures and the system fonts are left out
    // entirely, so this proves fallback rather than proving that the machine
    // running the suite happens to have a CJK font. It used to skip when no
    // "Gothic" family was installed, which silently deleted the only coverage
    // of fallback on a clean checkout — `AGENTS.md` §6.
    let mut fonts = FontStack::empty();
    fonts.load_font_data(fixture("titan-latin.ttf"));
    fonts.load_font_data(fixture("titan-unicode.ttf"));

    // Latin and CJK in one run, asking for the face that covers only `A`: the
    // CJK glyph has to be found by falling back rather than emitting .notdef.
    let list = layout_text(
        &mut fonts,
        "A中",
        &TextStyle {
            family: FontFamily::Named("Titan Latin".to_string()),
            ..style()
        },
        &unbounded(),
    );
    let families: Vec<&String> = list.fonts.iter().map(|f| &f.family).collect();
    assert!(
        list.fonts.len() >= 2,
        "expected a fallback face for the CJK glyph, got {families:?}"
    );
    assert_eq!(list.fonts[0].family, "Titan Latin");
    assert!(
        list.fonts.iter().any(|f| f.family == "Titan Unicode"),
        "the CJK glyph should have come from the face that covers it, got {families:?}"
    );
    assert!(list.fonts.iter().skip(1).all(|f| f.is_fallback));
}

#[test]
fn an_empty_font_stack_is_usable_and_reports_nothing() {
    // Deterministic layout starts from an empty database plus embedded fonts;
    // it must not panic when asked to lay out with no fonts at all.
    let mut fonts = FontStack::empty();
    assert_eq!(fonts.face_count(), 0);
    let list = layout_text(&mut fonts, "hello", &style(), &unbounded());
    assert_eq!(list.glyph_count(), 0, "no fonts means nothing to draw");
}

#[test]
fn embedded_fonts_can_be_loaded_from_memory() {
    // The path a DOCX/PPTX with embedded faces will take. The face is the
    // checked-in synthetic TrueType, not whatever the machine happens to have
    // in /usr/share/fonts — a test that skips on a clean checkout is a test
    // that is not there.
    let mut fonts = FontStack::empty();
    fonts.load_font_data(fixture("titan-unicode.ttf"));
    assert_eq!(fonts.face_count(), 1);
    assert!(fonts.has_family("Titan Unicode"));

    // The fixture covers `A` (and CJK, Devanagari, Hebrew and a plane-2
    // codepoint); five of them is five glyphs.
    let list = layout_text(
        &mut fonts,
        "AAAAA",
        &TextStyle {
            family: FontFamily::Named("Titan Unicode".to_string()),
            ..style()
        },
        &unbounded(),
    );
    assert!(list.glyph_count() >= 5);
    assert_eq!(list.fonts[0].family, "Titan Unicode");
}

#[test]
fn a_missing_family_is_detectable_before_layout() {
    let fonts = stack();
    assert!(
        !fonts.has_family("Definitely Not An Installed Font"),
        "the UI needs to know a requested font is missing rather than silently substituting"
    );
}

// ---------------------------------------------------------------------------
// Alignment
// ---------------------------------------------------------------------------

#[test]
fn centering_shifts_a_short_line_inward() {
    let mut fonts = stack();
    let left = layout_text(&mut fonts, "hi", &style(), &wrapped(300.0));
    let centered = layout_text(
        &mut fonts,
        "hi",
        &style(),
        &LayoutOptions {
            width: Some(300.0),
            align: TextAlign::Center,
            wrap: WrapMode::Word,
        },
    );

    let first_x = |l: &one_pdf::render::DisplayList| {
        l.lines[0].runs[0]
            .glyphs
            .first()
            .map(|g| g.x)
            .unwrap_or(0.0)
    };
    assert!(
        first_x(&centered) > first_x(&left),
        "centred text should start further right than left-aligned"
    );
}
