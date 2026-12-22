//! Actual filesystem destination containment observations and precondition failures.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{Follow, LocalIdentity, OpContext, StatSync, VfsBackend, VfsError};
use std::{
    os::unix::{ffi::OsStrExt, fs::symlink},
    path::Path,
};
fn uri(path: &Path) -> Result<Uri, Box<dyn std::error::Error>> {
    Ok(Uri::from_absolute_bytes(path.as_os_str().as_bytes())?)
}
fn context() -> OpContext {
    OpContext::new(DirGeneration(1))
}
async fn id(path: &Path) -> Result<LocalIdentity, Box<dyn std::error::Error>> {
    Ok(LocalBackend
        .stat(&uri(path)?, Follow::Follow, StatSync::Refresh, context())
        .await?
        .local_identity
        .ok_or("directory identity unavailable")?)
}
#[tokio::test]
async fn rejects_self_descendants_and_symlink_aliases_without_mutation()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let child = source.join("nested");
    let sibling = root.path().join("source-other");
    let alias = root.path().join("alias");
    std::fs::create_dir_all(&child)?;
    std::fs::create_dir(&sibling)?;
    symlink(&child, &alias)?;
    let source_id = id(&source).await?;
    for path in [&source, &child, &alias] {
        assert!(
            matches!(
                LocalBackend
                    .check_tree_destination(
                        &uri(path)?,
                        id(path).await?,
                        vec![source_id],
                        context()
                    )
                    .await,
                Err(VfsError::DestinationInsideSource { .. })
            ),
            "self or descendant accepted as tree destination: {path:?}"
        );
    }
    LocalBackend
        .check_tree_destination(&uri(&sibling)?, id(&sibling).await?, vec![source_id], context())
        .await?;
    // A captured descendant supplied independently still rejects aliases to that subtree.
    assert!(
        LocalBackend
            .check_tree_destination(
                &uri(&alias)?,
                id(&alias).await?,
                vec![id(&child).await?],
                context()
            )
            .await
            .is_err(),
        "aliased descendant accepted as target: {alias:?}"
    );
    assert!(
        std::fs::read_dir(&child)?.next().is_none(),
        "tree admission populated child {child:?}"
    );
    assert!(
        std::fs::read_dir(&sibling)?.next().is_none(),
        "tree admission populated sibling {sibling:?}"
    );
    Ok(())
}
#[tokio::test]
async fn rejects_replaced_parent_invalid_budget_and_cancel()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let target = root.path().join("target");
    std::fs::create_dir(&source)?;
    std::fs::create_dir(&target)?;
    let source_id = id(&source).await?;
    let before = id(&target).await?;
    std::fs::rename(&target, root.path().join("retained"))?;
    std::fs::create_dir(&target)?;
    assert!(
        matches!(
            LocalBackend
                .check_tree_destination(&uri(&target)?, before, vec![source_id], context())
                .await,
            Err(VfsError::DestinationChanged { .. })
        ),
        "replaced parent was not rejected at {target:?}"
    );
    assert!(
        matches!(
            LocalBackend
                .check_tree_destination(&uri(&target)?, id(&target).await?, vec![], context())
                .await,
            Err(VfsError::InvalidInput(_))
        ),
        "missing source identities accepted for {target:?}"
    );
    let cancelled = context();
    cancelled.cancellation.cancel();
    assert!(
        matches!(
            LocalBackend
                .check_tree_destination(
                    &uri(&target)?,
                    id(&target).await?,
                    vec![source_id],
                    cancelled
                )
                .await,
            Err(VfsError::Cancelled)
        ),
        "cancelled ancestry check did not stop for {target:?}"
    );
    assert_eq!(id(&source).await?, source_id);
    assert_eq!(std::fs::read_dir(root.path())?.count(), 3);
    Ok(())
}

#[tokio::test]
async fn move_into_aliased_descendant_refused_before_rename()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("tree");
    let child = source.join("child");
    std::fs::create_dir_all(&child)?;
    let alias = dir.path().join("alias");
    symlink(&child, &alias)?;
    for destination in [alias.join("new"), child.join("new"), source.join("new")] {
        let result = LocalBackend.move_entry(&uri(&source)?, &uri(&destination)?, context()).await;
        assert!(
            matches!(result, Err(VfsError::DestinationInsideSource { .. })),
            "missing typed refusal for {destination:?}: {:?}",
            result.err()
        );
        assert!(
            child.is_dir() && !destination.exists(),
            "mutation despite containment error for {destination:?}"
        );
    }
    let sibling = dir.path().join("tree-sibling");
    let receipt = LocalBackend.move_entry(&uri(&source)?, &uri(&sibling)?, context()).await?;
    assert_eq!(receipt.target, sibling);
    assert!(sibling.join("child").is_dir(), "lexical prefix incorrectly rejected");
    Ok(())
}
