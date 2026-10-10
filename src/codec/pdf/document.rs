//! The file layer: cross-reference tables, indirect objects, and the page tree.
//!
//! # Why the cross-reference table is not the whole story
//!
//! A PDF says where its objects are in a table at the end of the file. Three
//! things make that harder than a lookup:
//!
//! 1. **Two formats.** Files up to PDF 1.4 use a text `xref` table; 1.5 and
//!    later may instead store the table as a compressed *cross-reference
//!    stream*, and hybrid files carry both so old readers still work.
//! 2. **Chains.** Every incremental save appends a new table pointing back at
//!    the previous one through `/Prev`. Later tables win; earlier ones fill the
//!    gaps. Reading only the last table finds a fraction of the objects.
//! 3. **Object streams.** Since 1.5, small objects are packed together inside a
//!    compressed `/ObjStm`, so they have no file offset at all: the table
//!    names the container and an index within it.
//!
//! # Damaged files are the normal case
//!
//! PDFs are edited by appending, transferred half-finished, and produced by
//! generators with their own ideas about the spec. A byte-offset table that is
//! even slightly wrong is common enough that every viewer people actually use
//! falls back to **scanning the file for `N G obj`** and rebuilding the table
//! from what it finds. Titan does the same: refusing to open a file that every
//! other reader opens is not a defensible reading of the spec.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use super::crypt;
use super::embed::EmbeddedFont;
use super::face::FaceStyle;
use super::filter::{decode_stream, decode_stream_strict};
use super::object::{Dictionary, Lexer, Object, ObjectId, Stream, Token};
use crate::core::error::{CoreError, Result};

/// Where an object lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Location {
    /// A byte offset into the file.
    InFile(usize),
    /// Packed inside an object stream: (container object number, index).
    InStream(u32, u32),
    /// Newest xref entry says this object number is free. It must still claim
    /// the number so an older live generation cannot be resurrected.
    Free,
}

/// A parsed PDF file.
pub struct PdfDocument {
    /// The file exactly as it arrived. Kept so a save can append rather than
    /// rewrite: see [`super::PdfCodec`].
    pub data: Vec<u8>,
    pub trailer: Dictionary,
    objects: HashMap<ObjectId, Object>,
    /// Includes free entries, which are deliberately absent from `objects`.
    /// Allocating below one of those numbers could reuse it at generation 0
    /// and collide with references retained in an older revision.
    max_xref_object_number: u32,
    /// True when the cross-reference table was unusable and the objects were
    /// recovered by scanning. Worth surfacing: the file is damaged.
    pub recovered: bool,
    /// Where the newest cross-reference section starts, for an incremental
    /// update's `/Prev`.
    pub last_xref_offset: Option<usize>,
    /// The newest section is a cross-reference *stream*. An update to such a
    /// file has to append one too: a classic table appended to a 1.5 file is
    /// outside the spec, and readers that follow it strictly see the update as
    /// not being there at all.
    pub xref_is_stream: bool,
    /// How to read this file's strings and streams, when it is encrypted.
    ///
    /// Applied as each *file* object is parsed, so everything downstream:
    /// object streams included: sees plaintext. Objects unpacked *from* an
    /// object stream are deliberately not decrypted again: the container they
    /// came out of already was.
    decryptor: Option<crypt::Decryptor>,
    /// What each embedded font program says about its face, read the first
    /// time a font needs it. Every page and form that uses a font loads it
    /// again, and a program can be megabytes to inflate.
    faces: Mutex<HashMap<ObjectId, FaceStyle>>,
    /// Each embedded TrueType program, parsed the first time a font needs to
    /// know what it draws; `None` for one that will not parse.
    programs: Mutex<HashMap<ObjectId, Option<Arc<EmbeddedFont>>>>,
    /// Each `/ToUnicode` map, parsed the first time a font needs it. mPDF
    /// writes one range across all 65,536 two-byte codes, and loading every
    /// font again on every page and in every form parsed it each time: a
    /// fourteen-page report took half a minute to open.
    to_unicode: Mutex<HashMap<ObjectId, Arc<HashMap<u32, String>>>>,
}

