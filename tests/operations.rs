//! Line operations, analysis, conversion and windowed reads.

use one_pdf::codec::FormatId;
use one_pdf::core::document::Document;
use one_pdf::core::encoding::{Charset, LineEnding};
use one_pdf::core::operations::{CaseTransform, SortOptions};

fn doc(text: &str) -> Document {
    Document::open(text.as_bytes(), FormatId::PlainText).unwrap()
}

// ---------------------------------------------------------------------------
// Sorting
// ---------------------------------------------------------------------------

#[test]
fn sort_lines_ascending_and_descending() {
    let mut d = doc("banana\napple\ncherry");
    d.sort_lines(0, 3, SortOptions::default()).unwrap();
    assert_eq!(d.text(), "apple\nbanana\ncherry");

    d.sort_lines(
        0,
        3,
        SortOptions {
            ascending: false,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(d.text(), "cherry\nbanana\napple");
}

#[test]
fn sort_is_case_insensitive_on_request() {
    let mut d = doc("Banana\napple\nCherry");
    d.sort_lines(
        0,
        3,
        SortOptions {
            case_sensitive: false,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(d.text(), "apple\nBanana\nCherry");
}

#[test]
fn sort_can_dedupe() {
    let mut d = doc("b\na\nb\na\nc");
    d.sort_lines(
        0,
        5,
        SortOptions {
            dedupe: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(d.text(), "a\nb\nc");
}

#[test]
fn numeric_sort_orders_by_value_not_lexically() {
    let mut d = doc("file10\nfile2\nfile1");
    d.sort_lines(
        0,
        3,
        SortOptions {
            numeric: false,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(d.text(), "file1\nfile10\nfile2", "lexical puts 10 before 2");

    let mut d = doc("file10\nfile2\nfile1");
    d.sort_lines(
        0,
        3,
        SortOptions {
            numeric: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(d.text(), "file1\nfile2\nfile10");
}

#[test]
fn sorting_only_a_subrange_leaves_the_rest_alone() {
    let mut d = doc("header\nc\na\nb\nfooter");
    d.sort_lines(1, 4, SortOptions::default()).unwrap();
    assert_eq!(d.text(), "header\na\nb\nc\nfooter");
}

// ---------------------------------------------------------------------------
// Line editing
// ---------------------------------------------------------------------------

#[test]
fn duplicate_lines() {
    let mut d = doc("one\ntwo");
    d.duplicate_lines(0, 1).unwrap();
    assert_eq!(d.text(), "one\none\ntwo");
}

#[test]
fn delete_lines_leaves_no_blank_behind() {
    let mut d = doc("one\ntwo\nthree");
    d.delete_lines(1, 2).unwrap();
    assert_eq!(d.text(), "one\nthree");

    // Deleting the final line must take the *preceding* break.
    let mut d = doc("one\ntwo\nthree");
    d.delete_lines(2, 3).unwrap();
    assert_eq!(d.text(), "one\ntwo");

    let mut d = doc("only");
    d.delete_lines(0, 1).unwrap();
    assert_eq!(d.text(), "");
}

#[test]
fn move_lines_up_and_down() {
    let mut d = doc("a\nb\nc");
    d.move_lines(2, 3, -1).unwrap();
    assert_eq!(d.text(), "a\nc\nb");

    let mut d = doc("a\nb\nc");
    d.move_lines(0, 1, 1).unwrap();
    assert_eq!(d.text(), "b\na\nc");
}

#[test]
fn moving_off_the_end_is_a_no_op() {
    let mut d = doc("a\nb\nc");
    d.move_lines(0, 1, -1).unwrap();
    assert_eq!(d.text(), "a\nb\nc", "cannot move the first line up");
    assert!(!d.stats().dirty);

    d.move_lines(2, 3, 1).unwrap();
    assert_eq!(d.text(), "a\nb\nc", "cannot move the last line down");
}

#[test]
fn join_lines() {
    let mut d = doc("hello  \n  world\n  again");
    d.join_lines(0, 3, " ").unwrap();
    assert_eq!(d.text(), "hello world again");
}

#[test]
fn indent_and_outdent() {
    let mut d = doc("a\nb");
    d.indent_lines(0, 2, "    ").unwrap();
    assert_eq!(d.text(), "    a\n    b");

    d.outdent_lines(0, 2, "    ").unwrap();
    assert_eq!(d.text(), "a\nb");
}

#[test]
fn indent_skips_blank_lines() {
    // Indenting a blank line only creates trailing whitespace.
    let mut d = doc("a\n\nb");
    d.indent_lines(0, 3, "  ").unwrap();
    assert_eq!(d.text(), "  a\n\n  b");
}

#[test]
fn outdent_tolerates_mixed_indentation() {
    // A tab-indented line must still outdent when the unit is spaces, or the
    // operation silently does nothing on exactly the files that need fixing.
    let mut d = doc("\ttabbed\n    spaced\n  short");
    d.outdent_lines(0, 3, "    ").unwrap();
    assert_eq!(d.text(), "tabbed\nspaced\nshort");
}

#[test]
fn outdent_on_unindented_text_is_harmless() {
    let mut d = doc("a\nb");
    d.outdent_lines(0, 2, "    ").unwrap();
    assert_eq!(d.text(), "a\nb");
}

#[test]
fn trim_trailing_whitespace() {
    let mut d = doc("a   \nb\t\t\nc");
    d.trim_trailing_whitespace().unwrap();
    assert_eq!(d.text(), "a\nb\nc");
}

#[test]
fn trim_is_a_no_op_when_there_is_nothing_to_trim() {
    let mut d = doc("a\nb");
    d.trim_trailing_whitespace().unwrap();
    assert!(!d.stats().dirty, "must not dirty a clean document");
}

#[test]
fn line_operations_undo_as_one_step() {
    let mut d = doc("c\nb\na");
    d.sort_lines(0, 3, SortOptions::default()).unwrap();
    assert_eq!(d.text(), "a\nb\nc");
    d.undo().unwrap();
    assert_eq!(d.text(), "c\nb\na");
}

// ---------------------------------------------------------------------------
// Case transforms
// ---------------------------------------------------------------------------

#[test]
fn case_transforms() {
    let mut d = doc("hello world. goodbye world!");

    d.transform_case_range(0, 5, CaseTransform::Upper).unwrap();
    assert_eq!(d.text(), "HELLO world. goodbye world!");

    let mut d = doc("hello world");
    d.transform_case_range(0, 11, CaseTransform::Title).unwrap();
    assert_eq!(d.text(), "Hello World");

    let mut d = doc("hello world. goodbye there");
    d.transform_case_range(0, 26, CaseTransform::Sentence)
        .unwrap();
    assert_eq!(d.text(), "Hello world. Goodbye there");

    let mut d = doc("HeLLo");
    d.transform_case_range(0, 5, CaseTransform::Toggle).unwrap();
    assert_eq!(d.text(), "hEllO");

    let mut d = doc("SHOUTING");
    d.transform_case_range(0, 8, CaseTransform::Lower).unwrap();
    assert_eq!(d.text(), "shouting");
}

// ---------------------------------------------------------------------------
// Windowed reads — what the Milestone-2 renderer will page with
// ---------------------------------------------------------------------------

#[test]
fn windowed_line_reads() {
    let d = doc("l0\nl1\nl2\nl3\nl4");
    assert_eq!(d.lines_text(0, 2).unwrap(), "l0\nl1\n");
    assert_eq!(d.lines_text(2, 4).unwrap(), "l2\nl3\n");
    assert_eq!(d.lines_text(4, 5).unwrap(), "l4", "last line has no break");
}

#[test]
fn windowed_reads_reassemble_into_the_original() {
    let text = "alpha\nbeta\ngamma\ndelta\nepsilon";
    let d = doc(text);
    let mut rebuilt = String::new();
    for start in (0..d.line_count()).step_by(2) {
        rebuilt.push_str(&d.lines_text(start, start + 2).unwrap());
    }
    assert_eq!(rebuilt, text, "windows must tile exactly, no gaps or dupes");
}

#[test]
fn window_past_the_end_is_empty_not_an_error() {
    let d = doc("a\nb");
    assert_eq!(d.lines_text(99, 200).unwrap(), "");
    assert_eq!(d.lines_text(1, 999).unwrap(), "b", "clamps to the end");
}

#[test]
fn line_bounds_and_lookup() {
    let d = doc("abc\ndefgh\nij");
    assert_eq!(d.line_bounds(0).unwrap(), (0, 3));
    assert_eq!(d.line_bounds(1).unwrap(), (4, 9));
    assert_eq!(d.line_bounds(2).unwrap(), (10, 12));

    assert_eq!(d.line_of_offset(0).unwrap(), 0);
    assert_eq!(d.line_of_offset(5).unwrap(), 1);
    assert_eq!(d.line_of_offset(11).unwrap(), 2);
}

#[test]
fn line_addressing_is_utf16_aware() {
    let d = doc("a𐐷b\nnext");
    // Line 0 is 4 UTF-16 units: a + surrogate pair + b.
    assert_eq!(d.line_bounds(0).unwrap(), (0, 4));
    assert_eq!(d.line_text(0).unwrap(), "a𐐷b");
    assert_eq!(d.line_bounds(1).unwrap(), (5, 9));
}

#[test]
fn line_reads_work_with_crlf() {
    let d = doc("one\r\ntwo\r\nthree");
    assert_eq!(d.line_text(1).unwrap(), "two", "terminator excluded");
    assert_eq!(d.lines_text(0, 2).unwrap(), "one\r\ntwo\r\n");
}

// ---------------------------------------------------------------------------
// Conversion
// ---------------------------------------------------------------------------

#[test]
fn normalize_line_endings_is_explicit_and_undoable() {
    let mut d = doc("a\r\nb\r\nc");
    d.normalize_line_endings(LineEnding::Lf).unwrap();
    assert_eq!(d.text(), "a\nb\nc");
    assert_eq!(d.line_ending(), LineEnding::Lf);

    d.undo().unwrap();
    assert_eq!(d.text(), "a\r\nb\r\nc");
}

#[test]
fn normalize_to_crlf_does_not_double_up() {
    let mut d = doc("a\r\nb\nc");
    d.normalize_line_endings(LineEnding::CrLf).unwrap();
    assert_eq!(d.text(), "a\r\nb\r\nc", "no CRCRLF");
}

#[test]
fn changing_encoding_changes_the_saved_bytes() {
    let mut d = doc("hi");
    assert_eq!(d.encode().unwrap(), b"hi");

    d.set_encoding(Charset::Utf8, true);
    assert_eq!(d.revision(), 1);
    assert_eq!(d.encode().unwrap(), vec![0xEF, 0xBB, 0xBF, b'h', b'i']);
    assert!(d.stats().dirty, "the bytes on disk would now differ");

    d.set_encoding(Charset::Utf16Le, true);
    assert_eq!(d.revision(), 2);
    assert_eq!(
        d.encode().unwrap(),
        vec![0xFF, 0xFE, b'h', 0x00, b'i', 0x00]
    );
}

#[test]
fn an_encoding_change_invalidates_an_older_save_snapshot() {
    let mut d = doc("hi");
    let old_revision = d.revision();
    d.set_encoding(Charset::Utf8, true);

    assert!(!d.mark_saved(old_revision));
    assert!(d.stats().dirty);
}

// ---------------------------------------------------------------------------
// Statistics
// ---------------------------------------------------------------------------

#[test]
fn text_statistics() {
    let d = doc("Hello world. This is a test!\n\nSecond paragraph here.");
    let s = d.statistics();
    assert_eq!(s.words, 9);
    assert_eq!(s.paragraphs, 2);
    assert_eq!(s.sentences, 3);
    assert_eq!(s.lines, 3);
    assert_eq!(s.characters_no_spaces, s.characters - 9);
    assert_eq!(s.reading_minutes, 1, "rounds up, never reports zero");
}

#[test]
fn statistics_on_an_empty_document() {
    let d = doc("");
    let s = d.statistics();
    assert_eq!(s.words, 0);
    assert_eq!(s.characters, 0);
    assert_eq!(s.lines, 1, "an empty file still has one line");
    assert_eq!(s.reading_minutes, 0);
}

#[test]
fn a_slow_operation_on_one_document_does_not_block_another() {
    // The registry lock covers the map, not the documents. A single lock over
    // the documents themselves meant one slow operation — applying OCR to a
    // large scan, decoding a big image — froze every other open file with it.
    use std::sync::mpsc;
    use std::time::Duration;

    let make = |text: &str| {
        let mut document = Document::blank(FormatId::PlainText).expect("blank");
        document.insert(0, text).expect("type");
        one_pdf::core::document::register(document)
    };
    let slow = make("the document being held");
    let other = make("the document that must stay responsive");

    let (holding, held) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        one_pdf::core::document::with_document_mut(slow, |_| {
            holding.send(()).expect("signal that the lock is held");
            // Hold it until the other thread has finished its work.
            released
                .recv_timeout(Duration::from_secs(10))
                .expect("the second document never completed");
        })
        .expect("the held document exists");
    });

    held.recv_timeout(Duration::from_secs(10))
        .expect("the worker never took its lock");

    // With one global lock this blocks until the worker finishes, and the
    // worker is waiting on this — so the test deadlocks and times out.
    let text = one_pdf::core::document::with_document(other, |document| document.text())
        .expect("the second document must be reachable while the first is held");
    assert_eq!(text, "the document that must stay responsive");

    release.send(()).expect("let the worker go");
    worker.join().expect("worker panicked");
}
