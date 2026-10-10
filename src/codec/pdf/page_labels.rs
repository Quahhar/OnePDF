//! A document's page labels, kept right when its pages move.
//!
//! Page labels (ISO 32000-1 §12.4.2) are what a reader shows as a page's
//! number: "iii" for the third page of a book's front matter, "A-2" in an
//! appendix, "1" again where the chapters start. They live in the catalogue's
//! `/PageLabels`, a number tree keyed by *page index*: "from page 4 on, decimal
//! numbers starting at 1". Deleting, reordering or adding a page moves every
//! index after it, so the tree as it stands would put the wrong labels on the
//! pages that are left.
//!
//! Until 2026-10-03 every page operation on such a file was refused instead,
//! and journals, books and reports, which nearly all carry labels, could not
//! have a page deleted, extracted or split off. Now the tree is rebuilt for the
//! new order: each page keeps exactly the label it had, and a page that is new
//! continues the numbering of the page before it.

use std::collections::HashSet;

use super::document::PdfDocument;
use super::object::{Dictionary, Object};

/// How deep a number tree may go before it is taken to be malformed.
const MAX_DEPTH: usize = 32;
/// How many ranges a document may declare before the rest are ignored.
const MAX_RANGES: usize = 100_000;

/// One page's label: its numbering style (`/S`), prefix (`/P`) and number.
#[derive(Debug, Clone, PartialEq)]
pub struct PageLabel {
    /// `D`, `R`, `r`, `A` or `a`; none for a label that is the prefix alone.
    pub style: Option<String>,
    /// The prefix as the file wrote it: a text string, kept as its bytes.
    pub prefix: Option<Object>,
    /// The page's number in its style, counted from the range's `/St`.
    pub number: i64,
}

impl PageLabel {
    /// Whether `next` carries on from this label in the same range.
    fn continued_by(&self, next: &PageLabel) -> bool {
        self.style == next.style && self.prefix == next.prefix && next.number == self.number.saturating_add(1)
    }

    fn next(&self) -> PageLabel {
        PageLabel {
            number: self.number.saturating_add(1),
            ..self.clone()
        }
    }
}

/// Every page's label, by page index, when the document has page labels.
/// A page before the first range has none.
pub fn read(document: &PdfDocument, page_count: usize) -> Option<Vec<Option<PageLabel>>> {
    let catalog = document.catalog()?;
    let root = document.resolve(catalog.get("PageLabels")?).as_dict()?;
    let mut ranges: Vec<(i64, Dictionary)> = Vec::new();
    let mut seen = HashSet::new();
    collect(document, root, 0, &mut seen, &mut ranges);
    ranges.sort_by_key(|(start, _)| *start);
    ranges.dedup_by_key(|(start, _)| *start);

    let mut labels = Vec::with_capacity(page_count);
    let mut range = 0usize;
    for index in 0..page_count as i64 {
        while range + 1 < ranges.len() && ranges[range + 1].0 <= index {
            range += 1;
        }
        let label = ranges.get(range).filter(|(start, _)| *start <= index).map(|(start, dict)| {
            let first = dict.get("St").and_then(Object::as_i64).filter(|value| *value >= 1).unwrap_or(1);
            PageLabel {
                style: dict.get("S").and_then(Object::as_name).map(str::to_string),
                prefix: dict.get("P").map(|prefix| document.resolve(prefix).clone()).filter(|p| matches!(p, Object::String(..))),
                number: first.saturating_add(index - start),
            }
        });
        labels.push(label);
    }
    Some(labels)
}

/// The ranges of a number-tree node and its descendants, as (page index, label dictionary).
fn collect(
    document: &PdfDocument,
    node: &Dictionary,
    depth: usize,
    seen: &mut HashSet<*const Dictionary>,
    out: &mut Vec<(i64, Dictionary)>,
) {
    if depth > MAX_DEPTH || out.len() >= MAX_RANGES || !seen.insert(node as *const Dictionary) {
        return;
    }
    if let Some(nums) = node.get("Nums").map(|nums| document.resolve(nums)).and_then(Object::as_array) {
        for pair in nums.chunks(2) {
            let (Some(key), Some(value)) = (pair.first().and_then(Object::as_i64), pair.get(1)) else {
                continue;
            };
            if let Some(dict) = document.resolve(value).as_dict() {
                if key >= 0 && out.len() < MAX_RANGES {
                    out.push((key, dict.clone()));
                }
            }
        }
    }
    if let Some(kids) = node.get("Kids").map(|kids| document.resolve(kids)).and_then(Object::as_array) {
        for kid in kids {
            if let Some(kid) = document.resolve(kid).as_dict() {
                collect(document, kid, depth + 1, seen, out);
            }
        }
    }
}

