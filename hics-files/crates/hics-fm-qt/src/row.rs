//! Turning a directory entry into a row of the Qt model (REQ-I18N-025, REQ-META-025/027).
//!
//! A row is where the platform meets the data: a name becomes an isolated single-line
//! string, a MIME type is looked up from the shared database, an icon follows the type. It
//! lives apart from the folder model because none of it touches the model's state, and
//! because the model source had grown past the size the engineering guidelines call a
//! review defect.
use hics_fm_backend_local::{LocalBackend, linux::observed_identity};
use hics_fm_core::{EntryName, SortEntry, SortField, Uri};
use hics_fm_vfs::{DirEntry, EntryKind, Follow, OpContext, StatSync, VfsError, statx_batch};
use std::sync::Arc;

use crate::model::qobject;
pub(crate) use grouping::EntrySort;

/// Per-model immutable observations, swapped only after worker collection completes.
/// Locks cover memory lookup/swap only, never database or source-file I/O.
#[derive(Debug)]
pub(crate) struct CachedMime {
    fingerprint: MimeFingerprint,
    description: Arc<MimeDescription>,
    #[cfg(test)]
    origin: std::thread::ThreadId,
}

#[derive(Debug)]
struct MimeDescription {
    mime: String,
    type_description: String,
    symbol: &'static str,
}
// Keep encoded directory prefixes once. Including the separator makes
// the split reversible, even for an empty leaf or an escaped separator.
type Leaves = std::collections::BTreeMap<Box<str>, Arc<CachedMime>>;
#[derive(Default, Debug)]
pub(crate) struct MimeIndex(std::collections::BTreeMap<Box<str>, Leaves>);
pub(crate) type MimeRows = std::sync::RwLock<MimeIndex>;

// Keep equality exact: a hash collision must never revive an obsolete observation.
#[derive(Debug, PartialEq, Eq)]
struct MimeFingerprint {
    kind: EntryKind,
    identity: Option<hics_fm_vfs::LocalIdentity>,
    size: Option<u64>,
    modified: Option<hics_fm_vfs::Timestamp>,
}
impl MimeIndex {
    fn split(key: &str) -> (&str, &str) {
        key.split_at(key.rfind('/').map_or(0, |i| i + 1))
    }

    fn insert(&mut self, uri: &str, value: Arc<CachedMime>) {
        let (prefix, leaf) = Self::split(uri);
        if let Some(rows) = self.0.get_mut(prefix) {
            rows.insert(leaf.into(), value);
        } else {
            self.0.insert(prefix.into(), Leaves::from([(leaf.into(), value)]));
        }
    }

    fn get(&self, uri: &str) -> Option<&Arc<CachedMime>> {
        let (prefix, leaf) = Self::split(uri);
        self.0.get(prefix)?.get(leaf)
    }
    pub(crate) fn extend(&mut self, more: Self) {
        // First listing batch: transfer the worker's entire index under the
        // write lock without reinserting every leaf before first publication.
        if self.is_empty() {
            *self = more;
            return;
        }
        for (prefix, rows) in more.0 {
            match self.0.entry(prefix) {
                std::collections::btree_map::Entry::Vacant(slot) => {
                    slot.insert(rows);
                },
                std::collections::btree_map::Entry::Occupied(mut slot) => {
                    slot.get_mut().extend(rows);
                },
            }
        }
    }
    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    #[cfg(test)]
    fn values(&self) -> impl Iterator<Item = &Arc<CachedMime>> {
        self.0.values().flat_map(Leaves::values)
    }
}
pub(crate) fn cached_mime(uri: &Uri, entry: &DirEntry, mimes: &MimeRows) -> Option<String> {
    let cache = mimes.read().ok()?;
    if cache.is_empty() {
        return None;
    }
    let key = entry.resolve_uri(uri).ok()?;
    cached_mime_at(key.as_str(), entry, &cache).map(str::to_owned)
}

pub(crate) fn cached_mime_at<'a>(
    key: &str,
    entry: &DirEntry,
    cache: &'a MimeIndex,
) -> Option<&'a str> {
    cache
        .get(key)
        .filter(|row| row.fingerprint == mime_fingerprint(entry))
        .map(|row| row.description.mime.as_str())
}

fn mime_fingerprint(entry: &DirEntry) -> MimeFingerprint {
    MimeFingerprint {
        kind: entry.kind,
        identity: entry.local_identity,
        size: entry.size,
        modified: entry.modified,
    }
}

// Explicit Properties and drop probes can resolve a tied suffix. Enumeration
// always uses the deterministic name candidate for recognized suffixes.
pub(crate) fn sniff_entry(
    uri: &Uri,
    entry: &DirEntry,
    context: &OpContext,
) -> Result<String, VfsError> {
    detect_entry(uri, entry, context, true)
}

