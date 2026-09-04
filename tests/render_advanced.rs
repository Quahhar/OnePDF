//! Styled runs, paragraph geometry and rasterisation.

use one_pdf::render::{
    layout_paragraphs, layout_rich_text, layout_text, rasterize_rich_text, rasterize_text,
    FontStack, LayoutOptions, LineSpacing, Paragraph, ParagraphStyle, RasterOptions, RgbaImage,
    StyledSpan, TextAlign, TextCase, TextStyle, WrapMode,
};

fn stack() -> FontStack {
    FontStack::with_system_fonts()
}

fn style() -> TextStyle {
    TextStyle::default()
}

fn unbounded() -> LayoutOptions {
    LayoutOptions {
        width: None,
        align: TextAlign::Start,
        wrap: WrapMode::None,
    }
}

// ---------------------------------------------------------------------------
// Styled runs
// ---------------------------------------------------------------------------

#[test]
fn spans_can_differ_in_size() {
    let mut fonts = stack();
    let spans = vec![
        StyledSpan::new(
            "small",
            TextStyle {
                size: 10.0,
                ..style()
            },
        ),
        StyledSpan::new(
            "BIG",
            TextStyle {
                size: 32.0,
                ..style()
            },
        ),
    ];
    let list = layout_rich_text(&mut fonts, &spans, &style(), &unbounded());

    let sizes: Vec<f32> = list.lines[0].runs.iter().map(|r| r.font_size).collect();
    assert!(
        sizes.contains(&10.0) && sizes.contains(&32.0),
        "both span sizes must survive into the runs, got {sizes:?}"
    );
}

#[test]
fn spans_can_differ_in_colour() {
    let mut fonts = stack();
    let spans = vec![
        StyledSpan::new(
            "red",
            TextStyle {
                color: Some(0xFF00_00FF),
                ..style()
            },
        ),
        StyledSpan::new(
            "blue",
            TextStyle {
                color: Some(0x0000_FFFF),
                ..style()
            },
        ),
    ];
    let list = layout_rich_text(&mut fonts, &spans, &style(), &unbounded());

    let colors: Vec<Option<u32>> = list.lines[0].runs.iter().map(|r| r.color).collect();
    assert!(
        colors.contains(&Some(0xFF00_00FF)),
        "red run missing: {colors:?}"
    );
    assert!(
        colors.contains(&Some(0x0000_FFFF)),
        "blue run missing: {colors:?}"
    );
}

#[test]
fn a_style_change_splits_runs_but_not_lines() {
    let mut fonts = stack();
    let spans = vec![
        StyledSpan::new("plain ", style()),
        StyledSpan::new(
            "bold",
            TextStyle {
                weight: 700,
                ..style()
            },
        ),
        StyledSpan::new(" plain", style()),
    ];
    let list = layout_rich_text(&mut fonts, &spans, &style(), &unbounded());

    assert_eq!(
        list.lines.len(),
        1,
        "a style change must not break the line"
    );
    assert!(
        list.lines[0].runs.len() >= 2,
        "differing styles should produce separate runs"
    );

    // Splitting on the resolved face alone made this depend on the machine's
    // fonts: a family with no real bold resolves both weights to one face, so
    // the bold span merged into the text around it. It passed on Linux and
    // failed on macOS for that reason. The weight the *text asked for* is what
    // a renderer needs, because it is what tells it to synthesize the bold.
    let weights: Vec<u16> = list.lines[0].runs.iter().map(|run| run.weight).collect();
    assert!(
        weights.contains(&700),
        "the bold span did not report its weight: {weights:?}"
    );
    assert!(
        weights.contains(&400),
        "the plain spans did not report regular weight: {weights:?}"
    );
}

#[test]
fn offsets_stay_continuous_across_spans() {
    let mut fonts = stack();
    let spans = vec![
        StyledSpan::new("ab", style()),
        StyledSpan::new(
            "𐐷",
            TextStyle {
                weight: 700,
                ..style()
            },
        ),
        StyledSpan::new("cd", style()),
    ];
    let list = layout_rich_text(&mut fonts, &spans, &style(), &unbounded());

    // "ab" = 2, astral character = 2, "cd" = 2 → 6 UTF-16 units total.
    assert_eq!(list.lines[0].start, 0);
    assert_eq!(
        list.lines[0].end, 6,
        "span boundaries must not reset offsets"
    );
}

