//! Everything about how text is drawn survives rewriting it.
//!
//! A paragraph a user retypes has to come back looking like the paragraph it
//! was: in the document's own font, even for characters the document never
//! used: at its weight and slant, with its letters spaced as they were, its
//! underlines and strikes under and through the same words, its superscripts
//! raised, its outlines outlined, its transparency, and every space the user
//! typed. These pages are built the way the producers that break this build
//! theirs: text inside a form, one glyph at a time, in an embedded subset font
//! that says nothing about its weight except in its own program.

use one_pdf::codec::pdf::blocks::{
    PdfTextAlignment, PdfTextBlock, PdfTextFormat, PdfTextLayout, PdfTextSpan,
};
use one_pdf::codec::pdf::canvas::{
    PdfCanvasColor, PdfCanvasElement, PdfCanvasElementKind, PdfFontSource,
};
use one_pdf::codec::pdf::raster::{render_page, RenderedPage};
use one_pdf::codec::FormatId;
use one_pdf::core::document::Document;

fn fixture(name: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// A PDF of `objects`, numbered from 1, the first being the catalog.
fn pdf_of(objects: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets = Vec::with_capacity(objects.len());
    for (index, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let start = out.len();
    let size = objects.len() + 1;
    out.extend_from_slice(format!("xref\n0 {size}\n0000000000 65535 f \n").as_bytes());
    for offset in &offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n").as_bytes(),
    );
    out
}

fn stream(dictionary: &str, data: &[u8]) -> Vec<u8> {
    let mut out = format!("<< {dictionary} /Length {} >>\nstream\n", data.len()).into_bytes();
    out.extend_from_slice(data);
    out.extend_from_slice(b"\nendstream");
    out
}

fn open(bytes: &[u8]) -> Document {
    Document::open(bytes, FormatId::Pdf).expect("open")
}

fn saved_and_reopened(document: &Document) -> Document {
    open(&document.encode().expect("save"))
}

fn only_block(document: &Document) -> PdfTextBlock {
    let blocks = document.pdf_text_blocks(0).expect("blocks");
    assert_eq!(blocks.len(), 1, "one block: {blocks:#?}");
    blocks.into_iter().next().expect("one block")
}

fn retype(document: &mut Document, block: &PdfTextBlock, text: &str) {
    document
        .replace_pdf_text_block(block.element_ids.clone(), text.to_string())
        .expect("retype");
}

fn text_runs(document: &Document) -> Vec<PdfCanvasElement> {
    document
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .filter(|element| element.kind == PdfCanvasElementKind::Text)
        .filter(|element| {
            element
                .text
                .as_deref()
                .is_some_and(|text| !text.trim().is_empty())
        })
        .cloned()
        .collect()
}

fn run_reading<'a>(runs: &'a [PdfCanvasElement], text: &str) -> &'a PdfCanvasElement {
    runs.iter()
        .find(|run| run.text.as_deref().map(str::trim) == Some(text))
        .unwrap_or_else(|| {
            panic!(
                "no run reads {text:?}: {:?}",
                runs.iter().map(|run| run.text.clone()).collect::<Vec<_>>()
            )
        })
}

fn baseline(run: &PdfCanvasElement) -> f64 {
    run.bounds.top + run.font_size.unwrap_or(run.bounds.height) * 0.78
}

fn dark(page: &RenderedPage, x: f64, y: f64, scale: f64) -> bool {
    let (column, row) = ((x * scale) as usize, (y * scale) as usize);
    let at = (row * page.width as usize + column) * 4;
    page.pixels[at..at + 3].iter().all(|channel| *channel < 128)
}

// ---------------------------------------------------------------------------
// A page drawn the way a design tool draws one
// ---------------------------------------------------------------------------

/// The embedded face's glyph for a character: printable ASCII from 1.
fn glyph(character: char) -> u32 {
    character as u32 - 0x1F
}

/// Its advance, in thousandths of an em, as `titan-text.ttf` has it.
fn advance(character: char) -> f64 {
    if character == ' ' {
        250.0
    } else {
        420.0 + ((character as u32 * 37) % 260) as f64
    }
}

/// How a design tool placed a line of text.
struct Line<'a> {
    text: &'a str,
    x: f64,
    y: f64,
    size: f64,
    /// Space after every glyph, in points.
    tracking: f64,
    /// Added to every other glyph's space and taken from the rest, in points:
    /// the scatter of positions a producer rounded as it wrote them.
    jitter: f64,
}

