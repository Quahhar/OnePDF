//! The fonts text falls back on when a document's own fonts cannot draw it.
//!
//! # Any character, from the fonts the device already has
//!
//! A PDF's fonts are nearly always subsets holding only the characters the
//! document already used, and the standard fonts every reader supplies are
//! Western European only. So retyping an amount with a currency sign the
//! producer never used, a name with a letter from another alphabet, or a line
//! in another script needs a font from somewhere else.
//!
//! Nothing here names a character, a script or a font file. The fonts are the
//! ones registered with the document, then the ones the operating system itself
//! falls back on, in the order its own font configuration lists them, and a
//! character goes to the first of those with a glyph for it. That is how the
//! phone draws the same character in every other app.
//!
//! # Loaded when a character needs one
//!
//! A phone has a couple of hundred font files, some of them twenty megabytes.
//! None is read until a character reaches it, and each is read at most once in
//! the life of the process.
//!
//! A host with no font files of its own, a browser, hands over a loader for
//! each face instead of a path ([`SystemFonts::from_loaders`]), and the face is
//! fetched the same way: when a character first reaches it, and once.
//!
//! # One character, several languages
//!
//! Chinese, Japanese and Korean share codepoints for characters their readers
//! draw differently. When the text being written shows which language it is:
//! kana, or hangul: a face the configuration tags with that language is tried
//! before its first choice.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use quick_xml::events::Event;
use quick_xml::Reader;

use crate::core::error::Result;

use super::embed::{EmbeddedFont, FontSubset, ShapedGlyph};
use super::library::{FontLibrary, LibraryFace};
use super::object::{Object, ObjectId};

/// Fonts to fall back on, most preferred first.
#[derive(Clone)]
pub struct FontSet {
    /// Fonts registered with the document, the most recent first.
    registered: Vec<Arc<EmbeddedFont>>,
    /// The device's fonts, consulted after those.
    system: Option<&'static SystemFonts>,
    /// The open fonts text can be set in by name, once fetched. Never fallen
    /// back on for a character: a blackletter fetched for one heading must not
    /// start drawing the accents of every other paragraph.
    library: Option<&'static FontLibrary>,
}

impl Default for FontSet {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for FontSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FontSet")
            .field(
                "registered",
                &self
                    .registered
                    .iter()
                    .map(|font| font.key())
                    .collect::<Vec<_>>(),
            )
            .field("system", &self.system.map_or(0, SystemFonts::len))
            .field(
                "library",
                &self.library.map_or(0, |library| library.families().len()),
            )
            .finish()
    }
}

impl FontSet {
    /// The device's fonts, with nothing registered yet.
    pub fn new() -> Self {
        FontSet {
            registered: Vec::new(),
            system: Some(SystemFonts::installed()),
            library: Some(FontLibrary::current()),
        }
    }

    /// Nothing registered, and `system` in place of the device's fonts.
    pub fn with_system(system: &'static SystemFonts) -> Self {
        FontSet {
            registered: Vec::new(),
            system: Some(system),
            library: Some(FontLibrary::current()),
        }
    }

    /// Exactly these fonts, in this order: not the device's, and no library.
    pub fn only(fonts: impl IntoIterator<Item = EmbeddedFont>) -> Self {
        FontSet {
            registered: fonts.into_iter().map(Arc::new).collect(),
            system: None,
            library: None,
        }
    }

