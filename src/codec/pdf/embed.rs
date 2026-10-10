//! Embedding a Unicode font into a PDF.
//!
//! # Why the standard-14 fonts are not enough
//!
//! Everything Titan writes into a PDF today draws through Helvetica with
//! WinAnsi encoding, which covers Western European text and nothing else. That
//! is a real ceiling rather than a cosmetic one: the native OCR engines
//! advertise CJK and Devanagari, so a scanned page can be recognised perfectly
//! and then refuse to save, because the writer has no way to draw the glyphs it
//! was just handed. Substituting `?` or a blank box would turn that into silent
//! data loss, which is the one failure an editor must never have.
//!
//! So a font travels with the document: a Type0/CIDFontType2 with the font
//! program embedded, glyph-indexed through `Identity-H`, and a `/ToUnicode`
//! CMap so the text can be extracted again exactly as it went in.
//!
//! # A subset, not the whole program
//!
//! Only the glyphs a save draws are embedded. The whole program was embedded
//! once, and that was a fair trade for one small Latin face; it is not for the
//! faces a phone falls back on, where a CJK collection is twenty megabytes and
//! every save would carry all of it. Subsetting is done by `subsetter`, which
//! handles the composite-glyph closure and CFF as well as TrueType outlines:
//! the part a hand-written subsetter gets wrong by producing a file that opens
//! fine and renders a hole.
//!
//! # Rights are checked before anything is written
//!
//! `OS/2.fsType` carries the embedding licence. Bit 1 means the font may not be
//! embedded at all, and Titan refuses rather than shipping it inside a document
//! the user may send to someone else.

use std::collections::BTreeMap;
use std::sync::Arc;

use subsetter::GlyphRemapper;

use crate::core::error::{CoreError, Result};

use super::object::{Dictionary, Object, ObjectId, Stream, StringFormat};

/// A parsed, embeddable font program.
#[derive(Debug, Clone)]
pub struct EmbeddedFont {
    /// The font file's bytes, which a save reduces to a subset.
    pub data: Vec<u8>,
    /// Which face of a collection this is; 0 for a file holding one face.
    pub face_index: u32,
    pub outlines: Outlines,
    pub postscript_name: String,
    pub units_per_em: u16,
    pub num_glyphs: u16,
    /// Advance width per glyph, in font units.
    advances: Vec<u16>,
    /// Unicode scalar to glyph index, from the font's own `cmap`.
    cmap: BTreeMap<u32, u16>,
    pub bbox: [i16; 4],
    pub ascent: i16,
    pub descent: i16,
    pub cap_height: i16,
    pub italic_angle: f64,
    pub is_fixed_pitch: bool,
    pub is_symbolic: bool,
    /// `OS/2.fsType`: what the font's licence lets a document do with it.
    pub fs_type: u16,
    /// Where each glyph's outline starts in `glyf`, one entry more than there
    /// are glyphs, for TrueType outlines; `None` for CFF. A subset keeps every
    /// glyph number and empties the glyphs it leaves out, so a glyph with no
    /// bytes here has nothing to draw.
    outline_offsets: Option<Vec<u32>>,
}

/// One shaped glyph, and the text it came from.
///
/// `text` is what `/ToUnicode` must map this glyph back to. It is a string
/// rather than a scalar because one glyph can stand for several characters:
/// a Devanagari conjunct, or a ligature, and extraction has to return all of
/// them, not just the first.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapedGlyph {
    pub glyph_id: u16,
    pub text: String,
}

/// How a face draws its glyphs, which decides how its subset is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outlines {
    /// `glyf` outlines: embedded as `/FontFile2`.
    TrueType,
    /// `CFF ` outlines: embedded as OpenType in `/FontFile3`.
    Cff,
    /// `CFF2` outlines, which PDF has no form for: converted to TrueType as
    /// the subset is made.
    Cff2,
}

impl EmbeddedFont {
    /// Parse and validate a TrueType/OpenType font program: a file holding one
    /// face, or the first face of a collection.
    pub fn parse(data: Vec<u8>) -> Result<Self> {
        Self::parse_face(data, 0)
    }

