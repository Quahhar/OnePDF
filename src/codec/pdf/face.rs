//! What a font says about its own face: family, weight, width, slope and
//! design.
//!
//! # Why the font program, and not the font's name
//!
//! An editor that keeps a paragraph bold has to know it was bold, and a PDF
//! states that badly. Names are the usual evidence and are unreliable in both
//! directions: `CenturyGothic-Bd` is bold with no "bold" in it, `OpenSans-It`
//! is italic with no "italic", and `F1` is anything. Descriptors are worse:
//! a whole class of producers writes `/Flags 4` and no `/FontWeight` for every
//! face they embed, regular or black. The font program that is embedded with
//! the text is the only thing written by the people who drew the face, and it
//! says outright: `OS/2` carries the weight and width class and the italic
//! bit, `name` the family, `post` the slant and whether every glyph is one
//! width, and PANOSE and the family class what kind of letters they are.
//!
//! Every source here fills only what it knows. The program is read first; the
//! descriptor and the name fill what it leaves open.

use std::collections::HashMap;

/// What is known about a face. `None` means nothing said.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FaceStyle {
    /// The family as the face names it: `Open Sans`, `Century Gothic`.
    pub family: Option<String>,
    /// Weight on the 1–1000 scale of `OS/2` and CSS: 400 regular, 700 bold.
    pub weight: Option<u16>,
    /// Width class, 1 (ultra-condensed) to 9 (ultra-expanded); 5 is normal.
    pub width: Option<u16>,
    pub italic: Option<bool>,
    pub serif: Option<bool>,
    pub fixed_pitch: Option<bool>,
    /// Handwriting, script or display lettering rather than text type.
    pub script: Option<bool>,
}

impl FaceStyle {
    /// Fill whatever this leaves open from `other`.
    pub fn or(mut self, other: FaceStyle) -> FaceStyle {
        self.family = self.family.or(other.family);
        self.weight = self.weight.or(other.weight);
        self.width = self.width.or(other.width);
        self.italic = self.italic.or(other.italic);
        self.serif = self.serif.or(other.serif);
        self.fixed_pitch = self.fixed_pitch.or(other.fixed_pitch);
        self.script = self.script.or(other.script);
        self
    }
}

/// How a font program is packaged in a PDF, which decides how to read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgramKind {
    /// `/FontFile2`, or `/FontFile3` with `/Subtype /OpenType`: an sfnt.
    Sfnt,
    /// `/FontFile3` with `/Subtype /Type1C` or `/CIDFontType0C`: bare CFF.
    Cff,
    /// `/FontFile`: a Type 1 program.
    Type1,
}

/// Read what a font program says about its face. Anything unreadable leaves
/// the field open rather than failing: a subset program is routinely missing
/// tables a full font has.
pub fn program_style(kind: ProgramKind, data: &[u8]) -> FaceStyle {
    match kind {
        ProgramKind::Sfnt => sfnt_style(data),
        ProgramKind::Cff => cff_style(data),
        ProgramKind::Type1 => type1_style(data),
    }
    .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// sfnt: TrueType and OpenType
// ---------------------------------------------------------------------------

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*data.get(at)?, *data.get(at + 1)?]))
}

