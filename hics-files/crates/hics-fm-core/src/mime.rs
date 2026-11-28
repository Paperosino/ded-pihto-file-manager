//! MIME type by file name, from the shared `mime.cache` (docs/spec/08-metadata.md §12).
//!
//! The specification is explicit: do not parse the XML in the runtime — it costs about a
//! second and tens of megabytes — use the compiled `mime.cache` instead. That file is a
//! binary, mmap-able database whose **offsets are absolute from the start of the file**
//! and whose numbers are big-endian (so it can live in an architecture-independent
//! directory). Getting either of those wrong yields plausible-looking garbage, which is
//! why the layout here is written out rather than guessed:
//!
//! ```text
//! header:  u16 major, u16 minor, then u32 offsets:
//!          alias, parent, literal, reverse_suffix, glob, magic,
//!          namespace, icon, generic_icon
//! glob list:  u32 n, then n entries { u32 glob_offset, u32 mime_offset, u32 weight|flags }
//! ```
//!
//! A suffix is matched through the reverse-suffix tree, which stores the suffix backwards
//! so a lookup walks one character at a time from the end of the name — that is why a
//! cache lookup needs no syscall and costs microseconds.
use std::path::{Path, PathBuf};

/// A parsed view over one `mime.cache` file.
#[derive(Debug)]
pub struct MimeCache {
    bytes: Vec<u8>,
}

