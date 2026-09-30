//! Reading, filling and flattening AcroForm fields.

use one_pdf::codec::pdf::forms::{PdfFormFieldKind, PdfFormValue, PdfForms};
use one_pdf::codec::pdf::{Object, PdfDocument};
use one_pdf::codec::FormatId;
use one_pdf::core::document::Document;

fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|error| panic!("missing fixture {path}: {error}"))
}

#[test]
fn a_field_and_its_widget_geometry_are_read_separately() {
    let document = PdfDocument::parse(&fixture("titan-annotated.pdf")).expect("parse");
    let forms = PdfForms::read(&document).expect("read form");
    let field = forms.fields().first().expect("the name field");
    assert_eq!(field.name, "name");
    assert_eq!(field.kind, PdfFormFieldKind::Text);
    assert_eq!(field.value, PdfFormValue::None);
    assert_eq!(field.widgets.len(), 1);
    let widget = &field.widgets[0];
    assert_eq!(widget.page_index, 0);
    assert_eq!(widget.bounds.left, 72.0);
    assert_eq!(widget.bounds.top, 172.0);
    assert_eq!(widget.bounds.width, 228.0);
    assert_eq!(widget.bounds.height, 20.0);
}

#[test]
fn every_fillable_field_kind_and_its_options_are_exposed() {
    let document = Document::open(&fixture("titan-acroform.pdf"), FormatId::Pdf).expect("open");
    let fields = document.pdf_form_fields().expect("fields");
    assert_eq!(
        fields
            .iter()
            .map(|field| (field.name.as_str(), field.kind))
            .collect::<Vec<_>>(),
        vec![
            ("profile.name", PdfFormFieldKind::Text),
            ("accept", PdfFormFieldKind::Checkbox),
            ("colour", PdfFormFieldKind::Radio),
            ("country", PdfFormFieldKind::Dropdown),
            ("skills", PdfFormFieldKind::List),
        ]
    );
    assert_eq!(fields[0].value, PdfFormValue::Text("Ada".to_string()));
    assert_eq!(
        fields[0].default_value,
        PdfFormValue::Text("Default".to_string())
    );
    assert!(fields[0].required);
    assert_eq!(fields[1].value, PdfFormValue::Button("Yes".to_string()));
    assert_eq!(fields[1].options[0].export_value, "Yes");
    assert_eq!(
        fields[2]
            .options
            .iter()
            .map(|option| option.export_value.as_str())
            .collect::<Vec<_>>(),
        vec!["Red", "Green"]
    );
    assert_eq!(fields[2].widgets.len(), 2);
    assert_eq!(fields[3].options[0].export_value, "gb");
    assert_eq!(fields[3].options[0].label, "United Kingdom");
    assert!(fields[4].multi_select);
    assert_eq!(
        fields[4].value,
        PdfFormValue::Choice(vec!["Rust".to_string(), "PDF".to_string()])
    );
}

