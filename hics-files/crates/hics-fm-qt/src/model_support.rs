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
use hics_fm_core::{EntryId, Uri};
use hics_fm_vfs::DirEntry;
use std::collections::BTreeMap;

/// A cache/navigation key, not a filesystem canonicalization or symlink resolution.
pub(crate) fn canonical_location_uri(text: &str) -> Result<Uri, hics_fm_core::UriError> {
    let parsed = if text.starts_with("file://") {
        Uri::parse(text)?
    } else {
        Uri::from_absolute_bytes(text.as_bytes())?
    };
    let mut bytes = parsed.local_bytes();
    if bytes.split(|b| *b == b'/').any(|part| part == b"." || part == b"..") {
        return Err(hics_fm_core::UriError::Invalid);
    }
    while bytes.len() > 1 && bytes.ends_with(b"/") {
        bytes = &bytes[..bytes.len() - 1];
    }
    Uri::from_absolute_bytes(bytes)
}

/// Visible row ids whose restored source identity still matches the entry on disk.
pub(crate) fn matching_visible_source_ids(
    parent: &Uri,
    entries: &[DirEntry],
    visible: &[usize],
    sources: &[crate::copy_sources::Source],
) -> Vec<EntryId> {
    let expected: BTreeMap<_, _> = sources
        .iter()
        .filter_map(|source| source.expected.map(|identity| (source.uri.as_str(), identity)))
        .collect();
    visible
        .iter()
        .filter_map(|index| {
            let entry = entries.get(*index)?;
            let actual = entry.local_identity?;
            let uri = super::child_uri(parent, &entry.name).ok()?;
            expected.get(uri.as_str()).filter(|id| id.matches_observation(actual)).map(|_| entry.id)
        })
        .collect()
}

/// Whether this module is the one linked into the binary.
///
/// A `#[path]` module that nothing references is not compiled, and a silent
/// "0 tests from this file" is exactly the failure mode REQ-TEST-009 forbids. The test in
/// `model.rs` calls this so the link is asserted rather than assumed.
pub(crate) const fn model_support_linked() -> bool {
    true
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
        let mut sources = entries
            .iter()
            .map(|entry| {
                Ok(crate::copy_sources::Source {
                    uri: super::super::child_uri(&parent, &entry.name)?,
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
    fn the_module_is_linked() {
        assert!(model_support_linked(), "model_support must be compiled into the crate");
    }
}
