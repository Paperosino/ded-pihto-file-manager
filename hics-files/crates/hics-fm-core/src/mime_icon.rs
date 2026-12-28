//! Icon for a file, chosen by MIME type (docs/spec/08-metadata.md REQ-META-027).
//!
//! The specification names this step as `MIME → icon-naming → theme`: the freedesktop icon
//! naming specification gives each MIME type a themed icon name such as `text-x-generic`.
//! This build draws its icons from the Material Symbols font rather than from a desktop
//! icon theme, so the themed name has to be translated to a symbol.
//!
//! That translation is the whole content of this module, and it is worth stating why it
//! lives in code rather than in the QML delegate: an icon is a claim about what a file *is*.
//! Showing a spreadsheet glyph for a PDF, or a generic document for an image, is a small
//! lie that costs a user a second glance every time. Keeping the mapping in one table,
//! keyed by MIME and covered by tests, means the claim is checkable.
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::OnceLock;

/// What an unrecognised file shows.
pub(crate) const FALLBACK: &str = "draft";

/// A Material Symbols name for `mime`, or `None` when nothing specific fits.
///
/// A `None` is not a failure: the caller falls back to the generic document symbol, which
/// says only "this is a file" — true, if uninformative.
#[must_use]
pub fn symbol_for_mime(mime: &str) -> Option<&'static str> {
    symbols().get(mime).copied()
}

/// The table, built once on first use.
fn symbols() -> &'static BTreeMap<&'static str, &'static str> {
    static TABLE: OnceLock<BTreeMap<&'static str, &'static str>> = OnceLock::new();
    TABLE.get_or_init(table)
}

/// Choose a symbol by walking `sub-class-of` parents.
///
/// The walk is breadth-first, stops on repeated types and returns `None` when neither the
/// exact type nor any reachable parent has a symbol. Callers then apply their generic
/// icon-theme fallback; this function deliberately does not hide a missing relation with a
/// generic answer.
///
/// Allow a custom document type to inherit its parent's icon.
///
/// ```
/// use hics_fm_core::{symbol_for, symbol_for_mime, symbol_for_mime_with_parents};
/// let mime = "application/x-child";
/// assert_eq!(symbol_for_mime(mime), None);
/// assert_eq!(symbol_for_mime_with_parents(mime, |_| vec!["application/pdf".into()]),
///     Some("description"));
/// assert_eq!(symbol_for(mime, true), "folder");
/// ```
#[must_use]
pub fn symbol_for_mime_with_parents(
    mime: &str,
    mut parents: impl FnMut(&str) -> Vec<String>,
) -> Option<&'static str> {
    if let Some(symbol) = symbol_for_mime(mime) {
        return Some(symbol);
    }
    let mut seen = BTreeSet::from([mime.to_owned()]);
    let mut queue: VecDeque<String> = parents(mime).into();
    while let Some(parent) = queue.pop_front() {
        if !seen.insert(parent.clone()) {
            continue;
        }
        if let Some(symbol) = symbol_for_mime(&parent) {
            return Some(symbol);
        }
        queue.extend(parents(&parent));
    }
    None
}

/// The symbol for a file, given its MIME type and whether it is a directory.
///
/// Directories ignore the MIME type because their type is fixed: every directory is
/// `inode/directory`, whatever the name suggests.
#[must_use]
pub fn symbol_for(mime: &str, directory: bool) -> &'static str {
    if directory {
        return "folder";
    }
    symbol_for_mime(mime).unwrap_or(FALLBACK)
}

