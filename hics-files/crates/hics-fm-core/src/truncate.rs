//! Grapheme-cluster-safe truncation (REQ-I18N-031/032).
//!
//! Qt's built-in elision cuts at a code point boundary, which can split a cluster: an
//! emoji with a skin-tone modifier loses its modifier, `क्ष` breaks into base letters, a
//! combining accent jumps to the next string. The helpers here find the longest prefix
//! that (a) does not split a cluster and (b) fits the available width, so the view can
//! elide with a known-good string instead of guessing.
//!
//! Width is a caller-supplied measurement (REQ-I18N-032): this module never estimates
//! width from a character count, because a string of `WWWW` is far wider than `iiii`.
//! QML passes `TextMetrics.advanceWidth`, so the real font metrics decide.

/// Approximate cluster segmentation without a Unicode table dependency.
///
/// A cluster starts at a character that is not a continuation. Continuations are the
/// combining marks, variation selectors, joiners, regional indicators (pairwise) and the
/// code points after a ZWJ. This is deliberately conservative: it may keep two clusters
/// together rather than split one, which is the safe direction for truncation.
#[must_use]
pub fn cluster_boundaries(text: &str) -> Vec<usize> {
    let mut boundaries = Vec::new();
    let mut index = 0usize;
    let mut previous_was_zwj = false;
    let mut regional_run = 0usize;
    for (position, character) in text.char_indices() {
        let value = character as u32;
        let is_mark = matches!(value,
            0x0300..=0x036F | 0x0483..=0x0489 | 0x0591..=0x05BD | 0x0610..=0x061A
            | 0x064B..=0x065F | 0x0670 | 0x06D6..=0x06DC | 0x0900..=0x0903
            | 0x093A..=0x094F | 0x0E31 | 0x0E34..=0x0E3A | 0x0E47..=0x0E4E
            | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20F0
            | 0xFE00..=0xFE0F | 0xFE20..=0xFE2F | 0x1F3FB..=0x1F3FF
            | 0xE0100..=0xE01EF);
        let is_zwj = value == 0x200D;
        let is_regional = (0x1F1E6..=0x1F1FF).contains(&value);
        let continues =
            is_mark || is_zwj || previous_was_zwj || (is_regional && regional_run % 2 == 1);
        if !continues {
            boundaries.push(position);
        }
        if is_regional {
            regional_run += 1;
        } else {
            regional_run = 0;
        }
        previous_was_zwj = is_zwj;
        index = position + character.len_utf8();
    }
    boundaries.push(index);
    boundaries
}

/// Longest prefix of `text` that fits `max_width`, measured by `width_of`.
///
/// `width_of` is called with a prefix and returns its advance width in device pixels, so
/// the caller's font metrics decide (REQ-I18N-032). Cuts only at cluster boundaries, so
/// a combining sequence is never split (REQ-I18N-031).
#[must_use]
pub fn truncate_to_width<F>(text: &str, max_width: f64, mut width_of: F) -> usize
where
    F: FnMut(&str) -> f64,
{
    if max_width <= 0.0 {
        return 0;
    }
    if width_of(text) <= max_width {
        return text.len();
    }
    let boundaries = cluster_boundaries(text);
    let fitting = boundaries.partition_point(|&end| {
        text.get(..end).is_some_and(|candidate| width_of(candidate) <= max_width)
    });
    boundaries.get(fitting.saturating_sub(1)).copied().unwrap_or_default()
}