fn detect_entry(
    uri: &Uri,
    entry: &DirEntry,
    context: &OpContext,
    resolve_ties: bool,
) -> Result<String, VfsError> {
    use std::{
        io::Read,
        os::unix::{ffi::OsStrExt, fs::MetadataExt},
    };
    context.check()?;
    match entry.kind {
        EntryKind::Directory => return Ok("inode/directory".into()),
        EntryKind::Symlink => return Ok("inode/symlink".into()),
        EntryKind::Special => return Ok("inode/special".into()),

        EntryKind::File if entry.size == Some(0) => return Ok("application/x-zerosize".into()),
        EntryKind::File => {},
        _ => return Ok(String::new()),
    }
    let cache = hics_fm_backend_local::MimeCache::shared();
    let name = entry.name.display_one_line();
    if let Some(db) = cache {
        if let Some((mime, tied)) = db.name_match(&name)
            && (!resolve_ties || !tied)
        {
            return Ok(mime);
        }
    } else if let Some(mime) = hics_fm_backend_local::mime_by_name(&name) {
        return Ok(mime);
    }
    let generic = || {
        hics_fm_backend_local::resolve_mime(
            cache,
            hics_fm_backend_local::ObjectKind::File,
            &name,
            None,
        )
    };
    let Some(expected) = entry.local_identity else { return Ok(generic()) };
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(50);
    let child =
        entry.resolve_uri(uri).map_err(|error| VfsError::InvalidInput(error.to_string()))?;
    let path = std::path::Path::new(std::ffi::OsStr::from_bytes(child.local_bytes()));
    let Ok(mut file) = hics_fm_backend_local::open_mime_input(path) else {
        return Ok(generic());
    };
    let Ok(before) = file.metadata() else { return Ok(generic()) };
    if !before.is_file()
        || !observed_identity(&file).is_some_and(|actual| expected.matches_observation(actual))
        || entry.size.is_some_and(|size| before.len() != size)
        || entry.modified.is_some_and(|stamp| {
            (before.mtime(), before.mtime_nsec()) != (stamp.sec, i64::from(stamp.nsec))
        })
    {
        return Ok(generic());
    }
    context.check()?;
    if std::time::Instant::now() >= deadline {
        return Ok(generic());
    }
    let mut bytes = [0u8; hics_fm_backend_local::SNIFF_LIMIT];
    let Ok(read) = file.read(&mut bytes) else { return Ok(generic()) };
    context.check()?;
    if std::time::Instant::now() >= deadline {
        return Ok(generic());
    }
    // Large files get exactly the same prefix budget. Never retry a failed
    // sandbox request with GIO in this process. Revalidate after the worker.
    let large = before.len() > hics_fm_backend_local::SNIFF_LIMIT as u64;
    let isolated = if large {
        bytes.get(..read).and_then(|prefix| {
            crate::preview::isolated_mime(
                &name,
                prefix,
                &context.cancellation,
                context.deadline.map_or(deadline, |d| d.min(deadline)),
            )
        })
    } else {
        None
    };
    context.check()?;
    let Ok(after) = file.metadata() else { return Ok(generic()) };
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
    ) || !observed_identity(&file).is_some_and(|actual| expected.matches_observation(actual))
    {
        return Ok(generic());
    }
    // The pinned FD may survive unlink/rename. Do not label its bytes with a path
    // which already denotes another inode (or a new symlink/FIFO).
    let Ok(named) = hics_fm_backend_local::current_mime_input(path) else {
        return Ok(generic());
    };
    if !named.is_file() || (named.dev(), named.ino()) != (after.dev(), after.ino()) {
        return Ok(generic());
    }
    context.check()?;
    if large {
        return Ok(isolated.unwrap_or_else(generic));
    }
    Ok(hics_fm_backend_local::resolve_mime(
        cache,
        hics_fm_backend_local::ObjectKind::File,
        &name,
        bytes.get(..read),
    ))
}
/// Must run inside the bounded collection worker, never during Qt row publication.
/// Resolve the freedesktop generic icon through the same HICS theme as exact MIME types.
fn themed_symbol(mime: &str, key: &str) -> &'static str {
    if let Some(symbol) = hics_fm_backend_local::MimeCache::shared().and_then(|cache| {
        hics_fm_core::symbol_for_mime_with_parents(mime, |parent| cache.parents(parent))
    }) {
        return symbol;
    }
    if let Some(symbol) = hics_fm_core::symbol_for_mime(mime) {
        return symbol;
    }
    let representative = match key {
        "image-x-generic" => "image/png",
        "audio-x-generic" => "audio/mpeg",
        "video-x-generic" => "video/mp4",
        "text-x-generic" => "text/plain",
        "x-office-document" => "application/msword",
        "x-office-spreadsheet" => "application/vnd.ms-excel",
        "package-x-generic" => "application/zip",
        _ => mime,
    };
    hics_fm_core::symbol_for(representative, false)
}

