//! fallback copy tests module (tests).
use super::*;

#[test]
fn crossfs_copy_retains_replaced_file_and_reports_partial() -> Result<(), Box<dyn std::error::Error>>
{
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let saved = root.path().join("saved");
    let target = root.path().join("target");
    let info_dir = root.path().join("info");
    fs::create_dir(&info_dir)?;
    let info = info_dir.join("source.trashinfo");
    fs::write(&info, b"info")?;
    fs::write(&source, b"selected")?;
    let result = copy_into_trash_with(&source, &target, || {
        fs::rename(&source, &saved)?;
        fs::write(&source, b"replacement")
    });
    assert!(
        matches!(result, Err(VfsError::Published { .. })),
        "replaced-file fallback did not return Published: {result:?}"
    );
    assert_eq!(fs::read(&source)?, b"replacement");
    assert_eq!(fs::read(&saved)?, b"selected");
    assert_eq!(fs::read(&target)?, b"selected");
    assert!(info.exists(), "replacement left the copy without {info:?}");
    Ok(())
}

#[test]
fn crossfs_copy_retains_uncopied_tree_addition() -> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let target = root.path().join("target");
    let info_dir = root.path().join("info");
    fs::create_dir(&source)?;
    fs::create_dir(&info_dir)?;
    let info = info_dir.join("source.trashinfo");
    fs::write(&info, b"info")?;
    fs::write(source.join("selected"), b"selected")?;
    let result =
        copy_into_trash_with(&source, &target, || fs::write(source.join("new"), b"uncopied"));
    assert!(
        matches!(result, Err(VfsError::Published { .. })),
        "late child was not reported as partial: {result:?}"
    );
    assert_eq!(fs::read(source.join("new"))?, b"uncopied");
    assert_eq!(fs::read(source.join("selected"))?, b"selected");
    assert_eq!(fs::read(target.join("selected"))?, b"selected");
    hics_fm_test_fs::assert_absent!(target.join("new"));
    assert!(info.exists(), "partial tree lost description {info:?}");
    Ok(())
}

#[test]
fn fallback_copy_does_not_truncate_or_remove_an_occupied_target()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let target = root.path().join("target");
    let info_dir = root.path().join("info");
    fs::create_dir(&info_dir)?;
    let info = info_dir.join("source.trashinfo");
    fs::write(&info, b"info")?;
    fs::write(&source, b"selected")?;
    fs::write(&target, b"other writer")?;
    let result = copy_into_trash(&source, &target, &info, &info_dir);
    assert!(
        matches!(result, Err(VfsError::Io { .. })),
        "occupied file did not return an I/O failure: {result:?}"
    );
    assert_eq!(fs::read(&source)?, b"selected");
    assert_eq!(fs::read(&target)?, b"other writer");
    hics_fm_test_fs::assert_absent!(info, "a foreign target must not acquire our trash entry");
    Ok(())
}

#[test]
fn occupied_directory_does_not_acquire_a_trash_entry() -> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let target = root.path().join("target");
    let info_dir = root.path().join("info");
    fs::create_dir(&source)?;
    fs::create_dir(&target)?;
    fs::create_dir(&info_dir)?;
    let info = info_dir.join("source.trashinfo");
    fs::write(&info, b"info")?;
    fs::write(target.join("foreign"), b"other writer")?;
    let result = copy_into_trash(&source, &target, &info, &info_dir);
    assert!(
        matches!(result, Err(VfsError::Io { .. })),
        "occupied directory did not return an I/O failure: {result:?}"
    );
    assert!(source.is_dir(), "refusal removed the source directory {source:?}");
    assert_eq!(fs::read(target.join("foreign"))?, b"other writer");
    hics_fm_test_fs::assert_absent!(info, "an occupied directory must not acquire our entry");
    Ok(())
}

/// When the copy itself fails before the source is touched, the partial copy is removed
/// and the source is intact — the safe rollback, which must keep working.
#[test]
fn a_failed_copy_rolls_back_and_leaves_the_source_whole() -> Result<(), Box<dyn std::error::Error>>
{
    let root = tempfile::tempdir()?;
    let source = root.path().join("file.txt");
    std::fs::write(&source, b"payload")?;
    let info_dir = root.path().join("info");
    std::fs::create_dir(&info_dir)?;
    let info_path = info_dir.join("file.txt.trashinfo");
    std::fs::write(&info_path, b"[Trash Info]\nPath=/x\n")?;
    let target = root.path().join("missing").join("file.txt");

    let error = copy_into_trash(&source, &target, &info_path, &info_dir)
        .err()
        .ok_or("copying into a missing directory must fail")?;
    assert!(
        !error.to_string().is_empty(),
        "a refused fallback copy must explain itself to the user"
    );
    assert_eq!(std::fs::read(&source)?, b"payload", "the source is untouched");
    hics_fm_test_fs::assert_absent!(target, "no partial copy is left behind");
    hics_fm_test_fs::assert_absent!(info_path, "the trash info entry is rolled back");
    Ok(())
}

