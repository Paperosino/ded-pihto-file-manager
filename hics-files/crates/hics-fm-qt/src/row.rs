//! Turning a directory entry into a row of the Qt model (REQ-I18N-025, REQ-META-025/027).
//!
//! A row is where the platform meets the data: a name becomes an isolated single-line
//! string, a MIME type is looked up from the shared database, an icon follows the type. It
//! lives apart from the folder model because none of it touches the model's state, and
//! because the model source had grown past the size the engineering guidelines call a
//! review defect.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{EntryName, EntrySort, SortEntry, SortField, Uri};
use hics_fm_vfs::{DirEntry, EntryKind, Follow, OpContext, StatSync, VfsError, stat_batch};
use std::sync::Arc;

use crate::model::qobject;

/// A child URI from a parent and an entry name.
fn child_uri(uri: &Uri, name: &EntryName) -> Result<Uri, hics_fm_core::UriError> {
    let mut path = uri.local_bytes().to_vec();
    if !path.ends_with(b"/") {
        path.push(b'/');
    }
    path.extend_from_slice(name.as_bytes());
    Uri::from_absolute_bytes(&path)
}

pub(crate) fn make_row(
    uri: &Uri,
    entry: &DirEntry,
) -> Result<qobject::UiRow, hics_fm_core::UriError> {
    // REQ-I18N-025: a displayed name is isolated (FSI…PDI) so its digits cannot jump
    // against a right-to-left layout. The `uri` stays raw: it is the identity used for
    // every operation, and isolation characters must never reach it (REQ-I18N-028).
    let display = entry.name.display_one_line();
    // REQ-META-026: the name answers for the common case; only a file without a name-based
    // type is opened and read, and only its first eight kilobytes.
    let mime = hics_fm_core::mime_by_name(&display).unwrap_or_else(|| {
        if entry.kind != EntryKind::File {
            return String::new();
        }
        let mut bytes = uri.local_bytes().to_vec();
        if !bytes.ends_with(b"/") {
            bytes.push(b'/');
        }
        bytes.extend_from_slice(entry.name.as_bytes());
        use std::os::unix::ffi::OsStringExt;
        let path = std::path::PathBuf::from(std::ffi::OsString::from_vec(bytes));
        hics_fm_core::mime_for_path(&path)
    });
    Ok(qobject::UiRow {
        name: hics_fm_core::isolate_name(&display),
        uri: child_uri(uri, &entry.name)?.to_string(),
        directory: entry.kind == EntryKind::Directory,
        id: entry.id.0,
        // A directory has no meaningful size of its own; -1 lets the view show a dash
        // instead of a misleading zero.
        size: match (entry.size, entry.kind) {
            (Some(size), EntryKind::File) => i64::try_from(size).unwrap_or(-1),
            _ => -1,
        },
        modified: entry.modified.map_or(0, |time| time.sec),
        name_hex: hics_fm_core::malformed_name(entry.name.as_bytes())
            .map(|malformed| malformed.hex)
            .unwrap_or_default(),
        // REQ-META-025: the type comes from the shared database by name, with no syscall.
        mime: mime.clone(),
        // REQ-META-027: the icon follows the type, so an image never shows a document glyph.
        icon: match entry.kind {
            EntryKind::Directory => "folder",
            EntryKind::Symlink => "link",
            EntryKind::Special => "settings_input_component",
            _ => hics_fm_core::symbol_for(&mime, false),
        }
        .to_owned(),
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
        _ => None,
    }
}
pub(crate) fn compare_entries(
    sort: EntrySort,
    left: &DirEntry,
    right: &DirEntry,
) -> std::cmp::Ordering {
    fn key(entry: &DirEntry) -> SortEntry<'_> {
        SortEntry {
            name: entry.name.as_bytes(),
            directory: entry.kind == EntryKind::Directory,
            size: entry.size,
            modified: entry.modified.map(|time| (time.sec, time.nsec)),
            id: entry.id,
        }
    }
    sort.compare(key(left), key(right))
}
pub(crate) fn sort_indices(entries: &[DirEntry], visible: &mut [usize], sort: EntrySort) {
    visible.sort_by(|a, b| compare_entries(sort, &entries[*a], &entries[*b]));
}
pub(crate) async fn enrich_sort_metadata(
    entries: Arc<Vec<DirEntry>>,
    uri: Option<Uri>,
    field: SortField,
    context: OpContext,
) -> Result<Arc<Vec<DirEntry>>, VfsError> {
    if field == SortField::Name {
        return Ok(entries);
    }
    let uri = uri.ok_or_else(|| VfsError::InvalidInput("No directory to sort".into()))?;
    let mut entries = tokio::task::spawn_blocking(move || entries.as_ref().clone())
        .await
        .map_err(|error| VfsError::InvalidInput(error.to_string()))?;
    let mut start = 0;
    while start < entries.len() {
        context.check()?;
        let end = (start + 1024).min(entries.len());
        let mut indices = Vec::new();
        let mut targets = Vec::new();
        for (index, entry) in entries.iter().enumerate().take(end).skip(start) {
            if (field == SortField::Size && entry.size.is_some())
                || (field == SortField::Modified && entry.modified.is_some())
            {
                continue;
            }
            let mut bytes = uri.local_bytes().to_vec();
            if !bytes.ends_with(b"/") {
                bytes.push(b'/');
            }
            bytes.extend(entry.name.as_bytes());
            targets.push(
                Uri::from_absolute_bytes(&bytes)
                    .map_err(|error| VfsError::InvalidInput(error.to_string()))?,
            );
            indices.push(index);
        }
        let metadata = stat_batch(
            Arc::new(LocalBackend),
            targets,
            Follow::NoFollow,
            StatSync::Cached,
            context.child(),
            std::num::NonZeroUsize::new(8)
                .ok_or_else(|| VfsError::InvalidInput("invalid metadata concurrency".into()))?,
        )
        .await?;
        for (index, metadata) in indices.into_iter().zip(metadata) {
            entries[index].size = metadata.size;
            entries[index].modified = metadata.mtime;
        }
        start = end;
    }
    context.check()?;
    Ok(Arc::new(entries))
}

// A reusable address must never substitute bytes or put control characters into a
// single-line editor. Human-readable UTF-8 paths stay paths; other paths use URI escapes.
