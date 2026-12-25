//! tree rename tests module (tests).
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
fn frozen_single_source_uses_raw_leaf_and_actual_parent() -> Result<(), Box<dyn std::error::Error>>
{
    let uri = Uri::from_absolute_bytes(b"/root/nested/raw-\xff\n")?;
    let source = crate::copy_sources::Source { uri: uri.clone(), expected: Some(identity()) };
    let encoded = crate::copy_sources::encode(&[source.clone()])?;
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
    assert!(rename_scope_matches(&target, Some(&root)), "tree root lost rename scope for {root:?}");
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
fn expansion_remap_has_component_boundaries_and_raw_bytes() -> Result<(), Box<dyn std::error::Error>>
{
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
