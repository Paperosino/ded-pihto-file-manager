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
    ///
    /// ```
    /// use hics_fm_core::{DirFilter, FilterError};
    /// let mut filter = DirFilter::new();
    /// let input = "name:отчёт size:>10QQ";
    /// filter.set_needle(input);
    /// let error = filter.apply(&[]).unwrap_err();
    /// let (_, span) = error.span().unwrap();
    /// assert_eq!(&input[span], ">10QQ");
    /// assert_eq!(FilterError::InvalidGlob.span(), None);
    /// ```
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
    ///
    /// ```
    /// use hics_fm_core::EntryClass;
    /// assert!(EntryClass::Directory.matches_name("FOLDER"));
    /// assert!(EntryClass::Symlink.matches_name("link"));
    /// assert!(!EntryClass::File.matches_name("dir"));
    /// ```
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
    ///
    /// ```
    /// use hics_fm_core::{DirFilter, MatchMode};
    /// let filter = DirFilter::new();
    /// assert!(!filter.is_active());
    /// assert_eq!(filter.mode(), MatchMode::Plain);
    /// ```
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Change the match mode; the next [`DirFilter::apply`] re-evaluates.
    ///
    /// ```
    /// use hics_fm_core::{DirFilter, MatchMode};
    /// let mut filter = DirFilter::new();
    /// filter.set_needle("*.txt");
    /// assert!(filter.highlights().unwrap().ranges("a.txt").is_empty());
    /// filter.set_mode(MatchMode::Glob);
    /// assert_eq!(filter.highlights().unwrap().ranges("a.txt"), vec![0..5]);
    /// ```
    pub fn set_mode(&mut self, mode: MatchMode) {
        if self.mode != mode {
            self.mode = mode;
            self.dirty = true;
            self.refinement_valid = false;
        }
    }

    /// Change case sensitivity.
    ///
    /// ```
    /// use hics_fm_core::DirFilter;
    /// let mut filter = DirFilter::new();
    /// filter.set_needle("TXT");
    /// assert_eq!(filter.highlights().unwrap().ranges("a.txt"), vec![2..5]);
    /// filter.set_case_sensitive(true);
    /// assert!(filter.highlights().unwrap().ranges("a.txt").is_empty());
    /// ```
    pub fn set_case_sensitive(&mut self, case_sensitive: bool) {
        if self.case_sensitive != case_sensitive {
            self.case_sensitive = case_sensitive;
            self.dirty = true;
            self.refinement_valid = false;
        }
    }

    /// Current match mode.
    ///
    /// ```
    /// use hics_fm_core::{DirFilter, MatchMode};
    /// let mut filter = DirFilter::new();
    /// filter.set_mode(MatchMode::Fuzzy);
    /// filter.set_needle("abc");
    /// assert_eq!(filter.mode(), MatchMode::Fuzzy);
    /// ```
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
    ///
    /// ```
    /// use hics_fm_core::DirFilter;
    /// let mut filter = DirFilter::new();
    /// filter.set_needle("name:report");
    /// filter.apply(&[]).unwrap();
    /// assert!(filter.query().is_some());
    /// filter.set_needle("name:draft");
    /// assert!(filter.query().is_none());
    /// ```
    pub fn set_needle(&mut self, needle: &str) {
        if self.needle != needle {
            self.needle.clear();
            self.needle.push_str(needle);
            self.dirty = true;
            self.query = None;
        }
    }

    /// The parsed form of the needle, when it carries query syntax.
    ///
    /// ```
    /// use hics_fm_core::DirFilter;
    /// let mut filter = DirFilter::new();
    /// filter.set_needle("name:Report");
    /// assert!(filter.query().is_none());
    /// filter.apply(&[]).unwrap();
    /// assert_eq!(filter.query().unwrap().terms[0].text, "Report");
    /// ```
    #[must_use]
    pub fn query(&self) -> Option<&crate::Query> {
        self.query.as_ref()
    }

    /// Whether the filter currently restricts the list.
    ///
    /// ```
    /// use hics_fm_core::DirFilter;
    /// let mut filter = DirFilter::new();
    /// filter.set_needle("draft");
    /// filter.set_needle("");
    /// assert!(filter.is_active()); // A pending change still needs a pass.
    /// filter.apply(&[]).unwrap();
    /// assert!(!filter.is_active());
    /// ```
    #[must_use]
    pub fn is_active(&self) -> bool {
        !self.needle.is_empty() || self.dirty
    }

    /// Current needle.
    ///
    /// ```
    /// use hics_fm_core::DirFilter;
    /// let mut filter = DirFilter::new();
    /// filter.set_needle("Straße");
    /// filter.apply(&[]).unwrap();
    /// assert_eq!(filter.needle(), "Straße");
    /// ```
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
    ///
    /// ```
    /// use hics_fm_core::{DirFilter, MatchMode};
    /// let mut filter = DirFilter::new();
    /// filter.set_needle("-path:archive");
    /// assert!(filter.needs_paths());
    /// filter.set_mode(MatchMode::Glob);
    /// assert!(!filter.needs_paths());
    /// ```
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
    ///
    /// ```
    /// use hics_fm_core::{DirFilter, EntryClass, EntryId, FilterEntry};
    /// let file = FilterEntry {
    ///     id: EntryId(90), name: "notes", size: Some(5), modified: None,
    ///     kind: EntryClass::File, path: None,
    /// };
    /// let rows = [file, FilterEntry { id: EntryId(40), size: None, ..file },
    ///             FilterEntry { id: EntryId(10), size: Some(9), ..file }];
    /// let mut filter = DirFilter::new();
    /// filter.set_needle("size:>4");
    /// assert_eq!(filter.apply(&rows).unwrap(), &[0, 2]);
    /// ```
    pub fn apply(&mut self, entries: &[FilterEntry<'_>]) -> Result<&[u32], FilterError> {
        self.apply_at(entries, now_seconds())
    }

    /// # Errors: returns an error when the operation fails.
    /// [`DirFilter::apply`] with an explicit "now", so a relative `last7d` bound is
    /// testable without waiting for the clock.
    ///
    /// ```
    /// use hics_fm_core::{DirFilter, EntryClass, EntryId, FilterEntry};
    /// let now = 1_700_000_000;
    /// let rows = [FilterEntry {
    ///     id: EntryId(7), name: "notes", size: None, modified: Some(now - 86_400),
    ///     kind: EntryClass::File, path: None,
    /// }];
    /// let mut filter = DirFilter::new();
    /// filter.set_needle("mtime:<last7d");
    /// assert_eq!(filter.apply_at(&rows, now).unwrap(), &[0]);
    /// assert!(filter.apply_at(&rows, now + 8 * 86_400).unwrap().is_empty());
    /// ```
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
    ///
    /// ```
    /// use hics_fm_core::{DirFilter, MatchMode};
    /// let mut filter = DirFilter::new();
    /// filter.set_mode(MatchMode::Glob);
    /// filter.set_needle("*.txt");
    /// filter.clear();
    /// assert_eq!(filter.needle(), "");
    /// assert_eq!(filter.mode(), MatchMode::Glob);
    /// assert!(filter.refine(&[]).is_none());
    /// ```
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
    ///
    /// ```
    /// use hics_fm_core::DirFilter;
    /// let mut filter = DirFilter::new();
    /// filter.set_needle("size:>20");
    /// assert!(filter.highlights().unwrap().ranges("20.txt").is_empty());
    /// ```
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
    ///
    /// ```
    /// use hics_fm_core::DirFilter;
    /// let mut filter = DirFilter::new();
    /// filter.set_needle("ss");
    /// let text = "Straße";
    /// let ranges = filter.highlights().unwrap().ranges(text);
    /// assert_eq!(ranges, vec![4..6]);
    /// assert_eq!(&text[ranges[0].clone()], "ß");
    /// ```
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
                        if let Some((i, _)) = chars.find(|(_, b)| *b == c)
                            && let Some(span) = hit.get_mut(i..i + c.len_utf8())
                        {
                            span.fill(true)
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
    ///
    /// ```
    /// use hics_fm_core::{FilterError, NameGlob};
    /// assert!(matches!(NameGlob::compile("dir/*.txt", false), Err(FilterError::InvalidGlob)));
    /// assert!(NameGlob::compile("*.txt", false).is_ok());
    /// ```
    pub fn compile(pattern: &str, sensitive: bool) -> Result<Self, FilterError> {
        if pattern.is_empty() || pattern.len() > 4096 || pattern.contains('/') {
            return Err(FilterError::InvalidGlob);
        }
        let prepared = matching_text(pattern, sensitive)?;
        Ok(Self { pattern: compile_glob(&prepared)?, sensitive })
    }
    /// # Errors: returns an error when the operation fails.
    /// Match the same normalized name the directory filter sees.
    ///
    /// ```
    /// use hics_fm_core::NameGlob;
    /// let glob = NameGlob::compile("*.TXT", false).unwrap();
    /// assert!(glob.matches("notes.txt").unwrap());
    /// assert!(!glob.matches("notes.txt.bak").unwrap());
    /// assert!(!glob.matches("dir/notes.txt").unwrap());
    /// ```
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
mod tests;
