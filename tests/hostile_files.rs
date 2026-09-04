//! What a file from a stranger is allowed to cost.
//!
//! `SHIP.md` section C. Every file this engine opens arrived by email or
//! download, and Rust's memory safety says nothing about availability: input
//! that is perfectly well-formed can still exhaust the machine before a parser
//! sees the end of it.
//!
//! These are **not** malformed-file tests. The input here is valid and is
//! bounded for what it would cost rather than refused for what it is. A reader
//! that only rejects corruption has no defence against it.
//!
//! Titan's file of this name also covers OOXML decompression bombs, package
//! path escapes, XML entity declarations and formula nesting. Those guard the
//! ZIP package layer and the formula parser, neither of which came across.

use one_pdf::codec::pdf::object as pdf_object;
use one_pdf::codec::pdf::object::{Lexer, Object};

#[test]
fn deeply_nested_pdf_containers_do_not_recurse_forever() {
    // A PDF reader recovers rather than refuses — every viewer people rely on
    // does — so the guard here is not an error but a bounded result: the
    // brackets past the limit are still consumed, and the value they stand for
    // becomes null instead of another stack frame.
    for source in [
        format!("{}0{}", "[".repeat(200_000), "]".repeat(200_000)),
        format!("{}0{}", "<</K ".repeat(200_000), ">>".repeat(200_000)),
    ] {
        let mut lexer = Lexer::new(source.as_bytes());
        let object = lexer.read_object();
        assert!(
            pdf_depth(&object) <= pdf_object::MAX_NESTING + 1,
            "a PDF object was read {} deep, past the {} limit",
            pdf_depth(&object),
            pdf_object::MAX_NESTING
        );
    }

    // An ordinary nested object is still read whole.
    let mut lexer = Lexer::new(b"[1 [2 [3]] <</A [4]>>]");
    let object = lexer.read_object();
    assert_eq!(
        pdf_depth(&object),
        4,
        "an ordinary object was not read: {object:?}"
    );
}

/// How many containers deep a parsed PDF object goes, measured without
/// recursing — the measurement must not be the thing that overflows.
fn pdf_depth(root: &Object) -> usize {
    let mut deepest = 0;
    let mut pending = vec![(root, 1usize)];
    while let Some((object, depth)) = pending.pop() {
        deepest = deepest.max(depth);
        match object {
            Object::Array(items) => pending.extend(items.iter().map(|item| (item, depth + 1))),
            Object::Dictionary(dict) => {
                pending.extend(dict.iter().map(|(_, value)| (value, depth + 1)))
            }
            Object::Stream(stream) => {
                pending.extend(stream.dict.iter().map(|(_, value)| (value, depth + 1)))
            }
            _ => {}
        }
    }
    deepest
}