#[test]
fn all_caps_does_not_change_the_source_utf16_coordinate_space() {
    // U+00DF expands to two scalars when uppercased. The display may shape four
    // letters, but the source still has three UTF-16 code units and no caret
    // may drift because of a display-only Word property.
    let mut fonts = stack();
    let spans = [StyledSpan::new(
        "aßb",
        TextStyle {
            text_case: TextCase::AllCaps,
            ..style()
        },
    )];
    let list = layout_rich_text(&mut fonts, &spans, &style(), &unbounded());

    assert_eq!(list.lines[0].start, 0);
    assert_eq!(list.lines[0].end, 3);
    assert!(
        list.lines[0]
            .runs
            .iter()
            .flat_map(|run| &run.glyphs)
            .all(|glyph| glyph.cluster_end <= 3),
        "a display transform leaked into document offsets"
    );
}

#[test]
fn rich_text_matches_plain_text_when_all_spans_share_a_style() {
    let mut fonts = stack();
    let plain = layout_text(&mut fonts, "hello world", &style(), &unbounded());
    let rich = layout_rich_text(
        &mut fonts,
        &[
            StyledSpan::new("hello ", style()),
            StyledSpan::new("world", style()),
        ],
        &style(),
        &unbounded(),
    );

    assert_eq!(rich.lines.len(), plain.lines.len());
    assert_eq!(rich.glyph_count(), plain.glyph_count());
    assert!(
        (rich.content_width - plain.content_width).abs() < 0.5,
        "splitting text into same-styled spans must not change its width"
    );
}

// ---------------------------------------------------------------------------
// Paragraph geometry
// ---------------------------------------------------------------------------

#[test]
fn paragraphs_stack_downward() {
    let mut fonts = stack();
    let paragraphs = vec![
        Paragraph::plain("first", style()),
        Paragraph::plain("second", style()),
        Paragraph::plain("third", style()),
    ];
    let list = layout_paragraphs(&mut fonts, &paragraphs, 400.0);

    assert_eq!(list.lines.len(), 3);
    for pair in list.lines.windows(2) {
        assert!(pair[1].top > pair[0].top, "paragraphs must flow downward");
    }
}

#[test]
fn space_before_and_after_add_vertical_room() {
    let mut fonts = stack();
    let tight = layout_paragraphs(
        &mut stack(),
        &[
            Paragraph::plain("a", style()),
            Paragraph::plain("b", style()),
        ],
        400.0,
    );
    let spaced = layout_paragraphs(
        &mut fonts,
        &[
            Paragraph::plain("a", style()),
            Paragraph::plain("b", style()).with_style(ParagraphStyle {
                space_before: 50.0,
                ..Default::default()
            }),
        ],
        400.0,
    );

    assert!(
        spaced.lines[1].top - tight.lines[1].top >= 49.0,
        "space_before must push the paragraph down by roughly that amount"
    );
    assert!(spaced.content_height > tight.content_height);
}

#[test]
fn left_indent_shifts_glyphs_right() {
    let mut fonts = stack();
    let flush = layout_paragraphs(&mut stack(), &[Paragraph::plain("text", style())], 400.0);
    let indented = layout_paragraphs(
        &mut fonts,
        &[
            Paragraph::plain("text", style()).with_style(ParagraphStyle {
                left_indent: 40.0,
                ..Default::default()
            }),
        ],
        400.0,
    );

    let first_x = |l: &one_pdf::render::DisplayList| l.lines[0].runs[0].glyphs[0].x;
    assert!(
        (first_x(&indented) - first_x(&flush) - 40.0).abs() < 1.0,
        "left indent should offset glyphs by exactly that much"
    );
}

#[test]
fn indents_reduce_the_wrapping_width() {
    // The indent must be applied *before* wrapping, not by shifting afterwards,
    // or indented text would overflow the right margin.
    let mut fonts = stack();
    let text = "one two three four five six seven eight nine ten eleven twelve";

    let flush = layout_paragraphs(&mut stack(), &[Paragraph::plain(text, style())], 300.0);
    let indented = layout_paragraphs(
        &mut fonts,
        &[Paragraph::plain(text, style()).with_style(ParagraphStyle {
            left_indent: 100.0,
            right_indent: 100.0,
            ..Default::default()
        })],
        300.0,
    );

    assert!(
        indented.lines.len() > flush.lines.len(),
        "a narrower usable width must produce more wrapped lines"
    );
}

#[test]
fn line_spacing_modes() {
    let base = TextStyle {
        line_height: 20.0,
        ..style()
    };
    let height_with = |spacing: LineSpacing| {
        let mut fonts = stack();
        layout_paragraphs(
            &mut fonts,
            &[
                Paragraph::plain("one\ntwo\nthree", base.clone()).with_style(ParagraphStyle {
                    line_spacing: spacing,
                    ..Default::default()
                }),
            ],
            400.0,
        )
        .content_height
    };

    let single = height_with(LineSpacing::Single);
    let double = height_with(LineSpacing::Multiple(2.0));
    let exact = height_with(LineSpacing::Exact(40.0));

    assert!(double > single, "double spacing must be taller than single");
    assert!(exact > single, "an exact 40 beats a natural 20");
    assert!(
        height_with(LineSpacing::AtLeast(5.0)) == single,
        "AtLeast below the natural height must not shrink the line"
    );
}

