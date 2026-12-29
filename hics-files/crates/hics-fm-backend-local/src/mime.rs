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

/// How many bytes the magic rules may see (REQ-META-026).
pub const SNIFF_LIMIT: usize = 8192;

#[derive(Clone, Copy)]
struct Suffix<'a> {
    rank: (u32, usize, bool),
    mime: &'a str,
    tied: bool,
}

/// A parsed view over one `mime.cache` file.
#[derive(Debug)]
pub struct MimeCache {
    bytes: Vec<u8>,
}

/// Why a cache could not be used.
#[derive(Debug)]
#[non_exhaustive]
pub enum CacheError {
    /// The file could not be read.
    Io(std::io::Error),
    /// The file is not a `mime.cache` this code understands.
    Format(&'static str),
}

/// What the interface can tell about an object before any content is read.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ObjectKind {
    /// A directory.
    Directory,
    /// A symbolic link that is not followed.
    Symlink,
    /// A pipe, socket or device.
    Special,
    /// A regular file.
    File,
}

impl From<std::io::Error> for CacheError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl MimeCache {
    /// Shared immutable database. Loading performs I/O: call only from a worker.
    #[must_use]
    pub fn shared() -> Option<&'static Self> {
        static CACHE: std::sync::OnceLock<Option<MimeCache>> = std::sync::OnceLock::new();
        CACHE.get_or_init(|| Self::load().ok()).as_ref()
    }

    /// Parse a cache image.
    pub fn parse(bytes: Vec<u8>) -> Result<Self, CacheError> {
        // §12.3: the format is versioned and a major mismatch means "ignore this cache",
        // falling back to the built-in table — a degradation, not a crash. Reading offsets
        // out of a format we do not understand would produce confident nonsense.
        let header = bytes.get(0..4).ok_or(CacheError::Format("mime.short_header"))?;
        let major = u16::from_be_bytes(
            *header.first_chunk().ok_or(CacheError::Format("mime.short_header"))?,
        );
        if major != 1 {
            return Err(CacheError::Format("mime.unsupported_version"));
        }
        Ok(Self { bytes })
    }

    /// The magic list offset from the header.
    fn magic_list(&self) -> Option<usize> {
        word(&self.bytes, 4 + 4 * 5).map(|value| value as usize)
    }

    /// The MIME type by content, reading at most eight kilobytes (REQ-META-026).
    ///
    /// Siblings are alternatives. A matching parent with children requires at
    /// least one matching child. Higher-priority rules precede lower-priority rules.
    #[must_use]
    pub fn by_magic(&self, content: &[u8]) -> Option<String> {
        let content = content.get(..SNIFF_LIMIT).unwrap_or(content);
        let list = self.magic_list()?;
        let count = word(&self.bytes, list)? as usize;
        let first = word(&self.bytes, list.checked_add(8)?)? as usize;
        // Bound shared subtrees, cycles and repeated long masked comparisons.
        let mut budget = 16 * 1024 * 1024;
        for index in 0..count {
            let entry = first.checked_add(index.checked_mul(16)?)?;
            let mime_offset = word(&self.bytes, entry.checked_add(4)?)? as usize;
            let alternatives = word(&self.bytes, entry.checked_add(8)?)?;
            let nodes = word(&self.bytes, entry.checked_add(12)?)? as usize;
            if self.matches_any(nodes, alternatives, content, 0, &mut budget)? {
                return text(&self.bytes, mime_offset);
            }
        }
        None
    }

    fn matches_any(
        &self,
        first: usize,
        count: u32,
        content: &[u8],
        depth: u8,
        budget: &mut usize,
    ) -> Option<bool> {
        if depth >= 32 {
            return None;
        }
        for index in 0..count as usize {
            *budget = budget.checked_sub(32)?;
            let node = first.checked_add(index.checked_mul(32)?)?;
            let fields = self.bytes.get(node..node.checked_add(32)?)?;
            let start = word(fields, 0)? as usize;
            let range = word(fields, 4)? as usize;
            let size = word(fields, 12)? as usize;
            let offset = word(fields, 16)? as usize;
            let mask = word(fields, 20)? as usize;
            if size == 0 || range == 0 || size > content.len().saturating_sub(start) {
                continue;
            }
            let value = self.bytes.get(offset..offset.checked_add(size)?)?;
            let mask =
                if mask == 0 { None } else { Some(self.bytes.get(mask..mask.checked_add(size)?)?) };
            // RANGE_LENGTH counts candidate start positions. Even a short file
            // can match near the beginning of a much larger search interval.
            let windows = content.get(start..)?.windows(size).take(range);
            let mut found = false;
            for candidate in windows {
                *budget = budget.checked_sub(size)?;
                if mask.map_or_else(
                    || candidate == value,
                    |bits| {
                        candidate.iter().zip(value).zip(bits).all(|((&a, &b), &m)| a & m == b & m)
                    },
                ) {
                    found = true;
                    break;
                }
            }
            if found {
                let children = word(fields, 24)?;
                if children == 0
                    || self.matches_any(
                        word(fields, 28)? as usize,
                        children,
                        content,
                        depth + 1,
                        budget,
                    )?
                {
                    return Some(true);
                }
            }
        }
        Some(false)
    }

    /// Immediate `sub-class-of` parents of a MIME type, in cache order.
    ///
    /// Malformed parent tables are treated as an empty relation: the cache is data from
    /// another program and must not be allowed to invent a parent or loop forever. The
    /// caller still owns cycle detection for a multi-level walk.
    #[must_use]
    pub fn parents(&self, mime: &str) -> Vec<String> {
        let mut result = Vec::new();
        let Some(list) = word(&self.bytes, 8).map(|value| value as usize) else { return result };
        let Some(count) = word(&self.bytes, list) else { return result };
        let count = (count as usize).min(table_capacity(&self.bytes, list, 8));
        for index in 0..count {
            let Some(entry) = list.checked_add(4).and_then(|base| base.checked_add(index * 8))
            else {
                break;
            };
            let Some(name) =
                word(&self.bytes, entry).and_then(|offset| text(&self.bytes, offset as usize))
            else {
                continue;
            };
            if name != mime {
                continue;
            }
            let Some(parents) = word(&self.bytes, entry + 4).map(|value| value as usize) else {
                continue;
            };
            let Some(parent_count) = word(&self.bytes, parents) else { continue };
            let parent_count = (parent_count as usize).min(table_capacity(&self.bytes, parents, 4));
            for parent_index in 0..parent_count {
                let Some(offset) = parents
                    .checked_add(4)
                    .and_then(|base| base.checked_add(parent_index.checked_mul(4)?))
                else {
                    break;
                };
                if let Some(parent) =
                    word(&self.bytes, offset).and_then(|value| text(&self.bytes, value as usize))
                {
                    if !parent.is_empty() && !result.contains(&parent) {
                        result.push(parent);
                    }
                }
            }
        }
        result
    }

    /// Whether `child` is a sub-class of `parent` (REQ-META-026 step 4).
    ///
    /// The relation decides which candidate is more specific: if the content says
    /// `application/x-ole-storage` and the name says a Word document, the Word type is the
    /// narrower one and wins. The implicit rules from the freedesktop specification apply
    /// even when the parent list does not mention them.
    #[must_use]
    pub fn is_subclass(&self, child: &str, parent: &str) -> bool {
        if child == parent {
            return true;
        }
        // Implicit: every text/* is a subclass of text/plain, and every non-inode type is a
        // subclass of application/octet-stream.
        if parent == "text/plain" && child.starts_with("text/") {
            return true;
        }
        if parent == "application/octet-stream" && !child.starts_with("inode/") {
            return true;
        }
        let Some(list) = word(&self.bytes, 8).map(|value| value as usize) else { return false };
        let Some(count) = word(&self.bytes, list) else { return false };
        let count = (count as usize).min(table_capacity(&self.bytes, list, 8));
        for index in 0..count {
            let Some(entry) = list.checked_add(4).and_then(|base| base.checked_add(index * 8))
            else {
                return false;
            };
            let Some(mime) =
                word(&self.bytes, entry).and_then(|offset| text(&self.bytes, offset as usize))
            else {
                continue;
            };
            if mime != child {
                continue;
            }
            let Some(parents) = word(&self.bytes, entry + 4).map(|value| value as usize) else {
                continue;
            };
            let Some(parent_count) = word(&self.bytes, parents) else { continue };
            let parent_count = (parent_count as usize).min(table_capacity(&self.bytes, parents, 4));
            for parent_index in 0..parent_count {
                let Some(offset) = parents
                    .checked_add(4)
                    .and_then(|base| base.checked_add(parent_index.checked_mul(4)?))
                else {
                    break;
                };
                if word(&self.bytes, offset)
                    .and_then(|value| text(&self.bytes, value as usize))
                    .is_some_and(|name| name == parent)
                {
                    return true;
                }
            }
        }
        false
    }

    /// Read the first usable cache from the XDG search order.
    ///
    /// `$XDG_DATA_HOME` wins, then each entry of `$XDG_DATA_DIRS`, because a user's own
    /// types must override the system's (§12.1).
    pub fn load() -> Result<Self, CacheError> {
        for path in search_paths() {
            if let Ok(bytes) = source::read_cache(&path) {
                if let Ok(cache) = Self::parse(bytes) {
                    return Ok(cache);
                }
            }
        }
        Err(CacheError::Format("mime.no_cache"))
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
    /// backwards from its last character, preferring weight, then the deepest leaf.
    #[must_use]
    pub fn by_suffix(&self, name: &str) -> Option<String> {
        self.suffix_choice(name, &name.to_lowercase(), None).map(|v| v.0.to_owned())
    }

    // Only consult the content hint within the winning weight and length.
    // Keep borrowed candidates so enumeration does not allocate per suffix.
    fn suffix_choice(&self, name: &str, folded: &str, hint: Option<&str>) -> Option<(&str, bool)> {
        let normal =
            self.walk_suffix(folded, if name == folded { None } else { Some(false) }, hint);
        let exact = if name == folded { None } else { self.walk_suffix(name, Some(true), hint) };
        normal.into_iter().chain(exact).max_by_key(|v| v.rank).map(|v| (v.mime, v.tied))
    }

    fn walk_suffix(
        &self,
        lowered: &str,
        sensitive: Option<bool>,
        hint: Option<&str>,
    ) -> Option<Suffix<'_>> {
        let tree = self.suffix_tree()?;
        let root_count = word(&self.bytes, tree)? as usize;
        let first_root = word(&self.bytes, tree + 4)? as usize;
        if root_count > self.bytes.len().saturating_sub(first_root) / 12 {
            return None;
        }
        let mut characters = lowered.chars().rev();
        let last = u32::from(characters.next()?);
        let mut node = (0..root_count).find_map(|index| {
            let candidate = first_root + index * 12;
            (word(&self.bytes, candidate) == Some(last)).then_some(candidate)
        })?;
        let mut best = self.leaf_below(node, 1, sensitive, hint);
        for (i, character) in characters.enumerate() {
            let Some(next) = self.find_child(node, u32::from(character)) else { break };
            node = next;
            if let Some(candidate) = self.leaf_below(node, i + 2, sensitive, hint) {
                if best.is_none_or(|old| candidate.rank >= old.rank) {
                    best = Some(candidate);
                }
            }
        }
        best
    }

    /// The child node of `node` labelled `character`.
    fn find_child(&self, node: usize, character: u32) -> Option<usize> {
        let count = word(&self.bytes, node + 4)? as usize;
        let first = word(&self.bytes, node + 8)? as usize;
        if count > self.bytes.len().saturating_sub(first) / 12 {
            return None;
        }
        (0..count).find_map(|index| {
            let child = first + index * 12;
            (word(&self.bytes, child) == Some(character)).then_some(child)
        })
    }

    /// The heaviest MIME type among `node`'s leaf children.
    ///
    /// A node may have several: `png` maps to both `image/png` (weight 50) and
    /// `image/apng` (weight 40), and the specification takes the heaviest.
    fn leaf_below(
        &self,
        node: usize,
        length: usize,
        sensitive: Option<bool>,
        hint: Option<&str>,
    ) -> Option<Suffix<'_>> {
        let count = word(&self.bytes, node + 4)? as usize;
        let first = word(&self.bytes, node + 8)? as usize;
        if count > self.bytes.len().saturating_sub(first) / 12 {
            return None;
        }
        let mut best: Option<Suffix<'_>> = None;
        for index in 0..count {
            let child = first + index * 12;
            if word(&self.bytes, child)? != 0 {
                continue;
            }
            let flags = word(&self.bytes, child + 8)?;
            let exact = flags & 0x100 != 0;
            if sensitive.is_some_and(|want| want != exact) {
                continue;
            }
            let rank = (flags & 0xff, length, exact);
            let mime = borrowed_text(&self.bytes, word(&self.bytes, child + 4)? as usize)?;
            match &mut best {
                Some(prev) if prev.rank > rank => {},
                Some(prev) if prev.rank == rank => {
                    prev.tied |= prev.mime != mime;
                    if hint == Some(mime) {
                        prev.mime = mime;
                    }
                },
                _ => best = Some(Suffix { rank, mime, tied: false }),
            }
        }
        best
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

    // LiteralList is sorted by literal. Case-sensitive records use the original
    // spelling, the other records contain the folded name. Never allocate a
    // String for each visited key in this hot path.
    fn literal(&self, key: &str, exact: bool) -> Option<String> {
        let table = word(&self.bytes, 12)? as usize;
        let count = word(&self.bytes, table)? as usize;
        if count > table_capacity(&self.bytes, table, 12) {
            return None;
        }
        let record = |i: usize| table + 4 + i * 12;
        let literal = |i: usize| borrowed_text(&self.bytes, word(&self.bytes, record(i))? as usize);
        let (mut lo, mut hi) = (0, count);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if literal(mid)? < key {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        let mut best = None;
        let mut weight = 0;
        while lo < count && literal(lo)? == key {
            let flags = word(&self.bytes, record(lo) + 8)?;
            if (flags & 0x100 != 0) == exact && flags & 0xff > weight {
                weight = flags & 0xff;
                best = Some(word(&self.bytes, record(lo) + 4)?);
            }
            lo += 1;
        }
        text(&self.bytes, best? as usize)
    }

    /// Literal names take precedence over suffixes, then other wildcard patterns.
    #[must_use]
    pub fn lookup(&self, name: &str) -> Option<String> {
        self.name_match(name).map(|(mime, _)| mime)
    }

    /// Name-only result and whether the best suffix has multiple equally ranked types.
    /// A listing can display the stable first candidate without opening the file.
    #[must_use]
    pub fn name_match(&self, name: &str) -> Option<(String, bool)> {
        let folded = name.to_lowercase();
        if let Some(literal) = self.literal(name, true).or_else(|| self.literal(&folded, false)) {
            return Some((literal, false));
        }
        if let Some((mime, tied)) = self.suffix_choice(name, &folded, None) {
            return Some((mime.to_owned(), tied));
        }
        self.by_glob(name).map(|mime| (mime, false))
    }
}

