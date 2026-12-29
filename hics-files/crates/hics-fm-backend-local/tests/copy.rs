//! Actual async VFS copy with no-clobber publication and explicit preservation policies.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{CopyFileOptions, CopyMethod, OpContext, VfsBackend, VfsError};
use std::{
    ffi::OsStr,
    fs::{File, Permissions},
    os::unix::{
        ffi::OsStrExt,
        fs::{FileExt, MetadataExt, PermissionsExt, symlink},
    },
    path::Path,
    time::{Duration, Instant, SystemTime},
};
type TestResult = Result<(), Box<dyn std::error::Error>>;
fn uri(path: &Path) -> Result<Uri, hics_fm_core::UriError> {
    Uri::from_absolute_bytes(path.as_os_str().as_bytes())
}
fn context() -> OpContext {
    OpContext::new(DirGeneration(1))
}
#[tokio::test]
async fn exact_raw_names_metadata_and_strict_publication() -> TestResult {
    let root = tempfile::tempdir()?;
    let source = root.path().join(OsStr::from_bytes(b"source-\xff"));
    let target = root.path().join(OsStr::from_bytes(b"target-\xfe"));
    let bytes = vec![0x9d; 3 * 1024 * 1024 + 23];
    std::fs::write(&source, &bytes)?;
    std::fs::set_permissions(&source, Permissions::from_mode(0o640))?;
    let source_file = File::open(&source)?;
    let times = std::fs::FileTimes::new()
        .set_accessed(SystemTime::UNIX_EPOCH + Duration::new(1_600_000_000, 123_456_789))
        .set_modified(SystemTime::UNIX_EPOCH + Duration::new(1_600_000_100, 987_654_321));
    source_file.set_times(times)?;
    let before = source_file.metadata()?;
    let mut options = CopyFileOptions::private_data();
    options.preserve_mode = true;
    options.preserve_times = true;
    options.strict_durability = true;
    let receipt =
        LocalBackend.copy_file(&uri(&source)?, &uri(&target)?, options, context()).await?;
    assert_eq!(receipt.logical_bytes, u64::try_from(bytes.len())?);
    let copied = std::fs::metadata(&target)?;
    assert_eq!(copied.mode() & 0o777, 0o640);
    assert_eq!((copied.atime(), copied.atime_nsec()), (before.atime(), before.atime_nsec()));
    assert_eq!((copied.mtime(), copied.mtime_nsec()), (before.mtime(), before.mtime_nsec()));
    assert_eq!(std::fs::read(&target)?, bytes);
    assert_ne!(copied.ino(), before.ino());
    assert_eq!(std::fs::read_dir(root.path())?.count(), 2);
    // Independent inode / CoW writes must never modify the source.
    File::options().write(true).open(target)?.write_all_at(b"changed", 0)?;
    assert_eq!(std::fs::read(source)?, bytes);
    Ok(())
}
#[tokio::test]
async fn existing_regular_and_dangling_symlink_are_preserved() -> TestResult {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let target = root.path().join("target");
    std::fs::write(&source, b"new")?;
    std::fs::write(&target, b"old")?;
    let result = LocalBackend
        .copy_file(&uri(&source)?, &uri(&target)?, CopyFileOptions::private_data(), context())
        .await;
    assert!(
        matches!(result, Err(VfsError::Io { source, .. }) if source.raw_os_error() == Some(libc::EEXIST)),
        "copy failed with unexpected errno"
    );
    assert_eq!(std::fs::read(&target)?, b"old");
    std::fs::remove_file(&target)?;
    let absent = root.path().join("absent");
    symlink(&absent, &target)?;
    assert!(
        LocalBackend
            .copy_file(&uri(&source)?, &uri(&target)?, CopyFileOptions::private_data(), context())
            .await
            .is_err(),
        "invalid copy unexpectedly succeeded"
    );
    assert_eq!(std::fs::read_link(target)?, absent);
    hics_fm_test_fs::assert_absent!(absent);
    assert_eq!(std::fs::read_dir(root.path())?.count(), 2);
    Ok(())
}
#[tokio::test]
async fn sparse_and_all_hole_files_do_not_materialize_holes() -> TestResult {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let target = root.path().join("target");
    let file = File::create(&source)?;
    let size = if std::env::var_os("HICS_FM_TEST_SPARSE_10G").is_some() {
        10_u64 << 30
    } else {
        128 << 20
    };
    file.set_len(size)?;
    file.write_all_at(b"first", 1024 * 1024)?;
    file.write_all_at(b"last", size - 4096)?;
    let mut options = CopyFileOptions::private_data();
    options.reflink = false;
    let progress = std::sync::Arc::new(hics_fm_vfs::CopyProgress::default());
    let mut ctx = context();
    ctx.copy_progress = Some(progress.clone());
    let receipt = LocalBackend.copy_file(&uri(&source)?, &uri(&target)?, options, ctx).await?;
    assert_eq!(receipt.logical_bytes, size);
    let holes = receipt.hole_bytes.ok_or("missing extent accounting")?;
    assert_eq!(progress.snapshot().total_bytes, Some(size));
    assert_eq!(progress.snapshot().data_bytes, Some(size - holes));
    assert!(holes > size / 2 && holes < size, "expected sparse data and holes, got {holes}/{size}");
    assert!(receipt.sparse_preserved, "sparse transfer lost its preservation flag");
    let output = File::open(&target)?;
    let metadata = output.metadata()?;
    assert_eq!(metadata.size(), size);
    let before = file.metadata()?.blocks() * 512;
    let after = metadata.blocks() * 512;
    assert!(
        after <= before + 1024 * 1024,
        "sparse copy allocated {after} bytes vs source {before}, logical {size}"
    );
    let mut hole = [1; 4096];
    output.read_exact_at(&mut hole, size / 2)?;
    assert_eq!(hole.iter().position(|byte| *byte != 0), None, "hole at midpoint of {size}");
    let mut buffer = [0; 5];
    output.read_exact_at(&mut buffer, 1024 * 1024)?;
    assert_eq!(&buffer, b"first");
    let mut buffer = [0; 4];
    output.read_exact_at(&mut buffer, size - 4096)?;
    assert_eq!(&buffer, b"last");
    std::fs::remove_file(&target)?;
    file.set_len(0)?;
    file.set_len(size)?;
    let receipt =
        LocalBackend.copy_file(&uri(&source)?, &uri(&target)?, options, context()).await?;
    assert_eq!(receipt.method, CopyMethod::NoData);
    assert!(
        std::fs::metadata(target)?.blocks() * 512 < size / 2,
        "allocated at least half the logical {size} bytes for sparse target"
    );
    Ok(())
}
#[tokio::test]
async fn cancel_deadline_invalid_acl_policy_and_special_sources_leave_no_target() -> TestResult {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let target = root.path().join("target");
    std::fs::write(&source, b"bytes")?;
    let cancelled = context();
    cancelled.cancellation.cancel();
    assert!(
        matches!(
            LocalBackend
                .copy_file(
                    &uri(&source)?,
                    &uri(&target)?,
                    CopyFileOptions::private_data(),
                    cancelled
                )
                .await,
            Err(VfsError::Cancelled)
        ),
        "cancelled copy failed to return Cancelled"
    );
    let mut expired = context();
    expired.deadline = Some(Instant::now() - Duration::from_secs(1));
    assert!(
        matches!(
            LocalBackend
                .copy_file(&uri(&source)?, &uri(&target)?, CopyFileOptions::private_data(), expired)
                .await,
            Err(VfsError::Timeout)
        ),
        "expired copy failed to return Timeout"
    );
    let mut options = CopyFileOptions::private_data();
    options.preserve_acl = true;
    assert!(
        matches!(
            LocalBackend.copy_file(&uri(&source)?, &uri(&target)?, options, context()).await,
            Err(VfsError::InvalidInput(_))
        ),
        "invalid ACL policy failed to return InvalidInput"
    );
    for source in [root.path().to_path_buf(), Path::new("/proc/self/status").to_path_buf()] {
        assert!(
            matches!(
                LocalBackend
                    .copy_file(
                        &uri(&source)?,
                        &uri(&target)?,
                        CopyFileOptions::private_data(),
                        context()
                    )
                    .await,
                Err(VfsError::Unsupported { .. })
            ),
            "special source failed to return Unsupported"
        );
    }
    let link = root.path().join("link");
    symlink(&source, &link)?;
    assert!(
        matches!(
            LocalBackend
                .copy_file(&uri(&link)?, &uri(&target)?, CopyFileOptions::private_data(), context())
                .await,
            Err(VfsError::Unsupported { .. })
        ),
        "source link passed regular-file copy guard"
    );
    hics_fm_test_fs::assert_absent!(target);
    assert_eq!(std::fs::read(source)?, b"bytes");
    Ok(())
}
#[tokio::test]
async fn empty_private_copy_is_complete_and_owner_only() -> TestResult {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let target = root.path().join("target");
    std::fs::write(&source, b"")?;
    std::fs::set_permissions(&source, Permissions::from_mode(0o777))?;
    let receipt = LocalBackend
        .copy_file(&uri(&source)?, &uri(&target)?, CopyFileOptions::private_data(), context())
        .await?;
    assert_eq!(receipt.logical_bytes, 0);
    assert_eq!(std::fs::metadata(target)?.mode() & 0o777, 0o600);
    Ok(())
}

