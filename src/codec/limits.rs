//! What a file is allowed to cost before Titan stops reading it.
//!
//! `SHIP.md` task 11. Every file Titan opens arrived by email or download.
//! Rust gives memory safety; it does not give **availability**, and the
//! cheapest attack on a document reader has nothing to do with memory:
//!
//! > A 1 KB `.xlsx` whose one entry decompresses to 10 GB.
//!
//! Both package readers used to `read_to_end` each zip entry into a `Vec` with
//! no cap at all, so that file exhausted the machine before anything looked at
//! its contents. Nothing about it is malformed — every byte is a valid deflate
//! stream — so no parser would ever have rejected it.
//!
//! # These are limits, not heuristics
//!
//! A limit that is sometimes enforced is not a limit. Each one below is a hard
//! number with a reason, and a file that exceeds one is **refused with a
//! message naming which** rather than truncated: a spreadsheet silently missing
//! the rows past a cap is worse than one that would not open, because the user
//! cannot tell.
//!
//! # Chosen against real files
//!
//! The measured corpus is 728 Microsoft-produced workbooks. The largest entry
//! in it is under 8 MB and the largest package under 30 MB, so the caps here
//! sit two orders of magnitude above anything real while still stopping a
//! decompression bomb dead.

use crate::core::error::{CoreError, Result};

/// The most any single part may occupy once decompressed.
pub const MAX_PART_BYTES: u64 = 512 * 1024 * 1024;

/// The most a whole package may occupy once decompressed.
pub const MAX_ARCHIVE_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// The most parts a package may declare.
///
/// A real workbook has tens; the largest in the corpus has 84. A file with a
/// hundred thousand tiny entries is not a document, and enumerating them costs
/// before any of them is read.
pub const MAX_PARTS: usize = 8_192;

/// The most a part may expand by, as decompressed over compressed.
///
/// Deflate's theoretical ceiling is about 1032:1. XML compresses well — 20:1
/// is ordinary and the corpus reaches 60:1 — so this leaves real files a wide
/// margin and still refuses the pathological ones, which run to 1000:1.
pub const MAX_COMPRESSION_RATIO: u64 = 200;

/// Below this size a ratio means nothing: a 12-byte file that expands to 4 KB
/// is not an attack, and testing the ratio on small entries rejects ordinary
/// documents.
pub const RATIO_FLOOR: u64 = 64 * 1024;

/// How deeply XML elements may nest.
///
/// Deep nesting is how a recursive-descent parser is turned into a stack
/// overflow, which in Rust is an abort — not a catchable error, so no
/// `catch_unwind` boundary saves the process. OOXML's own documents nest a few
/// dozen deep at most.
pub const MAX_XML_DEPTH: usize = 256;

/// Check one entry before it is read into memory.
///
/// `declared` is what the archive's own header claims the decompressed size
/// is. It is checked *and* the actual read is capped, because the header is
/// written by whoever made the file and a bomb can simply lie.
pub fn check_entry(name: &str, declared: u64, compressed: u64) -> Result<()> {
    if declared > MAX_PART_BYTES {
        return Err(CoreError::Decode(format!(
            "the part {name} decompresses to {declared} bytes, past the {MAX_PART_BYTES}-byte \
             limit on a single part"
        )));
    }
    if compressed > 0 && declared >= RATIO_FLOOR {
        let ratio = declared / compressed.max(1);
        if ratio > MAX_COMPRESSION_RATIO {
            return Err(CoreError::Decode(format!(
                "the part {name} expands {ratio} times, past the {MAX_COMPRESSION_RATIO}:1 limit \
                 — this file looks like a decompression bomb rather than a document"
            )));
        }
    }
    Ok(())
}

/// Check the running total once an entry has been read.
pub fn check_total(total: u64) -> Result<()> {
    if total > MAX_ARCHIVE_BYTES {
        return Err(CoreError::Decode(format!(
            "this package decompresses to more than {MAX_ARCHIVE_BYTES} bytes in total, which is \
             past the limit on a whole file"
        )));
    }
    Ok(())
}

/// Check the entry count before reading any of them.
pub fn check_count(count: usize) -> Result<()> {
    if count > MAX_PARTS {
        return Err(CoreError::Decode(format!(
            "this package declares {count} parts, past the {MAX_PARTS} a document may have"
        )));
    }
    Ok(())
}

/// Reject a part name that escapes the package.
///
/// A zip entry named `../../.ssh/authorized_keys` is only dangerous to code
/// that writes entries to disk under their own names. Titan keeps parts in
/// memory and never does — but it does hand part names back out, and a reader
/// that accepts them teaches every future caller that they are safe. Rejecting
/// them here is one line and closes the class.
pub fn check_name(name: &str) -> Result<()> {
    let suspicious = name.starts_with('/')
        || name.starts_with('\\')
        || name.split(['/', '\\']).any(|segment| segment == "..")
        || name.contains('\0')
        // A Windows drive letter: `C:\…` is absolute even without a leading
        // slash.
        || name
            .as_bytes()
            .get(1)
            .is_some_and(|byte| *byte == b':' && name.is_char_boundary(1));
    if suspicious {
        return Err(CoreError::Decode(format!(
            "the package contains an entry named {name:?}, which points outside the file"
        )));
    }
    Ok(())
}

