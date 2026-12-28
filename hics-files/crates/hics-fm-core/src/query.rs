//! Query parser for the directory filter and search (docs/spec/09-search-and-index.md §3).
//!
//! The grammar is deliberately small (the spec's own words): terms, `-` negation, `or`/`|`,
//! parentheses, quoted strings and a fixed set of field prefixes. Anything more expressive
//! is the regex mode, not another operator.
//!
//! Three rules shape the error handling:
//!
//! * an unknown field is **not** an error — `foo:bar` is a plain term, because people do
//!   search for names containing a colon (REQ-SEARCH-004);
//! * an empty query is valid and means "no filter" (spec §3.2 rule 5);
//! * every error carries a byte span so the UI can highlight the offending range
//!   (REQ-SEARCH-002), and the parser never panics on any input (REQ-SEARCH-003).
use std::fmt;

use crate::filter::MatchMode;

/// Deepest nesting of parentheses accepted; beyond this the parser reports an error
/// instead of recursing (REQ-SEARCH-003).
pub(crate) const MAX_DEPTH: usize = 32;

/// Default result limit (spec §3.2 rule 6); a larger one needs an explicit user action.
pub const DEFAULT_LIMIT: usize = 10_000;

/// Half-open byte range into the query, for highlighting.
pub type Span = std::ops::Range<usize>;

/// Why a query could not be parsed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ParseErrorCode {
    /// A quote was opened and never closed.
    UnclosedQuote,
    /// A parenthesis was opened and never closed.
    UnbalancedParen,
    /// `tag:` with nothing after it.
    EmptyValue,
    /// A size or period value that is not a number with a known unit.
    BadNumber,
    /// A date that is not `YYYY-MM-DD` or `YYYY-MM-DDTHH:MM`.
    BadDate,
    /// A range whose lower bound is above its upper bound.
    BadRange,
    /// Nesting deeper than the supported 32 levels.
    TooDeep,
}

/// A parse failure with the byte span to highlight.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ParseError {
    /// What went wrong.
    pub code: ParseErrorCode,
    /// Byte range in the original query.
    pub span: Span,
}

/// One term of the query.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TextTerm {
    /// The text to match.
    pub text: String,
    /// The field the text applies to; `None` means "name or path".
    pub field: Option<Field>,
    /// Whether the term excludes matches.
    pub negated: bool,
}

/// A recognised field prefix.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Field {
    /// `name:` — the file name.
    Name,
    /// `path:` — the full path.
    Path,
    /// `ext:` — the extension without the dot.
    Ext,
    /// `mime:` — a MIME type or prefix.
    Mime,
    /// `content:` — text inside the file (needs an index).
    Content,
    /// `tag:` — a metadata tag.
    Tag,
    /// `type:` — `file`, `dir` or `link`.
    Type,
    /// `in:` — a path prefix scope.
    In,
}

/// A comparison operator in a range expression.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Comparison {
    /// `>`
    Greater,
    /// `>=`
    GreaterOrEqual,
    /// `<`
    Less,
    /// `<=`
    LessOrEqual,
    /// `=` or no operator
    Equal,
}

/// A size or time bound, kept as bytes or seconds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Bound {
    /// Comparison against the value.
    pub comparison: Comparison,
    /// Interpret the value as an age relative to now, never an epoch timestamp.
    pub relative: bool,
    /// The value, already scaled.
    pub value: u64,
}

/// A parsed query.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Query {
    /// Positive terms that must all match.
    pub terms: Vec<TextTerm>,
    /// Excluded terms.
    pub negated: Vec<TextTerm>,
    /// `size:` bounds, at most a lower and an upper.
    pub size: Vec<Bound>,
    /// `mtime:` bounds, in seconds since the epoch.
    pub mtime: Vec<Bound>,
    /// Requested limit; [`DEFAULT_LIMIT`] unless given.
    pub limit: usize,
}

struct Parser<'a> {
    input: &'a str,
    position: usize,
    depth: usize,
}

#[derive(Clone, Copy)]
enum RangeKind {
    Size,
    Time,
}

impl ParseErrorCode {
    /// Stable, language-independent diagnostic identifier. The byte span is separate.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::UnclosedQuote => "query.unclosed_quote",
            Self::UnbalancedParen => "query.unbalanced_parenthesis",
            Self::EmptyValue => "query.empty_value",
            Self::BadNumber => "query.bad_number",
            Self::BadDate => "query.bad_date",
            Self::BadRange => "query.bad_range",
            Self::TooDeep => "query.too_deep",
        }
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} start={} end={}", self.code.key(), self.span.start, self.span.end)
    }
}

