//! Move semantics on real filesystems (REQ-OPS-040/041/043).
use hics_fm_backend_local::{LocalBackend, MoveKind};
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::OpContext;
use std::{
    error::Error,
    fs,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::Path,
};

type TestResult = Result<(), Box<dyn Error>>;

/// An explicitly configured, verified distinct disk filesystem.
struct SecondFilesystem {
    root: tempfile::TempDir,
}

impl SecondFilesystem {
    fn open(first: &Path, prefix: &str) -> Result<Option<Self>, Box<dyn Error>> {
        let Some(path) = hics_fm_core::test_support::verified_second_filesystem(first, prefix)?
        else {
            return Ok(None);
        };
        let root = tempfile::Builder::new().prefix(prefix).tempdir_in(path)?;
        Ok(Some(Self { root }))
    }

    fn path(&self) -> &Path {
        self.root.path()
    }
}

fn uri(path: &Path) -> Result<Uri, Box<dyn Error>> {
    Ok(Uri::from_absolute_bytes(path.as_os_str().as_bytes())?)
}

fn context() -> OpContext {
    OpContext::new(DirGeneration(1))
}

#[tokio::test]
async fn move_inside_one_filesystem_is_one_rename() -> TestResult {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("report.txt");
    fs::write(&source, b"payload")?;
    let inode_before = fs::symlink_metadata(&source)?.ino();
    let target = dir.path().join("renamed.txt");
    let backend = LocalBackend;

    let receipt = backend.move_entry(&uri(&source)?, &uri(&target)?, context()).await?;
    assert_eq!(receipt.kind, MoveKind::Rename);
    hics_fm_test_fs::assert_absent!(source, "the source must be gone");
    assert_eq!(fs::read(&target)?, b"payload");
    assert_eq!(fs::symlink_metadata(&target)?.ino(), inode_before, "rename keeps the inode");
    Ok(())
}

#[tokio::test]
async fn move_refuses_an_existing_target_and_keeps_both() -> TestResult {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("a.txt");
    let target = dir.path().join("b.txt");
    fs::write(&source, b"source")?;
    fs::write(&target, b"target")?;
    let backend = LocalBackend;

    let error = backend
        .move_entry(&uri(&source)?, &uri(&target)?, context())
        .await
        .err()
        .ok_or("move must refuse an existing target")?;
    let message = error.to_string();
    assert!(message.contains("exists") || message.contains("already"), "{message}");
    assert_eq!(fs::read(&source)?, b"source");
    assert_eq!(fs::read(&target)?, b"target");
    Ok(())
}

#[tokio::test]
async fn move_of_a_missing_source_reports_not_found() -> TestResult {
    let dir = tempfile::tempdir()?;
    let missing = dir.path().join("absent.txt");
    let target = dir.path().join("x.txt");
    let backend = LocalBackend;
    let error = backend
        .move_entry(&uri(&missing)?, &uri(&target)?, context())
        .await
        .err()
        .ok_or("move must fail")?;
    assert!(matches!(error, hics_fm_vfs::VfsError::NotFound { .. }), "{error}");
    hics_fm_test_fs::assert_absent!(target);
    Ok(())
}

#[tokio::test]
async fn move_preserves_mode_and_mtime() -> TestResult {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("script.sh");
    fs::write(&source, b"#!/bin/sh\n")?;
    fs::set_permissions(&source, fs::Permissions::from_mode(0o751))?;
    let before = fs::symlink_metadata(&source)?;
    let target = dir.path().join("moved.sh");
    let backend = LocalBackend;

    let _receipt = backend.move_entry(&uri(&source)?, &uri(&target)?, context()).await?;
    let after = fs::symlink_metadata(&target)?;
    assert_eq!(after.mode() & 0o777, 0o751);
    assert_eq!(after.mtime(), before.mtime());
    Ok(())
}