    /// The open font library this set can reach, when it has one.
    pub fn library(&self) -> Option<&'static FontLibrary> {
        self.library
    }

    /// The library's face of `family` nearest a style, fetched or not: by
    /// the family's own name, or by the name of a commercial family it is
    /// drawn to the widths of when `alike` is set.
    pub fn library_face(
        &self,
        family: &str,
        bold: bool,
        italic: bool,
        alike: bool,
    ) -> Option<&'static LibraryFace> {
        let library = self.library?;
        let found = if alike {
            library.family(family)
        } else {
            library.family_named(family)
        }?;
        found.face_for(bold, italic)
    }

    /// Put a font ahead of every other. A face already in the set moves to the
    /// front rather than appearing twice.
    pub fn register(&mut self, font: EmbeddedFont) {
        let key = font.key();
        self.registered.retain(|known| known.key() != key);
        self.registered.insert(0, Arc::new(font));
    }

    /// The first font with a glyph for `character`.
    pub fn for_char(&self, character: char, hint: Hint) -> Option<Arc<EmbeddedFont>> {
        self.find(hint, |font| font.glyph_for(character as u32).is_some())
    }

    /// The first font with a glyph for every character of `text`, for a piece
    /// of text that has to be drawn in one face.
    pub fn for_text(&self, text: &str) -> Option<Arc<EmbeddedFont>> {
        self.find(Hint::of(text), |font| font.covers(text))
    }

    /// Whether every visible character of `text` can be drawn by some font,
    /// not necessarily the same one.
    pub fn covers_each(&self, text: &str) -> bool {
        let hint = Hint::of(text);
        text.chars()
            .filter(|character| !character.is_whitespace())
            .all(|character| self.for_char(character, hint).is_some())
    }

    /// The face a canvas object was measured with, by its
    /// [`EmbeddedFont::key`].
    pub fn by_key(&self, key: &str) -> Option<Arc<EmbeddedFont>> {
        self.registered
            .iter()
            .find(|font| font.key() == key)
            .cloned()
            .or_else(|| self.system.and_then(|system| system.by_key(key)))
            .or_else(|| self.library.and_then(|library| library.by_key(key)))
    }

    /// The faces text is set in by default, rather than fallen back on for a
    /// character: every face registered with the document, then the device's
    /// own default face.
    pub fn default_faces(&self) -> Vec<Arc<EmbeddedFont>> {
        let mut faces = self.registered.clone();
        faces.extend(self.system.and_then(SystemFonts::default_face));
        faces
    }

    /// The faces registered with the document, most recent first: the ones a
    /// host handed over, which are the ones it can offer by name.
    ///
    /// The device's own fonts are not among them. A phone has hundreds, each
    /// of which would have to be read from disk to learn its family, so they
    /// are reached a character at a time instead, and a host that wants one
    /// by name registers it.
    /// A face of a kind, for text that names a family this device does not
    /// have: registered fonts first, by what their own programs say, then the
    /// device's styled faces. `None` when there is no face of that class.
    pub fn styled(&self, class: FaceClass, bold: bool, italic: bool) -> Option<Arc<EmbeddedFont>> {
        let registered = self
            .registered
            .iter()
            .filter_map(|font| {
                let style = super::face::program_style(super::face::ProgramKind::Sfnt, &font.data);
                let found = if style.fixed_pitch.unwrap_or(font.is_fixed_pitch) {
                    FaceClass::Monospace
                } else if style.serif.unwrap_or(false) {
                    FaceClass::Serif
                } else {
                    FaceClass::SansSerif
                };
                (found == class).then(|| {
                    let weight_miss = u32::from((style.weight.unwrap_or(400) >= 600) != bold) * 2;
                    let slant_miss = u32::from(style.italic.unwrap_or(false) != italic);
                    (weight_miss + slant_miss, font)
                })
            })
            .min_by_key(|(distance, _)| *distance)
            .map(|(_, font)| font.clone());
        registered.or_else(|| self.system?.styled_face(class, bold, italic))
    }

    pub fn registered(&self) -> impl Iterator<Item = &Arc<EmbeddedFont>> {
        self.registered.iter()
    }

    /// A registered face of a family, by the family's name stripped to its
    /// letters and digits and lowercased. The nearest style when that exact
    /// weight and slant are not registered.
    pub fn registered_named(
        &self,
        normalized: &str,
        bold: bool,
        italic: bool,
    ) -> Option<&Arc<EmbeddedFont>> {
        self.registered
            .iter()
            .filter_map(|font| {
                let style = super::face::program_style(super::face::ProgramKind::Sfnt, &font.data)
                    .or(super::face::name_style(&font.postscript_name));
                let family = style.family?;
                let plain: String = family
                    .chars()
                    .filter(|character| character.is_alphanumeric())
                    .flat_map(char::to_lowercase)
                    .collect();
                (plain == normalized).then(|| {
                    let distance = u8::from((style.weight.unwrap_or(400) >= 600) != bold)
                        + u8::from(style.italic.unwrap_or(false) != italic);
                    (distance, font)
                })
            })
            .min_by_key(|(distance, _)| *distance)
            .map(|(_, font)| font)
    }

    fn find(
        &self,
        hint: Hint,
        wanted: impl Fn(&EmbeddedFont) -> bool,
    ) -> Option<Arc<EmbeddedFont>> {
        if let Some(font) = self.registered.iter().find(|font| wanted(font)) {
            return Some(font.clone());
        }
        self.system?.find(hint, &wanted)
    }
}

/// What the text being written says about its language, where that changes
/// which face should draw it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Hint {
    language: Option<&'static str>,
}