impl PdfDocument {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        Self::parse_with_password(bytes, "")
    }

    /// Parse a PDF with its user password.
    ///
    /// The password has to enter before any file object is loaded: strings and
    /// streams are ciphertext, including the object streams that may contain
    /// most of the document's dictionaries. Keeping this beside `parse`
    /// prevents callers from accidentally decrypting only the text layer and
    /// then saving an incoherent mixture of plaintext and ciphertext.
    pub fn parse_with_password(bytes: &[u8], password: &str) -> Result<Self> {
        if !looks_like_pdf(bytes) {
            return Err(CoreError::Decode(
                "not a PDF: the file does not begin with %PDF-".to_string(),
            ));
        }

        let mut document = PdfDocument {
            data: bytes.to_vec(),
            trailer: Dictionary::new(),
            objects: HashMap::new(),
            max_xref_object_number: 0,
            recovered: false,
            last_xref_offset: read_startxref(bytes),
            xref_is_stream: false,
            decryptor: None,
            faces: Mutex::new(HashMap::new()),
            programs: Mutex::new(HashMap::new()),
            to_unicode: Mutex::new(HashMap::new()),
        };
        document.xref_is_stream = document
            .last_xref_offset
            .map(|offset| !starts_with_xref_keyword(bytes, offset))
            .unwrap_or(false);

        // The table is the fast path; the scan is the one that always works.
        let ordered = read_xref_chain(bytes).unwrap_or_default();
        let known_free_numbers = ordered.free_numbers.clone();
        document.max_xref_object_number = ordered.max_object_number;
        document.recovered = !ordered.complete;
        if !ordered.locations.is_empty() {
            document.trailer = ordered.trailer;
            // Before anything else is read: a protected file's strings and
            // streams are ciphertext, and parsing them as though they were not
            // yields binary noise that looks exactly like a broken parser.
            document.decryptor =
                build_decryptor(bytes, &document.trailer, &ordered.locations, password)?;
            document.load(bytes, &ordered.locations);
            let size_is_representable = document
                .trailer
                .get("Size")
                .and_then(Object::as_i64)
                .is_some_and(|size| (1..=u32::MAX as i64).contains(&size));
            if !size_is_representable || document.max_xref_object_number == u32::MAX {
                document.recovered = true;
            }
        }

        let stale_startxref = document
            .last_xref_offset
            .is_some_and(|offset| has_newer_xref_section(bytes, offset));
        if stale_startxref {
            // The last startxref points at an older valid revision. Following
            // it would make later objects silently disappear; scan the whole
            // file for viewing and mark it non-editable until repaired.
            // These tombstones belong to the stale revision; a later revision
            // may legitimately have reused one of their object numbers.
            document.rebuild_by_scanning(bytes, &HashSet::new());
        } else if !document.is_usable() {
            document.rebuild_by_scanning(bytes, &known_free_numbers);
        }

        // An encrypted file that reached here without a decryptor was recovered
        // by scanning, which skips the step that builds one.
        if document.trailer.contains("Encrypt") && document.decryptor.is_none() {
            return Err(CoreError::Decode(
                "this PDF is encrypted and its cross-reference table could not be read, so the encryption dictionary could not be found"
                    .to_string(),
            ));
        }

        if document.catalog().is_none() {
            return Err(CoreError::Decode(
                "this PDF has no document catalogue, so it has no pages to read".to_string(),
            ));
        }

        Ok(document)
    }

    /// Whether the loaded objects are enough to find pages.
    fn is_usable(&self) -> bool {
        let Some(root) = self.catalog().and_then(|catalog| catalog.get("Pages")) else {
            return false;
        };
        self.page_tree_is_usable(root, &mut HashSet::new(), 0)
    }

    fn page_tree_is_usable(
        &self,
        node: &Object,
        visited: &mut HashSet<ObjectId>,
        depth: usize,
    ) -> bool {
        if depth > 64 {
            return false;
        }
        if let Some(id) = node.as_reference() {
            if !visited.insert(id) {
                return false;
            }
        }
        let Some(dict) = self.resolve(node).as_dict() else {
            return false;
        };
        let kids = self.resolve_in(dict, "Kids").and_then(Object::as_array);
        if dict.type_name() == Some("Page") || (kids.is_none() && dict.contains("Contents")) {
            return true;
        }
        let Some(kids) = kids else {
            return false;
        };
        kids.iter()
            .all(|kid| self.page_tree_is_usable(kid, visited, depth + 1))
    }

    fn load(&mut self, bytes: &[u8], locations: &HashMap<ObjectId, Location>) {
        let mut file_objects: Vec<(ObjectId, usize)> = locations
            .iter()
            .filter_map(|(id, location)| match location {
                Location::InFile(offset) => Some((*id, *offset)),
                _ => None,
            })
            .collect();
        file_objects.sort_by_key(|(id, offset)| (*offset, *id));

        // Load scalar objects before streams. A stream's /Length may be an
        // indirect reference to an object physically after it; parsing in a
        // HashMap's arbitrary order otherwise makes its boundary random.
        for (id, offset) in &file_objects {
            let Some(parsed) = parse_indirect_object_standalone(bytes, *offset) else {
                continue;
            };
            if parsed.id == *id && parsed.object.as_stream().is_none() {
                self.insert_from_file(*id, parsed.object);
            }
        }

        // The first stream pass makes object-stream containers available.
        // Their packed integers may themselves be indirect /Length values for
        // ordinary streams, so those streams are parsed once more afterwards.
        self.load_file_objects(bytes, &file_objects, false);

        let mut containers: HashMap<u32, HashMap<u32, u32>> = HashMap::new();
        for (id, location) in locations {
            if let Location::InStream(container, index) = location {
                containers
                    .entry(*container)
                    .or_default()
                    .insert(id.0, *index);
            }
        }
        let mut containers: Vec<(u32, HashMap<u32, u32>)> = containers.into_iter().collect();
        containers.sort_by_key(|(container, _)| *container);
        for (container, allowed) in &containers {
            if !self.load_object_stream(*container, Some(allowed), true) {
                self.recovered = true;
            }
        }

        self.load_file_objects(bytes, &file_objects, true);

        // Discard anything obtained from a provisional container parse before
        // unpacking the now-final container bytes.
        for (_, allowed) in &containers {
            for number in allowed.keys() {
                self.objects.remove(&(*number, 0));
            }
        }
        for (container, allowed) in &containers {
            if !self.load_object_stream(*container, Some(allowed), true) {
                self.recovered = true;
            }
        }
        for (_, allowed) in &containers {
            if allowed
                .keys()
                .any(|number| !self.objects.contains_key(&(*number, 0)))
            {
                self.recovered = true;
            }
        }
    }

    fn load_file_objects(
        &mut self,
        bytes: &[u8],
        file_objects: &[(ObjectId, usize)],
        require_trusted_stream_boundary: bool,
    ) {
        for (id, offset) in file_objects {
            let Some(parsed) = parse_indirect_object(bytes, *offset, self) else {
                if require_trusted_stream_boundary {
                    self.recovered = true;
                }
                continue;
            };
            if parsed.id != *id {
                if require_trusted_stream_boundary {
                    self.recovered = true;
                }
                continue;
            }
            if require_trusted_stream_boundary && !parsed.trusted_stream_boundary {
                self.recovered = true;
            }
            self.insert_from_file(*id, parsed.object);
        }
    }

    /// Unpack an `/ObjStm`: a compressed stream holding many small objects.
    fn load_object_stream(
        &mut self,
        container: u32,
        allowed: Option<&HashMap<u32, u32>>,
        strict: bool,
    ) -> bool {
        let Some(object) = self.get((container, 0)).cloned() else {
            return false;
        };
        let Some(stream) = object.as_stream() else {
            return false;
        };
        let decoded = if strict {
            decode_stream_strict(stream)
        } else {
            decode_stream(stream)
        };
        let Ok(decoded) = decoded else {
            return false;
        };
        if decoded.is_image() {
            return false;
        }

        let Some(count) = self
            .resolve_in(&stream.dict, "N")
            .and_then(|value| value.as_i64())
            .filter(|value| *value >= 0)
            .and_then(|value| usize::try_from(value).ok())
        else {
            return false;
        };
        let Some(first) = self
            .resolve_in(&stream.dict, "First")
            .and_then(|value| value.as_i64())
            .filter(|value| *value >= 0)
            .and_then(|value| usize::try_from(value).ok())
            .filter(|first| *first <= decoded.data.len())
        else {
            return false;
        };
        // Every pair needs at least two one-byte integers and separating
        // whitespace. Bounding by the decoded size avoids trusting /N with an
        // attacker-controlled allocation.
        if count > decoded.data.len() / 3 {
            return false;
        }

        // The header is `count` pairs of (object number, relative offset).
        let mut header = Lexer::new(&decoded.data);
        let mut pairs = Vec::with_capacity(count);
        for _ in 0..count {
            let number = header.read_object().as_i64();
            let offset = header.read_object().as_i64();
            match (number, offset) {
                (Some(number), Some(offset))
                    if (0..=u32::MAX as i64).contains(&number) && offset >= 0 =>
                {
                    let Some(offset) = usize::try_from(offset)
                        .ok()
                        .and_then(|offset| first.checked_add(offset))
                    else {
                        return false;
                    };
                    pairs.push((number as u32, offset));
                }
                _ => return false,
            }
        }
        if header.position > first {
            return false;
        }

        let mut loaded = HashSet::new();
        for (index, (number, offset)) in pairs.into_iter().enumerate() {
            let Ok(index) = u32::try_from(index) else {
                return false;
            };
            if offset >= decoded.data.len() {
                return false;
            }
            if allowed.is_some_and(|allowed| allowed.get(&number) != Some(&index)) {
                continue;
            }
            let mut lexer = Lexer::at(&decoded.data, offset);
            let object = lexer.read_object();
            // Objects in a stream always have generation 0 (§7.5.7).
            self.insert((number, 0), object);
            loaded.insert(number);
        }
        allowed
            .map(|allowed| allowed.keys().all(|number| loaded.contains(number)))
            .unwrap_or(true)
    }

    /// Rebuild the object table by scanning for `N G obj`.
    fn rebuild_by_scanning(&mut self, bytes: &[u8], known_free_numbers: &HashSet<u32>) {
        self.recovered = true;
        self.objects.clear();
        self.trailer = Dictionary::new();
        let mut found: HashMap<u32, (ObjectId, usize)> = HashMap::new();

        let mut index = 0usize;
        while let Some(hit) = find(bytes, b"obj", index) {
            index = hit + 3;
            // `obj` must be a whole token, and preceded by two integers.
            if bytes
                .get(hit + 3)
                .is_some_and(|b| super::object::is_regular(*b))
            {
                continue;
            }
            let Some(start) = scan_back_for_object_header(bytes, hit) else {
                continue;
            };
            let mut lexer = Lexer::at(bytes, start);
            let Some(number) = lexer.read_object().as_i64() else {
                continue;
            };
            let Some(generation) = lexer.read_object().as_i64() else {
                continue;
            };
            if !(0..=u32::MAX as i64).contains(&number)
                || generation < 0
                || generation > u16::MAX as i64
            {
                continue;
            }
            found.insert(number as u32, ((number as u32, generation as u16), start));
        }
        for number in known_free_numbers {
            found.remove(number);
        }

        // Later definitions win: an incrementally saved file repeats object
        // numbers, and the last copy in the file is the current one.
        let mut found: Vec<(ObjectId, usize)> = found.into_values().collect();
        found.sort_by_key(|(_, offset)| *offset);
        for (id, offset) in found {
            if let Some(parsed) = parse_indirect_object(bytes, offset, self) {
                let id = if parsed.id.0 == id.0 { id } else { parsed.id };
                self.insert_from_file(id, parsed.object);
            }
        }

        // Object streams found by the scan hold objects the scan cannot see.
        let containers: Vec<u32> = self
            .objects
            .iter()
            .filter(|(_, object)| {
                object
                    .as_dict()
                    .and_then(Dictionary::type_name)
                    .map(|name| name == "ObjStm")
                    .unwrap_or(false)
            })
            .map(|((number, _), _)| *number)
            .collect();
        for container in containers {
            self.load_object_stream(container, None, false);
        }
        self.objects
            .retain(|(number, _), _| !known_free_numbers.contains(number));

        self.recover_trailer(bytes);
    }

    /// Find a `/Root` when the trailer is missing or unreadable.
    fn recover_trailer(&mut self, bytes: &[u8]) {
        // A `trailer` keyword anywhere in the file is the first place to look.
        let mut index = 0usize;
        while let Some(hit) = find(bytes, b"trailer", index) {
            index = hit + 7;
            let mut lexer = Lexer::at(bytes, index);
            if let Object::Dictionary(dict) = lexer.read_object() {
                if dict.contains("Root") {
                    for (key, value) in dict.iter() {
                        self.trailer.set(key, value.clone());
                    }
                }
            }
        }
        if self.trailer.contains("Root") {
            return;
        }

        // Otherwise the catalogue is whichever object says `/Type /Catalog`.
        let catalog = self.objects.iter().find(|(_, object)| {
            object
                .as_dict()
                .and_then(Dictionary::type_name)
                .map(|name| name == "Catalog")
                .unwrap_or(false)
        });
        if let Some((id, _)) = catalog {
            self.trailer.set("Root", Object::Reference(*id));
        }
    }

    fn insert(&mut self, id: ObjectId, object: Object) {
        self.objects.insert(id, object);
    }

    /// Insert an object read directly from the file, decrypting it first when
    /// the document is encrypted.
    fn insert_from_file(&mut self, id: ObjectId, mut object: Object) {
        if let Some(decryptor) = &self.decryptor {
            decryptor.decrypt_one(id, &mut object);
        }
        self.objects.insert(id, object);
    }

    /// How this file's strings and streams are encrypted, when it is protected.
    ///
    /// Handed to the writer so appended objects are encrypted the same way the
    /// existing ones were.
    pub(crate) fn decryptor(&self) -> Option<&crypt::Decryptor> {
        self.decryptor.as_ref()
    }

    /// Whether the file's strings and streams were encrypted when it was read.
    ///
    /// Still true after decryption: it describes the *file*, which is what a
    /// save has to write back into.
    pub fn is_encrypted(&self) -> bool {
        self.trailer.contains("Encrypt")
    }

    /// The role and advisory capabilities established by the supplied PDF
    /// password. An owner password has full authority regardless of `/P`.
    pub fn security_access(
        &self,
    ) -> Option<(
        super::crypt::PdfAuthentication,
        super::crypt::PdfPermissions,
    )> {
        self.decryptor
            .as_ref()
            .map(|decryptor| (decryptor.authentication(), decryptor.permissions()))
    }

    pub fn get(&self, id: ObjectId) -> Option<&Object> {
        self.objects.get(&id)
    }

    pub fn objects(&self) -> impl Iterator<Item = (ObjectId, &Object)> {
        self.objects.iter().map(|(id, object)| (*id, object))
    }

    /// Follow references until something concrete comes back.
    pub fn resolve<'a>(&'a self, object: &'a Object) -> &'a Object {
        let mut current = object;
        // A malformed file can make references point at each other.
        for _ in 0..32 {
            match current {
                Object::Reference(id) => match self.get(*id) {
                    Some(next) => current = next,
                    None => return &Object::Null,
                },
                _ => return current,
            }
        }
        &Object::Null
    }

    /// A dictionary entry, resolved.
    ///
    /// The borrow is tied to the document rather than to `dict`: a resolved
    /// value lives in the object table, not in the dictionary that referenced
    /// it, and pretending otherwise stops callers from holding the result while
    /// the dictionary goes out of scope.
    pub fn resolve_in<'a>(&'a self, dict: &'a Dictionary, key: &str) -> Option<&'a Object> {
        let value = dict.get(key)?;
        let resolved = self.resolve(value);
        (!resolved.is_null()).then_some(resolved)
    }

    pub fn catalog(&self) -> Option<&Dictionary> {
        let root = self.trailer.get("Root")?;
        self.resolve(root).as_dict()
    }

    pub fn object_count(&self) -> usize {
        self.objects.len()
    }

    /// The version a reader will apply, as `(major, minor)`.
    ///
    /// The catalog's `/Version` overrides the header, but only upwards: that
    /// is how a file saved incrementally declares a newer feature without
    /// rewriting its first line, which an append-only update cannot touch.
    pub fn effective_version(&self) -> (u8, u8) {
        let header = header_version(&self.data);
        let catalog = self
            .catalog()
            .and_then(|catalog| catalog.get("Version"))
            .and_then(Object::as_name)
            .and_then(|name| {
                let (major, minor) = name.split_once('.')?;
                Some((major.trim().parse().ok()?, minor.trim().parse().ok()?))
            });
        match catalog {
            Some(catalog) if catalog > header => catalog,
            _ => header,
        }
    }

    /// The highest object number in the file, so an update can number its new
    /// objects above every existing one.
    pub fn max_object_number(&self) -> u32 {
        let declared = self
            .trailer
            .get("Size")
            .and_then(Object::as_i64)
            .unwrap_or(0)
            .max(0);
        let declared = u32::try_from(declared).unwrap_or(u32::MAX);
        let seen = self
            .objects
            .keys()
            .map(|(number, _)| *number)
            .max()
            .unwrap_or(0);
        declared
            .saturating_sub(1)
            .max(seen)
            .max(self.max_xref_object_number)
    }

    /// What the font program `id` says about its face, worked out once.
    pub(crate) fn face_style(&self, id: ObjectId, read: impl FnOnce() -> FaceStyle) -> FaceStyle {
        if let Some(known) = self
            .faces
            .lock()
            .ok()
            .and_then(|faces| faces.get(&id).cloned())
        {
            return known;
        }
        let style = read();
        if let Ok(mut faces) = self.faces.lock() {
            faces.insert(id, style.clone());
        }
        style
    }

    /// The font program `id`, parsed once.
    pub(crate) fn font_program(
        &self,
        id: ObjectId,
        read: impl FnOnce() -> Option<Arc<EmbeddedFont>>,
    ) -> Option<Arc<EmbeddedFont>> {
        if let Some(known) = self
            .programs
            .lock()
            .ok()
            .and_then(|programs| programs.get(&id).cloned())
        {
            return known;
        }
        let program = read();
        if let Ok(mut programs) = self.programs.lock() {
            programs.insert(id, program.clone());
        }
        program
    }

    /// The `/ToUnicode` map in stream `id`, parsed once.
    pub(crate) fn to_unicode(
        &self,
        id: ObjectId,
        read: impl FnOnce() -> HashMap<u32, String>,
    ) -> Arc<HashMap<u32, String>> {
        if let Some(known) = self
            .to_unicode
            .lock()
            .ok()
            .and_then(|maps| maps.get(&id).cloned())
        {
            return known;
        }
        let map = Arc::new(read());
        if let Ok(mut maps) = self.to_unicode.lock() {
            maps.insert(id, map.clone());
        }
        map
    }

    /// Decode a stream's content, resolving the stream through a reference if
    /// that is what was given.
    pub fn stream_data(&self, object: &Object) -> Option<Vec<u8>> {
        let stream = self.resolve(object).as_stream()?;
        let decoded = decode_stream(stream).ok()?;
        (!decoded.is_image()).then_some(decoded.data)
    }

    /// Decode a stream only when every filter proves it consumed a complete,
    /// valid payload. Editing code uses this before replacing `/Contents`;
    /// read-only extraction intentionally remains tolerant through
    /// [`PdfDocument::stream_data`].
    pub fn stream_data_strict(&self, object: &Object) -> Result<Vec<u8>> {
        let stream = self.resolve(object).as_stream().ok_or_else(|| {
            CoreError::Decode("a PDF content reference does not resolve to a stream".to_string())
        })?;
        let decoded = decode_stream_strict(stream)?;
        if decoded.is_image() {
            return Err(CoreError::Decode(
                "a PDF content stream resolves to encoded image data".to_string(),
            ));
        }
        Ok(decoded.data)
    }
}