/// A page whose text is drawn inside a form, one glyph at a time and each
/// placed by hand, in a composite font embedding `program`. The font declares
/// widths and text only for the characters the page draws, and nothing about
/// its weight or slant: a descriptor of `/Flags 4` and a name that says
/// nothing.
fn designed_page(program: &[u8], lines: &[Line<'_>], state: &str, graphics: &str) -> Vec<u8> {
    let lines: Vec<(usize, &Line<'_>)> = lines.iter().map(|line| (0, line)).collect();
    designed_page_with(&[program], &lines, state, graphics)
}

/// [`designed_page`], with several embedded fonts, `/F1`, `/F2`, …, each
/// line drawn in the one it names.
fn designed_page_with(
    programs: &[&[u8]],
    lines: &[(usize, &Line<'_>)],
    state: &str,
    graphics: &str,
) -> Vec<u8> {
    let mut form = String::new();
    for (font, line) in lines {
        form.push_str(&format!(
            "q\n1 0 0 1 {} {} cm\n{state}/P <</MCID 0>> BDC\nBT\n/F{} {} Tf\n1 0 0 1 0 0 Tm\n",
            line.x,
            line.y,
            font + 1,
            line.size
        ));
        for (index, character) in line.text.chars().enumerate() {
            let jitter = if index % 2 == 0 {
                line.jitter
            } else {
                -line.jitter
            };
            form.push_str(&format!(
                "<{:04X}> Tj\n{} 0 Td\n",
                glyph(character),
                advance(character) / 1000.0 * line.size + line.tracking + jitter
            ));
        }
        form.push_str("ET\nEMC\nQ\n");
    }
    let resources: String = (0..programs.len())
        .map(|index| format!("/F{} {} 0 R ", index + 1, 6 + 5 * index))
        .collect();
    let mut objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R /MarkInfo << /Marked true >> >>".to_vec(),
        b"<< /Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 612 792] >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Resources << /XObject << /X1 5 0 R >> >> >>"
            .to_vec(),
        stream("", b"q\n/X1 Do\nQ\n"),
        stream(
            &format!(
                "/Type /XObject /Subtype /Form /BBox [0 0 612 792] \
                 /Resources << /Font << {resources}>> {graphics} >>"
            ),
            form.as_bytes(),
        ),
    ];
    for (index, program) in programs.iter().enumerate() {
        let base = 6 + 5 * index;
        let mut used: Vec<char> = lines
            .iter()
            .filter(|(font, _)| *font == index)
            .flat_map(|(_, line)| line.text.chars())
            .collect();
        used.sort_unstable();
        used.dedup();
        let widths: String = used
            .iter()
            .map(|character| format!("{} [{}] ", glyph(*character), advance(*character)))
            .collect();
        let mut cmap = String::from(
            "/CIDInit /ProcSet findresource begin 12 dict begin begincmap\n\
             /CMapName /Adobe-Identity-UCS def /CMapType 2 def\n\
             1 begincodespacerange <0000> <FFFF> endcodespacerange\n",
        );
        cmap.push_str(&format!("{} beginbfchar\n", used.len()));
        for character in &used {
            cmap.push_str(&format!(
                "<{:04X}> <{:04X}>\n",
                glyph(*character),
                *character as u32
            ));
        }
        cmap.push_str("endbfchar\nendcmap CMapName currentdict /CMap defineresource pop end end");
        objects.push(
            format!(
                "<< /Type /Font /Subtype /Type0 /BaseFont /QWERTY+F{index} /Encoding /Identity-H \
                 /DescendantFonts [{} 0 R] /ToUnicode {} 0 R >>",
                base + 1,
                base + 2
            )
            .into_bytes(),
        );
        objects.push(
            format!(
                "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /QWERTY+F{index} \
                 /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> \
                 /FontDescriptor {} 0 R /DW 1000 /W [{widths}] /CIDToGIDMap /Identity >>",
                base + 3
            )
            .into_bytes(),
        );
        objects.push(stream("", cmap.as_bytes()));
        objects.push(
            format!(
                "<< /Type /FontDescriptor /FontName /QWERTY+F{index} /Flags 4 \
                 /FontBBox [0 -200 1000 800] /ItalicAngle 0 /Ascent 800 /Descent -200 \
                 /CapHeight 700 /StemV 80 /FontFile2 {} 0 R >>",
                base + 4
            )
            .into_bytes(),
        );
        objects.push(stream(&format!("/Length1 {}", program.len()), program));
    }
    pdf_of(&objects)
}

#[test]
fn form_text_keeps_its_font_weight_and_letter_spacing_and_draws_new_letters() {
    let tracking = 2.0;
    let page = designed_page(
        &fixture("titan-text-bold.ttf"),
        &[Line {
            text: "WORD",
            x: 100.0,
            y: 700.0,
            size: 20.0,
            tracking,
            jitter: 0.0,
        }],
        "",
        "",
    );
    let mut document = open(&page);
    let block = only_block(&document);
    assert_eq!(block.text, "WORD");
    assert!(block.bold, "the program says 700, whatever the name says");
    assert_eq!(block.font_weight, 700);
    assert_eq!(block.font_family.as_deref(), Some("Titan Text"));
    let key = block.font_key.clone().expect("the form's font has a key");

    // S, I, N and the space are in the program, and the page never drew them.
    retype(&mut document, &block, "WORDS WIN");
    let saved = document.encode().expect("save");
    let reopened = open(&saved);
    let after = only_block(&reopened);
    assert_eq!(after.text, "WORDS WIN");
    assert!(after.bold, "still the bold face: {after:#?}");
    assert_eq!(
        after.font_key.as_deref(),
        Some(key.as_str()),
        "the same font object"
    );

    let runs = text_runs(&reopened);
    let win = run_reading(&runs, "WIN");
    assert!(
        (win.text_style.letter_spacing - tracking).abs() < 0.01,
        "letters spaced {} apart, not {tracking}",
        win.text_style.letter_spacing
    );
    // Declared in the font: without the new widths a reader would advance
    // each new letter by the font's default em.
    let expected: f64 = "WIN"
        .chars()
        .map(|character| advance(character) / 1000.0 * 20.0 + tracking)
        .sum();
    assert!(
        (win.bounds.width - expected).abs() < 0.05,
        "WIN is {} wide, the program makes it {expected}",
        win.bounds.width
    );

    // And drawn: a new letter is ink, not a blank.
    let scale = 2.0;
    let rendered = render_page(&saved, 0, scale as f32).expect("render");
    let s = run_reading(&runs, "WORDS");
    let letter_s = s.bounds.right() - tracking - advance('S') / 1000.0 * 20.0;
    assert!(
        dark(
            &rendered,
            letter_s + 0.25 * 20.0,
            baseline(s) - 0.3 * 20.0,
            scale
        ),
        "the new S is not drawn"
    );
}

#[test]
fn slant_and_weight_are_read_from_the_font_program() {
    let italic = open(&designed_page(
        &fixture("titan-text-italic.ttf"),
        &[Line {
            text: "note",
            x: 100.0,
            y: 700.0,
            size: 12.0,
            tracking: 0.0,
            jitter: 0.0,
        }],
        "",
        "",
    ));
    let block = only_block(&italic);
    assert!(block.italic, "fsSelection and the post table say italic");
    assert!(!block.bold);

    let regular = only_block(&open(&designed_page(
        &fixture("titan-text.ttf"),
        &[Line {
            text: "note",
            x: 100.0,
            y: 700.0,
            size: 12.0,
            tracking: 0.0,
            jitter: 0.0,
        }],
        "",
        "",
    )));
    assert!(!regular.italic && !regular.bold);
    assert_eq!(regular.font_weight, 400);
}

#[test]
fn a_font_licensed_for_preview_only_is_not_edited_with() {
    let mut document = open(&designed_page(
        &fixture("titan-text-preview.ttf"),
        &[Line {
            text: "AB",
            x: 100.0,
            y: 700.0,
            size: 20.0,
            tracking: 0.0,
            jitter: 0.0,
        }],
        "",
        "",
    ));
    let block = only_block(&document);
    let key = block.font_key.clone().expect("key");
    retype(&mut document, &block, "ABZ");
    let runs = text_runs(&document);
    // What the page already drew in the font can be drawn in it again; a
    // letter the licence never let into the document cannot.
    let kept = run_reading(&runs, "AB");
    assert_eq!(kept.text_style.font_key.as_deref(), Some(key.as_str()));
    let added = run_reading(&runs, "Z");
    assert!(
        added
            .font_name
            .as_deref()
            .is_some_and(|name| name.starts_with('@')),
        "Z is set in a standard face: {:?}",
        added.font_name
    );
    assert_eq!(only_block(&saved_and_reopened(&document)).text, "ABZ");
}

#[test]
fn a_subset_does_not_claim_letters_its_program_lacks() {
    // A simple TrueType font whose encoding names every Western character and
    // whose program draws only an A: the shape of every subset Word writes.
    let widths = vec!["600"; 95].join(" ");
    let program = fixture("titan-latin.ttf");
    let page = pdf_of(&[
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 612 792] >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>"
            .to_vec(),
        stream("", b"BT\n/F1 20 Tf\n100 700 Td\n(AAA) Tj\nET\n"),
        format!(
            "<< /Type /Font /Subtype /TrueType /BaseFont /ABCDEF+TitanLatin \
             /FirstChar 32 /LastChar 126 /Widths [{widths}] /Encoding /WinAnsiEncoding \
             /FontDescriptor 6 0 R >>"
        )
        .into_bytes(),
        b"<< /Type /FontDescriptor /FontName /ABCDEF+TitanLatin /Flags 32 \
           /FontBBox [0 -200 1000 800] /ItalicAngle 0 /Ascent 800 /Descent -200 \
           /CapHeight 700 /StemV 80 /FontFile2 7 0 R >>"
            .to_vec(),
        stream(&format!("/Length1 {}", program.len()), &program),
    ]);
    let mut document = open(&page);
    let block = only_block(&document);
    retype(&mut document, &block, "AAB");
    let runs = text_runs(&document);
    let kept = run_reading(&runs, "AA");
    assert!(
        kept.font_name
            .as_deref()
            .is_some_and(|name| name.starts_with('=')),
        "A is the document's: {:?}",
        kept.font_name
    );
    let added = run_reading(&runs, "B");
    assert!(
        added
            .font_name
            .as_deref()
            .is_some_and(|name| name.starts_with('@')),
        "B would be drawn as nothing in the subset: {:?}",
        added.font_name
    );
}

// ---------------------------------------------------------------------------
// Pages in a standard face, drawn a word at a time
// ---------------------------------------------------------------------------

/// A page drawing `content`, with Helvetica as `/F1`: declared without
/// widths, so each glyph reads as half an em, and `resources` besides.
fn plain_page(content: &str, resources: &str, objects: &[Vec<u8>]) -> Vec<u8> {
    let mut all = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 612 792] >>".to_vec(),
        format!(
            "<< /Type /Page /Parent 2 0 R /Contents 4 0 R \
             /Resources << /Font << /F1 5 0 R >> {resources} >> >>"
        )
        .into_bytes(),
        stream("", content.as_bytes()),
        // Every glyph half an em wide, as these pages are laid out.
        format!(
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding \
             /FirstChar 32 /LastChar 255 /Widths [{}] >>",
            vec!["500"; 224].join(" ")
        )
        .into_bytes(),
    ];
    all.extend(objects.iter().cloned());
    pdf_of(&all)
}

