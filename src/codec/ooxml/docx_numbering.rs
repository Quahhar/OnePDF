//! `word/numbering.xml` and Word's stateful list counters.
//!
//! A paragraph stores only `(numId, ilvl)`. Everything a reader sees -- the
//! glyph, number format, restart point, indentation and marker formatting --
//! comes from a separate abstract definition plus per-instance overrides. The
//! visible number also depends on every preceding paragraph, so resolution is
//! deliberately one pass over body order rather than a per-paragraph lookup.

use std::collections::{BTreeMap, HashMap};

use quick_xml::events::Event;
use quick_xml::Reader;

use super::docx_format::{apply_run_property, FormattedParagraph, RunFormat};
use crate::core::error::{CoreError, Result};
use crate::render::TextAlign;

pub const NUMBERING_PART: &str = "word/numbering.xml";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NumberingProperties {
    pub num_id: Option<i64>,
    pub level: Option<u8>,
}

impl NumberingProperties {
    pub fn over(&self, base: &Self) -> Self {
        Self {
            num_id: self.num_id.or(base.num_id),
            level: self.level.or(base.level),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NumberFormat {
    Decimal,
    DecimalZero,
    Bullet,
    LowerLetter,
    UpperLetter,
    LowerRoman,
    UpperRoman,
    Ordinal,
    CardinalText,
    OrdinalText,
    Hex,
    Chicago,
    IdeographDigital,
    JapaneseCounting,
    Aiueo,
    Iroha,
    DecimalFullWidth,
    DecimalHalfWidth,
    JapaneseLegal,
    JapaneseDigitalTenThousand,
    DecimalEnclosedCircle,
    DecimalFullWidth2,
    AiueoFullWidth,
    IrohaFullWidth,
    LeadingZero,
    BulletNone,
    Unknown(String),
}

impl NumberFormat {
    fn from_ooxml(value: &str) -> Self {
        match value {
            "decimal" => Self::Decimal,
            "decimalZero" => Self::DecimalZero,
            "bullet" => Self::Bullet,
            "lowerLetter" => Self::LowerLetter,
            "upperLetter" => Self::UpperLetter,
            "lowerRoman" => Self::LowerRoman,
            "upperRoman" => Self::UpperRoman,
            "ordinal" => Self::Ordinal,
            "cardinalText" => Self::CardinalText,
            "ordinalText" => Self::OrdinalText,
            "hex" => Self::Hex,
            "chicago" => Self::Chicago,
            "ideographDigital" => Self::IdeographDigital,
            "japaneseCounting" => Self::JapaneseCounting,
            "aiueo" => Self::Aiueo,
            "iroha" => Self::Iroha,
            "decimalFullWidth" => Self::DecimalFullWidth,
            "decimalHalfWidth" => Self::DecimalHalfWidth,
            "japaneseLegal" => Self::JapaneseLegal,
            "japaneseDigitalTenThousand" => Self::JapaneseDigitalTenThousand,
            "decimalEnclosedCircle" => Self::DecimalEnclosedCircle,
            "decimalFullWidth2" => Self::DecimalFullWidth2,
            "aiueoFullWidth" => Self::AiueoFullWidth,
            "irohaFullWidth" => Self::IrohaFullWidth,
            "leadingZero" => Self::LeadingZero,
            "none" => Self::BulletNone,
            other => Self::Unknown(other.to_string()),
        }
    }

    pub fn as_ooxml(&self) -> &str {
        match self {
            Self::Decimal => "decimal",
            Self::DecimalZero => "decimalZero",
            Self::Bullet => "bullet",
            Self::LowerLetter => "lowerLetter",
            Self::UpperLetter => "upperLetter",
            Self::LowerRoman => "lowerRoman",
            Self::UpperRoman => "upperRoman",
            Self::Ordinal => "ordinal",
            Self::CardinalText => "cardinalText",
            Self::OrdinalText => "ordinalText",
            Self::Hex => "hex",
            Self::Chicago => "chicago",
            Self::IdeographDigital => "ideographDigital",
            Self::JapaneseCounting => "japaneseCounting",
            Self::Aiueo => "aiueo",
            Self::Iroha => "iroha",
            Self::DecimalFullWidth => "decimalFullWidth",
            Self::DecimalHalfWidth => "decimalHalfWidth",
            Self::JapaneseLegal => "japaneseLegal",
            Self::JapaneseDigitalTenThousand => "japaneseDigitalTenThousand",
            Self::DecimalEnclosedCircle => "decimalEnclosedCircle",
            Self::DecimalFullWidth2 => "decimalFullWidth2",
            Self::AiueoFullWidth => "aiueoFullWidth",
            Self::IrohaFullWidth => "irohaFullWidth",
            Self::LeadingZero => "leadingZero",
            Self::BulletNone => "none",
            Self::Unknown(value) => value,
        }
    }
}

impl Default for NumberFormat {
    fn default() -> Self {
        Self::Decimal
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NumberSuffix {
    #[default]
    Tab,
    Space,
    Nothing,
}

impl NumberSuffix {
    fn from_ooxml(value: &str) -> Self {
        match value {
            "space" => Self::Space,
            "nothing" => Self::Nothing,
            _ => Self::Tab,
        }
    }

    pub fn as_ooxml(self) -> &'static str {
        match self {
            Self::Tab => "tab",
            Self::Space => "space",
            Self::Nothing => "nothing",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct NumberingLevel {
    pub level: u8,
    pub start: i64,
    pub number_format: NumberFormat,
    pub level_text: String,
    pub suffix: NumberSuffix,
    /// One-based ancestor level that triggers a restart; zero means never.
    pub restart: Option<u8>,
    pub is_legal: bool,
    pub left_indent: Option<f32>,
    pub right_indent: Option<f32>,
    pub first_line_indent: Option<f32>,
    pub hanging_indent: Option<f32>,
    pub align: Option<TextAlign>,
    pub run_format: RunFormat,
}

impl NumberingLevel {
    fn at(level: u8) -> Self {
        Self {
            level,
            start: 1,
            number_format: NumberFormat::Decimal,
            level_text: format!("%{}.", level.saturating_add(1)),
            suffix: NumberSuffix::Tab,
            restart: None,
            is_legal: false,
            left_indent: None,
            right_indent: None,
            first_line_indent: None,
            hanging_indent: None,
            align: None,
            run_format: RunFormat::default(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AbstractNumbering {
    pub id: i64,
    pub levels: BTreeMap<u8, NumberingLevel>,
    pub style_link: Option<String>,
    pub numbering_style_link: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LevelOverride {
    pub level: u8,
    pub start: Option<i64>,
    pub definition: Option<NumberingLevel>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct NumberingInstance {
    pub id: i64,
    pub abstract_id: i64,
    pub overrides: BTreeMap<u8, LevelOverride>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct NumberingTable {
    pub abstracts: BTreeMap<i64, AbstractNumbering>,
    pub instances: BTreeMap<i64, NumberingInstance>,
}

impl NumberingTable {
    pub fn level(&self, num_id: i64, level: u8) -> Option<NumberingLevel> {
        let instance = self.instances.get(&num_id)?;
        let mut definition = self
            .abstracts
            .get(&instance.abstract_id)?
            .levels
            .get(&level)
            .cloned()?;
        if let Some(level_override) = instance.overrides.get(&level) {
            if let Some(replacement) = &level_override.definition {
                definition = replacement.clone();
            }
            if let Some(start) = level_override.start {
                definition.start = start;
            }
        }
        Some(definition)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedNumbering {
    pub num_id: i64,
    pub level: u8,
    pub label: String,
    pub suffix: NumberSuffix,
    pub format: RunFormat,
    pub number_format: NumberFormat,
    pub level_text: String,
    pub start: i64,
    pub restart: Option<u8>,
}

impl ResolvedNumbering {
    pub fn display_text(&self) -> String {
        match self.suffix {
            NumberSuffix::Tab | NumberSuffix::Space => format!("{} ", self.label),
            NumberSuffix::Nothing => self.label.clone(),
        }
    }
}

/// Parse a numbering definitions part without touching the package that owns
/// it. Unknown formats remain named in [`NumberFormat::Unknown`].
pub fn parse_numbering(xml: &[u8]) -> Result<NumberingTable> {
    let mut reader = Reader::from_reader(xml);
    reader.config_mut().trim_text(false);
    let mut buffer = Vec::new();
    let mut table = NumberingTable::default();

    let mut abstract_numbering: Option<AbstractNumbering> = None;
    let mut instance: Option<NumberingInstance> = None;
    let mut level_override: Option<LevelOverride> = None;
    let mut level: Option<NumberingLevel> = None;
    let mut in_level_run_properties = false;
    let mut in_level_paragraph_properties = false;

    loop {
        match reader.read_event_into(&mut buffer) {
            Ok(ref event @ (Event::Start(ref element) | Event::Empty(ref element))) => {
                let empty = matches!(event, Event::Empty(_));
                let name = local_name(element.name().as_ref()).to_vec();
                match name.as_slice() {
                    b"abstractNum" => {
                        abstract_numbering = Some(AbstractNumbering {
                            id: attribute_i64(element, b"abstractNumId").unwrap_or(0),
                            ..Default::default()
                        });
                    }
                    b"num" => {
                        instance = Some(NumberingInstance {
                            id: attribute_i64(element, b"numId").unwrap_or(0),
                            ..Default::default()
                        });
                    }
                    b"lvlOverride" => {
                        level_override = Some(LevelOverride {
                            level: attribute_u8(element, b"ilvl").unwrap_or(0).min(8),
                            ..Default::default()
                        });
                    }
                    b"lvl" => {
                        level = Some(NumberingLevel::at(
                            attribute_u8(element, b"ilvl").unwrap_or(0).min(8),
                        ));
                    }
                    b"rPr" if level.is_some() && !empty => in_level_run_properties = true,
                    b"pPr" if level.is_some() && !empty => in_level_paragraph_properties = true,
                    b"abstractNumId" if instance.is_some() && level.is_none() => {
                        if let Some(current) = instance.as_mut() {
                            current.abstract_id = attribute_i64(element, b"val").unwrap_or(0);
                        }
                    }
                    b"startOverride" if level_override.is_some() => {
                        if let Some(current) = level_override.as_mut() {
                            current.start = attribute_i64(element, b"val");
                        }
                    }
                    b"styleLink" if abstract_numbering.is_some() && level.is_none() => {
                        if let Some(current) = abstract_numbering.as_mut() {
                            current.style_link = attribute_string(element, b"val");
                        }
                    }
                    b"numStyleLink" if abstract_numbering.is_some() && level.is_none() => {
                        if let Some(current) = abstract_numbering.as_mut() {
                            current.numbering_style_link = attribute_string(element, b"val");
                        }
                    }
                    _ if in_level_run_properties => {
                        if let Some(current) = level.as_mut() {
                            apply_run_property(&mut current.run_format, &name, element);
                        }
                    }
                    b"ind" if in_level_paragraph_properties => {
                        if let Some(current) = level.as_mut() {
                            current.left_indent = attribute_f32(element, b"left")
                                .or_else(|| attribute_f32(element, b"start"))
                                .map(twips_to_points);
                            current.right_indent = attribute_f32(element, b"right")
                                .or_else(|| attribute_f32(element, b"end"))
                                .map(twips_to_points);
                            current.first_line_indent =
                                attribute_f32(element, b"firstLine").map(twips_to_points);
                            current.hanging_indent =
                                attribute_f32(element, b"hanging").map(twips_to_points);
                        }
                    }
                    b"jc" | b"lvlJc" if level.is_some() => {
                        if let Some(current) = level.as_mut() {
                            current.align = attribute_string(element, b"val")
                                .as_deref()
                                .and_then(parse_alignment);
                        }
                    }
                    b"start" if level.is_some() => {
                        if let Some(current) = level.as_mut() {
                            current.start = attribute_i64(element, b"val").unwrap_or(1);
                        }
                    }
                    b"numFmt" if level.is_some() => {
                        if let (Some(current), Some(value)) =
                            (level.as_mut(), attribute_string(element, b"val"))
                        {
                            current.number_format = NumberFormat::from_ooxml(&value);
                        }
                    }
                    b"lvlText" if level.is_some() => {
                        if let (Some(current), Some(value)) =
                            (level.as_mut(), attribute_string(element, b"val"))
                        {
                            current.level_text = value;
                        }
                    }
                    b"suff" if level.is_some() => {
                        if let (Some(current), Some(value)) =
                            (level.as_mut(), attribute_string(element, b"val"))
                        {
                            current.suffix = NumberSuffix::from_ooxml(&value);
                        }
                    }
                    b"lvlRestart" if level.is_some() => {
                        if let Some(current) = level.as_mut() {
                            current.restart = attribute_u8(element, b"val");
                        }
                    }
                    b"isLgl" if level.is_some() => {
                        if let Some(current) = level.as_mut() {
                            current.is_legal = toggle_is_on(element);
                        }
                    }
                    _ => {}
                }

                if empty {
                    match name.as_slice() {
                        b"lvl" => {
                            finish_level(&mut level, &mut level_override, &mut abstract_numbering)
                        }
                        b"lvlOverride" => finish_override(&mut level_override, &mut instance),
                        b"num" => finish_instance(&mut instance, &mut table),
                        b"abstractNum" => finish_abstract(&mut abstract_numbering, &mut table),
                        _ => {}
                    }
                }
            }
            Ok(Event::End(element)) => match local_name(element.name().as_ref()) {
                b"rPr" => in_level_run_properties = false,
                b"pPr" => in_level_paragraph_properties = false,
                b"lvl" => finish_level(&mut level, &mut level_override, &mut abstract_numbering),
                b"lvlOverride" => finish_override(&mut level_override, &mut instance),
                b"num" => finish_instance(&mut instance, &mut table),
                b"abstractNum" => finish_abstract(&mut abstract_numbering, &mut table),
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(error) => {
                return Err(CoreError::Decode(format!(
                    "malformed numbering.xml at byte {}: {error}",
                    reader.buffer_position()
                )))
            }
            _ => {}
        }
        buffer.clear();
    }

    Ok(table)
}

fn finish_level(
    level: &mut Option<NumberingLevel>,
    level_override: &mut Option<LevelOverride>,
    abstract_numbering: &mut Option<AbstractNumbering>,
) {
    let Some(definition) = level.take() else {
        return;
    };
    if let Some(current_override) = level_override.as_mut() {
        current_override.level = definition.level;
        current_override.definition = Some(definition);
    } else if let Some(current_abstract) = abstract_numbering.as_mut() {
        current_abstract.levels.insert(definition.level, definition);
    }
}

fn finish_override(
    level_override: &mut Option<LevelOverride>,
    instance: &mut Option<NumberingInstance>,
) {
    if let (Some(value), Some(current)) = (level_override.take(), instance.as_mut()) {
        current.overrides.insert(value.level, value);
    }
}

fn finish_instance(instance: &mut Option<NumberingInstance>, table: &mut NumberingTable) {
    if let Some(value) = instance.take() {
        table.instances.insert(value.id, value);
    }
}

fn finish_abstract(abstract_numbering: &mut Option<AbstractNumbering>, table: &mut NumberingTable) {
    if let Some(value) = abstract_numbering.take() {
        table.abstracts.insert(value.id, value);
    }
}

#[derive(Debug, Clone)]
struct CounterState {
    values: [Option<i64>; 9],
}

impl Default for CounterState {
    fn default() -> Self {
        Self { values: [None; 9] }
    }
}

/// Resolve list labels in document order and apply level indentation only when
/// direct/style paragraph formatting did not already override it.
pub fn resolve_numbering(paragraphs: &mut [FormattedParagraph], table: &NumberingTable) {
    let mut counters: HashMap<i64, CounterState> = HashMap::new();

    for paragraph in paragraphs {
        paragraph.format.resolved_numbering = None;
        let Some(properties) = &paragraph.format.numbering else {
            continue;
        };
        let Some(num_id) = properties.num_id else {
            continue;
        };
        // Word uses numId=0 as an explicit "not numbered" value.
        if num_id == 0 {
            continue;
        }
        let level_index = properties.level.unwrap_or(0).min(8);
        let Some(level) = table.level(num_id, level_index) else {
            continue;
        };

        let state = counters.entry(num_id).or_default();
        reset_descendants(state, table, num_id, level_index);
        let slot = &mut state.values[level_index as usize];
        *slot = Some(slot.map_or(level.start, |value| value.saturating_add(1)));

        let label = expand_level_text(table, num_id, &level, state);
        paragraph.format.left_indent = paragraph.format.left_indent.or(level.left_indent);
        paragraph.format.right_indent = paragraph.format.right_indent.or(level.right_indent);
        paragraph.format.first_line_indent = paragraph
            .format
            .first_line_indent
            .or(level.first_line_indent);
        paragraph.format.hanging_indent = paragraph.format.hanging_indent.or(level.hanging_indent);
        paragraph.format.align = paragraph.format.align.or(level.align);
        paragraph.format.resolved_numbering = Some(ResolvedNumbering {
            num_id,
            level: level_index,
            label,
            suffix: level.suffix,
            format: level.run_format.clone(),
            number_format: level.number_format.clone(),
            level_text: level.level_text.clone(),
            start: level.start,
            restart: level.restart,
        });
    }
}

fn reset_descendants(
    state: &mut CounterState,
    table: &NumberingTable,
    num_id: i64,
    current_level: u8,
) {
    for descendant in current_level.saturating_add(1)..=8 {
        let should_restart = match table
            .level(num_id, descendant)
            .and_then(|definition| definition.restart)
        {
            Some(0) => false,
            Some(trigger) => trigger == current_level.saturating_add(1),
            None => true,
        };
        if should_restart {
            state.values[descendant as usize] = None;
        }
    }
}

fn expand_level_text(
    table: &NumberingTable,
    num_id: i64,
    current: &NumberingLevel,
    state: &CounterState,
) -> String {
    if matches!(current.number_format, NumberFormat::BulletNone) {
        return String::new();
    }
    if matches!(current.number_format, NumberFormat::Bullet) {
        return current.level_text.clone();
    }

    let characters: Vec<char> = current.level_text.chars().collect();
    let mut output = String::new();
    let mut index = 0usize;
    while index < characters.len() {
        if characters[index] == '%' && index + 1 < characters.len() {
            if characters[index + 1] == '%' {
                output.push('%');
                index += 2;
                continue;
            }
            if let Some(digit) = characters[index + 1].to_digit(10) {
                if (1..=9).contains(&digit) {
                    let referenced = (digit - 1) as u8;
                    if let Some(definition) = table.level(num_id, referenced) {
                        let value = state.values[referenced as usize].unwrap_or(definition.start);
                        let format = if current.is_legal && referenced < current.level {
                            &NumberFormat::Decimal
                        } else {
                            &definition.number_format
                        };
                        output.push_str(&format_number(value, format));
                    }
                    index += 2;
                    continue;
                }
            }
        }
        output.push(characters[index]);
        index += 1;
    }
    output
}

fn format_number(value: i64, format: &NumberFormat) -> String {
    match format {
        NumberFormat::LowerLetter => alphabetic(value, false),
        NumberFormat::UpperLetter => alphabetic(value, true),
        NumberFormat::LowerRoman => roman(value).to_lowercase(),
        NumberFormat::UpperRoman => roman(value),
        NumberFormat::Ordinal => ordinal(value),
        NumberFormat::CardinalText => cardinal_text(value),
        NumberFormat::OrdinalText => ordinal_text(value),
        NumberFormat::Hex => format!("{value:X}"),
        NumberFormat::DecimalZero | NumberFormat::LeadingZero => format!("{value:02}"),
        NumberFormat::DecimalFullWidth | NumberFormat::DecimalFullWidth2 => {
            full_width_decimal(value)
        }
        NumberFormat::DecimalEnclosedCircle if (1..=20).contains(&value) => {
            char::from_u32(0x245F + value as u32)
                .map(|character| character.to_string())
                .unwrap_or_else(|| value.to_string())
        }
        // Locale-specific formats remain distinguishable in the model. A
        // decimal fallback is preferable to inventing a culturally wrong word.
        _ => value.to_string(),
    }
}

fn alphabetic(mut value: i64, uppercase: bool) -> String {
    if value <= 0 {
        return value.to_string();
    }
    let mut output = Vec::new();
    while value > 0 {
        value -= 1;
        let base = if uppercase { b'A' } else { b'a' };
        output.push((base + (value % 26) as u8) as char);
        value /= 26;
    }
    output.iter().rev().collect()
}

fn roman(mut value: i64) -> String {
    if !(1..=3999).contains(&value) {
        return value.to_string();
    }
    let mut output = String::new();
    for (amount, token) in [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ] {
        while value >= amount {
            output.push_str(token);
            value -= amount;
        }
    }
    output
}

fn ordinal(value: i64) -> String {
    let remainder_100 = value.rem_euclid(100);
    let suffix = if (11..=13).contains(&remainder_100) {
        "th"
    } else {
        match value.rem_euclid(10) {
            1 => "st",
            2 => "nd",
            3 => "rd",
            _ => "th",
        }
    };
    format!("{value}{suffix}")
}

fn cardinal_text(value: i64) -> String {
    if !(0..=999).contains(&value) {
        return value.to_string();
    }
    const SMALL: [&str; 20] = [
        "zero",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
    ];
    const TENS: [&str; 10] = [
        "", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
    ];
    if value < 20 {
        return SMALL[value as usize].to_string();
    }
    if value < 100 {
        let tens = TENS[(value / 10) as usize];
        return if value % 10 == 0 {
            tens.to_string()
        } else {
            format!("{tens}-{}", SMALL[(value % 10) as usize])
        };
    }
    let head = format!("{} hundred", SMALL[(value / 100) as usize]);
    if value % 100 == 0 {
        head
    } else {
        format!("{head} {}", cardinal_text(value % 100))
    }
}

fn ordinal_text(value: i64) -> String {
    const SMALL: [&str; 20] = [
        "zeroth",
        "first",
        "second",
        "third",
        "fourth",
        "fifth",
        "sixth",
        "seventh",
        "eighth",
        "ninth",
        "tenth",
        "eleventh",
        "twelfth",
        "thirteenth",
        "fourteenth",
        "fifteenth",
        "sixteenth",
        "seventeenth",
        "eighteenth",
        "nineteenth",
    ];
    if (0..20).contains(&value) {
        return SMALL[value as usize].to_string();
    }
    if value < 100 && value % 10 == 0 {
        return match value {
            20 => "twentieth",
            30 => "thirtieth",
            40 => "fortieth",
            50 => "fiftieth",
            60 => "sixtieth",
            70 => "seventieth",
            80 => "eightieth",
            90 => "ninetieth",
            _ => return value.to_string(),
        }
        .to_string();
    }
    if (20..100).contains(&value) {
        let prefix = cardinal_text(value - value % 10);
        return format!("{prefix}-{}", SMALL[(value % 10) as usize]);
    }
    format_number(value, &NumberFormat::Ordinal)
}

fn full_width_decimal(value: i64) -> String {
    value
        .to_string()
        .chars()
        .map(|character| match character {
            '0'..='9' => {
                char::from_u32(0xFF10 + (character as u32 - '0' as u32)).unwrap_or(character)
            }
            '-' => '\u{FF0D}',
            other => other,
        })
        .collect()
}

fn parse_alignment(value: &str) -> Option<TextAlign> {
    match value {
        "center" => Some(TextAlign::Center),
        "right" | "end" => Some(TextAlign::End),
        "left" | "start" => Some(TextAlign::Start),
        "both" | "distribute" => Some(TextAlign::Justified),
        _ => None,
    }
}

fn toggle_is_on(element: &quick_xml::events::BytesStart<'_>) -> bool {
    match attribute_string(element, b"val") {
        Some(value) => !matches!(value.as_str(), "0" | "false" | "off"),
        None => true,
    }
}

fn attribute_string(element: &quick_xml::events::BytesStart<'_>, name: &[u8]) -> Option<String> {
    element.attributes().flatten().find_map(|attribute| {
        (local_name(attribute.key.as_ref()) == name).then(|| {
            attribute
                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .map(|value| value.into_owned())
                .unwrap_or_else(|_| String::from_utf8_lossy(&attribute.value).into_owned())
        })
    })
}

fn attribute_i64(element: &quick_xml::events::BytesStart<'_>, name: &[u8]) -> Option<i64> {
    attribute_string(element, name).and_then(|value| value.parse().ok())
}

fn attribute_u8(element: &quick_xml::events::BytesStart<'_>, name: &[u8]) -> Option<u8> {
    attribute_string(element, name).and_then(|value| value.parse().ok())
}

fn attribute_f32(element: &quick_xml::events::BytesStart<'_>, name: &[u8]) -> Option<f32> {
    attribute_string(element, name).and_then(|value| value.parse().ok())
}

fn twips_to_points(value: f32) -> f32 {
    value / 20.0
}

fn local_name(qualified: &[u8]) -> &[u8] {
    match qualified.iter().position(|byte| *byte == b':') {
        Some(index) => &qualified[index + 1..],
        None => qualified,
    }
}