impl std::error::Error for ParseError {}

impl Field {
    fn from_keyword(word: &str) -> Option<Self> {
        match word.to_ascii_lowercase().as_str() {
            "name" => Some(Self::Name),
            "path" => Some(Self::Path),
            "ext" => Some(Self::Ext),
            "mime" => Some(Self::Mime),
            "content" => Some(Self::Content),
            "tag" => Some(Self::Tag),
            "type" => Some(Self::Type),
            "in" => Some(Self::In),
            // `size:` and `mtime:` are range fields, handled before this lookup.
            _ => None,
        }
    }
}

impl Default for Query {
    fn default() -> Self {
        Self {
            terms: Vec::new(),
            negated: Vec::new(),
            size: Vec::new(),
            mtime: Vec::new(),
            limit: DEFAULT_LIMIT,
        }
    }
}

impl Query {
    /// Whether the query restricts anything.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
            && self.negated.is_empty()
            && self.size.is_empty()
            && self.mtime.is_empty()
    }
}

impl Parser<'_> {
    fn bytes(&self) -> &[u8] {
        self.input.as_bytes()
    }

    fn skip_spaces(&mut self) {
        while self.position < self.input.len()
            && self.input.as_bytes().get(self.position).is_some_and(u8::is_ascii_whitespace)
        {
            self.position += 1;
        }
    }

    fn parse_query(mut self) -> Result<Query, ParseError> {
        let mut query = Query::default();
        loop {
            self.skip_spaces();
            if self.position >= self.input.len() {
                break;
            }
            // OR / AND are accepted and ignored as separators: the filter semantics are
            // "all positive terms match", and a real boolean tree is not in the grammar
            // this implementation covers.
            if self.consume_keyword("or") || self.consume_keyword("and") || self.consume_char(b'|')
            {
                continue;
            }
            self.parse_atom(&mut query)?;
        }
        Ok(query)
    }

    fn consume_char(&mut self, expected: u8) -> bool {
        if self.bytes().get(self.position) == Some(&expected) {
            self.position += 1;
            return true;
        }
        false
    }

    fn consume_keyword(&mut self, word: &str) -> bool {
        let bytes = self.bytes();
        let end = self.position + word.len();
        if end > bytes.len() {
            return false;
        }
        if !bytes
            .get(self.position..end)
            .is_some_and(|slice| slice.eq_ignore_ascii_case(word.as_bytes()))
        {
            return false;
        }
        // A keyword must be a whole word: `ordner` is not `or`.
        if bytes.get(end).is_some_and(|byte| byte.is_ascii_alphanumeric()) {
            return false;
        }
        self.position = end;
        true
    }

    fn parse_atom(&mut self, query: &mut Query) -> Result<(), ParseError> {
        // Every atom must consume something, otherwise the caller's loop spins forever on
        // a byte the parser does not understand (REQ-SEARCH-003: no input may hang).
        let before = self.position;
        let result = self.parse_atom_inner(query);
        if result.is_ok() && self.position == before {
            self.position += 1;
        }
        result
    }

    fn parse_atom_inner(&mut self, query: &mut Query) -> Result<(), ParseError> {
        let start = self.position;
        if self.consume_char(b'(') {
            if self.depth >= MAX_DEPTH {
                return Err(ParseError { code: ParseErrorCode::TooDeep, span: start..start + 1 });
            }
            self.depth += 1;
            let result = self.parse_parenthesised(query);
            self.depth -= 1;
            return result;
        }
        let negated = self.consume_char(b'-');
        let term_start = self.position;
        let (text, end) = self.read_value()?;
        if text.is_empty() {
            return Ok(());
        }
        // A field prefix is recognised only when the key is known; `foo:bar` stays a term.
        if let Some((key, value)) = text.split_once(':') {
            let key_start = term_start;
            if key.eq_ignore_ascii_case("size") {
                let bounds = self.parse_range(value, key_start + 5..end, RangeKind::Size)?;
                query.size.extend(bounds);
                return Ok(());
            }
            if key.eq_ignore_ascii_case("mtime") {
                let bounds = self.parse_range(value, key_start + 6..end, RangeKind::Time)?;
                query.mtime.extend(bounds);
                return Ok(());
            }
            if let Some(field) = Field::from_keyword(key) {
                if value.is_empty() {
                    return Err(ParseError {
                        code: ParseErrorCode::EmptyValue,
                        span: key_start..end,
                    });
                }
                let term = TextTerm { text: value.to_owned(), field: Some(field), negated };
                push_term(query, term, negated);
                return Ok(());
            }
        }
        let term = TextTerm { text, field: None, negated };
        push_term(query, term, negated);
        Ok(())
    }

    fn parse_parenthesised(&mut self, query: &mut Query) -> Result<(), ParseError> {
        let open = self.position - 1;
        loop {
            self.skip_spaces();
            if self.position >= self.input.len() {
                return Err(ParseError {
                    code: ParseErrorCode::UnbalancedParen,
                    span: open..open + 1,
                });
            }
            if self.consume_char(b')') {
                return Ok(());
            }
            if self.consume_keyword("or") || self.consume_keyword("and") || self.consume_char(b'|')
            {
                continue;
            }
            self.parse_atom(query)?;
        }
    }

    /// Read one value: a quoted string, or a run of non-space characters up to `)`.
    fn read_value(&mut self) -> Result<(String, usize), ParseError> {
        if self.bytes().get(self.position) == Some(&b'"') {
            let open = self.position;
            self.position += 1;
            let mut text = String::new();
            while let Some(&byte) = self.bytes().get(self.position) {
                if byte == b'\\' && self.bytes().get(self.position + 1) == Some(&b'"') {
                    text.push('"');
                    self.position += 2;
                    continue;
                }
                if byte == b'"' {
                    self.position += 1;
                    return Ok((text, self.position));
                }
                let character =
                    self.input.get(self.position..).and_then(|tail| tail.chars().next()).ok_or(
                        ParseError {
                            code: ParseErrorCode::UnclosedQuote,
                            span: open..self.input.len(),
                        },
                    )?;
                text.push(character);
                self.position += character.len_utf8();
            }
            Err(ParseError { code: ParseErrorCode::UnclosedQuote, span: open..self.input.len() })
        } else {
            let start = self.position;
            while let Some(&byte) = self.bytes().get(self.position) {
                if byte.is_ascii_whitespace() || byte == b')' || byte == b'(' || byte == b'|' {
                    break;
                }
                self.position += 1;
            }
            Ok((
                self.input
                    .get(start..self.position)
                    .ok_or(ParseError {
                        code: ParseErrorCode::EmptyValue,
                        span: start..self.position,
                    })?
                    .to_owned(),
                self.position,
            ))
        }
    }

    fn parse_range(
        &self,
        value: &str,
        span: Span,
        kind: RangeKind,
    ) -> Result<Vec<Bound>, ParseError> {
        if value.is_empty() {
            return Err(ParseError { code: ParseErrorCode::EmptyValue, span });
        }
        // `min..max`
        if let Some((lower, upper)) = value.split_once("..") {
            let mut low = kind.parse_bound(lower.trim(), span.clone())?;
            let mut high = kind.parse_bound(upper.trim(), span.clone())?;
            if low.relative != high.relative || low.value > high.value {
                return Err(ParseError { code: ParseErrorCode::BadRange, span });
            }
            if low.comparison == Comparison::Equal && high.comparison == Comparison::Equal {
                low.comparison = Comparison::GreaterOrEqual;
                high.comparison = Comparison::LessOrEqual;
            }
            return Ok(vec![low, high]);
        }
        Ok(vec![kind.parse_bound(value, span)?])
    }
}

