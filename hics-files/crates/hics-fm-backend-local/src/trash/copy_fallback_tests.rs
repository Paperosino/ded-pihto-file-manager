//! copy fallback tests module (tests).
use super::*;

/// Fallback copying retains the source and reports an explicit partial outcome.
/// A deterministic helper test exercises this without requiring two mounts.
#[test]
fn copy_into_trash_retains_file_and_reports_partial() -> Result<(), VfsError> {
    let root = tempfile::tempdir().map_err(|error| invalid(error.to_string()))?;
    let info_dir = root.path().join("info");
    fs::create_dir_all(&info_dir).map_err(|error| io_error(error, &info_dir))?;
    let source = root.path().join("source.bin");
    let body = vec![7_u8; 40_000];
    fs::write(&source, &body).map_err(|error| io_error(error, &source))?;
    let target = root.path().join("trashed.bin");
    let info_path = info_dir.join("trashed.bin.trashinfo");
    fs::write(&info_path, b"[Trash Info]\n").map_err(|error| io_error(error, &info_path))?;

    let result = copy_into_trash(&source, &target, &info_path, &info_dir);
    assert!(
        matches!(result, Err(VfsError::Published { .. })),
        "retained file needs Published, got {result:?}"
    );
    assert_eq!(fs::read(&source).map_err(|error| io_error(error, &source))?, body);
    assert!(info_path.is_file(), "retained file missing its description {info_path:?}");
    let copied = fs::read(&target).map_err(|error| io_error(error, &target))?;
    assert_eq!(copied, body, "the copy must be byte-identical");
    Ok(())
}

#[test]
fn copy_into_trash_retains_tree_and_reports_partial() -> Result<(), VfsError> {
    let root = tempfile::tempdir().map_err(|error| invalid(error.to_string()))?;
    let info_dir = root.path().join("info");
    fs::create_dir_all(&info_dir).map_err(|error| io_error(error, &info_dir))?;
    let source = root.path().join("tree");
    fs::create_dir_all(source.join("nested/deeper")).map_err(|error| io_error(error, &source))?;
    fs::write(source.join("a.txt"), b"alpha").map_err(|error| io_error(error, &source))?;
    fs::write(source.join("nested/b.txt"), b"beta").map_err(|error| io_error(error, &source))?;
    // A link inside the tree must stay a link, never be followed into the copy.
    std::os::unix::fs::symlink("a.txt", source.join("nested/link"))
        .map_err(|error| io_error(error, &source))?;
    let target = root.path().join("trashed");
    let info_path = info_dir.join("tree.trashinfo");
    fs::write(&info_path, b"[Trash Info]\n").map_err(|error| io_error(error, &info_path))?;

    let result = copy_into_trash(&source, &target, &info_path, &info_dir);
    assert!(
        matches!(result, Err(VfsError::Published { .. })),
        "retained tree needs Published, got {result:?}"
    );
    assert_eq!(fs::read(source.join("a.txt")).map_err(|e| io_error(e, &source))?, b"alpha");
    assert_eq!(fs::read(source.join("nested/b.txt")).map_err(|e| io_error(e, &source))?, b"beta");
    assert_eq!(fs::read_link(source.join("nested/link")).ok(), Some(PathBuf::from("a.txt")));
    assert!(
        source.join("nested/deeper").is_dir(),
        "retirement removed a nested source directory at {source:?}"
    );
    assert!(info_path.is_file(), "retained tree missing its description {info_path:?}");
    assert_eq!(fs::read(target.join("a.txt")).map_err(|e| io_error(e, &target))?, b"alpha");
    assert_eq!(fs::read(target.join("nested/b.txt")).map_err(|e| io_error(e, &target))?, b"beta");
    let link =
        fs::symlink_metadata(target.join("nested/link")).map_err(|e| io_error(e, &target))?;
    assert!(link.file_type().is_symlink(), "a symlink must be recreated, not followed");
    assert_eq!(
        fs::read_link(target.join("nested/link")).ok(),
        Some(std::path::PathBuf::from("a.txt")),
        "the link target is preserved verbatim"
    );
    Ok(())
}

#[test]
fn a_failed_copy_rolls_back_the_claim_and_the_destination() -> Result<(), VfsError> {
    let root = tempfile::tempdir().map_err(|error| invalid(error.to_string()))?;
    let info_dir = root.path().join("info");
    fs::create_dir_all(&info_dir).map_err(|error| io_error(error, &info_dir))?;
    let source = root.path().join("tree");
    fs::create_dir(&source).map_err(|error| io_error(error, &source))?;
    // `target`'s parent does not exist, so `create_dir` fails after the claim.
    let target = root.path().join("missing/trashed");
    let info_path = info_dir.join("tree.trashinfo");
    fs::write(&info_path, b"[Trash Info]\n").map_err(|error| io_error(error, &info_path))?;

    let error = copy_into_trash(&source, &target, &info_path, &info_dir)
        .err()
        .ok_or_else(|| invalid("a copy into a missing parent must fail"))?;
    assert!(!error.to_string().is_empty(), "a refused copy must explain itself to the user");
    assert!(source.is_dir(), "the source directory must be untouched");
    hics_fm_test_fs::assert_absent!(info_path, "the claimed trashinfo must be rolled back");
    hics_fm_test_fs::assert_absent!(target, "nothing may be created at the destination");
    Ok(())
}