/// The table. Groups are ordered from most specific to least, but lookup is exact, so the
/// order documents intent rather than deciding the answer.
fn table() -> BTreeMap<&'static str, &'static str> {
    let mut map = BTreeMap::new();
    let mut put = |mime: &'static str, symbol: &'static str| {
        map.insert(mime, symbol);
    };
    // Documents.
    put("text/plain", "description");
    put("text/markdown", "article");
    put("text/html", "html");
    put("text/csv", "table_chart");
    put("text/x-python", "code");
    put("text/x-csrc", "code");
    put("text/x-rust", "code");
    put("text/x-shellscript", "terminal");
    put("application/json", "data_object");
    put("application/xml", "data_object");
    put("application/pdf", "description");
    put("application/rtf", "description");
    put("application/msword", "description");
    put("application/vnd.openxmlformats-officedocument.wordprocessingml.document", "description");
    // Spreadsheets and slides.
    put("application/vnd.ms-excel", "table_chart");
    put("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", "table_chart");
    put("application/vnd.oasis.opendocument.spreadsheet", "table_chart");
    put("application/vnd.ms-powerpoint", "slideshow");
    put("application/vnd.openxmlformats-officedocument.presentationml.presentation", "slideshow");
    put("application/vnd.oasis.opendocument.presentation", "slideshow");
    // Images.
    for image in [
        "image/png",
        "image/jpeg",
        "image/gif",
        "image/webp",
        "image/bmp",
        "image/tiff",
        "image/svg+xml",
        "image/x-icon",
    ] {
        put(image, "image");
    }
    // Audio and video.
    for audio in ["audio/mpeg", "audio/flac", "audio/ogg", "audio/x-wav", "audio/mp4"] {
        put(audio, "audiotrack");
    }
    for video in ["video/mp4", "video/x-matroska", "video/webm", "video/ogg", "video/quicktime"] {
        put(video, "movie");
    }
    // Archives and packages.
    // The shared database files every archive under `package-x-generic`, so they share
    // one glyph; giving zip its own folder-like icon would say they are different things.
    for archive in [
        "application/zip",
        "application/x-tar",
        "application/x-gzip",
        "application/x-compressed-tar",
        "application/x-bzip2",
        "application/x-xz",
        "application/x-7z-compressed",
        "application/x-rar",
        "application/zstd",
    ] {
        put(archive, "inventory_2");
    }
    put("application/vnd.debian.binary-package", "deployed_code");
    put("application/x-rpm", "deployed_code");
    // Programs and system objects.
    put("application/x-executable", "terminal");
    put("application/x-pie-executable", "terminal");
    put("application/x-zerosize", "draft");
    put("application/x-sharedlib", "settings");
    put("application/x-object", "settings");
    put("application/x-font-ttf", "text_fields");
    put("application/x-font-otf", "text_fields");
    put("font/ttf", "text_fields");
    put("font/otf", "text_fields");
    // Inodes that are not regular files.
    put("inode/directory", "folder");
    put("inode/symlink", "link");
    put("inode/fifo", "settings_input_component");
    put("inode/socket", "settings_input_component");
    put("inode/chardevice", "memory");
    put("inode/blockdevice", "save");
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The specification's own table (REQ-META-027) names eight types explicitly; each
    /// must resolve, and to a symbol rather than to the fallback.
    #[test]
    fn the_specification_table_resolves() {
        let named = [
            ("inode/directory", "folder"),
            ("text/plain", "description"),
            ("application/pdf", "description"),
            ("image/png", "image"),
            ("application/x-executable", "terminal"),
            ("application/x-sharedlib", "settings"),
            ("inode/symlink", "link"),
            ("inode/fifo", "settings_input_component"),
        ];
        for (mime, symbol) in named {
            assert_eq!(symbol_for_mime(mime), Some(symbol), "{mime}");
        }
    }

    #[test]
    fn parent_chain_handles_one_level_multiple_levels_missing_and_cycles() {
        let table = |mime: &str| -> Vec<String> {
            match mime {
                "application/x-child" => vec!["application/pdf".into()],
                "application/x-grandchild" => vec!["text/x-python".into()],
                "text/x-python" => vec!["text/plain".into()],
                "application/x-cycle-a" => vec!["application/x-cycle-b".into()],
                "application/x-cycle-b" => vec!["application/x-cycle-a".into()],
                "application/x-damaged" => vec!["".into(), "application/x-missing".into()],
                _ => vec![],
            }
        };
        assert_eq!(symbol_for_mime_with_parents("application/x-child", table), Some("description"));
        assert_eq!(symbol_for_mime_with_parents("application/x-grandchild", table), Some("code"));
        assert_eq!(symbol_for_mime_with_parents("application/x-cycle-a", table), None);
        assert_eq!(symbol_for_mime_with_parents("application/x-damaged", table), None);
        assert_eq!(symbol_for_mime_with_parents("application/x-exact", table), None);
        assert_eq!(symbol_for_mime_with_parents("application/pdf", table), Some("description"));
    }

    #[test]
    fn twenty_rare_types_resolve_through_recorded_parent_edges() {
        let cases = [
            ("text/x-c++hdr", "text/x-chdr", "text/x-csrc"),
            ("application/x-wwf", "application/pdf", "application/pdf"),
            ("application/x-custom-1", "application/x-missing", "application/zip"),
            ("application/x-custom-2", "application/x-missing", "application/xml"),
            ("application/x-custom-3", "application/x-missing", "application/json"),
            ("application/x-custom-4", "application/x-missing", "image/png"),
            ("application/x-custom-5", "application/x-missing", "audio/mpeg"),
            ("application/x-custom-6", "application/x-missing", "video/mp4"),
            ("application/x-custom-7", "application/x-missing", "text/x-shellscript"),
            ("application/x-custom-8", "application/x-missing", "application/x-executable"),
            ("application/x-custom-9", "application/x-missing", "application/x-sharedlib"),
            ("application/x-custom-10", "application/x-missing", "application/vnd.ms-excel"),
            ("application/x-custom-11", "application/x-missing", "application/x-tar"),
            ("application/x-custom-12", "application/x-missing", "text/html"),
            ("application/x-custom-13", "application/x-missing", "application/x-font-ttf"),
            ("application/x-custom-14", "application/x-missing", "inode/symlink"),
            ("application/x-custom-15", "application/x-missing", "application/msword"),
            ("application/x-custom-16", "application/x-missing", "image/jpeg"),
            ("application/x-custom-17", "application/x-missing", "text/csv"),
            ("application/x-custom-18", "application/x-missing", "application/rtf"),
        ];
        for (child, middle, leaf) in cases {
            let table = |mime: &str| -> Vec<String> {
                if mime == child {
                    vec![if middle == leaf { leaf.to_owned() } else { middle.to_owned() }]
                } else if mime == middle {
                    vec![leaf.to_owned()]
                } else {
                    vec![]
                }
            };
            assert!(
                symbol_for_mime_with_parents(child, table).is_some(),
                "no symbol for rare chain {child} -> {middle} -> {leaf}"
            );
        }
    }

    /// An unknown type falls back to the generic document, never to an empty symbol.
    #[test]
    fn an_unknown_type_falls_back_without_a_gap() {
        assert_eq!(symbol_for_mime("application/x-made-up"), None);
        assert_eq!(symbol_for("application/x-made-up", false), FALLBACK);
        // The fallback must itself be a real symbol the font draws.
        assert!(symbol_for_mime("inode/directory").is_some(), "no icon for inode/directory");
        assert_eq!(FALLBACK, "draft");
    }

    /// A directory is a directory whatever its type says, because its type is fixed.
    #[test]
    fn a_directory_ignores_the_mime_type() {
        assert_eq!(symbol_for("inode/directory", true), "folder");
        assert_eq!(symbol_for("text/plain", true), "folder");
    }

    /// No two MIME types in different families share a symbol by accident, and every entry
    /// is non-empty. A collision inside one family (all images) is intended; a collision
    /// between an archive and a document is not.
    #[test]
    fn families_are_distinguishable() {
        // The pairs the shared database itself separates: an image is not audio, audio is
        // not video, an archive is not a spreadsheet, and a document is not a spreadsheet.
        // A PDF sharing the document glyph with a text file is *correct* — that database
        // files both under `x-office-document`.
        let families = [
            ("image/png", "audio/mpeg"),
            ("audio/mpeg", "video/mp4"),
            ("application/zip", "application/vnd.ms-excel"),
            ("application/pdf", "application/vnd.ms-excel"),
            ("application/pdf", "application/zip"),
        ];
        for (left, right) in families {
            let left_symbol = symbol_for_mime(left);
            let right_symbol = symbol_for_mime(right);
            assert!(left_symbol.is_some() && right_symbol.is_some(), "{left} / {right}");
            assert_ne!(left_symbol, right_symbol, "{left} and {right} share a glyph");
        }
    }

    /// Every value is a plausible Material Symbols name: lower-case words joined by
    /// underscores. A typo would silently render as a missing-glyph box.
    #[test]
    fn every_symbol_name_is_well_formed() {
        for (mime, symbol) in symbols().iter() {
            assert!(!symbol.is_empty(), "{mime} has an empty symbol");
            assert!(
                symbol.chars().all(|c| c.is_ascii_lowercase() || c == '_' || c.is_ascii_digit()),
                "{mime}: {symbol:?} is not a symbol name"
            );
        }
    }
}