/// Why a cache could not be used.
#[derive(Debug)]
pub enum CacheError {
    /// The file could not be read.
    Io(std::io::Error),
    /// The file is not a `mime.cache` this code understands.
    Format(&'static str),
}

impl From<std::io::Error> for CacheError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

/// Read a big-endian u32 at `offset`, or nothing when it runs past the end.
fn word(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset.checked_add(4)?)?;
    Some(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// Read a zero-terminated string at `offset`.
fn text(bytes: &[u8], offset: usize) -> Option<String> {
    if offset == 0 || offset >= bytes.len() {
        return None;
    }
    let rest = bytes.get(offset..)?;
    let end = rest.iter().position(|byte| *byte == 0)?;
    String::from_utf8(rest.get(..end)?.to_vec()).ok()
}

impl MimeCache {
    /// Parse a cache image.
    pub fn parse(bytes: Vec<u8>) -> Result<Self, CacheError> {
        if word(&bytes, 0).is_none() {
            return Err(CacheError::Format("shorter than a header"));
        }
        Ok(Self { bytes })
    }

    /// Read the first usable cache from the XDG search order.
    ///
    /// `$XDG_DATA_HOME` wins, then each entry of `$XDG_DATA_DIRS`, because a user's own
    /// types must override the system's (§12.1).
    pub fn load() -> Result<Self, CacheError> {
        for path in search_paths() {
            if let Ok(bytes) = std::fs::read(&path) {
                if let Ok(cache) = Self::parse(bytes) {
                    return Ok(cache);
                }
            }
        }
        Err(CacheError::Format("no mime.cache found in the XDG search path"))
    }

    /// The glob list offset from the header.
    fn glob_list(&self) -> Option<usize> {
        // The header of the current format lists nine offsets after the version; the glob
        // list is the fifth of them, at byte 20.
        word(&self.bytes, 4 + 4 * 4).map(|value| value as usize)
    }

    /// The reverse-suffix tree offset from the header.
    fn suffix_tree(&self) -> Option<usize> {
        word(&self.bytes, 4 + 4 * 3).map(|value| value as usize)
    }

    /// The MIME type for `name` by suffix, using the reverse-suffix tree.
    ///
    /// The roots are a run of consecutive nodes, one per first character. Each node has a
    /// character, a child count and the offset of its first child; children are also
    /// consecutive. A **leaf** is a child whose character is `0`, and its following two
    /// words are the MIME type offset and the weight. The walk therefore reads the name
    /// backwards from its last character, keeping the deepest leaf it passed.
    #[must_use]
    pub fn by_suffix(&self, name: &str) -> Option<String> {
        let lowered = name.to_lowercase();
        let tree = self.suffix_tree()?;
        let root_count = word(&self.bytes, tree)? as usize;
        let first_root = word(&self.bytes, tree + 4)? as usize;
        let mut characters = lowered.chars().rev();
        let last = u32::from(characters.next()?);
        // Find the root for the last character.
        let mut node = (0..root_count).find_map(|index| {
            let candidate = first_root + index * 12;
            (word(&self.bytes, candidate) == Some(last)).then_some(candidate)
        })?;
        let mut best = self.leaf_below(node);
        for character in characters {
            // The walk ends where the tree ends: a node with leaf children is a complete
            // suffix, so a missing child means "the longest match already found wins",
            // not "no type".
            let Some(next) = self.find_child(node, u32::from(character)) else { break };
            node = next;
            if let Some(mime) = self.leaf_below(node) {
                best = Some(mime);
            }
        }
        best
    }

    /// The child node of `node` labelled `character`.
    fn find_child(&self, node: usize, character: u32) -> Option<usize> {
        let count = word(&self.bytes, node + 4)? as usize;
        let first = word(&self.bytes, node + 8)? as usize;
        (0..count).find_map(|index| {
            let child = first + index * 12;
            (word(&self.bytes, child) == Some(character)).then_some(child)
        })
    }

    /// The heaviest MIME type among `node`'s leaf children.
    ///
    /// A node may have several: `png` maps to both `image/png` (weight 50) and
    /// `image/apng` (weight 40), and the specification takes the heaviest.
    fn leaf_below(&self, node: usize) -> Option<String> {
        let count = word(&self.bytes, node + 4)? as usize;
        let first = word(&self.bytes, node + 8)? as usize;
        let mut best: Option<(u32, String)> = None;
        for index in 0..count {
            let child = first + index * 12;
            if word(&self.bytes, child)? != 0 {
                continue;
            }
            let mime = text(&self.bytes, word(&self.bytes, child + 4)? as usize)?;
            let weight = word(&self.bytes, child + 8)? & 0xff;
            if best.as_ref().is_none_or(|(best_weight, _)| weight > *best_weight) {
                best = Some((weight, mime));
            }
        }
        best.map(|(_, mime)| mime)
    }

    /// The MIME type for `name` by glob, when the suffix tree has no answer.
    ///
    /// Glob entries carry a weight; the highest weight wins, which is how a specific
    /// pattern such as `*.tar.gz` beats a general one such as `*.gz` (§12.2 step 2).
    #[must_use]
    pub fn by_glob(&self, name: &str) -> Option<String> {
        let list = self.glob_list()?;
        let count = word(&self.bytes, list)? as usize;
        let mut best: Option<(u32, String)> = None;
        for index in 0..count {
            let entry = list.checked_add(4)?.checked_add(index.checked_mul(12)?)?;
            let glob_offset = word(&self.bytes, entry)? as usize;
            let mime_offset = word(&self.bytes, entry + 4)? as usize;
            let weight = word(&self.bytes, entry + 8)? & 0xff;
            let Some(pattern) = text(&self.bytes, glob_offset) else { continue };
            if !matches_glob(&pattern, name) {
                continue;
            }
            let Some(mime) = text(&self.bytes, mime_offset) else { continue };
            if best.as_ref().is_none_or(|(best_weight, _)| weight > *best_weight) {
                best = Some((weight, mime));
            }
        }
        best.map(|(_, mime)| mime)
    }

    /// The MIME type for `name`: suffix first, glob second, `None` when nothing matches.
    #[must_use]
    pub fn lookup(&self, name: &str) -> Option<String> {
        self.by_suffix(name).or_else(|| self.by_glob(name))
    }
}

/// The `mime.cache` files in the XDG search order.
#[must_use]
pub fn search_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let mut push = |base: PathBuf| paths.push(base.join("mime/mime.cache"));
    if let Some(home) = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from) {
        push(home);
    } else if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        push(home.join(".local/share"));
    }
    let dirs =
        std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    for dir in dirs.split(':').filter(|dir| !dir.is_empty()) {
        push(Path::new(dir).to_path_buf());
    }
    paths
}