#[tokio::test]
async fn concurrent_publications_have_one_complete_winner() -> TestResult {
    let root = tempfile::tempdir()?;
    let a = root.path().join("a");
    let b = root.path().join("b");
    let target = root.path().join("target");
    let a_bytes = vec![0x41; 1024 * 1024 + 1];
    let b_bytes = vec![0x42; 2 * 1024 * 1024 + 3];
    std::fs::write(&a, &a_bytes)?;
    std::fs::write(&b, &b_bytes)?;
    let (a, b, target) = (uri(&a)?, uri(&b)?, uri(&target)?);
    let (first, second) = tokio::join!(
        LocalBackend.copy_file(&a, &target, CopyFileOptions::private_data(), context()),
        LocalBackend.copy_file(&b, &target, CopyFileOptions::private_data(), context())
    );
    assert_ne!(first.is_ok(), second.is_ok());
    let winner = std::fs::read(root.path().join("target"))?;
    assert_eq!(winner, if first.is_ok() { a_bytes } else { b_bytes });
    assert_eq!(std::fs::read_dir(root.path())?.count(), 3);
    Ok(())
}

#[tokio::test]
async fn captured_destination_rejects_replacement_directory_and_symlink() -> TestResult {
    use hics_fm_vfs::{Follow, StatSync};
    for replace_with_link in [false, true] {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let destination = root.path().join("destination");
        let original = root.path().join("original");
        let other = root.path().join("other");
        std::fs::write(&source, b"payload")?;
        std::fs::create_dir(&destination)?;
        std::fs::create_dir(&other)?;
        let captured = LocalBackend
            .stat(&uri(&destination)?, Follow::NoFollow, StatSync::Refresh, context())
            .await?
            .local_identity;
        assert!(captured.is_some(), "failed to capture destination parent identity");
        std::fs::rename(&destination, &original)?;
        if replace_with_link {
            symlink(&other, &destination)?;
        } else {
            std::fs::create_dir(&destination)?;
        }
        let mut options = CopyFileOptions::private_data();
        options.expected_target_parent = captured;
        let result = LocalBackend
            .copy_file(&uri(&source)?, &uri(&destination.join("copy"))?, options, context())
            .await;
        assert!(matches!(result, Err(VfsError::DestinationChanged { .. })), "{result:?}");
        for directory in [&original, &other, &destination] {
            assert_eq!(std::fs::read_dir(directory)?.count(), 0);
        }
        assert_eq!(std::fs::read(&source)?, b"payload");
        // The captured, renamed directory remains usable when explicitly addressed.
        LocalBackend
            .copy_file(&uri(&source)?, &uri(&original.join("copy"))?, options, context())
            .await?;
        assert_eq!(std::fs::read(original.join("copy"))?, b"payload");
    }
    Ok(())
}

