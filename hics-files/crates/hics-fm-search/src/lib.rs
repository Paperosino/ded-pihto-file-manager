//! Local search with private checkpoints and explicit full-text mode.
//!
//! Validate a saved scope without accessing the directory.
//!
//! ```
//! use hics_fm_search::saved::SavedSearch;
//! let mut saved = SavedSearch {
//!     id: "reports".into(), name: "Reports".into(), query: "pdf".into(),
//!     scope: "subtree:/work/reports".into(), icon: "folder".into(), show_in_places: true,
//! };
//! assert!(saved.location().is_ok());
//! saved.scope = "subtree:/work/../private".into();
//! assert!(saved.location().is_err());
//! ```
#[cfg(test)]
mod acceptance;
mod backend;
mod background;
mod diagnostics;
mod presentation;
mod provider;
mod recent;
pub mod saved;
pub use backend::SearchBackend;
pub use recent::history_enabled;
pub use recent::{recent, recent_target, record_recent};
mod content;
pub use background::{maintain, on_battery};
mod documents;
mod extractor;
mod profile;
pub use extractor::document_process;
pub use profile::SearchPaths;
mod durable;
mod recovery;
use hics_fm_core::{EntryName, Uri};
use ignore::WalkBuilder;
use serde_json::{Value as Json, json};
use std::{
    env, fs,
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, MetadataExt, PermissionsExt},
    },
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use tantivy::{
    Index, TantivyDocument, Term,
    collector::TopDocs,
    query::{BooleanQuery, Occur, Query, TermQuery},
    schema::{IndexRecordOption, STORED, Schema, TextFieldIndexing, TextOptions, Value},
    tokenizer::NgramTokenizer,
};
mod error;
pub use error::SearchError;
type Result<T> = std::result::Result<T, SearchError>;
const MAX_ROWS: usize = hics_fm_core::DEFAULT_LIMIT;
const MAX_DOCS: usize = 2_000_000;
const VERSION: u64 = 9; // Indexed device/inode identity for both catalogs.
struct Snapshot {
    index: Index,
    scan: Scan,
    mount: u64,
    reused: bool,
    resumed: usize,
    refreshed: usize,
    _guard: durable::IndexLock,
}
type Stamp = (u64, u64, u64, i64, i64);
fn stamp(m: &fs::Metadata) -> Stamp {
    (m.dev(), m.ino(), m.len(), m.ctime(), m.ctime_nsec())
}
fn hex(bytes: &[u8]) -> String {
    fn digit(n: u8) -> char {
        char::from(if n < 10 { b'0' + n } else { b'a' + (n - 10) })
    }
    let mut text = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        text.push(digit(b >> 4));
        text.push(digit(b & 15));
    }
    text
}

// Byte escapes are exact and case sensitive; ordinary text retains Unicode folding.
fn byte_pattern(text: &str) -> Option<Vec<u8>> {
    let mut bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut escaped = false;
    while !bytes.is_empty() {
        if let [b'\\', b'x', hi, lo, rest @ ..] = bytes {
            if let (Some(h), Some(l)) = (char::from(*hi).to_digit(16), char::from(*lo).to_digit(16))
            {
                out.push(u8::try_from(h * 16 + l).ok()?);
                bytes = rest;
                escaped = true;
                continue;
            }
        }
        let (&byte, tail) = bytes.split_first()?;
        out.push(byte);
        bytes = tail;
    }
    escaped.then_some(out)
}
fn filename(path: &Path) -> Result<&[u8]> {
    Ok(path.file_name().ok_or("missing name")?.as_bytes())
}
fn folded(s: &str) -> Result<String> {
    Ok(hics_fm_unicode::prepare(s)?.folded)
}
// Keep the search key independent of the display-only byte annotations.
fn name_key(path: &Path) -> Result<String> {
    folded(&String::from_utf8_lossy(filename(path)?))
}
fn display(path: &Path) -> Result<String> {
    Ok(EntryName::new(path.file_name().ok_or("missing name")?.as_bytes().to_vec())?
        .display_one_line()
        .into_owned())
}
fn settings(paths: &SearchPaths) -> Result<(bool, bool)> {
    let cfg = paths.config.join("hics-fm/config.toml");
    use std::{io::Read, os::unix::fs::OpenOptionsExt};
    let file = match fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(cfg) {
        Ok(file) if file.metadata()?.is_file() => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((true, true)),
        _ => return Err("invalid config".into()),
    };
    let mut text = String::new();
    file.take(1024 * 1024 + 1).read_to_string(&mut text)?;
    if text.len() > 1024 * 1024 {
        return Err("invalid config".into());
    }
    search_policy(&text)
}

fn search_policy(text: &str) -> Result<(bool, bool)> {
    let doc = text.parse::<toml_edit::DocumentMut>().map_err(|_| "invalid config")?;
    // An older indexer must never silently enable indexing for a future schema.
    if doc.get("version").and_then(toml_edit::Item::as_integer) != Some(1) {
        return Err("unsupported config version".into());
    }
    let Some(search) = doc.get("search") else { return Ok((true, true)) };
    let table = search.as_table_like().ok_or("invalid search table")?;
    let index =
        table.get("index").map(|v| v.as_table_like().ok_or("invalid index table")).transpose()?;
    let flag = |v: Option<&toml_edit::Item>| {
        v.map(|item| item.as_bool().ok_or("invalid search flag")).unwrap_or(Ok(true))
    };
    Ok((flag(index.and_then(|i| i.get("enabled")))?, flag(table.get("respect_gitignore"))?))
}
fn private_cache(paths: &SearchPaths) -> Result<PathBuf> {
    let base = &paths.cache;
    let path = base.join("hics-fm/index");
    for dir in [base.join("hics-fm"), path.clone()] {
        fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
        let meta = fs::symlink_metadata(&dir)?;
        // SAFETY: geteuid reads only the effective id of this process.
        if !meta.is_dir()
            || meta.uid() != hics_fm_backend_local::linux::effective_uid()
            || meta.mode() & 0o022 != 0
        {
            return Err("unsafe cache directory".into());
        }
    }
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
    Ok(path)
}
mod scope;
use scope::Scope;

