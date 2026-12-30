//! Window admission, prefix and directory ownership.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{OpContext, VfsError};
use std::{fs, path::Path, sync::Arc};
type TestResult = Result<(), Box<dyn std::error::Error>>;
type Window = (OpContext, Vec<(Uri, Uri)>);
fn uri(path: &Path) -> Result<Uri, hics_fm_core::UriError> {
    Uri::from_absolute_bytes(path.as_os_str().as_encoded_bytes())
}
fn fixture(root: &Path) -> Result<Window, Box<dyn std::error::Error>> {
    let dst = root.join("out");
    fs::create_dir(&dst)?;
    let mut ctx = OpContext::new(DirGeneration(1));
    ctx.batch_directory = Some((uri(&dst)?, Arc::new(fs::File::open(&dst)?)));
    let mut files = vec![];
    for name in ["a", "b", "c"] {
        fs::write(root.join(name), name)?;
        files.push((uri(&root.join(name))?, uri(&dst.join(name))?));
    }
    Ok((ctx, files))
}
#[tokio::test]
async fn private_window_declines_duplicate_target_before_publishing_prefix() -> TestResult {
    let dir = tempfile::tempdir()?;
    let (ctx, mut files) = fixture(dir.path())?;
    files[2].1 = files[1].1.clone();
    let results = LocalBackend.copy_private_window(&files, ctx.child()).await?;
    assert!(results.is_empty(), "duplicate target started a window {results:?}");
    assert_eq!(fs::read_dir(dir.path().join("out"))?.count(), 0);
    ctx.check()?;
    Ok(())
}
#[tokio::test]
async fn private_window_stops_at_conflict_and_keeps_prefix() -> TestResult {
    let dir = tempfile::tempdir()?;
    let (ctx, files) = fixture(dir.path())?;
    let dst = dir.path().join("out");
    fs::write(dst.join("b"), b"old")?;
    let results = LocalBackend.copy_private_window(&files, ctx).await?;
    assert!(matches!(results.as_slice(), [Ok(_), Err(_)]), "unexpected prefix {results:?}");
    assert_eq!(fs::read(dst.join("a"))?, b"a");
    assert_eq!(fs::read(dst.join("b"))?, b"old");
    assert_eq!(fs::read_dir(dst)?.count(), 2);
    Ok(())
}
#[tokio::test]
async fn private_window_declines_then_honours_cancel() -> TestResult {
    let dir = tempfile::tempdir()?;
    let (ctx, mut files) = fixture(dir.path())?;
    let oversized = vec![files[0].clone(); 65];
    assert!(
        LocalBackend.copy_private_window(&oversized, ctx.child()).await?.is_empty(),
        "oversized window started"
    );
    files[2].1 = uri(&dir.path().join("wrong"))?;
    assert!(
        LocalBackend.copy_private_window(&files, ctx.child()).await?.is_empty(),
        "mixed targets started"
    );
    ctx.cancellation.cancel();
    assert!(
        matches!(
            LocalBackend.copy_private_window(&files[..2], ctx).await,
            Err(VfsError::Cancelled)
        ),
        "cancel ignored"
    );
    assert_eq!(fs::read_dir(dir.path().join("out"))?.count(), 0);
    Ok(())
}
#[tokio::test]
async fn private_window_rejects_replaced_target_parent() -> TestResult {
    let dir = tempfile::tempdir()?;
    let (ctx, files) = fixture(dir.path())?;
    let dst = dir.path().join("out");
    let old = dir.path().join("old");
    fs::rename(&dst, &old)?;
    fs::create_dir(&dst)?;
    let results = LocalBackend.copy_private_window(&files, ctx).await?;
    assert!(matches!(results.as_slice(), [Err(_)]), "replacement accepted {results:?}");
    assert_eq!(fs::read_dir(dst)?.count() + fs::read_dir(old)?.count(), 0);
    Ok(())
}