/// Cross-filesystem move needs an explicitly configured distinct disk filesystem.
#[tokio::test]
async fn move_across_filesystems_copies_verifies_and_retains_source() -> TestResult {
    let dir = tempfile::tempdir()?;
    let Some(second) = SecondFilesystem::open(dir.path(), "dpfm-xdev.")? else {
        return Ok(());
    };
    let source = dir.path().join("payload.bin");
    let body: Vec<u8> = (0..4096u32).map(|value| (value % 251) as u8).collect();
    fs::write(&source, &body)?;
    let target = second.path().join("payload.bin");
    let backend = LocalBackend;

    let receipt = backend.move_entry(&uri(&source)?, &uri(&target)?, context()).await?;
    assert_eq!(
        receipt.kind,
        MoveKind::SourceRetained,
        "different device must explicitly retain source"
    );
    assert_eq!(fs::read(&source)?, body, "source is retained, never deleted");
    assert!(
        receipt.captured_identity.is_some(),
        "EXDEV retained {source:?} without a captured identity for review"
    );
    assert_eq!(receipt.captured_kind, Some(hics_fm_vfs::EntryKind::File));
    assert_eq!(fs::read(&target)?, body, "the copy must be byte-identical");
    Ok(())
}

/// A directory with contents cannot be moved across filesystems by this primitive.
#[tokio::test]
async fn move_of_non_empty_directory_across_filesystems_is_refused() -> TestResult {
    let dir = tempfile::tempdir()?;
    let Some(second) = SecondFilesystem::open(dir.path(), "dpfm-xdev2.")? else {
        return Ok(());
    };
    let source = dir.path().join("folder");
    fs::create_dir(&source)?;
    fs::write(source.join("inner.txt"), b"inner")?;
    let target = second.path().join("folder");
    let backend = LocalBackend;

    let error = backend
        .move_entry(&uri(&source)?, &uri(&target)?, context())
        .await
        .err()
        .ok_or("must refuse a non-empty directory across filesystems")?;
    assert!(matches!(error, hics_fm_vfs::VfsError::Unsupported { .. }), "{error}");
    assert!(source.join("inner.txt").exists(), "the source tree must be untouched");
    hics_fm_test_fs::assert_absent!(target, "nothing may be created at the target");
    Ok(())
}

/// Empty directories are copied with an explicit source-retained partial result.
#[tokio::test]
async fn empty_directory_across_filesystems_is_created_and_retained() -> TestResult {
    let dir = tempfile::tempdir()?;
    let Some(second) = SecondFilesystem::open(dir.path(), "dpfm-xdev-empty.")? else {
        return Ok(());
    };
    let source = dir.path().join("empty");
    fs::create_dir(&source)?;
    let target = second.path().join("empty");
    let backend = LocalBackend;

    let receipt = backend.move_entry(&uri(&source)?, &uri(&target)?, context()).await?;
    assert_eq!(receipt.kind, MoveKind::SourceRetained);
    assert!(target.is_dir(), "the empty directory must exist at the target");
    assert!(source.is_dir(), "the empty source directory must be retained");
    Ok(())
}

/// A refusal must happen before the target directory is created, so it never leaves a
/// stray copy of an unmoved directory behind.
#[tokio::test]
async fn refusal_of_a_directory_creates_nothing_at_the_target() -> TestResult {
    let dir = tempfile::tempdir()?;
    let Some(second) = SecondFilesystem::open(dir.path(), "dpfm-xdev-refuse.")? else {
        return Ok(());
    };
    let source = dir.path().join("folder");
    fs::create_dir(&source)?;
    fs::write(source.join("inner.txt"), b"inner")?;
    let target = second.path().join("folder");
    let backend = LocalBackend;

    assert!(
        backend.move_entry(&uri(&source)?, &uri(&target)?, context()).await.is_err(),
        "must refuse"
    );
    hics_fm_test_fs::assert_absent!(target, "the refusal must happen before mkdir");
    assert!(
        source.join("inner.txt").exists(),
        "refused directory move lost inner.txt under {source:?}"
    );
    Ok(())
}

