//! Stateful Word list numbering and marker layout.

use one_pdf::codec::ooxml::docx_format::{
    parse_formatted, to_render_paragraphs, FormattedParagraph,
};
use one_pdf::codec::ooxml::docx_numbering::{
    parse_numbering, resolve_numbering, NumberFormat,
};
use one_pdf::render::{layout_paragraphs, FontStack, TextStyle};

fn document(body: &str) -> Vec<u8> {
    format!(
        r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{body}</w:body></w:document>"#
    )
    .into_bytes()
}

fn paragraph(num_id: i64, level: u8, text: &str) -> String {
    format!(
        r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="{level}"/><w:numId w:val="{num_id}"/></w:numPr></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>"#
    )
}

fn definitions() -> Vec<u8> {
    br#"<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
    <w:abstractNum w:abstractNumId="7">
      <w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="upperRoman"/>
        <w:lvlText w:val="%1."/><w:suff w:val="space"/>
        <w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr>
        <w:rPr><w:b/></w:rPr>
      </w:lvl>
      <w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/>
        <w:lvlText w:val="%1.%2)"/><w:lvlRestart w:val="1"/>
        <w:pPr><w:ind w:left="1440" w:hanging="360"/></w:pPr>
      </w:lvl>
    </w:abstractNum>
    <w:num w:numId="42"><w:abstractNumId w:val="7"/>
      <w:lvlOverride w:ilvl="1"><w:startOverride w:val="3"/></w:lvlOverride>
    </w:num>
    </w:numbering>"#
        .to_vec()
}

fn resolved(body: String) -> Vec<FormattedParagraph> {
    let mut paragraphs = parse_formatted(&document(&body)).unwrap();
    let table = parse_numbering(&definitions()).unwrap();
    resolve_numbering(&mut paragraphs, &table);
    paragraphs
}

#[test]
fn parses_abstract_levels_instances_and_overrides() {
    let table = parse_numbering(&definitions()).unwrap();
    assert_eq!(table.abstracts.len(), 1);
    assert_eq!(table.instances.len(), 1);

    let first = table.level(42, 0).expect("level zero");
    assert_eq!(first.number_format, NumberFormat::UpperRoman);
    assert_eq!(first.level_text, "%1.");
    assert_eq!(first.left_indent, Some(36.0));
    assert_eq!(first.hanging_indent, Some(18.0));
    assert_eq!(first.run_format.bold, Some(true));

    let second = table.level(42, 1).expect("level one");
    assert_eq!(second.start, 3, "the instance start override was ignored");
    assert_eq!(second.number_format, NumberFormat::LowerLetter);
}

#[test]
fn resolves_multilevel_labels_and_restarts_in_body_order() {
    let paragraphs = resolved(
        [
            paragraph(42, 0, "first"),
            paragraph(42, 1, "child one"),
            paragraph(42, 1, "child two"),
            paragraph(42, 0, "second"),
            paragraph(42, 1, "restarted child"),
        ]
        .concat(),
    );
    let labels: Vec<&str> = paragraphs
        .iter()
        .map(|paragraph| {
            paragraph
                .format
                .resolved_numbering
                .as_ref()
                .expect("numbered paragraph")
                .label
                .as_str()
        })
        .collect();
    assert_eq!(labels, ["I.", "I.c)", "I.d)", "II.", "II.c)"]);
}

#[test]
fn num_id_zero_explicitly_removes_numbering() {
    let paragraphs = resolved(paragraph(0, 0, "plain"));
    assert!(paragraphs[0].format.resolved_numbering.is_none());
}

#[test]
fn a_numeric_character_reference_in_a_bullet_is_unescaped() {
    let xml = br#"<w:numbering xmlns:w="x"><w:abstractNum w:abstractNumId="1">
    <w:lvl w:ilvl="0"><w:numFmt w:val="bullet"/><w:lvlText w:val="&#8226;"/></w:lvl>
    </w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="1"/></w:num></w:numbering>"#;
    let table = parse_numbering(xml).unwrap();
    let mut paragraphs = parse_formatted(&document(&paragraph(1, 0, "item"))).unwrap();
    resolve_numbering(&mut paragraphs, &table);
    assert_eq!(
        paragraphs[0]
            .format
            .resolved_numbering
            .as_ref()
            .unwrap()
            .label,
        "•"
    );
}

#[test]
fn list_markers_render_without_entering_document_offsets() {
    let paragraphs = resolved(paragraph(42, 0, "body"));
    let rendered = to_render_paragraphs(&paragraphs, &TextStyle::default());
    let mut fonts = FontStack::with_system_fonts();
    let list = layout_paragraphs(&mut fonts, &rendered, 400.0);

    assert_eq!(list.lines[0].start, 0);
    assert_eq!(list.lines[0].end, 4, "the marker became editable text");
    assert!(list.lines[0].runs.iter().any(|run| run.generated));
    assert!(list.lines[0].runs.iter().any(|run| !run.generated));
    assert_eq!(list.caret_at_offset(0).unwrap().0 >= 35.0, true);
}

#[test]
fn malformed_numbering_is_an_error_not_a_panic() {
    assert!(parse_numbering(b"<w:numbering><w:abstractNum").is_err());
}
