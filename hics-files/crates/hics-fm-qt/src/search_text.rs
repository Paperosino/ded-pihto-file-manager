//! ICU-backed Unicode keys for type-ahead. These keys never replace raw path bytes.
#[cxx::bridge(namespace = "hics")]
mod ffi {
    struct PreparedSearchKey {
        original: String,
        folded: String,
    }
    unsafe extern "C++" {
        include!("search_text.h");
        fn prepare_search_key(text: &str) -> Result<PreparedSearchKey>;
        fn prepare_report_search_key(text: &str) -> Result<PreparedSearchKey>;
    }
}

/// Owned normalized search text, independent from any QObject or filesystem request.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SearchText {
    /// NFC-normalized case-preserving spelling.
    pub original: String,
    /// NFC-normalized default full Unicode case folding (not locale-specific lowercase).
    pub folded: String,
}
impl SearchText {
    /// Borrow keys for the pure Rust matcher.
    #[must_use]
    pub fn as_match_text(&self) -> hics_fm_core::MatchText<'_> {
        hics_fm_core::MatchText { original: &self.original, folded: &self.folded }
    }
}

/// Prepare at most 16 KiB of UTF-8 with NFC → full case folding → NFC.
/// ICU failures and excessive expansion are reported, never silently replaced by lowercase.
/// This bounded CPU operation is intended for a worker when preparing many entry keys;
/// it performs no I/O, uses no QObject and requires no Qt application/event loop.
pub fn prepare(text: &str) -> Result<SearchText, cxx::Exception> {
    let key = ffi::prepare_search_key(text)?;
    Ok(SearchText { original: key.original, folded: key.folded })
}

/// Report fields have a separate 64 MiB input budget; query/type-ahead bounds stay unchanged.
/// This whole-field operation belongs on the blocking pool, not Qt or async executor threads.
pub(crate) fn prepare_report_field(text: &str) -> Result<SearchText, cxx::Exception> {
    let key = ffi::prepare_report_search_key(text)?;
    Ok(SearchText { original: key.original, folded: key.folded })
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_core::{MatchKind, type_ahead_rank};
    #[test]
    fn full_case_folding_expands_and_matches_real_unicode_input()
    -> Result<(), Box<dyn std::error::Error>> {
        for (input, expected) in
            [("Straße", "strasse"), ("Σςσ", "σσσ"), ("İ", "i\u{307}"), ("ﬃ", "ffi"), ("ЁЖ", "ёж")]
        {
            let key = prepare(input)?;
            assert_eq!(key.folded, expected);
            let query = prepare(expected)?;
            assert_eq!(
                type_ahead_rank(key.as_match_text(), query.as_match_text()).map(|rank| rank.kind),
                Some(MatchKind::Prefix)
            );
        }
        Ok(())
    }
    #[test]
    fn canonical_equivalence_does_not_apply_compatibility_normalization()
    -> Result<(), Box<dyn std::error::Error>> {
        let name = prepare("и\u{306}ога")?;
        assert_eq!(name.original, "йога");
        let query = prepare("ЙО")?;
        assert!(type_ahead_rank(name.as_match_text(), query.as_match_text()).is_some());
        assert_eq!(prepare("A\u{30A}")?.original, "Å");
        assert_eq!(prepare("Ａ①")?.folded, "ａ①");
        assert_eq!(prepare("")?.original, "");
        Ok(())
    }
    #[test]
    fn report_field_budget_is_independent_from_typeahead() -> Result<(), Box<dyn std::error::Error>>
    {
        let text = format!("{}Straße cafe\u{301}\0END", "x".repeat(32 * 1024));
        assert!(prepare(&text).is_err());
        let field = prepare_report_field(&text)?;
        assert!(field.folded.ends_with("strasse café\0end"));
        assert_eq!(field.original, format!("{}Straße café\0END", "x".repeat(32 * 1024)));
        assert!(prepare_report_field(&"x".repeat(64 * 1024 * 1024 + 1)).is_err());
        Ok(())
    }
    #[test]
    fn bounds_reject_without_truncating_and_controls_remain_literal()
    -> Result<(), Box<dyn std::error::Error>> {
        assert!(prepare(&"x".repeat(16 * 1024 + 1)).is_err());
        assert_eq!(prepare(&"X".repeat(16 * 1024))?.folded, "x".repeat(16 * 1024));
        assert_eq!(prepare("a\n\0b")?.original, "a\n\0b");
        Ok(())
    }
}