/// Whether the section at `offset` is a classic `xref` table.
fn starts_with_xref_keyword(bytes: &[u8], offset: usize) -> bool {
    let mut lexer = Lexer::at(bytes, offset);
    lexer.eat_keyword("xref")
}

/// `%PDF-` normally starts the file, but a few bytes of junk before it is
/// common enough that the spec itself tells readers to tolerate it.
fn looks_like_pdf(bytes: &[u8]) -> bool {
    let window = &bytes[..bytes.len().min(1024)];
    find(window, b"%PDF-", 0).is_some()
}

/// The version in the `%PDF-x.y` header, as `(major, minor)`.
///
/// Defaults to 1.0 when it cannot be read: assuming the *oldest* version means
/// a feature gate errs towards raising it rather than towards emitting
/// something a reader of that vintage would not understand.
pub fn header_version(bytes: &[u8]) -> (u8, u8) {
    let window = &bytes[..bytes.len().min(1024)];
    let Some(at) = find(window, b"%PDF-", 0) else {
        return (1, 0);
    };
    let rest = &window[at + 5..];
    let mut parts = rest.splitn(2, |byte| *byte == b'.');
    let major = parts
        .next()
        .and_then(|digits| std::str::from_utf8(digits).ok()?.trim().parse().ok());
    let minor = parts.next().and_then(|digits| {
        let end = digits
            .iter()
            .position(|byte| !byte.is_ascii_digit())
            .unwrap_or(digits.len());
        std::str::from_utf8(&digits[..end]).ok()?.parse().ok()
    });
    match (major, minor) {
        (Some(major), Some(minor)) => (major, minor),
        _ => (1, 0),
    }
}