impl Hint {
    /// Kana is only ever Japanese and hangul only ever Korean, so either one
    /// anywhere in the text settles how its shared characters should look.
    /// Text with neither says nothing, and the configuration's order stands.
    pub fn of(text: &str) -> Self {
        let language = text.chars().find_map(|character| match character as u32 {
            0x3040..=0x30FF | 0x31F0..=0x31FF | 0xFF66..=0xFF9F => Some("ja"),
            0x1100..=0x11FF | 0x3130..=0x318F | 0xA960..=0xA97F | 0xAC00..=0xD7AF => Some("ko"),
            _ => None,
        });
        Hint { language }
    }
}

/// The fonts the operating system falls back on, in its own order.
pub struct SystemFonts {
    faces: Vec<SystemFace>,
    /// Faces text asks for by style rather than by character: the bold and
    /// italic of the default family, a serif, a monospace. Not part of the
    /// fallback chain: a character never lands in a bold face because the
    /// regular one lacked it.
    styled: Vec<SystemFace>,
}

/// What a platform's font configuration says a face is, so a face can be
/// chosen by style without reading every file to find out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeclaredStyle {
    /// 100–900: 400 regular, 700 bold.
    pub weight: u16,
    pub italic: bool,
    pub serif: bool,
    pub monospace: bool,
}

/// The kind of face text asks for when it names one this device does not have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FaceClass {
    #[default]
    SansSerif,
    Serif,
    Monospace,
}

struct SystemFace {
    source: FaceSource,
    index: u32,
    /// The BCP-47 tags the configuration gives the face's family.
    languages: Vec<String>,
    /// For a styled face, what the configuration says it is.
    style: Option<DeclaredStyle>,
    font: OnceLock<Option<Arc<EmbeddedFont>>>,
}

/// Fetches a face's font program, or says it cannot.
pub type FaceLoader = Arc<dyn Fn() -> Option<Vec<u8>> + Send + Sync>;

/// Where a face's program is read from.
enum FaceSource {
    File(PathBuf),
    /// A host's own way of fetching it, under a name that tells two apart.
    Loader {
        name: String,
        load: FaceLoader,
    },
}

impl FaceSource {
    fn read(&self) -> Option<Vec<u8>> {
        match self {
            FaceSource::File(path) => std::fs::read(path).ok(),
            FaceSource::Loader { load, .. } => load(),
        }
    }

    fn same(&self, other: &FaceSource) -> bool {
        match (self, other) {
            (FaceSource::File(a), FaceSource::File(b)) => a == b,
            (FaceSource::Loader { name: a, .. }, FaceSource::Loader { name: b, .. }) => a == b,
            _ => false,
        }
    }
}

impl SystemFace {
    fn font(&self) -> Option<Arc<EmbeddedFont>> {
        self.font
            .get_or_init(|| {
                let bytes = self.source.read()?;
                // A face that cannot be embedded: a colour bitmap font with no
                // outlines, or one whose licence forbids it: is passed over as
                // though it were not installed.
                EmbeddedFont::parse_face(bytes, self.index)
                    .ok()
                    .map(Arc::new)
            })
            .clone()
    }

    fn speaks(&self, language: &str) -> bool {
        self.languages.iter().any(|tag| {
            tag == language
                || tag
                    .strip_prefix(language)
                    .is_some_and(|rest| rest.starts_with('-'))
        })
    }
}

static INSTALLED: OnceLock<SystemFonts> = OnceLock::new();