    /// Parse one face of a font file. `face_index` picks the face in a
    /// collection (`.ttc`), and must be 0 for a file holding a single font.
    pub fn parse_face(data: Vec<u8>, face_index: u32) -> Result<Self> {
        let tables = read_table_directory(&data, face_index)?;

        let head = table(&data, &tables, "head")?;
        if head.len() < 54 {
            return Err(malformed("its head table is truncated"));
        }
        if read_u32(head, 12)? != 0x5F0F_3CF5 {
            return Err(malformed("its head table has the wrong magic number"));
        }
        let units_per_em = read_u16(head, 18)?;
        if !(16..=16384).contains(&units_per_em) {
            return Err(malformed("its units-per-em is outside the legal range"));
        }
        let bbox = [
            read_i16(head, 36)?,
            read_i16(head, 38)?,
            read_i16(head, 40)?,
            read_i16(head, 42)?,
        ];

        let maxp = table(&data, &tables, "maxp")?;
        let num_glyphs = read_u16(maxp, 4)?;
        if num_glyphs == 0 {
            return Err(malformed("it contains no glyphs"));
        }

        let hhea = table(&data, &tables, "hhea")?;
        if hhea.len() < 36 {
            return Err(malformed("its hhea table is truncated"));
        }
        let ascent = read_i16(hhea, 4)?;
        let descent = read_i16(hhea, 6)?;
        let number_of_h_metrics = read_u16(hhea, 34)?;
        if number_of_h_metrics == 0 {
            return Err(malformed("it declares no horizontal metrics"));
        }

        let hmtx = table(&data, &tables, "hmtx")?;
        let advances = read_advances(hmtx, number_of_h_metrics, num_glyphs)?;

        // Embedding rights. Bit 1 is "restricted licence": the font may not be
        // embedded in a document at all.
        let (fs_type, cap_height) = match tables.get("OS/2") {
            Some(_) => {
                let os2 = table(&data, &tables, "OS/2")?;
                if os2.len() < 10 {
                    return Err(malformed("its OS/2 table is truncated"));
                }
                let version = read_u16(os2, 0)?;
                let cap = if version >= 2 && os2.len() >= 90 {
                    read_i16(os2, 88)?
                } else {
                    0
                };
                (read_u16(os2, 8)?, cap)
            }
            None => (0, 0),
        };
        if fs_type & 0x0002 != 0 {
            return Err(CoreError::Encode(
                "this font's licence does not allow it to be embedded in a document, so Titan cannot use it to write text into a PDF"
                    .to_string(),
            ));
        }

        let italic_angle = match tables.get("post") {
            Some(_) => {
                let post = table(&data, &tables, "post")?;
                if post.len() < 12 {
                    return Err(malformed("its post table is truncated"));
                }
                // A fixed 16.16 value.
                read_i32(post, 4)? as f64 / 65536.0
            }
            None => 0.0,
        };
        let is_fixed_pitch = match tables.get("post") {
            Some(_) => {
                let post = table(&data, &tables, "post")?;
                post.len() >= 16 && read_u32(post, 12)? != 0
            }
            None => false,
        };

        // Glyph outlines have to be present in one of their three forms, or the
        // embedded program draws nothing.
        let outlines = if tables.contains_key("glyf") && tables.contains_key("loca") {
            Outlines::TrueType
        } else if tables.contains_key("CFF ") {
            Outlines::Cff
        } else if tables.contains_key("CFF2") {
            Outlines::Cff2
        } else {
            return Err(malformed("it carries no glyph outlines"));
        };

        let cmap_table = table(&data, &tables, "cmap")?;
        let (cmap, is_symbolic) = read_cmap(cmap_table)?;
        if cmap.is_empty() {
            return Err(malformed(
                "its character map is empty, so no text could be drawn with it",
            ));
        }

        let postscript_name = read_postscript_name(&data, &tables).unwrap_or_else(|| {
            // A name is required for the PDF dictionary but is cosmetic; a
            // synthetic one beats refusing an otherwise valid font.
            "TitanEmbedded".to_string()
        });
        let outline_offsets = if outlines == Outlines::TrueType {
            let long = read_i16(head, 50)? != 0;
            let loca = table(&data, &tables, "loca")?;
            let count = num_glyphs as usize + 1;
            let offsets: Option<Vec<u32>> = (0..count)
                .map(|index| {
                    if long {
                        read_u32(loca, index * 4).ok()
                    } else {
                        read_u16(loca, index * 2).ok().map(|half| half as u32 * 2)
                    }
                })
                .collect();
            Some(offsets.ok_or_else(|| malformed("its loca table is shorter than its glyphs"))?)
        } else {
            None
        };

        Ok(EmbeddedFont {
            data,
            face_index,
            outlines,
            postscript_name,
            units_per_em,
            num_glyphs,
            advances,
            cmap,
            bbox,
            ascent,
            descent,
            cap_height,
            italic_angle,
            is_fixed_pitch,
            is_symbolic,
            fs_type,
            outline_offsets,
        })
    }