// ---------------------------------------------------------------------------
// Cross-reference tables
// ---------------------------------------------------------------------------

#[derive(Default)]
struct XrefChain {
    locations: HashMap<ObjectId, Location>,
    trailer: Dictionary,
    max_object_number: u32,
    free_numbers: HashSet<u32>,
    complete: bool,
}

/// Read the whole `/Prev` chain, newest first.
fn read_xref_chain(bytes: &[u8]) -> Option<XrefChain> {
    let start = read_startxref(bytes)?;
    let mut locations: HashMap<ObjectId, Location> = HashMap::new();
    let mut claimed_numbers = HashSet::new();
    let mut trailer = Dictionary::new();
    let mut max_object_number = 0;
    let mut complete = true;
    let mut seen: HashSet<usize> = HashSet::new();
    let mut queue = vec![start];

    while let Some(offset) = queue.pop() {
        if offset >= bytes.len() || !seen.insert(offset) {
            complete = false;
            continue;
        }
        let Some((section, dict)) = read_xref_section(bytes, offset) else {
            complete = false;
            continue;
        };
        let hybrid = match dict.get("XRefStm") {
            Some(value) => match value
                .as_i64()
                .filter(|value| *value >= 0)
                .and_then(|value| usize::try_from(value).ok())
                .filter(|value| *value < bytes.len() && seen.insert(*value))
                .and_then(|value| read_xref_section(bytes, value))
            {
                Some(section) => Some(section),
                None => {
                    complete = false;
                    None
                }
            },
            None => None,
        };

        // A hybrid stream is part of the same revision and shadows its classic
        // compatibility table. Merge it before the table, then move to /Prev.
        if let Some((hybrid_section, _)) = &hybrid {
            merge_xref_entries(
                hybrid_section.clone(),
                &mut claimed_numbers,
                &mut locations,
                &mut max_object_number,
            );
        }
        merge_xref_entries(
            section,
            &mut claimed_numbers,
            &mut locations,
            &mut max_object_number,
        );
        for (key, value) in dict.iter() {
            if !trailer.contains(key) {
                trailer.set(key, value.clone());
            }
        }
        if let Some((_, hybrid_dict)) = &hybrid {
            for (key, value) in hybrid_dict.iter() {
                if !trailer.contains(key) {
                    trailer.set(key, value.clone());
                }
            }
        }
        let previous = dict
            .get("Prev")
            .or_else(|| hybrid.as_ref().and_then(|(_, dict)| dict.get("Prev")));
        if let Some(previous) = previous {
            match previous
                .as_i64()
                .filter(|value| *value >= 0)
                .and_then(|value| usize::try_from(value).ok())
            {
                Some(previous) => queue.push(previous),
                None => complete = false,
            }
        }
    }

    let live_numbers: HashSet<u32> = locations.keys().map(|(number, _)| *number).collect();
    let free_numbers = claimed_numbers
        .into_iter()
        .filter(|number| !live_numbers.contains(number))
        .collect();
    (!locations.is_empty()).then_some(XrefChain {
        locations,
        trailer,
        max_object_number,
        free_numbers,
        complete,
    })
}