impl SystemFonts {
    /// The device's fonts, discovered the first time anything asks.
    pub fn installed() -> &'static SystemFonts {
        INSTALLED.get_or_init(Self::discover)
    }

    /// Use these as the device's fonts instead of discovering them.
    ///
    /// Takes effect only before anything has asked for the device's fonts, and
    /// says whether it did.
    pub fn install(fonts: SystemFonts) -> bool {
        INSTALLED.set(fonts).is_ok()
    }

    pub fn none() -> Self {
        SystemFonts {
            faces: Vec::new(),
            styled: Vec::new(),
        }
    }

    /// Faces given as a file, the face's place in it, and the languages it is
    /// for, most preferred first.
    pub fn from_faces(faces: impl IntoIterator<Item = (PathBuf, u32, Vec<String>)>) -> Self {
        Self::from_sources(
            faces
                .into_iter()
                .map(|(path, index, languages)| (FaceSource::File(path), index, languages)),
        )
    }

    /// Faces a host fetches itself: a name for each, the loader that fetches
    /// its file, the face's place in that file, and the languages it is for,
    /// most preferred first. Nothing is fetched until a character needs it.
    pub fn from_loaders(
        faces: impl IntoIterator<Item = (String, FaceLoader, u32, Vec<String>)>,
    ) -> Self {
        Self::from_sources(faces.into_iter().map(|(name, load, index, languages)| {
            (FaceSource::Loader { name, load }, index, languages)
        }))
    }

    fn from_sources(faces: impl IntoIterator<Item = (FaceSource, u32, Vec<String>)>) -> Self {
        let mut out: Vec<SystemFace> = Vec::new();
        for (source, index, languages) in faces {
            if out
                .iter()
                .any(|known| known.source.same(&source) && known.index == index)
            {
                continue;
            }
            out.push(SystemFace {
                source,
                index,
                languages,
                style: None,
                font: OnceLock::new(),
            });
        }
        SystemFonts {
            faces: out,
            styled: Vec::new(),
        }
    }

    /// Add faces chosen by style: a family's bold and italic, a serif, a
    /// monospace: given as a file, the face's place in it, and what it is.
    pub fn with_styled_faces(
        mut self,
        faces: impl IntoIterator<Item = (PathBuf, u32, DeclaredStyle)>,
    ) -> Self {
        for (path, index, style) in faces {
            self.push_styled(FaceSource::File(path), index, style);
        }
        self
    }

    /// The same, for faces a host fetches itself. Nothing is fetched until
    /// text asks for that style.
    pub fn with_styled_loaders(
        mut self,
        faces: impl IntoIterator<Item = (String, FaceLoader, u32, DeclaredStyle)>,
    ) -> Self {
        for (name, load, index, style) in faces {
            self.push_styled(FaceSource::Loader { name, load }, index, style);
        }
        self
    }

    fn push_styled(&mut self, source: FaceSource, index: u32, style: DeclaredStyle) {
        if self
            .styled
            .iter()
            .any(|known| known.source.same(&source) && known.index == index)
        {
            return;
        }
        self.styled.push(SystemFace {
            source,
            index,
            languages: Vec::new(),
            style: Some(style),
            font: OnceLock::new(),
        });
    }

    /// The face nearest a style: the right class first, then the right
    /// weight, then the right slant. Only the chosen face is read. `None` when
    /// nothing of that class is declared: the caller falls back to the
    /// default face and draws the weight and slant itself.
    pub fn styled_face(
        &self,
        class: FaceClass,
        bold: bool,
        italic: bool,
    ) -> Option<Arc<EmbeddedFont>> {
        let class_of = |style: &DeclaredStyle| {
            if style.monospace {
                FaceClass::Monospace
            } else if style.serif {
                FaceClass::Serif
            } else {
                FaceClass::SansSerif
            }
        };
        let mut candidates: Vec<(u32, &SystemFace)> = self
            .styled
            .iter()
            .filter_map(|face| {
                let style = face.style?;
                (class_of(&style) == class).then(|| {
                    let weight_miss = u32::from((style.weight >= 600) != bold) * 2;
                    let slant_miss = u32::from(style.italic != italic);
                    (weight_miss + slant_miss, face)
                })
            })
            .collect();
        candidates.sort_by_key(|(distance, _)| *distance);
        candidates.into_iter().find_map(|(_, face)| face.font())
    }

    pub fn len(&self) -> usize {
        self.faces.len()
    }

    /// Each face read from a file, as its file, its place in that file, and
    /// the languages it is for, most preferred first, without reading any of
    /// the files.
    pub fn faces(&self) -> impl Iterator<Item = (&Path, u32, &[String])> + '_ {
        self.faces.iter().filter_map(|face| match &face.source {
            FaceSource::File(path) => Some((path.as_path(), face.index, face.languages.as_slice())),
            FaceSource::Loader { .. } => None,
        })
    }

    pub fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }

    /// The face unlabelled text is set in: the first the configuration lists.
    pub fn default_face(&self) -> Option<Arc<EmbeddedFont>> {
        self.faces.first()?.font()
    }

    /// Android lists its fonts in XML: Android 15 moved the fallback chain into
    /// its own file, and earlier versions keep everything in `fonts.xml`.
    #[cfg(target_os = "android")]
    fn discover() -> Self {
        for config in ["/system/etc/font_fallback.xml", "/system/etc/fonts.xml"] {
            if let Ok(xml) = std::fs::read_to_string(config) {
                let fonts = Self::from_android_config(&xml, Path::new("/system/fonts"));
                if !fonts.is_empty() {
                    return fonts;
                }
            }
        }
        Self::none()
    }

    /// Everywhere else the engine draws only with fonts it is given, so a test
    /// run on a developer's machine behaves exactly as on a clean checkout.
    #[cfg(not(target_os = "android"))]
    fn discover() -> Self {
        Self::none()
    }

    /// Read an Android font configuration.
    ///
    /// The first family is the default, the face unlabelled text is drawn in.
    /// The families without a name are the fallback chain, in the order a
    /// character that the default cannot draw tries them. Named families after
    /// the first are styles an app asks for by name: serif, monospace,
    /// cursive, and are not part of the chain. From each family the upright
    /// regular face is taken, since that is what fallback text is set in.
    pub fn from_android_config(xml: &str, directory: &Path) -> Self {
        struct Family {
            named: bool,
            name: Option<String>,
            /// Weight and slant of each face, by file and index.
            styles: HashMap<(String, u32), (u16, bool)>,
            languages: Vec<String>,
            /// File, face index, and whether the face is upright regular.
            fonts: Vec<(String, u32, bool)>,
        }

        let mut reader = Reader::from_reader(xml.as_bytes());
        reader.config_mut().trim_text(true);
        let mut buffer = Vec::new();
        let mut families: Vec<Family> = Vec::new();
        let mut family: Option<Family> = None;
        // The face a `<font>` element describes, until its file name is read.
        let mut font: Option<(u32, bool, u16, bool)> = None;

        loop {
            match reader.read_event_into(&mut buffer) {
                Ok(Event::Start(element)) => match element.local_name().as_ref() {
                    b"family" => {
                        family = Some(Family {
                            named: attribute(&element, b"name").is_some(),
                            name: attribute(&element, b"name"),
                            styles: HashMap::new(),
                            languages: attribute(&element, b"lang")
                                .map(|tags| {
                                    tags.split([',', ' '])
                                        .filter(|tag| !tag.is_empty())
                                        .map(str::to_string)
                                        .collect()
                                })
                                .unwrap_or_default(),
                            fonts: Vec::new(),
                        });
                    }
                    b"font" => {
                        let index = attribute(&element, b"index")
                            .and_then(|value| value.parse().ok())
                            .unwrap_or(0);
                        let weight = attribute(&element, b"weight")
                            .and_then(|value| value.parse::<u16>().ok())
                            .unwrap_or(400);
                        let upright = attribute(&element, b"style").as_deref() != Some("italic");
                        font = Some((index, weight == 400 && upright, weight, !upright));
                    }
                    _ => {}
                },
                Ok(Event::Text(text)) => {
                    if let (Some((index, regular, weight, italic)), Some(family)) =
                        (font.take(), family.as_mut())
                    {
                        let file = String::from_utf8_lossy(text.as_ref()).trim().to_string();
                        if !file.is_empty() {
                            family.styles.insert((file.clone(), index), (weight, italic));
                            family.fonts.push((file, index, regular));
                        }
                    }
                }
                Ok(Event::End(element)) => match element.local_name().as_ref() {
                    b"family" => families.extend(family.take()),
                    b"font" => font = None,
                    _ => {}
                },
                Ok(Event::Eof) | Err(_) => break,
                _ => {}
            }
            buffer.clear();
        }

        // The first family's every weight and slant, and every named family:
        // `serif`, `monospace` and the rest: are what text asks for by
        // style. Android names its generic families with the CSS words, which
        // is what says which is which.
        let styled: Vec<(PathBuf, u32, DeclaredStyle)> = families
            .iter()
            .enumerate()
            .filter(|(place, family)| *place == 0 || family.named)
            .flat_map(|(_, family)| {
                let name = family.name.as_deref().unwrap_or("sans-serif");
                let serif = name.split('-').any(|part| part == "serif") && !name.contains("sans");
                let monospace = name.contains("mono");
                family.fonts.iter().filter_map(move |(file, index, _)| {
                    let (weight, italic) = family.styles.get(&(file.clone(), *index)).copied()?;
                    Some((
                        directory.join(file),
                        *index,
                        DeclaredStyle {
                            weight,
                            italic,
                            serif,
                            monospace,
                        },
                    ))
                })
            })
            .collect();

        let chain = families
            .iter()
            .enumerate()
            .filter(|(place, family)| *place == 0 || !family.named)
            .filter_map(|(_, family)| {
                let (file, index, _) = family
                    .fonts
                    .iter()
                    .find(|(_, _, regular)| *regular)
                    .or_else(|| family.fonts.first())?;
                Some((directory.join(file), *index, family.languages.clone()))
            });
        Self::from_faces(chain).with_styled_faces(styled)
    }

    fn find(
        &self,
        hint: Hint,
        wanted: &impl Fn(&EmbeddedFont) -> bool,
    ) -> Option<Arc<EmbeddedFont>> {
        if let Some(language) = hint.language {
            let preferred = self
                .faces
                .iter()
                .filter(|face| face.speaks(language))
                .find_map(|face| face.font().filter(|font| wanted(font)));
            if preferred.is_some() {
                return preferred;
            }
        }
        self.faces
            .iter()
            .find_map(|face| face.font().filter(|font| wanted(font)))
    }

    fn by_key(&self, key: &str) -> Option<Arc<EmbeddedFont>> {
        // A key comes from a face that drew something, which this process has
        // nearly always read already, so the faces in memory are asked first.
        self.faces
            .iter()
            .filter_map(|face| face.font.get().cloned().flatten())
            .find(|font| font.key() == key)
            .or_else(|| {
                self.faces
                    .iter()
                    .find_map(|face| face.font().filter(|font| font.key() == key))
            })
    }
}