/// The thin paths on a page: the lines drawn with its text.
fn thin_paths(document: &Document) -> Vec<(f64, f64, f64)> {
    document
        .pdf_canvas_page(0)
        .expect("page")
        .elements
        .iter()
        .filter(|element| element.kind == PdfCanvasElementKind::VectorPath)
        .filter(|element| element.bounds.height < 2.0 && element.bounds.width > 4.0)
        .map(|element| {
            (
                element.bounds.left,
                element.bounds.right(),
                element.bounds.top + element.bounds.height / 2.0,
            )
        })
        .collect()
}

/// "Pay now please", a word at a time at 12pt, with a line drawn at `rule_y`
/// under or through "now" only.
fn marked_word_page(rule_y: f64) -> Vec<u8> {
    plain_page(
        &format!(
            "BT\n/F1 12 Tf\n72 700 Td\n(Pay) Tj\nET\n\
             BT\n/F1 12 Tf\n94 700 Td\n(now) Tj\nET\n\
             BT\n/F1 12 Tf\n116 700 Td\n(please) Tj\nET\n\
             94 {rule_y} 18 0.8 re f\n"
        ),
        "",
        &[],
    )
}

/// Retype the marked page, and say where each of the lines drawn with its
/// text now runs against its new words.
fn marked_word_retyped(rule_y: f64) -> (Vec<(f64, f64, f64)>, Vec<PdfCanvasElement>) {
    let mut document = open(&marked_word_page(rule_y));
    let block = only_block(&document);
    assert_eq!(block.text, "Pay now please");
    assert_eq!(thin_paths(&document).len(), 1, "precondition: one line");
    retype(&mut document, &block, "Pay right now please");
    let reopened = saved_and_reopened(&document);
    assert_eq!(only_block(&reopened).text, "Pay right now please");
    (thin_paths(&reopened), text_runs(&reopened))
}

#[test]
fn an_underline_moves_with_the_word_it_marks() {
    let (lines, runs) = marked_word_retyped(697.6);
    assert_eq!(lines.len(), 1, "one underline, the old one gone: {lines:?}");
    let (left, right, middle) = lines[0];
    let now = run_reading(&runs, "now");
    let right_word = run_reading(&runs, "right");
    assert!(
        left <= now.bounds.left + 0.5 && right >= now.bounds.right() - 0.5,
        "the line runs under now: {lines:?} against {:?}",
        now.bounds
    );
    assert!(
        left > right_word.bounds.right() - 0.5,
        "and not under right"
    );
    assert!(middle > baseline(now), "under the baseline, as it was");
}

#[test]
fn a_line_through_a_word_moves_with_it() {
    let (lines, runs) = marked_word_retyped(703.0);
    assert_eq!(lines.len(), 1, "one strike, the old one gone: {lines:?}");
    let (left, right, middle) = lines[0];
    let now = run_reading(&runs, "now");
    assert!(left <= now.bounds.left + 0.5 && right >= now.bounds.right() - 0.5);
    let please = run_reading(&runs, "please");
    assert!(right < please.bounds.left + 0.5, "and not through please");
    let height = baseline(now) - middle;
    assert!(
        (height - 3.4).abs() < 0.3,
        "through the letters, {height}pt over the baseline"
    );
}

#[test]
fn a_rule_across_the_column_is_not_a_headings_underline() {
    // A divider that runs under a heading and on across the column is part
    // of the design: retyping the heading must not shrink it to the words.
    let mut document = open(&plain_page(
        "BT\n/F1 12 Tf\n72 700 Td\n(About) Tj\nET\n60 698 340 0.8 re f\n",
        "",
        &[],
    ));
    let block = only_block(&document);
    retype(&mut document, &block, "About me");
    let reopened = saved_and_reopened(&document);
    let lines = thin_paths(&reopened);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        (lines[0].0 - 60.0).abs() < 0.1 && (lines[0].1 - 400.0).abs() < 0.1,
        "the divider stayed as it was: {lines:?}"
    );
}

#[test]
fn a_superscript_stays_small_and_raised() {
    let mut document = open(&plain_page(
        "BT\n/F1 12 Tf\n72 700 Td\n(E = mc) Tj\n/F1 7 Tf\n4 Ts\n(2) Tj\nET\n",
        "",
        &[],
    ));
    let block = only_block(&document);
    assert_eq!(block.text, "E = mc2");
    retype(&mut document, &block, "Then E = mc2");
    let reopened = saved_and_reopened(&document);
    assert_eq!(only_block(&reopened).text, "Then E = mc2");
    let runs = text_runs(&reopened);
    let power = run_reading(&runs, "2");
    let base = run_reading(&runs, "mc");
    assert!((power.font_size.unwrap_or(0.0) - 7.0).abs() < 0.01);
    let raised = baseline(base) - baseline(power);
    assert!((raised - 4.0).abs() < 0.1, "raised {raised}, not 4");
}

#[test]
fn outlined_text_stays_outlined() {
    let mut document = open(&plain_page(
        "q\n0 0 1 RG\n0.5 w\nBT\n/F1 12 Tf\n1 Tr\n72 700 Td\n(Outlined words here) Tj\nET\nQ\n",
        "",
        &[],
    ));
    let block = only_block(&document);
    retype(&mut document, &block, "Outlined words there");
    let reopened = saved_and_reopened(&document);
    for run in text_runs(&reopened) {
        let style = &run.text_style;
        assert_eq!(style.render_mode, 1, "{:?} is filled", run.text);
        let stroke = style.stroke_color.expect("an outline colour");
        assert!(stroke.blue > 0.99 && stroke.red < 0.01, "{stroke:?}");
        assert!((style.stroke_width - 0.5).abs() < 0.01);
    }
}

