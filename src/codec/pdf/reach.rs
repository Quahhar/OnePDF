//! How far characters' ink reaches above and below the baseline, measured by
//! drawing them.
//!
//! A recognition engine boxes a word's ink. Turning that box into a size of
//! type and a baseline needs to know how much of an em the word's letters
//! cover, and that depends on the letters — capitals, ascenders, descenders,
//! marks, the shapes of a script — and on the face that will draw them.
//! Nothing here lists letters: each character is drawn once, large, in the face
//! a rewrite would set it in, and its ink measured. What was measured is kept
//! for the life of the process.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use super::embed::EmbeddedFont;
use super::fontset::{FontSet, Hint};
use super::writer::{encode_cp1252, glyph_sample_pdf};

/// The size characters are drawn at to be measured, and how they are laid out
/// on the sample page: one per `PITCH` across, on a baseline `BASELINE` up
/// from the bottom of a page `HEIGHT` tall. Room above and below for any
/// script's marks.
const SIZE: f64 = 100.0;
const PITCH: f64 = 180.0;
const HEIGHT: f64 = 300.0;
const BASELINE: f64 = 100.0;

/// The face that draws text the standard fonts can encode.
const STANDARD: &str = "@Helvetica";

/// Above and below the baseline, in ems; `None` for a character with no ink.
type Reach = Option<(f64, f64)>;

fn measured() -> &'static Mutex<HashMap<(String, char), Reach>> {
    static MEASURED: OnceLock<Mutex<HashMap<(String, char), Reach>>> = OnceLock::new();
    MEASURED.get_or_init(Default::default)
}

/// How far above the baseline the tallest ink of `text` reaches and how far
/// below it the lowest does, in ems, in the faces a rewrite would draw it with.
///
/// `None` when no character of it could be drawn and measured.
pub(crate) fn text_reach(text: &str, fonts: &FontSet) -> Option<(f64, f64)> {
    let hint = Hint::of(text);
    let mut keyed: Vec<(String, char)> = Vec::new();
    let mut faces: HashMap<String, (Option<Arc<EmbeddedFont>>, Vec<char>)> = HashMap::new();
    for character in text
        .chars()
        .filter(|character| !character.is_whitespace() && !character.is_control())
    {
        let (key, font) = if encode_cp1252(&character.to_string()).is_ok() {
            (STANDARD.to_string(), None)
        } else {
            match fonts.for_char(character, hint) {
                Some(font) => (font.key(), Some(font)),
                None => continue,
            }
        };
        keyed.push((key.clone(), character));
        let entry = faces.entry(key).or_insert_with(|| (font, Vec::new()));
        if !entry.1.contains(&character) {
            entry.1.push(character);
        }
    }

    let mut measured = measured().lock().ok()?;
    for (key, (font, characters)) in faces {
        let missing: Vec<char> = characters
            .into_iter()
            .filter(|character| !measured.contains_key(&(key.clone(), *character)))
            .collect();
        if missing.is_empty() {
            continue;
        }
        for (character, reach) in missing.iter().zip(measure(font.as_deref(), &missing)) {
            measured.insert((key.clone(), *character), reach);
        }
    }

    let (mut top, mut bottom) = (f64::NEG_INFINITY, f64::INFINITY);
    for key in &keyed {
        if let Some(Some((above, below))) = measured.get(key) {
            top = top.max(*above);
            bottom = bottom.min(*below);
        }
    }
    (top > bottom).then_some((top, bottom))
}

/// Draw `characters` in `font` and read each one's ink off the drawing.
fn measure(font: Option<&EmbeddedFont>, characters: &[char]) -> Vec<Reach> {
    let nothing = || vec![None; characters.len()];
    let Ok(pdf) = glyph_sample_pdf(characters, font, SIZE, PITCH, HEIGHT, BASELINE) else {
        return nothing();
    };
    let Ok(page) = super::raster::render_page(&pdf, 0, 1.0) else {
        return nothing();
    };
    let (width, height) = (page.width as usize, page.height as usize);
    // Rows count down from the top of the page, one point each.
    let baseline_row = (HEIGHT - BASELINE) * height as f64 / HEIGHT;
    let row_size = SIZE * height as f64 / HEIGHT;
    let inked = |x: usize, y: usize| {
        let at = (y * width + x) * 4;
        let pixel = &page.pixels[at..at + 4];
        pixel[3] > 0 && u32::from(pixel[0]) + u32::from(pixel[1]) + u32::from(pixel[2]) < 3 * 160
    };
    let columns_per_character = width as f64 / characters.len().max(1) as f64;
    (0..characters.len())
        .map(|index| {
            let from = (columns_per_character * index as f64) as usize;
            let to = ((columns_per_character * (index + 1) as f64) as usize).min(width);
            let rows: Vec<usize> = (0..height)
                .filter(|&y| (from..to).any(|x| inked(x, y)))
                .collect();
            let (first, last) = (rows.first()?, rows.last()?);
            Some((
                (baseline_row - *first as f64) / row_size,
                (baseline_row - (*last as f64 + 1.0)) / row_size,
            ))
        })
        .collect()
}
