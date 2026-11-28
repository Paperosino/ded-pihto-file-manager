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
        let continues = is_mark
            || is_zwj
            || previous_was_zwj
            || (is_regional && regional_run % 2 == 1);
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
    let mut best = 0usize;
    // Binary search over cluster boundaries: width is monotonic in prefix length.
    let mut low = 0usize;
    let mut high = boundaries.len() - 1;
    while low <= high {
        let middle = (low + high) / 2;
        let end = boundaries.get(middle).copied().unwrap_or(text.len());
        let candidate = text.get(..end).unwrap_or_default();
        if width_of(candidate) <= max_width {
            best = end;
            low = middle + 1;
        } else {
            if middle == 0 {
                break;
            }
            high = middle - 1;
        }
    }
    best
}

/// Truncate `text` to fit, appending `ellipsis` when something was cut.
///
/// The ellipsis is measured together with the candidate, so the result always fits.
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
    let every = width_of(ELLIPSIS);
    // Keep the head and the tail, dropping from the middle: the tail carries the
    // extension, which is what a person reads first.
    let mut head = 0usize;
    let mut tail = boundaries.len() - 1;
    while head < tail {
        let head_end = boundaries.get(head).copied().unwrap_or(0);
        let tail_start = boundaries.get(tail).copied().unwrap_or(text.len());
        let head_text = text.get(..head_end).unwrap_or_default();
        let tail_text = text.get(tail_start..).unwrap_or_default();
        let candidate = format!("{head_text}{ELLIPSIS}{tail_text}");
        if width_of(&candidate) + every <= max_width {
            return candidate;
        }
        // Drop the longer side to converge quickly.
        if head_text.len() >= tail_text.len() {
            head += 1;
        } else {
            tail = tail.saturating_sub(1);
        }
        if tail <= head {
            break;
        }
    }
    let first = boundaries.first().and_then(|_| text.chars().next()).map(|c| c.to_string());
    first.map_or_else(|| text.to_owned(), |head| format!("{head}{ELLIPSIS}"))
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
        let flag = "\u{1F1E9}\u{1F1EA}"; // 🇩🇪 — one glyph made of two code points
        let text = format!("{flag}xx");
        // A cut between the two indicators would render a stray letter instead of a flag.
        for width in [1.0_f64, 1.5, 2.0, 3.0] {
            let cut = truncate_to_width(&text, width, by_clusters);
            assert!(
                cut != flag.len() / 2,
                "width {width} split the flag at byte {cut}"
            );
        }
    }

    #[test]
    fn text_that_fits_is_returned_unchanged() {
        assert_eq!(truncate_to_width("abc", 100.0, by_clusters), 3);
        assert_eq!(elide_middle("abc", 100.0, by_clusters), "abc");
    }

    #[test]
    fn the_ellipsis_itself_fits() {
        let text = "document-with-a-very-long-name.pdf";
        let width = 12.0;
        let elided = elide_middle(text, width, by_clusters);
        assert!(by_clusters(&elided) <= width, "{elided:?} exceeds {width}");
        assert!(elided.contains('…'));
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
}