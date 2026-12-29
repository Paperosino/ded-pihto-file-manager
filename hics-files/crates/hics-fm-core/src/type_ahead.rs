//! Ranked type-ahead matching over prepared Unicode search keys, without I/O.
use std::cmp::Ordering;

/// Search text prepared by the Unicode adapter. Both strings must be NFC-normalized;
/// `folded` must use full Unicode case folding, not ASCII lowercase. These are search
/// keys only: filesystem operations must retain the original entry's raw bytes.
///
/// ```
/// use hics_fm_core::{MatchKind, MatchText, type_ahead_rank};
/// let name = MatchText { original: "Straße", folded: "strasse" };
/// let query = MatchText { original: "SS", folded: "ss" };
/// assert_eq!(type_ahead_rank(name, query).unwrap().kind, MatchKind::Substring);
/// assert_eq!(name.original, "Straße");
/// ```
#[derive(Clone, Copy, Debug)]
pub struct MatchText<'a> {
    /// Case-preserving normalized text.
    pub original: &'a str,
    /// Normalized full case-folded text.
    pub folded: &'a str,
}

/// Match class in increasing relevance order. No glob or regex syntax is interpreted.
///
/// ```
/// use hics_fm_core::MatchKind;
/// assert!(MatchKind::Prefix > MatchKind::WordPrefix);
/// assert!(MatchKind::WordPrefix > MatchKind::Substring);
/// assert!(MatchKind::Substring > MatchKind::Subsequence);
/// ```
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
#[non_exhaustive]
pub enum MatchKind {
    /// Ordered characters with gaps.
    Subsequence,
    /// A contiguous occurrence within the name.
    Substring,
    /// Prefix following a space, dash, underscore or period.
    WordPrefix,
    /// Prefix of the full name.
    Prefix,
}

