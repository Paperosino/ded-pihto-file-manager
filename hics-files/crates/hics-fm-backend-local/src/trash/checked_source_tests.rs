//! checked source tests module (tests).
use super::*;

fn capture(path: &Path) -> Result<LocalIdentity, Box<dyn std::error::Error>> {
    let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
    let (parent, name) = crate::namespace::split(&uri)?;
    let dir = crate::namespace::open(parent, &uri)?;
    Ok(observe_source(&dir, name.as_bytes(), &uri)?)
}

#[test]
fn replacement_is_refused_before_creating_any_trash_entry() -> Result<(), Box<dyn std::error::Error>>
{
    let fixture = tempfile::tempdir_in("/var/tmp/dpfm")?;
    let source = fixture.path().join("selected");
    let saved = fixture.path().join("saved");
    fs::write(&source, b"selected")?;
    let identity = capture(&source)?;
    fs::rename(&source, &saved)?;
    fs::write(&source, b"replacement")?;
    let uri = Uri::from_absolute_bytes(source.as_os_str().as_bytes())?;
    assert!(
        matches!(trash_checked(&source, identity),
            Err(VfsError::SourceChanged { uri: actual }) if actual == uri),
        "replaced leaf did not return SourceChanged for {source:?}"
    );
    assert_eq!(fs::read(&source)?, b"replacement");
    assert_eq!(fs::read(&saved)?, b"selected");
    assert_eq!(fs::read_dir(fixture.path())?.count(), 2);
    Ok(())
}

#[test]
fn missing_leaf_and_parent_report_the_requested_source_changed()
-> Result<(), Box<dyn std::error::Error>> {
    let fixture = tempfile::tempdir_in("/var/tmp/dpfm")?;
    let parent = fixture.path().join("parent");
    fs::create_dir(&parent)?;
    let source = parent.join("selected");
    fs::write(&source, b"selected")?;
    let identity = capture(&source)?;
    fs::remove_file(&source)?;
    let uri = Uri::from_absolute_bytes(source.as_os_str().as_bytes())?;
    assert!(
        matches!(trash_checked(&source, identity),
            Err(VfsError::SourceChanged { uri: actual }) if actual == uri),
        "missing leaf did not return SourceChanged for {source:?}"
    );
    fs::remove_dir(&parent)?;
    assert!(
        matches!(trash_checked(&source, identity),
            Err(VfsError::SourceChanged { uri: actual }) if actual == uri),
        "missing parent lost the original path for {source:?}"
    );
    Ok(())
}

#[test]
fn symlink_observation_pins_the_link_and_not_its_referent() -> Result<(), Box<dyn std::error::Error>>
{
    let fixture = tempfile::tempdir_in("/var/tmp/dpfm")?;
    let source = fixture.path().join("link");
    let target = fixture.path().join("target");
    fs::write(&target, b"referent")?;
    std::os::unix::fs::symlink("target", &source)?;
    let link_identity = capture(&source)?;
    let target_identity = capture(&target)?;
    assert_ne!(link_identity, target_identity);
    assert!(
        matches!(trash_checked(&source, target_identity), Err(VfsError::SourceChanged { .. })),
        "target identity incorrectly authorized link mutation at {source:?}"
    );
    let uri = Uri::from_absolute_bytes(source.as_os_str().as_bytes())?;
    let (parent, name) = crate::namespace::split(&uri)?;
    let dir = crate::namespace::open(parent, &uri)?;
    let pin = crate::namespace::opened(&dir, &name, libc::O_PATH | libc::O_NOFOLLOW, 0)?;
    fs::remove_file(&target)?;
    assert_eq!(observe_source(&pin, b"", &uri)?, link_identity);
    assert_eq!(capture(&source)?, link_identity);
    assert_eq!(fs::read_link(&source)?, Path::new("target"));
    Ok(())
}

#[test]
fn source_error_mapping_preserves_permission_failures() -> Result<(), Box<dyn std::error::Error>> {
    let uri = Uri::from_absolute_bytes(b"/permission-denied")?;
    let error = VfsError::from_io(io::Error::from_raw_os_error(libc::EACCES), &uri);
    assert!(
        matches!(checked_source_error(error, &uri),
            VfsError::PermissionDenied { uri: actual } if actual == uri),
        "source error mapping lost PermissionDenied for {uri:?}"
    );
    Ok(())
}

#[test]
fn rollback_preserves_replaced_description_and_redirected_directory()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let dir = root.path().join("info");
    fs::create_dir(&dir)?;
    let claim_dir = open_directory(&dir)?;
    let path = dir.join("x.trashinfo");
    fs::write(&path, b"ours")?;
    let held = File::open(&path)?;
    let identity = capture(&path)?;
    let old = root.path().join("previous");
    fs::rename(&dir, &old)?;
    fs::create_dir(&dir)?;
    fs::write(&path, b"foreign directory")?;
    let replaced = old.join("x.trashinfo");
    fs::rename(&replaced, old.join("saved"))?;
    fs::write(&replaced, b"foreign record")?;
    let result = settle_claim(Err(invalid("injected write failure")), || {
        rollback_claim(&claim_dir, &path, identity)
    });
    assert!(result.is_err(), "rollback must propagate failure for {path:?}: {result:?}");
    assert_eq!(fs::read(&path)?, b"foreign directory", "redirected parent {dir:?}");
    assert_eq!(fs::read(&replaced)?, b"foreign record", "replacement at {replaced:?}");
    drop(held);
    Ok(())
}
