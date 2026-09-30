//! A library of open fonts text can be set in: families a document does not
//! carry and a device does not have, fetched only when text needs one.
//!
//! # Why
//!
//! New letters could only be drawn in the document's own fonts, the twelve
//! standard faces and the device's. A PDF's fonts are subsets holding the
//! letters it used, so a word typed into a CV set in Poppins had its new
//! letters drawn in Helvetica; a certificate printed in a blackletter was
//! retyped in Helvetica, because no blackletter existed to choose.
//!
//! # Where the list comes from
//!
//! `tools/fontlibrary` chooses the families by rules over Google Fonts' own
//! data: the most used, and the most used of every kind Google tags (each
//! kind of sans, serif, slab, script, monospace, blackletter, display and
//! handwriting), plus faces drawn to the widths of common commercial ones.
//! Every one is under an open licence and may be embedded. The catalogue it
//! writes (`library/catalogue.tsv`) is carried by the engine: each face's
//! family, kind, weight, slant, the characters it has, where it is fetched
//! from and the SHA-256 of the file.
//!
//! # Fetched when needed
//!
//! The engine holds none of the files. A host asks which faces an edit would
//! draw with that it has not been given yet, fetches those, and hands each
//! over ([`FontLibrary::install_face`]), checked against its SHA-256; the edit
//! then draws with them, and a saved file embeds the letters it used. A face
//! handed over stays for the life of the process.
//!
//! # Letter shapes
//!
//! Matching printed type against every face would mean fetching every face.
//! So the catalogue also carries each face's letters as small pictures of
//! their ink with where that ink sits (`library/shapes.bin`, made by drawing
//! every face with the renderer that draws the page). A word can be put
//! together from them and laid over a scan's pixels of that word; only the
//! faces whose letters look most like the scan's are then fetched and drawn
//! in full.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::{Arc, OnceLock};

use sha2::{Digest, Sha256};

use crate::core::error::{CoreError, Result};

use super::embed::EmbeddedFont;

const CATALOGUE: &str = include_str!("library/catalogue.tsv");
const SHAPES: &[u8] = include_bytes!("library/shapes.bin");

/// The characters whose shapes the catalogue records: enough of any word a
/// scan's recognition reads to tell one face from another.
pub(crate) const SHAPED: &str =
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789.,:;-'!?&()/";

/// A letter's picture is this many cells across and down.
pub(crate) const SIDE: usize = 16;

/// The open fonts text can be set in.
pub struct FontLibrary {
    families: Vec<LibraryFamily>,
    /// The letter shapes of each face that has them, by face id, and of the
    /// standard faces, by `@` and their base font name.
    shapes: HashMap<String, FaceShapes>,
}

/// A family of the library, with the faces it comes in.
pub struct LibraryFamily {
    pub name: String,
    /// Google's category: "Sans Serif", "Serif", "Display", "Handwriting" or
    /// "Monospace".
    pub category: String,
    /// The kinds Google tags it with, such as "/Theme/Blackletter" or
    /// "/Script/Formal".
    pub classes: Vec<String>,
    /// Commercial families drawn to the same widths, which this one can stand
    /// in for.
    pub alike: Vec<String>,
    pub faces: Vec<LibraryFace>,
}

/// One face of a family: a file to fetch.
pub struct LibraryFace {
    /// How the face is named to a host: the family, a colon, the weight, and
    /// `i` for an italic.
    pub id: String,
    pub family: String,
    /// 100 to 900.
    pub weight: u16,
    pub italic: bool,
    /// Where the file is fetched from.
    pub url: String,
    /// The SHA-256 of the file, in lowercase hex.
    pub sha256: String,
    /// The size of the file.
    pub bytes: u32,
    /// The characters the face has, as inclusive ranges of scalar values.
    covers: Vec<(u32, u32)>,
    font: OnceLock<Arc<EmbeddedFont>>,
}

/// What a host needs to fetch a face and hand it over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryFaceInfo {
    /// What to hand the file over as: see [`FontLibrary::install_face`].
    pub id: String,
    pub family: String,
    pub weight: u16,
    pub italic: bool,
    pub url: String,
    pub sha256: String,
    pub bytes: u32,
}