fn local_filesystem(kind: libc::c_long) -> bool {
    matches!(
        kind,
        0xef53
            | 0x9123683e
            | 0x58465342
            | 0x01021994
            | 0x794c7630
            | 0x2fc12fc1
            | 0x4d44
            | 0x2011bab0
            | 0xf2f52010
    )
}
fn exclusions() -> Vec<PathBuf> {
    let mut paths: Vec<_> = ["XDG_CACHE_HOME", "XDG_RUNTIME_DIR"]
        .iter()
        .filter_map(env::var_os)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .collect();
    if let Some(home) = env::var_os("HOME").map(PathBuf::from).filter(|path| path.is_absolute()) {
        paths.push(home.join(".cache"));
        paths.push(home.join(".local/share/Trash"));
    }
    if let Some(data) =
        env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|path| path.is_absolute())
    {
        paths.push(data.join("Trash"));
    }
    paths
}
#[derive(Default, Clone, Copy)]
struct Scan {
    entries: usize,
    errors: usize,
    skipped: usize,
    denied: usize,
    limited: bool,
    excluded: bool,
}
impl Scan {
    fn skip(&mut self, error: Option<&std::io::Error>) {
        self.errors += 1;
        self.skipped += 1;
        if error.is_some_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied) {
            self.denied += 1;
        }
    }

    fn incomplete(self) -> bool {
        self.limited || self.errors != 0 || self.excluded
    }
}

const MOUNT_MASK: u32 = hics_fm_backend_local::linux::UNIQUE_MOUNT_MASK;
#[cfg(test)]
fn mount_id(path: &Path) -> Option<u64> {
    try_mount_id(path).ok().flatten()
}
fn try_mount_id(path: &Path) -> std::io::Result<Option<u64>> {
    #[cfg(test)]
    if recovery::fault(path) {
        return Err(std::io::Error::from_raw_os_error(libc::EIO));
    }
    use rustix::fs::{AtFlags, CWD, StatxFlags, statx};
    let stat = statx(
        CWD,
        path,
        AtFlags::SYMLINK_NOFOLLOW | AtFlags::NO_AUTOMOUNT,
        StatxFlags::from_bits_retain(MOUNT_MASK),
    )?;
    Ok((stat.stx_mask & MOUNT_MASK != 0).then_some(stat.stx_mnt_id))
}

// A resumed DFS must use the same ordering for siblings and cursor pruning.
// The root itself is visited before its Documents subtree.
fn scan_order(documents: &Path, a: &Path, b: &Path) -> std::cmp::Ordering {
    let rank = |p: &Path| {
        if documents.starts_with(p) && p != documents {
            0
        } else if p.starts_with(documents) {
            1
        } else {
            2
        }
    };
    rank(a).cmp(&rank(b)).then_with(|| a.cmp(b))
}