    /// Whether the face has an outline for this glyph, or is TrueType-less,
    /// and cannot say.
    pub fn glyph_has_outline(&self, glyph: u16) -> bool {
        match &self.outline_offsets {
            Some(offsets) => {
                let at = glyph as usize;
                matches!(
                    (offsets.get(at), offsets.get(at + 1)),
                    (Some(start), Some(end)) if end > start
                )
            }
            None => glyph < self.num_glyphs,
        }
    }

    /// Whether the licence lets text be edited with this face once it is in a
    /// document: installable or editable embedding, not preview-and-print
    /// only, and not limited to bitmaps.
    pub fn allows_editing(&self) -> bool {
        const RESTRICTED: u16 = 0x0002;
        const PREVIEW_AND_PRINT: u16 = 0x0004;
        const EDITABLE: u16 = 0x0008;
        const BITMAP_ONLY: u16 = 0x0200;
        if self.fs_type & BITMAP_ONLY != 0 {
            return false;
        }
        // The usage bits are meant to be exclusive; where a font sets more
        // than one, the least restrictive is the one that applies.
        self.fs_type & EDITABLE != 0 || self.fs_type & (RESTRICTED | PREVIEW_AND_PRINT) == 0
    }

    /// Every character the face maps, with its glyph.
    pub fn characters(&self) -> impl Iterator<Item = (u32, u16)> + '_ {
        self.cmap.iter().map(|(scalar, glyph)| (*scalar, *glyph))
    }

    /// The glyph this font uses for one Unicode scalar, if it has one.
    pub fn glyph_for(&self, scalar: u32) -> Option<u16> {
        self.cmap
            .get(&scalar)
            .copied()
            .filter(|glyph| *glyph < self.num_glyphs)
    }

    /// Advance width in PDF text space (thousandths of an em).
    pub fn advance(&self, glyph: u16) -> f64 {
        let units = self
            .advances
            .get(glyph as usize)
            .or_else(|| self.advances.last())
            .copied()
            .unwrap_or(0);
        units as f64 * 1000.0 / self.units_per_em as f64
    }

    /// Map text onto glyphs, refusing any character this font cannot draw.
    ///
    /// This is the direct `cmap` path. It is exact for scripts whose characters
    /// map one-to-one onto glyphs: Latin, CJK, Hebrew, and Devanagari text
    /// that needs no reordering, and it is where a missing glyph is caught.
    /// Complex scripts that need substitution or reordering go through
    /// [`shape`](crate::codec::pdf::embed::shape) instead.
    pub fn map_text(&self, text: &str) -> Result<Vec<ShapedGlyph>> {
        let mut out = Vec::new();
        for character in text.chars() {
            let Some(glyph_id) = self.glyph_for(character as u32) else {
                return Err(CoreError::Encode(format!(
                    "the chosen font has no glyph for {character:?}, and drawing a blank box in its place would lose the character"
                )));
            };
            out.push(ShapedGlyph {
                glyph_id,
                text: character.to_string(),
            });
        }
        Ok(out)
    }

    /// Whether every character of `text` can be drawn.
    pub fn covers(&self, text: &str) -> bool {
        text.chars().all(|c| self.glyph_for(c as u32).is_some())
    }

    /// A stable name for this face: its PostScript name, and its place in a
    /// collection when it came from one.
    ///
    /// A canvas object drawn with this face carries the key, so the save draws
    /// it with the face it was measured with, whichever fonts are loaded then.
    pub fn key(&self) -> String {
        if self.face_index == 0 {
            self.postscript_name.clone()
        } else {
            format!("{}-{}", self.postscript_name, self.face_index)
        }
    }

    fn descriptor_flags(&self) -> i64 {
        let mut flags = 0i64;
        if self.is_fixed_pitch {
            flags |= 1 << 0;
        }
        // Symbolic and Nonsymbolic are mutually exclusive; exactly one must be
        // set, and a font reached through a Unicode cmap is the nonsymbolic one.
        if self.is_symbolic {
            flags |= 1 << 2;
        } else {
            flags |= 1 << 5;
        }
        if self.italic_angle != 0.0 {
            flags |= 1 << 6;
        }
        flags
    }
}

