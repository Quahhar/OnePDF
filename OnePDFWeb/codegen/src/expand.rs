//! Reading the engine's `api` module as the compiler sees it.

use std::path::Path;
use std::process::Command;

/// The engine's `api` module, macro-expanded, as Rust source.
///
/// Expanded the way flutter_rust_bridge's generator expands it: with the
/// `frb_expand` cfg set, under which each `#[frb(..)]` marker survives as an
/// encoded doc attribute. The flag changes every crate's fingerprint, so the
/// expansion gets a build directory of its own rather than invalidating the
/// engine's.
pub fn api(engine_root: &Path) -> Result<String, String> {
    let mut rustflags = std::env::var("RUSTFLAGS").unwrap_or_default();
    if !rustflags.is_empty() {
        rustflags.push(' ');
    }
    rustflags.push_str("--cfg frb_expand");

    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let output = Command::new(cargo)
        .current_dir(engine_root)
        .args([
            "expand",
            "--lib",
            "--no-default-features",
            "--features",
            "api",
            "--color",
            "never",
            "api",
        ])
        .env("RUSTFLAGS", rustflags)
        .env("CARGO_TARGET_DIR", engine_root.join("target/web-codegen"))
        .output()
        .map_err(|error| {
            format!("cannot run `cargo expand` (install it with `cargo install cargo-expand`): {error}")
        })?;
    if !output.status.success() {
        return Err(format!(
            "`cargo expand` failed:\n{}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    String::from_utf8(output.stdout).map_err(|error| format!("expanded source is not UTF-8: {error}"))
}
