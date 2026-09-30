//! Which faces a converted document is set in.
//!
//! An Office file names its fonts, Calibri, Times New Roman, Consolas, and
//! the device converting it rarely has them. What the file also says, through
//! its own font table, theme or cell styles, is what *kind* of face each one
//! is: a serif, a sans serif, a monospace. That is what decides the face used
//! here, from the fonts the engine already falls back on (the phone's own, or
//! the ones the site serves), with the file's bold and italic kept.
//!
//! Faces are loaded into the render core's [`FontStack`] only as the text
//! needs them: the styles it asks for, and a face for every character the
//! rest cannot draw, so converting an English letter never downloads an
//! Arabic font, and converting an Arabic one does.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::codec::pdf::embed::EmbeddedFont;
use crate::codec::pdf::fontset::{FaceClass, FontSet, Hint};
use crate::render::{FontFamily, FontStack};

pub struct Typeset {
    pub fonts: FontStack,
    set: FontSet,
    loaded: HashSet<String>,
    faces: Vec<Arc<EmbeddedFont>>,
    /// The family each class resolved to, once asked for.
    classes: HashMap<FaceClass, String>,
}

impl Typeset {
    pub fn new(set: FontSet) -> Self {
        Typeset {
            fonts: FontStack::empty(),
            set,
            loaded: HashSet::new(),
            faces: Vec::new(),
            classes: HashMap::new(),
        }
    }

    /// Whether any face at all is available to set text in.
    pub fn has_faces(&self) -> bool {
        !self.faces.is_empty()
    }

    /// Load the faces for text asking for these styles, and a face for every
    /// character of `text` the others cannot draw.
    pub fn prepare(&mut self, styles: &[(FaceClass, bool, bool)], text: &str) {
        for face in self.set.default_faces() {
            self.load(&face);
        }
        let mut wanted: Vec<(FaceClass, bool, bool)> = styles.to_vec();
        wanted.sort_by_key(|(class, bold, italic)| (*class as u8, *bold, *italic));
        wanted.dedup();
        for (class, bold, italic) in wanted {
            // The regular face of a class names the family its generic
            // resolves to, so it is found first.
            let regular = self.set.styled(class, false, false);
            if let Some(regular) = &regular {
                self.load(regular);
                if let Some(family) = self.fonts.family_of_face(&regular.postscript_name) {
                    self.classes.entry(class).or_insert(family);
                }
            }
            if bold || italic {
                if let Some(styled) = self.set.styled(class, bold, italic) {
                    self.load(&styled);
                }
            }
        }
        // Whatever class has no face of its own falls back to the default one.
        if let Some(default) = self.faces.first().cloned() {
            if let Some(family) = self.fonts.family_of_face(&default.postscript_name) {
                for class in [FaceClass::SansSerif, FaceClass::Serif, FaceClass::Monospace] {
                    self.classes.entry(class).or_insert_with(|| family.clone());
                }
            }
        }
        self.fonts.set_generic_families(
            self.classes.get(&FaceClass::SansSerif).map(String::as_str),
            self.classes.get(&FaceClass::Serif).map(String::as_str),
            self.classes.get(&FaceClass::Monospace).map(String::as_str),
        );

        let hint = Hint::of(text);
        let mut seen = HashSet::new();
        for character in text.chars() {
            if character.is_whitespace() || character.is_control() || !seen.insert(character) {
                continue;
            }
            if self.faces.iter().any(|face| face.glyph_for(character as u32).is_some()) {
                continue;
            }
            if let Some(face) = self.set.for_char(character, hint) {
                self.load(&face);
            }
        }
    }

    fn load(&mut self, face: &Arc<EmbeddedFont>) {
        if self.loaded.insert(face.key()) {
            self.fonts.load_font_data(face.data.clone());
            self.faces.push(face.clone());
        }
    }

    /// The family text naming `requested` is set in: that family when this
    /// device has it, otherwise the face standing in for its class.
    pub fn family(&self, requested: Option<&str>, class: FaceClass) -> FontFamily {
        if let Some(name) = requested.filter(|name| !name.is_empty()) {
            if self.fonts.has_family(name) {
                return FontFamily::Named(name.to_string());
            }
        }
        match class {
            FaceClass::SansSerif => FontFamily::SansSerif,
            FaceClass::Serif => FontFamily::Serif,
            FaceClass::Monospace => FontFamily::Monospace,
        }
    }
}

/// The class a font name belongs to when the file says nothing more about
/// it: the words a family name uses for itself. Only the generic words CSS
/// and every font catalogue share are read, never a list of font names.
pub fn class_from_name(name: &str) -> Option<FaceClass> {
    let lower = name.to_ascii_lowercase();
    if lower.contains("mono") {
        Some(FaceClass::Monospace)
    } else if lower.contains("sans") {
        Some(FaceClass::SansSerif)
    } else if lower.contains("serif") {
        Some(FaceClass::Serif)
    } else {
        None
    }
}