/// One font's share of a save: the glyphs drawn with it, numbered for a subset.
///
/// The program embedded is a subset holding only those glyphs, and a subset's
/// glyphs are numbered consecutively. So a glyph gets its new number the first
/// time anything in the save draws it, the content stream is written with that
/// number, and the subset built at the end from the same numbering matches
/// every string already written, whichever page, annotation or font asked
/// first.
#[derive(Clone)]
pub struct FontSubset {
    font: Arc<EmbeddedFont>,
    remapper: GlyphRemapper,
    /// Subset glyph number to the characters it draws, for `/ToUnicode`.
    text: BTreeMap<u16, String>,
}

impl FontSubset {
    pub fn new(font: Arc<EmbeddedFont>) -> Self {
        FontSubset {
            font,
            remapper: GlyphRemapper::new(),
            text: BTreeMap::new(),
        }
    }

    pub fn font(&self) -> &Arc<EmbeddedFont> {
        &self.font
    }

    /// Whether anything has been drawn with this font yet.
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Encode glyphs as an `Identity-H` operand: two bytes per glyph, numbered
    /// for the subset.
    ///
    /// Returns a complete PDF string *token*, not bare bytes: the caller drops
    /// this straight in front of `Tj`. Hex rather than literal because glyph
    /// numbers are full-range binary: a literal string would need every `(`,
    /// `)` and backslash byte escaped, and a stray NUL is far easier to get
    /// wrong.
    pub fn encode(&mut self, glyphs: &[ShapedGlyph]) -> Vec<u8> {
        let mut out = Vec::with_capacity(glyphs.len() * 4 + 2);
        out.push(b'<');
        for glyph in glyphs {
            let code = self.remapper.remap(glyph.glyph_id);
            // A glyph has one entry in `/ToUnicode`, so the first text that
            // names it wins, but an empty one never does: the second glyph of
            // a ligature carries no text, nor does a list's number, which
            // stands for no characters of the document. Letting an empty text
            // claim a glyph first made every later use of it read as nothing:
            // in a Word file with a numbered list, every space and every digit
            // the numbers used vanished from the PDF's text (2026-10-03).
            let known = self.text.entry(code).or_default();
            if known.is_empty() && !glyph.text.is_empty() {
                *known = glyph.text.clone();
            }
            out.extend_from_slice(format!("{code:04X}").as_bytes());
        }
        out.push(b'>');
        out
    }