/// Match a glob pattern from `mime.cache` against a file name.
///
/// The patterns are the shell's, restricted to what the database uses: `*`, `?` and
/// character classes. A `[` in the *name* is an ordinary character, which is why the
/// matcher is written rather than delegating to a string search.
#[must_use]
pub fn matches_glob(pattern: &str, name: &str) -> bool {
    fn walk(pattern: &[char], name: &[char]) -> bool {
        let Some((head, rest)) = pattern.split_first() else {
            return name.is_empty();
        };
        match head {
            '*' => {
                // Try the star against every suffix of the name, shortest first.
                for skip in 0..=name.len() {
                    if walk(rest, name.get(skip..).unwrap_or_default()) {
                        return true;
                    }
                }
                false
            },
            '?' => name.first().is_some_and(|_| walk(rest, name.get(1..).unwrap_or_default())),
            '[' => {
                let Some(close) = rest.iter().position(|character| *character == ']') else {
                    // An unterminated class is a literal `[`, as in the shell.
                    return name.first() == Some(&'[')
                        && walk(rest, name.get(1..).unwrap_or_default());
                };
                let class = rest.get(..close).unwrap_or_default();
                let Some(candidate) = name.first() else { return false };
                let mut matched = false;
                let mut index = 0;
                while index < class.len() {
                    let low = class.get(index).copied().unwrap_or(' ');
                    // A range `a-z` is written as three characters.
                    if class.get(index + 1) == Some(&'-') {
                        let high = class.get(index + 2).copied().unwrap_or(low);
                        // The database's patterns are case-insensitive by default, so a
                        // range matches either case of the candidate — but only within the
                        // range the pattern states, not a folded copy of it.
                        let lowered = candidate.to_ascii_lowercase();
                        let raised = candidate.to_ascii_uppercase();
                        let low_lower = low.to_ascii_lowercase();
                        let high_lower = high.to_ascii_lowercase();
                        let low_upper = low.to_ascii_uppercase();
                        let high_upper = high.to_ascii_uppercase();
                        if (*candidate >= low && *candidate <= high)
                            || (lowered >= low_lower && lowered <= high_lower)
                            || (raised >= low_upper && raised <= high_upper)
                        {
                            matched = true;
                        }
                        index += 3;
                    } else {
                        if *candidate == low
                            || *candidate == low.to_ascii_lowercase()
                            || *candidate == low.to_ascii_uppercase()
                        {
                            matched = true;
                        }
                        index += 1;
                    }
                }
                matched
                    && walk(
                        rest.get(close + 1..).unwrap_or_default(),
                        name.get(1..).unwrap_or_default(),
                    )
            },
            other => {
                name.first().is_some_and(|candidate| {
                    candidate == other
                        || (other.is_ascii()
                            && candidate.is_ascii()
                            && candidate.eq_ignore_ascii_case(other))
                }) && walk(rest, name.get(1..).unwrap_or_default())
            },
        }
    }
    let pattern_chars: Vec<char> = pattern.chars().collect();
    let name_chars: Vec<char> = name.chars().collect();
    walk(&pattern_chars, &name_chars)
}

/// The MIME type for `name`, loading the shared database once per process.
///
/// A missing or unreadable database is not an error the user should see: the type is a
/// convenience, and a directory must still list. `None` means "no answer", which the view
/// renders as the plain kind name.
#[must_use]
pub fn mime_by_name(name: &str) -> Option<String> {
    static CACHE: std::sync::OnceLock<Option<MimeCache>> = std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(|| MimeCache::load().ok()).as_ref()?;
    cache.lookup(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The glob matcher is the part that decides types, so it is tested on its own
    /// before any file is read.
    #[test]
    fn globs_handle_stars_questions_and_classes() {
        assert!(matches_glob("*.png", "photo.png"));
        assert!(matches_glob("*.png", "PHOTO.PNG"), "the database matches case-insensitively");
        assert!(!matches_glob("*.png", "photo.jpg"));
        assert!(matches_glob("*.???", "a.tar"));
        assert!(!matches_glob("*.???", "a.tar.gz"));
        assert!(matches_glob("*.tar.*", "a.tar.gz"));
        assert!(matches_glob("*.t[a-z]r", "data.tar"));
        // `a` is inside the range, so this must match; `e` is outside it.
        assert!(matches_glob("*.t[a-b]r", "data.tar"));
        assert!(!matches_glob("*.t[a-b]r", "data.ter"));
        // A `[` in the name is ordinary, not the start of a class.
        assert!(matches_glob("*.*", "we[ird.txt"));
        assert!(!matches_glob("*.txt[", "we[ird.txt"));
    }

    /// A pattern with an unterminated class is treated as a literal bracket.
    #[test]
    fn an_unterminated_class_is_a_literal() {
        assert!(matches_glob("a[b", "a[b"));
        assert!(!matches_glob("a[b", "acb"));
    }

    /// The real cache on this machine answers for the suffixes people actually meet.
    /// If no cache exists the test says so rather than passing quietly.
    #[test]
    fn the_system_cache_identifies_common_suffixes() {
        let cache = match MimeCache::load() {
            Ok(cache) => cache,
            Err(error) => {
                std::eprintln!("SKIPPED: no usable mime.cache ({error:?})");
                return;
            },
        };
        let cases = [
            ("photo.png", "image/png"),
            ("archive.tar.gz", "application/x-compressed-tar"),
            ("notes.txt", "text/plain"),
            ("page.html", "text/html"),
            ("image.jpeg", "image/jpeg"),
        ];
        let mut matched = 0;
        for (name, expected) in cases {
            let actual = cache.lookup(name);
            if actual.as_deref() == Some(expected) {
                matched += 1;
            }
        }
        // These five are stable across shared-mime-info versions; every one of them must
        // resolve, or the walk is wrong for some suffix depth.
        assert_eq!(matched, cases.len(), "only {matched} of {cases:?} matched the system database");
        assert!(cache.lookup("no-such-extension-zzz").is_none());
    }
}