#[tokio::test]
async fn batch_directory_rejects_magic_parent_and_symlink_leaf() -> TestResult {
    use std::os::{fd::AsRawFd, unix::fs::symlink};
    let root = tempfile::tempdir()?;
    let out = root.path().join("out");
    fs::create_dir(&out)?;
    let parent = fs::File::open(root.path())?;
    let magic = std::path::PathBuf::from(format!("/proc/self/fd/{}/out", parent.as_raw_fd()));
    let alias = root.path().join("alias");
    symlink(&out, &alias)?;
    let context = || OpContext::new(DirGeneration(1));
    for path in [&magic, &alias] {
        assert!(path.is_dir(), "invalid directory fixture {path:?}");
        assert!(
            hics_fm_backend_local::batch_directory(uri(path)?, context()).await.is_none(),
            "a magic parent or a symlink leaf must not qualify for descriptor reuse: {path:?}"
        );
    }
    let Some(pinned) = hics_fm_backend_local::batch_directory(uri(&out)?, context()).await else {
        // A filesystem can decline admission. Never report that as a pinned-descriptor test.
        return Ok(());
    };
    fs::rename(&out, root.path().join("old"))?;
    fs::create_dir(&out)?;
    use std::os::unix::fs::MetadataExt;
    assert_eq!(
        pinned.metadata()?.ino(),
        fs::metadata(root.path().join("old"))?.ino(),
        "the retained directory changed after rename"
    );
    assert_ne!(
        pinned.metadata()?.ino(),
        fs::metadata(&out)?.ino(),
        "the batch handle must not silently target the replacement"
    );
    Ok(())
}