    /// Build the PDF objects for the subset, ready to append.
    ///
    /// Returns the object id of the Type0 font: the one a content stream names
    /// through its resource dictionary, and every object that must be written.
    pub fn to_pdf_objects(&self, next: &mut u32) -> Result<(ObjectId, Vec<(ObjectId, Object)>)> {
        let font = &*self.font;
        let reduced = match font.outlines {
            Outlines::Cff2 => {
                subsetter::subset_with_variations(&font.data, font.face_index, &[], &self.remapper)
            }
            Outlines::TrueType | Outlines::Cff => {
                subsetter::subset(&font.data, font.face_index, &self.remapper)
            }
        };
        let program = reduced.map_err(|error| {
            CoreError::Encode(format!(
                "the font {} could not be reduced to the characters this document uses: {error}",
                font.postscript_name
            ))
        })?;
        // CFF outlines stay CFF; TrueType and CFF2 come out as TrueType.
        let compact = program.starts_with(b"OTTO");

        let mut objects = Vec::new();
        let mut take = || -> Result<ObjectId> {
            let id = *next;
            *next = next.checked_add(1).ok_or_else(|| {
                CoreError::Encode(
                    "PDF has no object numbers left for an incremental update".to_string(),
                )
            })?;
            Ok((id, 0))
        };

        let font_file_id = take()?;
        let descriptor_id = take()?;
        let cid_font_id = take()?;
        let to_unicode_id = take()?;
        let type0_id = take()?;

        // A subset's name carries a six-letter tag, so a reader never mistakes
        // it for the whole face and substitutes an installed copy for glyphs
        // the subset does not have.
        let name = format!("{}+{}", self.tag(), font.postscript_name);

        let mut file_dict = Dictionary::new();
        file_dict.set("Length", Object::Integer(program.len() as i64));
        if compact {
            file_dict.set("Subtype", Object::Name("OpenType".to_string()));
        } else {
            // /Length1 is required for a TrueType program and is the unencoded
            // length.
            file_dict.set("Length1", Object::Integer(program.len() as i64));
        }
        objects.push((
            font_file_id,
            Object::Stream(Stream {
                dict: file_dict,
                raw: program,
            }),
        ));

        let scale = 1000.0 / font.units_per_em as f64;
        let mut descriptor = Dictionary::new();
        descriptor.set("Type", Object::Name("FontDescriptor".to_string()));
        descriptor.set("FontName", Object::Name(name.clone()));
        descriptor.set("Flags", Object::Integer(font.descriptor_flags()));
        descriptor.set(
            "FontBBox",
            Object::Array(
                font.bbox
                    .iter()
                    .map(|value| Object::Real((*value as f64 * scale).round()))
                    .collect(),
            ),
        );
        descriptor.set("ItalicAngle", Object::Real(font.italic_angle));
        descriptor.set("Ascent", Object::Real((font.ascent as f64 * scale).round()));
        descriptor.set(
            "Descent",
            Object::Real((font.descent as f64 * scale).round()),
        );
        descriptor.set(
            "CapHeight",
            Object::Real(if font.cap_height != 0 {
                (font.cap_height as f64 * scale).round()
            } else {
                (font.ascent as f64 * scale).round()
            }),
        );
        // StemV has no reliable source in the font tables. A viewer only uses it
        // to synthesise a substitute face, which cannot happen here because the
        // real program is embedded.
        descriptor.set("StemV", Object::Integer(80));
        descriptor.set(
            if compact { "FontFile3" } else { "FontFile2" },
            Object::Reference(font_file_id),
        );
        objects.push((descriptor_id, Object::Dictionary(descriptor)));

        let mut cid_font = Dictionary::new();
        cid_font.set("Type", Object::Name("Font".to_string()));
        let subtype = if compact {
            "CIDFontType0"
        } else {
            "CIDFontType2"
        };
        cid_font.set("Subtype", Object::Name(subtype.to_string()));
        cid_font.set("BaseFont", Object::Name(name.clone()));
        let mut system_info = Dictionary::new();
        system_info.set(
            "Registry",
            Object::String(b"Adobe".to_vec(), StringFormat::Literal),
        );
        system_info.set(
            "Ordering",
            Object::String(b"Identity".to_vec(), StringFormat::Literal),
        );
        system_info.set("Supplement", Object::Integer(0));
        cid_font.set("CIDSystemInfo", Object::Dictionary(system_info));
        cid_font.set("FontDescriptor", Object::Reference(descriptor_id));
        cid_font.set("DW", Object::Integer(1000));
        cid_font.set("W", Object::Array(self.width_array()));
        if !compact {
            // The subset is numbered the way the content stream is, so a CID
            // *is* a glyph index. A CFF subset is CID-keyed the same way, and a
            // CIDFontType0 takes no map at all.
            cid_font.set("CIDToGIDMap", Object::Name("Identity".to_string()));
        }
        objects.push((cid_font_id, Object::Dictionary(cid_font)));

        let cmap = self.to_unicode_cmap();
        let mut cmap_dict = Dictionary::new();
        cmap_dict.set("Length", Object::Integer(cmap.len() as i64));
        objects.push((
            to_unicode_id,
            Object::Stream(Stream {
                dict: cmap_dict,
                raw: cmap,
            }),
        ));

        let mut type0 = Dictionary::new();
        type0.set("Type", Object::Name("Font".to_string()));
        type0.set("Subtype", Object::Name("Type0".to_string()));
        type0.set("BaseFont", Object::Name(name));
        // Identity-H: a two-byte code in the string *is* the CID.
        type0.set("Encoding", Object::Name("Identity-H".to_string()));
        type0.set(
            "DescendantFonts",
            Object::Array(vec![Object::Reference(cid_font_id)]),
        );
        type0.set("ToUnicode", Object::Reference(to_unicode_id));
        objects.push((type0_id, Object::Dictionary(type0)));

        Ok((type0_id, objects))
    }

    /// Six capital letters naming this subset, the same for the same glyphs.
    fn tag(&self) -> String {
        // FNV-1a over the face and the glyphs in subset order.
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        let mut mix = |byte: u8| {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        };
        for byte in self.font.postscript_name.bytes() {
            mix(byte);
        }
        for glyph in self.remapper.remapped_gids() {
            let [high, low] = glyph.to_be_bytes();
            mix(high);
            mix(low);
        }
        (0..6)
            .map(|place| (b'A' + ((hash >> (place * 5)) % 26) as u8) as char)
            .collect()
    }