fn i16_at(data: &[u8], at: usize) -> Option<i16> {
    u16_at(data, at).map(|value| value as i16)
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

fn sfnt_tables(data: &[u8]) -> Option<HashMap<[u8; 4], &[u8]>> {
    // A collection's first face stands for the file; PDFs embed single faces.
    let base = if data.get(0..4)? == b"ttcf" {
        u32_at(data, 12)? as usize
    } else {
        0
    };
    let count = u16_at(data, base + 4)? as usize;
    let mut tables = HashMap::with_capacity(count);
    for index in 0..count.min(256) {
        let record = base + 12 + index * 16;
        let tag: [u8; 4] = data.get(record..record + 4)?.try_into().ok()?;
        let offset = u32_at(data, record + 8)? as usize;
        let length = u32_at(data, record + 12)? as usize;
        if let Some(bytes) = offset
            .checked_add(length)
            .and_then(|end| data.get(offset..end))
        {
            tables.insert(tag, bytes);
        }
    }
    Some(tables)
}

fn sfnt_style(data: &[u8]) -> Option<FaceStyle> {
    let tables = sfnt_tables(data)?;
    let mut style = FaceStyle::default();

    if let Some(os2) = tables.get(b"OS/2").copied() {
        // Some old fonts count weight 1–9; the scale is a hundred times that.
        style.weight = u16_at(os2, 4)
            .filter(|weight| *weight > 0)
            .map(|weight| if weight < 10 { weight * 100 } else { weight })
            .map(|weight| weight.min(1000));
        style.width = u16_at(os2, 6).filter(|width| (1..=9).contains(width));
        if let Some(selection) = u16_at(os2, 62) {
            // Bit 0 italic, bit 9 oblique. Bit 6 (regular) says neither.
            if selection & (1 | 1 << 9) != 0 {
                style.italic = Some(true);
            } else if selection & (1 << 6) != 0 {
                style.italic = Some(false);
            }
        }
        style = style.or(design_class(os2));
    }
    if let Some(post) = tables.get(b"post").copied() {
        if let Some(angle) = u32_at(post, 4).map(|fixed| fixed as i32 as f64 / 65536.0) {
            if angle.abs() > 0.5 {
                style.italic.get_or_insert(true);
            }
        }
        if let Some(fixed) = u32_at(post, 12) {
            style.fixed_pitch.get_or_insert(fixed != 0);
        }
    }
    if let Some(head) = tables.get(b"head").copied() {
        // macStyle: bit 0 bold, bit 1 italic. Coarse, so only a fallback.
        if let Some(mac_style) = u16_at(head, 44) {
            if style.weight.is_none() && mac_style & 1 != 0 {
                style.weight = Some(700);
            }
            if style.italic.is_none() && mac_style & 2 != 0 {
                style.italic = Some(true);
            }
        }
    }
    if let Some(name) = tables.get(b"name").copied() {
        // The typographic family (16) groups every weight under one name;
        // the legacy family (1) splits "Open Sans SemiBold" off as its own.
        style.family = name_record(name, 16).or_else(|| name_record(name, 1));
    }
    Some(style)
}

/// Serif, sans, monospaced or script, from `OS/2`'s family class and PANOSE.
fn design_class(os2: &[u8]) -> FaceStyle {
    let mut style = FaceStyle::default();
    // PANOSE starts at byte 32: family kind, serif style, weight, proportion.
    if let Some(panose) = os2.get(32..42) {
        match panose[0] {
            // Latin text.
            2 => {
                style.serif = match panose[1] {
                    2..=10 => Some(true),
                    11..=13 | 15 => Some(false),
                    _ => None,
                };
                if panose[3] == 9 {
                    style.fixed_pitch = Some(true);
                }
                style.script = Some(false);
            }
            // Latin hand-written, and decorative.
            3 | 4 => style.script = Some(true),
            _ => {}
        }
    }
    if let Some(class) = i16_at(os2, 30) {
        let family = (class >> 8) as u8;
        let serif = match family {
            1..=5 | 7 => Some(true),
            8 => Some(false),
            _ => None,
        };
        style.serif = style.serif.or(serif);
        if matches!(family, 9 | 10) {
            style.script = style.script.or(Some(true));
        }
    }
    style
}

/// A string from the `name` table, preferring the Windows Unicode record.
fn name_record(table: &[u8], wanted: u16) -> Option<String> {
    let count = u16_at(table, 2)? as usize;
    let storage = u16_at(table, 4)? as usize;
    let mut fallback = None;
    for index in 0..count.min(512) {
        let record = 6 + index * 12;
        let platform = u16_at(table, record)?;
        let encoding = u16_at(table, record + 2)?;
        let name_id = u16_at(table, record + 6)?;
        if name_id != wanted {
            continue;
        }
        let length = u16_at(table, record + 8)? as usize;
        let offset = storage + u16_at(table, record + 10)? as usize;
        let Some(bytes) = table.get(offset..offset + length) else {
            continue;
        };
        let text = match (platform, encoding) {
            (0, _) | (3, 0 | 1 | 10) => {
                let units: Vec<u16> = bytes
                    .chunks_exact(2)
                    .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
                    .collect();
                String::from_utf16_lossy(&units)
            }
            // Mac Roman; family names are ASCII in practice.
            (1, 0) => bytes.iter().map(|byte| *byte as char).collect(),
            _ => continue,
        };
        let text = text.trim().to_string();
        if text.is_empty() {
            continue;
        }
        if platform == 3 {
            return Some(text);
        }
        fallback.get_or_insert(text);
    }
    fallback
}

// ---------------------------------------------------------------------------
// CFF
// ---------------------------------------------------------------------------

/// The items of a CFF INDEX starting at `at`, and where the next structure
/// starts.
fn cff_index(data: &[u8], at: usize) -> Option<(Vec<&[u8]>, usize)> {
    let count = u16_at(data, at)? as usize;
    if count == 0 {
        return Some((Vec::new(), at + 2));
    }
    let size = *data.get(at + 2)? as usize;
    if !(1..=4).contains(&size) {
        return None;
    }
    let offset = |index: usize| -> Option<usize> {
        let start = at + 3 + index * size;
        let bytes = data.get(start..start + size)?;
        Some(
            bytes
                .iter()
                .fold(0usize, |value, byte| (value << 8) | *byte as usize),
        )
    };
    let base = at + 3 + (count + 1) * size - 1;
    let mut items = Vec::with_capacity(count.min(1024));
    for index in 0..count {
        let (start, end) = (offset(index)?, offset(index + 1)?);
        items.push(data.get(base + start..base + end)?);
    }
    Some((items, base + offset(count)?))
}

/// A CFF DICT's entries, operator to operands.
fn cff_dict(data: &[u8]) -> HashMap<u16, Vec<f64>> {
    let mut entries = HashMap::new();
    let mut operands: Vec<f64> = Vec::new();
    let mut at = 0usize;
    while at < data.len() {
        let byte = data[at];
        at += 1;
        match byte {
            0..=21 => {
                let operator = if byte == 12 {
                    let Some(second) = data.get(at) else { break };
                    at += 1;
                    1200 + *second as u16
                } else {
                    byte as u16
                };
                entries.insert(operator, std::mem::take(&mut operands));
            }
            28 => {
                let Some(value) = i16_at(data, at) else { break };
                operands.push(value as f64);
                at += 2;
            }
            29 => {
                let Some(value) = u32_at(data, at) else { break };
                operands.push(value as i32 as f64);
                at += 4;
            }
            30 => {
                // A real, as nibbles.
                let mut text = String::new();
                'nibbles: while let Some(byte) = data.get(at) {
                    at += 1;
                    for nibble in [byte >> 4, byte & 0x0f] {
                        match nibble {
                            0..=9 => text.push((b'0' + nibble) as char),
                            0xa => text.push('.'),
                            0xb => text.push('E'),
                            0xc => text.push_str("E-"),
                            0xe => text.push('-'),
                            0xf => break 'nibbles,
                            _ => {}
                        }
                    }
                }
                operands.push(text.parse().unwrap_or(0.0));
            }
            32..=246 => operands.push(byte as f64 - 139.0),
            247..=250 => {
                let Some(second) = data.get(at) else { break };
                at += 1;
                operands.push((byte as f64 - 247.0) * 256.0 + *second as f64 + 108.0);
            }
            251..=254 => {
                let Some(second) = data.get(at) else { break };
                at += 1;
                operands.push(-(byte as f64 - 251.0) * 256.0 - *second as f64 - 108.0);
            }
            _ => {}
        }
    }
    entries
}