impl LibraryFace {
    pub fn info(&self) -> LibraryFaceInfo {
        LibraryFaceInfo {
            id: self.id.clone(),
            family: self.family.clone(),
            weight: self.weight,
            italic: self.italic,
            url: self.url.clone(),
            sha256: self.sha256.clone(),
            bytes: self.bytes,
        }
    }

    /// The face's program, once a host has handed it over.
    pub fn font(&self) -> Option<Arc<EmbeddedFont>> {
        self.font.get().cloned()
    }

    pub fn is_installed(&self) -> bool {
        self.font.get().is_some()
    }

    /// Whether the face has a glyph for `character`, known before the file is
    /// fetched.
    pub fn covers(&self, character: char) -> bool {
        let scalar = character as u32;
        self.covers
            .binary_search_by(|(first, last)| {
                if scalar < *first {
                    std::cmp::Ordering::Greater
                } else if scalar > *last {
                    std::cmp::Ordering::Less
                } else {
                    std::cmp::Ordering::Equal
                }
            })
            .is_ok()
    }

    /// Whether the face has every visible character of `text`.
    pub fn covers_text(&self, text: &str) -> bool {
        text.chars()
            .filter(|character| !character.is_whitespace() && !character.is_control())
            .all(|character| self.covers(character))
    }

    pub fn is_bold(&self) -> bool {
        self.weight >= 600
    }
}

impl LibraryFamily {
    /// The face nearest a style: the right slant first, then the nearest
    /// weight, lighter before heavier at a tie.
    pub fn face_for(&self, bold: bool, italic: bool) -> Option<&LibraryFace> {
        let wanted = if bold { 700 } else { 400 };
        self.faces.iter().min_by_key(|face| {
            (
                u8::from(face.italic != italic),
                face.weight.abs_diff(wanted),
                face.weight,
            )
        })
    }

    /// The fetched face nearest a style: the one [`Self::face_for`] names when
    /// it has been fetched, else the nearest that has, so text asked for in a
    /// family whose bold could not be fetched is drawn in its regular,
    /// thickened.
    pub fn installed_face_for(&self, bold: bool, italic: bool) -> Option<&LibraryFace> {
        let wanted = if bold { 700 } else { 400 };
        self.faces
            .iter()
            .filter(|face| face.is_installed())
            .min_by_key(|face| {
                (
                    u8::from(face.italic != italic),
                    face.weight.abs_diff(wanted),
                    face.weight,
                )
            })
    }

    pub fn has_bold(&self) -> bool {
        self.faces.iter().any(LibraryFace::is_bold)
    }

    pub fn has_italic(&self) -> bool {
        self.faces.iter().any(|face| face.italic)
    }
}

static CURRENT: OnceLock<FontLibrary> = OnceLock::new();

