#![no_main]
//! Fuzzing the PDF reader.
//!
//! `SHIP.md` task 13. Every file Titan opens arrived by email or download, and
//! Rust's memory safety says nothing about a panic, a hang or an allocation the
//! size of the machine.
//!
//! **The codec is called directly rather than through
//! [`decode_guarded`](one_pdf::codec::decode_guarded).** That boundary
//! catches a panic and turns it into an error message, which is exactly right
//! for a user and exactly wrong here — it would make every bug behind it
//! invisible to the fuzzer. The guard is the last line of defence; this is the
//! hunt for what it is defending against.

use libfuzzer_sys::fuzz_target;
use one_pdf::codec::{codec_for, FormatId};

fuzz_target!(|data: &[u8]| {
    // The result is deliberately ignored: a refusal is a correct outcome and
    // the great majority of inputs are refused. A crash, a hang or an
    // out-of-memory is the finding.
    let _ = codec_for(FormatId::Pdf).decode(data);
});