fn merge_xref_entries(
    section: HashMap<ObjectId, Location>,
    claimed_numbers: &mut HashSet<u32>,
    locations: &mut HashMap<ObjectId, Location>,
    max_object_number: &mut u32,
) {
    for (id, location) in section {
        *max_object_number = (*max_object_number).max(id.0);
        if claimed_numbers.insert(id.0) && !matches!(location, Location::Free) {
            locations.insert(id, location);
        }
    }
}

/// The offset in the `startxref` at the end of the file.
fn read_startxref(bytes: &[u8]) -> Option<usize> {
    let tail_start = bytes.len().saturating_sub(2048);
    let tail = &bytes[tail_start..];
    let hit = rfind(tail, b"startxref")?;
    let mut lexer = Lexer::at(tail, hit + b"startxref".len());
    let offset = lexer.read_object().as_i64()?;
    usize::try_from(offset)
        .ok()
        .filter(|offset| *offset < bytes.len())
}

fn has_newer_xref_section(bytes: &[u8], referenced: usize) -> bool {
    let tail_start = bytes.len().saturating_sub(2048);
    let tail = &bytes[tail_start..];
    let Some(last_startxref) = rfind(tail, b"startxref").map(|at| tail_start + at) else {
        return false;
    };
    let mut cursor = referenced.saturating_add(1);
    while cursor < last_startxref {
        let Some(relative) = find(&bytes[..last_startxref], b"xref", cursor) else {
            break;
        };
        cursor = relative + 4;
        if relative >= 5 && &bytes[relative - 5..relative] == b"start" {
            continue;
        }
        if starts_with_xref_keyword(bytes, relative) && read_xref_section(bytes, relative).is_some()
        {
            return true;
        }
    }

    let mut cursor = referenced.saturating_add(1);
    while cursor < last_startxref {
        let Some(hit) = find(&bytes[..last_startxref], b"obj", cursor) else {
            break;
        };
        cursor = hit + 3;
        let Some(start) = scan_back_for_object_header(bytes, hit) else {
            continue;
        };
        if start <= referenced {
            continue;
        }
        if let Some(parsed) = parse_indirect_object_standalone(bytes, start) {
            if parsed.object.as_dict().and_then(Dictionary::type_name) == Some("XRef") {
                return true;
            }
        }
    }
    false
}