impl RangeKind {
    fn parse_bound(self, text: &str, span: Span) -> Result<Bound, ParseError> {
        let (comparison, rest) = if let Some(rest) = text.strip_prefix(">=") {
            (Comparison::GreaterOrEqual, rest)
        } else if let Some(rest) = text.strip_prefix("<=") {
            (Comparison::LessOrEqual, rest)
        } else if let Some(rest) = text.strip_prefix('>') {
            (Comparison::Greater, rest)
        } else if let Some(rest) = text.strip_prefix('<') {
            (Comparison::Less, rest)
        } else if let Some(rest) = text.strip_prefix('=') {
            (Comparison::Equal, rest)
        } else {
            (Comparison::Equal, text)
        };
        let rest = rest.trim();
        let value = match self {
            Self::Size => {
                parse_size(rest).ok_or(ParseError { code: ParseErrorCode::BadNumber, span })?
            },
            Self::Time => {
                parse_time(rest).ok_or(ParseError { code: ParseErrorCode::BadDate, span })?
            },
        };
        let relative = matches!(self, Self::Time)
            && rest.get(..4).is_some_and(|s| s.eq_ignore_ascii_case("last"));
        Ok(Bound { comparison, value, relative })
    }
}

/// # Errors: returns an error when the operation fails.
/// Parse `input`.
///
/// `mode` selects how the text terms are matched later; the parser does not interpret
/// wildcards itself (REQ-SEARCH-001: the mode is explicit).
///
/// Read field constraints and highlight an unfinished quote using its byte span.
///
/// ```
/// use hics_fm_core::{DEFAULT_LIMIT, Field, MatchMode, ParseError, ParseErrorCode,
///     Query, Span, TextTerm, parse_query};
/// let q: Query = parse_query("name:report size:1M..10M mtime:>last7d", MatchMode::Plain).unwrap();
/// assert!(!q.is_empty());
/// assert_eq!(q.limit, DEFAULT_LIMIT);
/// let term: &TextTerm = &q.terms[0];
/// assert_eq!(term.text, "report");
/// assert_eq!(term.field, Some(Field::Name));
/// assert!(!term.negated && q.negated.is_empty());
/// assert_eq!(q.size[0].value, 1024 * 1024);
/// assert_ne!(q.size[0].comparison, q.size[1].comparison);
/// assert!(q.mtime[0].relative);
/// let input = "\"отчёт";
/// let err: ParseError = parse_query(input, MatchMode::Plain).unwrap_err();
/// assert_eq!(err.code, ParseErrorCode::UnclosedQuote);
/// assert_eq!(err.code.key(), "query.unclosed_quote");
/// let span: Span = err.span;
/// assert_eq!(&input[span], input);
/// ```
pub fn parse(input: &str, mode: MatchMode) -> Result<Query, ParseError> {
    // The mode only affects matching, not parsing, so it is not carried here.
    let _ = mode;
    let parser = Parser { input, position: 0, depth: 0 };
    parser.parse_query()
}