/// A target that exists when the backend runs must make the move fail, not overwrite it.
/// Deterministic: the target is created before the backend call, which is the state a
/// caller-side check-then-act would miss.
#[tokio::test]
async fn target_created_after_the_precheck_is_never_overwritten() -> TestResult {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("a.txt");
    let target = dir.path().join("b.txt");
    fs::write(&source, b"source")?;
    fs::write(&target, b"winner")?;
    let backend = LocalBackend;

    let result = backend.move_entry(&uri(&source)?, &uri(&target)?, context()).await;

    assert!(result.is_err(), "an existing target must make the move fail");
    assert_eq!(fs::read(&target)?, b"winner", "the existing target must not be replaced");
    assert_eq!(fs::read(&source)?, b"source", "the source must be kept");
    Ok(())
}

/// A non-empty directory across real filesystems: the backend refuses it (the tree
/// executor lives one layer up), and the source must be untouched by that refusal.
#[tokio::test]
async fn move_of_non_empty_directory_across_filesystems_is_refused_without_changes() -> TestResult {
    let dir = tempfile::tempdir()?;
    let Some(second) = SecondFilesystem::open(dir.path(), "dpfm-xdev3.")? else {
        return Ok(());
    };
    let source = dir.path().join("tree");
    fs::create_dir_all(source.join("nested/deeper"))?;
    fs::write(source.join("a.txt"), b"a")?;
    fs::write(source.join("nested/b.txt"), b"b")?;
    fs::write(source.join("nested/deeper/c.bin"), vec![7u8; 4096])?;
    let target = second.path().join("tree");
    let backend = LocalBackend;

    let error = backend
        .move_entry(&uri(&source)?, &uri(&target)?, context())
        .await
        .err()
        .ok_or("a non-empty directory across filesystems must be refused here")?;
    assert!(
        matches!(&error, hics_fm_vfs::VfsError::Unsupported { op, .. }
            if *op == "move directory across filesystems"),
        "the caller needs the exact code to fall back to a tree move, got {error:?}"
    );
    // Refusal must happen before anything is written: no partial destination, intact source.
    hics_fm_test_fs::assert_absent!(target, "the refusal must not create the destination");
    assert_eq!(fs::read(source.join("nested/b.txt"))?, b"b");
    assert_eq!(fs::read(source.join("nested/deeper/c.bin"))?.len(), 4096);
    Ok(())
}

/// A single file that cannot fit is refused before a byte is copied (REQ-OPS-027).
///
/// Uses a sparse source larger than reported destination capacity; never fills the disk.
#[tokio::test]
async fn move_to_a_full_filesystem_is_refused_before_copying() -> TestResult {
    use hics_fm_vfs::VfsBackend;
    let dir = tempfile::tempdir()?;
    let Some(second) = SecondFilesystem::open(dir.path(), "dpfm-full.")? else {
        return Ok(());
    };
    let backend = LocalBackend;
    let space = backend
        .filesystem_space(&uri(second.path())?, context())
        .await
        .map_err(|error| format!("space query failed: {error}"))?;
    // Ask for far more than the filesystem could ever report as available, without writing
    // it: the check must refuse on the reported number alone. "Far more" matters — asking
    // for `available + 1` made the test depend on no other process freeing or taking a byte
    // between the query and the move, which is exactly how it failed once under a parallel
    // run and then passed three times alone.
    let reported = u64::try_from(space.available_bytes).unwrap_or(u64::MAX);
    let too_big = reported.saturating_mul(2).saturating_add(1 << 30);
    let source = dir.path().join("huge.bin");
    let file = fs::File::create(&source)?;
    file.set_len(too_big.saturating_add(1))?;
    drop(file);

    let target = second.path().join("huge.bin");
    let error = backend
        .move_entry(&uri(&source)?, &uri(&target)?, context())
        .await
        .err()
        .ok_or("a file larger than the free space must be refused")?;
    let message = error.to_string();
    assert!(
        message.contains("destination free space too small"),
        "expected the space refusal, got: {message}"
    );
    assert!(source.exists(), "the source must be untouched");
    hics_fm_test_fs::assert_absent!(target, "nothing may be created at the destination");
    Ok(())
}