fn cff_style(data: &[u8]) -> Option<FaceStyle> {
    let header_size = *data.get(2)? as usize;
    let (_names, after_names) = cff_index(data, header_size)?;
    let (top_dicts, after_top) = cff_index(data, after_names)?;
    let (strings, _) = cff_index(data, after_top)?;
    let top = cff_dict(top_dicts.first()?);
    // Strings below 391 are the standard set; only its weight names matter.
    let string = |operator: u16| -> Option<String> {
        let sid = *top.get(&operator)?.first()? as usize;
        const STANDARD_TAIL: [&str; 8] = [
            "Black", "Bold", "Book", "Light", "Medium", "Regular", "Roman", "Semibold",
        ];
        match sid {
            383..=390 => Some(STANDARD_TAIL[sid - 383].to_string()),
            391.. => strings
                .get(sid - 391)
                .map(|bytes| String::from_utf8_lossy(bytes).into_owned()),
            _ => None,
        }
    };
    let mut style = FaceStyle {
        family: string(3),
        weight: string(4).and_then(|weight| weight_of(&words(&weight))),
        ..FaceStyle::default()
    };
    if let Some(angle) = top.get(&1202).and_then(|operands| operands.first()) {
        style.italic = Some(angle.abs() > 0.5);
    }
    if let Some(fixed) = top.get(&1201).and_then(|operands| operands.first()) {
        style.fixed_pitch = Some(*fixed != 0.0);
    }
    Some(style)
}

