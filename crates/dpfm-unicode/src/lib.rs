//! Bounded, locale-independent ICU NFC/full-case-fold search keys shared by all matchers.
//! This crate is the narrow native FFI boundary. Raw filesystem bytes never enter it.
#[cxx::bridge(namespace = "hics_unicode")]
mod ffi {
    struct PreparedSearchKey {
        original: String,
        folded: String,
    }
    unsafe extern "C++" {
        include!("unicode_key.h");
        fn rename_transform(text: &str, locale: &str, mode: u8, translit: bool) -> Result<String>;
        fn prepare_search_key(text: &str) -> Result<PreparedSearchKey>;
        fn prepare_report_search_key(text: &str) -> Result<PreparedSearchKey>;
    }
}

/// Owned NFC-normalized spellings; default case folding never strips accents or transliterates.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SearchText {
    /// Case-preserving NFC spelling.
    pub original: String,
    /// NFC → default full Unicode case folding → NFC spelling.
    pub folded: String,
}
/// Prepare up to 16 KiB UTF-8. ICU errors and excessive expansion are explicit failures.
/// Uses no filesystem, QObject, Qt application, or mutable shared state.
pub fn prepare(text: &str) -> Result<SearchText, cxx::Exception> {
    let key = ffi::prepare_search_key(text)?;
    Ok(SearchText { original: key.original, folded: key.folded })
}
/// Separate 64 MiB input budget for report fields, intended for a blocking worker.
pub fn prepare_report_field(text: &str) -> Result<SearchText, cxx::Exception> {
    let key = ffi::prepare_report_search_key(text)?;
    Ok(SearchText { original: key.original, folded: key.folded })
}

/// Locale-aware ICU filename case mapping (0 unchanged, 1 upper, 2 lower,
/// 3 title, 4 sentence), optionally followed by Any-Latin; Latin-ASCII.
/// The caller must supply valid UTF-8; errors and expansion limits are explicit.
pub fn rename_transform(
    text: &str,
    locale: &str,
    mode: u8,
    translit: bool,
) -> Result<String, cxx::Exception> {
    ffi::rename_transform(text, locale, mode, translit)
}