/// The labels pages carry after an operation: each page's label from before
/// it, by its old index, or, for a page that is new, the next number after
/// the page before it.
pub fn moved(before: &[Option<PageLabel>], order: &[Option<usize>]) -> Vec<Option<PageLabel>> {
    let mut after: Vec<Option<PageLabel>> = Vec::with_capacity(order.len());
    for source in order {
        let label = match source {
            Some(index) => before.get(*index).cloned().flatten(),
            None => after.last().cloned().flatten().map(|previous| previous.next()),
        };
        after.push(label);
    }
    after
}

/// A `/PageLabels` number tree giving each page its label: one range wherever
/// a page does not carry on from the one before it.
pub fn tree(labels: &[Option<PageLabel>]) -> Object {
    let mut nums = Vec::new();
    let mut previous: Option<&PageLabel> = None;
    let mut unlabelled_run = false;
    for (index, label) in labels.iter().enumerate() {
        match label {
            Some(label) => {
                if previous.is_none_or(|before| !before.continued_by(label)) {
                    let mut dict = Dictionary::new();
                    if let Some(style) = &label.style {
                        dict.set("S", Object::Name(style.clone()));
                    }
                    if let Some(prefix) = &label.prefix {
                        dict.set("P", prefix.clone());
                    }
                    if label.number != 1 {
                        dict.set("St", Object::Integer(label.number.max(1)));
                    }
                    nums.push(Object::Integer(index as i64));
                    nums.push(Object::Dictionary(dict));
                }
                previous = Some(label);
                unlabelled_run = false;
            }
            None => {
                // A page that had no label keeps none: an empty range, which
                // labels it with nothing, until a labelled page starts a range.
                if !unlabelled_run {
                    nums.push(Object::Integer(index as i64));
                    nums.push(Object::Dictionary(Dictionary::new()));
                }
                previous = None;
                unlabelled_run = true;
            }
        }
    }
    let mut root = Dictionary::new();
    root.set("Nums", Object::Array(nums));
    Object::Dictionary(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(style: &str, number: i64) -> Option<PageLabel> {
        Some(PageLabel {
            style: Some(style.to_string()),
            prefix: None,
            number,
        })
    }

    #[test]
    fn deleting_a_page_keeps_every_other_pages_label() {
        // i, ii, iii, 1, 2, 3; page "ii" and page "2" go.
        let before = vec![label("r", 1), label("r", 2), label("r", 3), label("D", 1), label("D", 2), label("D", 3)];
        let after = moved(&before, &[Some(0), Some(2), Some(3), Some(5)]);
        assert_eq!(after, vec![label("r", 1), label("r", 3), label("D", 1), label("D", 3)]);
        let Object::Dictionary(root) = tree(&after) else { panic!() };
        let nums = root.get("Nums").and_then(Object::as_array).unwrap();
        // Four ranges: i, iii, 1, 3: none of them carries on from the last.
        assert_eq!(nums.len(), 8);
        assert_eq!(nums[2].as_i64(), Some(1));
        assert_eq!(nums[3].as_dict().unwrap().get("St").and_then(Object::as_i64), Some(3));
    }

    #[test]
    fn a_run_that_carries_on_is_one_range() {
        let labels = vec![label("D", 5), label("D", 6), label("D", 7)];
        let Object::Dictionary(root) = tree(&labels) else { panic!() };
        let nums = root.get("Nums").and_then(Object::as_array).unwrap();
        assert_eq!(nums.len(), 2);
        assert_eq!(nums[1].as_dict().unwrap().get("St").and_then(Object::as_i64), Some(5));
    }

    #[test]
    fn a_new_page_continues_the_numbering_before_it() {
        let before = vec![label("D", 1), label("D", 2)];
        assert_eq!(moved(&before, &[Some(0), None, Some(1)]), vec![label("D", 1), label("D", 2), label("D", 2)]);
        assert_eq!(moved(&before, &[None, Some(0)]), vec![None, label("D", 1)]);
    }
}
