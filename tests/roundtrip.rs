//! Round-trip fidelity.
//!
//! The guarantee under test: **opening a file and saving it without editing
//! must reproduce the original bytes exactly.** An office app that silently
//! rewrites a user's encoding or line endings is corrupting their file, however
//! good it looks on screen.
//!
//! These assert on bytes rather than on the detected charset name. That is
//! deliberate: charset *detection* is statistical and may reasonably pick a
//! different-but-equivalent encoding, while byte-identical round-tripping is
//! the property users actually care about.

use one_pdf::codec::FormatId;
use one_pdf::core::document::Document;
use one_pdf::core::encoding::LineEnding;
use one_pdf::core::error::CoreError;

fn roundtrip(bytes: &[u8]) -> Vec<u8> {
    let doc = Document::open(bytes, FormatId::PlainText).expect("open failed");
    doc.encode().expect("encode failed")
}

fn assert_roundtrip(bytes: &[u8], what: &str) {
    assert_eq!(
        roundtrip(bytes),
        bytes,
        "round trip changed bytes for {what}"
    );
}

#[test]
fn utf8_without_bom() {
    assert_roundtrip("hello world".as_bytes(), "plain ASCII");
    assert_roundtrip("héllo wörld — em dash".as_bytes(), "UTF-8 accents");
    assert_roundtrip("日本語のテキスト".as_bytes(), "UTF-8 CJK");
    assert_roundtrip("astral 𐐷 and 𐐷𐐷 group".as_bytes(), "UTF-8 astral");
}

#[test]
fn utf8_with_bom_keeps_the_bom() {
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice("hello".as_bytes());
    assert_roundtrip(&bytes, "UTF-8 with BOM");

    // And the BOM must not leak into the text itself.
    let doc = Document::open(&bytes, FormatId::PlainText).unwrap();
    assert_eq!(doc.text(), "hello");
    assert!(doc.stats().has_bom);
}

#[test]
fn utf16le_with_bom() {
    let mut bytes = vec![0xFF, 0xFE];
    for unit in "hello ✓".encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    assert_roundtrip(&bytes, "UTF-16LE with BOM");

    let doc = Document::open(&bytes, FormatId::PlainText).unwrap();
    assert_eq!(doc.text(), "hello ✓");
    assert_eq!(doc.stats().charset, "UTF-16LE");
}

#[test]
fn utf16be_with_bom() {
    let mut bytes = vec![0xFE, 0xFF];
    for unit in "hello ✓".encode_utf16() {
        bytes.extend_from_slice(&unit.to_be_bytes());
    }
    assert_roundtrip(&bytes, "UTF-16BE with BOM");

    let doc = Document::open(&bytes, FormatId::PlainText).unwrap();
    assert_eq!(doc.text(), "hello ✓");
    assert_eq!(doc.stats().charset, "UTF-16BE");
}

#[test]
fn utf16_astral_plane_survives() {
    // A surrogate pair is where naive UTF-16 handling breaks.
    let mut bytes = vec![0xFF, 0xFE];
    for unit in "a𐐷b".encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    assert_roundtrip(&bytes, "UTF-16LE astral");
    assert_eq!(
        Document::open(&bytes, FormatId::PlainText).unwrap().text(),
        "a𐐷b"
    );
}

#[test]
fn legacy_single_byte_encoding() {
    // Western European text that is invalid UTF-8, forcing the detector to work.
    // 0xE9 is 'é' in both Latin-1 and Windows-1252.
    let bytes: Vec<u8> = b"Caf\xE9 na \xE7ilada, se\xF1or. Tr\xE8s bien! \
Voil\xE0 une phrase fran\xE7aise assez longue pour la d\xE9tection."
        .to_vec();
    assert_roundtrip(&bytes, "legacy single-byte");
}

#[test]
fn crlf_is_preserved_not_normalised() {
    assert_roundtrip(b"line one\r\nline two\r\n", "CRLF");

    let doc = Document::open(b"a\r\nb\r\n", FormatId::PlainText).unwrap();
    assert_eq!(doc.line_ending(), LineEnding::CrLf);
    // The text keeps its carriage returns; normalising here would be a silent
    // rewrite of every line in the file.
    assert!(doc.text().contains("\r\n"));
}

#[test]
fn lone_cr_and_mixed_endings_are_preserved() {
    assert_roundtrip(b"old mac\rstyle\r", "CR only");
    assert_roundtrip(b"mixed\r\nfile\nhere\r", "mixed endings");

    assert_eq!(
        Document::open(b"a\rb\r", FormatId::PlainText)
            .unwrap()
            .line_ending(),
        LineEnding::Cr
    );
    assert_eq!(
        Document::open(b"a\r\nb\nc", FormatId::PlainText)
            .unwrap()
            .line_ending(),
        LineEnding::Mixed
    );
}

#[test]
fn empty_and_whitespace_only_files() {
    assert_roundtrip(b"", "empty file");
    assert_roundtrip(b"\n", "single newline");
    assert_roundtrip(b"   \t  ", "whitespace only");

    let doc = Document::open(b"", FormatId::PlainText).unwrap();
    assert_eq!(doc.stats().len_utf16, 0);
    assert_eq!(doc.line_ending(), LineEnding::None);
}

#[test]
fn no_trailing_newline_is_not_invented() {
    // Editors that "helpfully" append a final newline change the file.
    assert_roundtrip(b"no trailing newline", "no trailing LF");
}

#[test]
fn utf32_is_refused_rather_than_mis_decoded() {
    // A UTF-32LE BOM begins with a UTF-16LE BOM. Checking UTF-16 first would
    // decode the file into garbage; refusing is the honest outcome.
    let mut bytes = vec![0xFF, 0xFE, 0x00, 0x00];
    bytes.extend_from_slice(&[0x41, 0x00, 0x00, 0x00]); // 'A' in UTF-32LE
    assert_eq!(
        Document::open(&bytes, FormatId::PlainText).unwrap_err(),
        CoreError::UnsupportedFormat("UTF-32".to_string())
    );

    let mut be = vec![0x00, 0x00, 0xFE, 0xFF];
    be.extend_from_slice(&[0x00, 0x00, 0x00, 0x41]);
    assert!(matches!(
        Document::open(&be, FormatId::PlainText),
        Err(CoreError::UnsupportedFormat(_))
    ));
}

#[test]
fn editing_then_saving_keeps_the_original_encoding() {
    // The file was UTF-16LE; an edit must not silently convert it to UTF-8.
    let mut bytes = vec![0xFF, 0xFE];
    for unit in "abc".encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }

    let mut doc = Document::open(&bytes, FormatId::PlainText).unwrap();
    doc.insert(3, "XYZ").unwrap();
    let saved = doc.encode().unwrap();

    let mut expected = vec![0xFF, 0xFE];
    for unit in "abcXYZ".encode_utf16() {
        expected.extend_from_slice(&unit.to_le_bytes());
    }
    assert_eq!(saved, expected);
}
