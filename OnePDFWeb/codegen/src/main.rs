//! Generates the web engine's exports from the engine's `api` module.
//!
//! The phone app reaches the engine through flutter_rust_bridge, whose code
//! generator reads `one_pdf::api` and writes the Dart side. This does the same
//! for the browser: it reads the same module and writes
//!
//! * `engine/src/generated.rs`: one wasm-bindgen export per API function, and
//! * `web/src/engine/generated/api.ts`, every value type, and the function
//!   signatures the web app calls through.
//!
//! So the web and the phone drive one engine through one model, and a change to
//! `api` reaches the browser by running this again. It reads the API the way
//! the bridge's generator does: macro-expanded, with the `#[frb]` markers kept
//! (`--cfg frb_expand`), so functions a macro writes are seen, and functions
//! the bridge leaves out (`#[frb(init)]`, `#[frb(ignore)]`) are left out here.
//!
//! Anything it does not fully understand: a serde attribute that changes the
//! wire shape, a type with no JavaScript counterpart: stops generation with
//! the item named. A guessed type is worse than none: TypeScript would accept
//! calls the engine then refuses at run time.
//!
//! ```text
//! cargo run -p one_pdf_web_codegen            # write the outputs
//! cargo run -p one_pdf_web_codegen -- --check # fail if they are out of date
//! ```

mod expand;
mod model;
mod rename;
mod rust;
mod typescript;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn main() -> ExitCode {
    let check = std::env::args().skip(1).any(|arg| arg == "--check");
    match run(check) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("codegen: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(check: bool) -> Result<(), String> {
    let web_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or("the codegen crate has no parent directory")?
        .to_path_buf();
    let engine_root = web_root
        .parent()
        .ok_or("OnePDFWeb has no parent directory")?
        .to_path_buf();

    let expanded = expand::api(&engine_root)?;
    let api = model::read(&expanded)?;
    let outputs: [(PathBuf, String); 2] = [
        (web_root.join("engine/src/generated.rs"), rust::emit(&api)?),
        (
            web_root.join("web/src/engine/generated/api.ts"),
            typescript::emit(&api),
        ),
    ];

    let mut stale = Vec::new();
    for (path, contents) in &outputs {
        let current = std::fs::read_to_string(path).ok();
        if current.as_deref() == Some(contents.as_str()) {
            continue;
        }
        if check {
            stale.push(path.display().to_string());
            continue;
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
        }
        std::fs::write(path, contents)
            .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
        println!("wrote {}", path.display());
    }
    if !stale.is_empty() {
        return Err(format!(
            "out of date; run `cargo run -p one_pdf_web_codegen`:\n  {}",
            stale.join("\n  ")
        ));
    }
    println!(
        "{} functions, {} types",
        api.functions.len(),
        api.types.len()
    );
    Ok(())
}