    /// `/W`, listing only the glyphs actually used.
    ///
    /// A viewer takes any glyph missing from this array to be `/DW` wide, so
    /// every glyph that is drawn has to appear even when its width happens to
    /// equal the default.
    fn width_array(&self) -> Vec<Object> {
        let original: Vec<u16> = self.remapper.remapped_gids().collect();
        let used: BTreeMap<u16, f64> = self
            .text
            .keys()
            .map(|code| {
                let glyph = original.get(*code as usize).copied().unwrap_or(0);
                (*code, self.font.advance(glyph))
            })
            .collect();

        let mut out = Vec::new();
        let mut run: Vec<Object> = Vec::new();
        let mut run_start = 0u16;
        let mut previous: Option<u16> = None;
        for (glyph, width) in used {
            match previous {
                Some(last) if glyph == last + 1 => run.push(Object::Real(width)),
                _ => {
                    if !run.is_empty() {
                        out.push(Object::Integer(run_start as i64));
                        out.push(Object::Array(std::mem::take(&mut run)));
                    }
                    run_start = glyph;
                    run.push(Object::Real(width));
                }
            }
            previous = Some(glyph);
        }
        if !run.is_empty() {
            out.push(Object::Integer(run_start as i64));
            out.push(Object::Array(run));
        }
        out
    }

    /// The `/ToUnicode` CMap: glyph number back to the characters it drew.
    ///
    /// Without this, a glyph-indexed font extracts as mojibake: the codes in
    /// the content stream are glyph numbers with no inherent meaning. Titan's
    /// own reader depends on it, and so does every other PDF tool.
    fn to_unicode_cmap(&self) -> Vec<u8> {
        let entries: BTreeMap<u32, String> = self
            .text
            .iter()
            .map(|(glyph, text)| (*glyph as u32, text.clone()))
            .collect();
        two_byte_to_unicode_cmap(&entries)
    }
}

/// A `/ToUnicode` CMap for two-byte codes: each code back to the characters
/// it draws.
pub(crate) fn two_byte_to_unicode_cmap(entries: &BTreeMap<u32, String>) -> Vec<u8> {
    let mut out = String::new();
    out.push_str(
        "/CIDInit /ProcSet findresource begin\n\
         12 dict begin\n\
         begincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /Adobe-Identity-UCS def\n\
         /CMapType 2 def\n\
         1 begincodespacerange\n\
         <0000> <FFFF>\n\
         endcodespacerange\n",
    );

    // bfchar runs are capped at 100 entries by the specification.
    let entries: Vec<(&u32, &String)> = entries
        .iter()
        .filter(|(code, text)| **code <= 0xFFFF && !text.is_empty())
        .collect();
    for chunk in entries.chunks(100) {
        out.push_str(&format!("{} beginbfchar\n", chunk.len()));
        for (code, text) in chunk {
            out.push_str(&format!("<{code:04X}> <"));
            for unit in text.encode_utf16() {
                out.push_str(&format!("{unit:04X}"));
            }
            out.push_str(">\n");
        }
        out.push_str("endbfchar\n");
    }

    out.push_str(
        "endcmap\n\
         CMapName currentdict /CMap defineresource pop\n\
         end\n\
         end",
    );
    out.into_bytes()
}

fn malformed(reason: &str) -> CoreError {
    CoreError::Encode(format!(
        "that font file cannot be embedded because {reason}"
    ))
}

/// The tables of one face. `face` picks the face in a collection (`.ttc`), and
/// must be 0 for a file holding a single font.
fn read_table_directory(data: &[u8], face: u32) -> Result<BTreeMap<String, (usize, usize)>> {
    if data.len() < 12 {
        return Err(malformed("it is too short to be a font"));
    }
    // A collection is a header naming where each face's own directory starts.
    // The table offsets inside a face's directory count from the start of the
    // file, not of the face, so nothing below changes once `start` is known.
    let start = if read_u32(data, 0)? == 0x7474_6366 {
        let faces = read_u32(data, 8)?;
        if face >= faces {
            return Err(malformed(&format!(
                "it is a collection of {faces} faces and has no face {face}"
            )));
        }
        read_u32(data, 12 + 4 * face as usize)? as usize
    } else if face != 0 {
        return Err(malformed(&format!(
            "it holds a single face, not a collection with a face {face}"
        )));
    } else {
        0
    };
    let tag = read_u32(data, start)?;
    // 0x00010000 is TrueType outlines, `OTTO` is CFF, `true` appears on Apple
    // platforms.
    if !matches!(tag, 0x0001_0000 | 0x4F54_544F | 0x7472_7565) {
        return Err(malformed("it is not a TrueType or OpenType font"));
    }

    let num_tables = read_u16(data, start + 4)? as usize;
    if num_tables == 0 {
        return Err(malformed("it declares no tables"));
    }
    let mut tables = BTreeMap::new();
    for index in 0..num_tables {
        let record = start + 12 + index * 16;
        if record + 16 > data.len() {
            return Err(malformed("its table directory is truncated"));
        }
        let tag = String::from_utf8_lossy(&data[record..record + 4]).into_owned();
        let offset = read_u32(data, record + 8)? as usize;
        let length = read_u32(data, record + 12)? as usize;
        let end = offset
            .checked_add(length)
            .ok_or_else(|| malformed("one of its tables claims a length that overruns the file"))?;
        if end > data.len() {
            return Err(malformed(
                "one of its tables extends past the end of the file",
            ));
        }
        tables.insert(tag, (offset, length));
    }
    Ok(tables)
}

