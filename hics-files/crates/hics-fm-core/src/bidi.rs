//! Bidirectional text isolation (REQ-I18N-025/026).
//!
//! A file name may mix Arabic or Hebrew with Latin and digits. Inserted into a string of
//! the opposite direction, the digits visually jump: `12` sticks to the end and the order
//! reverses. The spec's rule (docs/spec/21-accessibility-i18n.md §4.6) is that every name
//! shown inside a different-direction context is wrapped in FSI…PDI, and every path — which
//! is always logically LTR — in LRI…PDI.
//!
//! Isolation characters are *presentation only*: they are never part of a name and must
//! never reach a rename (REQ-I18N-028). [`isolate_name`] and [`isolate_path`] therefore
//! return text for display, and [`strip_isolates`] removes them from any incoming string.

/// First strong isolate: direction taken from the first strong character (U+2068).
pub(crate) const FSI: char = '\u{2068}';
/// Left-to-right isolate (U+2066).
pub(crate) const LRI: char = '\u{2066}';
/// Right-to-left isolate (U+2067).
pub(crate) const RLI: char = '\u{2067}';
/// Pop directional isolate: ends any of the three above (U+2069).
pub(crate) const PDI: char = '\u{2069}';
/// Left-to-right mark (U+200E), invisible.
pub(crate) const LRM: char = '\u{200e}';
/// Right-to-left mark (U+200F), invisible.
pub(crate) const RLM: char = '\u{200f}';

/// Every character that changes the visual order without being visible.
///
/// These are exactly the code points the spec forbids inside a file name
/// (REQ-I18N-028): embedding, override, isolates, marks and the zero-width joiners that
/// can hide a suffix from a human reviewer.
const BIDI_CONTROLS: &[char] = &[
    '\u{061c}', // ARABIC LETTER MARK
    LRM, RLM, '\u{200b}', // ZERO WIDTH SPACE
    '\u{200c}', // ZERO WIDTH NON-JOINER
    '\u{200d}', // ZERO WIDTH JOINER
    '\u{200e}', '\u{200f}', '\u{202a}', // LRE
    '\u{202b}', // RLE
    '\u{202c}', // PDF
    '\u{202d}', // LRO
    '\u{202e}', // RLO
    LRI, RLI, FSI, PDI, '\u{206a}', // ISS
    '\u{206b}', // ASS
    '\u{206c}', // IAFS
    '\u{206d}', // AAFS
    '\u{206e}', // NADS
    '\u{206f}', // NODS
    '\u{feff}', // ZERO WIDTH NO-BREAK SPACE (BOM)
];

/// Whether `text` contains a character that can reorder or hide part of a name.
#[must_use]
pub fn contains_bidi_controls(text: &str) -> bool {
    text.chars().any(|character| BIDI_CONTROLS.contains(&character))
}

/// The characters that must never appear in a name (REQ-I18N-028).
#[must_use]
pub fn forbidden_bidi_characters(text: &str) -> Vec<char> {
    text.chars().filter(|character| BIDI_CONTROLS.contains(character)).collect()
}

/// Remove every bidi control, leaving the visible characters untouched.
#[must_use]
pub fn strip_isolates(text: &str) -> String {
    text.chars().filter(|character| !BIDI_CONTROLS.contains(character)).collect()
}

/// Wrap a file name for display inside a different-direction context (REQ-I18N-025).
///
/// FSI is used because a name may itself start with digits or Latin letters while
/// continuing in Arabic; FSI lets the paragraph determine the direction and keeps the
/// name as one unbreakable unit.
///
/// Detect an override before isolating the label for display.
///
/// ```
/// use hics_fm_core::{EntryName, contains_bidi_controls, forbidden_bidi_characters,
///     strip_isolates, isolate_name, isolate_path};
/// let text = "a\u{202e}b";
/// assert!(contains_bidi_controls(text));
/// assert!(EntryName::new(text.as_bytes().to_vec()).unwrap().contains_bidi_controls());
/// assert_eq!(forbidden_bidi_characters(text), vec!['\u{202e}']);
/// assert_eq!(strip_isolates(&isolate_name(text)), "ab");
/// assert_eq!(isolate_path("/ab"), "\u{2066}/ab\u{2069}");
/// ```
#[must_use]
pub fn isolate_name(name: &str) -> String {
    if name.is_empty() {
        return String::new();
    }
    // A name that is already isolated is not wrapped twice.
    if name.starts_with(FSI) || name.starts_with(LRI) || name.starts_with(RLI) {
        return name.to_owned();
    }
    let mut wrapped = String::with_capacity(name.len() + 2);
    wrapped.push(FSI);
    wrapped.push_str(&strip_isolates(name));
    wrapped.push(PDI);
    wrapped
}

/// Wrap a path for display (REQ-I18N-026): paths are always LTR in segment order.
///
/// LRI is used rather than FSI so the segment order can never be reversed by a
/// right-to-left name inside the path.
#[must_use]
pub fn isolate_path(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    if path.starts_with(LRI) {
        return path.to_owned();
    }
    let mut wrapped = String::with_capacity(path.len() + 2);
    wrapped.push(LRI);
    wrapped.push_str(&strip_isolates(path));
    wrapped.push(PDI);
    wrapped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_wrapped_in_fsi_and_pdi() {
        let wrapped = isolate_name("تقرير 12.pdf");
        assert_eq!(wrapped.chars().next(), Some(FSI));
        assert_eq!(wrapped.chars().last(), Some(PDI));
        assert!(
            wrapped.contains("تقرير 12.pdf"),
            "bidi isolation changed the Arabic filename in {wrapped:?}"
        );
    }

    #[test]
    fn a_path_is_wrapped_in_lri_so_segments_never_reverse() {
        let wrapped = isolate_path("/home/خالد/تقرير.pdf");
        assert_eq!(wrapped.chars().next(), Some(LRI), "a path must stay LTR");
        assert_eq!(wrapped.chars().last(), Some(PDI));
    }

    #[test]
    fn wrapping_twice_does_not_nest() {
        let once = isolate_name("abc");
        assert_eq!(isolate_name(&once), once);
        let once_path = isolate_path("/a/b");
        assert_eq!(isolate_path(&once_path), once_path);
    }

    #[test]
    fn empty_text_is_not_wrapped() {
        assert_eq!(isolate_name(""), "");
        assert_eq!(isolate_path(""), "");
    }

    #[test]
    fn bidi_controls_are_detected_and_removed() {
        // REQ-I18N-028: these must never reach a name.
        let sneaky = "safe\u{202e}gpj.exe".to_owned();
        assert!(contains_bidi_controls(&sneaky), "missed the embedded bidi override in {sneaky:?}");
        assert_eq!(forbidden_bidi_characters(&sneaky), vec!['\u{202e}']);
        assert_eq!(strip_isolates(&sneaky), "safegpj.exe");
        assert!(
            !contains_bidi_controls("обычное имя.txt"),
            "plain Cyrillic filename incorrectly flagged as bidi control text"
        );
    }

    #[test]
    fn isolation_survives_a_name_that_already_holds_controls() {
        // A name with stray controls is cleaned, never nested, so the display cannot be
        // reordered by its own content.
        let wrapped = isolate_name(&format!("a{LRM}b"));
        assert_eq!(wrapped, format!("{FSI}ab{PDI}"));
    }
}
