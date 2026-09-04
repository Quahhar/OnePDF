//! The bridge translation layer.
//!
//! The only module carrying flutter_rust_bridge attributes, and a thin
//! translation: no logic lives here. It exists so a Flutter host can hold an
//! opaque handle and query through it rather than carrying page geometry
//! across the boundary on every frame.
//!
//! Compiled behind the `bridge` feature, which is on by default. A consumer
//! that wants the engine as a plain library and no FFI at all takes it with
//! `default-features = false`, and the rest of the crate is unaffected.

pub mod document;
pub mod pdf_canvas;
pub mod simple;
pub mod text_ops;
