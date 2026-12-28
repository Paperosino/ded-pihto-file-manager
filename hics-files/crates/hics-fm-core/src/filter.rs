//! Plain and fuzzy modes parse fields and negation. Glob and regex treat the whole
//! input (including e.g. `size:>10QQ`) as a name pattern. Malformed queries keep
//! the previous projection and report the byte span including quotes (REQ-SEARCH-002).
//!
//! Directory filter: narrow the visible list without touching the source
//! (docs/spec/09-search-and-index.md §4).
//!
//! The filter never performs I/O. It takes the entries the model already holds and
//! produces a second array of visible positions; the source order is untouched, so
//! clearing the filter is instant and the current sort survives.
//!
//! Two rules from the spec shape the design:
//!
//! * the match mode is **explicit** (REQ-SEARCH-001) — `*` in a name is never taken as a
//!   wildcard, because that broke filtering in the implementation the spec cites;
//! * case-insensitivity uses full Unicode folding (REQ-SEARCH-012), not ASCII lowering, so
//!   `ёж` finds `ЁЖ` and `Straße` finds `STRASSE`.
//!
//! Regex patterns use the workspace engine with bounded compilation and cache sizes.
//! Preserve the case of escape sequences and property names in the expression.
use crate::{EntryId, ParseErrorCode, Span};
mod predicates;
use glob::compile_glob;
use predicates::{bounds_match, matching_text, requires_path, row_text, term_matches};

/// How the needle is matched against a name.
///
/// Downstream matchers must allow new modes.
/// ```compile_fail,E0004
/// use hics_fm_core::MatchMode;
/// fn describe(mode: MatchMode) -> bool {
///     match mode {
///         MatchMode::Plain | MatchMode::Glob => false,
///         MatchMode::Regex | MatchMode::Fuzzy => true,
///     }
/// }
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
#[non_exhaustive]
pub enum MatchMode {
    /// Case-folded substring.
    #[default]
    Plain,
    /// Whole-name glob with `*`, `?` and bracket classes; `*` never crosses a separator.
    Glob,
    /// Bounded Unicode regular expression.
    Regex,
    /// Subsequence match, used by type-ahead.
    Fuzzy,
}

/// Why a pattern could not be applied.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum FilterError {
    /// Malformed or over-budget regular expression.
    InvalidRegex,
    /// ICU rejected or could not normalize a bounded Unicode search key.
    NormalizationFailed,
    /// An empty, reversed or unterminated glob character class.
    InvalidGlob,
    /// The needle uses query syntax (`size:`, `mtime:`, quotes, parentheses) and does not
    /// parse. The code and the **byte** range into the needle are what the UI needs to
    /// point at the offending text (REQ-SEARCH-002).
    QueryParse {
        /// Why the query did not parse.
        code: ParseErrorCode,
        /// Byte range into the needle; half-open, so a non-empty error is never empty.
        span: Span,
    },
}

/// One entry as the filter sees it: an identity and the name text to match.
#[derive(Clone, Copy, Debug)]
pub struct FilterEntry<'a> {
    /// Stable identity, returned in the visible list.
    pub id: EntryId,
    /// Display name; matched case-insensitively when requested.
    pub name: &'a str,
    /// Logical size in bytes, when known; `size:` bounds need it.
    pub size: Option<u64>,
    /// Modification time in seconds since the epoch, when known; `mtime:` needs it.
    pub modified: Option<i64>,
    /// What the entry is; `type:` needs it.
    pub kind: EntryClass,
    /// Full path of the entry, when the caller can supply it; `path:` and `in:` need it.
    pub path: Option<&'a str>,
}

/// The part of an entry's type the filter can express.
///
/// Mirrors the three values the spec lists for `type:` (`file`, `dir`, `link`) without
/// pulling the VFS crate into the core, which the dependency direction forbids.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
#[non_exhaustive]
pub enum EntryClass {
    /// A regular file.
    #[default]
    File,
    /// A directory.
    Directory,
    /// A symbolic link.
    Symlink,
    /// Anything else: a socket, FIFO or device.
    Special,
}

/// Compiled filter state.
#[derive(Debug, Default)]
pub struct DirFilter {
    mode: MatchMode,
    case_sensitive: bool,
    needle: String,
    /// Parsed query when the needle uses field, negation or quote syntax.
    query: Option<crate::Query>,
    /// Positions into the caller's entry slice, in display order.
    visible: Vec<u32>,
    dirty: bool,
    /// A previous complete pass is safe to use as a refinement base.
    refinement_valid: bool,
}

/// A display-only matcher. Ranges refer to the displayed UTF-8 string, never raw filesystem bytes.
pub struct NameHighlights {
    patterns: Vec<Matcher>,
    sensitive: bool,
}

/// A compiled pattern.
enum Matcher {
    /// Everything passes (empty needle).
    All,
    /// Case-folded substring.
    Substring(String),
    Regex(regex::Regex),
    /// Glob segments.
    Glob(regex::Regex),
    /// Case-folded subsequence.
    Subsequence(String),
}

/// Whole-name matcher shared by filtering and pattern selection.
pub struct NameGlob {
    pattern: regex::Regex,
    sensitive: bool,
}

impl FilterError {
    /// Code plus byte range to highlight, when the failure points at a piece of the
    /// needle (REQ-SEARCH-002). Errors about the mode or Unicode normalization point at
    /// no particular bytes and return `None`.
    #[must_use]
    pub fn span(&self) -> Option<(ParseErrorCode, Span)> {
        match self {
            Self::QueryParse { code, span } => Some((*code, span.clone())),
            Self::InvalidRegex | Self::NormalizationFailed | Self::InvalidGlob => None,
        }
    }
}

impl EntryClass {
    /// Whether `text` names this class, as `type:` accepts it.
    #[must_use]
    pub fn matches_name(self, text: &str) -> bool {
        match self {
            Self::File => text.eq_ignore_ascii_case("file"),
            Self::Directory => {
                text.eq_ignore_ascii_case("dir") || text.eq_ignore_ascii_case("folder")
            },
            Self::Symlink => {
                text.eq_ignore_ascii_case("link") || text.eq_ignore_ascii_case("symlink")
            },
            Self::Special => text.eq_ignore_ascii_case("special"),
        }
    }
}

impl DirFilter {
    /// Create an empty filter: everything visible once [`DirFilter::apply`] runs.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Change the match mode; the next [`DirFilter::apply`] re-evaluates.
    pub fn set_mode(&mut self, mode: MatchMode) {
        if self.mode != mode {
            self.mode = mode;
            self.dirty = true;
            self.refinement_valid = false;
        }
    }

    /// Change case sensitivity.
    pub fn set_case_sensitive(&mut self, case_sensitive: bool) {
        if self.case_sensitive != case_sensitive {
            self.case_sensitive = case_sensitive;
            self.dirty = true;
            self.refinement_valid = false;
        }
    }

    /// Current match mode.
    #[must_use]
    pub fn mode(&self) -> MatchMode {
        self.mode
    }

    /// Set the needle.
    ///
    /// A needle with a `field:` prefix or `-negation` is parsed as a query (spec §3.2);
    /// the text terms become substring requirements and the negated terms exclude. Size
    /// and time bounds are parsed but not applied here, because a `DirEntry` filter has no
    /// size input of its own yet.
    pub fn set_needle(&mut self, needle: &str) {
        if self.needle != needle {
            self.needle.clear();
            self.needle.push_str(needle);
            self.dirty = true;
            self.query = None;
        }
    }