#[test]
fn every_space_typed_survives_saving_twice() {
    let mut document = open(&plain_page(
        "BT\n/F1 12 Tf\n72 700 Td\n(one  two   three) Tj\nET\n",
        "",
        &[],
    ));
    for _ in 0..2 {
        let block = only_block(&document);
        assert_eq!(block.text, "one  two   three");
        let text = block.text.clone();
        retype(&mut document, &block, &text);
        document = saved_and_reopened(&document);
    }
    assert_eq!(only_block(&document).text, "one  two   three");
}

/// Two columns: a narrow paragraph beside notes that sit on its baselines,
/// tagged as the elements they are when `tagged`.
fn two_column_page(tagged: bool) -> Vec<u8> {
    let (open_left, open_right, close) = if tagged {
        ("/P <</MCID 0>> BDC\n", "/P <</MCID 1>> BDC\n", "EMC\n")
    } else {
        ("", "", "")
    };
    let left = ["alpha beta gamma", "delta eps zeta", "eta theta iota"];
    let right = ["one", "two", "three"];
    let mut content = String::from(open_left);
    for (row, text) in left.iter().enumerate() {
        content.push_str(&format!(
            "BT\n/F1 10 Tf\n72 {} Td\n({text}) Tj\nET\n",
            700 - 12 * row
        ));
    }
    content.push_str(close);
    content.push_str(open_right);
    for (row, text) in right.iter().enumerate() {
        content.push_str(&format!(
            "BT\n/F1 10 Tf\n300 {} Td\n({text}) Tj\nET\n",
            700 - 12 * row
        ));
    }
    content.push_str(close);
    plain_page(&content, "", &[])
}

#[test]
fn a_tagged_paragraph_beside_another_column_is_one_block() {
    let paragraph = |document: &Document| {
        document
            .pdf_text_blocks(0)
            .expect("blocks")
            .into_iter()
            .filter(|block| block.bounds.left < 200.0)
            .collect::<Vec<_>>()
    };
    // Untagged, lines that each share their row with another column read as
    // cells: the file says nothing else.
    assert_eq!(paragraph(&open(&two_column_page(false))).len(), 3);
    let tagged = paragraph(&open(&two_column_page(true)));
    assert_eq!(tagged.len(), 1, "{tagged:#?}");
    assert_eq!(tagged[0].lines.len(), 3);
}

#[test]
fn a_line_set_at_its_text_box_origin_stays_left_aligned() {
    // Where it sits would read as centred on the page; its box says left.
    let document = open(&plain_page(
        "q\n1 0 0 1 252 700 cm\nBT\n/F1 24 Tf\n1 0 0 1 0 0 Tm\n(Receipt) Tj\nET\nQ\n",
        "",
        &[],
    ));
    assert_eq!(only_block(&document).alignment, PdfTextAlignment::Left);
}

#[test]
fn justified_items_are_justified_however_few_their_full_lines() {
    // Two items of two lines: each first line stretched to the column's edge
    // with `Tw`, each last line set as the face spaces it.
    let content = "BT\n/F1 10 Tf\n72 700 Td\n8.3333 Tw\n(aaaa bbbb cccc dddd) Tj\nET\n\
                   BT\n/F1 10 Tf\n72 688 Td\n0 Tw\n(eeee ffff) Tj\nET\n\
                   BT\n/F1 10 Tf\n72 676 Td\n8.3333 Tw\n(gggg hhhh iiii jjjj) Tj\nET\n\
                   BT\n/F1 10 Tf\n72 664 Td\n0 Tw\n(kkkk llll) Tj\nET\n";
    let block = only_block(&open(&plain_page(content, "", &[])));
    assert_eq!(block.lines.len(), 4, "{block:#?}");
    assert_eq!(block.alignment, PdfTextAlignment::Justify);
}

#[test]
fn growing_text_stops_short_of_a_picture_beside_it() {
    let picture = stream(
        "/Type /XObject /Subtype /Image /Width 1 /Height 1 /ColorSpace /DeviceRGB \
         /BitsPerComponent 8",
        &[0, 0, 0],
    );
    let mut document = open(&plain_page(
        "q\n28 0 0 20 222 695 cm\n/Im1 Do\nQ\nBT\n/F1 24 Tf\n252 700 Td\n(Receipt) Tj\nET\n",
        "/XObject << /Im1 6 0 R >>",
        &[picture],
    ));
    let block = only_block(&document);
    assert_eq!(block.alignment, PdfTextAlignment::Center);
    // Centred, it would grow half its new width to the left, over the picture;
    // it grows to the right instead.
    retype(&mut document, &block, "Receipt for payment");
    let grown = only_block(&document);
    assert_eq!(grown.lines.len(), 1, "it grew: {grown:#?}");
    assert!(
        grown.bounds.left >= 250.0 - 0.01,
        "it grew over the picture: {:?}",
        grown.bounds
    );
}

#[test]
fn transparent_text_in_a_form_stays_transparent() {
    let mut document = open(&designed_page(
        &fixture("titan-text.ttf"),
        &[Line {
            text: "faint",
            x: 100.0,
            y: 700.0,
            size: 12.0,
            tracking: 0.0,
            jitter: 0.0,
        }],
        "/G1 gs\n",
        "/ExtGState << /G1 << /ca 0.5 /CA 0.5 >> >>",
    ));
    let block = only_block(&document);
    retype(&mut document, &block, "fainter");
    let reopened = saved_and_reopened(&document);
    assert_eq!(only_block(&reopened).text, "fainter");
    for run in text_runs(&reopened) {
        assert!((run.opacity - 0.5).abs() < 0.01, "{:?}", run.opacity);
    }
}

// ---------------------------------------------------------------------------
// What an editor is told, and what it asks for
// ---------------------------------------------------------------------------

/// The span covering the `index`th occurrence of `word` in the block.
fn span_over<'a>(block: &'a PdfTextBlock, word: &str) -> &'a PdfTextSpan {
    let start = block
        .text
        .find(word)
        .unwrap_or_else(|| panic!("{word:?} in {:?}", block.text));
    let start = block.text[..start].encode_utf16().count() as u32;
    let end = start + word.encode_utf16().count() as u32;
    let covering: Vec<&PdfTextSpan> = block
        .spans
        .iter()
        .filter(|span| span.start < end && span.end > start)
        .collect();
    assert_eq!(
        covering.len(),
        1,
        "{word:?} is drawn one way: {:#?}",
        block.spans
    );
    covering[0]
}

fn format(block_text: &str, word: &str, change: PdfTextFormat) -> PdfTextFormat {
    let start = block_text.find(word).expect("the word");
    let start = block_text[..start].encode_utf16().count() as u32;
    PdfTextFormat {
        start,
        end: start + word.encode_utf16().count() as u32,
        ..change
    }
}