// ---------------------------------------------------------------------------
// Type 1
// ---------------------------------------------------------------------------

fn type1_style(data: &[u8]) -> Option<FaceStyle> {
    // The face's description is in the cleartext part, before `eexec`.
    let end = find(data, b"eexec").unwrap_or(data.len().min(64 * 1024));
    let clear = String::from_utf8_lossy(&data[..end]);
    let literal = |key: &str| -> Option<String> {
        let at = clear.find(key)? + key.len();
        let rest = clear[at..].trim_start();
        let rest = rest.strip_prefix('(')?;
        Some(rest[..rest.find(')')?].to_string())
    };
    let token = |key: &str| -> Option<String> {
        let at = clear.find(key)? + key.len();
        clear[at..].split_whitespace().next().map(str::to_string)
    };
    Some(FaceStyle {
        family: literal("/FamilyName"),
        weight: literal("/Weight").and_then(|weight| weight_of(&words(&weight))),
        italic: token("/ItalicAngle")
            .and_then(|angle| angle.parse::<f64>().ok())
            .map(|angle| angle.abs() > 0.5),
        fixed_pitch: token("/isFixedPitch").map(|value| value == "true"),
        ..FaceStyle::default()
    })
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

// ---------------------------------------------------------------------------
// Names
// ---------------------------------------------------------------------------

/// What a PostScript name says: `OpenSans-SemiBoldItalic`, `CenturyGothic-Bd`,
/// `TimesNewRomanPS-BoldMT`, `Arial,Bold`.
///
/// The family is the part before the style, spaced where its words meet. The
/// style is read word by word, so `Bd` and `It` count as well as `Bold` and
/// `Italic`, and `SemiBold` is not mistaken for bold.
pub fn name_style(base_font: &str) -> FaceStyle {
    let (family, style) = match base_font.rsplit_once(['-', ',']) {
        Some((family, style)) => (family, style),
        None => (base_font, ""),
    };
    let family_words = words(family);
    let style_words = words(style);
    // A name with no separator can still end in its style: `ArialBold`.
    let (family_words, style_words) = if style_words.is_empty() {
        let split = family_words
            .iter()
            .position(|word| is_style_word(word))
            .filter(|at| *at > 0)
            .unwrap_or(family_words.len());
        (
            family_words[..split].to_vec(),
            family_words[split..].to_vec(),
        )
    } else {
        (family_words, style_words)
    };
    let family: Vec<String> = family_words
        .into_iter()
        .filter(|word| !is_vendor_word(word))
        .collect();
    let lower: Vec<String> = style_words.iter().map(|word| word.to_lowercase()).collect();
    let italic = lower.iter().any(|word| {
        matches!(
            word.as_str(),
            "italic" | "it" | "oblique" | "obl" | "slanted" | "inclined" | "kursiv" | "i"
        )
    });
    let lowered_family = family.join("").to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|marker| lowered_family.contains(marker));
    // Only when the font itself said nothing. "Gothic" is the old trade name
    // for sans, so it is checked before "century" can claim a serif.
    let serif = if has(&[
        "sans",
        "gothic",
        "grotesk",
        "grotesque",
        "arial",
        "helvetica",
    ]) {
        Some(false)
    } else if has(&[
        "times",
        "serif",
        "roman",
        "georgia",
        "garamond",
        "cambria",
        "palatino",
        "bookman",
        "century",
        "baskerville",
    ]) {
        Some(true)
    } else {
        None
    };
    FaceStyle {
        family: (!family.is_empty()).then(|| family.join(" ")),
        weight: weight_of(&style_words),
        width: width_of(&style_words),
        italic: (!style_words.is_empty()).then_some(italic),
        serif,
        fixed_pitch: has(&["courier", "mono", "consol", "typewriter"]).then_some(true),
        script: None,
    }
}

