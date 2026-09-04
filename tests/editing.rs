//! Editing, offsets and undo/redo.

use one_pdf::codec::FormatId;
use one_pdf::core::document::Document;
use one_pdf::core::error::CoreError;

fn doc(text: &str) -> Document {
    Document::open(text.as_bytes(), FormatId::PlainText).unwrap()
}

#[test]
fn insert_delete_replace() {
    let mut d = doc("hello world");

    d.insert(5, ",").unwrap();
    assert_eq!(d.text(), "hello, world");

    d.delete(0, 6).unwrap();
    assert_eq!(d.text(), " world");

    d.replace(0, 6, "there").unwrap();
    assert_eq!(d.text(), "there");
}

#[test]
fn insert_at_the_very_end_is_allowed() {
    let mut d = doc("abc");
    d.insert(3, "d").unwrap();
    assert_eq!(d.text(), "abcd");
}

/// The case that breaks naive implementations: Dart counts UTF-16 code units,
/// so an astral character occupies **two** offsets, not one.
#[test]
fn offsets_are_utf16_code_units_not_chars() {
    let d = doc("a𐐷b");
    let stats = d.stats();
    assert_eq!(stats.len_utf16, 4, "a=1, astral=2 (surrogate pair), b=1");
    assert_eq!(stats.len_chars, 3, "three Unicode scalar values");
    assert_eq!(stats.len_bytes, 6, "1 + 4 + 1 bytes in UTF-8");

    // Offset 3 is immediately after the astral character, matching what Dart reports.
    let mut d = doc("a𐐷b");
    d.insert(3, "X").unwrap();
    assert_eq!(d.text(), "a𐐷Xb");
}

#[test]
fn slicing_across_a_surrogate_pair() {
    let d = doc("a𐐷b");
    assert_eq!(d.text_range(0, 1).unwrap(), "a");
    assert_eq!(d.text_range(1, 3).unwrap(), "𐐷");
    assert_eq!(d.text_range(3, 4).unwrap(), "b");
    assert_eq!(d.text_range(0, 4).unwrap(), "a𐐷b");
}

/// An offset landing between the two halves of a surrogate pair is malformed
/// input. It must not panic — a panic across the FFI boundary crashes the app.
#[test]
fn offset_inside_a_surrogate_pair_does_not_panic() {
    let mut d = doc("a𐐷b");
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = d.insert(2, "X");
        d.text()
    }));
    assert!(result.is_ok(), "must not panic on a split surrogate offset");
}

#[test]
fn out_of_bounds_is_an_error_not_a_panic() {
    let mut d = doc("abc");
    assert!(matches!(
        d.insert(99, "x"),
        Err(CoreError::OutOfBounds { .. })
    ));
    assert!(matches!(
        d.delete(0, 99),
        Err(CoreError::OutOfBounds { .. })
    ));
    assert!(matches!(
        d.delete(2, 1),
        Err(CoreError::InvertedRange { start: 2, end: 1 })
    ));
    // A failed edit must leave the document untouched.
    assert_eq!(d.text(), "abc");
}

#[test]
fn undo_and_redo() {
    let mut d = doc("abc");
    assert!(!d.stats().can_undo);

    d.insert(3, "def").unwrap();
    assert_eq!(d.text(), "abcdef");
    assert!(d.stats().can_undo);

    d.undo().unwrap();
    assert_eq!(d.text(), "abc");
    assert!(d.stats().can_redo);

    d.redo().unwrap();
    assert_eq!(d.text(), "abcdef");
}

#[test]
fn undo_of_a_replace_is_a_single_step() {
    // A replace is delete+insert internally; undoing it half-way would leave
    // the document in a state the user never saw.
    let mut d = doc("hello world");
    d.replace(0, 5, "goodbye").unwrap();
    assert_eq!(d.text(), "goodbye world");

    d.undo().unwrap();
    assert_eq!(d.text(), "hello world", "one undo must restore everything");
    assert!(!d.stats().can_undo);
}

