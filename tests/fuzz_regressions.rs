//! Every input a fuzzer found, replayed on stable.
//!
//! `SHIP.md` task 13. `rust/fuzz` needs a nightly toolchain and a sanitizer
//! build, so it cannot be part of the `AGENTS.md` §4 gate — which means a bug
//! it finds is only guarded for as long as somebody keeps running it. This
//! file closes that gap: the bytes go in
//! `tests/fixtures/fuzz-regressions/<target>/`, and every `cargo test` from
//! then on re-runs them against the ordinary build.
//!
//! **These are not decode tests.** Nothing here asserts what comes out. A
//! refusal is a correct outcome and so is a successful parse; the assertion is
//! that the process is still alive and did not spend a minute getting there.
//! Failure shows up as the test binary dying, which is exactly the failure
//! being guarded against.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use one_pdf::codec::{codec_for, FormatId};

/// What one input is allowed to cost.
///
/// The fuzzer runs with `-timeout=10`, so anything checked in here was already
/// under ten seconds when it was minimised. A regression that makes a known
/// input slow is the *hang* class from task 12 — `=NETWORKDAYS(0,1E15)` never
/// crashed, it just never finished — and a test that hangs forever reports
/// nothing at all.
const BUDGET: Duration = Duration::from_secs(10);

/// Feed one reproducer back to the code that crashed on it.
///
/// `target` is the directory it came from, which is named for the file in
/// `rust/fuzz/fuzz_targets/`. An unknown name is a hard error rather than a
/// skip: a typo in a directory name would otherwise mean a checked-in
/// reproducer that never runs, which looks exactly like a passing test.
fn replay(target: &str, data: &[u8]) {
    let format = match target {
        "pdf" => FormatId::Pdf,
        other => panic!(
            "{other} is not a fuzz target: name the directory after the file in \
             fuzz/fuzz_targets/"
        ),
    };

    // The codec directly, not `decode_guarded`: the boundary catches a panic
    // and turns it into an error message, which would make this test pass on
    // the very bug it exists to hold down.
    let _ = codec_for(format).decode(data);
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fuzz-regressions")
}

#[test]
fn every_input_a_fuzzer_found_still_only_costs_an_error() {
    let root = root();
    let directories = std::fs::read_dir(&root)
        .unwrap_or_else(|error| panic!("missing {}: {error}", root.display()));

    let mut replayed = 0;
    for entry in directories.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let target = path
            .file_name()
            .and_then(|name| name.to_str())
            .expect("a fuzz target directory name")
            .to_string();

        for input in std::fs::read_dir(&path).unwrap().flatten() {
            let file = input.path();
            if !file.is_file() {
                continue;
            }
            let data = std::fs::read(&file).unwrap();
            let started = Instant::now();
            replay(&target, &data);
            let took = started.elapsed();
            assert!(
                took < BUDGET,
                "{} took {took:?}, which is a hang rather than a refusal",
                file.display()
            );
            replayed += 1;
        }
    }

    // Printed rather than asserted against a floor: an empty set is a true
    // statement about a fuzzer that has not found anything yet, and inventing
    // a minimum here would only pressure someone into checking in noise.
    println!("replayed {replayed} fuzz findings");
}