/// A family's name reduced to what tells it apart: letters and digits,
/// lowercase. "Open Sans", "OpenSans" and "open-sans" are one family.
pub(crate) fn normalized(name: &str) -> String {
    name.chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

impl FontLibrary {
    /// The library in use: the one the engine carries, unless another was put
    /// in its place before anything asked.
    pub fn current() -> &'static FontLibrary {
        CURRENT.get_or_init(|| {
            FontLibrary::from_parts(CATALOGUE, SHAPES).unwrap_or_else(|_| FontLibrary::empty())
        })
    }

    /// Use `library` instead of the one the engine carries. Takes effect only
    /// before anything has asked for the library, and says whether it did.
    pub fn replace(library: FontLibrary) -> bool {
        CURRENT.set(library).is_ok()
    }

    pub fn empty() -> Self {
        FontLibrary {
            families: Vec::new(),
            shapes: HashMap::new(),
        }
    }

    /// The catalogue the engine carries, read afresh: for a tool or a test
    /// that wants it whichever library is in use.
    pub fn carried() -> Result<Self> {
        FontLibrary::from_parts(CATALOGUE, SHAPES)
    }

    /// Whether the letters of the face `id` are pictured.
    pub fn has_shapes(&self, id: &str) -> bool {
        self.shapes.contains_key(id)
    }

    /// Read a catalogue and its letter shapes, as `tools/fontlibrary` writes
    /// them.
    pub fn from_parts(catalogue: &str, shapes: &[u8]) -> Result<Self> {
        let mut families: Vec<LibraryFamily> = Vec::new();
        for (number, line) in catalogue.lines().enumerate() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let fields: Vec<&str> = line.split('\t').collect();
            let [family, category, classes, alike, weight, italic, bytes, sha256, url, covers] =
                fields.as_slice()
            else {
                return Err(CoreError::Decode(format!(
                    "font library line {} has {} fields, not 10",
                    number + 1,
                    fields.len()
                )));
            };
            let list = |text: &str| -> Vec<String> {
                text.split('|')
                    .filter(|item| !item.is_empty())
                    .map(str::to_string)
                    .collect()
            };
            let weight: u16 = weight.parse().map_err(|_| {
                CoreError::Decode(format!("font library line {}: weight", number + 1))
            })?;
            let face = LibraryFace {
                id: face_id(family, weight, *italic == "1"),
                family: family.to_string(),
                weight,
                italic: *italic == "1",
                url: url.to_string(),
                sha256: sha256.to_ascii_lowercase(),
                bytes: bytes.parse().unwrap_or(0),
                covers: parse_ranges(covers),
                font: OnceLock::new(),
            };
            match families.iter_mut().find(|known| known.name == *family) {
                Some(known) => known.faces.push(face),
                None => families.push(LibraryFamily {
                    name: family.to_string(),
                    category: category.to_string(),
                    classes: list(classes),
                    alike: list(alike),
                    faces: vec![face],
                }),
            }
        }
        Ok(FontLibrary {
            families,
            shapes: decode_shapes(shapes)?,
        })
    }

    /// A library of faces in hand, for a tool or a test: each family's name,
    /// category, the families it stands in for, and its faces as weight,
    /// slant and program. The faces count as installed and their letter
    /// shapes are measured here.
    pub fn from_programs(
        families: impl IntoIterator<Item = (String, String, Vec<String>, Vec<(u16, bool, Vec<u8>)>)>,
    ) -> Result<Self> {
        let mut library = FontLibrary::empty();
        for (name, category, alike, faces) in families {
            let mut family = LibraryFamily {
                name: name.clone(),
                category,
                classes: Vec::new(),
                alike,
                faces: Vec::new(),
            };
            for (weight, italic, program) in faces {
                let font = Arc::new(EmbeddedFont::parse(program.clone())?);
                let face = LibraryFace {
                    id: face_id(&name, weight, italic),
                    family: name.clone(),
                    weight,
                    italic,
                    url: String::new(),
                    sha256: hex(&Sha256::digest(&program)),
                    bytes: program.len() as u32,
                    covers: ranges_of(&font),
                    font: OnceLock::new(),
                };
                if let Some(shapes) = FaceShapes::measure(SampleOf::Embedded(font.clone())) {
                    library.shapes.insert(face.id.clone(), shapes);
                }
                let _ = face.font.set(font);
                family.faces.push(face);
            }
            library.families.push(family);
        }
        Ok(library)
    }

    /// The same, with faces left to be handed over later, as a host would:
    /// for a test of the fetching itself. Shapes are measured all the same.
    pub fn from_programs_uninstalled(
        families: impl IntoIterator<Item = (String, String, Vec<String>, Vec<(u16, bool, Vec<u8>)>)>,
    ) -> Result<Self> {
        let library = FontLibrary::from_programs(families)?;
        Ok(FontLibrary {
            families: library
                .families
                .into_iter()
                .map(|family| LibraryFamily {
                    faces: family
                        .faces
                        .into_iter()
                        .map(|face| LibraryFace {
                            font: OnceLock::new(),
                            ..face
                        })
                        .collect(),
                    ..family
                })
                .collect(),
            shapes: library.shapes,
        })
    }

    pub fn families(&self) -> &[LibraryFamily] {
        &self.families
    }

    pub fn is_empty(&self) -> bool {
        self.families.is_empty()
    }

    /// A face by its id.
    pub fn face(&self, id: &str) -> Option<&LibraryFace> {
        self.families
            .iter()
            .flat_map(|family| family.faces.iter())
            .find(|face| face.id == id)
    }

    /// A family by its name, or by the name of a family it stands in for.
    pub fn family(&self, name: &str) -> Option<&LibraryFamily> {
        let wanted = normalized(name);
        if wanted.is_empty() {
            return None;
        }
        self.families
            .iter()
            .find(|family| normalized(&family.name) == wanted)
            .or_else(|| {
                self.families
                    .iter()
                    .find(|family| family.alike.iter().any(|alike| normalized(alike) == wanted))
            })
    }

    /// A family by its own name only.
    pub fn family_named(&self, name: &str) -> Option<&LibraryFamily> {
        let wanted = normalized(name);
        self.families
            .iter()
            .find(|family| normalized(&family.name) == wanted)
    }

    /// Hand over a face's file. It must be the file the catalogue names: its
    /// SHA-256 is checked, and a font that cannot be embedded is refused.
    pub fn install_face(&self, id: &str, program: Vec<u8>) -> Result<()> {
        let face = self
            .face(id)
            .ok_or_else(|| CoreError::Encode(format!("the font library has no face {id:?}")))?;
        if face.is_installed() {
            return Ok(());
        }
        let digest = hex(&Sha256::digest(&program));
        if !face.sha256.is_empty() && digest != face.sha256 {
            return Err(CoreError::Encode(format!(
                "the file given for {id} is not the one the font library names (SHA-256 {digest})"
            )));
        }
        let font = EmbeddedFont::parse(program)?;
        let _ = face.font.set(Arc::new(font));
        Ok(())
    }

    /// An installed face by its program's key.
    pub fn by_key(&self, key: &str) -> Option<Arc<EmbeddedFont>> {
        self.families
            .iter()
            .flat_map(|family| family.faces.iter())
            .filter_map(LibraryFace::font)
            .find(|font| font.key() == key)
    }

    /// Every installed face, with its family.
    pub fn installed_faces(&self) -> impl Iterator<Item = (&LibraryFamily, &LibraryFace)> + '_ {
        self.families.iter().flat_map(|family| {
            family
                .faces
                .iter()
                .filter(|face| face.is_installed())
                .map(move |face| (family, face))
        })
    }

    /// The letter shapes of a face of the library, by its id, or of a
    /// standard face, by `@` and its base font name.
    pub(crate) fn shapes(&self, id: &str) -> Option<&FaceShapes> {
        self.shapes.get(id)
    }

    /// The standard faces' letter shapes, measured once per process when the
    /// catalogue does not carry them.
    pub(crate) fn standard_shapes(&self, base_font: &str) -> Option<FaceShapes> {
        let key = format!("@{base_font}");
        if let Some(shapes) = self.shapes.get(&key) {
            return Some(shapes.clone());
        }
        static MEASURED: OnceLock<std::sync::Mutex<HashMap<String, Option<FaceShapes>>>> =
            OnceLock::new();
        let measured = MEASURED.get_or_init(Default::default);
        if let Some(known) = measured.lock().ok()?.get(&key) {
            return known.clone();
        }
        let shapes = FaceShapes::measure(SampleOf::Standard(base_font.to_string()));
        measured.lock().ok()?.insert(key, shapes.clone());
        shapes
    }

    /// The letter shapes of a face the catalogue does not picture: one the
    /// device or the document offers. Measured once per process.
    pub(crate) fn embedded_shapes(&self, font: &Arc<EmbeddedFont>) -> Option<FaceShapes> {
        static MEASURED: OnceLock<std::sync::Mutex<HashMap<String, Option<FaceShapes>>>> =
            OnceLock::new();
        let measured = MEASURED.get_or_init(Default::default);
        // Two programs can share a PostScript name; their lengths tell most
        // of them apart.
        let key = format!("{}:{}", font.key(), font.data.len());
        if let Some(known) = measured.lock().ok()?.get(&key) {
            return known.clone();
        }
        let shapes = FaceShapes::measure(SampleOf::Embedded(font.clone()));
        measured.lock().ok()?.insert(key, shapes.clone());
        shapes
    }
}