// Only requested for local tag grouping. Unknown and confirmed-empty are distinct.
fn first_tag(root: &Uri, entry: &DirEntry) -> Option<String> {
    use std::os::unix::ffi::OsStrExt;
    if !matches!(entry.kind, EntryKind::File | EntryKind::Directory) || entry.uri_override.is_some()
    {
        return None;
    }
    let expected = entry.local_identity?;
    let uri = entry.resolve_uri(root).ok()?;
    let path = std::path::Path::new(std::ffi::OsStr::from_bytes(uri.local_bytes()));
    let (file, tags) = hics_fm_meta::own::portable_tags(path).ok()?;
    if !expected.matches_observation(observed_identity(&file)?) {
        return None;
    }
    Some(tags.iter().map(|name| hics_fm_meta::own::tag_key(name)).min().unwrap_or_default())
}

pub(crate) fn prepare_groups<'a>(
    group: i32,
    root: &Uri,
    entries: &mut [DirEntry],
    context: &OpContext,
    mounted: bool,
    mime: impl Fn(&DirEntry) -> Option<std::borrow::Cow<'a, str>>,
) -> Result<(), VfsError> {
    if !matches!(group, 8 | 9) {
        return Ok(());
    }
    // PERF: scripts/view-perf.py. One interned group key per distinct value.
    let mut keys = std::collections::BTreeSet::<Arc<str>>::new();
    let mut remaining = 8 * 1024 * 1024_usize;
    for entry in entries {
        context.check()?;
        let key = match group {
            8 if !mounted && root.is_local() => first_tag(root, entry).map(std::borrow::Cow::Owned),
            // Deferred/virtual rows may not yet have a cached description.
            // Compare a snapshot of MIME keys, never sniff paths in the comparator.
            9 => mime(entry).filter(|v| !v.is_empty()).or_else(|| match entry.kind {
                EntryKind::Directory => Some(std::borrow::Cow::Borrowed("inode/directory")),
                EntryKind::Symlink => Some(std::borrow::Cow::Borrowed("inode/symlink")),
                EntryKind::Special => Some(std::borrow::Cow::Borrowed("inode/special")),
                EntryKind::File => {
                    hics_fm_backend_local::mime_by_name(&entry.name.display_one_line())
                        .map(std::borrow::Cow::Owned)
                },
                _ => None,
            }),
            _ => None,
        };
        entry.group_key = key.and_then(|key| {
            if let Some(old) = keys.get(key.as_ref()) {
                return Some(old.clone());
            }
            remaining = remaining.checked_sub(key.len() + 64)?;
            let value: Arc<str> = key.into();
            keys.insert(value.clone());
            Some(value)
        });
    }
    Ok(())
}

pub(crate) fn collect_mimes(
    uri: &Uri,
    entries: &[DirEntry],
    context: &OpContext,
) -> Result<MimeIndex, VfsError> {
    let mut values = MimeIndex::default();
    let mut previous: Option<Arc<CachedMime>> = None;
    // Per-collection cache: no stale locale/database descriptions survive refresh.
    let mut descriptions = std::collections::BTreeMap::new();
    for entry in entries {
        context.check()?;
        let mime = detect_entry(uri, entry, context, false)?;
        let description = descriptions.entry(mime).or_insert_with_key(|mime| {
            let key = cxx_qt_lib::QString::from(mime.as_str());
            Arc::new(MimeDescription {
                mime: mime.to_owned(),
                type_description: qobject::hics_mime_description(&key).to_string(),
                symbol: themed_symbol(mime, &qobject::mime_theme_key(&key).to_string()),
            })
        });
        let uri =
            entry.resolve_uri(uri).map_err(|error| VfsError::InvalidInput(error.to_string()))?;
        let fingerprint = mime_fingerprint(entry);
        // Share exact observations only within this batch, never across generations.
        let observation = match &previous {
            Some(last)
                if last.fingerprint == fingerprint
                    && Arc::ptr_eq(&last.description, description) =>
            {
                Arc::clone(last)
            },
            _ => Arc::new(CachedMime {
                fingerprint,
                description: Arc::clone(description),
                #[cfg(test)]
                origin: std::thread::current().id(),
            }),
        };
        values.insert(uri.as_str(), Arc::clone(&observation));
        previous = Some(observation);
    }
    context.check()?;
    Ok(values)
}

/// A child URI from a parent and an entry name.
pub(crate) fn child_uri(uri: &Uri, name: &EntryName) -> Result<Uri, hics_fm_core::UriError> {
    if uri.is_archive() {
        use hics_fm_backend_archive::{Address, MAX_ARCHIVE_CHAIN_DEPTH};
        return Address::parse(uri.as_str(), MAX_ARCHIVE_CHAIN_DEPTH)
            .and_then(|address| address.child_uri(name))
            .map_err(|_| hics_fm_core::UriError::Invalid);
    }
    uri.join(name.as_bytes())
}