#[test]
fn paragraph_offsets_are_continuous_across_the_block() {
    let mut fonts = stack();
    let list = layout_paragraphs(
        &mut fonts,
        &[
            Paragraph::plain("ab", style()),
            Paragraph::plain("cd", style()),
        ],
        400.0,
    );

    assert_eq!(list.lines[0].start, 0);
    assert_eq!(list.lines[0].end, 2);
    // Second paragraph starts after "ab" plus the separating newline.
    assert_eq!(list.lines[1].start, 3);
    assert_eq!(list.lines[1].end, 5);
}

#[test]
fn an_empty_paragraph_list_lays_out_cleanly() {
    let mut fonts = stack();
    let list = layout_paragraphs(&mut fonts, &[], 400.0);
    assert!(list.lines.is_empty());
    assert_eq!(list.content_height, 0.0);
}

// ---------------------------------------------------------------------------
// Rasterisation
// ---------------------------------------------------------------------------

#[test]
fn rasterizing_text_produces_ink() {
    let mut fonts = stack();
    let image = rasterize_text(
        &mut fonts,
        "Hello",
        &style(),
        &unbounded(),
        &RasterOptions::default(),
    );

    assert_eq!(image.width, 512);
    assert_eq!(image.height, 256);
    assert_eq!(image.pixels.len(), (512 * 256 * 4) as usize);
    assert!(!image.is_blank(), "text must actually draw something");
}

#[test]
fn an_empty_string_renders_a_blank_canvas() {
    let mut fonts = stack();
    let image = rasterize_text(
        &mut fonts,
        "",
        &style(),
        &unbounded(),
        &RasterOptions::default(),
    );
    assert!(image.is_blank());
}

#[test]
fn the_background_colour_is_honoured() {
    let mut fonts = stack();
    let image = rasterize_text(
        &mut fonts,
        "",
        &style(),
        &unbounded(),
        &RasterOptions {
            background: 0x1020_30FF,
            ..Default::default()
        },
    );
    assert_eq!(image.pixel(0, 0), Some([0x10, 0x20, 0x30, 0xFF]));
}

#[test]
fn rasterizing_with_no_fonts_is_blank_rather_than_a_panic() {
    // The same FFI-safety guard as layout: cosmic-text panics on an empty
    // database, and a panic unwinding into Dart would kill the app.
    let mut fonts = FontStack::empty();
    let image = rasterize_text(
        &mut fonts,
        "hello",
        &style(),
        &unbounded(),
        &RasterOptions::default(),
    );
    assert!(image.is_blank());
}

#[test]
fn rich_text_rasterizes() {
    let mut fonts = stack();
    let image = rasterize_rich_text(
        &mut fonts,
        &[
            StyledSpan::new(
                "red ",
                TextStyle {
                    color: Some(0xFF00_00FF),
                    ..style()
                },
            ),
            StyledSpan::new(
                "blue",
                TextStyle {
                    color: Some(0x0000_FFFF),
                    ..style()
                },
            ),
        ],
        &style(),
        &unbounded(),
        &RasterOptions::default(),
    );
    assert!(!image.is_blank());

    // Both colours should appear somewhere on the canvas.
    let mut saw_red = false;
    let mut saw_blue = false;
    for pixel in image.pixels.chunks_exact(4) {
        if pixel[0] > 150 && pixel[1] < 100 && pixel[2] < 100 {
            saw_red = true;
        }
        if pixel[2] > 150 && pixel[0] < 100 && pixel[1] < 100 {
            saw_blue = true;
        }
    }
    assert!(saw_red, "the red span should have drawn red pixels");
    assert!(saw_blue, "the blue span should have drawn blue pixels");
}

#[test]
fn drawing_outside_the_canvas_is_clipped_not_a_crash() {
    let mut fonts = stack();
    let image = rasterize_text(
        &mut fonts,
        "text pushed far off the edge",
        &style(),
        &unbounded(),
        &RasterOptions {
            width: 32,
            height: 16,
            origin: (-500.0, -500.0),
            ..Default::default()
        },
    );
    assert_eq!(image.pixels.len(), (32 * 16 * 4) as usize);
}

#[test]
fn alpha_blending_composites_rather_than_overwrites() {
    let mut image = RgbaImage::new(2, 1, 0x0000_00FF); // opaque black
                                                       // Half-transparent white over black should land mid-grey, not pure white.
    image.blend_pixel(0, 0, [255, 255, 255, 128]);
    let [r, _, _, a] = image.pixel(0, 0).unwrap();
    assert!(
        (100..=160).contains(&r),
        "expected a blended mid-grey, got {r}"
    );
    assert_eq!(a, 255);
}