#[test]
fn text_buttons_dropdowns_and_lists_fill_and_reopen() {
    let original = fixture("titan-acroform.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    let ids: std::collections::HashMap<String, u32> = document
        .pdf_form_fields()
        .expect("fields")
        .iter()
        .map(|field| (field.name.clone(), field.id))
        .collect();
    document
        .set_pdf_form_text(ids["profile.name"], "Grace Hopper".to_string())
        .expect("fill text");
    document
        .set_pdf_form_checked(ids["accept"], false)
        .expect("clear checkbox");
    document
        .set_pdf_form_button_value(ids["colour"], "Green".to_string())
        .expect("choose radio");
    document
        .set_pdf_form_choices(ids["country"], vec!["us".to_string()])
        .expect("choose dropdown");
    document
        .set_pdf_form_choices(ids["skills"], vec!["Dart".to_string(), "PDF".to_string()])
        .expect("choose list values");

    let saved = document.encode().expect("save");
    assert!(
        saved.starts_with(&original),
        "form filling must be append-only"
    );
    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    let values: std::collections::HashMap<&str, &PdfFormValue> = reopened
        .pdf_form_fields()
        .expect("fields")
        .iter()
        .map(|field| (field.name.as_str(), &field.value))
        .collect();
    assert_eq!(
        values["profile.name"],
        &PdfFormValue::Text("Grace Hopper".to_string())
    );
    assert_eq!(values["accept"], &PdfFormValue::Button("Off".to_string()));
    assert_eq!(values["colour"], &PdfFormValue::Button("Green".to_string()));
    assert_eq!(
        values["country"],
        &PdfFormValue::Choice(vec!["us".to_string()])
    );
    assert_eq!(
        values["skills"],
        &PdfFormValue::Choice(vec!["Dart".to_string(), "PDF".to_string()])
    );

    let parsed = PdfDocument::parse(&saved).expect("parse");
    assert!(parsed.catalog().expect("catalog").contains("CustomCatalog"));
    let acroform = parsed
        .catalog()
        .and_then(|catalog| catalog.get("AcroForm"))
        .map(|value| parsed.resolve(value))
        .and_then(Object::as_dict)
        .expect("AcroForm");
    assert!(acroform.contains("CustomAcro"));
    assert!(parsed
        .get((10, 0))
        .and_then(Object::as_dict)
        .is_some_and(|field| field.contains("CustomField")));
    assert!(parsed
        .get((12, 0))
        .and_then(Object::as_dict)
        .is_some_and(|widget| widget.contains("CustomWidget")));
}

#[test]
fn form_changes_have_their_own_atomic_undo_and_redo() {
    let mut document = Document::open(&fixture("titan-acroform.pdf"), FormatId::Pdf).expect("open");
    let id = document.pdf_form_fields().expect("fields")[0].id;
    document
        .set_pdf_form_text(id, "Changed".to_string())
        .expect("fill");
    document.undo_pdf_form().expect("undo");
    assert_eq!(
        document.pdf_form_fields().expect("fields")[0].value,
        PdfFormValue::Text("Ada".to_string())
    );
    document.redo_pdf_form().expect("redo");
    assert_eq!(
        document.pdf_form_fields().expect("fields")[0].value,
        PdfFormValue::Text("Changed".to_string())
    );
}

#[test]
fn flattening_draws_values_removes_widgets_and_keeps_other_annotations() {
    let original = fixture("titan-acroform.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    let ids: std::collections::HashMap<String, u32> = document
        .pdf_form_fields()
        .expect("fields")
        .iter()
        .map(|field| (field.name.clone(), field.id))
        .collect();
    document
        .set_pdf_form_text(ids["profile.name"], "Flattened Name".to_string())
        .expect("fill");
    document
        .set_pdf_form_choices(ids["country"], vec!["us".to_string()])
        .expect("choose");
    document.flatten_pdf_form().expect("flatten");
    let saved = document.encode().expect("save");
    assert!(saved.starts_with(&original));

    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    assert!(reopened.pdf_form_fields().expect("fields").is_empty());
    let page = reopened.pdf_canvas_page(0).expect("page");
    assert!(page.text().contains("AcroForm fixture"));
    assert!(page.text().contains("Flattened Name"), "{}", page.text());
    assert!(page.text().contains("United States"), "{}", page.text());
    let annotation_kinds: Vec<&str> = page
        .elements
        .iter()
        .filter_map(|element| element.annotation_kind.as_deref())
        .collect();
    assert!(!annotation_kinds.contains(&"Widget"));
    assert!(annotation_kinds.contains(&"Link"));

    let parsed = PdfDocument::parse(&saved).expect("parse");
    let link = parsed.get((26, 0)).and_then(Object::as_dict).expect("link");
    assert!(link.contains("CustomLink"));
    assert!(parsed.catalog().expect("catalog").contains("CustomCatalog"));
}

#[test]
fn a_hybrid_xfa_form_is_filled_through_its_fields_and_loses_the_stale_xfa_copy() {
    // The way tax and government forms ship: AcroForm fields, and an XFA copy
    // of them. Filling the fields and keeping the XFA copy would leave readers
    // that prefer XFA showing the old answers, so saving drops the copy.
    let original = fixture("titan-xfa.pdf");
    let mut document = Document::open(&original, FormatId::Pdf).expect("open");
    assert!(document.pdf_form_has_xfa().expect("query"));
    assert_eq!(document.encode().expect("unchanged save"), original, "nothing changes until a field does");
    let id = document.pdf_form_fields().expect("fields")[0].id;
    document
        .set_pdf_form_text(id, "new".to_string())
        .expect("a hybrid form's fields can be filled");
    let saved = document.encode().expect("save");
    assert!(saved.starts_with(&original), "an incremental update");

    let reopened = Document::open(&saved, FormatId::Pdf).expect("reopen");
    assert!(!reopened.pdf_form_has_xfa().expect("query"), "the stale XFA copy is gone");
    assert_eq!(
        reopened.pdf_form_fields().expect("fields")[0].value,
        PdfFormValue::Text("new".to_string()),
        "the answer is the field's"
    );
}
