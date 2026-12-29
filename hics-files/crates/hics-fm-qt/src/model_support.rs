//! Location keys, child URIs and source identity checks used by the folder model.
//!
//! These are pure functions of a URI and a directory entry: no Qt object, no runtime and
//! no filesystem access. They lived at the bottom of `model.rs` next to the CXX-Qt bridge,
//! which pushed that file past REQ-ENG-008's 1 500-line review defect. Their tests never
//! needed a `FolderModel`, so the module boundary costs nothing and is visible here.
//!
//! The three functions the model still calls (`child_uri`, `entry_source_snapshot`,
//! `location_text`) stay in `model.rs`: `child_uri` is the shared child-URI rule the
//! restore path already depends on there, and moving it would have touched every call
//! site in the same change as the bridge.
use hics_fm_core::{EntryId, Uri, UriError, UriScheme};
use hics_fm_vfs::DirEntry;
use std::collections::BTreeMap;

/// Local-only consumers must reject archive URIs instead of treating the
/// empty `local_bytes()` projection as a path. The Uri contract itself keeps
/// archive addresses for the VFS registry; this guard belongs to local callers.
pub(crate) fn local_uri_bytes(uri: &Uri) -> Result<&[u8], UriError> {
    if uri.scheme() != UriScheme::File {
        return Err(UriError::NotLocal);
    }
    uri.try_local_bytes().ok_or(UriError::NotLocal)
}

/// A cache/navigation key, not a filesystem canonicalization or symlink resolution.
pub(crate) fn canonical_location_uri(text: &str) -> Result<Uri, hics_fm_core::UriError> {
    if text.starts_with("search://") {
        return Uri::parse(text);
    }
    let parsed = if text.starts_with("file://") {
        Uri::parse(text)?
    } else {
        Uri::from_absolute_bytes(text.as_bytes())?
    };
    let mut bytes = local_uri_bytes(&parsed)?;
    if bytes.split(|b| *b == b'/').any(|part| part == b"." || part == b"..") {
        return Err(hics_fm_core::UriError::Invalid);
    }
    while let [rest @ .., b'/'] = bytes {
        if rest.is_empty() {
            break;
        }
        bytes = rest;
    }
    Uri::from_absolute_bytes(bytes)
}

/// Match requested parent-relative URIs to visible rows. Archive members have no
/// local path projection, so compare the resolved entry URI instead.
pub(crate) fn desktop_row_indices(
    parent: &Uri,
    entries: &[DirEntry],
    visible: &[usize],
    paths: &[String],
) -> Vec<i32> {
    let mut wanted: std::collections::HashMap<String, usize> = paths
        .iter()
        .enumerate()
        .filter_map(|(index, path)| {
            Uri::parse(path).ok().map(|uri| (uri.as_str().to_owned(), index))
        })
        .collect();
    let mut rows = vec![-1; paths.len()];
    for (row, index) in visible.iter().enumerate() {
        if wanted.is_empty() {
            break;
        }
        if let Some(entry) = entries.get(*index)
            && let Ok(uri) = entry.resolve_uri(parent)
            && let Some(request) = wanted.remove(uri.as_str())
            && let Some(slot) = rows.get_mut(request)
        {
            *slot = i32::try_from(row).unwrap_or(-1);
        }
    }
    rows
}

/// Visible row ids whose restored source identity still matches the entry on disk.
pub(crate) fn matching_visible_source_ids(
    parent: &Uri,
    entries: &[DirEntry],
    visible: &[usize],
    sources: &[crate::copy_sources::Source],
) -> Vec<EntryId> {
    // Restoring the cursor and first visible row uses one receipt each.
    // Reject unrelated inodes before encoding paths. Hard links still need
    // the complete URI check and virtual entries keep their backend target.
    if let [source] = sources {
        let Some(expected) = source.expected else { return Vec::new() };
        return visible
            .iter()
            .filter_map(|index| {
                let entry = entries.get(*index)?;
                if !expected.matches_observation(entry.local_identity?) {
                    return None;
                }
                (entry.resolve_uri(parent).ok()? == source.uri).then_some(entry.id)
            })
            .collect();
    }
    let expected: BTreeMap<_, _> = sources
        .iter()
        .filter_map(|source| source.expected.map(|identity| (source.uri.as_str(), identity)))
        .collect();
    visible
        .iter()
        .filter_map(|index| {
            let entry = entries.get(*index)?;
            let actual = entry.local_identity?;
            let uri = entry.resolve_uri(parent).ok()?;
            expected.get(uri.as_str()).filter(|id| id.matches_observation(actual)).map(|_| entry.id)
        })
        .collect()
}