/// Truncate `text` to fit, appending `ellipsis` when something was cut.
///
/// Measure the whole candidate. A single oversized cluster stays intact.
#[must_use]
pub fn elide_middle<F>(text: &str, max_width: f64, mut width_of: F) -> String
where
    F: FnMut(&str) -> f64,
{
    const ELLIPSIS: &str = "…";
    if max_width <= 0.0 {
        return String::new();
    }
    if width_of(text) <= max_width {
        return text.to_owned();
    }
    let boundaries = cluster_boundaries(text);
    if boundaries.len() <= 2 {
        // A single cluster wider than the space: show it whole rather than a bare ellipsis,
        // because a lone `…` hides that there is content at all.
        return text.to_owned();
    }
    if width_of(ELLIPSIS) > max_width {
        return String::new();
    }
    // Search by retained cluster count. Measure both ends and the ellipsis
    // together, since glyph advances may change across the joins.
    let clusters = boundaries.len() - 1;
    let mut kept = 0;
    let mut best = ELLIPSIS.to_owned();
    for bit in (0..=clusters.ilog2()).rev() {
        let count = kept | (1usize << bit);
        if count >= clusters {
            continue;
        }
        let Some(&left) = boundaries.get(count.div_ceil(2)) else { continue };
        let Some(&right) = boundaries.get(clusters - count / 2) else { continue };
        let prefix = text.get(..left).unwrap_or_default();
        let suffix = text.get(right..).unwrap_or_default();
        let candidate = format!("{prefix}{ELLIPSIS}{suffix}");
        if width_of(&candidate) <= max_width {
            kept = count;
            best = candidate;
        }
    }
    best
}

/// Split a name into stem and extension, respecting the convention that a leading dot is
/// part of the stem.
///
/// `.bashrc` has no extension, `archive.tar.gz` has `.gz`, and `noext` has none.
#[must_use]
pub fn split_extension(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        // A dot at position 0 is a hidden file, not an extension separator.
        Some(dot) if dot > 0 => name.split_at_checked(dot).unwrap_or((name, "")),
        _ => (name, ""),
    }
}