fn push_term(query: &mut Query, term: TextTerm, negated: bool) {
    if negated {
        query.negated.push(term);
    } else {
        query.terms.push(term);
    }
}

/// Parse a size with an optional unit; returns bytes.
///
/// The spec's unit table is binary for `K`/`M`/`G`/`T` and explicit for `KiB`/`MiB`/`GiB`,
/// which are the same numbers — the suffix exists to be readable, not different.
fn parse_size(text: &str) -> Option<u64> {
    if text.is_empty() {
        return None;
    }
    // A bare number is bytes; only a suffix starts the unit.
    let digits_end = text.find(|character: char| !character.is_ascii_digit()).unwrap_or(text.len());
    let (digits, unit) = text.split_at(digits_end);
    let number: u64 = digits.parse().ok()?;
    let multiplier: u64 = if unit.is_empty() || unit.eq_ignore_ascii_case("b") {
        1
    } else if unit.eq_ignore_ascii_case("k") || unit.eq_ignore_ascii_case("kib") {
        1024
    } else if unit.eq_ignore_ascii_case("m") || unit.eq_ignore_ascii_case("mib") {
        1024 * 1024
    } else if unit.eq_ignore_ascii_case("g") || unit.eq_ignore_ascii_case("gib") {
        1024 * 1024 * 1024
    } else if unit.eq_ignore_ascii_case("t") {
        1024_u64.pow(4)
    } else {
        return None;
    };
    number.checked_mul(multiplier)
}

/// Parse `last7d`, a date, or `lastNd` into seconds since the epoch.
///
/// `lastN<unit>` yields a *duration*, which the caller turns into an absolute bound; the
/// parser reports it as seconds so the type stays simple and comparable.
fn parse_time(text: &str) -> Option<u64> {
    let lower = text.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("last") {
        let digits_end = rest.find(|character: char| !character.is_ascii_digit())?;
        let (digits, unit) = rest.split_at(digits_end);
        let number: u64 = digits.parse().ok()?;
        let seconds = match unit {
            "h" => 3600,
            "d" => 86_400,
            "w" => 7 * 86_400,
            "m" => 30 * 86_400,
            "y" => 365 * 86_400,
            _ => return None,
        };
        return number.checked_mul(seconds);
    }
    // A date is accepted syntactically here; conversion to an epoch is the caller's job.
    parse_date_seconds(&lower)
}

