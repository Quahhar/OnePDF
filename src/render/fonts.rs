//! Font discovery and the shaping context.
//!
//! Wraps cosmic-text's [`FontSystem`], which owns the font database, the shaper
//! and its caches. It is deliberately *not* global: a `FontStack` is passed in
//! explicitly so tests can run against a known set of fonts rather than
//! whatever happens to be installed on the machine.

use cosmic_text::{fontdb, FontSystem};

/// A font family request, resolved against the database at layout time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FontFamily {
    SansSerif,
    Serif,
    Monospace,
    Cursive,
    Fantasy,
    /// A specific family by name, e.g. "Calibri" from a DOCX.
    Named(String),
}

impl FontFamily {
    pub(crate) fn as_cosmic(&self) -> cosmic_text::Family<'_> {
        match self {
            FontFamily::SansSerif => cosmic_text::Family::SansSerif,
            FontFamily::Serif => cosmic_text::Family::Serif,
            FontFamily::Monospace => cosmic_text::Family::Monospace,
            FontFamily::Cursive => cosmic_text::Family::Cursive,
            FontFamily::Fantasy => cosmic_text::Family::Fantasy,
            FontFamily::Named(name) => cosmic_text::Family::Name(name),
        }
    }
}

/// Owns the font database and shaping caches.
///
/// Construction is expensive: scanning system fonts touches the filesystem ,
/// so build one per app, not per layout.
pub struct FontStack {
    system: FontSystem,
}

impl FontStack {
    /// Load the fonts installed on this device.
    pub fn with_system_fonts() -> Self {
        Self {
            system: FontSystem::new(),
        }
    }

    /// An empty database, for embedding a known font set.
    ///
    /// This is what tests and deterministic rendering want: layout results
    /// should not change because a machine happens to have a different font
    /// installed. It is also the path for documents that carry embedded fonts.
    pub fn empty() -> Self {
        Self::empty_for_language("en-US")
    }

    /// The same, told which language it is shaping.
    ///
    /// `SHIP.md` task 17. The language is not cosmetic to a shaper. Han
    /// unification gives Chinese, Japanese and Korean the *same codepoints* for
    /// characters their readers draw differently: 直, 骨, 今 among hundreds ,
    /// so a stack told `en-US` picks whichever CJK face sorts first and shows a
    /// Japanese document in Chinese letterforms. It is the writing-system
    /// equivalent of rendering English in blackletter: readable, and visibly
    /// not the language it claims to be.
    ///
    /// Takes a BCP-47 tag, `ja`, `zh-Hans`, `ko`, `ar`, which is exactly what
    /// [`crate::core::locale::Locale::tag`] holds.
    pub fn empty_for_language(language: &str) -> Self {
        Self {
            system: FontSystem::new_with_locale_and_db(
                language.to_string(),
                fontdb::Database::new(),
            ),
        }
    }

    /// The fonts installed on this device, shaped for a particular language.
    pub fn with_system_fonts_for_language(language: &str) -> Self {
        let mut database = fontdb::Database::new();
        database.load_system_fonts();
        Self {
            system: FontSystem::new_with_locale_and_db(language.to_string(), database),
        }
    }

    /// The language this stack shapes for.
    pub fn language(&self) -> &str {
        self.system.locale()
    }

    /// Add a font from memory: an embedded face from a DOCX/PPTX package, or
    /// a bundled fallback shipped with the app.
    pub fn load_font_data(&mut self, data: Vec<u8>) {
        self.system.db_mut().load_font_data(data);
    }

    /// Add every font under a directory.
    pub fn load_font_dir(&mut self, path: impl AsRef<std::path::Path>) {
        self.system.db_mut().load_fonts_dir(path);
    }

    pub fn face_count(&self) -> usize {
        self.system.db().len()
    }

    /// Distinct family names available, sorted, for a font picker.
    pub fn families(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .system
            .db()
            .faces()
            .flat_map(|face| face.families.iter().map(|(name, _)| name.clone()))
            .collect();
        names.sort();
        names.dedup();
        names
    }

    /// Whether a family can be resolved, so the UI can mark a document's
    /// requested font as missing instead of silently substituting.
    pub fn has_family(&self, family: &str) -> bool {
        self.system
            .db()
            .faces()
            .any(|face| face.families.iter().any(|(name, _)| name == family))
    }

    /// The program of the face a laid-out run was drawn with, and its index in
    /// a collection, by the PostScript name its `FontRef` carries: what a PDF
    /// writer embeds so the glyph numbers layout chose draw the same glyphs.
    pub fn face_program(&self, post_script_name: &str) -> Option<(Vec<u8>, u32)> {
        let database = self.system.db();
        let face = database
            .faces()
            .find(|face| face.post_script_name == post_script_name)?;
        database.with_face_data(face.id, |data, index| (data.to_vec(), index))
    }

    /// The family a loaded face belongs to, by its PostScript name.
    pub fn family_of_face(&self, post_script_name: &str) -> Option<String> {
        self.system
            .db()
            .faces()
            .find(|face| face.post_script_name == post_script_name)
            .and_then(|face| face.families.first().map(|(name, _)| name.clone()))
    }

    /// Name the faces the generic families resolve to, so text asking for
    /// "a serif" or "a monospace" finds the face that was loaded for it.
    pub fn set_generic_families(
        &mut self,
        sans_serif: Option<&str>,
        serif: Option<&str>,
        monospace: Option<&str>,
    ) {
        let database = self.system.db_mut();
        if let Some(name) = sans_serif {
            database.set_sans_serif_family(name);
        }
        if let Some(name) = serif {
            database.set_serif_family(name);
        }
        if let Some(name) = monospace {
            database.set_monospace_family(name);
        }
    }

    pub(crate) fn system_mut(&mut self) -> &mut FontSystem {
        &mut self.system
    }

    /// Look up the metadata a [`super::display_list::FontRef`] needs.
    pub(crate) fn describe(&self, id: fontdb::ID) -> Option<(String, String, u16, bool)> {
        let face = self.system.db().face(id)?;
        let family = face
            .families
            .first()
            .map(|(name, _)| name.clone())
            .unwrap_or_else(|| face.post_script_name.clone());
        Some((
            family,
            face.post_script_name.clone(),
            face.weight.0,
            face.style != fontdb::Style::Normal,
        ))
    }
}

impl Default for FontStack {
    fn default() -> Self {
        Self::with_system_fonts()
    }
}

impl std::fmt::Debug for FontStack {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FontStack")
            .field("faces", &self.face_count())
            .finish()
    }
}
