//! tree rename helpers module for model.
use super::*;
// A Tree rename carries one frozen identity and splits raw bytes, never display text.
pub(super) fn tree_rename_source(
    snapshot: &str,
) -> Option<(Uri, hics_fm_vfs::LocalIdentity, Uri, EntryName)> {
    let mut sources = strict_tree_sources(snapshot).ok()?;
    if sources.len() != 1 {
        return None;
    }
    let source = sources.pop()?;
    let identity = source.expected?;
    let bytes = source.uri.local_bytes();
    let at = bytes.iter().rposition(|byte| *byte == b'/')?;
    let parent = Uri::from_absolute_bytes(if at == 0 { b"/" } else { bytes.get(..at)? }).ok()?;
    let name = EntryName::new(bytes.get(at + 1..)?.to_vec()).ok()?;
    Some((source.uri, identity, parent, name))
}
// Listing generations do not grant mutation authority: the engine checks the frozen
// identity. They only gate migration of projection state after completion.
pub(super) fn rename_scope_matches(target: &RenameTarget, uri: Option<&Uri>) -> bool {
    match &target.tree_scope {
        Some(root) => uri == Some(root),
        None => uri == Some(&target.parent),
    }
}
pub(super) fn remap_tree_uri(uri: &Uri, from: &Uri, to: &Uri) -> Option<Uri> {
    let raw = uri.local_bytes();
    let prefix = from.local_bytes();
    if raw == prefix || (raw.starts_with(prefix) && raw.get(prefix.len()) == Some(&b'/')) {
        let mut mapped = to.local_bytes().to_vec();
        mapped.extend_from_slice(raw.get(prefix.len()..)?);
        Uri::from_absolute_bytes(&mapped).ok()
    } else {
        Some(uri.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn identity() -> hics_fm_vfs::LocalIdentity {
        hics_fm_vfs::LocalIdentity {
            device_major: 1,
            device_minor: 2,
            inode: 3,
            mount_id: None,
            birth: None,
        }
    }
    #[test]
    fn frozen_single_source_uses_raw_leaf_and_actual_parent()
    -> Result<(), Box<dyn std::error::Error>> {
        let uri = Uri::from_absolute_bytes(b"/root/nested/raw-\xff\n")?;
        let source = crate::copy_sources::Source { uri: uri.clone(), expected: Some(identity()) };
        let encoded = crate::copy_sources::encode(std::slice::from_ref(&source))?;
        let (decoded, expected, parent, name) = tree_rename_source(&encoded).ok_or("source")?;
        assert_eq!(decoded, uri);
        assert_eq!(expected, identity());
        assert_eq!(parent.local_bytes(), b"/root/nested");
        assert_eq!(name.as_bytes(), b"raw-\xff\n");
        assert!(name.needs_escaped_edit(), "raw tree name offered for lossy editing: {name:?}");
        assert_eq!(EntryName::from_escaped_text(name.edit_text().as_ref())?, name);
        assert!(
            tree_rename_source(&crate::copy_sources::encode(&[source.clone(), source.clone()])?)
                .is_none(),
            "duplicate source accepted for single-row rename"
        );
        assert!(
            tree_rename_source(&crate::copy_sources::encode(&[crate::copy_sources::Source {
                expected: None,
                ..source
            }])?)
            .is_none(),
            "rename accepted a source without an identity"
        );
        Ok(())
    }
    #[test]
    fn tree_scope_is_separate_from_destination_parent() -> Result<(), Box<dyn std::error::Error>> {
        let root = Uri::parse("file:///root")?;
        let parent = Uri::parse("file:///root/nested")?;
        let source = Uri::parse("file:///root/nested/old")?;
        let mut target = RenameTarget {
            id: EntryId(1),
            identity: Some(identity()),
            tree_scope: Some(root.clone()),
            selection_rename: None,
            selection_owner: None,
            subtree: false,
            parent: parent.clone(),
            source,
            name: EntryName::new(b"old".to_vec())?,
        };
        assert!(
            rename_scope_matches(&target, Some(&root)),
            "tree root lost rename scope for {root:?}"
        );
        assert!(
            !rename_scope_matches(&target, Some(&parent)),
            "parent incorrectly owned a tree-root edit"
        );
        let other_root = Uri::parse("file:///other-root")?;
        assert!(
            !rename_scope_matches(&target, Some(&other_root)),
            "unrelated tree inherited a rename draft"
        );
        target.tree_scope = None;
        assert!(
            rename_scope_matches(&target, Some(&parent)),
            "parent scope did not recover for {parent:?}"
        );
        Ok(())
    }
    #[test]
    fn expansion_remap_has_component_boundaries_and_raw_bytes()
    -> Result<(), Box<dyn std::error::Error>> {
        let from = Uri::from_absolute_bytes(b"/root/old-\xff")?;
        let to = Uri::from_absolute_bytes(b"/root/new-\n")?;
        let child = Uri::from_absolute_bytes(b"/root/old-\xff/child")?;
        assert_eq!(
            remap_tree_uri(&child, &from, &to).ok_or("mapped")?.local_bytes(),
            b"/root/new-\n/child"
        );
        let sibling = Uri::from_absolute_bytes(b"/root/old-\xff-other")?;
        assert_eq!(remap_tree_uri(&sibling, &from, &to), Some(sibling));
        Ok(())
    }
}
