//! Text recognition around PaddleOCR's PP-OCR networks.
//!
//! The networks themselves run elsewhere: in the browser, ONNX Runtime Web,
//! and this crate does everything around them, in the order a page goes
//! through it:
//!
//! 1. [`detect::prepare`]: the page as detection input;
//! 2. [`detect::text_boxes`]: text lines out of the detection map;
//! 3. [`recognize::crop`] and [`recognize::batches`], each line cut out,
//!    straightened and batched as recognition input;
//! 4. [`recognize::decode`]: characters, and where each was read;
//! 5. [`layout::page`]: words boxed to their ink, lines in reading order,
//!    blocks, in the shape the engine's `applyPdfOcr` takes.
//!
//! Nothing here is specific to one model: sizes, thresholds and the character
//! set come from each model's own configuration.

pub mod detect;
pub mod geometry;
pub mod image;
pub mod layout;
pub mod recognize;
pub mod scripts;

#[cfg(target_arch = "wasm32")]
mod web;

/// Why recognition could not go on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(String);

impl Error {
    pub fn new(message: impl Into<String>) -> Error {
        Error(message.into())
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}