pub(crate) fn display_row_name(entry: &DirEntry) -> String {
    // REQ-I18N-025: a displayed name is isolated (FSI…PDI) so its digits cannot jump
    // against a right-to-left layout. The `uri` stays raw: it is the identity used for
    // every operation, and isolation characters must never reach it (REQ-I18N-028).
    let spelling = entry
        .archive_names
        .as_ref()
        .map(|n| n.manual.as_ref().unwrap_or(&n.automatic))
        .and_then(|s| hics_fm_core::EntryName::new(s.as_bytes().to_vec()).ok());
    let display = spelling.as_ref().unwrap_or(&entry.name).display_one_line();
    hics_fm_core::isolate_name(&display)
}

pub(crate) fn make_row(
    uri: &Uri,
    entry: &DirEntry,
    mimes: &MimeRows,
) -> Result<qobject::UiRow, hics_fm_core::UriError> {
    // This constructor is called by UI projection/filter paths. Never initialize
    // the MIME database, open a path, or sniff content here.
    let key = entry.resolve_uri(uri)?.to_string();
    let (mime, type_description, symbol) = mimes
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(key.as_str())
        .filter(|cached| cached.fingerprint == mime_fingerprint(entry))
        .map(|cached| {
            let info = &cached.description;
            // PERF: scripts/view-perf.py. The CXX row owns these strings.
            (info.mime.clone(), info.type_description.clone(), Some(info.symbol))
        })
        .unwrap_or_default();
    Ok(qobject::UiRow {
        name: display_row_name(entry),
        uri: key,
        directory: entry.kind == EntryKind::Directory,
        id: entry.id.0,
        // A directory has no meaningful size of its own; -1 lets the view show a dash
        // instead of a misleading zero.
        size: match (entry.size, entry.kind) {
            (Some(size), EntryKind::File) => i64::try_from(size).unwrap_or(-1),
            _ => -1,
        },
        modified: entry.modified.map_or(0, |time| time.sec),
        execute_bits: entry.execute_bits,
        modified_available: entry.modified.is_some(),
        modified_nsec: entry.modified.map_or(0, |time| time.nsec),
        name_hex: hics_fm_core::malformed_name(entry.name.as_bytes())
            .map(|malformed| malformed.hex)
            .unwrap_or_default(),
        // REQ-META-025: the type comes from the shared database by name, with no syscall.
        type_description,
        // REQ-META-027: the icon follows the type, so an image never shows a document glyph.
        icon: match entry.kind {
            EntryKind::Directory => "folder",
            EntryKind::Symlink if entry.broken_link => "warning",
            EntryKind::Symlink => "link",
            EntryKind::Special => "settings_input_component",
            _ => symbol.unwrap_or_else(|| {
                hics_fm_backend_local::MimeCache::shared()
                    .and_then(|cache| {
                        hics_fm_core::symbol_for_mime_with_parents(&mime, |parent| {
                            cache.parents(parent)
                        })
                    })
                    .unwrap_or_else(|| hics_fm_core::symbol_for(&mime, false))
            }),
        }
        .to_owned(),
        mime,
        // REQ-META-002: the type column names symlinks and special files as what they
        // are, rather than folding them into "File".
        kind_id: match entry.kind {
            EntryKind::Directory => hics_fm_core::EntryType::Directory,
            EntryKind::File => hics_fm_core::EntryType::File,
            EntryKind::Symlink => hics_fm_core::EntryType::Symlink,
            EntryKind::Special => hics_fm_core::EntryType::Special,
            _ => hics_fm_core::EntryType::Unknown,
        }
        .id()
        .to_owned(),
        // REQ-META-013: a file with another name somewhere is flagged, because deleting
        // this one does not delete the data.
        link_badge: hics_fm_core::link_badge(entry.nlink, entry.kind == EntryKind::Directory)
            .unwrap_or_default(),
        // REQ-META-004: how much the file really occupies, which differs from its logical
        // size for a sparse file. -1 means the backend did not report it.
        allocated: match (entry.allocated, entry.kind) {
            (Some(bytes), EntryKind::File) => i64::try_from(bytes).unwrap_or(-1),
            _ => -1,
        },
    })
}

pub(crate) fn decode_sort_field(field: i32) -> Option<SortField> {
    match field {
        0 => Some(SortField::Name),
        1 => Some(SortField::Size),
        2 => Some(SortField::Modified),
        3 => Some(SortField::Allocated),
        _ => None,
    }
}
mod grouping;
/// Capture the process collation policy before Qt initializes its locale.
pub fn byte_order() -> bool {
    // A single startup policy for the whole order, including invalid UTF-8.
    static BYTE_ORDER: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *BYTE_ORDER.get_or_init(|| {
        ["LC_ALL", "LC_COLLATE", "LANG"]
            .into_iter()
            .filter_map(std::env::var_os)
            .find(|v| !v.is_empty())
            .is_some_and(|v| v == "C" || v == "POSIX")
    })
}
fn key(entry: &DirEntry) -> SortEntry<'_> {
    SortEntry {
        name: entry.name.as_bytes(),
        directory: entry.kind == EntryKind::Directory,
        size: entry.size,
        allocated: entry.allocated.filter(|_| entry.kind == EntryKind::File),
        modified: entry.modified.map(|time| (time.sec, time.nsec)),
        id: entry.id,
    }
}
pub(crate) fn compare_entries(
    sort: EntrySort,
    left: &DirEntry,
    right: &DirEntry,
) -> std::cmp::Ordering {
    if matches!(sort.group, 8 | 9) {
        let cmp = if sort.group == 9 {
            left.group_key
                .is_none()
                .cmp(&right.group_key.is_none())
                .then_with(|| left.group_key.cmp(&right.group_key))
        } else {
            left.group_key.cmp(&right.group_key)
        };
        if !cmp.is_eq() {
            return cmp;
        }
    }
    sort.compare(key(left), key(right))
}