/// Convert `YYYY-MM-DD` or `YYYY-MM-DDTHH:MM` into seconds since the Unix epoch (UTC).
fn parse_date_seconds(text: &str) -> Option<u64> {
    let (date, time) = match text.split_once('t') {
        Some((date, time)) => (date, Some(time)),
        None => (text, None),
    };
    let digits = |part: &str, width: usize| -> Option<i64> {
        if part.len() != width || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        part.parse().ok()
    };
    let mut parts = date.split('-');
    let year = digits(parts.next()?, 4)?;
    let month = digits(parts.next()?, 2)?;
    let day = digits(parts.next()?, 2)?;
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let last = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    if parts.next().is_some() || !(1..=last).contains(&day) {
        return None;
    }
    let (hour, minute) = if let Some(time) = time {
        let (h, m) = time.split_once(':')?;
        let hour = digits(h, 2)?;
        let minute = digits(m, 2)?;
        if hour > 23 || minute > 59 {
            return None;
        }
        (hour, minute)
    } else {
        (0, 0)
    };
    let days = days_from_civil(year, month, day);
    let seconds = days * 86_400 + hour * 3600 + minute * 60;
    u64::try_from(seconds).ok()
}

/// Days since 1970-01-01 for a proleptic Gregorian date.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_index = (month + 9) % 12;
    let day_of_year = (153 * month_index + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(input: &str) -> Result<Query, ParseError> {
        parse(input, MatchMode::Plain)
    }

    #[test]
    fn an_empty_query_is_valid_and_empty() {
        assert_eq!(Query::default().limit, 10_000);
        let query = plain("").map(|query| query.is_empty()).unwrap_or(false);
        assert!(query, "empty query parsed as nonempty or failed");
        assert!(
            plain("   ").is_ok_and(|query| query.is_empty()),
            "single space parsed as nonempty or failed"
        );
        assert_eq!(plain("").map(|query| query.limit).ok(), Some(DEFAULT_LIMIT));
    }

    /// REQ-SEARCH-004: an unknown field is a plain term, not an error.
    #[test]
    fn an_unknown_field_is_a_plain_term() {
        let query = plain("foo:bar").unwrap_or_default();
        assert_eq!(query.terms.len(), 1);
        assert_eq!(query.terms.first().map(|term| term.text.as_str()), Some("foo:bar"));
        assert_eq!(query.terms.first().and_then(|term| term.field), None);
    }

    /// REQ-SEARCH-005: `-` negates its own term, and a dash inside a word is a word.
    #[test]
    fn negation_applies_to_one_term() {
        let query = plain("отчёт -черновик").unwrap_or_default();
        assert_eq!(query.terms.len(), 1);
        assert_eq!(query.negated.len(), 1);
        assert_eq!(query.negated.first().map(|term| term.text.as_str()), Some("черновик"));
        let inner = plain("report-2026").unwrap_or_default();
        assert_eq!(inner.terms.first().map(|term| term.text.as_str()), Some("report-2026"));
        assert!(inner.negated.is_empty(), "a dash inside a word is not negation");
    }

    #[test]
    fn known_fields_are_recognised_case_insensitively() {
        let query = plain("Name:отчёт EXT:pdf").unwrap_or_default();
        assert_eq!(query.terms.first().and_then(|term| term.field), Some(Field::Name));
        assert_eq!(query.terms.get(1).and_then(|term| term.field), Some(Field::Ext));
    }

    /// REQ-SEARCH-002: an error carries a span that points at the offending bytes.
    #[test]
    fn a_bad_size_reports_the_span_of_the_value() {
        let input = "size:>10QQ";
        let error = plain(input)
            .err()
            .unwrap_or(ParseError { code: ParseErrorCode::EmptyValue, span: 0..0 });
        assert_eq!(error.code, ParseErrorCode::BadNumber);
        assert_eq!(&input[error.span.clone()], ">10QQ");
    }

    #[test]
    fn an_empty_field_value_is_an_error() {
        let input = "tag:";
        let error =
            plain(input).err().unwrap_or(ParseError { code: ParseErrorCode::BadDate, span: 0..0 });
        assert_eq!(error.code, ParseErrorCode::EmptyValue);
    }

    #[test]
    fn an_unclosed_quote_points_at_the_quote() {
        let input = "\"отчёт";
        let error =
            plain(input).err().unwrap_or(ParseError { code: ParseErrorCode::BadDate, span: 0..0 });
        assert_eq!(error.code, ParseErrorCode::UnclosedQuote);
        assert_eq!(error.span.start, 0);
    }

    #[test]
    fn an_unbalanced_parenthesis_is_reported() {
        let error = plain("(a or b")
            .err()
            .unwrap_or(ParseError { code: ParseErrorCode::BadDate, span: 0..0 });
        assert_eq!(error.code, ParseErrorCode::UnbalancedParen);
    }

    #[test]
    fn sizes_scale_to_bytes() {
        assert_eq!(parse_size("10M"), Some(10 * 1024 * 1024));
        assert_eq!(parse_size("1KiB"), Some(1024));
        assert_eq!(parse_size("2"), Some(2));
        assert_eq!(parse_size("10QQ"), None);
    }

    #[test]
    fn a_size_range_yields_both_bounds() {
        let query = plain("size:1M..10M").unwrap_or_default();
        assert_eq!(query.size.len(), 2);
        assert_eq!(query.size.first().map(|bound| bound.value), Some(1024 * 1024));
        assert_eq!(query.size.get(1).map(|bound| bound.value), Some(10 * 1024 * 1024));
    }

    #[test]
    fn an_inverted_range_is_rejected() {
        let error = plain("size:10M..1M")
            .err()
            .unwrap_or(ParseError { code: ParseErrorCode::BadDate, span: 0..0 });
        assert_eq!(error.code, ParseErrorCode::BadRange);
    }

    #[test]
    fn a_period_becomes_a_duration() {
        let query = plain("mtime:>last7d").unwrap_or_default();
        assert_eq!(query.mtime.first().map(|bound| bound.value), Some(7 * 86_400));
    }

    #[test]
    fn calendar_diagnostics_mark_the_exact_utf8_value() {
        for value in [
            "2025-02-29",
            "2024-04-31",
            "2024-01-01T-1:00",
            "9223372036854775807-01-01",
            "2024-01-01T24:00",
        ] {
            let query = format!("📁 отчёт mtime:{value}");
            let error = plain(&query).err();
            assert_eq!(error.as_ref().map(|e| e.code), Some(ParseErrorCode::BadDate));
            assert_eq!(error.and_then(|e| query.get(e.span)), Some(value));
        }
        assert!(plain("mtime:2024-02-29T23:59").is_ok(), "valid leap day");
        assert_eq!(
            plain("mtime:last2d..2026-01-01").err().map(|e| e.code),
            Some(ParseErrorCode::BadRange)
        );
    }

    #[test]
    fn a_date_becomes_seconds_since_the_epoch() {
        assert_eq!(parse_date_seconds("1970-01-01"), Some(0));
        assert_eq!(parse_date_seconds("1970-01-02"), Some(86_400));
        assert_eq!(parse_date_seconds("2026-01-01"), Some(1_767_225_600));
        assert_eq!(parse_date_seconds("2026-13-45"), None);
    }

    /// REQ-SEARCH-003: nesting is bounded, and no input may panic.
    #[test]
    fn deep_nesting_is_refused_rather_than_recursed() {
        let input = format!("{}a{}", "(".repeat(MAX_DEPTH + 1), ")".repeat(MAX_DEPTH + 1));
        let error =
            plain(&input).err().unwrap_or(ParseError { code: ParseErrorCode::BadDate, span: 0..0 });
        assert_eq!(error.code, ParseErrorCode::TooDeep);
        // Exactly at the limit is accepted.
        let ok = format!("{}a{}", "(".repeat(MAX_DEPTH), ")".repeat(MAX_DEPTH));
        assert!(plain(&ok).is_ok(), "the boundary itself must parse");
    }

    #[test]
    fn no_input_panics() {
        // Narrow the search first: a hang is a loop in the parser, so the test timeout
        // reports which input it was. Run with `--exact` and a short timeout.
        // A small brute-force over byte combinations that exercise every branch.
        let alphabet = [b'(', b')', b'"', b'-', b':', b'|', b' ', b'a', b'0', b'9'];
        for first in alphabet {
            for second in alphabet {
                for third in alphabet {
                    let input = String::from_utf8_lossy(&[first, second, third]).into_owned();
                    let _ = plain(&input);
                    let _ = parse(&input, MatchMode::Glob);
                }
            }
        }
    }

    #[test]
    fn and_or_and_pipes_are_accepted_as_separators() {
        let query = plain("отчёт or квартал | finance and 2026").unwrap_or_default();
        assert_eq!(query.terms.len(), 4, "each word is a term: {query:?}");
    }

    #[test]
    fn quoted_text_keeps_spaces() {
        let query = plain("\"квартальный отчёт\"").unwrap_or_default();
        assert_eq!(query.terms.first().map(|term| term.text.as_str()), Some("квартальный отчёт"));
    }
}
