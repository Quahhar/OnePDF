//! Which writing systems a recognizer reads, from its own character set.

use std::collections::BTreeMap;

use unicode_script::{Script, UnicodeScript};

/// How many of `characters` belong to each script, by ISO 15924 code
/// (`Latn`, `Cyrl`, `Hani`, …). Characters every script shares: digits,
/// punctuation, combining marks: are not counted.
pub fn coverage(characters: &[String]) -> BTreeMap<&'static str, usize> {
    let mut counts = BTreeMap::new();
    for character in characters {
        let mut chars = character.chars();
        let (Some(ch), None) = (chars.next(), chars.next()) else { continue };
        let script = ch.script();
        if matches!(script, Script::Common | Script::Inherited | Script::Unknown) {
            continue;
        }
        *counts.entry(script.short_name()).or_default() += 1;
    }
    counts
}

#[cfg(test)]
mod tests {
    use super::coverage;

    #[test]
    fn counts_letters_by_script_and_skips_shared_characters() {
        let characters: Vec<String> = ["a", "b", "中", "1", "₦", " ", "\u{301}", "д", "ab"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let counts = coverage(&characters);
        assert_eq!(counts.into_iter().collect::<Vec<_>>(), [("Cyrl", 1), ("Hani", 1), ("Latn", 2)]);
    }
}