pub(crate) fn compare_names(a: &[u8], b: &[u8]) -> std::cmp::Ordering {
    if byte_order() {
        return a.cmp(b);
    }

    // Keep invalid UTF-8 in its own ordered partition. Mixing byte comparisons
    // with collation for a single invalid operand would violate transitivity.
    match (std::str::from_utf8(a), std::str::from_utf8(b)) {
        (Ok(x), Ok(y)) => qobject::compare_local_names(x, y)
            .cmp(&0)
            .then_with(|| hics_fm_core::natural_compare(a, b)),
        (Ok(_), Err(_)) => std::cmp::Ordering::Less,
        (Err(_), Ok(_)) => std::cmp::Ordering::Greater,
        (Err(_), Err(_)) => hics_fm_core::natural_compare(a, b),
    }
}
pub(crate) fn sort_indices(entries: &[DirEntry], visible: &mut [usize], sort: EntrySort) {
    visible.sort_by(|a, b| match (entries.get(*a), entries.get(*b)) {
        (Some(left), Some(right)) => compare_entries(sort, left, right),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        _ => a.cmp(b),
    });
}
pub(crate) async fn enrich_sort_metadata(
    entries: Arc<Vec<DirEntry>>,
    uri: Option<Uri>,
    field: SortField,
    context: OpContext,
) -> Result<Arc<Vec<DirEntry>>, VfsError> {
    if field == SortField::Name || uri.as_ref().is_some_and(Uri::is_virtual) {
        return Ok(entries);
    }
    let uri = uri.ok_or_else(|| VfsError::InvalidInput("No directory to sort".into()))?;
    let mut entries = entries;
    let mut start = 0;
    while start < entries.len() {
        context.check()?;
        let end = (start + 1024).min(entries.len());
        let mut indices = Vec::new();
        let mut targets = Vec::new();
        for (index, entry) in entries.iter().enumerate().take(end).skip(start) {
            if (field == SortField::Allocated && entry.allocated.is_some())
                || (field == SortField::Size && entry.size.is_some())
                || (field == SortField::Modified && entry.modified.is_some())
            {
                continue;
            }
            targets.push(
                entry
                    .resolve_uri(&uri)
                    .map_err(|error| VfsError::InvalidInput(error.to_string()))?,
            );
            indices.push(index);
        }
        if targets.is_empty() {
            start = end;
            continue;
        }
        // PERF: row/ownership_100k. Detach shared rows only when a batch needs writes.
        if Arc::get_mut(&mut entries).is_none() {
            entries = tokio::task::spawn_blocking(move || {
                Arc::make_mut(&mut entries);
                entries
            })
            .await
            .map_err(|error| VfsError::InvalidInput(error.to_string()))?;
            context.check()?;
        }
        let metadata = statx_batch(
            Arc::new(LocalBackend),
            targets,
            Follow::NoFollow,
            StatSync::Cached,
            context.child(),
            std::num::NonZeroUsize::new(8)
                .ok_or_else(|| VfsError::InvalidInput("invalid metadata concurrency".into()))?,
        )
        .await?;
        let rows = Arc::make_mut(&mut entries);
        for (index, metadata) in indices.into_iter().zip(metadata) {
            // A vanished or inaccessible sibling has an unknown sort key.
            // Whole-request cancellation and deadline errors propagate above.
            let Ok(metadata) = metadata else { continue };
            let entry = rows
                .get_mut(index)
                .ok_or_else(|| VfsError::InvalidInput("invalid sort slot".into()))?;
            entry.allocated = metadata.blocks.and_then(|n| n.checked_mul(512));
            entry.size = metadata.size;
            entry.modified = metadata.mtime;
        }
        start = end;
    }
    context.check()?;
    Ok(entries)
}

// A reusable address must never substitute bytes or put control characters into a
// single-line editor. Human-readable UTF-8 paths stay paths; other paths use URI escapes.

#[cfg(test)]
mod tests {
    use super::*;
    mod mime_worker {
        use super::super::*;
        use std::os::unix::{ffi::OsStrExt, fs::MetadataExt};

