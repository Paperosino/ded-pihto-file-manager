//! Local private copies in CI, real read-only samples in the explicit guest profile.
use hics_fm_backend_local::{LocalBackend, batch_directory};
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{CopyFileOptions, CopyProgress, OpContext, VfsBackend, mounts, resolution};
use rustix::fs::{AtFlags, OFlags, StatxFlags, statx};
use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::Arc,
};

fn uri(path: &Path) -> Result<Uri, hics_fm_core::UriError> {
    Uri::from_absolute_bytes(path.as_os_str().as_encoded_bytes())
}

fn volume(path: &Path, file: &fs::File) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let mount = statx(file, "", AtFlags::EMPTY_PATH, StatxFlags::MNT_ID)?;
    assert_ne!(mount.stx_mask & StatxFlags::MNT_ID.bits(), 0);
    let plan = mounts::cached_plan()?;
    let actual = plan.volume(mount.stx_mnt_id).ok_or("unidentified mount")?;
    let visible = plan.at(path).ok_or("ambiguous mount")?;
    assert!(actual.key == visible.key, "mount lookup does not match the live handle");
    Ok(actual.key.filesystem.clone())
}

async fn local_control(
    first: &Path,
    second: &Path,
    second_bytes: &[u8],
    dst: &Path,
    ctx: &OpContext,
) -> Result<(), Box<dyn std::error::Error>> {
    let control =
        [(uri(first)?, uri(&dst.join("local-a"))?), (uri(second)?, uri(&dst.join("local-b"))?)];
    let result = LocalBackend.copy_private_window(&control, ctx.child()).await?;
    assert!(matches!(result.as_slice(), [Ok(_), Ok(_)]), "local control: {result:?}");
    for (name, bytes) in [("local-a", b"first".as_slice()), ("local-b", second_bytes)] {
        let copy = dst.join(name);
        let metadata = fs::symlink_metadata(&copy)?;
        assert!(metadata.is_file(), "{name} must be a regular file");
        assert_eq!(metadata.mode() & 0o7777, 0o600, "{name} private mode");
        assert_eq!(fs::read(&copy)?, bytes, "{name} contents");
    }
    Ok(())
}

#[tokio::test]
async fn native_sources_decline_before_local_prefix_and_resume_per_file()
-> Result<(), Box<dyn std::error::Error>> {
    let names = ["HICS_FM_FAT_SAMPLE", "HICS_FM_NTFS_SAMPLE"];
    match std::env::var("HICS_FM_COPY_MOUNTS_GUEST") {
        Err(std::env::VarError::NotPresent)
            if names.iter().all(|n| std::env::var_os(n).is_none()) =>
        {
            let local = tempfile::tempdir()?;
            let first = local.path().join("first");
            let second = local.path().join("second");
            let dst = local.path().join("out");
            fs::create_dir(&dst)?;
            fs::write(&first, b"first")?;
            fs::write(&second, [0x5a; 4096])?;
            let mut ctx = OpContext::new(DirGeneration(1));
            let target = uri(&dst)?;
            let fd = batch_directory(target.clone(), ctx.child()).await.ok_or("local admission")?;
            ctx.batch_directory = Some((target, fd));
            local_control(&first, &second, &[0x5a; 4096], &dst, &ctx).await?;
            assert_eq!(fs::read_dir(dst)?.count(), 2);
            return Ok(());
        },
        Ok(flag) if flag == "1" => {},
        _ => return Err("invalid or incomplete HICS_FM_COPY_MOUNTS_GUEST profile".into()),
    }
    for var in names {
        let path = PathBuf::from(std::env::var_os(var).ok_or(var)?);
        assert!(path.is_absolute(), "{var} must be an absolute path");
        let pin = resolution::endpoint(&path, OFlags::PATH | OFlags::NOFOLLOW)?;
        let meta = pin.metadata()?;
        assert!(meta.is_file(), "fixture must be a regular file");
        assert_eq!(meta.len(), 4096);
        let kind = volume(&path, &pin)?;
        if var == "HICS_FM_FAT_SAMPLE" {
            assert_eq!(kind.as_slice(), b"vfat");
        } else {
            assert!(matches!(kind.as_slice(), b"ntfs" | b"ntfs3"), "native NTFS required");
        }
        let parent = path.parent().ok_or("missing source directory")?;
        let source_dir = resolution::endpoint(parent, OFlags::PATH | OFlags::DIRECTORY)?;
        assert_eq!(volume(parent, &source_dir)?, kind);
        let mut ctx = OpContext::new(DirGeneration(1));
        assert!(
            batch_directory(uri(parent)?, ctx.child()).await.is_none(),
            "foreign directory admitted as a batch destination"
        );
        let local = tempfile::tempdir()?;
        let dst = local.path().join("out");
        fs::create_dir(&dst)?;
        let first = local.path().join("first");
        fs::write(&first, b"first")?;
        let target = uri(&dst)?;
        let handle = batch_directory(target.clone(), ctx.child()).await.ok_or("local admission")?;
        ctx.batch_directory = Some((target, handle));
        let requests = [(uri(&first)?, uri(&dst.join("a"))?), (uri(&path)?, uri(&dst.join("b"))?)];
        let result = LocalBackend.copy_private_window(&requests, ctx.child()).await?;
        assert!(result.is_empty(), "unexpected mixed prefix: {result:?}");
        assert_eq!(fs::read_dir(&dst)?.count(), 0);
        local_control(&first, &first, b"first", &dst, &ctx).await?;
        ctx.batch_directory = None;
        let progress = Arc::new(CopyProgress::default());
        ctx.copy_progress = Some(progress.clone());
        for ((from, to), size) in requests.iter().zip([5, 4096]) {
            let options = CopyFileOptions::private_data();
            let receipt = LocalBackend.copy_file(from, to, options, ctx.child()).await?;
            assert_eq!(receipt.logical_bytes, size);
            assert_eq!(progress.snapshot().logical_bytes, size);
        }
        assert_eq!(progress.snapshot().attempt, 2);
        assert_eq!(fs::read(dst.join("a"))?, b"first");
        assert_eq!(fs::read(dst.join("b"))?, vec![0x5a; 4096]);
        let current = resolution::endpoint(&path, OFlags::PATH | OFlags::NOFOLLOW)?;
        let after = current.metadata()?;
        assert_eq!((after.dev(), after.ino()), (meta.dev(), meta.ino()));
        assert_eq!(volume(&path, &current)?, kind);
        println!("verified {} with two individual copies", String::from_utf8(kind)?);
    }
    Ok(())
}