/// Two lines in one family: a regular one, and a bold one elsewhere on the
/// page, which makes the family's bold face a font the document has.
fn two_faces_page() -> Vec<u8> {
    let regular = fixture("titan-text.ttf");
    let bold = fixture("titan-text-bold.ttf");
    designed_page_with(
        &[&regular, &bold],
        &[
            (
                0,
                &Line {
                    text: "pay now please",
                    x: 72.0,
                    y: 700.0,
                    size: 12.0,
                    tracking: 0.0,
                    jitter: 0.0,
                },
            ),
            (
                1,
                &Line {
                    text: "TOTAL",
                    x: 72.0,
                    y: 500.0,
                    size: 12.0,
                    tracking: 0.0,
                    jitter: 0.0,
                },
            ),
        ],
        "",
        "",
    )
}

fn block_reading(document: &Document, text: &str) -> PdfTextBlock {
    document
        .pdf_text_blocks(0)
        .expect("blocks")
        .into_iter()
        .find(|block| block.text == text)
        .unwrap_or_else(|| panic!("no block reads {text:?}"))
}

#[test]
fn spans_say_how_every_word_is_drawn() {
    let document = open(&marked_word_page(697.6));
    let block = only_block(&document);
    assert_eq!(
        block.spans.first().map(|span| span.start),
        Some(0),
        "the spans cover the text from its start"
    );
    assert_eq!(
        block.spans.last().map(|span| span.end),
        Some(block.text.encode_utf16().count() as u32)
    );
    assert!(!span_over(&block, "Pay").underline);
    assert!(span_over(&block, "now").underline, "{:#?}", block.spans);
    assert!(!span_over(&block, "please").underline);

    let designed = only_block(&open(&designed_page(
        &fixture("titan-text-bold.ttf"),
        &[Line {
            text: "WORD",
            x: 100.0,
            y: 700.0,
            size: 20.0,
            tracking: 2.0,
            jitter: 0.0,
        }],
        "",
        "",
    )));
    let span = span_over(&designed, "WORD");
    assert_eq!(span.font_weight, 700);
    assert_eq!(span.font_family.as_deref(), Some("Titan Text"));
    assert!((span.letter_spacing - 2.0).abs() < 0.01);
    assert_eq!(span.font_key, designed.font_key);
}

#[test]
fn bold_is_set_in_the_documents_own_bold_face() {
    let mut document = open(&two_faces_page());
    let block = block_reading(&document, "pay now please");
    let bold_key = block_reading(&document, "TOTAL").font_key.expect("key");
    let bold = PdfTextFormat {
        bold: Some(true),
        ..PdfTextFormat::default()
    };
    document
        .replace_pdf_text_block_formatted(
            block.element_ids.clone(),
            block.text.clone(),
            vec![format(&block.text, "now", bold)],
            None,
        )
        .expect("format");
    let reopened = saved_and_reopened(&document);
    let after = block_reading(&reopened, "pay now please");
    let now = span_over(&after, "now");
    assert_eq!(now.font_key.as_deref(), Some(bold_key.as_str()), "{now:#?}");
    assert_eq!(now.font_weight, 700);
    assert_eq!(span_over(&after, "pay").font_weight, 400);
}

#[test]
fn bold_and_italic_thicken_and_slant_a_face_the_document_has_no_bold_of() {
    let mut document = open(&designed_page(
        &fixture("titan-text.ttf"),
        &[Line {
            text: "plain words here",
            x: 72.0,
            y: 700.0,
            size: 12.0,
            tracking: 0.0,
            jitter: 0.0,
        }],
        "",
        "",
    ));
    let block = only_block(&document);
    let key = block.font_key.clone();
    document
        .replace_pdf_text_block_formatted(
            block.element_ids.clone(),
            block.text.clone(),
            vec![
                format(
                    &block.text,
                    "words",
                    PdfTextFormat {
                        bold: Some(true),
                        ..PdfTextFormat::default()
                    },
                ),
                format(
                    &block.text,
                    "here",
                    PdfTextFormat {
                        italic: Some(true),
                        ..PdfTextFormat::default()
                    },
                ),
            ],
            None,
        )
        .expect("format");
    let reopened = saved_and_reopened(&document);
    let after = only_block(&reopened);
    let words = span_over(&after, "words");
    assert_eq!(words.font_key, key, "the same face, drawn heavier");
    assert!(words.font_weight >= 700, "{words:#?}");
    let here = span_over(&after, "here");
    assert_eq!(here.font_key, key);
    assert!(here.italic && here.font_weight < 600, "{here:#?}");
    assert!(!span_over(&after, "plain").italic);
}

#[test]
fn underline_and_strikethrough_can_be_put_on_and_taken_off() {
    let mut document = open(&marked_word_page(697.6));
    let block = only_block(&document);
    document
        .replace_pdf_text_block_formatted(
            block.element_ids.clone(),
            block.text.clone(),
            vec![
                // The underline comes off one word and goes on another.
                format(
                    &block.text,
                    "now",
                    PdfTextFormat {
                        underline: Some(false),
                        ..PdfTextFormat::default()
                    },
                ),
                format(
                    &block.text,
                    "Pay",
                    PdfTextFormat {
                        underline: Some(true),
                        ..PdfTextFormat::default()
                    },
                ),
                format(
                    &block.text,
                    "please",
                    PdfTextFormat {
                        strikethrough: Some(true),
                        ..PdfTextFormat::default()
                    },
                ),
            ],
            None,
        )
        .expect("format");
    let reopened = saved_and_reopened(&document);
    let after = only_block(&reopened);
    assert_eq!(after.text, "Pay now please");
    let pay = span_over(&after, "Pay");
    assert!(pay.underline && !pay.strikethrough, "{pay:#?}");
    let now = span_over(&after, "now");
    assert!(!now.underline && !now.strikethrough, "{now:#?}");
    let please = span_over(&after, "please");
    assert!(please.strikethrough && !please.underline, "{please:#?}");
    assert_eq!(thin_paths(&reopened).len(), 2);
}

#[test]
fn the_documents_font_programs_can_be_shown() {
    let document = open(&two_faces_page());
    let bold = block_reading(&document, "TOTAL");
    let program = document
        .pdf_document_font_program(bold.font_key.as_deref().expect("key"))
        .expect("a PDF")
        .expect("a TrueType program");
    assert_eq!(program.bytes, fixture("titan-text-bold.ttf"));
    assert_eq!(program.weight, 700);
    assert_eq!(program.family.as_deref(), Some("Titan Text"));
    assert!(document
        .pdf_document_font_program("999 0 R")
        .expect("a PDF")
        .is_none());
}

// --------------------------------------------------------- changing the type
//
// Everything above is about a rewrite *keeping* how text is drawn. These are
// about changing it: the face, the size, the colour, the spacing, the lean of
// a line: the controls an editor puts in front of someone typing.

/// A page of three plain words in the document's own font, and the block they
/// make.
fn three_words() -> Vec<u8> {
    designed_page(
        &fixture("titan-text.ttf"),
        &[Line {
            text: "plain words here",
            x: 72.0,
            y: 700.0,
            size: 12.0,
            tracking: 0.0,
            jitter: 0.0,
        }],
        "",
        "",
    )
}

