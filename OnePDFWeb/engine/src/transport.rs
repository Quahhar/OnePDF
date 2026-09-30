//! Values across the JavaScript boundary.
//!
//! The generated exports go through these helpers only, so the wire shape,
//! and how a failure reads on the JavaScript side: is decided in one place.

use serde::de::DeserializeOwned;
use serde::Serialize;
use wasm_bindgen::JsValue;

/// The error name when the engine refused a call; its message is the engine's.
const REFUSED: &str = "EngineError";
/// The error name when a caller passed something the engine cannot read.
const BAD_ARGUMENT: &str = "EngineArgumentError";
/// The error name when a result cannot be written for JavaScript: a 64-bit
/// integer past 2^53, say. The engine's value is not rounded to fit.
const UNREPRESENTABLE: &str = "EngineTransportError";

/// Read one argument.
pub fn arg<T: DeserializeOwned>(function: &str, name: &str, value: JsValue) -> Result<T, JsValue> {
    serde_wasm_bindgen::from_value(value)
        .map_err(|error| named_error(BAD_ARGUMENT, function, &format!("`{name}`: {error}")))
}

/// Write one result.
///
/// Structs become plain objects, `None` becomes `null`, never a missing key,
/// so every field the types declare is present, and byte buffers become
/// `Uint8Array`s.
pub fn value<T: Serialize + ?Sized>(function: &str, value: &T) -> Result<JsValue, JsValue> {
    let serializer = serde_wasm_bindgen::Serializer::new()
        .serialize_missing_as_null(true)
        .serialize_maps_as_objects(true);
    value
        .serialize(&serializer)
        .map_err(|error| named_error(UNREPRESENTABLE, function, &error.to_string()))
}

/// A byte buffer result, copied out of the module's memory in one move.
pub fn bytes(value: &[u8]) -> JsValue {
    js_sys::Uint8Array::from(value).into()
}

/// The result of a function that returns nothing.
pub fn unit() -> JsValue {
    JsValue::UNDEFINED
}

/// The engine said no. The message is the engine's own, unchanged.
pub fn refused(function: &str, message: String) -> JsValue {
    named_error(REFUSED, function, &message)
}

/// A JavaScript `Error` with `name` set, and the export it came from in its
/// `function` property, so the message itself stays exactly as written.
fn named_error(name: &str, function: &str, message: &str) -> JsValue {
    let error = js_sys::Error::new(message);
    error.set_name(name);
    // Setting a property on a fresh `Error` cannot fail.
    let _ = js_sys::Reflect::set(&error, &"function".into(), &function.into());
    error.into()
}