/// What a save's fonts were written as: each face's font object by its key, and
/// every object the subsets need.
pub type WrittenFonts = (HashMap<String, ObjectId>, Vec<(ObjectId, Object)>);

/// The fonts one save draws with, and what it has drawn in each.
///
/// Made for a save and dropped with it. Every piece of text the save writes
/// through a fallback face is encoded here, so once the pages and marks are
/// planned each face's subset holds exactly the glyphs they drew.
pub struct SaveFonts<'a> {
    set: &'a FontSet,
    subsets: RefCell<Vec<FontSubset>>,
    /// Codes new text drew through the document's own fonts that those fonts
    /// do not declare yet, with the text each stands for, by font key. The
    /// save declares them in the fonts themselves.
    undeclared: RefCell<BTreeMap<String, BTreeMap<u32, String>>>,
}

impl<'a> SaveFonts<'a> {
    pub fn new(set: &'a FontSet) -> Self {
        SaveFonts {
            set,
            subsets: RefCell::new(Vec::new()),
            undeclared: RefCell::new(BTreeMap::new()),
        }
    }

    /// Note codes a document font draws that it does not declare yet.
    pub(crate) fn declare(&self, key: &str, codes: impl IntoIterator<Item = (u32, String)>) {
        let mut undeclared = self.undeclared.borrow_mut();
        let entry = undeclared.entry(key.to_string()).or_default();
        for (code, text) in codes {
            entry.entry(code).or_insert(text);
        }
    }