#[tokio::test]
async fn admission_checks_each_parent_and_rejects_non_regular_sources() -> TestResult {
    use hics_fm_backend_local::batch_readable;
    use std::os::{fd::AsRawFd, unix::fs::symlink};
    let root = tempfile::tempdir()?;
    let first = root.path().join("first");
    let other = root.path().join("other");
    fs::create_dir(&other)?;
    let second = other.join("second");
    fs::write(&first, b"one")?;
    fs::write(&second, b"two")?;
    let link = root.path().join("alias");
    symlink(&first, &link)?;
    let dir = fs::File::open(&other)?;
    let magic = std::path::PathBuf::from(format!("/proc/self/fd/{}/second", dir.as_raw_fd()));
    let context = || OpContext::new(DirGeneration(1));
    assert!(
        batch_readable(vec![uri(&first)?, uri(&second)?, uri(&first)?], context()).await,
        "distinct parents must be resolved separately"
    );
    for path in [&other, &link, &magic, &other.join("first")] {
        assert!(
            !batch_readable(vec![uri(&first)?, uri(path)?], context()).await,
            "ineligible second source admitted: {path:?}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn readable_window_returns_same_allocation_and_preserves_binary_names() -> TestResult {
    use hics_fm_backend_local::readable_copy_window;
    use hics_fm_vfs::CopyFileOptions;
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};

    let root = tempfile::tempdir()?;
    let first = root.path().join(OsStr::from_bytes(b"first-\xff"));
    let second = root.path().join("second");
    fs::write(&first, b"one")?;
    fs::write(&second, b"two")?;
    let options = CopyFileOptions::private_data();
    let requests = vec![
        (uri(&first)?, uri(&root.path().join("a"))?, options, 3),
        (uri(&second)?, uri(&root.path().join("b"))?, options, 3),
    ];
    let original = requests.as_ptr() as usize;
    let context = || OpContext::new(DirGeneration(1));
    let admitted = readable_copy_window(requests, context()).await.ok_or("window declined")?;
    assert_eq!(original, admitted.as_ptr() as usize, "admission reallocated the request vector");
    let [a, b] = admitted.as_slice() else { return Err("wrong number of admitted files".into()) };
    assert_eq!(a.0, uri(&first)?, "non-UTF8 source changed");
    assert_eq!(b.0, uri(&second)?, "second source changed");
    fs::remove_file(second)?;
    assert!(
        readable_copy_window(admitted, context()).await.is_none(),
        "a disappearing source must decline the entire preflight"
    );
    Ok(())
}

#[tokio::test]
async fn advisory_window_declines_conflicts_missing_and_mixed_targets_without_writes() -> TestResult
{
    use hics_fm_backend_local::readable_copy_window;
    use hics_fm_vfs::CopyFileOptions;
    let root = tempfile::tempdir()?;
    let (ctx, files) = fixture(root.path())?;
    let out = root.path().join("out");
    let requests = |second: &Path| -> Result<Vec<_>, hics_fm_core::UriError> {
        let options = CopyFileOptions::private_data();
        Ok(vec![
            (files[0].0.clone(), files[0].1.clone(), options, 1),
            (files[1].0.clone(), uri(second)?, options, 1),
        ])
    };
    fs::write(out.join("b"), b"keep")?;
    let duplicate = out.join("a");
    for target in [duplicate, out.join("b"), root.path().join("other"), out.join("absent/file")] {
        assert!(
            readable_copy_window(requests(&target)?, ctx.child()).await.is_none(),
            "target anomaly admitted: {target:?}"
        );
    }
    assert!(ctx.check().is_ok(), "decline cancelled the per-file path");
    assert_eq!(fs::read(out.join("b"))?, b"keep", "conflict overwritten");
    assert_eq!(fs::read_dir(out)?.count(), 1, "prefix was published during preflight");
    Ok(())
}

#[tokio::test]
async fn private_window_preserves_empty_dense_and_trailing_hole_lengths() -> TestResult {
    use std::os::unix::fs::MetadataExt;
    let dir = tempfile::tempdir()?;
    let (ctx, files) = fixture(dir.path())?;
    fs::write(dir.path().join("a"), [])?;
    fs::write(dir.path().join("b"), [0x5a; 4096])?;
    fs::OpenOptions::new().write(true).open(dir.path().join("c"))?.set_len(262_144)?;
    let results = LocalBackend.copy_private_window(&files, ctx).await?;
    assert_eq!(results.len(), 3, "unexpected copy prefix: {results:?}");
    for (name, result) in ["a", "b", "c"].into_iter().zip(results) {
        let receipt = result?;
        let target = dir.path().join("out").join(name);
        let meta = fs::metadata(&target)?;
        assert_eq!(meta.mode() & 0o7777, 0o600);
        assert_eq!(receipt.logical_bytes, meta.len());
        assert_eq!(receipt.published_identity.map(|id| id.inode), Some(meta.ino()));
        assert_eq!(fs::read(target)?, fs::read(dir.path().join(name))?);
    }
    Ok(())
}

#[tokio::test]
async fn private_window_compares_exact_leaf_bytes_under_one_parent() -> TestResult {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let root = tempfile::tempdir()?;
    let (ctx, mut files) = fixture(root.path())?;
    let dst = root.path().join("out");
    let left = dst.join(OsStr::from_bytes(b"item-\xff"));
    let right = dst.join(OsStr::from_bytes(b"item-\xfe"));
    files[0].1 = uri(&left)?;
    files[1].1 = uri(&right)?;
    files[2].1 = uri(&root.path().join("other"))?;
    assert!(
        LocalBackend.copy_private_window(&files, ctx.child()).await?.is_empty(),
        "the private copy window must decline destinations in different directories"
    );
    assert_eq!(fs::read_dir(&dst)?.count(), 0);
    files[2].1 = uri(&left)?;
    assert!(
        LocalBackend.copy_private_window(&files, ctx.child()).await?.is_empty(),
        "the private copy window must decline duplicate destination names"
    );
    assert_eq!(fs::read_dir(&dst)?.count(), 0);
    let results = LocalBackend.copy_private_window(&files[..2], ctx).await?;
    assert!(
        matches!(results.as_slice(), [Ok(_), Ok(_)]),
        "both copies must succeed for byte-distinct non-UTF-8 names in one directory"
    );
    assert_eq!(fs::read(left)?, b"a");
    assert_eq!(fs::read(right)?, b"b");
    Ok(())
}

#[tokio::test]
async fn private_window_reuses_name_storage_without_suffix_or_truncation() -> TestResult {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let root = tempfile::tempdir()?;
    let (ctx, mut files) = fixture(root.path())?;
    let dst = root.path().join("out");
    let long = dst.join(OsStr::from_bytes(&[0xfe; 255]));
    let short = dst.join(OsStr::from_bytes(b"\xff"));
    let invalid = dst.join("x".repeat(256));
    files[0].1 = uri(&long)?;
    files[1].1 = uri(&short)?;
    files[2].1 = uri(&invalid)?;
    let results = LocalBackend.copy_private_window(&files, ctx).await?;
    assert!(
        matches!(results.as_slice(), [Ok(_), Ok(_), Err(VfsError::NameTooLong { .. })]),
        "overlong name must fail after the exact prefix: {results:?}"
    );
    assert_eq!(fs::read(long)?, b"a");
    assert_eq!(fs::read(short)?, b"b");
    assert_eq!(fs::read_dir(dst)?.count(), 2);
    Ok(())
}

#[tokio::test]
async fn declined_window_preserves_per_file_progress_and_cancellation() -> TestResult {
    use hics_fm_vfs::{CopyFileOptions, CopyProgress, CopyStage, VfsBackend};
    let root = tempfile::tempdir()?;
    let (mut ctx, files) = fixture(root.path())?;
    let dst = root.path().join("out");
    let progress = Arc::new(CopyProgress::default());
    ctx.copy_progress = Some(progress.clone());
    fs::write(root.path().join("a"), [0x42; 4096])?;
    assert!(
        LocalBackend.copy_private_window(&files, ctx.child()).await?.is_empty(),
        "a caller observing individual files cannot consume a private window"
    );
    assert_eq!(progress.snapshot().attempt, 0);
    assert_eq!(fs::read_dir(&dst)?.count(), 0);
    ctx.batch_directory = None;
    let options = CopyFileOptions::private_data();
    for ((from, to), (attempt, name, size)) in files.iter().zip([(1, "a", 4096), (2, "b", 1)]) {
        let receipt = LocalBackend.copy_file(from, to, options, ctx.child()).await?;
        let observed = progress.snapshot();
        assert_eq!(observed.attempt, attempt);
        assert_eq!(observed.total_bytes, Some(size));
        assert_eq!(observed.logical_bytes, size);
        assert_eq!(observed.stage, CopyStage::Finalizing);
        assert_eq!(receipt.logical_bytes, size);
        assert_eq!(fs::read(dst.join(name))?, fs::read(root.path().join(name))?);
    }
    let previous = progress.snapshot();
    ctx.cancellation.cancel();
    let (from, to) = &files[2];
    assert!(
        matches!(LocalBackend.copy_file(from, to, options, ctx).await, Err(VfsError::Cancelled)),
        "cancelled suffix must not start a new transfer"
    );
    assert_eq!(progress.snapshot(), previous);
    assert_eq!(fs::read_dir(dst)?.count(), 2);
    Ok(())
}

#[tokio::test]
async fn ordered_window_stops_both_lanes_at_first_conflict() -> TestResult {
    for conflict in [0, 1, 2, 3, 14, 15, 16, 31, 32] {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let dst = root.join("dst");
        fs::create_dir(&dst)?;
        let mut ctx = OpContext::new(DirGeneration(1));
        ctx.batch_directory = Some((uri(&dst)?, Arc::new(fs::File::open(&dst)?)));
        let mut files = Vec::new();
        for index in 0..33u8 {
            let name = index.to_string();
            fs::write(root.join(&name), [index; 4096])?;
            files.push((uri(&root.join(&name))?, uri(&dst.join(&name))?));
        }
        let existing = dst.join(conflict.to_string());
        fs::write(&existing, b"preserve")?;
        let prefix = tokio::time::timeout(
            std::time::Duration::from_secs(10),
            LocalBackend.copy_private_window(&files, ctx),
        )
        .await??;
        assert_eq!(prefix.len(), conflict + 1, "wrong prefix for conflict {conflict}");
        assert!(prefix[conflict].is_err(), "conflict {conflict} reported success");
        for (index, result) in prefix.into_iter().take(conflict).enumerate() {
            result?;
            assert_eq!(
                fs::read(dst.join(index.to_string()))?,
                [u8::try_from(index)?; 4096],
                "out of order at {index}"
            );
        }
        assert_eq!(fs::read(existing)?, b"preserve", "conflict overwritten at {conflict}");
        assert_eq!(fs::read_dir(dst)?.count(), conflict + 1, "published past {conflict}");
    }
    Ok(())
}
