//! Bridge setup, and the template's demo call.
//!
//! `greet` is left in place only because `lib/main.dart` — the placeholder
//! shell — still calls it. It is not part of Titan's surface. Whoever replaces
//! that placeholder with a real UI should delete both together.

#[flutter_rust_bridge::frb(sync)]
pub fn greet(name: String) -> String {
    format!("Hello, {name}!")
}

/// Runs once as the bridge starts, before any other call.
#[flutter_rust_bridge::frb(init)]
pub fn init_app() {
    flutter_rust_bridge::setup_default_user_utils();
}