        #[test]
        fn compact_index_preserves_encoded_paths_and_distinct_observations()
        -> Result<(), Box<dyn std::error::Error>> {
            let uri = Uri::from_absolute_bytes(b"/sample")?;
            let context = OpContext::new(hics_fm_core::DirGeneration(1));
            let mut rows = Vec::new();
            for name in [b"one".as_slice(), b"two", b"three", b"four"] {
                rows.push(DirEntry::new(
                    hics_fm_core::EntryId(1),
                    EntryName::new(name.to_vec())?,
                    EntryKind::Directory,
                ));
            }
            rows[2].size = Some(42);
            rows[3].kind = EntryKind::Symlink;
            let mut data = MimeIndex::default();
            data.extend(collect_mimes(&uri, &rows, &context)?);
            let first = data.get("file:///sample/one").ok_or("missing first")?;
            assert!(
                Arc::ptr_eq(first, data.get("file:///sample/two").ok_or("missing second")?),
                "equal observations not shared"
            );
            assert_ne!(
                first.fingerprint,
                data.get("file:///sample/three").ok_or("missing third")?.fingerprint
            );
            assert_ne!(
                first.description.mime,
                data.get("file:///sample/four").ok_or("missing fourth")?.description.mime
            );
            let mut cache = MimeIndex::default();
            let paths = [
                "name",
                "/name",
                "file:///dir/%FF",
                "file:///dir/%25FF",
                "file:///other/%FF",
                "file:///dir/",
            ];
            for path in paths {
                cache.insert(path, Arc::clone(first));
            }
            cache.extend(data);
            let mut later = MimeIndex::default();
            let updated = Arc::clone(cache.get("file:///sample/three").ok_or("missing third")?);
            later.insert("file:///sample/one", Arc::clone(&updated));
            later.insert("file:///sample/five", Arc::clone(&updated));
            cache.extend(later);
            for leaf in ["one", "three", "five"] {
                let row = cache.get(&format!("file:///sample/{leaf}")).ok_or("lost row")?;
                assert!(
                    Arc::ptr_eq(row, &updated),
                    "The cache must retain the updated row instance for {leaf}"
                );
            }
            assert_eq!(cache.values().count(), 11);
            for path in paths {
                assert!(cache.get(path).is_some(), "lost encoded path {path}");
            }
            assert!(cache.get("file:///dir/FF").is_none(), "unexpected alias");
            Ok(())
        }

        #[test]
        fn directory_has_no_size_and_a_regular_file_keeps_its_measured_size()
        -> Result<(), Box<dyn std::error::Error>> {
            let uri = Uri::from_absolute_bytes(b"/sample")?;
            let mimes = Arc::new(MimeRows::default());
            let mut folder = DirEntry::new(
                hics_fm_core::EntryId(1),
                EntryName::new(b"folder".to_vec())?,
                EntryKind::Directory,
            );
            folder.size = Some(12345);
            let folder = make_row(&uri, &folder, &mimes)?;
            assert_eq!(folder.size, -1, "a directory must show no size before its measurement");
            let mut file = DirEntry::new(
                hics_fm_core::EntryId(2),
                EntryName::new(b"file".to_vec())?,
                EntryKind::File,
            );
            file.size = Some(42);
            let file = make_row(&uri, &file, &mimes)?;
            assert_eq!(file.size, 42, "a regular file must retain the statx size");
            Ok(())
        }

        #[test]
        fn fixed_kind_precedes_filename_even_without_a_readable_target()
        -> Result<(), Box<dyn std::error::Error>> {
            let parent = Uri::from_absolute_bytes(b"/absent")?;
            for (kind, mime) in [
                (EntryKind::Directory, "inode/directory"),
                (EntryKind::Symlink, "inode/symlink"),
                (EntryKind::File, "application/x-zerosize"),
            ] {
                let mut entry = DirEntry::new(
                    hics_fm_core::EntryId(1),
                    EntryName::new(b"library.so".to_vec())?,
                    kind,
                );
                entry.size = Some(0);
                assert_eq!(
                    sniff_entry(&parent, &entry, &OpContext::new(hics_fm_core::DirGeneration(1)))?,
                    mime,
                    "kind {kind:?}"
                );
            }
            Ok(())
        }

        #[test]
        fn explicit_detection_resolves_tied_suffix_without_changing_listing()
        -> Result<(), Box<dyn std::error::Error>> {
            let root = tempfile::tempdir()?;
            let uri = Uri::from_absolute_bytes(root.path().as_os_str().as_bytes())?;
            let ctx = OpContext::new(hics_fm_core::DirGeneration(1));
            let path = root.path().join("document.pub");
            std::fs::write(&path, b"ssh-rsa fixture")?;
            let entry = snapshot(&path)?;
            let listed = detect_entry(&uri, &entry, &ctx, false)?;
            assert_eq!(Some(listed), hics_fm_backend_local::mime_by_name("document.pub"));
            assert_eq!(sniff_entry(&uri, &entry, &ctx)?, "text/x-ssh-public-key");
            Ok(())
        }

