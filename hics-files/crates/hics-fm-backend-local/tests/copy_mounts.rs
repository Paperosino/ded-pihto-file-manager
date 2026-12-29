//! Keep the process-wide synthetic mount reader isolated from other test binaries.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{CopyFileOptions, CopyProgress, OpContext, VfsBackend, mounts};
use std::{fs, path::Path, sync::Arc};

fn uri(path: &Path) -> Result<Uri, hics_fm_core::UriError> {
    Uri::from_absolute_bytes(path.as_os_str().as_encoded_bytes())
}

#[tokio::test]
async fn private_window_declines_foreign_second_source_before_any_publication()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let dst = root.join("out");
    fs::create_dir(&dst)?;
    fs::write(root.join("a"), b"first")?;
    fs::write(root.join("b"), b"second")?;
    let mut table = b"1 0 8:1 / / rw - ext4 /dev/local rw\n".to_vec();
    let kinds = ["vfat", "exfat", "ntfs3", "ntfs", "nfs4", "cifs", "fuse.sshfs", "ext4"];
    for (i, kind) in kinds.iter().enumerate() {
        let path = root.join(kind);
        fs::create_dir(&path)?;
        fs::write(path.join("item"), b"second")?;
        let point = path
            .to_str()
            .ok_or("non-UTF8 fixture root")?
            .replace('\\', "\\134")
            .replace(' ', "\\040")
            .replace('\t', "\\011")
            .replace('\n', "\\012");
        let row = format!("{} 1 9:{i} / {point} rw - {kind} /dev/other rw\n", i + 2);
        table.extend_from_slice(row.as_bytes());
    }
    static TABLE: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    TABLE.set(table).map_err(|_| "duplicate table")?;
    mounts::install_reader(|| TABLE.get().cloned().ok_or_else(|| std::io::Error::other("table")));
    let mut ctx = OpContext::new(DirGeneration(1));
    ctx.batch_directory = Some((uri(&dst)?, Arc::new(fs::File::open(&dst)?)));
    let mut requests = [
        (uri(&root.join("a"))?, uri(&dst.join("first"))?),
        (uri(&root.join("b"))?, uri(&dst.join("second"))?),
    ];
    let plan = mounts::cached_plan()?;
    for kind in kinds {
        let source = root.join(kind).join("item");
        let volume = plan.at(&source).ok_or("missing fixture volume")?;
        assert_eq!(volume.key.filesystem, kind.as_bytes());
        if kind == "ext4" {
            mounts::mark(volume.key.mount, Some(mounts::MountIssue::Disconnected));
        }
        requests[1].0 = uri(&source)?;
        let result = LocalBackend.copy_private_window(&requests, ctx.child()).await?;
        assert!(result.is_empty(), "accepted mixed window for {kind}: {result:?}");
        assert_eq!(fs::read_dir(&dst)?.count(), 0, "published prefix for {kind}");
        ctx.check()?;
    }
    // A decline leaves the original selection usable by the individual path.
    let mut fallback = ctx.child();
    fallback.batch_directory = None;
    let progress = Arc::new(CopyProgress::default());
    fallback.copy_progress = Some(progress.clone());
    requests[1].0 = uri(&root.join("ntfs3/item"))?;
    for (from, to) in &requests {
        let options = CopyFileOptions::private_data();
        LocalBackend.copy_file(from, to, options, fallback.child()).await?;
    }
    assert_eq!(progress.snapshot().attempt, 2);
    assert_eq!(fs::read(dst.join("first"))?, b"first");
    assert_eq!(fs::read(dst.join("second"))?, b"second");
    requests[1].0 = uri(&root.join("b"))?;
    for (index, (_, to)) in requests.iter_mut().enumerate() {
        *to = uri(&dst.join(index.to_string()))?;
    }
    let control = LocalBackend.copy_private_window(&requests, ctx).await?;
    assert!(matches!(control.as_slice(), [Ok(_), Ok(_)]), "local control: {control:?}");
    assert_eq!(fs::read(dst.join("0"))?, b"first");
    assert_eq!(fs::read(dst.join("1"))?, b"second");
    Ok(())
}