/// Ranking within a tier. Higher values compare as better matches.
/// Tier always takes precedence, so a case bonus cannot invert the strategy order.
///
/// ```
/// use hics_fm_core::{MatchKind, MatchRank};
/// let prefix = MatchRank { kind: MatchKind::Prefix, score: 100 };
/// let exact = MatchRank { score: 105, ..prefix };
/// let word = MatchRank { kind: MatchKind::WordPrefix, score: 85 };
/// assert!(exact > prefix && prefix > word);
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MatchRank {
    /// First successful strategy.
    pub kind: MatchKind,
    /// Nominal score (100/80/60/40), plus a case-sensitive bonus of five,
    /// minus skipped characters before/between subsequence matches.
    pub score: i64,
}
impl Ord for MatchRank {
    fn cmp(&self, other: &Self) -> Ordering {
        self.kind.cmp(&other.kind).then_with(|| self.score.cmp(&other.score))
    }
}
impl PartialOrd for MatchRank {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Rank a name for an already normalized query. Empty queries never match.
/// Unicode normalization/folding belongs to the adapter represented by [`MatchText`].
///
/// ```
/// use hics_fm_core::{MatchKind, MatchRank, MatchText, type_ahead_rank};
/// let name = MatchText { original: "q-file", folded: "q-file" };
/// let query = MatchText { original: "fi", folded: "fi" };
/// assert_eq!(type_ahead_rank(name, query), Some(MatchRank { kind: MatchKind::WordPrefix, score: 85 }));
/// assert_eq!(type_ahead_rank(name, MatchText { original: "", folded: "" }), None);
/// ```
#[must_use]
pub fn type_ahead_rank(name: MatchText<'_>, query: MatchText<'_>) -> Option<MatchRank> {
    let (kind, skipped) = classify(name.folded, query.folded)?;
    let exact_case =
        classify(name.original, query.original).is_some_and(|(exact, _)| exact == kind);
    let base = match kind {
        MatchKind::Prefix => 100,
        MatchKind::WordPrefix => 80,
        MatchKind::Substring => 60,
        MatchKind::Subsequence => 40,
    };
    Some(MatchRank {
        kind,
        score: base + if exact_case { 5 } else { 0 } - i64::try_from(skipped).unwrap_or(i64::MAX),
    })
}
fn classify(name: &str, query: &str) -> Option<(MatchKind, usize)> {
    if query.is_empty() {
        return None;
    }
    if name.starts_with(query) {
        return Some((MatchKind::Prefix, 0));
    }
    // Every remaining strategy needs at least the first UTF-8 byte.
    if !name.as_bytes().contains(query.as_bytes().first()?) {
        return None;
    }
    for (index, character) in name.char_indices() {
        if matches!(character, ' ' | '-' | '_' | '.')
            && name.get(index + character.len_utf8()..).is_some_and(|tail| tail.starts_with(query))
        {
            return Some((MatchKind::WordPrefix, 0));
        }
    }
    if name.contains(query) {
        return Some((MatchKind::Substring, 0));
    }
    let mut wanted = query.chars();
    let mut next = wanted.next()?;
    let mut skipped = 0usize;
    for character in name.chars() {
        if character == next {
            match wanted.next() {
                Some(character) => next = character,
                None => return Some((MatchKind::Subsequence, skipped)),
            }
        } else {
            skipped = skipped.saturating_add(1);
        }
    }
    None
}

/// Scan in cyclic display order, retaining the first candidate at the highest rank.
/// `current` is an optional row; out-of-range values behave like no cursor. When
/// `include_current` is true, the current row is considered first (Backspace mode).
/// Reverse traversal supports previous-match navigation. No list is filtered or sorted.
///
/// Wrap past the last row to find the next prefix.
///
/// ```
/// use hics_fm_core::{MatchKind, MatchRank, MatchText, type_ahead_find, type_ahead_rank,
///     type_ahead_rows};
/// let names = [MatchText { original: "Alpha", folded: "alpha" },
///     MatchText { original: "Beta", folded: "beta" }];
/// let q = MatchText { original: "al", folded: "al" };
/// let rank: MatchRank = type_ahead_rank(names[0], q).unwrap();
/// assert_eq!(rank.kind, MatchKind::Prefix);
/// assert_eq!(rank.score, 100);
/// assert_eq!(type_ahead_rows(2, Some(1), false, false).next(), Some(0));
/// assert_eq!(type_ahead_find(&names, q, Some(1), false, false), Some(0));
/// ```
#[must_use]
pub fn type_ahead_find(
    names: &[MatchText<'_>],
    query: MatchText<'_>,
    current: Option<usize>,
    reverse: bool,
    include_current: bool,
) -> Option<usize> {
    let mut best = None;
    let mut best_rank = None;
    for row in type_ahead_rows(names.len(), current, reverse, include_current) {
        if let Some(rank) = type_ahead_rank(*names.get(row)?, query)
            && best_rank.is_none_or(|previous| rank > previous)
        {
            best = Some(row);
            best_rank = Some(rank);
        }
    }
    best
}

/// Traverse a bounded snapshot in cyclic display order, without allocating a row table.
/// Invalid cursors start from the first (or last, for reverse) row. Empty snapshots
/// produce no rows; include-current is used when editing an existing query.
///
/// ```
/// use hics_fm_core::type_ahead_rows;
/// assert_eq!(type_ahead_rows(3, Some(1), false, false).collect::<Vec<_>>(), [2, 0, 1]);
/// assert_eq!(type_ahead_rows(3, Some(8), true, false).collect::<Vec<_>>(), [2, 1, 0]);
/// assert_eq!(type_ahead_rows(0, None, false, false).next(), None);
/// ```
pub fn type_ahead_rows(
    count: usize,
    current: Option<usize>,
    reverse: bool,
    include_current: bool,
) -> impl Iterator<Item = usize> {
    let current = current.filter(|&row| row < count);
    let start = if count == 0 {
        None
    } else {
        Some(match current {
            Some(row) if include_current => row,
            Some(row) if reverse => {
                if row == 0 {
                    count - 1
                } else {
                    row - 1
                }
            },
            Some(row) => {
                if row + 1 == count {
                    0
                } else {
                    row + 1
                }
            },
            None if reverse => count - 1,
            None => 0,
        })
    };
    std::iter::successors(start, move |&row| {
        Some(if reverse {
            if row == 0 { count - 1 } else { row - 1 }
        } else if row + 1 == count {
            0
        } else {
            row + 1
        })
    })
    .take(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn same(text: &str) -> MatchText<'_> {
        MatchText { original: text, folded: text }
    }
    #[test]
    fn strategies_case_bonus_and_literal_metacharacters() {
        let name = MatchText { original: "Отчёт.docx", folded: "отчёт.docx" };
        let rank = type_ahead_rank(name, MatchText { original: "Отч", folded: "отч" });
        assert_eq!(rank, Some(MatchRank { kind: MatchKind::Prefix, score: 105 }));
        assert_eq!(
            type_ahead_rank(name, same("отч")),
            Some(MatchRank { kind: MatchKind::Prefix, score: 100 })
        );
        assert_eq!(
            type_ahead_rank(same("итоги квартала"), same("кв")),
            Some(MatchRank { kind: MatchKind::WordPrefix, score: 85 })
        );
        assert_eq!(
            type_ahead_rank(name, same("чёт")),
            Some(MatchRank { kind: MatchKind::Substring, score: 65 })
        );
        assert_eq!(
            type_ahead_rank(name, same("отчт")),
            Some(MatchRank { kind: MatchKind::Subsequence, score: 39 })
        );
        assert!(
            type_ahead_rank(same("report"), same("*")).is_none(),
            "asterisk matched report as wildcard"
        );
        assert!(
            type_ahead_rank(same("report?.txt"), same("?")).is_some(),
            "literal question mark missed in report?.txt"
        );
        assert!(type_ahead_rank(name, same("")).is_none(), "empty query matched a name");
        for name in ["a rep", "a-rep", "a_rep", "a.rep"] {
            assert_eq!(
                type_ahead_rank(same(name), same("rep")).map(|rank| rank.kind),
                Some(MatchKind::WordPrefix)
            );
        }
        assert!(
            type_ahead_rank(same("axbxc"), same("abc"))
                > type_ahead_rank(same("a___b___c"), same("abc")),
            "subsequence abc rank violated gap ordering"
        );
        assert_eq!(
            type_ahead_rank(same("аёбёц"), same("абц")),
            Some(MatchRank { kind: MatchKind::Subsequence, score: 43 })
        );
    }
    #[test]
    fn prepared_unicode_keys_support_expansion_and_normalized_text() {
        assert!(
            type_ahead_rank(MatchText { original: "Straße", folded: "strasse" }, same("strasse"))
                .is_some(),
            "case folding missed Straße for strasse"
        );
        assert!(
            type_ahead_rank(MatchText { original: "ЁЖ", folded: "ёж" }, same("ёж")).is_some(),
            "Cyrillic case folding missed ЁЖ"
        );
        // The adapter must normalize decomposed filesystem names before passing these keys.
        assert!(
            type_ahead_rank(same("йога"), same("йо")).is_some(),
            "prefix йо did not match йога"
        );
    }
    #[test]
    fn cyclic_ties_reverse_and_backspace_do_not_reorder_or_filter() {
        let names = [same("file2"), same("other"), same("file10")];
        let query = same("file");
        assert_eq!(type_ahead_find(&names, query, Some(0), false, false), Some(2));
        assert_eq!(type_ahead_find(&names, query, Some(2), false, false), Some(0));
        assert_eq!(type_ahead_find(&names, query, Some(0), true, false), Some(2));
        assert_eq!(type_ahead_find(&names, query, Some(0), false, true), Some(0));
        assert_eq!(type_ahead_find(&names, same("missing"), Some(0), false, false), None);
        assert_eq!(type_ahead_find(&[], query, None, false, false), None);
        assert_eq!(type_ahead_find(&names, query, Some(99), false, false), Some(0));
    }
    #[test]
    fn stronger_tiers_beat_cyclic_nearness_and_case_bonus_breaks_ties() {
        let names = [same("other_report"), same("report"), same("myreport")];
        assert_eq!(type_ahead_find(&names, same("rep"), Some(1), false, false), Some(1));
        let names = [MatchText { original: "Report", folded: "report" }, same("report")];
        assert_eq!(type_ahead_find(&names, same("rep"), Some(1), false, false), Some(1));
        let low = MatchRank { kind: MatchKind::Subsequence, score: 45 };
        let higher = MatchRank { kind: MatchKind::Substring, score: 60 };
        assert!(higher > low, "ranking order reversed: higher={higher:?} low={low:?}");
    }
}