fn face_id(family: &str, weight: u16, italic: bool) -> String {
    format!("{family}:{weight}{}", if italic { "i" } else { "" })
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `20-7e a0-17f 2013` as inclusive ranges, in order.
fn parse_ranges(text: &str) -> Vec<(u32, u32)> {
    let mut out: Vec<(u32, u32)> = text
        .split_whitespace()
        .filter_map(|range| {
            let (first, last) = range.split_once('-').unwrap_or((range, range));
            Some((
                u32::from_str_radix(first, 16).ok()?,
                u32::from_str_radix(last, 16).ok()?,
            ))
        })
        .filter(|(first, last)| first <= last)
        .collect();
    out.sort_unstable();
    out
}

/// The characters a font has, as inclusive ranges.
pub(crate) fn ranges_of(font: &EmbeddedFont) -> Vec<(u32, u32)> {
    let mut scalars: Vec<u32> = font.characters().map(|(scalar, _)| scalar).collect();
    scalars.sort_unstable();
    scalars.dedup();
    let mut out: Vec<(u32, u32)> = Vec::new();
    for scalar in scalars {
        match out.last_mut() {
            Some((_, last)) if *last + 1 == scalar => *last = scalar,
            _ => out.push((scalar, scalar)),
        }
    }
    out
}

/// Ranges written the way the catalogue reads them.
pub(crate) fn format_ranges(ranges: &[(u32, u32)]) -> String {
    ranges
        .iter()
        .map(|(first, last)| {
            if first == last {
                format!("{first:x}")
            } else {
                format!("{first:x}-{last:x}")
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A face to measure letters in.
pub(crate) enum SampleOf {
    /// A standard face, by its base font name.
    Standard(String),
    Embedded(Arc<EmbeddedFont>),
}

/// A face's letters, each as a small picture of its ink and where that ink
/// sits against the pen.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FaceShapes {
    letters: HashMap<char, LetterShape>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct LetterShape {
    /// How far the pen moves after the letter, in ems.
    advance: f32,
    /// The ink's left, bottom, right and top, in ems from the pen, up
    /// positive.
    ink: [f32; 4],
    /// The ink, `SIDE` rows of `SIDE` cells from the top, a bit per cell.
    cells: [u16; SIDE],
}

/// The size letters are measured at, and how finely: an em is this many
/// points drawn at `MEASURE_SCALE` pixels a point.
const MEASURE_SIZE: f64 = 40.0;
const MEASURE_SCALE: f32 = 2.0;

impl FaceShapes {
    /// Draw each letter of [`SHAPED`] the face has and record its ink.
    pub(crate) fn measure(face: SampleOf) -> Option<FaceShapes> {
        let letters: Vec<char> = SHAPED
            .chars()
            .filter(|character| match &face {
                SampleOf::Standard(_) => true,
                SampleOf::Embedded(font) => font.glyph_for(*character as u32).is_some(),
            })
            .collect();
        if letters.is_empty() {
            return None;
        }
        let words: Vec<String> = letters.iter().map(char::to_string).collect();
        let texts: Vec<&str> = words.iter().map(String::as_str).collect();
        let size = MEASURE_SIZE;
        let pitch = 3.0 * size;
        let width = size * 4.0;
        let sample = match &face {
            SampleOf::Standard(name) => super::writer::SampleFace::Standard(name),
            SampleOf::Embedded(font) => super::writer::SampleFace::Embedded(font.clone()),
        };
        let pdf = super::writer::text_sample_pdf(&texts, sample, size, width, pitch).ok()?;
        let drawn = super::raster::render_page(&pdf, 0, MEASURE_SCALE).ok()?;
        let (columns, rows) = (drawn.width as usize, drawn.height as usize);
        if columns == 0 || rows == 0 || drawn.pixels.len() < columns * rows * 4 {
            return None;
        }
        let height = pitch * (texts.len() + 1) as f64;
        let across = columns as f64 / width;
        let down = rows as f64 / height;
        let inked = |x: usize, y: usize| {
            let at = (y * columns + x) * 4;
            let pixel = &drawn.pixels[at..at + 4];
            let luma = 0.299 * f64::from(pixel[0])
                + 0.587 * f64::from(pixel[1])
                + 0.114 * f64::from(pixel[2]);
            f64::from(pixel[3]) - luma > 60.0
        };
        let advances: Vec<f64> = letters
            .iter()
            .map(|character| advance_of(&face, *character))
            .collect();
        let mut out = HashMap::new();
        for (index, character) in letters.iter().enumerate() {
            let baseline = pitch * (index + 1) as f64;
            let top = ((baseline - 1.5 * size) * down).floor().max(0.0) as usize;
            let bottom = (((baseline + 1.5 * size) * down).ceil() as usize).min(rows);
            let ink_columns: Vec<usize> = (0..columns)
                .filter(|&x| (top..bottom).any(|y| inked(x, y)))
                .collect();
            let ink_rows: Vec<usize> = (top..bottom)
                .filter(|&y| ink_columns.iter().any(|&x| inked(x, y)))
                .collect();
            let (Some(&left), Some(&right), Some(&upper), Some(&lower)) = (
                ink_columns.first(),
                ink_columns.last(),
                ink_rows.first(),
                ink_rows.last(),
            ) else {
                continue;
            };
            let em = |points: f64| (points / size) as f32;
            let ink = [
                em(left as f64 / across - size),
                em(baseline - (lower + 1) as f64 / down),
                em((right + 1) as f64 / across - size),
                em(baseline - upper as f64 / down),
            ];
            // Each cell is inked where enough of the pixels under it are: a
            // third, so a hairline a cell wide still shows.
            let (box_columns, box_rows) = (right + 1 - left, lower + 1 - upper);
            let mut cells = [0u16; SIDE];
            for (row, bits) in cells.iter_mut().enumerate() {
                let y0 = upper + row * box_rows / SIDE;
                let y1 = (upper + (row + 1) * box_rows / SIDE).max(y0 + 1);
                for column in 0..SIDE {
                    let x0 = left + column * box_columns / SIDE;
                    let x1 = (left + (column + 1) * box_columns / SIDE).max(x0 + 1);
                    let mut ink = 0usize;
                    let mut all = 0usize;
                    for y in y0..y1.min(lower + 1) {
                        for x in x0..x1.min(right + 1) {
                            all += 1;
                            ink += usize::from(inked(x, y));
                        }
                    }
                    if all > 0 && ink * 3 >= all {
                        *bits |= 1 << column;
                    }
                }
            }
            out.insert(
                *character,
                LetterShape {
                    advance: (advances[index] / 1000.0) as f32,
                    ink,
                    cells,
                },
            );
        }
        (!out.is_empty()).then_some(FaceShapes { letters: out })
    }

    /// `text` put together from these letters, stretched onto a grid of
    /// `columns` × `rows` the way a drawing of the word is stretched onto the
    /// scan's pixels of it: its ink box to the grid. `None` when a letter has
    /// no picture here.
    pub(crate) fn word_cells(&self, text: &str, columns: usize, rows: usize) -> Option<Vec<bool>> {
        if columns == 0 || rows == 0 {
            return None;
        }
        let mut placed: Vec<([f32; 4], &LetterShape)> = Vec::new();
        let mut pen = 0.0f32;
        for character in text.chars() {
            if character.is_whitespace() {
                pen += self.letters.get(&'n').map_or(0.3, |n| n.advance * 0.5);
                continue;
            }
            let letter = self.letters.get(&character)?;
            placed.push((
                [
                    pen + letter.ink[0],
                    letter.ink[1],
                    pen + letter.ink[2],
                    letter.ink[3],
                ],
                letter,
            ));
            pen += letter.advance;
        }
        let first = placed.first()?;
        let mut bounds = first.0;
        for (ink, _) in &placed {
            bounds[0] = bounds[0].min(ink[0]);
            bounds[1] = bounds[1].min(ink[1]);
            bounds[2] = bounds[2].max(ink[2]);
            bounds[3] = bounds[3].max(ink[3]);
        }
        let (width, height) = (bounds[2] - bounds[0], bounds[3] - bounds[1]);
        if width <= 0.0 || height <= 0.0 {
            return None;
        }
        let mut cells = Vec::with_capacity(columns * rows);
        for row in 0..rows {
            let y = bounds[3] - (row as f32 + 0.5) / rows as f32 * height;
            for column in 0..columns {
                let x = bounds[0] + (column as f32 + 0.5) / columns as f32 * width;
                let inked = placed.iter().any(|(ink, letter)| {
                    if x < ink[0] || x >= ink[2] || y < ink[1] || y >= ink[3] {
                        return false;
                    }
                    let cell_x = (((x - ink[0]) / (ink[2] - ink[0])) * SIDE as f32) as usize;
                    let cell_y = (((ink[3] - y) / (ink[3] - ink[1])) * SIDE as f32) as usize;
                    letter.cells[cell_y.min(SIDE - 1)] & (1 << cell_x.min(SIDE - 1)) != 0
                });
                cells.push(inked);
            }
        }
        Some(cells)
    }

    /// Whether every visible character of `text` has a picture here.
    pub(crate) fn has_all(&self, text: &str) -> bool {
        text.chars()
            .filter(|character| !character.is_whitespace())
            .all(|character| self.letters.contains_key(&character))
    }

    fn encode(&self, out: &mut Vec<u8>) {
        let mut letters: Vec<(&char, &LetterShape)> = self.letters.iter().collect();
        letters.sort_by_key(|(character, _)| **character);
        out.push(letters.len() as u8);
        let thousandths =
            |value: f32| ((value * 1000.0).round() as i32).clamp(-32768, 32767) as i16;
        for (character, letter) in letters {
            out.extend_from_slice(&(*character as u32).to_le_bytes());
            out.extend_from_slice(&thousandths(letter.advance).to_le_bytes());
            for value in letter.ink {
                out.extend_from_slice(&thousandths(value).to_le_bytes());
            }
            for row in letter.cells {
                out.extend_from_slice(&row.to_le_bytes());
            }
        }
    }

    fn decode(bytes: &[u8], at: &mut usize) -> Option<FaceShapes> {
        let take = |at: &mut usize, count: usize| -> Option<&[u8]> {
            let slice = bytes.get(*at..*at + count)?;
            *at += count;
            Some(slice)
        };
        let count = *take(at, 1)?.first()? as usize;
        let mut letters = HashMap::with_capacity(count);
        for _ in 0..count {
            let scalar = u32::from_le_bytes(take(at, 4)?.try_into().ok()?);
            let mut value = || -> Option<f32> {
                Some(f32::from(i16::from_le_bytes(take(at, 2)?.try_into().ok()?)) / 1000.0)
            };
            let advance = value()?;
            let ink = [value()?, value()?, value()?, value()?];
            let mut cells = [0u16; SIDE];
            for row in cells.iter_mut() {
                *row = u16::from_le_bytes(take(at, 2)?.try_into().ok()?);
            }
            letters.insert(
                char::from_u32(scalar)?,
                LetterShape {
                    advance,
                    ink,
                    cells,
                },
            );
        }
        Some(FaceShapes { letters })
    }
}

/// How far the pen moves after `character` in `face`, in thousandths of an
/// em.
fn advance_of(face: &SampleOf, character: char) -> f64 {
    match face {
        SampleOf::Standard(name) => super::standard::StandardFace::from_base_font(name)
            .and_then(|standard| {
                super::font::Font::standard(standard)
                    .reverse_map()
                    .get(&character.to_string())
                    .map(|code| standard.width(*code))
            })
            .unwrap_or(500.0),
        SampleOf::Embedded(font) => font
            .glyph_for(character as u32)
            .map(|glyph| font.advance(glyph))
            .unwrap_or(500.0),
    }
}

/// Every face's letter shapes, as the catalogue carries them: deflated
/// records of an id and its letters.
#[cfg(test)]
fn encode_shapes(shapes: &[(String, FaceShapes)]) -> Result<Vec<u8>> {
    let records: Vec<(String, Vec<u8>)> = shapes
        .iter()
        .map(|(id, face)| {
            let mut encoded = Vec::new();
            face.encode(&mut encoded);
            (id.clone(), encoded)
        })
        .collect();
    pack_shapes(&records)
}

fn decode_shapes(bytes: &[u8]) -> Result<HashMap<String, FaceShapes>> {
    let mut out = HashMap::new();
    if bytes.is_empty() {
        return Ok(out);
    }
    let mut raw = Vec::new();
    flate2::read::ZlibDecoder::new(bytes)
        .read_to_end(&mut raw)
        .map_err(|error| CoreError::Decode(format!("font library shapes: {error}")))?;
    let mut at = 0usize;
    while at < raw.len() {
        let length = raw
            .get(at..at + 2)
            .map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]) as usize)
            .ok_or_else(|| CoreError::Decode("font library shapes end early".to_string()))?;
        at += 2;
        let id = raw
            .get(at..at + length)
            .and_then(|bytes| std::str::from_utf8(bytes).ok())
            .ok_or_else(|| CoreError::Decode("font library shapes end early".to_string()))?
            .to_string();
        at += length;
        let shapes = FaceShapes::decode(&raw, &mut at)
            .ok_or_else(|| CoreError::Decode(format!("font library shapes of {id} end early")))?;
        out.insert(id, shapes);
    }
    Ok(out)
}

/// For `examples/fontlibrary.rs`: measure a face's letters and give them back
/// encoded, with the characters it has.
pub fn measure_for_catalogue(program: &[u8]) -> Result<(String, Vec<u8>)> {
    let font = Arc::new(EmbeddedFont::parse(program.to_vec())?);
    let covers = format_ranges(&ranges_of(&font));
    let shapes = FaceShapes::measure(SampleOf::Embedded(font))
        .ok_or_else(|| CoreError::Encode("no letter of the face could be drawn".to_string()))?;
    let mut encoded = Vec::new();
    shapes.encode(&mut encoded);
    Ok((covers, encoded))
}

/// For `examples/fontlibrary.rs`: the standard faces' letters, encoded.
pub fn measure_standard_for_catalogue(base_font: &str) -> Option<Vec<u8>> {
    let shapes = FaceShapes::measure(SampleOf::Standard(base_font.to_string()))?;
    let mut encoded = Vec::new();
    shapes.encode(&mut encoded);
    Some(encoded)
}

/// For `examples/fontlibrary.rs`: records made by the two functions above,
/// deflated as the catalogue carries them.
pub fn pack_shapes(records: &[(String, Vec<u8>)]) -> Result<Vec<u8>> {
    let mut raw = Vec::new();
    for (id, encoded) in records {
        let name = id.as_bytes();
        raw.extend_from_slice(&(name.len() as u16).to_le_bytes());
        raw.extend_from_slice(name);
        raw.extend_from_slice(encoded);
    }
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    encoder
        .write_all(&raw)
        .map_err(|error| CoreError::Encode(error.to_string()))?;
    encoder
        .finish()
        .map_err(|error| CoreError::Encode(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_read_back_as_written() {
        let ranges = vec![(0x20, 0x7e), (0xa0, 0x17f), (0x2013, 0x2013)];
        assert_eq!(parse_ranges(&format_ranges(&ranges)), ranges);
    }

    #[test]
    fn letter_shapes_read_back_as_written() {
        let mut letters = HashMap::new();
        let mut cells = [0u16; SIDE];
        cells[3] = 0b1010_0000_1111_0001;
        letters.insert(
            'Q',
            LetterShape {
                advance: 0.612,
                ink: [0.05, -0.1, 0.58, 0.71],
                cells,
            },
        );
        let shapes = FaceShapes { letters };
        let packed = encode_shapes(&[("Some Face:400".to_string(), shapes.clone())]).unwrap();
        let read = decode_shapes(&packed).unwrap();
        assert_eq!(read.get("Some Face:400"), Some(&shapes));
    }
}