/// One section: either a classic `xref` table or a cross-reference stream.
fn read_xref_section(
    bytes: &[u8],
    offset: usize,
) -> Option<(HashMap<ObjectId, Location>, Dictionary)> {
    let mut lexer = Lexer::at(bytes, offset);
    if lexer.eat_keyword("xref") {
        return read_xref_table(bytes, lexer.position);
    }
    read_xref_stream(bytes, offset)
}

/// The classic table: subsections of `start count`, then 20-byte entries.
fn read_xref_table(
    bytes: &[u8],
    position: usize,
) -> Option<(HashMap<ObjectId, Location>, Dictionary)> {
    let mut lexer = Lexer::at(bytes, position);
    let mut locations = HashMap::new();
    let mut claimed_numbers = HashSet::new();

    loop {
        lexer.skip_space();
        if lexer.eat_keyword("trailer") {
            break;
        }
        let first = lexer.read_object().as_i64()?;
        let count = lexer.read_object().as_i64()?;
        if !(0..=u32::MAX as i64).contains(&first)
            || count < 0
            || first.checked_add(count)? > u32::MAX as i64 + 1
        {
            return None;
        }

        for index in 0..count {
            lexer.skip_space();
            let offset = lexer.read_object().as_i64()?;
            let generation = lexer.read_object().as_i64()?;
            lexer.skip_space();
            let kind = lexer.peek_byte()?;
            lexer.position += 1;

            // Object 0 heads the free list at generation 65535, and Pillow,
            // behind many pictures-to-PDF tools, writes 65536: one past the
            // maximum, which refused the whole table and opened every such
            // file as recovered, so read-only. A free entry's generation
            // names no object that is read, so that one is read as the
            // maximum; any other out of range is still damage.
            let generation = if kind == b'f' && generation == u16::MAX as i64 + 1 {
                u16::MAX as i64
            } else {
                generation
            };
            if !(0..=u16::MAX as i64).contains(&generation) {
                return None;
            }
            let number = u32::try_from(first.checked_add(index)?).ok()?;
            if !claimed_numbers.insert(number) {
                return None;
            }
            let id = (number, generation as u16);
            match kind {
                b'n' if offset > 0 => {
                    let offset = usize::try_from(offset).ok()?;
                    if offset >= bytes.len() {
                        return None;
                    }
                    locations.insert(id, Location::InFile(offset));
                }
                b'f' if offset >= 0 => {
                    locations.insert(id, Location::Free);
                }
                _ => return None,
            }
        }
    }

    let Object::Dictionary(trailer) = lexer.read_object() else {
        return None;
    };
    Some((locations, trailer))
}

