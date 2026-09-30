//! The OnePDF engine, exported to JavaScript.
//!
//! Every export in `generated` is a generated, one-to-one translation of a
//! function in `one_pdf::api`: the surface the phone app reaches through
//! flutter_rust_bridge, so the web app and the phone app drive the same
//! engine through the same model. Nothing here edits a document.
//!
//! The one export written by hand is in `fonts`: the fonts text falls back on,
//! which a phone finds on its own disk and a browser has to be handed.
//!
//! The module is meant to live in a dedicated Web Worker: every call runs to
//! completion on the thread that makes it, and rendering or saving a large
//! document takes long enough to freeze a page if that thread drew it.
//!
//! A panic aborts: WebAssembly cannot unwind, so the instance is dead after
//! one. The worker reports that as fatal and the app starts a fresh one; the
//! panic hook puts the engine's message in the console first.

mod fonts;
#[rustfmt::skip]
mod generated;
mod transport;

use wasm_bindgen::prelude::*;

#[wasm_bindgen(start)]
fn start() {
    console_error_panic_hook::set_once();
}