    /// The parsed form of the needle, when it carries query syntax.
    #[must_use]
    pub fn query(&self) -> Option<&crate::Query> {
        self.query.as_ref()
    }

    /// Whether the filter currently restricts the list.
    #[must_use]
    pub fn is_active(&self) -> bool {
        !self.needle.is_empty() || self.dirty
    }

    /// Current needle.
    #[must_use]
    pub fn needle(&self) -> &str {
        &self.needle
    }

    /// Whether the needle in `mode` is read as a query rather than as a raw pattern.
    ///
    /// Glob and regex take the whole needle literally as a pattern (spec §4.2), so a
    /// field prefix or a quote there is part of the text being matched, never an error.
    const fn query_applies(mode: MatchMode) -> bool {
        matches!(mode, MatchMode::Plain | MatchMode::Fuzzy)
    }

    /// Whether a projection must prepare full paths for this needle.
    /// Invalid queries are rejected by apply before any row is matched.
    #[must_use]
    pub fn needs_paths(&self) -> bool {
        Self::query_applies(self.mode)
            && self.needle.contains(':')
            && crate::parse_query(&self.needle, self.mode).is_ok_and(|query| requires_path(&query))
    }

    /// # Errors: returns an error when the operation fails.
    /// Recompute the visible positions.
    ///
    /// Returns the positions into `entries` that pass, in the order the caller supplied
    /// them — never resorted (REQ-SEARCH-009).
    pub fn apply(&mut self, entries: &[FilterEntry<'_>]) -> Result<&[u32], FilterError> {
        self.apply_at(entries, now_seconds())
    }

    /// # Errors: returns an error when the operation fails.
    /// [`DirFilter::apply`] with an explicit "now", so a relative `last7d` bound is
    /// testable without waiting for the clock.
    pub fn apply_at(
        &mut self,
        entries: &[FilterEntry<'_>],
        now: i64,
    ) -> Result<&[u32], FilterError> {
        self.apply_at_until(entries, now, || false)?.ok_or(FilterError::NormalizationFailed)
    }

    /// Apply a filter in bounded steps. Cancellation keeps the last full projection.
    ///
    /// # Errors
    /// Invalid queries or normalization failures are returned as in [Self::apply].
    pub fn apply_until(
        &mut self,
        entries: &[FilterEntry<'_>],
        cancel: impl FnMut() -> bool,
    ) -> Result<Option<&[u32]>, FilterError> {
        self.apply_at_until(entries, now_seconds(), cancel)
    }

    fn apply_at_until(
        &mut self,
        entries: &[FilterEntry<'_>],
        now: i64,
        mut cancel: impl FnMut() -> bool,
    ) -> Result<Option<&[u32]>, FilterError> {
        // Any failure invalidates reuse, but leaves the last complete projection and
        // parsed query intact. A later refinement must request a full pass instead.
        self.refinement_valid = false;
        if cancel() {
            return Ok(None);
        }
        let matcher = Matcher::compile(self.mode, &self.needle, self.case_sensitive)?;
        // Keep the parser and the matcher on the same mode predicate.
        let mut query = if Self::query_applies(self.mode) {
            crate::parse_query(&self.needle, self.mode)
                .map_err(|error| FilterError::QueryParse { code: error.code, span: error.span })?
        } else {
            // Pattern syntax cannot also impose size, path or time constraints.
            crate::Query::default()
        };
        let original_query = query.clone(); // Preserve raw spelling for UI/diagnostics.
        for term in query.terms.iter_mut().chain(query.negated.iter_mut()) {
            term.text = matching_text(&term.text, self.case_sensitive)?;
        }
        let needs_path = requires_path(&query);
        let mut visible = Vec::with_capacity(entries.len());
        if self.needle.is_empty() {
            for index in 0..entries.len() {
                if index % 1024 == 0 && cancel() {
                    return Ok(None);
                }
                visible.push(u32::try_from(index).unwrap_or(u32::MAX));
            }
        } else {
            for (position, source) in entries.iter().enumerate() {
                if position % 256 == 0 && cancel() {
                    return Ok(None);
                }
                let name =
                    row_text(source.name, self.case_sensitive || self.mode == MatchMode::Regex)?;
                let path = if needs_path {
                    source.path.map(|path| row_text(path, self.case_sensitive)).transpose()?
                } else {
                    None
                };
                let entry = FilterEntry { name: &name, path: path.as_deref(), ..*source };
                let matches = if self.mode == MatchMode::Plain && !query.is_empty() {
                    // Glob and fuzzy modes match the needle as a pattern; query syntax only
                    // changes the meaning of the plain mode, where a field prefix or `-` is
                    // otherwise literal text.
                    term_matches(&query, &entry)
                } else {
                    matcher.matches(entry.name)
                };
                let bounds_ok = bounds_match(&query, &entry, now);
                if matches && bounds_ok {
                    visible.push(u32::try_from(position).unwrap_or(u32::MAX));
                }
            }
        }
        if cancel() {
            return Ok(None);
        }
        self.visible = visible;
        self.query = Some(original_query);
        self.refinement_valid = true;
        self.dirty = false;
        Ok(Some(&self.visible))
    }

    /// # Errors: returns an error when the operation fails.
    /// Narrow an already-applied result for an extended needle.
    ///
    /// Only the currently visible entries are tested, and their relative order is kept, so
    /// a refinement costs a fraction of a full pass. Returns `None` when the previous
    /// result cannot be reused (no prior pass, or the mode changed).
    ///
    /// Narrow a previous result and highlight its matching text.
    ///
    /// ```
    /// use hics_fm_core::{DirFilter, EntryClass, EntryId, FilterEntry, FilterError,
    ///     MatchMode, NameGlob, NameHighlights};
    /// let entries = [FilterEntry { id: EntryId(7), name: "cat.txt", size: Some(3),
    ///     modified: None, kind: EntryClass::File, path: None }];
    /// assert!(entries[0].kind.matches_name("file"));
    /// let mut f = DirFilter::new();
    /// f.set_mode(MatchMode::Plain);
    /// f.set_case_sensitive(true);
    /// assert_eq!(f.mode(), MatchMode::Plain);
    /// f.set_needle("ca");
    /// assert!(f.is_active() && !f.needs_paths());
    /// assert_eq!(f.apply(&entries).unwrap(), &[0]);
    /// f.set_needle("cat");
    /// assert_eq!(f.refine(&entries).unwrap().unwrap(), &[0]);
    /// let highlights: NameHighlights = f.highlights().unwrap();
    /// assert_eq!(highlights.ranges(entries[0].name), vec![0..3]);
    /// assert_eq!(f.needle(), "cat");
    /// assert!(NameGlob::compile("*.txt", true).unwrap().matches(entries[0].name).unwrap());
    /// f.set_needle("size:1..9");
    /// assert_eq!(f.apply_at(&entries, 0).unwrap(), &[0]);
    /// assert!(f.query().is_some());
    /// f.set_needle("size:>10QQ");
    /// let err: FilterError = f.apply(&entries).unwrap_err();
    /// assert_eq!(&f.needle()[err.span().unwrap().1], ">10QQ");
    /// f.clear();
    /// assert_eq!(f.apply_until(&entries, || false).unwrap(), Some(&[0][..]));
    /// ```
    pub fn refine(&mut self, entries: &[FilterEntry<'_>]) -> Option<Result<&[u32], FilterError>> {
        if self.mode == MatchMode::Regex || !self.refinement_valid || self.visible.is_empty() {
            return None;
        }
        // Extending a negative predicate can bring excluded rows back.
        // Structured queries also need normalized paths and fresh bounds.
        if self.needle.contains([':', '-'])
            || self.query.as_ref().is_some_and(|q| requires_path(q) || !q.negated.is_empty())
        {
            self.refinement_valid = false;
            return Some(self.apply(entries));
        }
        self.refinement_valid = false;
        let matcher = match Matcher::compile(self.mode, &self.needle, self.case_sensitive) {
            Ok(matcher) => matcher,
            Err(error) => return Some(Err(error)),
        };
        // The previous pass parsed, so this normally succeeds; a needle that is not a
        // byte-wise extension of it (`o` → `or` no longer parses as a term) still reports
        // its span rather than matching raw text.
        let by_terms = self.mode == MatchMode::Plain
            && self.query.as_ref().is_some_and(|query| !query.is_empty());
        let query = if let Some(stored) = self.query.as_ref().filter(|_| by_terms) {
            stored.clone()
        } else {
            match crate::parse_query(&self.needle, self.mode) {
                Ok(query) => query,
                Err(error) => {
                    return Some(Err(FilterError::QueryParse {
                        code: error.code,
                        span: error.span,
                    }));
                },
            }
        };
        let mut visible = Vec::with_capacity(self.visible.len());
        // `refine` narrows the previous result only: the bounds and terms were already
        // satisfied by every visible entry, so re-testing the needle is enough.
        for &position in &self.visible {
            let Some(entry) = entries.get(position as usize) else { continue };
            let name = match row_text(entry.name, self.case_sensitive) {
                Ok(name) => name,
                Err(error) => return Some(Err(error)),
            };
            let filter_entry = FilterEntry { name: &name, ..*entry };
            let matches =
                if by_terms { term_matches(&query, &filter_entry) } else { matcher.matches(&name) };
            if matches {
                visible.push(position);
            }
        }
        self.visible = visible;
        self.refinement_valid = true;
        self.dirty = false;
        Some(Ok(&self.visible))
    }

    /// Clear the filter; every entry becomes visible again without a rescan.
    pub fn clear(&mut self) {
        self.refinement_valid = false;
        self.needle.clear();
        self.visible.clear();
        self.dirty = true;
    }
}
impl DirFilter {
    /// # Errors: returns an error when the operation fails.
    /// Compile once for the viewport. Metadata-only terms do not mark a file name.
    pub fn highlights(&self) -> Result<NameHighlights, FilterError> {
        let sensitive = self.case_sensitive || self.mode == MatchMode::Regex;
        let patterns = if self.mode == MatchMode::Plain {
            let query = crate::parse_query(&self.needle, self.mode)
                .map_err(|error| FilterError::QueryParse { code: error.code, span: error.span })?;
            query
                .terms
                .iter()
                .filter(|term| {
                    matches!(term.field, None | Some(crate::Field::Name | crate::Field::Ext))
                })
                .map(|term| Matcher::compile(self.mode, &term.text, sensitive))
                .collect::<Result<_, _>>()?
        } else {
            vec![Matcher::compile(self.mode, &self.needle, self.case_sensitive)?]
        };
        Ok(NameHighlights { patterns, sensitive })
    }
}
impl NameHighlights {
    /// Merge touching ranges. Expanded Unicode folds map to the original character.
    #[must_use]
    pub fn ranges(&self, display: &str) -> Vec<std::ops::Range<usize>> {
        let text = display.trim_start_matches('\u{2068}').trim_end_matches('\u{2069}');
        let origin = display.len() - display.trim_start_matches('\u{2068}').len();
        let Ok(key) = matching_text(text, self.sensitive) else { return Vec::new() };
        let mut hit = vec![false; key.len()];
        for matcher in &self.patterns {
            match matcher {
                Matcher::All => {},
                Matcher::Regex(re) | Matcher::Glob(re) => {
                    for m in re.find_iter(&key) {
                        if let Some(span) = hit.get_mut(m.range()) {
                            span.fill(true)
                        }
                    }
                },
                Matcher::Substring(s) => {
                    for (i, _) in key.match_indices(s) {
                        if let Some(span) = hit.get_mut(i..i + s.len()) {
                            span.fill(true)
                        }
                    }
                },
                Matcher::Subsequence(s) => {
                    let mut chars = key.char_indices();
                    for c in s.chars() {
                        if let Some((i, _)) = chars.find(|(_, b)| *b == c) {
                            if let Some(span) = hit.get_mut(i..i + c.len_utf8()) {
                                span.fill(true)
                            }
                        }
                    }
                },
            }
        }
        let mut ranges: Vec<std::ops::Range<usize>> = Vec::new();
        if !hit.contains(&true) {
            return ranges;
        }
        let mut at = 0;
        for (i, c) in text.char_indices() {
            let len = if text.is_ascii() {
                1
            } else {
                matching_text(&c.to_string(), self.sensitive).map_or(0, |t| t.len())
            };
            if hit.get(at..at + len).is_some_and(|s| s.contains(&true)) {
                let end = origin + i + c.len_utf8();
                if let Some(last) = ranges.last_mut().filter(|r| r.end == origin + i) {
                    last.end = end
                } else {
                    ranges.push(origin + i..end)
                }
            }
            at += len;
        }
        if at != key.len() {
            ranges.clear();
            ranges.push(origin..origin + text.len());
        }
        ranges
    }
}
impl NameGlob {
    /// # Errors: returns an error when the operation fails.
    /// Compile one bounded expression without expanding the Cartesian product of alternatives.
    pub fn compile(pattern: &str, sensitive: bool) -> Result<Self, FilterError> {
        if pattern.is_empty() || pattern.len() > 4096 || pattern.contains('/') {
            return Err(FilterError::InvalidGlob);
        }
        let prepared = matching_text(pattern, sensitive)?;
        Ok(Self { pattern: compile_glob(&prepared)?, sensitive })
    }
    /// # Errors: returns an error when the operation fails.
    /// Match the same normalized name the directory filter sees.
    pub fn matches(&self, name: &str) -> Result<bool, FilterError> {
        Ok(!name.contains('/') && self.pattern.is_match(&matching_text(name, self.sensitive)?))
    }
}

impl Matcher {
    fn compile(mode: MatchMode, needle: &str, case_sensitive: bool) -> Result<Self, FilterError> {
        if needle.is_empty() {
            return Ok(Self::All);
        }
        if mode == MatchMode::Regex && needle.len() > 4096 {
            return Err(FilterError::InvalidRegex);
        }
        let prepared = matching_text(needle, case_sensitive || mode == MatchMode::Regex)?;
        match mode {
            MatchMode::Plain => Ok(Self::Substring(prepared)),
            MatchMode::Fuzzy => Ok(Self::Subsequence(prepared)),
            MatchMode::Regex => regex::RegexBuilder::new(&prepared)
                .case_insensitive(!case_sensitive)
                .size_limit(1_000_000)
                .dfa_size_limit(1_000_000)
                .build()
                .map(Self::Regex)
                .map_err(|_| FilterError::InvalidRegex),
            MatchMode::Glob => compile_glob(&prepared).map(Self::Glob),
        }
    }

    fn matches(&self, name: &str) -> bool {
        match self {
            Self::All => true,
            Self::Regex(pattern) => pattern.is_match(name),
            Self::Substring(needle) => {
                // Folding both sides keeps composites and case mappings symmetric.
                name.contains(needle.as_str())
            },
            Self::Subsequence(needle) => {
                let mut wanted = needle.chars();
                let mut next = wanted.next();
                for character in name.chars() {
                    if Some(character) == next {
                        next = wanted.next();
                        if next.is_none() {
                            return true;
                        }
                    }
                }
                next.is_none()
            },
            Self::Glob(pattern) => !name.contains('/') && pattern.is_match(name),
        }
    }
}

mod glob;

/// Current time in seconds since the epoch.
#[cfg(not(test))]
fn now_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

#[cfg(test)]
fn now_seconds() -> i64 {
    1_700_000_000
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(names: &[&'static str]) -> Vec<FilterEntry<'static>> {
        names
            .iter()
            .enumerate()
            .map(|(index, name)| FilterEntry {
                id: EntryId(index as u64),
                name,
                size: None,
                modified: None,
                kind: EntryClass::File,
                path: None,
            })
            .collect()
    }

    fn visible_names<'a>(list: &[FilterEntry<'a>], positions: &[u32]) -> Vec<&'a str> {
        positions
            .iter()
            .filter_map(|index| list.get(*index as usize).map(|entry| entry.name))
            .collect()
    }

    #[test]
    fn cancelled_filter_preserves_last_complete_projection() -> Result<(), FilterError> {
        let mut filter = DirFilter::new();
        let list = entries(&["alpha", "beta"]);
        filter.set_needle("beta");
        assert_eq!(filter.apply(&list)?, &[1]);
        filter.set_needle("alpha");
        let many = entries(&["alpha"; 1024]);
        let mut checks = 0;
        assert!(
            filter
                .apply_until(&many, || {
                    checks += 1;
                    checks == 3
                })?
                .is_none(),
            "cancelled filter published results"
        );
        assert_eq!(filter.visible, [1]);
        assert!(filter.refine(&many).is_none(), "cancelled filter allowed refinement");
        assert_eq!(filter.apply(&list)?, &[0]);
        Ok(())
    }

    /// REQ-SEARCH-012: case-insensitive matching uses Unicode folding.
    #[test]
    fn plain_matching_folds_unicode_case() {
        let list = entries(&["ЁЖ.txt", "Straße", "report"]);
        let mut filter = DirFilter::new();
        filter.set_needle("ёж");
        let visible = filter.apply(&list).map(<[u32]>::to_vec).unwrap_or_default();
        assert_eq!(visible_names(&list, &visible), vec!["ЁЖ.txt"], "Cyrillic case folding");
        // `ß` folds to `ss`: an ASCII-only fold leaves it as `ß`, so the uppercase form
        // of the needle would not match. This pins the fold on the needle side too.
        filter.set_needle("strasse");
        let visible = filter.apply(&list).map(<[u32]>::to_vec).unwrap_or_default();
        assert_eq!(visible_names(&list, &visible), vec!["Straße"], "ß folds to ss");
        // Honest limitation, verified by substituting an ASCII-only fold: because the
        // name side is folded too, a needle-side fold bug is masked for any pair that
        // folding makes equal. The tests above pin the observable behaviour (Cyrillic and
        // `ß` both match), not the internal symmetry of the two folds.
        // Case-sensitive mode must NOT fold, and must distinguish the two spellings.
        filter.set_case_sensitive(true);
        filter.set_needle("STRASSE");
        let strict = filter.apply(&list).map(<[u32]>::to_vec).unwrap_or_default();
        assert!(strict.is_empty(), "case-sensitive search must not fold ß");
    }

    /// REQ-SEARCH-001: the mode is explicit, so `*` in a plain needle is a literal.
    #[test]
    fn a_star_is_literal_in_plain_mode() {
        let list = entries(&["a*b.txt", "axb.txt"]);
        let mut filter = DirFilter::new();
        filter.set_needle("a*b");
        let visible = filter.apply(&list).map(<[u32]>::to_vec).unwrap_or_default();
        assert_eq!(visible_names(&list, &visible), vec!["a*b.txt"]);
    }

    /// Glob matches the whole name, and `*` does not cross a separator.
    #[test]
    fn selection_and_filter_share_bounded_alternatives() -> Result<(), FilterError> {
        let pattern = "{a,{b,c}}[!0-3]?.{jpg,png}";
        let matcher = NameGlob::compile(pattern, false)?;
        let names = ["A4я.JPG", "b9x.png", "c0y.jpg", "c8😺.png", "d8z.jpg"];
        let mut filter = DirFilter::new();
        filter.set_mode(MatchMode::Glob);
        filter.set_needle(pattern);
        assert_eq!(
            filter.apply(&entries(&names))?,
            [0, 1, 3],
            "nested alternatives and Unicode wildcards"
        );
        for (i, name) in names.iter().enumerate() {
            assert_eq!(matcher.matches(name)?, [0, 1, 3].contains(&i), "name {name:?}");
        }
        assert!(!NameGlob::compile("*.PNG", true)?.matches("a.png")?, "case-sensitive suffix");
        assert!(NameGlob::compile("?.txt", false)?.matches("\n.txt")?, "LF is a valid name byte");
        for bad in [
            "",
            "{a,}",
            "{a",
            "b}",
            "{,b}",
            "[z-a]",
            "[",
            "a/b",
            &"{".repeat(17),
            &"*".repeat(4097),
        ] {
            assert!(NameGlob::compile(bad, false).is_err(), "accepted malformed pattern {bad:?}");
        }
        Ok(())
    }

    #[test]
    fn glob_classes_and_invalid_edits() -> Result<(), FilterError> {
        let list = entries(&["a2", "a3", "я4", "[", "]", "-"]);
        let mut f = DirFilter::new();
        f.set_mode(MatchMode::Glob);
        for (pattern, expected) in [
            ("a[2-3]", vec![0, 1]),
            ("*[!34]", vec![0, 3, 4, 5]),
            ("[А-Я]?", vec![2]),
            ("[[]", vec![3]),
            ("[]-]", vec![4, 5]),
        ] {
            f.set_needle(pattern);
            assert_eq!(f.apply(&list)?, expected);
        }
        for pattern in ["[", "[]", "[!]", "[z-a]", "a[2-"] {
            f.set_needle(pattern);
            assert!(
                matches!(f.apply(&list), Err(FilterError::InvalidGlob)),
                "filter failure returned unexpected error"
            );
        }
        Ok(())
    }

    #[test]
    fn glob_matches_the_whole_name() {
        let list = entries(&["archive.tar.gz", "archive.tar", "notes.txt"]);
        let mut filter = DirFilter::new();
        filter.set_mode(MatchMode::Glob);
        filter.set_needle("*.tar.gz");
        let visible = filter.apply(&list).map(<[u32]>::to_vec).unwrap_or_default();
        assert_eq!(visible_names(&list, &visible), vec!["archive.tar.gz"]);
        // `*.tar` also matches `archive.tar.gz`? No: the pattern must match the whole name.
        filter.set_needle("*.tar");
        let visible = filter.apply(&list).map(<[u32]>::to_vec).unwrap_or_default();
        assert_eq!(visible_names(&list, &visible), vec!["archive.tar"]);
    }

    #[test]
    fn a_separator_never_matches_inside_a_name() {
        let list = entries(&["a/b", "ab"]);
        let mut filter = DirFilter::new();
        filter.set_mode(MatchMode::Glob);
        for pattern in ["a/b", "a?b", "a[/]b", "a[!x]b"] {
            filter.set_needle(pattern);
            assert_eq!(filter.apply(&list), Ok(&[][..]), "{pattern}");
        }
        filter.set_needle("a*b");
        assert_eq!(filter.apply(&list), Ok(&[1][..]));
    }

    /// REQ-SEARCH-009: filtering keeps the caller's order, and clearing restores it.
    #[test]
    fn filtering_preserves_the_display_order() {
        let list = entries(&["zeta", "alpha", "beta"]);
        let mut filter = DirFilter::new();
        filter.set_needle("a");
        let visible = filter.apply(&list).map(<[u32]>::to_vec).unwrap_or_default();
        assert_eq!(visible_names(&list, &visible), vec!["zeta", "alpha", "beta"]);
        filter.clear();
        let visible = filter.apply(&list).map(<[u32]>::to_vec).unwrap_or_default();
        assert_eq!(visible.len(), 3, "clearing shows everything again");
    }

    /// REQ-SEARCH-011: an unusable pattern does not apply and does not panic.
    #[test]
    fn bounded_regex_preserves_escapes_case_and_last_valid_projection() -> Result<(), FilterError> {
        let list = entries(&["a.txt", "1.TXT", "Ёж.txt", "size:123"]);
        let mut filter = DirFilter::new();
        filter.set_mode(MatchMode::Regex);
        filter.set_needle(r"^\D+\.TXT$");
        assert_eq!(filter.apply(&list)?, &[0, 2], "uppercase escape is not a digit matcher");
        filter.set_case_sensitive(true);
        filter.set_needle(r"^Е\x{308}ж\.txt$");
        assert!(
            filter.apply(&list)?.is_empty(),
            "escaped combining mark stays literal in the regex"
        );
        filter.set_needle("^Е\u{308}ж[.]txt$");
        assert_eq!(filter.apply(&list)?, &[2], "NFC spelling");
        for bad in [
            "[".to_owned(),
            "x".repeat(4097),
            "я".repeat(2049),
            "a".repeat(1 << 20),
            r"\w{100000}".to_owned(),
        ] {
            filter.set_needle(&bad);
            assert_eq!(
                filter.apply(&list).err(),
                Some(FilterError::InvalidRegex),
                "reject pattern of {} bytes",
                bad.len()
            );
            assert_eq!(filter.visible, &[2], "keep last complete projection");
        }
        filter.set_needle(r"^size:\d+$");
        assert_eq!(filter.apply(&list)?, &[3], "pattern syntax has no size predicate");
        filter.set_needle(r"^size:\d+$|^a");
        assert!(filter.refine(&list).is_none(), "alternation may broaden results");
        assert_eq!(filter.apply(&list)?, &[0, 3], "full pass restores newly matching rows");
        Ok(())
    }

    /// REQ-SEARCH-003: no pattern may panic, including a long run of wildcards.
    #[test]
    fn pathological_patterns_do_not_panic_or_recurse() {
        let mut filter = DirFilter::new();
        filter.set_mode(MatchMode::Glob);
        let name = "a".repeat(4096);
        let list = vec![FilterEntry {
            id: EntryId(1),
            name: name.as_str(),
            size: None,
            modified: None,
            kind: EntryClass::File,
            path: None,
        }];
        let pattern = format!("{}b", "*".repeat(200));
        filter.set_needle(&pattern);
        let visible = filter.apply(&list).map(<[u32]>::to_vec).unwrap_or_default();
        assert!(visible.is_empty(), "a star run followed by a missing char cannot match");
        filter.set_needle(&"*".repeat(200));
        let visible = filter.apply(&list).map(<[u32]>::to_vec).unwrap_or_default();
        assert_eq!(visible.len(), 1);
    }

    /// REQ-SEARCH-009: refining narrows the previous result and keeps its order.
    #[test]
    fn refining_narrows_without_rescanning_everything() {
        let list = entries(&["report-final.txt", "report.txt", "notes.txt"]);
        let mut filter = DirFilter::new();
        filter.set_needle("report");
        let first = filter.apply(&list).map(<[u32]>::to_vec).unwrap_or_default();
        assert_eq!(visible_names(&list, &first), vec!["report-final.txt", "report.txt"]);
        filter.set_needle("report-final");
        let refined =
            filter.refine(&list).and_then(Result::ok).map(<[u32]>::to_vec).unwrap_or_default();
        assert_eq!(visible_names(&list, &refined), vec!["report-final.txt"]);
    }

    #[test]
    fn fuzzy_matches_a_subsequence() {
        let list = entries(&["Отчёт.docx", "отчет.txt"]);
        let mut filter = DirFilter::new();
        filter.set_mode(MatchMode::Fuzzy);
        filter.set_needle("отчт");
        let visible = filter.apply(&list).map(<[u32]>::to_vec).unwrap_or_default();
        // `отчт` is a subsequence of both names: `о`, `т`, `ч`, `т` appear in order in
        // `отчет` too. Fuzzy narrows, it does not rank, so both are visible.
        assert_eq!(visible_names(&list, &visible), vec!["Отчёт.docx", "отчет.txt"]);
        // Folding maps `ё` to `е`, so both spellings behave alike; a needle whose letters
        // are genuinely out of order matches neither.
        filter.set_needle("отчят");
        let visible = filter.apply(&list).map(<[u32]>::to_vec).unwrap_or_default();
        assert!(visible.is_empty(), "no name contains these letters in order: {visible:?}");
    }

    #[test]
    fn an_empty_needle_shows_everything() {
        let list = entries(&["a", "b"]);
        let mut filter = DirFilter::new();
        filter.set_needle("");
        let visible = filter.apply(&list).map(<[u32]>::to_vec).unwrap_or_default();
        assert_eq!(visible.len(), 2);
    }

    fn run(
        names: &[&str],
        needle: &str,
        mode: MatchMode,
        sensitive: bool,
    ) -> Result<Vec<u32>, FilterError> {
        let entries: Vec<_> = names
            .iter()
            .enumerate()
            .map(|(index, name)| FilterEntry {
                id: EntryId(index as u64),
                name,
                size: None,
                modified: None,
                kind: EntryClass::File,
                path: None,
            })
            .collect();
        let mut filter = DirFilter::new();
        filter.set_mode(mode);
        filter.set_case_sensitive(sensitive);
        filter.set_needle(needle);
        filter.apply(&entries).map(<[u32]>::to_vec)
    }
    #[test]
    fn default_full_fold_does_not_conflate_dotless_i_with_ascii_i() -> Result<(), FilterError> {
        assert_eq!(run(&["I", "ı", "i"], "i", MatchMode::Plain, false)?, vec![0, 2]);
        assert_eq!(run(&["I", "ı", "i"], "ı", MatchMode::Plain, false)?, vec![1]);
        Ok(())
    }
    #[test]
    fn canonical_equivalence_and_expansion_work_in_all_match_modes() -> Result<(), FilterError> {
        for mode in [MatchMode::Plain, MatchMode::Glob, MatchMode::Fuzzy] {
            assert_eq!(run(&["Straße", "STRASSE", "Strase"], "strasse", mode, false)?, vec![0, 1]);
            assert_eq!(run(&["café", "cafe\u{301}", "cafe"], "CAFÉ", mode, false)?, vec![0, 1]);
            assert_eq!(run(&["café", "cafe\u{301}"], "café", mode, true)?, vec![0, 1]);
        }
        Ok(())
    }
    #[test]
    fn accents_compatibility_and_case_are_not_silently_discarded() -> Result<(), FilterError> {
        for mode in [MatchMode::Plain, MatchMode::Glob, MatchMode::Fuzzy] {
            assert_eq!(run(&["café", "cafe"], "cafe", mode, false)?, vec![1]);
            assert_eq!(run(&["Ａ", "A", "a"], "a", mode, false)?, vec![1, 2]);
            assert_eq!(run(&["A", "a"], "a", mode, true)?, vec![1]);
        }
        Ok(())
    }
    #[test]
    fn fields_and_negation_use_the_same_keys_but_raw_entries_remain_unchanged()
    -> Result<(), FilterError> {
        let name = "cafe\u{301}.Straße";
        let path = "/RAW/cafe\u{301}/cafe\u{301}.Straße";
        let entries = [FilterEntry {
            id: EntryId(1),
            name,
            path: Some(path),
            size: None,
            modified: None,
            kind: EntryClass::File,
        }];
        let mut filter = DirFilter::new();
        for needle in ["ext:STRASSE", "path:CAFÉ", "in:/raw/café", "-absent café"] {
            filter.set_needle(needle);
            assert_eq!(filter.apply(&entries)?, &[0]);
        }
        filter.set_needle("-CAFÉ");
        assert!(filter.apply(&entries)?.is_empty(), "filter matched unexpected rows");
        assert_eq!(entries[0].name, name);
        assert_eq!(entries[0].path, Some(path));
        Ok(())
    }
    #[test]
    fn refinement_prepares_names_and_rejects_excessive_keys() -> Result<(), FilterError> {
        let entries = [FilterEntry {
            id: EntryId(1),
            name: "cafe\u{301}",
            path: None,
            size: None,
            modified: None,
            kind: EntryClass::File,
        }];
        let mut filter = DirFilter::new();
        filter.set_needle("ca");
        filter.apply(&entries)?;
        filter.set_needle("CAFÉ");
        assert_eq!(filter.refine(&entries), Some(Ok(&[0][..])));
        filter.set_needle(&"x".repeat(16 * 1024 + 1));
        assert_eq!(filter.apply(&entries), Err(FilterError::NormalizationFailed));
        Ok(())
    }
    #[test]
    fn failed_late_normalization_never_publishes_a_partial_refinement_base()
    -> Result<(), FilterError> {
        fn make(id: u64, name: &str) -> FilterEntry<'_> {
            FilterEntry {
                id: EntryId(id),
                name,
                path: None,
                size: None,
                modified: None,
                kind: EntryClass::File,
            }
        }
        let complete = [make(1, "alpha"), make(2, "alphabet")];
        let mut filter = DirFilter::new();
        filter.set_needle("alpha");
        assert_eq!(filter.apply(&complete)?, &[0, 1]);
        let old_query = filter.query.clone();
        let oversized = "a".repeat(16 * 1024 + 1);
        let broken = [make(1, "alpha"), make(2, &oversized)];
        filter.set_needle("alp");
        assert_eq!(filter.apply(&broken), Err(FilterError::NormalizationFailed));
        assert_eq!(filter.visible, vec![0, 1]);
        // set_needle intentionally cleared query; the failed pass must not replace it.
        assert!(filter.query.is_none(), "cleared filter retained query");
        assert!(old_query.is_some(), "previous query lost before refinement");
        filter.set_needle("alpha");
        assert!(filter.refine(&complete).is_none(), "failed pass cannot become a narrowed base");
        assert_eq!(filter.apply(&complete)?, &[0, 1]);
        filter.set_needle("alph");
        assert_eq!(filter.refine(&broken), Some(Err(FilterError::NormalizationFailed)));
        assert_eq!(filter.visible, vec![0, 1]);
        filter.set_needle("alpha");
        assert!(filter.refine(&complete).is_none(), "complete result requested refinement");
        assert_eq!(filter.apply(&complete)?, &[0, 1]);
        Ok(())
    }
    mod query_integration {
        use super::super::*;

        fn entries(names: &[&'static str]) -> Vec<FilterEntry<'static>> {
            names
                .iter()
                .enumerate()
                .map(|(index, name)| FilterEntry {
                    id: EntryId(index as u64),
                    name,
                    size: None,
                    modified: None,
                    kind: EntryClass::File,
                    path: None,
                })
                .collect()
        }

        fn names<'a>(list: &[FilterEntry<'a>], positions: &[u32]) -> Vec<&'a str> {
            positions
                .iter()
                .filter_map(|index| list.get(*index as usize).map(|entry| entry.name))
                .collect()
        }

        /// REQ-SEARCH-005 through the filter: `-` excludes one term, not the query.
        #[test]
        fn a_negated_term_excludes_only_its_own_matches() {
            let list = entries(&["отчёт.docx", "отчёт-черновик.docx", "письмо.docx"]);
            let mut filter = DirFilter::new();
            filter.set_needle("отчёт -черновик");
            let visible = filter.apply(&list).map(<[u32]>::to_vec).unwrap_or_default();
            assert_eq!(names(&list, &visible), vec!["отчёт.docx"]);
        }

        /// `ext:` matches the extension exactly, not a substring of the whole name.
        #[test]
        fn the_ext_field_matches_the_extension_only() {
            let list = entries(&["report.pdf", "pdf-notes.txt", "scan.PDF"]);
            let mut filter = DirFilter::new();
            filter.set_needle("ext:pdf");
            let visible = filter.apply(&list).map(<[u32]>::to_vec).unwrap_or_default();
            assert_eq!(names(&list, &visible), vec!["report.pdf", "scan.PDF"]);
        }

        /// REQ-SEARCH-004 through the filter: an unknown field still matches the literal text.
        #[test]
        fn an_unknown_field_matches_the_literal_text() {
            let list = entries(&["foo:bar.txt", "other.txt"]);
            let mut filter = DirFilter::new();
            filter.set_needle("foo:bar");
            let visible = filter.apply(&list).map(<[u32]>::to_vec).unwrap_or_default();
            assert_eq!(names(&list, &visible), vec!["foo:bar.txt"]);
        }

        #[test]
        fn a_quoted_needle_keeps_its_spaces() {
            let list = entries(&["квартальный отчёт.docx", "отчёт.docx"]);
            let mut filter = DirFilter::new();
            filter.set_needle("\"квартальный отчёт\"");
            let visible = filter.apply(&list).map(<[u32]>::to_vec).unwrap_or_default();
            assert_eq!(names(&list, &visible), vec!["квартальный отчёт.docx"]);
        }
    }

    mod range {
        use super::super::*;

        /// 2026-01-15T00:00:00Z: a fixed "now" so relative bounds are deterministic.
        const NOW: i64 = 1_768_435_200;
        const DAY: i64 = 86_400;

        fn sized(name: &'static str, size: u64, age_days: i64) -> FilterEntry<'static> {
            FilterEntry {
                id: EntryId(size),
                name,
                size: Some(size),
                modified: Some(NOW - age_days * DAY),
                kind: EntryClass::File,
                path: None,
            }
        }

        fn names<'a>(list: &[FilterEntry<'a>], positions: &[u32]) -> Vec<&'a str> {
            positions
                .iter()
                .filter_map(|index| list.get(*index as usize).map(|entry| entry.name))
                .collect()
        }

        fn run(list: &[FilterEntry<'static>], needle: &str) -> Vec<&'static str> {
            let mut filter = DirFilter::new();
            filter.set_needle(needle);
            let visible = filter.apply_at(list, NOW).map(<[u32]>::to_vec).unwrap_or_default();
            names(list, &visible)
        }

        #[test]
        fn a_size_bound_selects_by_size() {
            let list = [sized("small.bin", 1024, 0), sized("big.bin", 20 * 1024 * 1024, 0)];
            assert_eq!(run(&list, "size:>10M"), vec!["big.bin"]);
            assert_eq!(run(&list, "size:<10M"), vec!["small.bin"]);
        }

        #[test]
        fn date_ranges_preserve_epoch_and_age_units() {
            let mut old = sized("early", 1, 0);
            old.modified = Some(86400);
            let list = [old, sized("today", 2, 0), sized("week", 3, 7), sized("other", 4, 9)];
            assert_eq!(run(&list, "mtime:1970-01-01..1970-01-03"), vec!["early"]);
            assert_eq!(run(&list, "mtime:last0d..last7d"), vec!["today", "week"]);
            assert_eq!(run(&list, "mtime:>last10y"), vec!["early"]);
        }

        #[test]
        fn negative_extension_does_not_exclude_a_name_substring() {
            let list = [sized("txt.bin", 1, 0), sized("plain.txt", 2, 0)];
            assert_eq!(run(&list, "-ext:txt"), vec!["txt.bin"]);
        }

        #[test]
        fn a_size_range_selects_inside_it() {
            let list = [
                sized("tiny.bin", 1024, 0),
                sized("mid.bin", 5 * 1024 * 1024, 0),
                sized("huge.bin", 100 * 1024 * 1024, 0),
            ];
            assert_eq!(run(&list, "size:1M..10M"), vec!["mid.bin"]);
        }

        #[test]
        fn a_relative_time_bound_selects_by_age() {
            let list = [sized("fresh.txt", 10, 1), sized("old.txt", 10, 30)];
            assert_eq!(run(&list, "mtime:<last7d"), vec!["fresh.txt"]);
            assert_eq!(run(&list, "mtime:>last7d"), vec!["old.txt"]);
        }

        #[test]
        fn size_and_name_terms_apply_together() {
            let list = [
                sized("report-2026.pdf", 20 * 1024 * 1024, 0),
                sized("report-2025.pdf", 1024, 0),
                sized("notes.txt", 20 * 1024 * 1024, 0),
            ];
            assert_eq!(run(&list, "report size:>10M"), vec!["report-2026.pdf"]);
        }

        #[test]
        fn a_bound_on_unknown_data_matches_nothing_rather_than_everything() {
            // An entry with no size cannot satisfy `size:>1M`; showing it would silently
            // present an unfiltered list.
            let list = [FilterEntry {
                id: EntryId(1),
                name: "unknown.bin",
                size: None,
                modified: None,
                kind: EntryClass::File,
                path: None,
            }];
            assert!(run(&list, "size:>1M").is_empty(), "size:>1M unexpectedly matched fixture");
            // Without a bound the same entry still matches by name.
            assert_eq!(run(&list, "unknown"), vec!["unknown.bin"]);
        }
    }

    mod field {
        use super::super::*;

        fn entry<'a>(name: &'a str, kind: EntryClass, path: Option<&'a str>) -> FilterEntry<'a> {
            FilterEntry { id: EntryId(1), name, size: None, modified: None, kind, path }
        }

        fn visible(entries: &[FilterEntry<'_>], needle: &str) -> Vec<String> {
            let mut filter = DirFilter::new();
            filter.set_needle(needle);
            filter
                .apply_at(entries, 0)
                .map(|positions| {
                    positions
                        .iter()
                        .filter_map(|index| {
                            entries.get(*index as usize).map(|entry| entry.name.to_owned())
                        })
                        .collect()
                })
                .unwrap_or_default()
        }

        #[test]
        fn the_type_field_selects_by_class() {
            let list = [
                entry("docs", EntryClass::Directory, None),
                entry("photo.jpg", EntryClass::File, None),
                entry("shortcut", EntryClass::Symlink, None),
            ];
            assert_eq!(visible(&list, "type:dir"), vec!["docs"]);
            assert_eq!(visible(&list, "type:file"), vec!["photo.jpg"]);
            assert_eq!(visible(&list, "type:link"), vec!["shortcut"]);
            // An unknown type name selects nothing rather than everything.
            assert!(visible(&list, "type:banana").is_empty(), "unknown type banana matched a row");
        }

        #[test]
        fn path_projection_depends_on_parsed_fields_and_can_restore_rows() -> Result<(), FilterError>
        {
            let list = [
                entry("a", EntryClass::File, Some("/home/Anna/a")),
                entry("b", EntryClass::File, Some("/home/Bob/b")),
            ];
            let mut filter = DirFilter::new();
            filter.set_needle("-in:/HOME/a");
            assert!(filter.needs_paths(), "negative path lost");
            assert_eq!(filter.apply(&list)?, &[1]);
            filter.set_needle("-in:/HOME/al");
            assert_eq!(filter.refine(&list), Some(Ok(&[0, 1][..])));
            filter.set_needle("ext:txt");
            assert!(!filter.needs_paths(), "extension allocated paths");
            filter.set_mode(MatchMode::Regex);
            filter.set_needle("path:abc");
            assert!(!filter.needs_paths(), "literal pattern allocated paths");
            Ok(())
        }

        #[test]
        fn the_path_field_matches_any_segment() {
            let list = [
                entry("a.txt", EntryClass::File, Some("/home/anna/work/a.txt")),
                entry("b.txt", EntryClass::File, Some("/home/bob/work/b.txt")),
            ];
            assert_eq!(visible(&list, "path:anna"), vec!["a.txt"]);
            assert_eq!(visible(&list, "-path:ANNA"), vec!["b.txt"]);
            assert_eq!(visible(&list, "path:/home").len(), 2);
        }

        #[test]
        fn the_in_field_matches_only_a_prefix() {
            let list = [
                entry("a.txt", EntryClass::File, Some("/home/anna/a.txt")),
                entry("b.txt", EntryClass::File, Some("/srv/anna/b.txt")),
            ];
            assert_eq!(visible(&list, "in:/home/anna"), vec!["a.txt"]);
            assert_eq!(visible(&list, "-in:/home/anna"), vec!["b.txt"]);
        }

        #[test]
        fn a_path_term_without_a_path_matches_nothing() {
            // The caller chose not to supply a path; claiming a match would be a lie.
            let list = [entry("a.txt", EntryClass::File, None)];
            assert!(
                visible(&list, "path:anna").is_empty(),
                "path:anna matched outside supported scope"
            );
            // The same entry still matches by name.
            assert_eq!(visible(&list, "a.txt"), vec!["a.txt"]);
        }
    }

    /// REQ-SEARCH-002 end to end through the filter: a query that does not parse reaches the
    /// caller **with** its byte span, and the span cuts the offending text out of the needle.
    ///
    /// Before this, `apply` dropped the parse error (`.ok()`), so the UI learned nothing and
    /// the broken needle was even matched as raw text. Each test below fails if the span is
    /// lost on the way out: the comparison is against the exact substring, not merely against
    /// "there is an error".
    mod query_error_span {
        use super::super::*;

        fn entries(names: &[&'static str]) -> Vec<FilterEntry<'static>> {
            names
                .iter()
                .enumerate()
                .map(|(index, name)| FilterEntry {
                    id: EntryId(index as u64),
                    name,
                    size: Some(1),
                    modified: Some(0),
                    kind: EntryClass::File,
                    path: None,
                })
                .collect()
        }

        /// The visible text a highlighter would select for `error` in `needle`.
        fn highlighted<'a>(needle: &'a str, error: &FilterError) -> Option<&'a str> {
            let (_, span) = error.span()?;
            needle.get(span)
        }

        #[test]
        fn a_bad_size_reports_the_span_of_the_operator_onwards() -> Result<(), FilterError> {
            let list = entries(&["one.txt", "two.txt"]);
            let mut filter = DirFilter::new();
            filter.set_needle("size:>10QQ");
            let error = filter.apply(&list).err().ok_or(FilterError::InvalidGlob)?;
            assert_eq!(
                error.span().map(|(code, _)| code),
                Some(ParseErrorCode::BadNumber),
                "the filter must carry the parser's error code"
            );
            // The spec's own acceptance example: the span points at `>` in `size:>10QQ`.
            assert_eq!(highlighted("size:>10QQ", &error), Some(">10QQ"));
            Ok(())
        }

        #[test]
        fn a_span_is_in_bytes_so_non_ascii_text_before_it_does_not_shift_it()
        -> Result<(), FilterError> {
            let list = entries(&["отчёт.txt"]);
            let needle = "name:отчёт size:>10QQ";
            let mut filter = DirFilter::new();
            filter.set_needle(needle);
            let error = filter.apply(&list).err().ok_or(FilterError::InvalidGlob)?;
            assert_eq!(highlighted(needle, &error), Some(">10QQ"));
            // `отчёт` is two bytes per letter: a character-indexed span would land elsewhere.
            let (_, span) = error.span().ok_or(FilterError::InvalidGlob)?;
            assert_eq!(span.start, "name:отчёт size:".len());
            Ok(())
        }

        #[test]
        fn an_unclosed_quote_highlights_the_opening_quote_to_the_end() -> Result<(), FilterError> {
            let list = entries(&["report.txt"]);
            let needle = "\"отчёт";
            let mut filter = DirFilter::new();
            filter.set_needle(needle);
            let error = filter.apply(&list).err().ok_or(FilterError::InvalidGlob)?;
            assert_eq!(error.span().map(|(code, _)| code), Some(ParseErrorCode::UnclosedQuote));
            assert_eq!(highlighted(needle, &error), Some("\"отчёт"));
            Ok(())
        }

        #[test]
        fn an_unbalanced_parenthesis_highlights_the_opening_one() -> Result<(), FilterError> {
            let list = entries(&["report.txt"]);
            let needle = "report or (draft";
            let mut filter = DirFilter::new();
            filter.set_needle(needle);
            let error = filter.apply(&list).err().ok_or(FilterError::InvalidGlob)?;
            assert_eq!(highlighted(needle, &error), Some("("));
            Ok(())
        }

        /// Every span the filter reports must be a real range of the needle: half-open, in
        /// order, and not past the end. A clobbered or swapped span cannot satisfy this.
        #[test]
        fn every_reported_span_lies_inside_the_needle() -> Result<(), FilterError> {
            let list = entries(&["a.txt"]);
            for needle in ["size:>10QQ", "\"open", "(draft", "tag:", "size:1M..1"] {
                let mut filter = DirFilter::new();
                filter.set_needle(needle);
                let error = filter.apply(&list).err().ok_or(FilterError::InvalidGlob)?;
                assert!(error.span().is_some(), "{needle}: parsed successfully, so no span");
                let (_, span) = error.span().ok_or(FilterError::InvalidGlob)?;
                assert!(span.end <= needle.len(), "{needle}: span {span:?} past the end");
                assert!(span.start < span.end, "{needle}: empty span {span:?}");
                assert!(
                    needle.is_char_boundary(span.start) && needle.is_char_boundary(span.end),
                    "span {span:?} splits UTF-8 in {needle:?}"
                );
            }
            Ok(())
        }

        /// A failure keeps the previous projection: reporting the span must not also blank
        /// the list (REQ-SEARCH-011 keeps the same rule for glob and regex).
        #[test]
        fn a_span_error_keeps_the_previous_result() -> Result<(), FilterError> {
            let list = entries(&["one.txt", "two.txt"]);
            let mut filter = DirFilter::new();
            filter.set_needle("one");
            assert_eq!(filter.apply(&list)?, &[0]);
            filter.set_needle("size:>10QQ");
            assert!(filter.apply(&list).is_err(), "invalid filter application succeeded");
            assert_eq!(filter.visible, vec![0]);
            Ok(())
        }

        /// Modes that do not interpret the needle keep it literal: `size:>10QQ` in Glob is a
        /// pattern, not a query, so nothing is rejected and the one such entry is shown.
        #[test]
        fn a_pattern_mode_treats_range_syntax_as_literal_text() -> Result<(), FilterError> {
            let list = entries(&["size:>10QQ", "other.txt"]);
            let mut filter = DirFilter::new();
            filter.set_mode(MatchMode::Glob);
            filter.set_needle("size:>10QQ");
            assert_eq!(filter.apply(&list)?, &[0]);
            Ok(())
        }

        /// Refinement reports the span even when the previous pass left no stored query.
        #[test]
        fn a_refinement_of_a_bad_needle_reports_its_span() -> Result<(), FilterError> {
            let list = entries(&["one.txt", "two.txt"]);
            let mut filter = DirFilter::new();
            filter.set_needle("one");
            filter.apply(&list)?;
            filter.set_needle("size:>10QQ");
            let refined = filter.refine(&list).ok_or(FilterError::InvalidGlob)?;
            let error = refined.err().ok_or(FilterError::InvalidGlob)?;
            assert_eq!(highlighted("size:>10QQ", &error), Some(">10QQ"));
            Ok(())
        }
    }

    #[test]
    fn highlight_ranges_preserve_spelling() -> Result<(), FilterError> {
        let mut f = DirFilter::new();
        for (mode, query, name, want) in [
            (MatchMode::Plain, "ss", "Straße", "ß"),
            (MatchMode::Plain, "TXT", "a.txt", "txt"),
            (MatchMode::Regex, "[0-9]+", "a123.txt", "123"),
            (MatchMode::Glob, "*.txt", "a.txt", "a.txt"),
            (MatchMode::Fuzzy, "abc", "a_b_c", "abc"),
            (MatchMode::Plain, "size:>20", "20", ""),
        ] {
            f.set_mode(mode);
            f.set_needle(query);
            let got: String = f.highlights()?.ranges(name).into_iter().map(|r| &name[r]).collect();
            assert_eq!(got, want);
        }
        Ok(())
    }
}