/// A two-line paragraph in the standard face: a block with a pitch and an
/// alignment of its own to change.
fn two_line_paragraph() -> Vec<u8> {
    let lines = [
        "The quick brown fox jumps over the lazy dog and then",
        "lies down again beside the warm wall of the garden.",
    ];
    let mut content = String::from(
        "BT
/F1 12 Tf
72 700 Td
",
    );
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            content.push_str(
                "0 -14 Td
",
            );
        }
        content.push_str(&format!(
            "({line}) Tj
"
        ));
    }
    content.push_str(
        "ET
",
    );
    plain_page(&content, "", &[])
}

/// Rewrite the only block of `document` with its own text and `formats`.
fn reformat(document: &mut Document, formats: Vec<PdfTextFormat>) -> Document {
    let block = only_block(document);
    document
        .replace_pdf_text_block_formatted(
            block.element_ids.clone(),
            block.text.clone(),
            formats,
            None,
        )
        .expect("format");
    saved_and_reopened(document)
}

/// Rewrite the only block of `document` with its own text and `layout`.
fn relayout(document: &mut Document, layout: PdfTextLayout) -> Document {
    let block = only_block(document);
    document
        .replace_pdf_text_block_formatted(
            block.element_ids.clone(),
            block.text.clone(),
            Vec::new(),
            Some(layout),
        )
        .expect("layout");
    saved_and_reopened(document)
}

#[test]
fn a_word_can_be_set_at_a_size_of_its_own() {
    let mut document = open(&three_words());
    let block = only_block(&document);
    let was = span_over(&block, "words").font_size;
    assert!((was - 12.0).abs() < 0.01, "{was}");
    let reopened = reformat(
        &mut document,
        vec![format(
            &block.text,
            "words",
            PdfTextFormat {
                font_size: Some(24.0),
                ..PdfTextFormat::default()
            },
        )],
    );
    let after = only_block(&reopened);
    assert_eq!(after.text, "plain words here");
    let words = span_over(&after, "words");
    assert!((words.font_size - 24.0).abs() < 0.05, "{words:#?}");
    // The words either side keep the size they had, and the bigger word takes
    // more room on the line than it did.
    assert!((span_over(&after, "plain").font_size - 12.0).abs() < 0.05);
    assert!((span_over(&after, "here").font_size - 12.0).abs() < 0.05);
    assert!(
        after.bounds.width > only_block(&open(&three_words())).bounds.width + 5.0,
        "the line grew: {:#?}",
        after.bounds
    );
}

#[test]
fn a_bigger_size_pushes_the_lines_of_a_paragraph_apart() {
    // Two lines, so the block has a pitch of its own to change.
    let mut document = open(&two_line_paragraph());
    let block = only_block(&document);
    let pitch = block.line_height;
    let size = block.font_size;
    assert!((pitch - 14.0).abs() < 0.5, "{pitch}");
    let whole = PdfTextFormat {
        start: 0,
        end: block.text.encode_utf16().count() as u32,
        font_size: Some(20.0),
        ..PdfTextFormat::default()
    };
    let reopened = reformat(&mut document, vec![whole]);
    let after = only_block(&reopened);
    let grew = 20.0 / size;
    assert!(
        (after.line_height - pitch * grew).abs() < 0.5,
        "the pitch follows the type: {} from {pitch}, {grew} times bigger",
        after.line_height
    );
    // Which is only true because nothing asked for a pitch: a line height
    // given outright is the one used.
    let mut document = open(&three_words());
    let asked = relayout(
        &mut document,
        PdfTextLayout {
            line_height: Some(30.0),
            ..PdfTextLayout::default()
        },
    );
    assert!((only_block(&asked).line_height - 30.0).abs() < 0.1);
}

#[test]
fn a_word_can_be_set_in_another_family_the_document_has() {
    let mut document = open(&two_faces_page());
    let regular = block_reading(&document, "pay now please");
    let bold = block_reading(&document, "TOTAL");
    let bold_key = bold.font_key.clone().expect("key");
    // Both lines are "Titan Text", so the family is the document's own and
    // asking for bold with it lands on the document's bold program.
    let families: Vec<String> = document
        .pdf_available_fonts()
        .expect("fonts")
        .into_iter()
        .map(|choice| choice.family)
        .collect();
    assert!(
        families.iter().any(|family| family == "Titan Text"),
        "{families:?}"
    );
    document
        .replace_pdf_text_block_formatted(
            regular.element_ids.clone(),
            regular.text.clone(),
            vec![format(
                &regular.text,
                "now",
                PdfTextFormat {
                    font_family: Some("Titan Text".to_string()),
                    bold: Some(true),
                    ..PdfTextFormat::default()
                },
            )],
            None,
        )
        .expect("format");
    let reopened = saved_and_reopened(&document);
    let after = block_reading(&reopened, "pay now please");
    let now = span_over(&after, "now");
    assert_eq!(now.font_key.as_deref(), Some(bold_key.as_str()), "{now:#?}");
    assert_eq!(now.font_weight, 700);
}

#[test]
fn a_word_can_be_set_in_a_standard_face() {
    let mut document = open(&three_words());
    let block = only_block(&document);
    let own = block.font_key.clone().expect("the document's own font");
    let reopened = reformat(
        &mut document,
        vec![format(
            &block.text,
            "words",
            PdfTextFormat {
                font_family: Some("Courier".to_string()),
                ..PdfTextFormat::default()
            },
        )],
    );
    let after = only_block(&reopened);
    let words = span_over(&after, "words");
    assert!(words.monospace, "set in the fixed-pitch face: {words:#?}");
    assert_ne!(words.font_key.as_deref(), Some(own.as_str()));
    // The words either side are untouched.
    assert_eq!(
        span_over(&after, "plain").font_key.as_deref(),
        Some(own.as_str())
    );
    assert!(!span_over(&after, "here").monospace);
}

#[test]
fn a_family_nothing_answers_to_leaves_the_text_where_it_was() {
    let mut document = open(&three_words());
    let block = only_block(&document);
    let own = block.font_key.clone();
    let reopened = reformat(
        &mut document,
        vec![format(
            &block.text,
            "words",
            PdfTextFormat {
                font_family: Some("No Such Face".to_string()),
                ..PdfTextFormat::default()
            },
        )],
    );
    let after = only_block(&reopened);
    assert_eq!(after.text, "plain words here");
    assert_eq!(span_over(&after, "words").font_key, own, "left alone");
}

#[test]
fn the_font_list_names_the_documents_own_faces_before_the_standard_ones() {
    let document = open(&two_faces_page());
    let fonts = document.pdf_available_fonts().expect("fonts");
    let titan = fonts
        .iter()
        .position(|choice| choice.family == "Titan Text")
        .expect("the document's own family");
    let helvetica = fonts
        .iter()
        .position(|choice| choice.family.contains("Helvetica"))
        .expect("a standard face");
    assert!(titan < helvetica, "the document's own first: {fonts:#?}");
    // The family is named once, however many of its styles the document has,
    // and it says the document really has a bold.
    assert_eq!(
        fonts
            .iter()
            .filter(|choice| choice.family == "Titan Text")
            .count(),
        1
    );
    assert!(fonts[titan].has_bold, "{:#?}", fonts[titan]);
    assert_eq!(fonts[titan].source, PdfFontSource::Document);
    // Every standard family is offered, whatever the document embeds.
    for family in ["Helvetica", "Times", "Courier"] {
        assert!(
            fonts
                .iter()
                .any(|choice| choice.family.contains(family)
                    && choice.source == PdfFontSource::Standard),
            "{family} is missing from {fonts:#?}"
        );
    }
}

