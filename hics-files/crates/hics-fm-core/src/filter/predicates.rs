//! Field predicates and Unicode preparation shared by both filter passes.
use super::{FilterEntry, FilterError};

/// Whether `entry` satisfies the query's size and time bounds.
///
/// A bound on a field the entry does not carry cannot be satisfied: hiding everything
/// would silently change `size:>1M` into "no results" on a listing that has no sizes, so
/// the entry is treated as **not matching** and the caller sees an empty result rather
/// than a wrong one. An entry without a bound on that field is unaffected.
pub(super) fn bounds_match(query: &crate::Query, entry: &FilterEntry<'_>, now: i64) -> bool {
    query.matches_bounds(entry.size, entry.modified, now)
}

impl crate::Query {
    /// Apply the same byte and modification-time constraints during a live search.
    #[must_use]
    pub fn matches_bounds(&self, size: Option<u64>, modified: Option<i64>, now: i64) -> bool {
        let size_ok = range_matches(&self.size, size);
        let time_ok = self.mtime.iter().all(|bound| {
            match modified.and_then(|modified| {
                u64::try_from(modified).ok().map(|instant| (instant, modified))
            }) {
                Some((instant, modified)) => {
                    if bound.relative {
                        let age = u64::try_from(now.saturating_sub(modified)).unwrap_or(0);
                        compare(age, bound.comparison, bound.value)
                    } else {
                        compare(instant, bound.comparison, bound.value)
                    }
                },
                None => false,
            }
        });
        size_ok && time_ok
    }
}

/// Evaluate a list of bounds as a conjunction.
///
/// A `min..max` range arrives as two bounds. If both carry the default `Equal`
/// comparison, the range means `min <= value <= max`; a range never means "equal to both
/// ends", which nothing could satisfy.
fn range_matches(bounds: &[crate::query::Bound], value: Option<u64>) -> bool {
    use crate::query::Comparison;
    let Some(value) = value else { return bounds.is_empty() };
    let both_equal =
        bounds.len() == 2 && bounds.iter().all(|bound| bound.comparison == Comparison::Equal);
    if both_equal {
        let (Some(low), Some(high)) = (bounds.first(), bounds.get(1)) else { return false };
        return value >= low.value && value <= high.value;
    }
    bounds.iter().all(|bound| compare(value, bound.comparison, bound.value))
}

/// Apply one comparison to a value and a bound.
fn compare(value: u64, comparison: crate::query::Comparison, bound: u64) -> bool {
    use crate::query::Comparison;
    match comparison {
        Comparison::Greater => value > bound,
        Comparison::GreaterOrEqual => value >= bound,
        Comparison::Less => value < bound,
        Comparison::LessOrEqual => value <= bound,
        Comparison::Equal => value == bound,
    }
}

/// Search keys only: raw names/paths and operation identities are never rewritten.
pub(super) fn requires_path(query: &crate::Query) -> bool {
    query
        .terms
        .iter()
        .chain(&query.negated)
        .any(|term| matches!(term.field, Some(crate::Field::Path | crate::Field::In)))
}

// Most ASCII entries are already in the requested spelling. Preserve the
// normalizer's size limit even when no allocation is needed.
pub(super) fn row_text(
    text: &str,
    sensitive: bool,
) -> Result<std::borrow::Cow<'_, str>, FilterError> {
    if text.len() <= 16_384
        && text.is_ascii()
        && (sensitive || !text.bytes().any(|b| b.is_ascii_uppercase()))
    {
        return Ok(std::borrow::Cow::Borrowed(text));
    }
    matching_text(text, sensitive).map(std::borrow::Cow::Owned)
}

pub(super) fn matching_text(text: &str, case_sensitive: bool) -> Result<String, FilterError> {
    if text.len() <= 16_384 && text.is_ascii() {
        return Ok(if case_sensitive { text.to_owned() } else { text.to_ascii_lowercase() });
    }
    let key = hics_fm_unicode::prepare(text).map_err(|_| FilterError::NormalizationFailed)?;
    Ok(if case_sensitive { key.original } else { key.folded })
}

/// Whether an entry satisfies every positive term and none of the negated ones.
pub(super) fn term_matches(query: &crate::Query, entry: &FilterEntry<'_>) -> bool {
    // Entry text and query terms are prepared once outside this predicate.
    let extension = entry.name.rsplit_once('.').map(|(_, ext)| ext).unwrap_or_default();
    let matches = |term: &crate::TextTerm| {
        let needle = &term.text;
        match term.field {
            Some(crate::Field::Ext) => extension == needle,
            Some(crate::Field::Type) => entry.kind.matches_name(needle),
            Some(crate::Field::Path) => entry.path.is_some_and(|path| path.contains(needle)),
            Some(crate::Field::In) => entry.path.is_some_and(|path| path.starts_with(needle)),
            _ => entry.name.contains(needle),
        }
    };
    query.terms.iter().all(matches) && !query.negated.iter().any(matches)
}