// A dangling marker is still an explicit opt-out. Only ENOENT proves
// absence. Other errors must not authorize a scan or checkpoint reuse.
fn marker_present(folder: &Path) -> std::io::Result<bool> {
    match folder.join(".hics-noindex").symlink_metadata() {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn indexing_allowed(root: &Path) -> std::io::Result<bool> {
    for parent in root.ancestors() {
        if marker_present(parent)? {
            return Ok(false);
        }
    }
    Ok(true)
}

// The ignore walker owns its filter. Transfer only marker names, never descendants,
// to the checkpoint writer. Non-indexed queries need no marker history.
struct WalkCache<'a> {
    path: &'a Path,
    // LOCK: Walk callbacks push paths while drain takes the entire pending batch atomically.
    markers: std::sync::Arc<std::sync::Mutex<Vec<Vec<u8>>>>,
}
impl<'a> WalkCache<'a> {
    fn new(path: &'a Path) -> Self {
        Self { path, markers: Default::default() }
    }
    fn drain(&self, into: &mut std::collections::BTreeSet<Vec<u8>>) -> Result<()> {
        let mut batch = self.markers.lock().map_err(|_| "marker history unavailable")?;
        into.extend(batch.drain(..));
        Ok(())
    }
}

fn walk(
    scratch: Option<&WalkCache<'_>>,
    root: &Path,
    respect: bool,
    cancel: &impl Fn() -> bool,
    after: Option<&Path>,
    depth: usize,
    mut visit: impl FnMut(&Path, &fs::Metadata, bool) -> Result<bool>,
) -> Result<Scan> {
    if cancel() {
        return Err(SearchError::Cancelled);
    }
    let scope = Scope::exact(root)?;
    let mut scan = Scan::default();
    let mount = scope.mount;
    let mut excluded = exclusions();
    excluded.extend(scratch.map(|cache| cache.path.to_path_buf()));
    let markers = scratch.map(|cache| cache.markers.clone());
    let allowed = match indexing_allowed(root) {
        Ok(value) => value,
        Err(error) => {
            recovery::check(&error)?;
            scan.skip(Some(&error));
            false
        },
    };
    if !allowed || excluded.iter().any(|p| root.starts_with(p)) {
        scan.excluded = true;
        return Ok(scan);
    }
    let start = Instant::now();
    let failed = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let denied = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let blocked = denied.clone();
    let skipped = failed.clone();
    let cursor = after.map(Path::to_owned);
    let documents = root.join("Documents");
    let priority = documents.clone();
    let resume = documents.clone();
    use std::sync::atomic::{AtomicBool, Ordering};
    let failed_io = std::sync::Arc::new(AtomicBool::new(false));
    let fatal = failed_io.clone();
    let check_io = || -> Result<()> {
        if failed_io.load(Ordering::Acquire) {
            return Err(std::io::Error::from_raw_os_error(libc::EIO).into());
        }
        Ok(())
    };
    let walker = WalkBuilder::new(root)
        .sort_by_file_path(move |a, b| scan_order(&priority, a, b))
        .follow_links(false)
        .same_file_system(true)
        .max_depth(Some(depth))
        .hidden(true)
        .require_git(false)
        .git_ignore(respect)
        .git_global(respect)
        .git_exclude(respect)
        .ignore(respect)
        .filter_entry(move |entry| {
            let path = entry.path();
            // Enter ancestors of the cursor, but skip already committed siblings.
            if cursor
                .as_deref()
                .is_some_and(|c| scan_order(&resume, path, c).is_lt() && !c.starts_with(path))
            {
                return false;
            }
            if fatal.load(Ordering::Acquire) {
                return false;
            }
            match try_mount_id(path) {
                Ok(Some(id)) if id != mount => return false,
                Err(e) if e.raw_os_error() == Some(libc::EIO) => {
                    fatal.store(true, Ordering::Release);
                    return false;
                },
                Err(_) | Ok(None) => {
                    skipped.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    return false;
                },
                _ => {},
            }
            !excluded.iter().any(|d| path.starts_with(d))
                && !matches!(
                    entry.file_name().to_str(),
                    Some(
                        "target"
                            | "dist"
                            | "node_modules"
                            | "build"
                            | "__pycache__"
                            | ".git"
                            | ".hg"
                            | ".svn"
                            | ".venv"
                            | ".tox"
                    )
                )
                && (!entry.file_type().is_some_and(|t| t.is_dir())
                    || match marker_present(path) {
                        Ok(false) => true,
                        Ok(true) => {
                            if let Some(history) = &markers {
                                match history.lock() {
                                    Ok(mut pending) if pending.len() < MAX_DOCS => pending.push(
                                        path.join(".hics-noindex")
                                            .into_os_string()
                                            .into_encoded_bytes(),
                                    ),
                                    _ => {
                                        skipped.fetch_add(1, Ordering::Relaxed);
                                    },
                                }
                            }
                            false
                        },
                        Err(error) => {
                            if error.raw_os_error() == Some(libc::EIO) {
                                fatal.store(true, Ordering::Release);
                            }
                            skipped.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            if error.kind() == std::io::ErrorKind::PermissionDenied {
                                blocked.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            }
                            false
                        },
                    })
        })
        .build();
    for (n, result) in walker.enumerate() {
        check_io()?;
        if cancel() {
            return Err("cancelled".into());
        }
        if n >= MAX_DOCS || start.elapsed() > Duration::from_secs(30) {
            scan.limited = true;
            break;
        }
        if result.as_ref().is_ok_and(|entry| {
            after.is_some_and(|c| !scan_order(&documents, entry.path(), c).is_gt())
        }) {
            continue;
        }
        scan.entries += 1;
        let entry = match result {
            Ok(entry) => entry,
            Err(error) => {
                if let Some(io) = error.io_error() {
                    recovery::check(io)?;
                }
                scan.skip(error.io_error());
                continue;
            },
        };
        let meta = match scope.metadata(entry.path()) {
            Ok(meta) => meta,
            Err(error) => {
                recovery::check(&error)?;
                scan.skip(Some(&error));
                continue;
            },
        };
        // A cursor can only describe a complete prefix. A later restart skips
        // every earlier path, including any unreadable ones.
        let clean_prefix =
            scan.skipped == 0 && failed.load(std::sync::atomic::Ordering::Relaxed) == 0;
        if !visit(entry.path(), &meta, clean_prefix)? {
            scan.limited = true;
            break;
        }
    }
    check_io()?;
    scope.verify()?;
    scan.denied += denied.load(std::sync::atomic::Ordering::Relaxed);
    let inaccessible = failed.load(std::sync::atomic::Ordering::Relaxed);
    scan.errors += inaccessible;
    scan.skipped += inaccessible;
    Ok(scan)
}
// Presentation data only. Folder navigation validates the selected identity
// against the live directory model before moving the cursor.
#[derive(serde::Serialize, serde::Deserialize)]
struct Listing {
    device: u64,
    inode: u64,
    size: u64,
    directory: bool,
}
impl From<&fs::Metadata> for Listing {
    fn from(m: &fs::Metadata) -> Self {
        Self { device: m.dev(), inode: m.ino(), size: m.len(), directory: m.is_dir() }
    }
}

fn hit(path: &Path, m: &fs::Metadata) -> Result<Json> {
    listing_hit(path, &Listing::from(m))
}

fn listing_hit(path: &Path, m: &Listing) -> Result<Json> {
    let parent = path.parent().ok_or("missing parent")?;
    let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
    Ok(
        json!({"name":display(path)?,"uri":uri.as_str(),"parentUri":Uri::from_absolute_bytes(parent.as_os_str().as_bytes())?.as_str(),
        "folder":parent.to_string_lossy(),"directory":m.directory,"size":m.size.to_string(),
        "identity":{"deviceMajor":libc::major(m.device),"deviceMinor":libc::minor(m.device),"inode":m.inode.to_string(),"mount":null,"birth":null}}),
    )
}
// Compare literal Unix bytes, including path separators. Path::cmp compares
// components, which puts a/z ahead of a-/z despite the raw path order.
fn result_key(path: &Path) -> (&[u8], &[u8]) {
    (path.file_name().unwrap_or_default().as_bytes(), path.as_os_str().as_bytes())
}

// A catalog entry is a candidate, never an access grant. Pin a metadata-only
// descriptor so a FIFO cannot block the worker and device nodes are not opened.
fn visible(root: &fs::File, relative: &Path, listing: &Listing) -> bool {
    use rustix::fs::{Access, AtFlags, Mode, OFlags, ResolveFlags, accessat, openat2};
    let Ok(fd) = scope::resolve(|| {
        openat2(
            root,
            relative,
            OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
            ResolveFlags::BENEATH
                | ResolveFlags::NO_SYMLINKS
                | ResolveFlags::NO_XDEV
                | ResolveFlags::NO_MAGICLINKS,
        )
    }) else {
        return false;
    };
    // rustix 1.1 rejects AT_EMPTY_PATH on accessat. procfs resolves the live
    // descriptor without another lookup of the user's path or a per-hit stat.
    // The selection model separately verifies device/inode at reveal time.
    use std::os::fd::AsRawFd;
    let pinned = format!("/proc/self/fd/{}", fd.as_raw_fd());
    let access =
        if listing.directory { Access::READ_OK | Access::EXEC_OK } else { Access::READ_OK };
    accessat(rustix::fs::CWD, pinned, access, AtFlags::EACCESS).is_ok()
}

// With no positive posting list, evaluate exclusions on the bounded walker.
// A quoted leading dash remains available for literal filenames.
fn excluded_names(text: &str) -> Result<Vec<String>> {
    if !text.starts_with('-') || text == "-" {
        return Ok(Vec::new());
    }
    let parsed = hics_fm_core::parse_query(text, hics_fm_core::MatchMode::Plain)?;
    if !parsed.terms.is_empty()
        || !parsed.size.is_empty()
        || !parsed.mtime.is_empty()
        || parsed
            .negated
            .iter()
            .any(|term| !matches!(term.field, None | Some(hics_fm_core::Field::Name)))
    {
        return Ok(Vec::new());
    }
    parsed.negated.iter().map(|term| folded(&term.text)).collect()
}

fn run(
    root: &Path,
    text: &str,
    base: Option<&Path>,
    respect: bool,
    cancel: impl Fn() -> bool,
) -> Result<String> {
    let full = text.trim().starts_with("content:");
    let text = text.trim().strip_prefix("content:").unwrap_or(text).trim();
    if full && base.is_none() {
        return Ok(json!({"needsIndex":true,"rows":[]}).to_string());
    }
    if text.len() > 4096 || text.is_empty() {
        return Err("invalid query".into());
    }
    let negative = if full { Vec::new() } else { excluded_names(text)? };
    let base = base.filter(|_| negative.is_empty());
    let text = if !full && text.starts_with("\"-") {
        text.strip_prefix('"').and_then(|v| v.strip_suffix('"')).unwrap_or(text)
    } else {
        text
    };
    let bytes = if full { None } else { byte_pattern(text) };
    let needle = if let Some(raw) = &bytes { hex(raw) } else { folded(text.trim())? };
    if needle.is_empty() || needle.len() > 4096 {
        return Err("invalid query".into());
    }
    let matches = |p: &Path| -> Result<bool> {
        if !negative.is_empty() {
            let name = name_key(p)?;
            return Ok(!negative.iter().any(|term| name.contains(term)));
        }
        if let Some(raw) = &bytes {
            return Ok(filename(p)?.windows(raw.len()).any(|part| part == raw));
        }
        Ok(name_key(p)?.contains(&needle))
    };
    let mut rows = Vec::new();
    let mut scan;
    let mut reused = false;
    let mut resumed = 0;
    let mut refreshed = 0;
    let selection = Scope::exact(root)?;
    let root_fd = &selection.file;
    if let Some(cache) = base {
        let snap = durable::obtain(root, cache, respect, full, false, &cancel)?;
        reused = snap.reused;
        refreshed = snap.refreshed;
        resumed = snap.resumed;
        selection.verify()?;
        if selection.mount != snap.mount {
            return Err("search mount changed".into());
        }
        let schema = snap.index.schema();
        let name = schema.get_field(if bytes.is_some() { "name_raw" } else { "name_ngram" })?;
        let path = schema.get_field("path_bytes")?;
        let key = schema.get_field("file_key")?;
        let identity = schema.get_field(if full { "stamp" } else { "listing" })?;
        // Each search opens a fresh snapshot. follow() already watches for commits.
        // Per-query watcher threads otherwise outlive short queries and exhaust the data limit.
        let reader =
            snap.index.reader_builder().reload_policy(tantivy::ReloadPolicy::Manual).try_into()?;
        let searcher = reader.searcher();
        let chars: Vec<char> = needle.chars().collect();
        let terms: Vec<(Occur, Box<dyn Query>)> = if full {
            let body = schema.get_field("content")?;
            let mut tokenizer = snap.index.tokenizer_for_field(body)?;
            let mut terms = Vec::new();
            tokenizer.token_stream(&needle).process(&mut |token| {
                let term = Term::from_field_text(body, &token.text);
                terms.push((
                    Occur::Must,
                    Box::new(TermQuery::new(term, IndexRecordOption::Basic)) as Box<dyn Query>,
                ));
            });
            if terms.is_empty() || terms.len() > 128 {
                return Err("invalid content query".into());
            }
            terms
        } else {
            chars
                .windows(chars.len().min(3))
                .take(64)
                .map(|w| {
                    let term = Term::from_field_text(name, &w.iter().collect::<String>());
                    (
                        Occur::Must,
                        Box::new(TermQuery::new(term, IndexRecordOption::Basic)) as Box<dyn Query>,
                    )
                })
                .collect()
        };
        let docs =
            searcher.search(&BooleanQuery::new(terms), &TopDocs::with_limit(MAX_ROWS + 1))?;
        scan = snap.scan;
        scan.limited |= docs.len() > MAX_ROWS;
        let mut ranked = Vec::new();
        for (score, address) in docs.into_iter().take(MAX_ROWS) {
            if cancel() {
                return Err("cancelled".into());
            }
            let doc: TantivyDocument = searcher.doc(address)?;
            let bytes = doc.get_first(path).and_then(|v| v.as_bytes()).ok_or("missing path")?;
            let stored_key =
                doc.get_first(key).and_then(|v| v.as_bytes()).ok_or("missing file key")?;
            let p = Path::new(std::ffi::OsStr::from_bytes(bytes));
            if !p.starts_with(root) || (!full && !matches(p)?) {
                continue;
            }
            if !full {
                let stored =
                    doc.get_first(identity).and_then(|v| v.as_bytes()).ok_or("missing listing")?;
                let listing: Listing = serde_json::from_slice(stored)?;
                if stored_key == durable::file_key(listing.device, listing.inode)
                    && visible(root_fd, p.strip_prefix(root)?, &listing)
                {
                    rows.push((p.to_owned(), listing_hit(p, &listing)?));
                } else {
                    scan.errors += 1;
                }
                continue;
            }
            let stamp_bytes =
                doc.get_first(identity).and_then(|v| v.as_bytes()).ok_or("missing stamp")?;
            ranked.push((score, p.to_owned(), stamp_bytes.to_vec(), stored_key.to_vec()));
        }
        // Rank before spending the 20-excerpt budget. Segment order must not
        // determine which equally relevant documents get a preview.
        ranked.sort_by(|(a, p, ..), (b, q, ..)| {
            b.total_cmp(a).then_with(|| result_key(p).cmp(&result_key(q)))
        });
        for (score, path, expected, key) in ranked {
            if cancel() {
                return Err("cancelled".into());
            }
            let p = path.as_path();
            if let Ok(m) = p.symlink_metadata() {
                if key != durable::file_key(m.dev(), m.ino())
                    || expected != serde_json::to_vec(&stamp(&m))?
                {
                    scan.errors += 1;
                    continue;
                }
                let relative = p.strip_prefix(root)?;
                let Some(file) = content::open(root_fd, relative, &m) else {
                    scan.errors += 1;
                    continue;
                };
                let mut row = hit(p, &m)?;
                presentation::explain(&mut row, "", Some(score))?;
                if rows.len() < 20 {
                    if let Some(text) = content::read_verified(cache, file, relative, &m, &cancel)?
                    {
                        row.as_object_mut().ok_or("invalid search hit")?.insert(
                            "snippet".into(),
                            Json::String(content::snippet(&text, &needle)),
                        );
                    }
                }
                rows.push((path, row));
            } else {
                scan.errors += 1;
            }
        }
    } else {
        let mut hidden = 0;
        scan = walk(None, root, respect, &cancel, None, 32, |p, m, _| {
            if p != root && matches(p)? {
                if rows.len() == MAX_ROWS {
                    return Ok(false);
                }
                if visible(root_fd, p.strip_prefix(root)?, &Listing::from(m)) {
                    rows.push((p.to_owned(), hit(p, m)?));
                } else {
                    hidden += 1;
                }
            }
            Ok(true)
        })?;
        scan.errors += hidden;
    }
    selection.verify()?;
    if !full {
        let term = if negative.is_empty() && bytes.is_none() { needle.as_str() } else { "" };
        for (_, row) in &mut rows {
            if cancel() {
                return Err(SearchError::Cancelled);
            }
            presentation::explain(row, term, None)?;
        }
        rows.sort_by(|(a, _), (b, _)| result_key(a).cmp(&result_key(b)));
    }
    let rows: Vec<_> = rows.into_iter().map(|(_, row)| row).collect();
    let mut report = json!({"rows":rows,"partial":base.is_none() || scan.incomplete(),"scanIncomplete":scan.incomplete(),"errors":scan.errors,"skipped":scan.skipped,"denied":scan.denied,"visited":scan.entries,"limited":scan.limited,"excluded":scan.excluded,"indexed":base.is_some(),"reused":reused,"refreshed":refreshed,"resumed":resumed,"content":full});
    if !full && base.is_some() && negative.is_empty() && bytes.is_none() {
        provider::supplement(root, text, &mut report, &cancel);
    }
    Ok(report.to_string())
}
/// # Errors: returns an error when the operation fails.
/// Publish an initial result and refresh the active catalog off the UI thread.
/// Closing the owner or replacing its request cancels the subscription.
pub fn follow(
    paths: &SearchPaths,
    uri: &str,
    text: &str,
    walk: bool,
    cancel: impl Fn() -> bool,
    mut publish: impl FnMut(String) -> bool,
) -> Result<()> {
    loop {
        if cancel() {
            return Ok(());
        }
        let result = if text.len() > 4096 {
            json!({"invalidQuery":true,"rows":[]}).to_string()
        } else {
            search(paths, uri, text, walk, &cancel)?
        };
        #[derive(serde::Deserialize, Default)]
        #[serde(default)]
        struct State {
            indexed: bool,
            partial: bool,
        }
        let state: State = serde_json::from_str(&result)?;
        let active = state.indexed && !state.partial;
        let changes = if active {
            durable::Changes::attach(
                &private_cache(paths)?,
                text.trim().starts_with("content:"),
                &cancel,
            )
            .ok()
        } else {
            None
        };
        if cancel() || !publish(result) {
            return Ok(());
        }
        let Some(changes) = changes else { return Ok(()) };
        if !changes.changed(&cancel) {
            return Ok(());
        }
    }
}
/// # Errors: returns an error when the operation fails.
/// Remove only the catalog slots owned by this version, under the writer lock.
pub fn clear_index(paths: &SearchPaths) -> Result<()> {
    let cache = private_cache(paths)?;
    let _guard = durable::exclusive(&cache)?;
    durable::purge(&cache)
}
/// # Errors: returns an error when the operation fails.
/// Logical bytes per root across the two published Tantivy catalogs.
/// Called on a blocking worker, without resolving or mounting catalogued paths.
pub fn index_usage(paths: &SearchPaths) -> Result<String> {
    let cache = private_cache(paths)?;
    let _guard = durable::exclusive(&cache)?;
    let mut usage = std::collections::BTreeMap::<PathBuf, u64>::new();
    for (name, full) in [("catalog-v3", false), ("text-v3", true)] {
        let slot = cache.join(name);
        if !slot.try_exists()? {
            continue;
        }
        let total = usage.entry(durable::stored_root(&cache, full)?).or_default();
        for entry in fs::read_dir(slot)? {
            let item = entry?;
            if !item.file_type()?.is_file() {
                return Err("unexpected catalog member".into());
            }
            *total = total.saturating_add(item.metadata()?.len());
        }
    }
    let rows: Vec<_> = usage
        .into_iter()
        .map(|(root, size)| {
            json!({
                "root":hics_fm_core::log_name(root.as_os_str().as_bytes()),
                "bytes":size.to_string()
            })
        })
        .collect();
    Ok(json!(rows).to_string())
}
fn lower_priority() {
    let (cpu, io) = hics_fm_backend_local::linux::lower_worker_priority();
    if let Err(error) = cpu {
        crate::diagnostics::warn("lib", "hics-fm: failed to lower search CPU priority", &error);
    }
    if let Err(error) = io {
        crate::diagnostics::warn("lib", "hics-fm: failed to set idle search I/O", &error);
    }
}
/// # Errors: returns an error when the operation fails.
/// Search names on a blocking worker without consulting host settings or
/// creating, modifying or clearing a persistent index. Honor local exclusions.
pub fn walk_names(location: &Uri, text: &str, cancel: impl Fn() -> bool) -> Result<String> {
    if cancel() {
        return Err(SearchError::Cancelled);
    }
    if location.scheme() != hics_fm_core::UriScheme::File || text.trim().starts_with("content:") {
        return Err(SearchError::Invalid("local name search required"));
    }
    let scope = Scope::select(Path::new(std::ffi::OsStr::from_bytes(location.local_bytes())))?;
    if !indexing_allowed(&scope.path)? {
        return Ok(json!({"rows":[],"partial":true,"excluded":true,"scanIncomplete":true,"indexed":false,"visited":0}).to_string());
    }
    scope.finish(run(&scope.path, text, None, true, cancel))
}

/// # Errors: returns an error when the operation fails.
/// A query-free, local branch listing. Shares search confinement, exclusions
/// and access checks but never consults or populates the persistent index.
pub fn branch(paths: &SearchPaths, uri: &str, cancel: impl Fn() -> bool) -> Result<String> {
    lower_priority();
    let location = Uri::parse(uri)?;
    if cancel() {
        return Err(SearchError::Cancelled);
    }
    if location.scheme() != hics_fm_core::UriScheme::File {
        return Err("local branch root required".into());
    }
    let path = Path::new(std::ffi::OsStr::from_bytes(location.local_bytes()));
    let Ok(scope) = Scope::select(path) else {
        return Ok(json!({"rootUnavailable":true,"rows":[]}).to_string());
    };
    let root = &scope.path;
    let (_, respect) = settings(paths)?;
    let mut rows = Vec::new();
    let mut hidden = 0;
    let mut limited_depth = false;
    let mut scan = walk(None, root, respect, &cancel, None, 32, |p, m, _| {
        if p == root {
            return Ok(true);
        }
        let relative = p.strip_prefix(root)?;
        if !visible(&scope.file, relative, &Listing::from(m)) {
            hidden += 1;
            return Ok(true);
        }
        if rows.len() == MAX_ROWS {
            return Ok(false);
        }
        let depth = relative.components().count();
        limited_depth |= depth == 32 && m.is_dir();
        let mut row = hit(p, m)?;
        let fields = row.as_object_mut().ok_or("invalid search hit")?;
        fields.insert("depth".into(), json!(depth));
        fields
            .insert("path".into(), Json::String(hics_fm_core::log_name(p.as_os_str().as_bytes())));
        rows.push(row);
        Ok(true)
    })?;
    scan.errors += hidden;
    scan.limited |= limited_depth;
    let report = json!({"branch":true,"rows":rows,"scanIncomplete":scan.incomplete(),
        "visited":scan.entries,"limited":scan.limited,"errors":scan.errors,
        "denied":scan.denied,"excluded":scan.excluded});
    scope.finish(Ok(report.to_string()))
}

/// # Errors: returns an error when the operation fails.
/// Run on a dedicated worker. Use a fresh traversal when explicitly requested.
pub fn search(
    paths: &SearchPaths,
    uri: &str,
    text: &str,
    walk_only: bool,
    cancel: impl Fn() -> bool,
) -> Result<String> {
    let strategy = if walk_only { SearchStrategy::Walk } else { SearchStrategy::Indexed };
    search_with_strategy(paths, uri, text, strategy, cancel)
}

enum SearchStrategy {
    Indexed,
    Walk,
    SavedDirectory,
}

fn search_with_strategy(
    paths: &SearchPaths,
    uri: &str,
    text: &str,
    strategy: SearchStrategy,
    cancel: impl Fn() -> bool,
) -> Result<String> {
    lower_priority();
    let location = Uri::parse(uri)?;
    if cancel() {
        return Err(SearchError::Cancelled);
    }
    if location.scheme() != hics_fm_core::UriScheme::File {
        return Err("local search root required".into());
    }
    let raw = Path::new(std::ffi::OsStr::from_bytes(location.local_bytes()));
    let scope = match Scope::select(raw) {
        Ok(scope) => scope,
        Err(error) if recovery::is_io_fault(&error) => return Err(error),
        Err(SearchError::System(_) | SearchError::Io(_)) => {
            return Ok(json!({"rootUnavailable":true,"rows":[],"partial":true}).to_string());
        },
        Err(error) => return Err(error),
    };
    let root = &scope.path;
    if !indexing_allowed(root)? {
        return Ok(json!({"rootUnavailable":true,"rows":[],"partial":true,"excluded":true,"scanIncomplete":true}).to_string());
    }
    scope.finish((|| {
        let (enabled, respect) = settings(paths)?;
        if !enabled && clear_index(paths).is_err() {
            // Keep the opt-out effective even when the cache cannot be modified.
            let mut result: Json = serde_json::from_str(&run(root, text, None, respect, cancel)?)?;
            result.as_object_mut().ok_or("invalid search result")?.insert("cleanupFailed".into(),Json::Bool(true));
            return Ok(result.to_string());
        }
        if !enabled || matches!(strategy, SearchStrategy::Walk) {
            return run(root, text, None, respect, cancel);
        }
        let cache = private_cache(paths);
        if matches!(strategy, SearchStrategy::SavedDirectory)
            && !text.trim().starts_with("content:")
            && cache.as_ref().is_ok_and(|base| matches!(base.join("catalog-v3").symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound))
            && backend::small_flat_directory(&scope)
        {
            return run(root, text, None, respect, cancel);
        }
        with_fallback(root, text, cache, respect, cancel)
    })())
}

fn with_fallback(
    root: &Path,
    text: &str,
    cache: Result<PathBuf>,
    respect: bool,
    cancel: impl Fn() -> bool,
) -> Result<String> {
    let result = cache.and_then(|base| run(root, text, Some(&base), respect, &cancel));
    match result {
        Err(_) if cancel() => Err("cancelled".into()),
        Err(e) if recovery::is_io_fault(&e) => Err(e),
        Err(_) if !text.trim().starts_with("content:") => {
            let mut answer: Json = serde_json::from_str(&run(root, text, None, respect, cancel)?)?;
            answer
                .as_object_mut()
                .ok_or("invalid search result")?
                .insert("indexUnavailable".into(), Json::Bool(true));
            Ok(answer.to_string())
        },
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::{ffi::OsStringExt, fs::symlink};
    #[test]
    fn unreadable_subtree_preserves_other_hits() -> Result<()> {
        let root = tempfile::tempdir()?;
        let cache = tempfile::tempdir()?;
        for i in 0..10 {
            let path = root.path().join(i.to_string());
            fs::create_dir(&path)?;
            fs::write(path.join("keep.txt"), b"x")?;
        }
        let hidden = root.path().join("3");
        fs::set_permissions(&hidden, fs::Permissions::from_mode(0o000))?;
        let query = |base| -> Result<Json> {
            Ok(serde_json::from_str(&run(root.path(), "keep.txt", base, true, || false)?)?)
        };
        let denied =
            fs::read_dir(&hidden).is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied);
        let walk = query(None);
        let indexed = query(Some(cache.path()));
        fs::set_permissions(&hidden, fs::Permissions::from_mode(0o700))?;
        if !denied {
            hics_fm_core::test_support::skipped(
                "unreadable_subtree_preserves_other_hits",
                "filesystem permits reading mode 000",
            );
            return Ok(());
        }
        hics_fm_core::test_support::ran();
        for report in [walk?, indexed?] {
            assert_eq!(report["partial"], true);
            assert_eq!(report["skipped"], 1);
            assert_eq!(report["denied"], 1);
            let rows = report["rows"].as_array().ok_or("rows")?;
            assert_eq!(rows.len(), 9);
            assert!(
                rows.iter().all(|r| !r["folder"].as_str().is_some_and(|s| s.ends_with("/3"))),
                "denied folder 3 leaked into search results: {rows:?}"
            );
        }
        let recovered = query(Some(cache.path()))?;
        assert_eq!(recovered["rows"].as_array().map(Vec::len), Some(10));
        assert_eq!(recovered["skipped"], 0);
        assert_eq!(recovered["partial"], false);
        Ok(())
    }
    #[test]
    fn incomplete_checkpoint_cannot_hide_denied_subtree() -> Result<()> {
        let root = tempfile::tempdir()?;
        let cache = tempfile::tempdir()?;
        let blocked = root.path().join("a-denied");
        fs::create_dir(&blocked)?;
        fs::write(blocked.join("match"), b"")?;
        for i in 0..1100 {
            fs::write(root.path().join(format!("z-match-{i}")), b"")?;
        }
        fs::set_permissions(&blocked, fs::Permissions::from_mode(0o000))?;
        if fs::read_dir(&blocked).is_ok() {
            fs::set_permissions(&blocked, fs::Permissions::from_mode(0o700))?;
            hics_fm_core::test_support::skipped("incomplete_checkpoint", "mode 000 readable");
            return Ok(());
        }
        hics_fm_core::test_support::ran();
        let calls = std::cell::Cell::new(0usize);
        let interrupted = run(root.path(), "match", Some(cache.path()), true, || {
            calls.set(calls.get() + 1);
            // Interrupt after the 1024-entry checkpoint threshold, before EOF.
            calls.get() >= 1060
        });
        let retry = run(root.path(), "match", Some(cache.path()), true, || false);
        fs::set_permissions(&blocked, fs::Permissions::from_mode(0o700))?;
        assert!(
            interrupted.is_err_and(|e| e.to_string() == "cancelled"),
            "checkpoint interruption did not return cancelled"
        );
        let report: Json = serde_json::from_str(&retry?)?;
        assert_eq!(report["skipped"], 1);
        assert_eq!(report["partial"], true);
        assert_eq!(report["rows"].as_array().map(Vec::len), Some(1100));
        Ok(())
    }

    #[test]
    fn full_text_open_budget() -> Result<()> {
        let root = tempfile::tempdir()?;
        let cache = tempfile::tempdir()?;
        for i in 0..25 {
            fs::write(root.path().join(format!("probe-target-{i}.txt")), b"needle")?;
        }
        let query = || run(root.path(), "content:needle", Some(cache.path()), true, || false);
        query()?;
        fs::File::create_new(cache.path().join("start-query-marker"))?;
        let warm = query()?;
        fs::File::create_new(cache.path().join("end-query-marker"))?;
        let report: Json = serde_json::from_str(&warm)?;
        assert_eq!(report["reused"], true);
        let rows = report["rows"].as_array().ok_or("missing rows")?;
        assert_eq!(rows.len(), 25);
        assert_eq!(rows.iter().filter(|row| row["snippet"] == "needle").count(), 20);
        Ok(())
    }
    #[test]
    fn warm_name_index_batches_five_thousand_entries() -> Result<()> {
        let root = tempfile::tempdir()?;
        let cache = tempfile::tempdir()?;
        for i in 0..5000 {
            fs::write(root.path().join(format!("probe-target-{i}")), b"x")?;
        }
        let query = || run(root.path(), "probe-target-", Some(cache.path()), true, || false);
        let cold = query()?;
        // File syscall markers isolate query I/O from fixture creation and cleanup.
        fs::File::create_new(cache.path().join("start-query-marker"))?;
        let warm = query()?;
        fs::File::create_new(cache.path().join("end-query-marker"))?;
        let report: Json = serde_json::from_str(&warm)?;
        assert_eq!(report["reused"], true);
        assert_eq!(report["rows"].as_array().map(Vec::len), Some(5000));
        assert_eq!(report["rows"], serde_json::from_str::<Json>(&cold)?["rows"]);
        Ok(())
    }

    #[test]
    fn full_text_is_normalized_private_and_invalidated() -> Result<()> {
        let root = tempfile::tempdir()?;
        let cache = tempfile::tempdir()?;
        let file = root.path().join("test.txt");
        fs::write(&file, "привеТ\tи\u{306}од\nважно")?;
        fs::write(root.path().join("binary"), b"abc\0xyz")?;
        fs::File::create(root.path().join("large"))?.set_len(8 * 1024 * 1024 + 1)?;
        symlink(&file, root.path().join("alias"))?;
        let query = |q| -> Result<Json> {
            Ok(serde_json::from_str(&run(root.path(), q, Some(cache.path()), true, || false)?)?)
        };
        let a = query("content:ПРИВЕТ йод")?;
        assert_eq!(a["rows"].as_array().map(Vec::len), Some(1));
        assert_eq!(a["rows"][0]["name"], "test.txt");
        assert_eq!(a["rows"][0]["snippet"], "привет йод важно");
        assert_eq!(query("content:abc")?["rows"], json!([]));
        assert_eq!(query("content:важно")?["reused"], true);
        fs::write(file, "другой текст")?;
        assert_eq!(query("content:важно")?["rows"], json!([]));
        assert_eq!(query("content:другой")?["rows"][0]["name"], "test.txt");
        assert_eq!(query("другой")?["rows"], json!([]));
        for slot in ["text-v3", "catalog-v3"] {
            for f in fs::read_dir(cache.path().join(slot))? {
                assert_eq!(f?.metadata()?.mode() & 0o077, 0);
            }
        }
        let guard = durable::exclusive(cache.path())?;
        assert!(
            durable::exclusive(cache.path()).is_err(),
            "active index allowed another exclusive writer"
        );
        durable::purge(cache.path())?;
        drop(guard);
        assert_eq!(fs::read_dir(cache.path())?.count(), 0);
        let foreign = cache.path().join("catalog-v3");
        fs::create_dir(&foreign)?;
        fs::write(foreign.join("keep"), b"outside")?;
        assert!(durable::purge(cache.path()).is_err(), "active index allowed purge");
        assert_eq!(fs::read(foreign.join("keep"))?, b"outside");
        Ok(())
    }

    #[test]
    fn resume_after_process_death() -> Result<()> {
        use std::io::{BufRead, BufReader};
        use std::process::{Command, Stdio};
        if let Some(child) = env::var_os("HICS_SEARCH_TEST_CHILD") {
            let base = PathBuf::from(child);
            let cache = base.join("cache");
            let calls = std::cell::Cell::new(0usize);
            run(&base.join("root"), "resume", Some(&cache), true, || {
                calls.set(calls.get() + 1);
                if calls.get() % 64 == 0
                    && Index::open_in_dir(cache.join("catalog-v3"))
                        .and_then(|i| i.load_metas())
                        .is_ok_and(|m| m.payload.is_some())
                {
                    println!("committed-checkpoint");
                    let mut buf = String::new();
                    let _ = std::io::stdin().read_line(&mut buf);
                    return true;
                }
                false
            })?;
            return Err("checkpoint missed".into());
        }
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("root");
        let cache = dir.path().join("cache");
        fs::create_dir(&cache)?;
        for part in ["a", "b", "c"] {
            let sub = root.join("level").join(part);
            fs::create_dir_all(&sub)?;
            for n in 0..500 {
                fs::write(sub.join(format!("resume-{n:04}")), b"")?;
            }
        }
        let mut child = Command::new(env::current_exe()?)
            .args(["--exact", "tests::resume_after_process_death", "--nocapture"])
            .env("HICS_SEARCH_TEST_CHILD", dir.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let output = BufReader::new(child.stdout.take().ok_or("no stdout")?);
        let ready = output.lines().any(|l| l.is_ok_and(|s| s.contains("committed-checkpoint")));
        child.kill()?;
        let status = child.wait()?;
        assert!(
            ready && !status.success(),
            "index process failed to reach checkpoint or exited successfully: ready={ready} status={status:?}"
        );
        let query = || -> Result<Json> {
            Ok(serde_json::from_str(&run(&root, "resume", Some(&cache), true, || false)?)?)
        };
        fs::File::create_new(cache.join("resume-start-marker"))?;
        let a = query()?;
        fs::File::create_new(cache.join("resume-end-marker"))?;
        assert!(
            a["resumed"].as_u64().is_some_and(|n| n > 0),
            "no entries resumed after forced exit"
        );
        let walk: Json = serde_json::from_str(&run(&root, "resume", None, true, || false)?)?;
        assert_eq!(walk["rows"].as_array().map(Vec::len), Some(1500));
        assert_eq!(a["rows"], walk["rows"], "resumed index diverged from direct walk");
        assert_eq!(query()?["reused"], true);
        let dir = cache.join("catalog-v3");
        let segment = fs::read_dir(&dir)?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|s| s == "idx"))
            .ok_or("no segment")?;
        fs::write(segment, b"damaged")?;
        let rebuilt = query()?;
        assert_eq!(rebuilt["reused"], false);
        assert_eq!(rebuilt["rows"], walk["rows"], "rebuilt index diverged from direct walk");
        fs::write(dir.join("meta.json"), b"{}")?;
        assert_eq!(query()?["reused"], false);
        Ok(())
    }
    #[test]
    fn incremental_refresh_tracks_real_events() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let cache = tempfile::tempdir()?;
        let root = dir.path();
        let sub = root.join("docs");
        fs::create_dir(&sub)?;
        fs::write(root.join("unchanged"), b"needle")?;
        let query = || -> Result<Json> {
            Ok(serde_json::from_str(&run(
                root,
                "content:needle",
                Some(cache.path()),
                true,
                || false,
            )?)?)
        };
        assert_eq!(query()?["rows"].as_array().map(Vec::len), Some(1));
        let item = sub.join("article.txt");
        for (action, expected) in [(0, 2), (1, 1), (2, 2), (3, 1)] {
            let changes = durable::Changes::attach(cache.path(), true, &|| false)?;
            match action {
                0 | 2 => fs::write(&item, b"needle")?,
                1 => fs::write(&item, b"edited")?,
                _ => fs::remove_file(&item)?,
            }
            let until = Instant::now() + Duration::from_secs(3);
            assert!(
                changes.changed(&|| Instant::now() >= until),
                "filesystem event did not wake refresh before deadline"
            );
            let result = query()?;
            assert_eq!(result["refreshed"], 1);
            assert_eq!(result["rows"].as_array().map(Vec::len), Some(expected));
        }
        Ok(())
    }
    #[test]
    fn index_and_walk_agree_across_changes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let cache = tempfile::tempdir()?;
        let root = dir.path();
        fs::create_dir(root.join("sub"))?;
        fs::write(root.join("sub/Квартальный.txt"), b"payload")?;
        fs::write(root.join(".gitignore"), "ignored/\n")?;
        for name in ["target", "ignored", "private"] {
            fs::create_dir(root.join(name))?;
            fs::write(root.join(name).join("квартальный.txt"), b"excluded")?;
        }
        fs::write(root.join("private/.hics-noindex"), b"")?;
        symlink(root.join("sub"), root.join("link"))?;
        let query = |q: &str, index: bool| -> Result<Json> {
            Ok(serde_json::from_str(&run(root, q, index.then_some(cache.path()), true, || false)?)?)
        };
        assert_ne!(mount_id(root), mount_id(Path::new("/proc")));
        let a = query("АРТаЛ", true)?;
        assert_eq!(a["errors"], 0);
        assert_eq!(a["limited"], false);
        assert_eq!(a["partial"], false);
        assert_eq!(a["rows"].as_array().map(Vec::len), Some(1));
        assert_eq!(a["rows"], query("АРТаЛ", false)?["rows"]);
        assert_eq!(query("кв", true)?["reused"], true);
        fs::write(root.join(".gitignore"), "ignored/\nsub/\n")?;
        assert_eq!(query("кв", true)?["rows"], json!([]));
        fs::write(root.join(".gitignore"), "ignored/\n")?;
        let restored = query("кв", true)?;
        assert_eq!(restored["rows"], query("кв", false)?["rows"]);
        assert_eq!(restored["rows"][0]["uri"], a["rows"][0]["uri"]);
        assert_eq!(restored["rows"][0]["ranges"], json!([[0, 2]]));
        for i in 0..1000 {
            fs::write(root.join(format!("sub/series-{i:04}")), b"")?;
        }
        let series = query("series-", true)?;
        assert_eq!(series["rows"].as_array().map(Vec::len), Some(1000));
        let limited = walk(None, root, true, &|| false, None, 32, |_, _, _| Ok(false))?;
        assert!(limited.limited, "bounded search failed to mark limit");
        assert_eq!(limited.entries, 1);
        fs::rename(root.join("sub"), root.join("moved"))?;
        let b = query("кв", true)?;
        assert_eq!(b["reused"], false);
        assert!(
            b["rows"][0]["folder"].as_str().is_some_and(|s| s.ends_with("/moved")),
            "rename left old folder in search hit"
        );
        let moved = query("series-", true)?;
        let entries = moved["rows"].as_array().ok_or("missing results")?;
        assert_eq!(entries.len(), 1000);
        assert!(
            entries.iter().all(|r| r["folder"].as_str().is_some_and(|s| s.ends_with("/moved"))),
            "old folder returned after index refresh"
        );
        fs::remove_file(root.join("moved/Квартальный.txt"))?;
        assert_eq!(query("кв", true)?["rows"], json!([]));
        fs::write(root.join(std::ffi::OsString::from_vec(b"raw-\xff".to_vec())), b"raw")?;
        assert!(
            query("raw", true)?["rows"][0]["uri"].as_str().is_some_and(|s| s.ends_with("%FF")),
            "byte FF not encoded in search URI"
        );
        let raw = query(r"\xff", true)?;
        assert_eq!(raw["rows"], query(r"raw-\xFF", false)?["rows"]);
        assert_eq!(raw["rows"].as_array().map(Vec::len), Some(1));
        assert_eq!(query(r"\xfe", true)?["rows"], json!([]));
        for _ in 0..10 {
            assert_eq!(query("series-", true)?["rows"], moved["rows"]);
        }
        fs::write(root.join(".hics-noindex"), b"")?;
        let excluded = query("raw", true)?;
        assert_eq!(excluded["excluded"], true);
        assert_eq!(excluded["rows"], json!([]));
        assert!(
            run(root, "raw", Some(cache.path()), true, || true).is_err(),
            "pre-cancelled search unexpectedly returned results"
        );
        Ok(())
    }
}