#[test]
fn a_word_can_be_recoloured_and_made_see_through() {
    let mut document = open(&three_words());
    let block = only_block(&document);
    let reopened = reformat(
        &mut document,
        vec![format(
            &block.text,
            "words",
            PdfTextFormat {
                color: Some(PdfCanvasColor {
                    red: 0.8,
                    green: 0.1,
                    blue: 0.1,
                }),
                opacity: Some(0.5),
                ..PdfTextFormat::default()
            },
        )],
    );
    let after = only_block(&reopened);
    let words = span_over(&after, "words");
    let color = words.color.expect("a colour");
    assert!(
        (color.red - 0.8).abs() < 0.02 && color.blue < 0.2,
        "{words:#?}"
    );
    assert!((words.opacity - 0.5).abs() < 0.02, "{words:#?}");
    // Its neighbours keep the page's own ink, solid.
    let plain = span_over(&after, "plain");
    assert!((plain.opacity - 1.0).abs() < 0.02, "{plain:#?}");
    assert!(
        plain.color.is_none_or(|color| color.red < 0.2),
        "{plain:#?}"
    );
}

#[test]
fn letters_can_be_set_further_apart() {
    let mut document = open(&three_words());
    let block = only_block(&document);
    let narrow = only_block(&open(&three_words())).bounds.width;
    let reopened = reformat(
        &mut document,
        vec![PdfTextFormat {
            start: 0,
            end: block.text.encode_utf16().count() as u32,
            letter_spacing: Some(2.0),
            ..PdfTextFormat::default()
        }],
    );
    let after = only_block(&reopened);
    let words = span_over(&after, "words");
    assert!((words.letter_spacing - 2.0).abs() < 0.05, "{words:#?}");
    // Tracking is not only recorded: the line it is set on really is wider,
    // by about a letter's worth for each of its sixteen characters.
    assert!(
        after.bounds.width > narrow + 20.0,
        "{} from {narrow}",
        after.bounds.width
    );
}

#[test]
fn a_word_can_be_condensed_and_raised() {
    let mut document = open(&three_words());
    let block = only_block(&document);
    let reopened = reformat(
        &mut document,
        vec![
            format(
                &block.text,
                "words",
                PdfTextFormat {
                    horizontal_scale: Some(0.6),
                    ..PdfTextFormat::default()
                },
            ),
            // A superscript: raised, and set smaller, which is what the two
            // controls together are for.
            format(
                &block.text,
                "here",
                PdfTextFormat {
                    rise: Some(4.0),
                    font_size: Some(7.0),
                    ..PdfTextFormat::default()
                },
            ),
        ],
    );
    let after = only_block(&reopened);
    let words = span_over(&after, "words");
    assert!((words.horizontal_scale - 0.6).abs() < 0.05, "{words:#?}");
    let here = span_over(&after, "here");
    assert!(here.rise > 3.0, "{here:#?}");
    assert!((here.font_size - 7.0).abs() < 0.1, "{here:#?}");
    assert!(span_over(&after, "plain").rise.abs() < 0.5);
}

#[test]
fn a_word_can_be_outlined_and_the_outline_taken_off_again() {
    let mut document = open(&three_words());
    let block = only_block(&document);
    let outlined = reformat(
        &mut document,
        vec![format(
            &block.text,
            "words",
            PdfTextFormat {
                outline_width: Some(0.5),
                outline_color: Some(PdfCanvasColor {
                    red: 0.0,
                    green: 0.4,
                    blue: 0.9,
                }),
                ..PdfTextFormat::default()
            },
        )],
    );
    let after = only_block(&outlined);
    let words = span_over(&after, "words");
    let stroke = words.outline_color.expect("an outline");
    assert!(stroke.blue > 0.7 && stroke.red < 0.2, "{words:#?}");
    assert!((words.outline_width - 0.5).abs() < 0.05, "{words:#?}");
    assert!(words.filled, "outlined text is still filled: {words:#?}");
    assert!(span_over(&after, "plain").outline_color.is_none());

    let mut document = outlined;
    let block = only_block(&document);
    let plain = reformat(
        &mut document,
        vec![format(
            &block.text,
            "words",
            PdfTextFormat {
                outline_width: Some(0.0),
                ..PdfTextFormat::default()
            },
        )],
    );
    let bare = only_block(&plain);
    let words = span_over(&bare, "words");
    assert!(words.outline_color.is_none(), "{words:#?}");
    assert!(words.filled, "{words:#?}");
}

#[test]
fn a_paragraph_can_be_realigned_and_indented() {
    let mut document = open(&two_line_paragraph());
    assert_eq!(only_block(&document).alignment, PdfTextAlignment::Left);
    let centred = relayout(
        &mut document,
        PdfTextLayout {
            alignment: Some(PdfTextAlignment::Center),
            ..PdfTextLayout::default()
        },
    );
    let after = only_block(&centred);
    assert_eq!(after.alignment, PdfTextAlignment::Center);
    assert_eq!(after.lines.len(), 2, "still two lines: {:#?}", after.text);
    // Centred means the two lines share a centre rather than a left edge.
    let centre = |line: &one_pdf::codec::pdf::blocks::PdfTextBlockLine| {
        line.bounds.left + line.bounds.width / 2.0
    };
    assert!(
        (centre(&after.lines[0]) - centre(&after.lines[1])).abs() < 1.0,
        "{:#?}",
        after.lines
    );

    let mut document = open(&three_words());
    let indented = relayout(
        &mut document,
        PdfTextLayout {
            first_line_indent: Some(18.0),
            ..PdfTextLayout::default()
        },
    );
    let after = only_block(&indented);
    assert!(
        (after.first_line_indent - 18.0).abs() < 1.0,
        "{:#?}",
        after.first_line_indent
    );
}

#[test]
fn formatting_a_paragraph_is_one_undo_step() {
    let mut document = open(&three_words());
    let block = only_block(&document);
    let before = span_over(&block, "words").font_size;
    document
        .replace_pdf_text_block_formatted(
            block.element_ids.clone(),
            block.text.clone(),
            vec![format(
                &block.text,
                "words",
                PdfTextFormat {
                    font_size: Some(30.0),
                    color: Some(PdfCanvasColor {
                        red: 1.0,
                        green: 0.0,
                        blue: 0.0,
                    }),
                    ..PdfTextFormat::default()
                },
            )],
            Some(PdfTextLayout {
                alignment: Some(PdfTextAlignment::Right),
                ..PdfTextLayout::default()
            }),
        )
        .expect("format");
    assert!((span_over(&only_block(&document), "words").font_size - 30.0).abs() < 0.1);
    document.undo_pdf_canvas().expect("undo");
    let back = only_block(&document);
    assert_eq!(back.text, "plain words here");
    assert!(
        (span_over(&back, "words").font_size - before).abs() < 0.1,
        "{back:#?}"
    );
    assert_eq!(back.alignment, PdfTextAlignment::Left);
}