/// Read one entry, refusing to go past the per-part cap however much the
/// stream offers.
///
/// The declared size is a claim; this is the enforcement. A stream that keeps
/// producing bytes past the limit is stopped at the limit rather than believed.
pub fn read_capped<R: std::io::Read>(reader: &mut R, name: &str, hint: u64) -> Result<Vec<u8>> {
    use std::io::Read;

    let capacity = hint.min(1024 * 1024) as usize;
    let mut data = Vec::with_capacity(capacity);
    // One byte past the cap, so hitting it is distinguishable from ending
    // exactly on it.
    let read = reader
        .take(MAX_PART_BYTES + 1)
        .read_to_end(&mut data)
        .map_err(|error| CoreError::Decode(format!("could not read part {name}: {error}")))?;
    if read as u64 > MAX_PART_BYTES {
        return Err(CoreError::Decode(format!(
            "the part {name} is larger than the {MAX_PART_BYTES}-byte limit on a single part"
        )));
    }
    Ok(data)
}

/// Refuse an XML part that is nested too deeply or declares entities.
///
/// Two attacks, one pass, done once per part rather than taught to each of the
/// dozen parsers that read one:
///
/// * **Depth.** Every XML reader here is recursive somewhere — if not in its
///   own code then in the `Drop` of the tree it builds — and a few hundred
///   thousand nested elements overflow the stack. A stack overflow in Rust is
///   an `abort`, not a panic, so no `catch_unwind` boundary can contain it.
/// * **Entities.** `quick_xml` does not expand declared entities, so the
///   billion-laughs expansion cannot happen today. That is a property of the
///   current parser rather than a decision, and a file carrying the attack is
///   not a document anyone needs to open — so it is refused here, where the
///   decision is written down.
///
/// The scan is a single pass over the bytes and understands quoted attribute
/// values, comments and CDATA, because a `>` inside any of the three does not
/// end a tag and a counter that thinks it does can be fooled either way.
pub fn check_xml(name: &str, bytes: &[u8]) -> Result<()> {
    let mut depth: usize = 0;
    let mut deepest: usize = 0;
    let mut at = 0;

    while at < bytes.len() {
        if bytes[at] != b'<' {
            at += 1;
            continue;
        }
        match bytes.get(at + 1) {
            Some(b'/') => {
                depth = depth.saturating_sub(1);
                at = skip_tag(bytes, at);
            }
            Some(b'!') => {
                if bytes[at..].starts_with(b"<!--") {
                    at = find_after(bytes, at + 4, b"-->");
                } else if bytes[at..].starts_with(b"<![CDATA[") {
                    at = find_after(bytes, at + 9, b"]]>");
                } else if bytes[at..].starts_with(b"<!ENTITY") {
                    return Err(CoreError::Decode(format!(
                        "the part {name} declares XML entities, which a document does not need \
                         and an entity-expansion attack does"
                    )));
                } else if bytes[at..].starts_with(b"<!DOCTYPE") {
                    let end = skip_tag(bytes, at);
                    let doctype = &bytes[at..end.min(bytes.len())];
                    if contains(doctype, b"SYSTEM") || contains(doctype, b"PUBLIC") {
                        return Err(CoreError::Decode(format!(
                            "the part {name} points its document type at an external file, which \
                             Titan will not fetch"
                        )));
                    }
                    at = end;
                } else {
                    at = skip_tag(bytes, at);
                }
            }
            Some(b'?') => at = find_after(bytes, at + 2, b"?>"),
            _ => {
                let end = skip_tag(bytes, at);
                // `<tag/>` opens and closes in one breath.
                let self_closing = end >= 2 && bytes.get(end - 2) == Some(&b'/');
                if !self_closing {
                    depth += 1;
                    deepest = deepest.max(depth);
                    if depth > MAX_XML_DEPTH {
                        return Err(CoreError::Decode(format!(
                            "the part {name} nests XML more than {MAX_XML_DEPTH} deep, which no \
                             document does and a stack-exhaustion attack does"
                        )));
                    }
                }
                at = end;
            }
        }
    }
    Ok(())
}

/// Just past the `>` closing the tag beginning at `at`, honouring quotes.
fn skip_tag(bytes: &[u8], at: usize) -> usize {
    let mut index = at + 1;
    let mut quote: Option<u8> = None;
    while index < bytes.len() {
        let byte = bytes[index];
        match quote {
            Some(open) if byte == open => quote = None,
            Some(_) => {}
            None if byte == b'"' || byte == b'\'' => quote = Some(byte),
            None if byte == b'>' => return index + 1,
            None => {}
        }
        index += 1;
    }
    bytes.len()
}

fn find_after(bytes: &[u8], from: usize, needle: &[u8]) -> usize {
    let mut index = from;
    while index + needle.len() <= bytes.len() {
        if &bytes[index..index + needle.len()] == needle {
            return index + needle.len();
        }
        index += 1;
    }
    bytes.len()
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

/// Whether a part is XML by its name, which is how a package declares it.
pub fn is_xml_part(name: &str) -> bool {
    let lowered = name.to_ascii_lowercase();
    lowered.ends_with(".xml") || lowered.ends_with(".rels")
}
