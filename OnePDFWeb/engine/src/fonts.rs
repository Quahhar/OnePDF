//! The fonts text falls back on, for a host with no font files of its own.
//!
//! On a phone the engine falls back on the fonts the operating system lists,
//! read from disk the first time a character needs one. A browser has no font
//! files the engine can read, so without this a document's own fonts and the
//! standard fourteen were all there was: a ₦ or a Yoruba ẹ typed into a
//! paragraph was refused as "cannot be drawn by any font on this device".
//!
//! So the site serves open fonts and says which, in its fallback order
//! (`public/fonts/manifest.json`, written by `npm run fonts`), and each face is
//! fetched the way the phone reads its files: the first time a character
//! reaches it, and once. The fetch is synchronous, which only a worker may do,
//! and the engine only ever runs in one.
//!
//! This is platform glue rather than engine API, so it is written here by hand
//! beside the generated exports instead of in `one_pdf::api`, where the phone's
//! bridge would carry it too.

use std::sync::Arc;

use one_pdf::codec::pdf::fontset::{FaceLoader, SystemFonts};
use serde::Deserialize;
use wasm_bindgen::prelude::*;

use crate::transport;

/// One face, as the worker hands it over.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Face {
    /// Where the font file is, as an absolute URL.
    url: String,
    /// The face's place in its file, for a collection.
    #[serde(default)]
    index: u32,
    /// The BCP-47 languages the face is for, most preferred first.
    #[serde(default)]
    languages: Vec<String>,
}

#[wasm_bindgen]
extern "C" {
    /// Fetch a file synchronously, as a `Uint8Array`, or `undefined` when it
    /// cannot be had. Defined on the worker's global scope by the worker.
    #[wasm_bindgen(js_name = onepdfFetchFontSync, catch)]
    fn fetch_font_sync(url: &str) -> Result<JsValue, JsValue>;
}

/// Use `faces` as the fonts text falls back on, in the order given.
///
/// Says whether they were taken: fallback fonts are settled the first time the
/// engine looks for one, so this has to come before any document is opened.
#[wasm_bindgen(js_name = installFallbackFonts)]
pub fn install_fallback_fonts(faces: JsValue) -> Result<bool, JsValue> {
    let faces: Vec<Face> = transport::arg("installFallbackFonts", "faces", faces)?;
    let fonts = SystemFonts::from_loaders(faces.into_iter().map(|face| {
        let url = face.url.clone();
        let load: FaceLoader = Arc::new(move || {
            let fetched = fetch_font_sync(&url).ok()?;
            let bytes = fetched.dyn_into::<js_sys::Uint8Array>().ok()?;
            Some(bytes.to_vec())
        });
        (face.url, load, face.index, face.languages)
    }));
    Ok(SystemFonts::install(fonts))
}