        #[test]
        fn mime_observations_share_descriptions_but_not_identities()
        -> Result<(), Box<dyn std::error::Error>> {
            let root = tempfile::tempdir()?;
            let uri = Uri::from_absolute_bytes(root.path().as_os_str().as_bytes())?;
            let ctx = OpContext::new(hics_fm_core::DirGeneration(1));
            let mut files = Vec::new();
            for name in ["first.txt", "second.txt", "third.png"] {
                let path = root.path().join(name);
                std::fs::write(&path, "payload")?;
                files.push(snapshot(&path)?);
            }
            let data = collect_mimes(&uri, &files, &ctx)?;
            {
                let mut rows = data.values();
                let a = rows.next().ok_or("first")?;
                let b = rows.next().ok_or("second")?;
                let c = rows.next().ok_or("third")?;
                assert!(Arc::ptr_eq(&a.description, &b.description), "duplicate MIME payload");
                assert!(!Arc::ptr_eq(&a.description, &c.description), "mixed MIME types");
                assert_ne!(a.fingerprint, b.fingerprint);
                let fresh = collect_mimes(&uri, &files, &ctx)?;
                assert!(
                    !Arc::ptr_eq(
                        &a.description,
                        &fresh.values().next().ok_or("refresh")?.description
                    ),
                    "stale snapshot"
                );
            }
            let cache = MimeRows::new(data);
            let original = files.first().ok_or("entry")?;
            assert_eq!(cached_mime(&uri, original, &cache).as_deref(), Some("text/plain"));
            for field in 0..4 {
                let mut altered = original.clone();
                match field {
                    0 => altered.kind = EntryKind::Directory,
                    1 => altered.local_identity = None,
                    2 => altered.size = None,
                    _ => altered.modified = None,
                }
                assert_eq!(cached_mime(&uri, &altered, &cache), None);
            }
            Ok(())
        }

        #[tokio::test(flavor = "current_thread")]
        async fn portable_group_projection_and_refresh() -> Result<(), Box<dyn std::error::Error>> {
            use rustix::fs::{XattrFlags, setxattr};
            let root = tempfile::tempdir()?;
            let uri = Uri::from_absolute_bytes(root.path().as_os_str().as_bytes())?;
            let cache = Arc::new(MimeRows::default());
            let load = |group| {
                crate::model::collect(
                    &uri,
                    OpContext::new(hics_fm_core::DirGeneration(1)),
                    EntrySort { group, ..EntrySort::default() },
                    true,
                    cache.clone(),
                )
            };
            for (name, value) in [("b", "Zoo,Work"), ("a", "work"), ("c", ""), ("d", "Zebra")] {
                let path = root.path().join(name);
                std::fs::write(&path, b"plain text\n")?;
                if !value.is_empty() {
                    setxattr(&path, "user.xdg.tags", value.as_bytes(), XattrFlags::CREATE)?;
                }
            }
            let rows = load(8).await?;
            assert_eq!(
                rows.iter().map(|e| e.name.as_bytes()).collect::<Vec<_>>(),
                [b"c", b"a", b"b", b"d"]
            );
            let sort = EntrySort { group: 8, ..EntrySort::default() };
            let summary = |i| -> Result<serde_json::Value, Box<dyn std::error::Error>> {
                Ok(serde_json::from_str(
                    &sort.summary(&rows, &[0, 1, 2, 3], i).ok_or("no summary")?,
                )?)
            };
            assert_eq!(summary(0)?["kind"], "untagged");
            assert_eq!(summary(1)?["label"], "work");
            assert_eq!(summary(2)?["count"], 2);
            let path = root.path().join("b");
            let stale = snapshot(&path)?;
            std::fs::rename(&path, root.path().join("old"))?;
            std::fs::write(&path, b"replacement\n")?;
            assert_eq!(first_tag(&uri, &stale), None);
            setxattr(&path, "user.xdg.tags", b"Alpha", XattrFlags::CREATE)?;
            let updated = load(8).await?;
            assert_eq!(updated[1].group_key.as_deref(), Some("alpha"));
            assert_eq!(load(9).await?[0].group_key.as_deref(), Some("text/plain"));
            assert_eq!(load(0).await?[0].group_key, None);
            Ok(())
        }

        fn snapshot(path: &std::path::Path) -> Result<DirEntry, Box<dyn std::error::Error>> {
            let file = std::fs::File::open(path)?;
            let metadata = file.metadata()?;
            let mut entry = DirEntry::new(
                hics_fm_core::EntryId(1),
                EntryName::new(path.file_name().ok_or("name")?.as_bytes().to_vec())?,
                EntryKind::File,
            );
            entry.local_identity = observed_identity(&file);
            entry.size = Some(metadata.len());
            entry.modified = Some(hics_fm_vfs::Timestamp {
                sec: metadata.mtime(),
                nsec: u32::try_from(metadata.mtime_nsec())?,
            });
            Ok(entry)
        }