/// The address-bar text for a folder: exact bytes when they are printable, else the URI.
pub(crate) fn location_text(uri: &Uri) -> &str {
    if uri.is_virtual() {
        return uri.as_str();
    }
    std::str::from_utf8(uri.local_bytes())
        .ok()
        .filter(|path| !hics_fm_core::needs_text_escaping(path))
        .unwrap_or(uri.as_str())
}

/// Convert a local `file://` URI to a filesystem path without losing raw bytes.
pub(super) fn local_path_of(uri: &Uri) -> Option<std::path::PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let bytes = local_uri_bytes(uri).ok()?;
    Some(std::path::PathBuf::from(std::ffi::OsString::from_vec(bytes.to_vec())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_vfs::LocalIdentity;

    #[test]
    fn canonical_locations_preserve_raw_bytes_spaces_and_reject_traversal()
    -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(canonical_location_uri("/tmp/name ///")?.as_str(), "file:///tmp/name%20");
        assert_eq!(
            canonical_location_uri("file:///raw-%ff%0a///")?.as_str(),
            "file:///raw-%FF%0A",
            "raw bytes survive the cache key, and trailing slashes collapse"
        );
        assert_eq!(
            canonical_location_uri("////")?.as_str(),
            "file:///",
            "the root stays one slash"
        );
        assert_eq!(
            canonical_location_uri("file:///a%20/")?.local_bytes(),
            b"/a ",
            "a trailing slash is not part of the key"
        );
        for invalid in [
            "",
            "relative",
            " /tmp",
            "/a/./b",
            "/a/../b",
            "file:///a/%2e%2e/b",
            "file:///a/%2E",
            "https://example.org/a", // audit: URI parser fixture, never dereferenced
            "file://host/a",
        ] {
            assert!(
                canonical_location_uri(invalid).is_err(),
                "accepted a navigation key that is not local or traverses: {invalid}"
            );
        }
        Ok(())
    }

    #[test]
    fn restoring_sources_requires_uri_identity_and_visibility()
    -> Result<(), Box<dyn std::error::Error>> {
        let parent = Uri::from_absolute_bytes(b"/root")?;
        let identity = LocalIdentity {
            device_major: 8,
            device_minor: 1,
            inode: 55,
            mount_id: Some(9),
            birth: Some((100, 7)),
        };
        let mut original = DirEntry::new(
            EntryId(1),
            hics_fm_core::EntryName::new(b"raw-\xff\n".to_vec())?,
            hics_fm_vfs::EntryKind::File,
        );
        assert!(
            super::super::entry_source_snapshot(&parent, &original).is_none(),
            "an entry without a stat identity has nothing to restore"
        );
        original.local_identity = Some(identity);
        let snapshot =
            super::super::entry_source_snapshot(&parent, &original).ok_or("source snapshot")?;
        let decoded = crate::copy_sources::decode(&snapshot)?;
        assert_eq!(decoded[0].uri.local_bytes(), b"/root/raw-\xff\n");
        assert_eq!(decoded[0].expected, Some(identity), "the snapshot keeps the exact identity");
        let mut replaced = DirEntry::new(
            EntryId(2),
            hics_fm_core::EntryName::new(b"replaced".to_vec())?,
            hics_fm_vfs::EntryKind::File,
        );
        replaced.local_identity = Some(LocalIdentity { inode: 99, ..identity });
        let mut hidden = DirEntry::new(
            EntryId(3),
            hics_fm_core::EntryName::new(b"filtered-out".to_vec())?,
            hics_fm_vfs::EntryKind::File,
        );
        hidden.local_identity = Some(identity);
        let mut unknown = DirEntry::new(
            EntryId(4),
            hics_fm_core::EntryName::new(b"no-stat".to_vec())?,
            hics_fm_vfs::EntryKind::File,
        );
        unknown.local_identity = None;
        let entries = vec![original, replaced, hidden, unknown];
        assert_eq!(
            matching_visible_source_ids(&parent, &entries, &[2, 1, 0, 3], &decoded),
            vec![EntryId(1)],
            "a hard link with the same identity cannot take the cursor"
        );
        assert!(
            matching_visible_source_ids(&parent, &entries, &[2, 1, 3], &decoded).is_empty(),
            "a filtered receipt must not select its visible alias"
        );
        let mut sources = entries
            .iter()
            .map(|entry| {
                Ok(crate::copy_sources::Source {
                    uri: entry.resolve_uri(&parent)?,
                    expected: Some(identity),
                })
            })
            .collect::<Result<Vec<_>, hics_fm_core::UriError>>()?;
        assert_eq!(
            matching_visible_source_ids(&parent, &entries, &[0, 1, 3], &sources),
            vec![EntryId(1)],
            "only the entry with the same URI and identity is restored"
        );
        sources[0].expected = None;
        assert!(
            matching_visible_source_ids(&parent, &entries, &[0, 1, 3], &sources).is_empty(),
            "a source without an identity is never restored blindly"
        );
        sources[0].expected = Some(LocalIdentity { birth: Some((101, 7)), ..identity });
        assert!(
            matching_visible_source_ids(&parent, &entries, &[0], &sources).is_empty(),
            "a changed birth time is a different object"
        );
        sources[0].expected = Some(identity);
        let another = Uri::from_absolute_bytes(b"/another-parent")?;
        assert!(
            matching_visible_source_ids(&another, &entries, &[0], &sources).is_empty(),
            "the same name under another parent is a different URI"
        );
        Ok(())
    }
    #[test]
    fn archive_members_match_by_resolved_uri() -> Result<(), Box<dyn std::error::Error>> {
        let parent = Uri::parse("archive:///tmp/a.zip!/dir")?;
        let mut entry = DirEntry::new(
            hics_fm_core::EntryId(7),
            hics_fm_core::EntryName::new(b"file.txt".to_vec())?,
            hics_fm_vfs::EntryKind::File,
        );
        let target = Uri::parse("archive:///tmp/a.zip!/dir/file.txt")?;
        entry.uri_override = Some(target.clone());
        assert_eq!(entry.resolve_uri(&parent)?.as_str(), "archive:///tmp/a.zip!/dir/file.txt");
        let rows =
            desktop_row_indices(&parent, &[entry], &[0], std::slice::from_ref(&target.to_string()));
        assert_eq!(rows, vec![0], "archive member must match its row");
        Ok(())
    }

    #[test]
    fn archive_member_mismatch_stays_unresolved() -> Result<(), Box<dyn std::error::Error>> {
        let parent = Uri::parse("archive:///tmp/a.zip!/dir")?;
        let requested = Uri::parse("archive:///tmp/a.zip!/dir/file.txt")?;
        let other_member = Uri::parse("archive:///tmp/a.zip!/dir/renamed.txt")?;
        let target = Uri::parse("archive:///tmp/a.zip!/dir/kept.txt")?;
        let mut entry = DirEntry::new(
            hics_fm_core::EntryId(8),
            hics_fm_core::EntryName::new(b"file.txt".to_vec())?,
            hics_fm_vfs::EntryKind::File,
        );
        entry.uri_override = Some(other_member);
        let mut matching = DirEntry::new(
            hics_fm_core::EntryId(9),
            hics_fm_core::EntryName::new(b"kept.txt".to_vec())?,
            hics_fm_vfs::EntryKind::File,
        );
        matching.uri_override = Some(target.clone());
        let paths = [requested.to_string(), target.to_string()];
        let rows = desktop_row_indices(&parent, &[entry, matching], &[0, 1], &paths);
        assert_eq!(
            rows,
            vec![-1, 1],
            "a resolved archive member that differs from the requested URI must stay -1, \
             while the matching member maps to its own row"
        );
        Ok(())
    }
}