/// Read a big-endian u32 at `offset`, or nothing when it runs past the end.
fn word(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset.checked_add(4)?)?;
    Some(u32::from_be_bytes(slice.try_into().ok()?))
}

/// Number of stride-wide records that can actually fit after a table count.
///
/// The counters in a damaged mime.cache are untrusted 32-bit values. A loop must be
/// limited by the bytes present in the cache, not by the value supplied by the file.
fn table_capacity(bytes: &[u8], offset: usize, stride: usize) -> usize {
    let start = offset.checked_add(4).unwrap_or(usize::MAX);
    bytes.len().saturating_sub(start) / stride
}

/// Read a zero-terminated string at `offset`.
fn text(bytes: &[u8], offset: usize) -> Option<String> {
    borrowed_text(bytes, offset).map(str::to_owned)
}

fn borrowed_text(bytes: &[u8], offset: usize) -> Option<&str> {
    if offset == 0 || offset >= bytes.len() {
        return None;
    }
    let rest = bytes.get(offset..)?;
    let end = rest.iter().position(|byte| *byte == 0)?;
    std::str::from_utf8(rest.get(..end)?).ok()
}

mod source;

/// The `mime.cache` files in the XDG search order.
#[must_use]
pub fn search_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let mut push = |base: PathBuf| paths.push(base.join("mime/mime.cache"));
    if let Some(home) =
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute())
    {
        push(home);
    } else if let Some(home) =
        std::env::var_os("HOME").map(PathBuf::from).filter(|p| p.is_absolute())
    {
        push(home.join(".local/share"));
    }
    let dirs =
        std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    for dir in
        dirs.split(':').filter(|dir| !dir.is_empty()).filter(|dir| Path::new(dir).is_absolute())
    {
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

/// Open a regular MIME input under its checked parent without following the leaf.
/// # Errors
/// Returns an error for a redirected, replaced or unreadable input.
pub fn open_input(path: &std::path::Path) -> std::io::Result<std::fs::File> {
    source::Source::pin(path)?.open()
}

/// Observe the current leaf after a bounded MIME read.
/// # Errors
/// Fails when the original path can no longer be resolved.
pub fn current_input(path: &std::path::Path) -> std::io::Result<std::fs::Metadata> {
    Ok(source::Source::pin(path)?.metadata)
}

/// Resolve a regular file's type from its path, reading content only when the name gives no
/// answer (REQ-META-026 "lazy: only for files without an extension").
///
/// Reading is capped at [`SNIFF_LIMIT`] bytes, so a large file is still identified from its
/// header without reading all of it. A file that cannot be opened is simply unidentified.
#[must_use]
pub fn resolve_path(path: &std::path::Path) -> String {
    let cache = MimeCache::shared();
    let name =
        path.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    let Ok(source) = source::Source::pin(path) else {
        return resolve(cache, ObjectKind::File, &name, None);
    };
    {
        let meta = &source.metadata;
        if meta.is_dir() {
            return "inode/directory".into();
        }
        if meta.is_symlink() {
            return "inode/symlink".into();
        }
        if !meta.is_file() {
            return "inode/special".into();
        }
        if meta.len() == 0 {
            return "application/x-zerosize".into();
        }
    }
    let by_name = lookup_name(cache, &name);
    if by_name.is_some() {
        // The name answered and no content is needed; this is the cheap path the
        // specification requires for the common case.
        return resolve(cache, ObjectKind::File, &name, None);
    }
    use std::io::Read;
    let mut buffer = vec![0u8; SNIFF_LIMIT];
    use std::os::unix::fs::MetadataExt;
    let Ok(mut file) = source.open() else {
        // Nothing could be read, so nothing is known: claiming text would be a guess about
        // a file we could not open.
        return resolve(cache, ObjectKind::File, &name, None);
    };
    let Ok(before) = file.metadata() else { return resolve(cache, ObjectKind::File, &name, None) };
    if !before.is_file() {
        return resolve(cache, ObjectKind::File, &name, None);
    }
    let read = match file.read(&mut buffer) {
        Ok(read) => read,
        Err(_) => return resolve(cache, ObjectKind::File, &name, None),
    };
    let Ok(after) = file.metadata() else { return resolve(cache, ObjectKind::File, &name, None) };
    if (
        before.dev(),
        before.ino(),
        before.len(),
        before.mtime(),
        before.mtime_nsec(),
        before.ctime(),
        before.ctime_nsec(),
    ) != (
        after.dev(),
        after.ino(),
        after.len(),
        after.mtime(),
        after.mtime_nsec(),
        after.ctime(),
        after.ctime_nsec(),
    ) {
        return resolve(cache, ObjectKind::File, &name, None);
    }
    buffer.truncate(read);
    resolve(cache, ObjectKind::File, &name, Some(&buffer))
}

/// The MIME type for `name`, loading the shared database once per process.
///
/// A missing or unreadable database is not an error the user should see: the type is a
/// convenience, and a directory must still list. `None` means "no answer", which the view
/// renders as the plain kind name.
#[must_use]
pub fn mime_by_name(name: &str) -> Option<String> {
    lookup_name(MimeCache::shared(), name)
}

fn lookup_name(cache: Option<&MimeCache>, name: &str) -> Option<String> {
    if let Some(db) = cache {
        return db.lookup(name);
    }
    let (_, suffix) = name.rsplit_once('.')?;
    let answer = match suffix.to_ascii_lowercase().as_str() {
        "txt" | "log" => "text/plain",
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "json" => "application/json",
        "xml" => "application/xml",
        "html" | "htm" => "text/html",
        "csv" => "text/csv",
        "md" => "text/markdown",
        "zip" => "application/zip",
        "tar" => "application/x-tar",
        "gz" => "application/gzip",
        "mp3" => "audio/mpeg",
        "mp4" => "video/mp4",
        "ogg" => "audio/ogg",
        "odt" => "application/vnd.oasis.opendocument.text",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        _ => return None,
    };
    Some(answer.to_owned())
}

/// Resolve a MIME type in the order §12.2 prescribes.
///
/// Each step exists for a reason, and the order is not interchangeable:
///
/// 0–1. a directory and an unfollowed symlink have fixed types and never look at content;
/// 2.   the name gives a candidate without reading anything, which is why it comes first;
/// 3.   the first eight kilobytes decide what the file really is;
/// 4.   when both have an opinion, the narrower one wins — a Word document named `x.doc` is
///      an OLE container by content, and the name's more specific type is right;
/// 5–7. otherwise fall back through the name, a text heuristic, and finally the type that
///      says only "bytes".
///
/// `content` is `None` when nothing was read, which is the normal case for a listing.
#[must_use]
pub fn resolve(
    cache: Option<&MimeCache>,
    kind: ObjectKind,
    name: &str,
    content: Option<&[u8]>,
) -> String {
    if cache.is_some() && matches!(kind, ObjectKind::File) {
        if let Some(bytes) = content {
            let (gio, _) = gio::content_type_guess(Some(name), bytes);
            let gio = gio.to_string();
            if gio == "application/x-pkcs12" {
                return "application/pkcs12".into();
            }
            if gio == "application/pkix-cert" {
                let custom = resolve_custom(cache, kind, name, content);
                if custom != "application/pkix-cert" {
                    return custom;
                }
            }
            return gio;
        }
    }
    resolve_custom(cache, kind, name, content)
}

mod elf;

fn resolve_custom(
    cache: Option<&MimeCache>,
    kind: ObjectKind,
    name: &str,
    content: Option<&[u8]>,
) -> String {
    match kind {
        ObjectKind::Directory => return "inode/directory".to_owned(),
        ObjectKind::Symlink => return "inode/symlink".to_owned(),
        ObjectKind::Special => return "inode/special".to_owned(),
        ObjectKind::File => {},
    }
    if content == Some(&[]) {
        return "application/x-zerosize".into();
    }
    if let Some(elf) = content.and_then(elf::classify) {
        return elf.into();
    }
    let candidate = match cache {
        Some(db) => db.name_match(name),
        None => lookup_name(None, name).map(|mime| (mime, false)),
    };
    let by_content = content.and_then(|bytes| cache.and_then(|db| db.by_magic(bytes)));
    if let (Some((_, true)), Some(magic), Some(db)) = (&candidate, &by_content, cache) {
        if db
            .suffix_choice(name, &name.to_lowercase(), Some(magic))
            .is_some_and(|(mime, _)| mime == magic)
        {
            return magic.clone();
        }
    }
    let by_name = candidate.map(|(mime, _)| mime);
    let standard = match (by_name, by_content) {
        (Some(name_type), Some(content_type)) => {
            let narrower_content =
                cache.is_some_and(|cache| cache.is_subclass(&content_type, &name_type));
            let narrower_name =
                cache.is_some_and(|cache| cache.is_subclass(&name_type, &content_type));
            if narrower_content && !narrower_name {
                content_type
            } else if narrower_name && !narrower_content {
                name_type
            } else {
                // Neither is clearly narrower: the name was the cheaper answer and the user
                // can act on it, so it wins.
                name_type
            }
        },
        (Some(name_type), None) => name_type,
        (None, Some(content_type)) => content_type,
        (None, None) => text_or_binary(content).to_owned(),
    };
    if standard == "text/plain" {
        if let Some(script) = content.and_then(shebang_env) {
            return script.into();
        }
    }
    standard
}

// HICS extension. Refine only plain text. Never evaluate shell syntax or
// run an interpreter supplied in the file.
fn shebang_env(content: &[u8]) -> Option<&'static str> {
    let first = content.strip_prefix(b"#!")?.split(|b| *b == b'\n').next()?;
    let mut words = std::str::from_utf8(first).ok()?.split_ascii_whitespace();
    let mut interpreter = words.next()?.rsplit('/').next()?;
    if interpreter == "env" {
        interpreter = words.next()?;
        if interpreter == "-S" {
            interpreter = words.next()?;
        }
    }
    match interpreter {
        "sh" | "bash" | "dash" | "zsh" => Some("text/x-shellscript"),
        "python" | "python3" => Some("text/x-python"),
        "perl" => Some("application/x-perl"),
        "ruby" => Some("application/x-ruby"),
        _ => None,
    }
}