        #[tokio::test(flavor = "current_thread")]
        async fn actual_collection_sniffs_extensionless_content_only_on_worker()
        -> Result<(), Box<dyn std::error::Error>> {
            let root = tempfile::tempdir()?;
            let path = root.path().join("extensionless-mime-fixture");
            std::fs::write(&path, b"ordinary UTF-8 text\n")?;
            let uri = Uri::from_absolute_bytes(root.path().as_os_str().as_bytes())?;
            let cache = Arc::new(MimeRows::default());
            let entries = crate::model::collect(
                &uri,
                OpContext::new(hics_fm_core::DirGeneration(1)),
                EntrySort::default(),
                false,
                Arc::clone(&cache),
            )
            .await?;
            {
                let data = cache.read().unwrap_or_else(std::sync::PoisonError::into_inner);
                let observation = data.values().next().ok_or("missing worker MIME")?;
                assert_ne!(
                    observation.origin,
                    std::thread::current().id(),
                    "collection must not sniff on caller/UI executor"
                );
                assert_eq!(observation.description.mime, "text/plain");
            }
            assert_eq!(make_row(&uri, entries.first().ok_or("entry")?, &cache)?.mime, "text/plain");
            // Same inode/size/mtime must not make an old content type permanent.
            let before = std::fs::metadata(&path)?;
            std::fs::write(&path, vec![0u8; usize::try_from(before.len())?])?;
            std::fs::File::open(&path)?.set_modified(before.modified()?)?;
            let refreshed = crate::model::collect(
                &uri,
                OpContext::new(hics_fm_core::DirGeneration(2)),
                EntrySort::default(),
                true,
                Arc::clone(&cache),
            )
            .await?;
            assert_eq!(
                make_row(&uri, refreshed.first().ok_or("refreshed entry")?, &cache)?.mime,
                "application/octet-stream"
            );
            Ok(())
        }

        #[tokio::test(start_paused = true)]
        async fn cached_file_replaced_by_fifo_cannot_block_projection_or_sniff()
        -> Result<(), Box<dyn std::error::Error>> {
            let tmp = tempfile::tempdir()?;
            if hics_fm_test_fs::supervisor::isolated_case(
                "row::tests::mime_worker::cached_file_replaced_by_fifo_cannot_block_projection_or_sniff",
                std::time::Duration::from_secs(3),
                tmp.path(),
            )? {
                return Ok(());
            }
            let root = tempfile::tempdir()?;
            let path = root.path().join("extensionless-mime-fixture");
            std::fs::write(&path, b"plain content\n")?;
            let entry = snapshot(&path)?;
            let uri = Uri::from_absolute_bytes(root.path().as_os_str().as_bytes())?;
            let context = OpContext::new(hics_fm_core::DirGeneration(1));
            let cache = MimeRows::new(collect_mimes(&uri, std::slice::from_ref(&entry), &context)?);
            let captured_description = make_row(&uri, &entry, &cache)?.type_description;
            std::fs::remove_file(&path)?;
            let raw = std::ffi::CString::new(path.as_os_str().as_bytes())?;
            // SAFETY: a valid NUL-terminated private fixture path; no writer ever opens it.
            rustix::fs::mkfifoat(
                rustix::fs::CWD,
                raw.as_c_str(),
                rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
            )?;
            assert_eq!(
                make_row(&uri, &entry, &cache)?.mime,
                "text/plain",
                "projection uses captured MIME without opening the replaced path"
            );
            assert_eq!(make_row(&uri, &entry, &cache)?.type_description, captured_description);
            assert_eq!(
                sniff_entry(&uri, &entry, &context)?,
                "application/octet-stream",
                "stale regular-file observation cannot authorize FIFO content read"
            );
            assert_ne!(hics_fm_backend_local::mime_for_path(&path), "text/plain");
            Ok(())
        }

        #[test]
        fn replaced_regular_identity_and_cancelled_context_are_rejected()
        -> Result<(), Box<dyn std::error::Error>> {
            let root = tempfile::tempdir()?;
            let path = root.path().join("extensionless-mime-fixture");
            std::fs::write(&path, b"original")?;
            let entry = snapshot(&path)?;
            let uri = Uri::from_absolute_bytes(root.path().as_os_str().as_bytes())?;
            std::fs::rename(&path, root.path().join("kept-inode"))?;
            std::fs::write(&path, b"new textual bytes")?;
            let context = OpContext::new(hics_fm_core::DirGeneration(1));
            assert_eq!(sniff_entry(&uri, &entry, &context)?, "application/octet-stream");
            context.cancellation.cancel();
            let outcome = collect_mimes(&uri, &[entry], &context);
            assert!(
                matches!(outcome, Err(VfsError::Cancelled)),
                "cancelled MIME collection for {uri:?} returned {outcome:?}"
            );
            Ok(())
        }
    }

    #[test]
    fn theme_resolves_generic_icons_without_losing_specializations() {
        assert_eq!(
            themed_symbol("application/x-private-image", "image-x-generic"),
            hics_fm_core::symbol_for("image/png", false)
        );
        assert_eq!(
            themed_symbol("application/pdf", "image-x-generic"),
            hics_fm_core::symbol_for("application/pdf", false)
        );
        assert_eq!(themed_symbol("application/x-fixture", ""), "draft");
    }
}
