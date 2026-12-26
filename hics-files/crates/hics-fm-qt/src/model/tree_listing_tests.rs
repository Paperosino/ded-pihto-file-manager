//! tree listing tests module (tests).
use super::*;
#[tokio::test]
async fn tree_sources_distinguish_replacement_and_cancelled_listing()
-> Result<(), Box<dyn std::error::Error>> {
    use std::os::unix::ffi::OsStrExt;
    let root = tempfile::tempdir()?;
    std::fs::write(root.path().join("source"), b"before")?;
    let uri = Uri::from_absolute_bytes(root.path().as_os_str().as_bytes())?;
    let before: Vec<serde_json::Value> = serde_json::from_str(
        &list_tree_children(&uri, OpContext::new(DirGeneration(1)), true).await?,
    )?;
    let expected =
        crate::copy_sources::decode(before[0]["sourceSnapshot"].as_str().ok_or("snapshot")?)?;
    std::fs::write(root.path().join("replacement"), b"after")?;
    std::fs::rename(root.path().join("replacement"), root.path().join("source"))?;
    let after: Vec<serde_json::Value> = serde_json::from_str(
        &list_tree_children(&uri, OpContext::new(DirGeneration(2)), true).await?,
    )?;
    let observed =
        crate::copy_sources::decode(after[0]["sourceSnapshot"].as_str().ok_or("snapshot")?)?;
    assert_eq!(expected[0].uri, observed[0].uri);
    assert!(
        !expected[0]
            .expected
            .ok_or("expected identity")?
            .matches_observation(observed[0].expected.ok_or("observed identity")?),
        "replacement matched the captured Tree identity at {uri:?}"
    );
    let context = OpContext::new(DirGeneration(3));
    context.cancellation.cancel();
    assert!(
        list_tree_children(&uri, context, true).await.is_err(),
        "cancelled listing returned a usable snapshot for {uri:?}"
    );
    assert_eq!(std::fs::read(root.path().join("source"))?, b"after");
    Ok(())
}
#[tokio::test]
async fn listing_transports_types_and_raw_names_without_following_symlinks()
-> Result<(), Box<dyn std::error::Error>> {
    use std::os::unix::{ffi::OsStrExt, fs::symlink};
    let root = tempfile::tempdir()?;
    let raw = root.path().join(std::ffi::OsStr::from_bytes(b"nested-\xff\n"));
    std::fs::create_dir(&raw)?;
    std::fs::write(root.path().join(".hidden"), b"private")?;
    symlink(&raw, root.path().join("link"))?;
    let uri = Uri::from_absolute_bytes(root.path().as_os_str().as_bytes())?;
    let rows: Vec<serde_json::Value> = serde_json::from_str(
        &list_tree_children(&uri, OpContext::new(DirGeneration(42)), false).await?,
    )?;
    assert_eq!(rows.len(), 2);
    for row in &rows {
        let captured = crate::copy_sources::decode(
            row.get("sourceSnapshot").and_then(|v| v.as_str()).ok_or("snapshot missing")?,
        )?;
        assert_eq!(captured.len(), 1);
        assert!(captured[0].expected.is_some(), "Tree selection lost the first captured identity");
        assert_eq!(Some(captured[0].uri.as_str()), row.get("uri").and_then(|v| v.as_str()));
    }
    let nested = rows.iter().find(|r| r["directory"] == true).ok_or("directory type lost")?;
    let child = Uri::parse(nested.get("uri").and_then(|v| v.as_str()).ok_or("URI")?)?;
    assert_eq!(child.local_bytes(), raw.as_os_str().as_bytes());
    assert!(
        rows.iter().any(|r| r["directory"] == false
            && r.get("uri").and_then(|v| v.as_str()).is_some_and(|u| u.ends_with("/link"))),
        "symlink missing or classified as a directory: {rows:?}"
    );
    let shown: Vec<serde_json::Value> = serde_json::from_str(
        &list_tree_children(&uri, OpContext::new(DirGeneration(43)), true).await?,
    )?;
    assert_eq!(shown.len(), 3);
    Ok(())
}

#[test]
fn stale_listing_offers_retry_instead_of_missing_folder() -> Result<(), Box<dyn std::error::Error>>
{
    let uri = Uri::from_absolute_bytes(b"/mnt/export")?;
    for (errno, issue) in [
        (libc::ESTALE, "stale"),
        (libc::ENOENT, "missing"),
        (libc::ENOTCONN, "disconnected"),
        (libc::EACCES, "denied"),
        (libc::EIO, "other"),
    ] {
        let error = VfsError::from_io(std::io::Error::from_raw_os_error(errno), &uri);
        assert_eq!(
            listing_failure_kind(&error),
            issue,
            "listing {uri:?}, errno {errno}: {error:?}"
        );
    }
    Ok(())
}