// ---------------------------------------------------------------------------
// Tracking of a few thousandths of an em
// ---------------------------------------------------------------------------

/// Where the last letter of the page's text ends.
fn right_edge(document: &Document) -> f64 {
    text_runs(document)
        .iter()
        .map(|run| run.bounds.right())
        .fold(f64::MIN, f64::max)
}

fn tracked_line(tracking: f64, jitter: f64) -> Vec<u8> {
    designed_page(
        &fixture("titan-text.ttf"),
        &[Line {
            text: "Machine Learning professor",
            x: 100.0,
            y: 700.0,
            size: 10.0,
            tracking,
            jitter,
        }],
        "",
        "",
    )
}

/// A design tool that sets a line three thousandths of an em tight spends it
/// on every letter: over the twenty-six of this line the last word moves by
/// most of a point. That was dropped as "a producer's rounding", so every
/// retyped line of the CV it was found on came back visibly wider.
#[test]
fn a_producers_fine_tracking_survives_a_rewrite() {
    let tracking = -0.03;
    let mut document = open(&tracked_line(tracking, 0.0));
    let block = only_block(&document);
    let before = right_edge(&document);
    let span = span_over(&block, "Learning");
    assert!(
        (span.letter_spacing - tracking).abs() < 0.006,
        "an editor is told the letters are {} apart, not {tracking}",
        span.letter_spacing
    );

    retype(&mut document, &block, &block.text.clone());
    let reopened = saved_and_reopened(&document);
    let after = right_edge(&reopened);
    assert!(
        (after - before).abs() < 0.15,
        "the line ended at {before:.2} and now ends at {after:.2}"
    );
}

/// Positions rounded as they were written scatter either side of the true
/// advance. That scatter is not a spacing, and must not be read as one.
#[test]
fn positions_rounded_as_they_were_written_are_not_tracking() {
    let document = open(&tracked_line(0.0, 0.02));
    let block = only_block(&document);
    let span = span_over(&block, "Learning");
    assert!(
        span.letter_spacing.abs() < 1e-9,
        "a scatter of ±0.02 read as letters {} apart",
        span.letter_spacing
    );
}

// ---------------------------------------------------------------------------
// Letters the document's font does not have
// ---------------------------------------------------------------------------

/// A page in a font that has only plain ASCII, with a face registered that has
/// the rest: Noto Sans, with its own mark positioning.
fn ascii_page_with_marks_font(text: &str) -> Document {
    let mut document = open(&designed_page(
        &fixture("titan-text.ttf"),
        &[Line {
            text,
            x: 100.0,
            y: 700.0,
            size: 12.0,
            tracking: 0.0,
            jitter: 0.0,
        }],
        "",
        "",
    ));
    document
        .register_pdf_font(fixture("noto-sans-marks.ttf"))
        .expect("register Noto Sans");
    document
}

/// "Olúyẹdé" in a font with none of its accented letters: the standard face
/// has ú and é and not ẹ, and chosen letter by letter the word came out in
/// three faces: the document's, Helvetica and a fallback. The letters the
/// document's font lacks go to the one face that has them all.
#[test]
fn letters_the_documents_font_lacks_are_drawn_in_one_face() {
    let mut document = ascii_page_with_marks_font("Oluyede");
    let block = only_block(&document);
    retype(&mut document, &block, "Olúyẹdé");
    let reopened = saved_and_reopened(&document);
    assert_eq!(only_block(&reopened).text, "Olúyẹdé");

    let runs = text_runs(&document);
    let mut faces: Vec<String> = runs
        .iter()
        .filter(|run| run.text.as_deref().is_some_and(|text| !text.is_ascii()))
        .filter_map(|run| run.font_name.clone())
        .collect();
    faces.sort();
    faces.dedup();
    assert_eq!(
        faces,
        vec!["+NotoSans-Regular".to_string()],
        "ú, ẹ and é are drawn in {faces:?}"
    );
}

/// The grave of a Yoruba Ọ̀ sits over the capital, where the face's own
/// positioning puts it. Drawn at the pen, it sat at a small letter's height,
/// inside the top of the O, and the letter read as a plain Ọ.
#[test]
fn a_mark_over_a_capital_sits_where_the_face_puts_it() {
    let size = 12.0;
    let mut document = ascii_page_with_marks_font("Oda");
    let block = only_block(&document);
    retype(&mut document, &block, "\u{1ECC}\u{300}da");
    let saved = document.encode().expect("save");
    let reopened = open(&saved);
    let block = only_block(&reopened);
    assert_eq!(block.text, "\u{1ECC}\u{300}da");

    let runs = text_runs(&reopened);
    let letter = run_reading(&runs, "\u{1ECC}\u{300}");
    let base = block.lines[0].baseline;
    let scale = 4.0;
    let page = render_page(&saved, 0, scale as f32).expect("render");
    // Noto Sans's capitals stand 0.714 em; a grave drawn at the pen reaches
    // 0.766 em, and raised over a capital it starts above 0.78 and ends near
    // 0.94. Ink across the O's width between 0.80 and 0.92 em is the raised
    // grave, and nothing else is there.
    let (left, right) = (letter.bounds.left, letter.bounds.left + 0.781 * size);
    let ink = (0..)
        .map(|step| 0.80 + step as f64 * 0.01)
        .take_while(|height| *height <= 0.92)
        .flat_map(|height| {
            let y = base - height * size;
            (0..=20).map(move |step| (left + (right - left) * step as f64 / 20.0, y))
        })
        .filter(|(x, y)| dark(&page, *x, *y, scale))
        .count();
    assert!(
        ink > 0,
        "nothing is drawn over the capital: the grave is not raised"
    );
}

/// A page's own text and text inside a form are numbered from zero in their
/// own streams. Keyed together, a page operation that drew nothing of its own
/// took the form's text at the same place, and the form's word was on the
/// page twice.
#[test]
fn page_text_is_never_taken_for_form_text_at_the_same_place() {
    // Both streams show their text with their fourth operation.
    let form = stream(
        "/Type /XObject /Subtype /Form /BBox [0 0 612 792] \
         /Resources << /Font << /F1 5 0 R >> >>",
        b"BT /F1 12 Tf 72 600 Td (Inside) Tj ET",
    );
    let page = plain_page(
        "BT /F1 12 Tf 72 700 Td () Tj ET\nq /X1 Do Q\nBT /F1 12 Tf 72 500 Td (Outside) Tj ET",
        "/XObject << /X1 6 0 R >>",
        &[form],
    );
    let document = open(&page);
    let words: Vec<String> = text_runs(&document)
        .iter()
        .filter_map(|run| run.text.clone())
        .map(|text| text.trim().to_string())
        .collect();
    assert_eq!(
        words.iter().filter(|word| *word == "Inside").count(),
        1,
        "the form's word is on the page {} times: {words:?}",
        words.iter().filter(|word| *word == "Inside").count()
    );
    assert_eq!(
        words.iter().filter(|word| *word == "Outside").count(),
        1,
        "{words:?}"
    );
}