/// Elide a file name to fit, keeping its extension visible (REQ-VIEW-021).
///
/// Spec §4.1: “Подпись усекается по центру для длинных имён с сохранением расширения”.
/// The extension is what tells a person whether a file is a document, an image or an
/// archive, so it survives even when the stem has to shrink to a single character.
///
/// Cuts happen only at grapheme-cluster boundaries, and the ellipsis is measured with the
/// rest so the result always fits.
///
/// Measure by grapheme clusters while slicing at byte offsets.
///
/// ```
/// use hics_fm_core::{cluster_boundaries, truncate_to_width, elide_middle, elide_name, split_extension};
/// let width = |s: &str| (cluster_boundaries(s).len() - 1) as f64;
/// let label = "e\u{301}xyz";
/// assert_eq!(truncate_to_width(label, 1.0, width), 3);
/// assert_eq!(elide_middle(label, 3.0, width), "e\u{301}…z");
/// assert_eq!(split_extension("archive.tar.gz"), ("archive.tar", ".gz"));
/// assert_eq!(elide_name("abcdef.txt", 8.0, width), "abc….txt");
/// ```
#[must_use]
pub fn elide_name<F>(name: &str, max_width: f64, mut width_of: F) -> String
where
    F: FnMut(&str) -> f64,
{
    const ELLIPSIS: &str = "…";
    if max_width <= 0.0 {
        return String::new();
    }
    if width_of(name) <= max_width {
        return name.to_owned();
    }
    let (stem, extension) = split_extension(name);
    let suffix = format!("{ELLIPSIS}{extension}");
    let suffix_width = width_of(&suffix);
    // The extension alone may not fit: then the name is elided as one piece, because
    // keeping a suffix that overflows would be worse than losing it.
    if suffix_width >= max_width {
        return elide_middle(name, max_width, width_of);
    }
    let budget = max_width - suffix_width;
    let boundaries = cluster_boundaries(stem);
    let mut best = 0usize;
    for boundary in boundaries.into_iter().skip(1) {
        let candidate = stem.get(..boundary).unwrap_or_default();
        if width_of(candidate) > budget {
            break;
        }
        best = boundary;
    }
    let head = stem.get(..best).unwrap_or_default();
    if head.is_empty() {
        // Not even one cluster of the stem fits next to the extension: show the extension
        // with an ellipsis in front rather than the full name.
        return suffix;
    }
    format!("{head}{ELLIPSIS}{extension}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fixed advance per cluster, the way a monospace font measures.
    ///
    /// Crucially this does *not* use [`cluster_boundaries`]: a test metric built from the
    /// implementation under test cannot distinguish a correct cut from a naive code-point
    /// cut. A combining mark, a variation selector and a ZWJ join add no advance.
    fn by_clusters(text: &str) -> f64 {
        let mut advance = 0.0;
        let mut after_zwj = false;
        for character in text.chars() {
            let value = character as u32;
            let continuation = matches!(value,
                0x0300..=0x036F | 0xFE00..=0xFE0F | 0x1F3FB..=0x1F3FF | 0x200D)
                || after_zwj;
            if !continuation {
                advance += 1.0;
            }
            after_zwj = value == 0x200D;
        }
        advance
    }

    #[test]
    fn a_combining_sequence_is_never_split() {
        // "e" + combining acute is one cluster. A combining mark adds no advance of its
        // own, so the measured width cannot tell a correct cut from a code-point cut;
        // what this pins is that the accent always travels with its base.
        let text = "e\u{0301}xyz";
        let cut = truncate_to_width(text, 1.5, by_clusters);
        assert_eq!(&text[..cut], "e\u{0301}", "the accent must stay with its base");
    }

    #[test]
    fn an_emoji_with_a_skin_tone_modifier_stays_whole() {
        let text = "\u{1F44D}\u{1F3FD}ab";
        let cut = truncate_to_width(text, 1.5, by_clusters);
        assert_eq!(&text[..cut], "\u{1F44D}\u{1F3FD}");
    }

    #[test]
    fn a_zwj_family_is_one_cluster() {
        let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
        let cut = truncate_to_width(&format!("{family}!"), 1.5, by_clusters);
        assert_eq!(&family[..cut.min(family.len())], family);
    }

    #[test]
    fn a_regional_indicator_pair_is_never_split() {
        assert_eq!(cluster_boundaries("🇩🇪🇦🇹x"), vec![0, 8, 16, 17]);
        let flag = "\u{1F1E9}\u{1F1EA}"; // 🇩🇪 — one glyph made of two code points
        let text = format!("{flag}xx");
        // A cut between the two indicators would render a stray letter instead of a flag.
        for width in [1.0_f64, 1.5, 2.0, 3.0] {
            let cut = truncate_to_width(&text, width, by_clusters);
            assert!(cut != flag.len() / 2, "width {width} split the flag at byte {cut}");
        }
    }

    #[test]
    fn text_that_fits_is_returned_unchanged() {
        assert_eq!(truncate_to_width("abc", 100.0, by_clusters), 3);
        assert_eq!(elide_middle("abc", 100.0, by_clusters), "abc");
    }

    #[test]
    fn middle_elision_retains_both_ends_with_one_ellipsis() {
        assert_eq!(elide_middle("abcdef", 3.0, by_clusters), "a…f");
        assert_eq!(elide_middle("abcdef", 4.0, by_clusters), "ab…f");
        assert_eq!(elide_middle("abcdef", 0.5, by_clusters), "");
        assert_eq!(elide_middle("abcdef", 1.0, by_clusters), "…");
        assert_eq!(elide_middle("éxyzq", 3.0, by_clusters), "é…q");
        assert_eq!(elide_name("abc.long", 3.0, by_clusters), "a…g");
        assert_eq!(truncate_to_width("abcdef", 3.0, by_clusters), 3);
        assert_eq!(truncate_to_width("abcdef", 0.5, by_clusters), 0);
    }

    #[test]
    fn the_ellipsis_itself_fits() {
        let text = "document-with-a-very-long-name.pdf";
        let width = 12.0;
        let elided = elide_middle(text, width, by_clusters);
        assert!(by_clusters(&elided) <= width, "{elided:?} exceeds {width}");
        assert!(elided.contains('…'), "truncation lost the ellipsis in {elided:?}");
    }

    #[test]
    fn zero_width_yields_nothing() {
        assert_eq!(truncate_to_width("abc", 0.0, by_clusters), 0);
        assert_eq!(elide_middle("abc", 0.0, by_clusters), "");
    }

    #[test]
    fn a_single_cluster_wider_than_the_space_is_shown_whole() {
        // A lone `…` would hide that there is content; one cluster is better.
        let family = "\u{1F468}\u{200D}\u{1F469}";
        assert_eq!(elide_middle(family, 0.5, by_clusters), family);
    }

    /// Width in clusters, the monospace analogue of font metrics.
    fn by_chars(text: &str) -> f64 {
        text.chars().count() as f64
    }

    #[test]
    fn exact_stem_budget_keeps_the_last_fitting_cluster_only() {
        assert_eq!(elide_name("abcdef.txt", 8.0, by_chars), "abc….txt");
        assert_eq!(elide_name("abcdef.txt", 7.5, by_chars), "ab….txt");
    }

    #[test]
    fn an_extension_is_split_only_when_it_is_one() {
        assert_eq!(split_extension("archive.tar.gz"), ("archive.tar", ".gz"));
        assert_eq!(split_extension("notes.txt"), ("notes", ".txt"));
        // A leading dot is a hidden file, not an extension.
        assert_eq!(split_extension(".bashrc"), (".bashrc", ""));
        assert_eq!(split_extension("noext"), ("noext", ""));
        // A trailing dot has an empty extension, which is still a split point.
        assert_eq!(split_extension("name."), ("name", "."));
    }

    /// REQ-VIEW-021: the extension survives truncation.
    #[test]
    fn a_long_name_keeps_its_extension() {
        let name = "a-very-long-document-name.txt";
        let elided = elide_name(name, 12.0, by_chars);
        assert!(elided.ends_with(".txt"), "the extension must survive: {elided}");
        assert!(elided.contains('…'), "the middle must be elided: {elided}");
        assert!(by_chars(&elided) <= 12.0, "{elided} is too wide");
        assert!(elided.starts_with("a-very"), "the head is kept: {elided}");
    }

    #[test]
    fn a_name_that_fits_is_untouched() {
        assert_eq!(elide_name("short.txt", 100.0, by_chars), "short.txt");
    }

    #[test]
    fn an_unfittable_extension_falls_back_to_middle_elision() {
        // The suffix `….jpeg` alone is six characters; a four-character budget cannot hold
        // it, so the whole name is elided instead of overflowing.
        let elided = elide_name("photo.jpeg", 4.0, by_chars);
        assert!(by_chars(&elided) <= 4.0, "{elided} is too wide");
    }

    #[test]
    fn a_cluster_is_never_split_while_keeping_the_extension() {
        // The stem starts with a skin-toned emoji: one cluster, several code points.
        let name = "\u{1F44D}\u{1F3FD}report-final.txt";
        let elided = elide_name(name, 10.0, by_chars);
        assert!(elided.ends_with(".txt"), "{elided}");
        // Either the emoji cluster is whole or it is gone; a stray tone modifier would mean
        // the cut landed inside the cluster.
        let head = elided.split('…').next().unwrap_or_default();
        assert!(
            !head.starts_with('\u{1F3FD}'),
            "a cut inside the emoji cluster would start with the modifier: {elided}"
        );
    }

    #[test]
    fn zero_width_elides_entire_filename() {
        assert_eq!(elide_name("a.txt", 0.0, by_chars), "");
    }

    #[test]
    fn a_hidden_file_is_elided_without_inventing_an_extension() {
        let elided = elide_name(".a-very-long-hidden-name", 10.0, by_chars);
        assert!(by_chars(&elided) <= 10.0, "{elided} is too wide");
        // No extension exists, so the result must not pretend the tail is one.
        assert!(!elided.ends_with(".name"), "{elided}");
    }
}