#[test]
fn fallback_pins_both_roots_preserves_raw_links_and_strips_privilege()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let source = temp.path().join("source");
    let dest = temp.path().join("dest");
    let held_source = temp.path().join("held-source");
    let held_dest = temp.path().join("held-dest");
    fs::create_dir_all(source.join("folder"))?;
    fs::create_dir(&dest)?;
    let raw = OsStr::from_bytes(b"folder/name-\xff");
    fs::write(source.join(raw), b"original")?;
    fs::set_permissions(source.join(raw), fs::Permissions::from_mode(0o6755))?;
    let link = OsStr::from_bytes(b"../absent-\xfe");
    std::os::unix::fs::symlink(link, source.join("link"))?;
    let pin = trash_directory(&source)?;
    let dir = trash_directory(&dest)?;
    fs::rename(&source, &held_source)?;
    fs::rename(&dest, &held_dest)?;
    fs::create_dir(&dest)?;
    fs::create_dir(&source)?;
    fs::write(source.join("foreign"), b"unrelated")?;
    let result = fallback_copy(&pin, &dir, c"copy", &source, &dest.join("copy"), || Ok(()));
    assert!(
        matches!(result, Err(VfsError::Published { .. })),
        "fallback cannot claim complete retirement: {result:?}"
    );
    let out = held_dest.join("copy");
    assert_eq!(fs::read(out.join(raw))?, b"original", "wrong source or parent");
    assert_eq!(fs::metadata(out.join(raw))?.mode() & 0o7777, 0o755, "unsafe mode");
    assert_eq!(fs::read_link(out.join("link"))?, Path::new(link), "link bytes");
    assert_eq!(fs::read(held_source.join(raw))?, b"original", "source lost");
    hics_fm_test_fs::assert_absent!(out.join("foreign"), "copied a replacement");
    hics_fm_test_fs::assert_absent!(dest.join("copy"), "wrote through a replacement");
    Ok(())
}

#[test]
fn fallback_special_child_keeps_description_and_both_trees()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let source = temp.path().join("source");
    let dest = temp.path().join("dest");
    let info = temp.path().join("entry.trashinfo");
    fs::create_dir(&source)?;
    fs::write(&info, b"claim")?;
    let _socket = std::os::unix::net::UnixListener::bind(source.join("socket"))?;
    let result = copy_into_trash(&source, &dest, &info, temp.path());
    assert!(
        matches!(result, Err(VfsError::Published { .. })),
        "partial publication lost: {result:?}"
    );
    assert!(source.join("socket").try_exists()? && dest.is_dir(), "partial trees lost");
    assert_eq!(fs::read(info)?, b"claim", "description was discarded");
    Ok(())
}

#[test]
fn fallback_real_second_volume_retains_original() -> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let Some(second) = hics_fm_test_fs::verified_second_filesystem(
        root.path(),
        "fallback_real_second_volume_retains_original",
    )?
    else {
        return Ok(());
    };
    let other = tempfile::tempdir_in(second)?;
    let source = root.path().join("source");
    let target = other.path().join("copy");
    fs::create_dir(&source)?;
    fs::write(source.join("data"), b"two volumes")?;
    let parent = trash_directory(root.path())?;
    let pin = trash_directory(&source)?;
    let dest = trash_directory(other.path())?;
    let error = rename_noreplace(&parent, OsStr::new("source"), &dest, OsStr::new("copy"))
        .err()
        .ok_or("rename succeeded across volumes")?;
    assert_eq!(error.raw_os_error(), Some(libc::EXDEV), "expected real EXDEV");
    let result = fallback_copy(&pin, &dest, c"copy", &source, &target, || Ok(()));
    assert!(
        matches!(result, Err(VfsError::Published { .. })),
        "expected partial result: {result:?}"
    );
    for root in [&source, &target] {
        assert_eq!(fs::read(root.join("data"))?, b"two volumes", "wrong tree bytes");
    }
    Ok(())
}