/// Split a name into its words: at case changes, digits and punctuation.
/// `SemiBoldItalicMT` is `Semi Bold Italic MT`; `OCRA` stays one word.
fn words(text: &str) -> Vec<String> {
    let characters: Vec<char> = text.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut current = String::new();
    for (index, character) in characters.iter().enumerate() {
        if !character.is_alphanumeric() {
            if !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
            continue;
        }
        let previous = index.checked_sub(1).map(|at| characters[at]);
        let next = characters.get(index + 1);
        let boundary = match previous {
            Some(previous) if previous.is_alphanumeric() => {
                (previous.is_lowercase() && character.is_uppercase())
                    || (previous.is_uppercase()
                        && character.is_uppercase()
                        && next.is_some_and(|next| next.is_lowercase()))
                    || (previous.is_ascii_digit() != character.is_ascii_digit())
            }
            _ => false,
        };
        if boundary && !current.is_empty() {
            out.push(std::mem::take(&mut current));
        }
        current.push(*character);
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

fn is_style_word(word: &str) -> bool {
    let word = word.to_lowercase();
    weight_word(&word).is_some()
        || matches!(
            word.as_str(),
            "italic" | "oblique" | "regular" | "semi" | "demi" | "extra" | "ultra" | "condensed"
        )
}

/// Marks a foundry leaves on a PostScript name that are not part of the
/// family: Monotype's `MT` and `PS`, Linotype's `LT`. `Pro` and `Std` stay:
/// they are part of names such as Minion Pro.
fn is_vendor_word(word: &str) -> bool {
    matches!(word, "MT" | "PS" | "PSMT" | "LT")
}

fn weight_word(word: &str) -> Option<u16> {
    Some(match word {
        "thin" | "hairline" => 100,
        "light" => 300,
        "book" | "regular" | "normal" | "roman" | "plain" => 400,
        "medium" | "md" => 500,
        "bold" | "bd" => 700,
        "heavy" => 800,
        "black" | "blk" => 900,
        _ => return None,
    })
}

/// A weight from a style's words, with `Semi`, `Demi`, `Extra` and `Ultra`
/// read with the word after them.
fn weight_of(words: &[String]) -> Option<u16> {
    let lower: Vec<String> = words.iter().map(|word| word.to_lowercase()).collect();
    let mut weight = None;
    for (index, word) in lower.iter().enumerate() {
        let next = lower.get(index + 1).map(String::as_str);
        let found = match (word.as_str(), next) {
            ("semi" | "demi", Some("bold")) => Some(600),
            ("demibold" | "semibold" | "sembd" | "sb", _) => Some(600),
            ("demi", _) => Some(600),
            ("extra" | "ultra", Some("light")) => Some(200),
            ("extralight" | "ultralight", _) => Some(200),
            ("extra" | "ultra", Some("bold")) => Some(800),
            ("extrabold" | "ultrabold" | "xbold", _) => Some(800),
            ("extra" | "ultra", Some("black")) => Some(950),
            ("extrablack" | "ultrablack", _) => Some(950),
            // The word after a modifier has been read with it.
            ("bold" | "light" | "black", _)
                if index > 0
                    && matches!(
                        lower[index - 1].as_str(),
                        "semi" | "demi" | "extra" | "ultra"
                    ) =>
            {
                None
            }
            ("ultra", _) => Some(900),
            (word, _) => weight_word(word),
        };
        if found.is_some() {
            weight = found;
        }
    }
    weight
}

fn width_of(words: &[String]) -> Option<u16> {
    let lower: Vec<String> = words.iter().map(|word| word.to_lowercase()).collect();
    let mut width = None;
    for (index, word) in lower.iter().enumerate() {
        let previous = index.checked_sub(1).map(|at| lower[at].as_str());
        let found = match (previous, word.as_str()) {
            (Some("ultra"), "condensed") => Some(1),
            (Some("extra"), "condensed") => Some(2),
            (Some("semi"), "condensed") => Some(4),
            (_, "condensed" | "cond" | "cn" | "narrow" | "compressed") => Some(3),
            (Some("semi"), "expanded" | "extended") => Some(6),
            (Some("extra"), "expanded" | "extended") => Some(8),
            (Some("ultra"), "expanded" | "extended") => Some(9),
            (_, "expanded" | "extended" | "wide") => Some(7),
            _ => None,
        };
        if found.is_some() {
            width = found;
        }
    }
    width
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_say_weight_slope_and_family() {
        let cases: [(&str, &str, Option<u16>, bool); 9] = [
            ("Poppins-SemiBold", "Poppins", Some(600), false),
            ("CenturyGothic-Bd", "Century Gothic", Some(700), false),
            ("OpenSans-Italic", "Open Sans", None, true),
            ("OpenSans-It", "Open Sans", None, true),
            (
                "TimesNewRomanPS-BoldItalicMT",
                "Times New Roman",
                Some(700),
                true,
            ),
            ("Arial,Bold", "Arial", Some(700), false),
            ("Montserrat-ExtraBold", "Montserrat", Some(800), false),
            ("Inter-ExtraLightItalic", "Inter", Some(200), true),
            ("Lato-Regular", "Lato", Some(400), false),
        ];
        for (name, family, weight, italic) in cases {
            let style = name_style(name);
            assert_eq!(style.family.as_deref(), Some(family), "{name}");
            assert_eq!(style.weight, weight, "{name}");
            assert_eq!(style.italic.unwrap_or(false), italic, "{name}");
        }
    }

    #[test]
    fn a_name_with_no_separator_still_ends_in_its_style() {
        let style = name_style("ArialBold");
        assert_eq!(style.family.as_deref(), Some("Arial"));
        assert_eq!(style.weight, Some(700));
        assert_eq!(name_style("Helvetica").weight, None);
    }

    #[test]
    fn gothic_is_sans() {
        assert_eq!(name_style("CenturyGothic").serif, Some(false));
        assert_eq!(name_style("CenturySchoolbook").serif, Some(true));
        assert_eq!(name_style("Poppins").serif, None);
    }

    #[test]
    fn weights_read_their_modifiers() {
        let weight = |style: &str| weight_of(&words(style));
        assert_eq!(weight("SemiBold"), Some(600));
        assert_eq!(weight("DemiBold"), Some(600));
        assert_eq!(weight("ExtraBold"), Some(800));
        assert_eq!(weight("UltraLight"), Some(200));
        assert_eq!(weight("Black"), Some(900));
        assert_eq!(weight("BoldItalic"), Some(700));
        assert_eq!(weight("MediumItalic"), Some(500));
        assert_eq!(weight("Italic"), None);
    }
}