fn table<'a>(
    data: &'a [u8],
    tables: &BTreeMap<String, (usize, usize)>,
    tag: &str,
) -> Result<&'a [u8]> {
    let (offset, length) = tables
        .get(tag)
        .copied()
        .ok_or_else(|| malformed(&format!("it has no {tag} table")))?;
    data.get(offset..offset + length)
        .ok_or_else(|| malformed(&format!("its {tag} table is out of bounds")))
}

fn read_advances(hmtx: &[u8], number_of_h_metrics: u16, num_glyphs: u16) -> Result<Vec<u16>> {
    let mut out = Vec::with_capacity(num_glyphs as usize);
    for index in 0..number_of_h_metrics as usize {
        let at = index * 4;
        if at + 2 > hmtx.len() {
            return Err(malformed("its hmtx table is shorter than hhea promises"));
        }
        out.push(read_u16(hmtx, at)?);
    }
    // Monospaced tails: every glyph past numberOfHMetrics repeats the last
    // advance, which is how a CJK font stores thousands of full-width glyphs.
    let last = out.last().copied().unwrap_or(0);
    while out.len() < num_glyphs as usize {
        out.push(last);
    }
    Ok(out)
}

/// Read the best Unicode `cmap` subtable available.
///
/// Returns the mapping and whether the font was reached through a symbol
/// encoding, which changes the descriptor flags.
fn read_cmap(cmap: &[u8]) -> Result<(BTreeMap<u32, u16>, bool)> {
    let count = read_u16(cmap, 2)? as usize;
    let mut best: Option<(u32, usize, bool)> = None;
    for index in 0..count {
        let record = 4 + index * 8;
        if record + 8 > cmap.len() {
            return Err(malformed("its cmap directory is truncated"));
        }
        let platform = read_u16(cmap, record)?;
        let encoding = read_u16(cmap, record + 2)?;
        let offset = read_u32(cmap, record + 4)? as usize;
        // Prefer full-range Unicode over BMP-only: format 4 cannot address
        // anything above U+FFFF, so a BMP-only pick loses every emoji and
        // every CJK extension character.
        let (rank, symbolic) = match (platform, encoding) {
            (3, 10) => (5, false),
            (0, 4) | (0, 6) => (4, false),
            (3, 1) => (3, false),
            (0, _) => (2, false),
            (3, 0) => (1, true),
            _ => (0, false),
        };
        if rank > 0 && best.is_none_or(|(best_rank, _, _)| rank > best_rank) {
            best = Some((rank, offset, symbolic));
        }
    }

    let Some((_, offset, symbolic)) = best else {
        return Err(malformed("it has no Unicode character map"));
    };
    let subtable = cmap
        .get(offset..)
        .ok_or_else(|| malformed("its cmap subtable is out of bounds"))?;

    let mapping = match read_u16(subtable, 0)? {
        0 => read_cmap_format0(subtable)?,
        4 => read_cmap_format4(subtable)?,
        6 => read_cmap_format6(subtable)?,
        12 => read_cmap_format12(subtable)?,
        other => {
            return Err(malformed(&format!(
                "its character map uses format {other}, which Titan cannot read"
            )))
        }
    };
    Ok((mapping, symbolic))
}

fn read_cmap_format0(table: &[u8]) -> Result<BTreeMap<u32, u16>> {
    let mut out = BTreeMap::new();
    for code in 0..256usize {
        let at = 6 + code;
        if at >= table.len() {
            break;
        }
        let glyph = table[at] as u16;
        if glyph != 0 {
            out.insert(code as u32, glyph);
        }
    }
    Ok(out)
}