#[tokio::test]
async fn clone_policy_tracks_real_filesystem_support_and_byte_fallback() -> TestResult {
    let root = tempfile::tempdir()?;
    let source = root.path().join("original");
    let payload = vec![0x38; 131_073];
    std::fs::write(&source, &payload)?;
    let input = File::open(&source)?;
    let probe = tempfile::tempfile_in(root.path())?;
    let supported = rustix::fs::ioctl_ficlone(&probe, &input).is_ok();
    for enabled in [true, false] {
        let target = root.path().join(format!("copy-{enabled}"));
        let mut options = CopyFileOptions::private_data();
        options.reflink = enabled;
        let receipt =
            LocalBackend.copy_file(&uri(&source)?, &uri(&target)?, options, context()).await?;
        assert_eq!(receipt.method == CopyMethod::Reflink, enabled && supported);
        assert_eq!(receipt.hole_bytes, (!(enabled && supported)).then_some(0));
        if !enabled {
            assert_eq!(
                receipt.method,
                CopyMethod::Buffered,
                "independent copy requires explicit byte transfer"
            );
        }
        assert_eq!(std::fs::read(&target)?, payload);
        File::options().write(true).open(target)?.write_all_at(b"edit", 128)?;
        assert_eq!(std::fs::read(&source)?, payload);
    }
    Ok(())
}