    /// Every code this save has to declare, by font key.
    pub(crate) fn undeclared(&self) -> BTreeMap<String, BTreeMap<u32, String>> {
        self.undeclared.borrow().clone()
    }

    pub fn set(&self) -> &'a FontSet {
        self.set
    }

    /// Encode glyphs `font` draws, numbered for this save's subset of it.
    pub fn encode(&self, font: &Arc<EmbeddedFont>, glyphs: &[ShapedGlyph]) -> Vec<u8> {
        let key = font.key();
        let mut subsets = self.subsets.borrow_mut();
        let at = match subsets.iter().position(|subset| subset.font().key() == key) {
            Some(at) => at,
            None => {
                subsets.push(FontSubset::new(font.clone()));
                subsets.len() - 1
            }
        };
        subsets[at].encode(glyphs)
    }

    /// Write the subset of every face something was drawn with, and say which
    /// object each face's font is, by its key.
    pub fn write(&self, next: &mut u32) -> Result<WrittenFonts> {
        let mut ids = HashMap::new();
        let mut objects = Vec::new();
        for subset in self
            .subsets
            .borrow()
            .iter()
            .filter(|subset| !subset.is_empty())
        {
            let (id, written) = subset.to_pdf_objects(next)?;
            ids.insert(subset.font().key(), id);
            objects.extend(written);
        }
        Ok((ids, objects))
    }
}

fn attribute(element: &quick_xml::events::BytesStart<'_>, name: &[u8]) -> Option<String> {
    element.attributes().flatten().find_map(|attribute| {
        (attribute.key.local_name().as_ref() == name)
            .then(|| String::from_utf8_lossy(&attribute.value).into_owned())
    })
}