/// A cross-reference stream: the same table, binary and compressed.
fn read_xref_stream(
    bytes: &[u8],
    offset: usize,
) -> Option<(HashMap<ObjectId, Location>, Dictionary)> {
    let parsed = parse_indirect_object_standalone(bytes, offset)?;
    if !parsed.trusted_stream_boundary {
        return None;
    }
    let stream = parsed.object.as_stream()?;
    if stream.dict.type_name() != Some("XRef") {
        return None;
    }
    let decoded = decode_stream_strict(stream).ok()?;
    if decoded.is_image() {
        return None;
    }

    // `/W` gives the byte width of each of the three fields.
    let width_objects = stream.dict.get("W")?.as_array()?;
    if width_objects.len() != 3 {
        return None;
    }
    let widths: Vec<usize> = width_objects
        .iter()
        .map(|value| value.as_i64())
        .collect::<Option<Vec<_>>>()?
        .into_iter()
        .map(|value| usize::try_from(value).ok().filter(|width| *width <= 8))
        .collect::<Option<Vec<_>>>()?;
    let row = widths
        .iter()
        .try_fold(0usize, |total, width| total.checked_add(*width))?;
    if row == 0 {
        return None;
    }

    // `/Index` lists (first, count) ranges; without it the range is 0..Size.
    let size = stream.dict.get("Size").and_then(Object::as_i64)?;
    if !(0..=u32::MAX as i64 + 1).contains(&size) {
        return None;
    }
    let index: Vec<i64> = match stream.dict.get("Index").and_then(Object::as_array) {
        Some(items) if !items.is_empty() && items.len() % 2 == 0 => {
            items.iter().map(Object::as_i64).collect::<Option<_>>()?
        }
        Some(_) => return None,
        None => vec![0, size],
    };

    let mut rows = 0usize;
    for pair in index.chunks_exact(2) {
        let (first, count) = (pair[0], pair[1]);
        if !(0..=u32::MAX as i64).contains(&first) || count < 0 {
            return None;
        }
        if first.checked_add(count)? > u32::MAX as i64 + 1 {
            return None;
        }
        rows = rows.checked_add(usize::try_from(count).ok()?)?;
    }
    if rows.checked_mul(row)? != decoded.data.len() {
        return None;
    }

    let mut locations = HashMap::new();
    let mut claimed_numbers = HashSet::new();
    let mut cursor = 0usize;
    for pair in index.chunks_exact(2) {
        let (first, count) = (pair[0], pair[1]);
        for number in 0..count {
            let mut fields = [0u64; 3];
            let mut at = cursor;
            for (slot, width) in fields.iter_mut().zip(widths.iter()) {
                let mut value: u64 = 0;
                for byte in &decoded.data[at..at + width] {
                    value = (value << 8) | *byte as u64;
                }
                // A zero-width first field means "type 1", per §7.5.8.2.
                *slot = value;
                at += width;
            }
            cursor += row;

            let kind = if widths[0] == 0 { 1 } else { fields[0] };
            let object_number = u32::try_from(first.checked_add(number)?).ok()?;
            if !claimed_numbers.insert(object_number) {
                return None;
            }
            match kind {
                0 => {
                    let generation = u16::try_from(fields[2]).ok()?;
                    locations.insert((object_number, generation), Location::Free);
                }
                1 => {
                    let generation = u16::try_from(fields[2]).ok()?;
                    let offset = usize::try_from(fields[1]).ok()?;
                    if offset == 0 || offset >= bytes.len() {
                        return None;
                    }
                    locations.insert((object_number, generation), Location::InFile(offset));
                }
                2 => {
                    let container = u32::try_from(fields[1]).ok()?;
                    let index = u32::try_from(fields[2]).ok()?;
                    locations.insert((object_number, 0), Location::InStream(container, index));
                }
                _ => return None,
            }
        }
    }

    Some((locations, stream.dict.clone()))
}

// ---------------------------------------------------------------------------
// Indirect objects
// ---------------------------------------------------------------------------

/// Read `N G obj … endobj` at `offset`, using `document` to resolve an
/// indirect `/Length`.
/// Build the decryptor for an encrypted file, if it is one.
///
/// The `/Encrypt` dictionary is itself never encrypted, and is normally an
/// indirect reference, so it has to be read on its own before the main load
/// can begin: nothing else in the file can be understood until it is.
fn build_decryptor(
    bytes: &[u8],
    trailer: &Dictionary,
    locations: &HashMap<ObjectId, Location>,
    password: &str,
) -> Result<Option<crypt::Decryptor>> {
    let Some(entry) = trailer.get("Encrypt") else {
        return Ok(None);
    };

    let (dictionary, id) = match entry {
        Object::Reference(id) => {
            let Some(Location::InFile(offset)) = locations.get(id) else {
                return Ok(None);
            };
            let parsed = parse_indirect_object_standalone(bytes, *offset)
                .and_then(|parsed| parsed.object.as_dict().cloned());
            match parsed {
                Some(dictionary) => (dictionary, Some(*id)),
                None => return Ok(None),
            }
        }
        Object::Dictionary(dictionary) => (dictionary.clone(), None),
        _ => return Ok(None),
    };

    // The first half of /ID goes into the key. A file without one is rare and
    // not fatal: the specification allows the identifier to be absent, and the
    // derivation simply has less to chew on.
    let file_id = trailer
        .get("ID")
        .and_then(Object::as_array)
        .and_then(|parts| parts.first())
        .and_then(Object::as_bytes)
        .unwrap_or(&[])
        .to_vec();

    crypt::Decryptor::new(&dictionary, id, &file_id, password).map(Some)
}