fn read_cmap_format4(table: &[u8]) -> Result<BTreeMap<u32, u16>> {
    let seg_count = read_u16(table, 6)? as usize / 2;
    if seg_count == 0 {
        return Err(malformed("its character map has no segments"));
    }
    let ends = 14;
    let starts = ends + seg_count * 2 + 2;
    let deltas = starts + seg_count * 2;
    let ranges = deltas + seg_count * 2;

    let mut out = BTreeMap::new();
    for segment in 0..seg_count {
        let end = read_u16(table, ends + segment * 2)?;
        let start = read_u16(table, starts + segment * 2)?;
        let delta = read_u16(table, deltas + segment * 2)?;
        let range_offset = read_u16(table, ranges + segment * 2)?;
        if start > end {
            continue;
        }
        for code in start..=end {
            if code == 0xFFFF {
                continue;
            }
            let glyph = if range_offset == 0 {
                code.wrapping_add(delta)
            } else {
                // The offset is relative to its own slot in the array, which is
                // the one piece of format 4 that everybody gets wrong.
                let at = ranges + segment * 2 + range_offset as usize + (code - start) as usize * 2;
                if at + 2 > table.len() {
                    continue;
                }
                let glyph = read_u16(table, at)?;
                if glyph == 0 {
                    continue;
                }
                glyph.wrapping_add(delta)
            };
            if glyph != 0 {
                out.insert(code as u32, glyph);
            }
        }
    }
    Ok(out)
}

fn read_cmap_format6(table: &[u8]) -> Result<BTreeMap<u32, u16>> {
    let first = read_u16(table, 6)? as u32;
    let count = read_u16(table, 8)? as usize;
    let mut out = BTreeMap::new();
    for index in 0..count {
        let at = 10 + index * 2;
        if at + 2 > table.len() {
            break;
        }
        let glyph = read_u16(table, at)?;
        if glyph != 0 {
            out.insert(first + index as u32, glyph);
        }
    }
    Ok(out)
}

fn read_cmap_format12(table: &[u8]) -> Result<BTreeMap<u32, u16>> {
    let groups = read_u32(table, 12)? as usize;
    let mut out = BTreeMap::new();
    for index in 0..groups {
        let at = 16 + index * 12;
        if at + 12 > table.len() {
            break;
        }
        let start = read_u32(table, at)?;
        let end = read_u32(table, at + 4)?;
        let glyph = read_u32(table, at + 8)?;
        if start > end || end - start > 0x0010_FFFF {
            continue;
        }
        for code in start..=end {
            let glyph = glyph + (code - start);
            if glyph != 0 && glyph <= u16::MAX as u32 {
                out.insert(code, glyph as u16);
            }
        }
    }
    Ok(out)
}

/// The PostScript name (name ID 6), which the PDF dictionaries carry.
fn read_postscript_name(data: &[u8], tables: &BTreeMap<String, (usize, usize)>) -> Option<String> {
    let name = table(data, tables, "name").ok()?;
    let count = read_u16(name, 2).ok()? as usize;
    let storage = read_u16(name, 4).ok()? as usize;
    for index in 0..count {
        let record = 6 + index * 12;
        if record + 12 > name.len() {
            return None;
        }
        if read_u16(name, record + 6).ok()? != 6 {
            continue;
        }
        let platform = read_u16(name, record).ok()?;
        let length = read_u16(name, record + 8).ok()? as usize;
        let offset = read_u16(name, record + 10).ok()? as usize;
        let bytes = name.get(storage + offset..storage + offset + length)?;
        let text = if platform == 3 {
            let units: Vec<u16> = bytes
                .chunks_exact(2)
                .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
                .collect();
            String::from_utf16(&units).ok()?
        } else {
            String::from_utf8(bytes.to_vec()).ok()?
        };
        // A PDF name has no room for whitespace or delimiters.
        let cleaned: String = text
            .chars()
            .filter(|c| c.is_ascii_graphic() && !"()<>[]{}/%#".contains(*c))
            .collect();
        if !cleaned.is_empty() {
            return Some(cleaned);
        }
    }
    None
}

fn read_u16(data: &[u8], at: usize) -> Result<u16> {
    data.get(at..at + 2)
        .map(|slice| u16::from_be_bytes([slice[0], slice[1]]))
        .ok_or_else(|| malformed("one of its tables is truncated"))
}

fn read_i16(data: &[u8], at: usize) -> Result<i16> {
    read_u16(data, at).map(|value| value as i16)
}

fn read_u32(data: &[u8], at: usize) -> Result<u32> {
    data.get(at..at + 4)
        .map(|slice| u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
        .ok_or_else(|| malformed("one of its tables is truncated"))
}

fn read_i32(data: &[u8], at: usize) -> Result<i32> {
    read_u32(data, at).map(|value| value as i32)
}