/// The text heuristic of step 6: printable UTF-8 without a NUL byte.
///
/// The freedesktop specification suggests checking for control characters rather than for
/// high-bit bytes, because UTF-8 text legitimately contains the latter. The rule is applied
/// to the same eight-kilobyte window the magic rules see, so a file that only turns binary
/// later is still called text — which is what every other implementation does.
#[must_use]
pub fn text_or_binary(content: Option<&[u8]>) -> &'static str {
    let Some(bytes) = content else { return "application/octet-stream" };
    if bytes.is_empty() {
        return "application/x-zerosize";
    }
    if std::str::from_utf8(bytes).is_err() {
        return "application/octet-stream";
    }
    let control = bytes
        .iter()
        .any(|byte| *byte == 0 || (*byte < 0x20 && !matches!(*byte, b'\t' | b'\n' | b'\r' | 0x0c)));
    if control {
        return "application/octet-stream";
    }
    "text/plain"
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The glob matcher is the part that decides types, so it is tested on its own
    /// before any file is read.
    #[test]
    fn globs_handle_stars_questions_and_classes() {
        assert!(matches_glob("*.png", "photo.png"), "PNG suffix missed photo.png");
        assert!(matches_glob("*.png", "PHOTO.PNG"), "the database matches case-insensitively");
        assert!(!matches_glob("*.png", "photo.jpg"), "PNG suffix matched photo.jpg");
        assert!(matches_glob("*.???", "a.tar"), "three-character extension missed a.tar");
        assert!(!matches_glob("*.???", "a.tar.gz"), "three-character extension matched a.tar.gz");
        assert!(matches_glob("*.tar.*", "a.tar.gz"), "compound tar suffix missed a.tar.gz");
        assert!(matches_glob("*.t[a-z]r", "data.tar"), "a-z range missed data.tar");
        // `a` is inside the range, so this must match; `e` is outside it.
        assert!(matches_glob("*.t[a-b]r", "data.tar"), "a-b range missed data.tar");
        assert!(!matches_glob("*.t[a-b]r", "data.ter"), "a-b range incorrectly matched data.ter");
        // A `[` in the name is ordinary, not the start of a class.
        assert!(matches_glob("*.*", "we[ird.txt"), "literal bracket broke wildcard filename match");
        assert!(
            !matches_glob("*.txt[", "we[ird.txt"),
            "trailing bracket matched unrelated filename"
        );
    }

    /// A pattern with an unterminated class is treated as a literal bracket.
    #[test]
    fn an_unterminated_class_is_a_literal() {
        assert!(matches_glob("a[b", "a[b"), "unterminated bracket should match itself");
        assert!(!matches_glob("a[b", "acb"), "unterminated bracket incorrectly matched acb");
    }

    /// The real cache on this machine answers for the suffixes people actually meet.
    /// If no cache exists the test says so rather than passing quietly.
    #[test]
    fn the_system_cache_identifies_common_suffixes() {
        let cache = match MimeCache::load() {
            Ok(cache) => cache,
            Err(error) => {
                hics_fm_core::test_support::skipped(
                    "mime cache",
                    &format!("no usable mime.cache ({error:?})"),
                );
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
        assert!(
            cache.lookup("no-such-extension-zzz").is_none(),
            "unregistered extension produced a MIME type"
        );
    }

    #[test]
    fn mismatched_major_uses_builtin_suffixes_and_fixed_object_kinds() {
        let cache = MimeCache::parse(vec![0, 2, 0, 0]).ok();
        assert!(cache.is_none(), "unsupported major must be rejected");
        for (kind, name, expected) in [
            (ObjectKind::Directory, "folder.png", "inode/directory"),
            (ObjectKind::Symlink, "libfoo.so", "inode/symlink"),
            (ObjectKind::File, "PICTURE.JPEG", "image/jpeg"),
            (ObjectKind::File, "x.pdf", "application/pdf"),
        ] {
            assert_eq!(resolve(cache.as_ref(), kind, name, None), expected, "fallback {name}");
        }
    }
    #[test]
    fn shebang_extension_refines_only_plain_text() {
        let script = Some(&b"#!/usr/bin/env -S python3 -u\nprint(1)"[..]);
        assert_eq!(resolve(None, ObjectKind::File, "x", script), "text/x-python");
        assert_eq!(resolve(None, ObjectKind::File, "x.pdf", script), "application/pdf");
        let shell = &b"#!/bin/sh\nexit 0\n"[..];
        let shared = MimeCache::shared();
        let expected = shared
            .and_then(|m| m.by_magic(shell))
            .filter(|s| s != "text/plain")
            .unwrap_or_else(|| "text/x-shellscript".into());
        assert_eq!(
            resolve(shared, ObjectKind::File, "no-suffix", Some(shell)),
            expected,
            "MIME magic must retain its authority"
        );
    }
    #[test]
    fn kind_and_zero_length_precede_suffix() -> std::io::Result<()> {
        let root = tempfile::tempdir()?;
        let empty = root.path().join("zero.png");
        std::fs::write(&empty, [])?;
        let link = root.path().join("library.so");
        std::os::unix::fs::symlink(&empty, &link)?;
        assert_eq!(resolve_path(&empty), "application/x-zerosize");
        assert_eq!(resolve_path(&link), "inode/symlink");
        std::fs::remove_file(empty)?;
        assert_eq!(resolve_path(&link), "inode/symlink", "dangling target");
        Ok(())
    }
    mod resolve {
        use super::super::*;

        #[test]
        fn magic_searches_each_offset_and_requires_one_alternative_at_each_level() {
            let mut bytes = vec![0u8; 256];
            // Two root alternatives X or A with children Y or masked B.
            for (start, fields) in [
                (0, [0, 1, 1, 1, 200, 0, 0, 0]),
                (32, [0, 100, 1, 1, 201, 0, 2, 64]),
                (64, [0, 1, 1, 1, 202, 0, 0, 0]),
                (96, [2, 1, 1, 1, 203, 204, 0, 0]),
            ] {
                for (i, n) in fields.into_iter().enumerate() {
                    let at = start + i * 4;
                    bytes[at..at + 4].copy_from_slice(&u32::to_be_bytes(n));
                }
            }
            bytes[200..205].copy_from_slice(b"XAYB\xdf");
            let mut cache = MimeCache { bytes };
            for (content, expected) in
                [(b"X..", true), (b".Ab", true), (b".Ac", false), (b"..b", false)]
            {
                assert_eq!(cache.matches_any(0, 2, content, 0, &mut 4096), Some(expected));
            }
            cache.bytes[60..64].copy_from_slice(&32u32.to_be_bytes());
            assert_eq!(cache.matches_any(0, 2, b".Ab", 0, &mut 4096), None);
            assert_eq!(cache.matches_any(0, 2, b"X..", 0, &mut 1), None);
        }

        #[test]
        fn literal_names_override_suffixes_and_respect_case_flags() {
            let mut bytes = vec![0; 128];
            for (i, n) in
                [(12, 32), (32, 2), (36, 72), (40, 96), (44, 0x132), (48, 80), (52, 96), (56, 50)]
            {
                bytes[i..i + 4].copy_from_slice(&u32::to_be_bytes(n));
            }
            bytes[72..77].copy_from_slice(b"BUILD");
            bytes[80..89].copy_from_slice(b"build.txt");
            bytes[96..102].copy_from_slice(b"x/test");
            let db = MimeCache { bytes };
            assert_eq!(db.lookup("BUILD").as_deref(), Some("x/test"));
            assert_eq!(db.lookup("Build"), None);
            assert_eq!(db.lookup("Build.txt").as_deref(), Some("x/test"));
            if let Some(real) = cache() {
                assert_eq!(real.lookup("meson_options.txt").as_deref(), Some("text/x-meson"));
            }
        }

        fn cache() -> Option<MimeCache> {
            match MimeCache::load() {
                Ok(cache) => Some(cache),
                Err(error) => {
                    hics_fm_core::test_support::skipped(
                        "mime cache",
                        &format!("no usable mime.cache ({error:?})"),
                    );
                    None
                },
            }
        }

        // GIO reads the shared MIME database once per process. Isolate both
        // equal-weight glob candidates, including on hosts with only Publisher.
        #[test]
        fn public_key_and_publisher_magic() -> Result<(), Box<dyn std::error::Error>> {
            use std::{fs, process::Command};
            const CHILD: &str = "HICS_TEST_PUB_MIME_CHILD";
            if let Some(dir) = std::env::var_os(CHILD) {
                let bytes = fs::read(std::path::Path::new(&dir).join("mime/mime.cache"))?;
                let db = MimeCache::parse(bytes).map_err(|e| format!("{e:?}"))?;
                for (data, expected) in [
                    ("ssh-rsa fixture", "text/x-ssh-public-key"),
                    ("publisher control", "application/vnd.ms-publisher"),
                ] {
                    assert_eq!(
                        resolve(Some(&db), ObjectKind::File, "key.pub", Some(data.as_bytes())),
                        expected
                    );
                }
                println!("pub-magic-both-verified");
                return Ok(());
            }
            let root = tempfile::tempdir_in(hics_fm_test_fs::disk_scratch()?)?;
            let dir = root.path();
            let mime = dir.join("mime");
            fs::create_dir_all(mime.join("packages"))?;
            fs::create_dir(dir.join("empty"))?;
            fs::write(
                mime.join("packages/pub.xml"),
                r#"<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">
<mime-type type="application/vnd.ms-publisher"><glob pattern="*.pub"/><magic><match type="string" offset="0" value="publisher "/></magic></mime-type>
<mime-type type="text/x-ssh-public-key"><glob pattern="*.pub"/><magic><match type="string" offset="0" value="ssh-rsa "/></magic></mime-type>
</mime-info>"#,
            )?;
            let run = |cmd: &mut Command| {
                cmd.env("XDG_DATA_HOME", dir).env("XDG_DATA_DIRS", dir.join("empty")).output()
            };
            let compiled = run(Command::new("update-mime-database").arg(&mime))?;
            assert!(compiled.status.success(), "{compiled:?}");
            let output = run(Command::new(std::env::current_exe()?)
                .args(["public_key_and_publisher_magic", "--nocapture"])
                .env(CHILD, dir))?;
            assert!(
                output.status.success()
                    && String::from_utf8_lossy(&output.stdout).contains("pub-magic-both-verified"),
                "{output:?}"
            );
            Ok(())
        }

        #[test]
        fn ambiguous_suffixes_use_matching_magic_without_replacing_unique_names() {
            let Some(db) = cache() else { return };
            for (name, data, expected) in [
                ("card.ui", "<interface>", "application/x-gtk-builder"),
                ("track.smi", "<SAMI>", "application/x-sami"),
                ("captions.sub", "[INFORMATION]", "text/x-subviewer"),
                ("model.3ds", "MM", "image/x-3ds"),
                ("graph.dot", "digraph G {}", "text/vnd.graphviz"),
                ("script.m", "% MATLAB", "text/x-matlab"),
                ("test.vb", "Imports System", "text/x-vb"),
                ("unit.service", "# app\n[Unit]\n", "text/x-systemd-unit"),
                ("disk.vhd", "conectix", "application/x-vhd-disk"),
                ("board.dts", "/dts-v1/;", "text/x-devicetree-source"),
                ("board.gbr", "G04 test", "application/vnd.gerber"),
                ("music.m3u8", "#EXTM3U\n#EXT-X-TARGETDURATION:1", "application/vnd.apple.mpegurl"),
                ("mesh.obj", "mtllib mesh.mtl", "model/obj"),
                ("vpn.pcf", "[main]\nAuthType=1", "application/x-cisco-vpn-settings"),
            ] {
                assert_eq!(
                    resolve(Some(&db), ObjectKind::File, name, Some(data.as_bytes())),
                    expected,
                    "wrong type for {name}"
                );
            }
            // shared-mime-info 2.4 on Mint only registers Publisher.
            // Keep the installed-database check as well as the fixed pair above.
            let expected = if db.name_match("key.pub").is_some_and(|(_, tied)| tied) {
                "text/x-ssh-public-key"
            } else {
                "application/vnd.ms-publisher"
            };
            assert_eq!(
                resolve(Some(&db), ObjectKind::File, "key.pub", Some(b"ssh-rsa fixture")),
                expected
            );
            assert_eq!(db.by_suffix("Sample.C").as_deref(), Some("text/x-c++src"));
            assert_eq!(db.by_suffix("Sample.c").as_deref(), Some("text/x-csrc"));
            assert_eq!(db.by_suffix("Sample.PnG").as_deref(), Some("image/png"));
            assert_eq!(
                resolve(Some(&db), ObjectKind::File, "other.pub", Some(b"%PDF-1.6")),
                db.lookup("other.pub").unwrap_or_default(),
                "unrelated content must not resolve a tie"
            );
            assert_eq!(
                resolve(Some(&db), ObjectKind::File, "other.png", Some(b"ssh-rsa fixture")),
                "image/png"
            );
        }

        #[test]
        // Steps 0 and 1 take precedence over content.
        fn directories_and_symlinks_never_look_at_content() {
            for kind in [ObjectKind::Directory, ObjectKind::Symlink, ObjectKind::Special] {
                let mime = resolve(None, kind, "anything.png", Some(b"\x89PNG\r\n\x1a\n"));
                assert!(mime.starts_with("inode/"), "{kind:?} gave {mime}");
            }
            assert_eq!(resolve(None, ObjectKind::Directory, "x", None), "inode/directory");
            assert_eq!(resolve(None, ObjectKind::Symlink, "x", None), "inode/symlink");
        }

        /// Step 3: a file without a usable extension is identified by its content. These bytes
        /// are written here rather than taken from a fixture, so the test does not depend on a
        /// file in the repository going stale.
        #[test]
        fn content_identifies_a_file_with_no_extension() {
            let Some(cache) = cache() else { return };
            // A PNG signature followed by enough bytes for the magic rules to see.
            let mut png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
            png.extend_from_slice(&[0u8; 32]);
            let mime = resolve(Some(&cache), ObjectKind::File, "unnamed", Some(&png));
            assert_eq!(mime, "image/png", "a PNG without a name must still be recognised");

            // A gzip header.
            let mut gz = vec![0x1f, 0x8b, 0x08, 0x00];
            gz.extend_from_slice(&[0u8; 32]);
            let mime = resolve(Some(&cache), ObjectKind::File, "blob", Some(&gz));
            assert!(mime.contains("gzip") || mime.contains("zip"), "gzip header gave {mime}");
        }

        /// Step 6: text without a name is text; binary without a name is the anonymous type.
        #[test]
        fn the_text_heuristic_distinguishes_text_from_bytes() {
            assert_eq!(text_or_binary(Some(b"hello world\n")), "text/plain");
            assert_eq!(text_or_binary(Some("привет".as_bytes())), "text/plain");
            // Control characters mark binary, high-bit UTF-8 does not.
            assert_eq!(text_or_binary(Some(b"a\x00b")), "application/octet-stream");
            assert_eq!(text_or_binary(Some(b"a\x01b")), "application/octet-stream");
            // A NUL is binary even when it is valid UTF-8, which it is.
            assert_eq!(text_or_binary(Some(&[0xff, 0xfe])), "application/octet-stream");
            // Nothing read at all.
            assert_eq!(text_or_binary(None), "application/octet-stream");
            assert_eq!(text_or_binary(Some(&[])), "application/x-zerosize");
        }

        /// A corrupted count must not turn a parent lookup into a multi-billion-iteration loop.
        #[test]
        fn corrupted_parent_counts_are_bounded_by_the_cache_size() -> Result<(), CacheError> {
            let mut bytes = vec![0u8; 40];
            bytes[0..2].copy_from_slice(&1u16.to_be_bytes());
            bytes[8..12].copy_from_slice(&32u32.to_be_bytes());
            bytes[32..36].copy_from_slice(&u32::MAX.to_be_bytes());
            let cache = MimeCache::parse(bytes)?;
            let started = std::time::Instant::now();
            assert!(cache.parents("text/plain").is_empty(), "damaged cache invented parents");
            assert!(
                !cache.is_subclass("application/x-child", "application/x-parent"),
                "damaged cache invented a subclass relation"
            );
            assert!(
                started.elapsed() < std::time::Duration::from_millis(250),
                "damaged parent table took {:?} for a 40-byte cache",
                started.elapsed()
            );
            Ok(())
        }

        /// A real shared-mime-info cache must expose the parent edges used by icon fallback.
        #[test]
        fn real_cache_exposes_a_parent_chain() {
            let Some(cache) = cache() else { return };
            let parents = cache.parents("text/x-c++hdr");
            assert!(
                parents.iter().any(|parent| parent == "text/x-chdr"),
                "real cache lacks text/x-c++hdr -> text/x-chdr: {parents:?}"
            );
        }

        /// Step 2 beats step 3 when the content says nothing.
        #[test]
        fn the_name_wins_when_there_is_no_content() {
            let Some(cache) = cache() else { return };
            assert_eq!(resolve(Some(&cache), ObjectKind::File, "photo.png", None), "image/png");
            assert_eq!(resolve(Some(&cache), ObjectKind::File, "notes.txt", None), "text/plain");
        }

        /// Step 4: the narrower type wins. `text/plain` is a subclass of nothing here, but every
        /// `text/*` is a subclass of `text/plain`, so a name saying `text/x-python` is more
        /// specific than content saying `text/plain` and must win.
        #[test]
        fn the_narrower_type_wins_when_both_have_an_opinion() {
            let Some(cache) = cache() else { return };
            let source = b"print('hi')\n";
            assert_eq!(
                resolve(Some(&cache), ObjectKind::File, "tool.py", Some(source)),
                "text/x-python",
                "the name is narrower than plain text"
            );
            let script = b"#!/usr/bin/env python3\nprint('hi')\n";
            assert_eq!(
                resolve(Some(&cache), ObjectKind::File, "tool.py", Some(script)),
                "text/x-python3",
                "the Python 3 signature refines the generic Python suffix"
            );
        }

        /// The subclass rules from the freedesktop specification itself.
        #[test]
        fn the_implicit_subclass_rules_hold() {
            let Some(cache) = cache() else { return };
            assert!(
                cache.is_subclass("text/x-python", "text/plain"),
                "Python source lost text/plain parent"
            );
            assert!(
                cache.is_subclass("image/png", "application/octet-stream"),
                "PNG lost octet-stream parent"
            );
            assert!(
                !cache.is_subclass("inode/directory", "application/octet-stream"),
                "directory became octet-stream"
            );
            assert!(
                cache.is_subclass("image/png", "image/png"),
                "PNG subclass relation not reflexive"
            );
            assert!(!cache.is_subclass("text/plain", "image/png"), "plain text classified as PNG");
        }

        /// A cache whose major version this build does not know is refused rather than parsed
        /// at the wrong offsets (§12.3).
        #[test]
        fn an_unknown_major_version_is_refused() {
            let mut bytes = vec![0u8, 9, 0, 2];
            bytes.extend_from_slice(&[0u8; 64]);
            assert!(
                matches!(MimeCache::parse(bytes), Err(CacheError::Format(_))),
                "unknown cache major did not return Format"
            );
            let mut good = vec![0u8, 1, 0, 2];
            good.extend_from_slice(&[0u8; 64]);
            assert!(MimeCache::parse(good).is_ok(), "supported cache version rejected");
        }
    }

    mod path {
        use super::super::*;

        /// A file with a known extension is typed from its name alone, which is the cheap path.
        #[test]
        fn a_named_file_needs_no_read() -> Result<(), std::io::Error> {
            let root = tempfile::tempdir()?;
            let path = root.path().join("photo.png");
            std::fs::write(&path, b"not really a png")?;
            assert_eq!(resolve_path(&path), "image/png", "the name decides; content is not read");
            Ok(())
        }

        /// A file with no extension is typed from its first bytes.
        #[test]
        fn an_unnamed_file_is_read() -> Result<(), std::io::Error> {
            let root = tempfile::tempdir()?;
            let path = root.path().join("no-extension-here");
            std::fs::write(&path, b"just text\n")?;
            assert_eq!(
                resolve_path(&path),
                "text/plain",
                "text without a name match is still text"
            );

            // A name the database does know wins: `README` has its own type, and the specific
            // answer is better than the generic one.
            let readme = root.path().join("README");
            std::fs::write(&readme, b"just text\n")?;
            let mime = resolve_path(&readme);
            assert_ne!(mime, "application/octet-stream", "a README is not a binary blob");
            Ok(())
        }

        /// A missing file does not panic and does not claim to be text.
        #[test]
        fn a_missing_file_is_not_text() {
            let path = std::path::Path::new("/nonexistent/hics-fm-nothing");
            let mime = resolve_path(path);
            assert!(!mime.is_empty(), "an answer is still produced");
            assert_ne!(mime, "text/plain", "a file that cannot be read is not known to be text");
        }
    }
}