fn parse_indirect_object(
    bytes: &[u8],
    offset: usize,
    document: &PdfDocument,
) -> Option<ParsedIndirectObject> {
    parse_indirect_object_with(bytes, offset, Some(document))
}

fn parse_indirect_object_standalone(bytes: &[u8], offset: usize) -> Option<ParsedIndirectObject> {
    parse_indirect_object_with(bytes, offset, None)
}

struct ParsedIndirectObject {
    id: ObjectId,
    object: Object,
    /// Non-stream objects are always trusted. For a stream this is true only
    /// when a declared /Length lands immediately before `endstream`; sentinel
    /// searching is a viewing recovery path, never a safe editing boundary.
    trusted_stream_boundary: bool,
}

fn parse_indirect_object_with(
    bytes: &[u8],
    offset: usize,
    document: Option<&PdfDocument>,
) -> Option<ParsedIndirectObject> {
    if offset >= bytes.len() {
        return None;
    }
    let mut lexer = Lexer::at(bytes, offset);
    let number = lexer.read_object().as_i64()?;
    let generation = lexer.read_object().as_i64()?;
    if !lexer.eat_keyword("obj") {
        return None;
    }
    if !(0..=u32::MAX as i64).contains(&number) || generation < 0 || generation > u16::MAX as i64 {
        return None;
    }
    let id = (number as u32, generation as u16);

    let object = match lexer.next_token() {
        Token::Object(object) => object,
        _ => return None,
    };

    // A dictionary followed by `stream` is a stream object.
    let Object::Dictionary(dict) = object else {
        return Some(ParsedIndirectObject {
            id,
            object,
            trusted_stream_boundary: true,
        });
    };
    if !lexer.eat_keyword("stream") {
        return Some(ParsedIndirectObject {
            id,
            object: Object::Dictionary(dict),
            trusted_stream_boundary: true,
        });
    }
    lexer.skip_stream_eol();
    let start = lexer.position;

    let declared = dict.get("Length").and_then(|length| match length {
        Object::Integer(value) => Some(*value),
        Object::Reference(id) => document
            .and_then(|document| document.get(*id))
            .and_then(Object::as_i64),
        _ => None,
    });

    // A declared length is only believed when `endstream` really follows it.
    // Producers get this wrong often enough, and the consequence, a stream
    // truncated mid-content, is invisible until text goes missing.
    let declared_end = declared
        .filter(|length| *length >= 0)
        .and_then(|length| usize::try_from(length).ok())
        .and_then(|length| start.checked_add(length))
        .filter(|end| *end <= bytes.len() && endstream_follows(bytes, *end));
    let trusted_stream_boundary = declared_end.is_some();
    let end = declared_end
        .or_else(|| find(bytes, b"endstream", start).map(|hit| trim_stream_eol(bytes, start, hit)))
        .unwrap_or(bytes.len());

    let raw = bytes[start..end.min(bytes.len())].to_vec();
    Some(ParsedIndirectObject {
        id,
        object: Object::Stream(Stream { dict, raw }),
        trusted_stream_boundary,
    })
}

/// Whether `endstream` follows, allowing the end-of-line before it.
fn endstream_follows(bytes: &[u8], at: usize) -> bool {
    let mut index = at;
    // Up to two whitespace bytes of EOL, plus slack for sloppy producers.
    while index < bytes.len() && index < at + 4 && super::object::is_whitespace(bytes[index]) {
        index += 1;
    }
    let end = index.saturating_add(b"endstream".len());
    bytes[index..].starts_with(b"endstream")
        && bytes
            .get(end)
            .is_none_or(|byte| !super::object::is_regular(*byte))
}

/// The stream's data ends before the EOL that precedes `endstream`.
fn trim_stream_eol(bytes: &[u8], start: usize, hit: usize) -> usize {
    let mut end = hit;
    if end > start && bytes[end - 1] == b'\n' {
        end -= 1;
    }
    if end > start && bytes[end - 1] == b'\r' {
        end -= 1;
    }
    end
}

/// Walk back from `obj` over `N G ` to the start of the object header.
fn scan_back_for_object_header(bytes: &[u8], at_obj: usize) -> Option<usize> {
    let mut index = at_obj;
    let skip_space = |index: &mut usize| {
        while *index > 0 && super::object::is_whitespace(bytes[*index - 1]) {
            *index -= 1;
        }
    };
    let skip_digits = |index: &mut usize| -> bool {
        let end = *index;
        while *index > 0 && bytes[*index - 1].is_ascii_digit() {
            *index -= 1;
        }
        *index < end
    };

    skip_space(&mut index);
    if !skip_digits(&mut index) {
        return None;
    }
    skip_space(&mut index);
    if !skip_digits(&mut index) {
        return None;
    }
    Some(index)
}

// ---------------------------------------------------------------------------
// Byte searching
// ---------------------------------------------------------------------------

pub(crate) fn find(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || from >= haystack.len() {
        return None;
    }
    haystack[from..]
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|index| from + index)
}

pub(crate) fn rfind(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .rposition(|window| window == needle)
}