#[test]
fn documents_first_and_every_cursor_preserves_the_remaining_prefix() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir(root.join("Documents"))?;
    for name in ["A", "Z", "Documents/B", "Documents/A"] {
        fs::write(root.join(name), b"x")?;
    }
    let expected =
        ["", "Documents", "Documents/A", "Documents/B", "A", "Z"].map(|name| root.join(name));
    for start in 0..=expected.len() {
        let mut actual = vec![];
        walk(
            None,
            root,
            false,
            &|| false,
            expected[..start].last().map(PathBuf::as_path),
            32,
            |p, _, _| {
                actual.push(p.to_owned());
                Ok(true)
            },
        )?;
        assert_eq!(actual, expected[start..], "cursor before index {start}");
    }
    Ok(())
}

/// # Errors: returns an error when the operation fails.
/// Cap private data allocations in the dedicated Linux index process.
/// Never raise inherited limits or apply this to the interactive process.
pub fn limit_index_heap() -> std::io::Result<u64> {
    rustix::process::set_dumpable_behavior(rustix::process::DumpableBehavior::NotDumpable)?;
    use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
    let old = getrlimit(Resource::Data);
    let bytes = [old.current, old.maximum].into_iter().flatten().fold(96 * 1024 * 1024, u64::min);
    for (resource, value) in [(Resource::Core, 0), (Resource::Data, bytes)] {
        setrlimit(resource, Rlimit { current: Some(value), maximum: Some(value) })?;
    }
    Ok(bytes)
}
