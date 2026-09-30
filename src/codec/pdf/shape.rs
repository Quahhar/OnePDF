//! Shaping a run of text with the face that draws it.
//!
//! Some scripts cannot be drawn one character to one glyph. Arabic letters take
//! a different form at the start, middle and end of a word and join to their
//! neighbours; Indic scripts fuse consonants into conjuncts and move vowel signs
//! before the consonant they follow in the text; marks stack on their base.
//! Which glyphs stand for which characters, and where each goes, is written in
//! the face itself, its `GSUB` and `GPOS` tables, and `cosmic-text` applies
//! them through HarfRust. Nothing here names a script: a Latin run shapes to the
//! same glyphs a character-by-character mapping would give, and a run that needs
//! more gets it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use cosmic_text::{
    fontdb, Attrs, AttrsList, Family, FontSystem, Hinting, ShapeLine, Shaping, Wrap,
};

use super::embed::{EmbeddedFont, ShapedGlyph};

/// Text size runs are shaped at, so every length comes out in thousandths of
/// an em: the unit PDF measures glyphs in.
const EM: f32 = 1000.0;

/// One glyph of a shaped run.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PlacedGlyph {
    /// The glyph, and the characters it stands for. A cluster drawn with
    /// several glyphs gives its characters to the first and none to the rest,
    /// so text read back from the page is the text that was written.
    pub glyph: ShapedGlyph,
    /// Where the glyph's origin sits, in thousandths of an em from the start of
    /// the run: `x` rightwards, `y` upwards.
    pub x: f64,
    pub y: f64,
    /// How far the glyph advances, in thousandths of an em.
    pub advance: f64,
}

/// A run of text in one face, shaped, in the order the page draws it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ShapedRun {
    pub glyphs: Vec<PlacedGlyph>,
    /// The run's width, in thousandths of an em.
    pub width: f64,
}

/// A font system holding one face, and the family name it answers to.
struct Shaper {
    system: FontSystem,
    family: String,
}

fn shapers() -> &'static Mutex<HashMap<String, Shaper>> {
    static SHAPERS: OnceLock<Mutex<HashMap<String, Shaper>>> = OnceLock::new();
    SHAPERS.get_or_init(Default::default)
}

/// Shape `text` with `font`, left to right as the page draws it.
///
/// `None` when the face will not load for shaping, in which case a caller draws
/// the text character by character as before. A face is loaded once per
/// process and kept.
pub(crate) fn shape(font: &EmbeddedFont, text: &str) -> Option<ShapedRun> {
    if text.is_empty() {
        return Some(ShapedRun {
            glyphs: Vec::new(),
            width: 0.0,
        });
    }
    let key = font.key();
    let mut shapers = shapers().lock().ok()?;
    if !shapers.contains_key(&key) {
        let mut database = fontdb::Database::new();
        let ids = database.load_font_source(fontdb::Source::Binary(Arc::new(font.data.clone())));
        let family = ids
            .iter()
            .filter_map(|id| database.face(*id))
            .find(|face| face.index == font.face_index)?
            .families
            .first()?
            .0
            .clone();
        let system = FontSystem::new_with_locale_and_db("en-US".to_string(), database);
        shapers.insert(key.clone(), Shaper { system, family });
    }
    let shaper = shapers.get_mut(&key)?;
    let family = shaper.family.clone();
    let attrs = Attrs::new().family(Family::Name(&family));
    let line = ShapeLine::new(
        &mut shaper.system,
        text,
        &AttrsList::new(&attrs),
        Shaping::Advanced,
        8,
    );
    let laid = line.layout(EM, None, Wrap::None, None, None, Hinting::Disabled);
    let laid = laid.first()?;

    let mut glyphs = Vec::with_capacity(laid.glyphs.len());
    let mut clusters_seen: Vec<(usize, usize)> = Vec::new();
    // A laid-out line keeps its glyphs in the order the text was typed, each at
    // its place; a right-to-left run's places run from right to left. The page
    // draws them left to right, so they go down in the order of their places.
    let mut ordered: Vec<_> = laid.glyphs.iter().collect();
    ordered.sort_by(|a, b| a.x.total_cmp(&b.x));
    for glyph in ordered {
        let cluster = (glyph.start, glyph.end);
        let characters = if clusters_seen.contains(&cluster) {
            String::new()
        } else {
            clusters_seen.push(cluster);
            let characters = text.get(glyph.start..glyph.end).unwrap_or_default();
            // A right-to-left run is drawn last glyph first, and a reader turns
            // the whole run around to recover the text. A glyph standing for
            // several characters, Arabic lam-alef, carries them reversed too,
            // so that turning the run around puts them back in typed order.
            if glyph.level.is_rtl() {
                characters.chars().rev().collect()
            } else {
                characters.to_string()
            }
        };
        // Where the glyph is drawn is its place in the line moved by the
        // offsets the face's positioning gives it, in ems of the size shaped
        // at: a mark over a capital is raised, and moved across onto its base.
        // The place alone put every mark at the pen, at a small letter's height.
        glyphs.push(PlacedGlyph {
            glyph: ShapedGlyph {
                glyph_id: glyph.glyph_id,
                text: characters,
            },
            x: f64::from(glyph.x + glyph.font_size * glyph.x_offset),
            y: f64::from(glyph.font_size * glyph.y_offset - glyph.y),
            advance: f64::from(glyph.w),
        });
    }
    Some(ShapedRun {
        glyphs,
        width: f64::from(laid.w),
    })
}