#[test]
fn editing_after_undo_clears_the_redo_stack() {
    let mut d = doc("abc");
    d.insert(3, "X").unwrap();
    d.undo().unwrap();
    assert!(d.stats().can_redo);

    d.insert(3, "Y").unwrap();
    assert!(!d.stats().can_redo, "a new edit forks the timeline");
    assert_eq!(d.text(), "abcY");
}

#[test]
fn undo_past_the_beginning_errors() {
    let mut d = doc("abc");
    assert_eq!(d.undo().unwrap_err(), CoreError::NothingToUndo);
    assert_eq!(d.redo().unwrap_err(), CoreError::NothingToRedo);
}

#[test]
fn multi_step_undo_unwinds_in_order() {
    let mut d = doc("");
    d.insert(0, "one ").unwrap();
    d.insert(4, "two ").unwrap();
    d.insert(8, "three").unwrap();
    assert_eq!(d.text(), "one two three");

    d.undo().unwrap();
    assert_eq!(d.text(), "one two ");
    d.undo().unwrap();
    assert_eq!(d.text(), "one ");
    d.undo().unwrap();
    assert_eq!(d.text(), "");
}

#[test]
fn dirty_flag_and_revision() {
    let mut d = doc("abc");
    assert!(!d.stats().dirty, "freshly opened is clean");
    assert_eq!(d.stats().revision, 0);

    d.insert(0, "x").unwrap();
    assert!(d.stats().dirty);
    assert_eq!(d.stats().revision, 1);

    // encode() must NOT clear dirty — Flutter does the write and it may fail.
    let _ = d.encode().unwrap();
    assert!(d.stats().dirty, "still unsaved until the write succeeds");

    assert!(d.mark_saved(1));
    assert!(!d.stats().dirty);
}

#[test]
fn an_old_save_acknowledgement_cannot_clear_a_newer_edit() {
    let mut d = doc("abc");
    d.insert(3, "d").unwrap();
    let encoded_revision = d.revision();
    let _ = d.encode().unwrap();
    d.insert(4, "e").unwrap();

    assert!(!d.mark_saved(encoded_revision));
    assert!(d.stats().dirty);
    assert_eq!(d.text(), "abcde");
}

#[test]
fn a_late_old_save_acknowledgement_redirties_a_newer_saved_state() {
    let mut d = doc("abc");
    d.insert(3, "d").unwrap();
    let old_revision = d.revision();
    d.insert(4, "e").unwrap();
    let new_revision = d.revision();

    assert!(d.mark_saved(new_revision));
    assert!(!d.stats().dirty);
    assert!(!d.mark_saved(old_revision));
    assert!(d.stats().dirty);
}

#[test]
fn a_no_op_replace_does_not_dirty_the_document() {
    let mut d = doc("abc");
    d.replace(1, 1, "").unwrap();
    assert!(!d.stats().dirty);
    assert_eq!(d.stats().revision, 0);
}

#[test]
fn line_counting() {
    assert_eq!(doc("").stats().len_lines, 1);
    assert_eq!(doc("one").stats().len_lines, 1);
    assert_eq!(doc("one\ntwo").stats().len_lines, 2);
    assert_eq!(
        doc("one\ntwo\n").stats().len_lines,
        3,
        "trailing LF opens a line"
    );
    assert_eq!(doc("one\r\ntwo").stats().len_lines, 2, "CRLF is one break");
}

#[test]
fn registry_open_and_close() {
    use one_pdf::core::document;

    let before = document::open_count();
    let id = document::register(doc("hello"));
    assert_eq!(document::open_count(), before + 1);

    let text = document::with_document(id, |d| d.text()).unwrap();
    assert_eq!(text, "hello");

    document::with_document_mut(id, |d| d.insert(5, "!"))
        .unwrap()
        .unwrap();
    assert_eq!(document::with_document(id, |d| d.text()).unwrap(), "hello!");

    document::close(id).unwrap();
    assert_eq!(document::open_count(), before);
    assert!(matches!(
        document::with_document(id, |d| d.text()),
        Err(CoreError::NoSuchDocument(_))
    ));
}
