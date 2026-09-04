//! Find and replace.

use one_pdf::codec::FormatId;
use one_pdf::core::document::Document;
use one_pdf::core::error::CoreError;
use one_pdf::core::search::{Match, SearchQuery};

fn doc(text: &str) -> Document {
    Document::open(text.as_bytes(), FormatId::PlainText).unwrap()
}

fn query(pattern: &str) -> SearchQuery {
    SearchQuery::literal(pattern)
}

#[test]
fn literal_search() {
    let d = doc("the cat sat on the mat");
    let hits = d.find_all(&query("at"), None).unwrap();
    assert_eq!(
        hits,
        vec![
            Match { start: 5, end: 7 },   // cat
            Match { start: 9, end: 11 },  // sat
            Match { start: 20, end: 22 }, // mat
        ]
    );
}

#[test]
fn literal_search_does_not_treat_pattern_as_regex() {
    // A user searching for "a.b" means those three characters.
    let d = doc("a.b axb");
    assert_eq!(d.count_matches(&query("a.b")).unwrap(), 1);
}

#[test]
fn case_insensitive() {
    let d = doc("Cat cat CAT");
    let mut q = query("cat");
    assert_eq!(d.count_matches(&q).unwrap(), 1);
    q.case_sensitive = false;
    assert_eq!(d.count_matches(&q).unwrap(), 3);
}

#[test]
fn whole_word_only() {
    let d = doc("cat concatenate cats cat.");
    let mut q = query("cat");
    assert_eq!(d.count_matches(&q).unwrap(), 4, "substring matches");
    q.whole_word = true;
    assert_eq!(d.count_matches(&q).unwrap(), 2, "only standalone 'cat'");
}

#[test]
fn regex_search() {
    let d = doc("id=1 id=22 id=333");
    let q = SearchQuery {
        pattern: r"id=\d+".to_string(),
        regex: true,
        case_sensitive: true,
        whole_word: false,
    };
    assert_eq!(d.count_matches(&q).unwrap(), 3);
}

#[test]
fn invalid_regex_is_reported_not_panicked() {
    let d = doc("text");
    let q = SearchQuery {
        pattern: "(unclosed".to_string(),
        regex: true,
        case_sensitive: true,
        whole_word: false,
    };
    assert!(matches!(d.count_matches(&q), Err(CoreError::BadPattern(_))));
}

#[test]
fn empty_pattern_is_rejected() {
    let d = doc("text");
    assert!(matches!(
        d.count_matches(&query("")),
        Err(CoreError::BadPattern(_))
    ));
}

/// Match offsets must be UTF-16, or every hit after an astral character lands in the
/// wrong place in the UI.
#[test]
fn match_offsets_are_utf16() {
    let d = doc("𐐷 target");
    let hits = d.find_all(&query("target"), None).unwrap();
    // Astral character = 2 UTF-16 units, space = 1, so the match starts at 3.
    assert_eq!(hits, vec![Match { start: 3, end: 9 }]);
    assert_eq!(d.text_range(3, 9).unwrap(), "target");
}

#[test]
fn find_next_and_prev_with_wrapping() {
    let d = doc("a X b X c");
    let q = query("X");

    assert_eq!(
        d.find_next(&q, 0, false).unwrap(),
        Some(Match { start: 2, end: 3 })
    );
    assert_eq!(
        d.find_next(&q, 3, false).unwrap(),
        Some(Match { start: 6, end: 7 })
    );
    assert_eq!(d.find_next(&q, 7, false).unwrap(), None, "no wrap");
    assert_eq!(
        d.find_next(&q, 7, true).unwrap(),
        Some(Match { start: 2, end: 3 }),
        "wraps to the first"
    );

    assert_eq!(
        d.find_prev(&q, 9, false).unwrap(),
        Some(Match { start: 6, end: 7 })
    );
    assert_eq!(d.find_prev(&q, 2, false).unwrap(), None);
    assert_eq!(
        d.find_prev(&q, 2, true).unwrap(),
        Some(Match { start: 6, end: 7 }),
        "wraps to the last"
    );
}

#[test]
fn find_all_respects_a_limit() {
    let d = doc(&"x ".repeat(1000));
    assert_eq!(d.find_all(&query("x"), Some(10)).unwrap().len(), 10);
}

#[test]
fn replace_all_rewrites_every_match() {
    let mut d = doc("one two one two one");
    let n = d.replace_all(&query("one"), "1").unwrap();
    assert_eq!(n, 3);
    assert_eq!(d.text(), "1 two 1 two 1");
}

#[test]
fn replace_all_is_a_single_undo_step() {
    let mut d = doc("a a a a a");
    d.replace_all(&query("a"), "b").unwrap();
    assert_eq!(d.text(), "b b b b b");

    d.undo().unwrap();
    assert_eq!(d.text(), "a a a a a", "one undo restores all five");
    assert!(!d.stats().can_undo);
}

#[test]
fn replace_all_handles_length_changes() {
    // Growing and shrinking both shift subsequent offsets; applying the edits
    // back-to-front is what keeps them valid.
    let mut d = doc("x x x");
    d.replace_all(&query("x"), "LONGER").unwrap();
    assert_eq!(d.text(), "LONGER LONGER LONGER");

    let mut d = doc("aaa aaa aaa");
    d.replace_all(&query("aaa"), "b").unwrap();
    assert_eq!(d.text(), "b b b");
}

#[test]
fn replace_all_with_capture_groups() {
    let mut d = doc("Smith, John\nDoe, Jane");
    let q = SearchQuery {
        pattern: r"(\w+), (\w+)".to_string(),
        regex: true,
        case_sensitive: true,
        whole_word: false,
    };
    d.replace_all(&q, "$2 $1").unwrap();
    assert_eq!(d.text(), "John Smith\nJane Doe");
}

#[test]
fn literal_replacement_does_not_expand_dollar_signs() {
    // In literal mode "$1" means the characters '$' and '1'.
    let mut d = doc("price: X");
    d.replace_all(&query("X"), "$1").unwrap();
    assert_eq!(d.text(), "price: $1");
}

#[test]
fn replace_all_with_no_matches_changes_nothing() {
    let mut d = doc("hello");
    assert_eq!(d.replace_all(&query("zzz"), "!").unwrap(), 0);
    assert_eq!(d.text(), "hello");
    assert!(!d.stats().dirty);
}

#[test]
fn replace_all_can_delete() {
    let mut d = doc("a-b-c");
    d.replace_all(&query("-"), "").unwrap();
    assert_eq!(d.text(), "abc");
}
