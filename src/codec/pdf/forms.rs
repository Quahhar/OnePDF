//! AcroForm fields: values, widgets, and residue-safe incremental updates.
//!
//! A field is a logical value in the catalogue's `/AcroForm` tree; a widget is
//! one place that value is drawn on a page. They are frequently the same PDF
//! dictionary, but treating that as a rule loses radio groups and fields that
//! repeat on several pages. This module keeps the two identities separate.

use std::collections::{HashMap, HashSet};

use super::annot::{read_text_string, text_string};
use super::canvas::PdfCanvasBounds;
use super::document::PdfDocument;
use super::object::{write_literal_string, Dictionary, Object, ObjectId, Stream};
use super::page::{pages, Page, Rect};
use crate::core::error::{CoreError, Result};

const MAX_FIELD_DEPTH: usize = 64;
const MAX_FIELDS: usize = 100_000;
const MAX_FIELD_TEXT_UTF16: usize = 2_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfFormFieldKind {
    Text,
    Checkbox,
    Radio,
    Dropdown,
    List,
    PushButton,
    Signature,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PdfFormValue {
    None,
    Text(String),
    Choice(Vec<String>),
    Button(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfFormOption {
    /// The value written to `/V`.
    pub export_value: String,
    /// What a choice control displays.
    pub label: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PdfFormWidget {
    pub page_index: u32,
    pub bounds: PdfCanvasBounds,
    pub(crate) source_id: Option<ObjectId>,
    pub(crate) source_dictionary: Dictionary,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PdfFormField {
    pub id: u32,
    pub name: String,
    pub alternate_name: Option<String>,
    pub kind: PdfFormFieldKind,
    pub value: PdfFormValue,
    pub default_value: PdfFormValue,
    pub options: Vec<PdfFormOption>,
    pub read_only: bool,
    pub required: bool,
    pub no_export: bool,
    pub multiline: bool,
    pub multi_select: bool,
    pub widgets: Vec<PdfFormWidget>,
    pub(crate) source_id: Option<ObjectId>,
    pub(crate) source_dictionary: Dictionary,
}

#[derive(Debug, Clone, Default)]
pub struct PdfForms {
    fields: Vec<PdfFormField>,
    baseline: Vec<PdfFormField>,
    flatten: bool,
    baseline_has_xfa: bool,
    /// The XFA copy draws the form itself (`/NeedsRendering`): its AcroForm
    /// fields are a placeholder, not the form.
    dynamic_xfa: bool,
    undo: Vec<FormChange>,
    redo: Vec<FormChange>,
    mutation_epoch: u64,
}

#[derive(Debug, Clone)]
enum FormChange {
    Value {
        position: usize,
        before: PdfFormValue,
        after: PdfFormValue,
    },
    Flatten {
        before: bool,
        after: bool,
    },
}

#[derive(Clone, Default)]
struct InheritedField {
    field_type: Option<String>,
    flags: i64,
    value: Option<Object>,
    default_value: Option<Object>,
    options: Option<Object>,
    alternate_name: Option<String>,
}

struct ReadContext<'a> {
    document: &'a PdfDocument,
    page_by_id: HashMap<ObjectId, u32>,
    widget_pages: HashMap<ObjectId, u32>,
    visited: HashSet<ObjectId>,
    next_id: u32,
    fields: Vec<PdfFormField>,
}

impl PdfForms {
    pub fn from_bytes_with_password(bytes: &[u8], password: &str) -> Result<Self> {
        let document = PdfDocument::parse_with_password(bytes, password)?;
        Self::read(&document)
    }

    pub fn read(document: &PdfDocument) -> Result<Self> {
        let Some(acroform) = document
            .catalog()
            .and_then(|catalog| catalog.get("AcroForm"))
        else {
            return Ok(Self::default());
        };
        let acroform = document.resolve(acroform).as_dict().ok_or_else(|| {
            CoreError::Decode("the PDF catalogue's /AcroForm is not a dictionary".to_string())
        })?;
        let roots = document
            .resolve_in(acroform, "Fields")
            .and_then(Object::as_array)
            .ok_or_else(|| {
                CoreError::Decode("the PDF /AcroForm has no usable /Fields array".to_string())
            })?;

        let parsed_pages = pages(document);
        let page_by_id: HashMap<ObjectId, u32> = parsed_pages
            .iter()
            .filter_map(|page| page.id.map(|id| (id, page.index as u32)))
            .collect();
        let mut widget_pages = HashMap::new();
        for page in &parsed_pages {
            let Some(annotations) = document
                .resolve_in(&page.dict, "Annots")
                .and_then(Object::as_array)
            else {
                continue;
            };
            for annotation in annotations {
                if let Some(id) = annotation.as_reference() {
                    widget_pages.insert(id, page.index as u32);
                }
            }
        }

        let mut context = ReadContext {
            document,
            page_by_id,
            widget_pages,
            visited: HashSet::new(),
            next_id: 1,
            fields: Vec::new(),
        };
        for root in roots {
            read_field(&mut context, root, "", InheritedField::default(), 0)?;
        }
        let fields = context.fields;
        Ok(Self {
            baseline: fields.clone(),
            fields,
            flatten: false,
            baseline_has_xfa: acroform.contains("XFA"),
            dynamic_xfa: document
                .catalog()
                .and_then(|catalog| document.resolve_in(catalog, "NeedsRendering"))
                .is_some_and(|value| matches!(value, Object::Boolean(true))),
            undo: Vec::new(),
            redo: Vec::new(),
            mutation_epoch: 0,
        })
    }

    pub fn fields(&self) -> &[PdfFormField] {
        &self.fields
    }

    pub fn has_xfa(&self) -> bool {
        self.baseline_has_xfa
    }

    pub fn has_changes(&self) -> bool {
        self.flatten || self.fields != self.baseline
    }

    pub fn encode(&self, original: &[u8], password: &str) -> Result<Vec<u8>> {
        if !self.has_changes() {
            return Ok(original.to_vec());
        }
        self.require_fillable()?;
        let filled = self.encode_values(original, password)?;
        if self.flatten {
            flatten_acroform(&filled, password)
        } else {
            Ok(filled)
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn mutation_epoch(&self) -> u64 {
        self.mutation_epoch
    }

    pub fn set_text(&mut self, id: u32, value: String) -> Result<PdfFormField> {
        validate_text(&value, "text value")?;
        self.set_value(id, &[PdfFormFieldKind::Text], PdfFormValue::Text(value))
    }

    pub fn set_checked(&mut self, id: u32, checked: bool) -> Result<PdfFormField> {
        let position = self.editable_position(id, &[PdfFormFieldKind::Checkbox])?;
        let value = if checked {
            let on = self.fields[position]
                .options
                .first()
                .map(|option| option.export_value.clone())
                .ok_or_else(|| {
                    CoreError::Encode(
                        "that checkbox has no checked appearance state to select".to_string(),
                    )
                })?;
            PdfFormValue::Button(on)
        } else {
            PdfFormValue::Button("Off".to_string())
        };
        self.replace_value(position, value)
    }

    pub fn set_button_value(&mut self, id: u32, value: String) -> Result<PdfFormField> {
        validate_text(&value, "button value")?;
        let position = self.editable_position(id, &[PdfFormFieldKind::Radio])?;
        if !self.fields[position]
            .options
            .iter()
            .any(|option| option.export_value == value)
        {
            return Err(CoreError::Encode(format!(
                "{value:?} is not one of that radio field's available values"
            )));
        }
        self.replace_value(position, PdfFormValue::Button(value))
    }

    pub fn set_choices(&mut self, id: u32, values: Vec<String>) -> Result<PdfFormField> {
        for value in &values {
            validate_text(value, "choice value")?;
        }
        let position =
            self.editable_position(id, &[PdfFormFieldKind::Dropdown, PdfFormFieldKind::List])?;
        let field = &self.fields[position];
        if (field.kind == PdfFormFieldKind::Dropdown || !field.multi_select) && values.len() > 1 {
            return Err(CoreError::Encode(
                "that form control accepts only one selected value".to_string(),
            ));
        }
        for value in &values {
            if !field
                .options
                .iter()
                .any(|option| option.export_value == *value)
            {
                return Err(CoreError::Encode(format!(
                    "{value:?} is not one of that field's available choices"
                )));
            }
        }
        self.replace_value(position, PdfFormValue::Choice(values))
    }

    pub fn clear(&mut self, id: u32) -> Result<PdfFormField> {
        let position = self.editable_position(
            id,
            &[
                PdfFormFieldKind::Text,
                PdfFormFieldKind::Checkbox,
                PdfFormFieldKind::Radio,
                PdfFormFieldKind::Dropdown,
                PdfFormFieldKind::List,
            ],
        )?;
        let value = match self.fields[position].kind {
            PdfFormFieldKind::Checkbox | PdfFormFieldKind::Radio => {
                PdfFormValue::Button("Off".to_string())
            }
            PdfFormFieldKind::Dropdown | PdfFormFieldKind::List => PdfFormValue::Choice(Vec::new()),
            _ => PdfFormValue::Text(String::new()),
        };
        self.replace_value(position, value)
    }

    pub fn flatten(&mut self) -> Result<()> {
        self.require_acroform_only()?;
        if self
            .fields
            .iter()
            .any(|field| field.kind == PdfFormFieldKind::Signature)
        {
            return Err(CoreError::Encode(
                "flattening a cryptographic signature field would discard its validation semantics"
                    .to_string(),
            ));
        }
        if self.flatten {
            return Ok(());
        }
        self.undo.push(FormChange::Flatten {
            before: false,
            after: true,
        });
        self.redo.clear();
        self.flatten = true;
        self.mutation_epoch = self.mutation_epoch.saturating_add(1);
        Ok(())
    }

    pub fn undo(&mut self) -> Result<()> {
        let change = self.undo.pop().ok_or(CoreError::NothingToUndo)?;
        self.apply_change(&change, false);
        self.redo.push(change);
        self.mutation_epoch = self.mutation_epoch.saturating_add(1);
        Ok(())
    }

    pub fn redo(&mut self) -> Result<()> {
        let change = self.redo.pop().ok_or(CoreError::NothingToRedo)?;
        self.apply_change(&change, true);
        self.undo.push(change);
        self.mutation_epoch = self.mutation_epoch.saturating_add(1);
        Ok(())
    }

    fn set_value(
        &mut self,
        id: u32,
        kinds: &[PdfFormFieldKind],
        value: PdfFormValue,
    ) -> Result<PdfFormField> {
        let position = self.editable_position(id, kinds)?;
        self.replace_value(position, value)
    }

    fn editable_position(&self, id: u32, kinds: &[PdfFormFieldKind]) -> Result<usize> {
        self.require_fillable()?;
        let position =
            self.fields
                .iter()
                .position(|field| field.id == id)
                .ok_or(CoreError::OutOfBounds {
                    start: id as usize,
                    end: id as usize,
                    len: self.fields.len(),
                })?;
        let field = &self.fields[position];
        if field.read_only {
            return Err(CoreError::Encode(format!(
                "the PDF form field {:?} is read-only",
                field.name
            )));
        }
        if !kinds.contains(&field.kind) {
            return Err(CoreError::Encode(format!(
                "the PDF form field {:?} is a {:?} field, so that value cannot be assigned to it",
                field.name, field.kind
            )));
        }
        if field.source_id.is_none() {
            return Err(CoreError::Encode(
                "that form field is written directly inside the field tree and has no object Titan can replace safely"
                    .to_string(),
            ));
        }
        if field
            .widgets
            .iter()
            .any(|widget| widget.source_id.is_none())
        {
            return Err(CoreError::Encode(
                "that form field has a widget written directly in a page or field array, so its appearance cannot be replaced without rebuilding foreign structure"
                    .to_string(),
            ));
        }
        Ok(position)
    }

    fn replace_value(&mut self, position: usize, value: PdfFormValue) -> Result<PdfFormField> {
        let before = self.fields[position].value.clone();
        if before == value {
            return Ok(self.fields[position].clone());
        }
        self.fields[position].value = value.clone();
        self.undo.push(FormChange::Value {
            position,
            before,
            after: value,
        });
        self.redo.clear();
        self.mutation_epoch = self.mutation_epoch.saturating_add(1);
        Ok(self.fields[position].clone())
    }

    /// Whether the fields can be filled here.
    ///
    /// A form with an XFA copy of its fields as well (a "hybrid" form, the way
    /// tax and government forms ship) is filled through its AcroForm fields,
    /// and saving drops the XFA copy so no reader is left showing the old
    /// answers beside the new ones: what Chrome's viewer, pdf.js and pdf-lib do.
    /// A *dynamic* XFA form is different: its XML program draws the form, the
    /// AcroForm fields are a placeholder, and filling those would fill nothing
    /// anyone sees.
    fn require_fillable(&self) -> Result<()> {
        if self.dynamic_xfa {
            return Err(CoreError::Encode(
                "this is a dynamic XFA form: its fields are drawn by an XML program Titan does not run, so they cannot be filled here"
                    .to_string(),
            ));
        }
        Ok(())
    }

    fn require_acroform_only(&self) -> Result<()> {
        if self.baseline_has_xfa {
            return Err(CoreError::Encode(
                "this PDF uses XFA forms, whose parallel XML data Titan does not model; changing only the AcroForm value would leave two conflicting answers"
                    .to_string(),
            ));
        }
        Ok(())
    }

    fn apply_change(&mut self, change: &FormChange, forward: bool) {
        match change {
            FormChange::Value {
                position,
                before,
                after,
            } => {
                self.fields[*position].value = if forward { after } else { before }.clone();
            }
            FormChange::Flatten { before, after } => {
                self.flatten = if forward { *after } else { *before };
            }
        }
    }

    fn encode_values(&self, original: &[u8], password: &str) -> Result<Vec<u8>> {
        let document = PdfDocument::parse_with_password(original, password)?;
        super::edit::ensure_incremental_source(&document)?;
        let mut replacements: HashMap<ObjectId, Dictionary> = HashMap::new();
        let mut additions: Vec<(ObjectId, Object)> = Vec::new();
        let mut next = document.max_object_number().checked_add(1).ok_or_else(|| {
            CoreError::Encode("the PDF has no object numbers left for form appearances".to_string())
        })?;
        let mut needs_appearances = false;

        for (baseline, current) in self.baseline.iter().zip(&self.fields) {
            if baseline.value == current.value {
                continue;
            }
            let field_id = current.source_id.ok_or_else(|| {
                CoreError::Encode(
                    "that form field has no object Titan can replace safely".to_string(),
                )
            })?;
            let field_dictionary = replacements
                .entry(field_id)
                .or_insert_with(|| current.source_dictionary.clone());
            write_field_value(field_dictionary, current)?;

            for widget in &current.widgets {
                let widget_id = widget.source_id.ok_or_else(|| {
                    CoreError::Encode(
                        "that form field's widget has no object Titan can replace safely"
                            .to_string(),
                    )
                })?;
                let dictionary = replacements
                    .entry(widget_id)
                    .or_insert_with(|| widget.source_dictionary.clone());
                match current.kind {
                    PdfFormFieldKind::Checkbox | PdfFormFieldKind::Radio => {
                        let selected = match &current.value {
                            PdfFormValue::Button(value) => value.as_str(),
                            _ => "Off",
                        };
                        let on_this_widget = button_states(&document, widget)
                            .iter()
                            .any(|state| state == selected);
                        dictionary.set(
                            "AS",
                            Object::Name(if on_this_widget { selected } else { "Off" }.to_string()),
                        );
                    }
                    PdfFormFieldKind::Text
                    | PdfFormFieldKind::Dropdown
                    | PdfFormFieldKind::List => {
                        let display = display_value(current);
                        if let Some((width, height)) = widget_size(&document, widget) {
                            if let Some(appearance) = text_appearance(&display, width, height) {
                                let appearance_id = take_object_id(&mut next)?;
                                additions.push((appearance_id, Object::Stream(appearance)));
                                let mut ap = Dictionary::new();
                                ap.set("N", Object::Reference(appearance_id));
                                dictionary.set("AP", Object::Dictionary(ap));
                            } else {
                                // The value itself is a Unicode PDF text string
                                // and is not lost. Removing the stale picture is
                                // more honest than continuing to display the old
                                // answer; `/NeedAppearances` asks a capable
                                // reader to rebuild it from its own form fonts.
                                dictionary.remove("AP");
                                needs_appearances = true;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        if replacements.is_empty() && additions.is_empty() {
            return Ok(original.to_vec());
        }
        if needs_appearances {
            write_need_appearances(&document, &mut replacements, true)?;
        }
        if self.baseline_has_xfa {
            // The answers are the AcroForm's now: an XFA copy left beside them
            // would show readers that prefer it the old ones.
            edit_acroform(&document, &mut replacements, |acroform| acroform.remove("XFA"))?;
        }
        let mut objects: Vec<(ObjectId, Object)> = replacements
            .into_iter()
            .map(|(id, dictionary)| (id, Object::Dictionary(dictionary)))
            .collect();
        objects.append(&mut additions);
        objects.sort_by_key(|(id, _)| *id);
        super::edit::append_objects(&document, original, objects)
    }
}

fn read_field(
    context: &mut ReadContext<'_>,
    object: &Object,
    parent_name: &str,
    inherited: InheritedField,
    depth: usize,
) -> Result<()> {
    if depth > MAX_FIELD_DEPTH {
        return Err(CoreError::Decode(
            "the PDF form field tree is deeper than Titan can safely traverse".to_string(),
        ));
    }
    if context.fields.len() >= MAX_FIELDS {
        return Err(CoreError::Decode(format!(
            "the PDF contains more than {MAX_FIELDS} form fields"
        )));
    }
    let source_id = object.as_reference();
    if let Some(id) = source_id {
        if !context.visited.insert(id) {
            return Err(CoreError::Decode(
                "the PDF form field tree contains a cycle".to_string(),
            ));
        }
    }
    let dictionary = context.document.resolve(object).as_dict().ok_or_else(|| {
        CoreError::Decode("an entry in the PDF form field tree is not a dictionary".to_string())
    })?;
    let inherited = inherit(context.document, dictionary, inherited);
    let partial_name = dictionary
        .get("T")
        .and_then(Object::as_bytes)
        .and_then(read_text_string)
        .unwrap_or_default();
    let name = match (parent_name.is_empty(), partial_name.is_empty()) {
        (_, true) => parent_name.to_string(),
        (true, false) => partial_name,
        (false, false) => format!("{parent_name}.{partial_name}"),
    };

    let kids = context
        .document
        .resolve_in(dictionary, "Kids")
        .and_then(Object::as_array)
        .unwrap_or(&[]);
    let widget_kids = kids.iter().all(|kid| {
        context
            .document
            .resolve(kid)
            .as_dict()
            .is_some_and(is_widget)
    });
    if !kids.is_empty() && !widget_kids {
        for kid in kids {
            read_field(context, kid, &name, inherited.clone(), depth + 1)?;
        }
        return Ok(());
    }

    let kind = field_kind(inherited.field_type.as_deref(), inherited.flags);
    let widgets: Vec<PdfFormWidget> = if is_widget(dictionary) {
        read_widget(context, object, dictionary)
            .into_iter()
            .collect()
    } else {
        kids.iter()
            .filter_map(|kid| {
                let dictionary = context.document.resolve(kid).as_dict()?;
                read_widget(context, kid, dictionary)
            })
            .collect()
    };
    let id = context.next_id;
    context.next_id = context.next_id.checked_add(1).ok_or_else(|| {
        CoreError::Decode("the PDF contains too many form fields to identify".to_string())
    })?;
    let options = match kind {
        PdfFormFieldKind::Checkbox | PdfFormFieldKind::Radio => {
            button_options(context.document, &widgets)
        }
        _ => read_options(context.document, inherited.options.as_ref()),
    };
    context.fields.push(PdfFormField {
        id,
        name,
        alternate_name: inherited.alternate_name.clone(),
        kind,
        value: read_value(context.document, inherited.value.as_ref(), kind),
        default_value: read_value(context.document, inherited.default_value.as_ref(), kind),
        options,
        read_only: inherited.flags & 1 != 0,
        required: inherited.flags & 2 != 0,
        no_export: inherited.flags & 4 != 0,
        multiline: inherited.flags & (1 << 12) != 0,
        multi_select: inherited.flags & (1 << 21) != 0,
        widgets,
        source_id,
        source_dictionary: dictionary.clone(),
    });
    Ok(())
}

fn inherit(
    document: &PdfDocument,
    dictionary: &Dictionary,
    mut inherited: InheritedField,
) -> InheritedField {
    if let Some(value) = document
        .resolve_in(dictionary, "FT")
        .and_then(Object::as_name)
    {
        inherited.field_type = Some(value.to_string());
    }
    if let Some(value) = document
        .resolve_in(dictionary, "Ff")
        .and_then(Object::as_i64)
    {
        inherited.flags = value;
    }
    if let Some(value) = dictionary.get("V") {
        inherited.value = Some(value.clone());
    }
    if let Some(value) = dictionary.get("DV") {
        inherited.default_value = Some(value.clone());
    }
    if let Some(value) = dictionary.get("Opt") {
        inherited.options = Some(value.clone());
    }
    if let Some(value) = dictionary
        .get("TU")
        .and_then(Object::as_bytes)
        .and_then(read_text_string)
    {
        inherited.alternate_name = Some(value);
    }
    inherited
}

fn is_widget(dictionary: &Dictionary) -> bool {
    dictionary.get("Subtype").and_then(Object::as_name) == Some("Widget")
}

fn field_kind(field_type: Option<&str>, flags: i64) -> PdfFormFieldKind {
    match field_type {
        Some("Tx") => PdfFormFieldKind::Text,
        Some("Ch") if flags & (1 << 17) != 0 => PdfFormFieldKind::Dropdown,
        Some("Ch") => PdfFormFieldKind::List,
        Some("Btn") if flags & (1 << 16) != 0 => PdfFormFieldKind::PushButton,
        Some("Btn") if flags & (1 << 15) != 0 => PdfFormFieldKind::Radio,
        Some("Btn") => PdfFormFieldKind::Checkbox,
        Some("Sig") => PdfFormFieldKind::Signature,
        _ => PdfFormFieldKind::Unknown,
    }
}

fn read_widget(
    context: &ReadContext<'_>,
    object: &Object,
    dictionary: &Dictionary,
) -> Option<PdfFormWidget> {
    let source_id = object.as_reference();
    let page_index = dictionary
        .get("P")
        .and_then(Object::as_reference)
        .and_then(|id| context.page_by_id.get(&id).copied())
        .or_else(|| source_id.and_then(|id| context.widget_pages.get(&id).copied()))?;
    let page = pages(context.document)
        .into_iter()
        .find(|page| page.index as u32 == page_index)?;
    let rect = dictionary
        .get("Rect")
        .and_then(|value| rect_from_object(context.document, value))?;
    let bounds = user_rect_to_display(&page, rect)?;
    Some(PdfFormWidget {
        page_index,
        bounds,
        source_id,
        source_dictionary: dictionary.clone(),
    })
}

fn read_value(
    document: &PdfDocument,
    value: Option<&Object>,
    kind: PdfFormFieldKind,
) -> PdfFormValue {
    let Some(value) = value.map(|value| document.resolve(value)) else {
        return PdfFormValue::None;
    };
    let one = |value: &Object| match value {
        Object::String(bytes, _) => read_text_string(bytes),
        Object::Name(name) => Some(name.clone()),
        _ => None,
    };
    match kind {
        PdfFormFieldKind::Checkbox | PdfFormFieldKind::Radio => one(value)
            .map(PdfFormValue::Button)
            .unwrap_or(PdfFormValue::None),
        PdfFormFieldKind::Dropdown | PdfFormFieldKind::List => match value {
            Object::Array(values) => {
                PdfFormValue::Choice(values.iter().filter_map(one).collect::<Vec<_>>())
            }
            _ => one(value)
                .map(|value| PdfFormValue::Choice(vec![value]))
                .unwrap_or(PdfFormValue::None),
        },
        _ => one(value)
            .map(PdfFormValue::Text)
            .unwrap_or(PdfFormValue::None),
    }
}

fn read_options(document: &PdfDocument, value: Option<&Object>) -> Vec<PdfFormOption> {
    let Some(options) = value
        .map(|value| document.resolve(value))
        .and_then(Object::as_array)
    else {
        return Vec::new();
    };
    options
        .iter()
        .filter_map(|option| match document.resolve(option) {
            Object::String(bytes, _) => read_text_string(bytes).map(|value| PdfFormOption {
                export_value: value.clone(),
                label: value,
            }),
            Object::Array(pair) if !pair.is_empty() => {
                let export = pair
                    .first()
                    .and_then(Object::as_bytes)
                    .and_then(read_text_string)?;
                let label = pair
                    .get(1)
                    .and_then(Object::as_bytes)
                    .and_then(read_text_string)
                    .unwrap_or_else(|| export.clone());
                Some(PdfFormOption {
                    export_value: export,
                    label,
                })
            }
            _ => None,
        })
        .collect()
}

fn button_options(document: &PdfDocument, widgets: &[PdfFormWidget]) -> Vec<PdfFormOption> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for widget in widgets {
        let Some(normal) = widget
            .source_dictionary
            .get("AP")
            .map(|value| document.resolve(value))
            .and_then(Object::as_dict)
            .and_then(|appearances| appearances.get("N"))
            .map(|value| document.resolve(value))
            .and_then(Object::as_dict)
        else {
            continue;
        };
        for (name, _) in normal.iter() {
            if name != "Off" && seen.insert(name.to_string()) {
                out.push(PdfFormOption {
                    export_value: name.to_string(),
                    label: name.to_string(),
                });
            }
        }
    }
    out
}

fn rect_from_object(document: &PdfDocument, object: &Object) -> Option<Rect> {
    let values = document.resolve(object).as_array()?;
    if values.len() < 4 {
        return None;
    }
    let numbers: Vec<f64> = values
        .iter()
        .take(4)
        .map(|value| document.resolve(value).as_f64())
        .collect::<Option<_>>()?;
    Some(Rect {
        x0: numbers[0].min(numbers[2]),
        y0: numbers[1].min(numbers[3]),
        x1: numbers[0].max(numbers[2]),
        y1: numbers[1].max(numbers[3]),
    })
}

fn user_rect_to_display(page: &Page, rect: Rect) -> Option<PdfCanvasBounds> {
    let points = [
        user_point(page, rect.x0, rect.y0),
        user_point(page, rect.x1, rect.y0),
        user_point(page, rect.x1, rect.y1),
        user_point(page, rect.x0, rect.y1),
    ];
    PdfCanvasBounds::from_points(&points)
}

fn user_point(page: &Page, x: f64, y: f64) -> super::canvas::PdfCanvasPoint {
    let horizontal = (x - page.crop_box.x0) * page.user_unit;
    let vertical = (page.crop_box.y1 - y) * page.user_unit;
    let crop_width = page.crop_box.width() * page.user_unit;
    let crop_height = page.crop_box.height() * page.user_unit;
    match page.rotate.rem_euclid(360) {
        90 => super::canvas::PdfCanvasPoint {
            x: crop_height - vertical,
            y: horizontal,
        },
        180 => super::canvas::PdfCanvasPoint {
            x: crop_width - horizontal,
            y: crop_height - vertical,
        },
        270 => super::canvas::PdfCanvasPoint {
            x: vertical,
            y: crop_width - horizontal,
        },
        _ => super::canvas::PdfCanvasPoint {
            x: horizontal,
            y: vertical,
        },
    }
}

fn validate_text(value: &str, what: &str) -> Result<()> {
    if value.encode_utf16().count() > MAX_FIELD_TEXT_UTF16 || value.contains('\0') {
        return Err(CoreError::Encode(format!(
            "a PDF form {what} must contain at most {MAX_FIELD_TEXT_UTF16} UTF-16 code units and no null character"
        )));
    }
    Ok(())
}

fn value_object(value: &str) -> Object {
    text_string(value)
}

fn write_field_value(dictionary: &mut Dictionary, field: &PdfFormField) -> Result<()> {
    match &field.value {
        PdfFormValue::None => dictionary.remove("V"),
        PdfFormValue::Text(value) => dictionary.set("V", value_object(value)),
        PdfFormValue::Button(value) => {
            dictionary.set("V", Object::Name(value.clone()));
        }
        PdfFormValue::Choice(values) => {
            if values.len() <= 1 {
                dictionary.set(
                    "V",
                    value_object(values.first().map(String::as_str).unwrap_or("")),
                );
            } else {
                dictionary.set(
                    "V",
                    Object::Array(values.iter().map(|value| value_object(value)).collect()),
                );
            }
            let indices: Vec<Object> = field
                .options
                .iter()
                .enumerate()
                .filter(|(_, option)| values.contains(&option.export_value))
                .map(|(index, _)| Object::Integer(index as i64))
                .collect();
            if indices.is_empty() {
                dictionary.remove("I");
            } else {
                dictionary.set("I", Object::Array(indices));
            }
        }
    }
    Ok(())
}

fn display_value(field: &PdfFormField) -> String {
    match &field.value {
        PdfFormValue::None => String::new(),
        PdfFormValue::Text(value) | PdfFormValue::Button(value) => value.clone(),
        PdfFormValue::Choice(values) => values
            .iter()
            .map(|value| {
                field
                    .options
                    .iter()
                    .find(|option| option.export_value == *value)
                    .map(|option| option.label.as_str())
                    .unwrap_or(value)
            })
            .collect::<Vec<_>>()
            .join(", "),
    }
}

fn button_states(document: &PdfDocument, widget: &PdfFormWidget) -> Vec<String> {
    widget
        .source_dictionary
        .get("AP")
        .map(|value| document.resolve(value))
        .and_then(Object::as_dict)
        .and_then(|appearances| appearances.get("N"))
        .map(|value| document.resolve(value))
        .and_then(Object::as_dict)
        .map(|states| {
            states
                .iter()
                .filter(|(name, _)| *name != "Off")
                .map(|(name, _)| name.to_string())
                .collect()
        })
        .unwrap_or_default()
}

fn widget_size(document: &PdfDocument, widget: &PdfFormWidget) -> Option<(f64, f64)> {
    let rect = widget
        .source_dictionary
        .get("Rect")
        .and_then(|value| rect_from_object(document, value))?;
    Some((rect.width(), rect.height()))
}

fn text_appearance(text: &str, width: f64, height: f64) -> Option<Stream> {
    if !width.is_finite()
        || !height.is_finite()
        || width <= 0.0
        || height <= 0.0
        || !text
            .chars()
            .all(|character| matches!(character, ' '..='~' | '\n' | '\r' | '\t'))
    {
        return None;
    }
    let mut font = Dictionary::new();
    font.set("Type", Object::Name("Font".to_string()));
    font.set("Subtype", Object::Name("Type1".to_string()));
    font.set("BaseFont", Object::Name("Helvetica".to_string()));
    font.set("Encoding", Object::Name("WinAnsiEncoding".to_string()));
    let mut fonts = Dictionary::new();
    fonts.set("Helv", Object::Dictionary(font));
    let mut resources = Dictionary::new();
    resources.set("Font", Object::Dictionary(fonts));

    let font_size = 10.0f64.min((height - 4.0).max(1.0));
    let mut raw = format!(
        "q 0 0 {} {} re W n BT /Helv {} Tf 0 g\n",
        pdf_number(width),
        pdf_number(height),
        pdf_number(font_size)
    )
    .into_bytes();
    let mut y = (height - font_size - 2.0).max(1.0);
    for line in text.replace('\r', "").split('\n') {
        raw.extend_from_slice(format!("1 0 0 1 2 {} Tm ", pdf_number(y)).as_bytes());
        write_literal_string(line.as_bytes(), &mut raw);
        raw.extend_from_slice(b" Tj\n");
        y -= font_size * 1.2;
        if y < -font_size {
            break;
        }
    }
    raw.extend_from_slice(b"ET Q\n");
    let mut dictionary = Dictionary::new();
    dictionary.set("Type", Object::Name("XObject".to_string()));
    dictionary.set("Subtype", Object::Name("Form".to_string()));
    dictionary.set("FormType", Object::Integer(1));
    dictionary.set(
        "BBox",
        Object::Array(vec![
            Object::Integer(0),
            Object::Integer(0),
            Object::Real(width),
            Object::Real(height),
        ]),
    );
    dictionary.set("Resources", Object::Dictionary(resources));
    dictionary.set("Length", Object::Integer(raw.len() as i64));
    Some(Stream {
        dict: dictionary,
        raw,
    })
}

fn write_need_appearances(
    document: &PdfDocument,
    replacements: &mut HashMap<ObjectId, Dictionary>,
    value: bool,
) -> Result<()> {
    edit_acroform(document, replacements, |acroform| {
        acroform.set("NeedAppearances", Object::Boolean(value));
    })
}

/// Change the catalogue's `/AcroForm` dictionary, wherever it is held.
fn edit_acroform(
    document: &PdfDocument,
    replacements: &mut HashMap<ObjectId, Dictionary>,
    change: impl FnOnce(&mut Dictionary),
) -> Result<()> {
    let catalog_id = document
        .trailer
        .get("Root")
        .and_then(Object::as_reference)
        .ok_or_else(|| CoreError::Encode("the PDF catalogue is not an object".to_string()))?;
    let catalog = document
        .catalog()
        .cloned()
        .ok_or_else(|| CoreError::Encode("the PDF has no catalogue".to_string()))?;
    let acroform = catalog.get("AcroForm").ok_or_else(|| {
        CoreError::Encode("the PDF no longer has the AcroForm that was opened".to_string())
    })?;
    if let Some(acroform_id) = acroform.as_reference() {
        let source = document
            .resolve(acroform)
            .as_dict()
            .cloned()
            .ok_or_else(|| {
                CoreError::Encode("the PDF /AcroForm is not a dictionary".to_string())
            })?;
        change(replacements.entry(acroform_id).or_insert(source));
    } else {
        // Held in the catalogue itself: changed there, on top of any change
        // already made to it in this update.
        let catalog = replacements.entry(catalog_id).or_insert(catalog);
        let mut acroform = catalog
            .get("AcroForm")
            .map(|value| document.resolve(value))
            .and_then(Object::as_dict)
            .cloned()
            .ok_or_else(|| {
                CoreError::Encode("the PDF /AcroForm is not a dictionary".to_string())
            })?;
        change(&mut acroform);
        catalog.set("AcroForm", Object::Dictionary(acroform));
    }
    Ok(())
}

fn take_object_id(next: &mut u32) -> Result<ObjectId> {
    let id = *next;
    *next = next.checked_add(1).ok_or_else(|| {
        CoreError::Encode("the PDF has no object numbers left for this edit".to_string())
    })?;
    Ok((id, 0))
}

fn pdf_number(value: f64) -> String {
    let mut value = format!("{value:.8}");
    while value.ends_with('0') {
        value.pop();
    }
    if value.ends_with('.') {
        value.pop();
    }
    if value == "-0" {
        "0".to_string()
    } else {
        value
    }
}

fn flatten_acroform(original: &[u8], password: &str) -> Result<Vec<u8>> {
    let document = PdfDocument::parse_with_password(original, password)?;
    super::edit::ensure_incremental_source(&document)?;
    let forms = PdfForms::read(&document)?;
    if forms.has_xfa() {
        return Err(CoreError::Encode(
            "this PDF uses XFA forms, whose parallel XML data cannot be flattened without losing form semantics"
                .to_string(),
        ));
    }
    let widget_ids: HashSet<ObjectId> = forms
        .fields
        .iter()
        .flat_map(|field| &field.widgets)
        .filter_map(|widget| widget.source_id)
        .collect();
    let direct_widgets: Vec<Dictionary> = forms
        .fields
        .iter()
        .flat_map(|field| &field.widgets)
        .filter(|widget| widget.source_id.is_none())
        .map(|widget| widget.source_dictionary.clone())
        .collect();

    let mut next = document.max_object_number().checked_add(1).ok_or_else(|| {
        CoreError::Encode(
            "the PDF has no object numbers left for flattened form content".to_string(),
        )
    })?;
    let mut replacements: HashMap<ObjectId, Dictionary> = HashMap::new();
    let mut additions: Vec<(ObjectId, Object)> = Vec::new();

    for page in pages(&document) {
        let widgets: Vec<&PdfFormWidget> = forms
            .fields
            .iter()
            .flat_map(|field| &field.widgets)
            .filter(|widget| widget.page_index == page.index as u32)
            .collect();
        if widgets.is_empty() {
            continue;
        }
        if let Some(reason) = super::edit::page_content_refusal(&page) {
            return Err(CoreError::Encode(reason));
        }
        let page_id = page.id.ok_or_else(|| {
            CoreError::Encode(
                "that form widget is on a page with no object Titan can replace".to_string(),
            )
        })?;
        let mut page_dictionary = page.dict.clone();
        remove_form_widgets(
            &document,
            &mut page_dictionary,
            &widget_ids,
            &direct_widgets,
        );
        let mut resources = page.resources.clone();
        let mut xobjects = resources
            .get("XObject")
            .map(|value| document.resolve(value))
            .and_then(Object::as_dict)
            .cloned()
            .unwrap_or_default();
        let mut overlay = Vec::new();

        for (index, widget) in widgets.into_iter().enumerate() {
            let (appearance_reference, appearance) = normal_appearance(&document, widget)?;
            let appearance_id = match appearance_reference {
                Some(id) => id,
                None => {
                    let id = take_object_id(&mut next)?;
                    additions.push((id, appearance.clone()));
                    id
                }
            };
            let stream = document.resolve(&appearance).as_stream().ok_or_else(|| {
                CoreError::Encode(
                    "a form widget's normal appearance is not a drawable stream".to_string(),
                )
            })?;
            let rect = widget
                .source_dictionary
                .get("Rect")
                .and_then(|value| rect_from_object(&document, value))
                .ok_or_else(|| {
                    CoreError::Encode(
                        "a form widget has no usable rectangle to flatten".to_string(),
                    )
                })?;
            let placement = appearance_placement(&document, stream, rect)?;
            let resource = unique_xobject_name(&xobjects, index);
            xobjects.set(resource.clone(), Object::Reference(appearance_id));
            overlay.extend_from_slice(b"q\n");
            overlay.extend_from_slice(
                format!(
                    "{} {} {} {} {} {} cm\n/{} Do\nQ\n",
                    pdf_number(placement[0]),
                    pdf_number(placement[1]),
                    pdf_number(placement[2]),
                    pdf_number(placement[3]),
                    pdf_number(placement[4]),
                    pdf_number(placement[5]),
                    resource
                )
                .as_bytes(),
            );
        }
        resources.set("XObject", Object::Dictionary(xobjects));
        page_dictionary.set("Resources", Object::Dictionary(resources));
        let overlay_id = take_object_id(&mut next)?;
        let mut overlay_dictionary = Dictionary::new();
        overlay_dictionary.set("Length", Object::Integer(overlay.len() as i64));
        additions.push((
            overlay_id,
            Object::Stream(Stream {
                dict: overlay_dictionary,
                raw: overlay,
            }),
        ));
        append_page_content(&document, &mut page_dictionary, overlay_id);
        super::edit::update_page_for_new_content(&mut page_dictionary);
        replacements.insert(page_id, page_dictionary);
    }

    clear_acroform_fields(&document, &mut replacements)?;
    let mut objects: Vec<(ObjectId, Object)> = replacements
        .into_iter()
        .map(|(id, dictionary)| (id, Object::Dictionary(dictionary)))
        .collect();
    objects.append(&mut additions);
    objects.sort_by_key(|(id, _)| *id);
    super::edit::append_objects(&document, original, objects)
}

fn normal_appearance(
    document: &PdfDocument,
    widget: &PdfFormWidget,
) -> Result<(Option<ObjectId>, Object)> {
    let normal = widget
        .source_dictionary
        .get("AP")
        .map(|value| document.resolve(value))
        .and_then(Object::as_dict)
        .and_then(|appearances| appearances.get("N"))
        .ok_or_else(|| {
            CoreError::Encode(
                "a form widget has no normal appearance, so flattening it would make its value disappear"
                    .to_string(),
            )
        })?;
    if document.resolve(normal).as_stream().is_some() {
        return Ok((normal.as_reference(), normal.clone()));
    }
    let states = document.resolve(normal).as_dict().ok_or_else(|| {
        CoreError::Encode(
            "a form widget's /AP /N is neither a stream nor state dictionary".to_string(),
        )
    })?;
    let selected = widget
        .source_dictionary
        .get("AS")
        .and_then(Object::as_name)
        .unwrap_or("Off");
    let appearance = states
        .get(selected)
        .or_else(|| states.get("Off"))
        .ok_or_else(|| {
            CoreError::Encode(format!(
                "a form widget has no appearance for its selected state /{selected}"
            ))
        })?;
    Ok((appearance.as_reference(), appearance.clone()))
}

fn appearance_placement(
    document: &PdfDocument,
    stream: &Stream,
    rectangle: Rect,
) -> Result<[f64; 6]> {
    let bbox = stream
        .dict
        .get("BBox")
        .and_then(|value| rect_from_object(document, value))
        .ok_or_else(|| {
            CoreError::Encode(
                "a form widget's appearance has no usable /BBox to place on the page".to_string(),
            )
        })?;
    let matrix = stream
        .dict
        .get("Matrix")
        .and_then(|value| matrix_from_object(document, value))
        .unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    let corners = [
        apply_matrix(matrix, bbox.x0, bbox.y0),
        apply_matrix(matrix, bbox.x1, bbox.y0),
        apply_matrix(matrix, bbox.x1, bbox.y1),
        apply_matrix(matrix, bbox.x0, bbox.y1),
    ];
    let min_x = corners
        .iter()
        .map(|point| point.0)
        .fold(f64::INFINITY, f64::min);
    let max_x = corners
        .iter()
        .map(|point| point.0)
        .fold(f64::NEG_INFINITY, f64::max);
    let min_y = corners
        .iter()
        .map(|point| point.1)
        .fold(f64::INFINITY, f64::min);
    let max_y = corners
        .iter()
        .map(|point| point.1)
        .fold(f64::NEG_INFINITY, f64::max);
    let width = max_x - min_x;
    let height = max_y - min_y;
    if width <= 0.0 || height <= 0.0 || !width.is_finite() || !height.is_finite() {
        return Err(CoreError::Encode(
            "a form widget's appearance has a degenerate transformed /BBox".to_string(),
        ));
    }
    let scale_x = rectangle.width() / width;
    let scale_y = rectangle.height() / height;
    Ok([
        scale_x,
        0.0,
        0.0,
        scale_y,
        rectangle.x0 - min_x * scale_x,
        rectangle.y0 - min_y * scale_y,
    ])
}

fn matrix_from_object(document: &PdfDocument, object: &Object) -> Option<[f64; 6]> {
    let values = document.resolve(object).as_array()?;
    if values.len() < 6 {
        return None;
    }
    let values: Vec<f64> = values
        .iter()
        .take(6)
        .map(|value| document.resolve(value).as_f64())
        .collect::<Option<_>>()?;
    Some([
        values[0], values[1], values[2], values[3], values[4], values[5],
    ])
}

fn apply_matrix(matrix: [f64; 6], x: f64, y: f64) -> (f64, f64) {
    (
        matrix[0] * x + matrix[2] * y + matrix[4],
        matrix[1] * x + matrix[3] * y + matrix[5],
    )
}

fn unique_xobject_name(xobjects: &Dictionary, seed: usize) -> String {
    let mut suffix = seed + 1;
    loop {
        let candidate = format!("TitanForm{suffix}");
        if !xobjects.contains(&candidate) {
            return candidate;
        }
        suffix += 1;
    }
}

fn remove_form_widgets(
    document: &PdfDocument,
    page: &mut Dictionary,
    widget_ids: &HashSet<ObjectId>,
    direct_widgets: &[Dictionary],
) {
    let Some(annotations) = page
        .get("Annots")
        .map(|value| document.resolve(value))
        .and_then(Object::as_array)
    else {
        return;
    };
    let retained: Vec<Object> = annotations
        .iter()
        .filter(|annotation| {
            if annotation
                .as_reference()
                .is_some_and(|id| widget_ids.contains(&id))
            {
                return false;
            }
            !annotation
                .as_dict()
                .is_some_and(|dictionary| direct_widgets.iter().any(|widget| widget == dictionary))
        })
        .cloned()
        .collect();
    if retained.is_empty() {
        page.remove("Annots");
    } else {
        page.set("Annots", Object::Array(retained));
    }
}

fn append_page_content(document: &PdfDocument, page: &mut Dictionary, overlay_id: ObjectId) {
    let mut contents = match page.get("Contents") {
        Some(value) => match document.resolve(value) {
            Object::Array(values) => values.clone(),
            _ => vec![value.clone()],
        },
        None => Vec::new(),
    };
    contents.push(Object::Reference(overlay_id));
    page.set("Contents", Object::Array(contents));
}

fn clear_acroform_fields(
    document: &PdfDocument,
    replacements: &mut HashMap<ObjectId, Dictionary>,
) -> Result<()> {
    let catalog_id = document
        .trailer
        .get("Root")
        .and_then(Object::as_reference)
        .ok_or_else(|| CoreError::Encode("the PDF catalogue is not an object".to_string()))?;
    let catalog = document
        .catalog()
        .cloned()
        .ok_or_else(|| CoreError::Encode("the PDF has no catalogue".to_string()))?;
    let acroform_object = catalog.get("AcroForm").ok_or_else(|| {
        CoreError::Encode("the PDF no longer has the AcroForm that was opened".to_string())
    })?;
    if let Some(id) = acroform_object.as_reference() {
        let source = document
            .resolve(acroform_object)
            .as_dict()
            .cloned()
            .ok_or_else(|| {
                CoreError::Encode("the PDF /AcroForm is not a dictionary".to_string())
            })?;
        let acroform = replacements.entry(id).or_insert(source);
        acroform.set("Fields", Object::Array(Vec::new()));
        acroform.set("NeedAppearances", Object::Boolean(false));
    } else {
        let mut acroform = document
            .resolve(acroform_object)
            .as_dict()
            .cloned()
            .ok_or_else(|| {
                CoreError::Encode("the PDF /AcroForm is not a dictionary".to_string())
            })?;
        acroform.set("Fields", Object::Array(Vec::new()));
        acroform.set("NeedAppearances", Object::Boolean(false));
        replacements
            .entry(catalog_id)
            .or_insert(catalog)
            .set("AcroForm", Object::Dictionary(acroform));
    }
    Ok(())
}