#[tokio::test]
async fn joined_children_keep_raw_names_and_distinct_unicode_forms() -> TestResult {
    let root = tempfile::tempdir()?;
    let target = root.path().join("dest");
    std::fs::create_dir(&target)?;
    let names = [b"\xff\xfe".as_slice(), "é".as_bytes(), "e\u{301}".as_bytes(), b"%2F#?"];
    for (index, name) in names.into_iter().enumerate() {
        let path = root.path().join(OsStr::from_bytes(name));
        let content = format!("payload {index}");
        std::fs::write(&path, &content)?;
        let source = uri(root.path())?.join(name)?;
        let destination = uri(&target)?.join(name)?;
        let receipt = LocalBackend
            .copy_file(&source, &destination, CopyFileOptions::private_data(), context())
            .await?;
        assert_eq!(
            receipt.logical_bytes,
            u64::try_from(content.len())?,
            "copied length for {name:?}"
        );
    }
    for (index, name) in names.into_iter().enumerate() {
        let file = target.join(OsStr::from_bytes(name));
        assert_eq!(
            std::fs::read_to_string(file)?,
            format!("payload {index}"),
            "identity of copied bytes for {name:?}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn portal_copy_uses_only_the_granted_inode() -> TestResult {
    use std::{collections::HashMap, sync::Arc};
    let root = tempfile::tempdir()?;
    let original = root.path().join("grant");
    let output = root.path().join("copy");
    std::fs::write(&original, b"authorized bytes")?;
    let from = uri(&original)?;
    let (fd, id) = LocalBackend.pin_document(from.clone(), context()).await?;
    let mut ctx = context();
    ctx.portal_sources = Some(Arc::new(HashMap::from([(from.clone(), fd)])));
    std::fs::rename(&original, root.path().join("moved"))?;
    std::fs::write(&original, b"replacement")?;
    let mut options = CopyFileOptions::private_data();
    options.expected_source = Some(id);
    LocalBackend.copy_file(&from, &uri(&output)?, options, ctx.child()).await?;
    assert_eq!(std::fs::read(&output)?, b"authorized bytes", "source path reopened");
    let other = root.path().join("other");
    let missing = LocalBackend
        .copy_file(&uri(&output)?, &uri(&other)?, CopyFileOptions::private_data(), ctx.child())
        .await;
    assert!(
        matches!(missing, Err(VfsError::SourceChanged { .. })),
        "missing grant must not fall through"
    );
    hics_fm_test_fs::assert_absent!(other, "unexpected ungranted publication");
    Ok(())
}

/// REQ-SEC-061. Metadata warnings cannot turn a denied publication into success.
#[tokio::test]
async fn copy_owner_policy_respects_directory_permissions() -> TestResult {
    assert_ne!(hics_fm_backend_local::linux::effective_uid(), 0, "ordinary account required");
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let directory = root.path().join("etc");
    std::fs::create_dir(&directory)?;
    let sentinel = directory.join("existing");
    let target = directory.join("new");
    std::fs::write(&sentinel, b"unchanged")?;
    std::fs::write(&source, b"payload")?;
    let mut options = CopyFileOptions::private_data();
    options.preserve_owner = true;
    options.allow_metadata_warnings = true;
    std::fs::set_permissions(&directory, Permissions::from_mode(0o555))?;
    let denied = LocalBackend.copy_file(&uri(&source)?, &uri(&target)?, options, context()).await;
    let mode = directory.metadata()?.mode() & 0o7777;
    std::fs::set_permissions(&directory, Permissions::from_mode(0o700))?;
    assert_eq!(mode, 0o555);
    assert!(matches!(denied, Err(VfsError::PermissionDenied { .. })), "{denied:?}");
    hics_fm_test_fs::assert_absent!(target);
    assert_eq!(std::fs::read(&sentinel)?, b"unchanged");
    assert_eq!(std::fs::read_dir(&directory)?.count(), 1);

    let receipt =
        LocalBackend.copy_file(&uri(&source)?, &uri(&target)?, options, context()).await?;
    assert!(
        !receipt.warnings.owner_denied,
        "copy into writable directory reported owner denial for {target:?}"
    );
    assert_eq!(target.metadata()?.uid(), source.metadata()?.uid());
    assert_eq!(std::fs::read(target)?, b"payload");
    assert_eq!(std::fs::read(sentinel)?, b"unchanged");
    assert_eq!(std::fs::read_dir(directory)?.count(), 2);
    Ok(())
}
