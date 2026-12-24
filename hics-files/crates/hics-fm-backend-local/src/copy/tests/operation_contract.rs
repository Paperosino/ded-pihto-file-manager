//! Exercise the real buffered path. The external runner controls only test processes.
use super::*;
use hics_fm_vfs::CopyProgress;
use std::io::Write;
use std::sync::Arc;

const LENGTH: usize = 10 * BUFFER;

#[test]
fn cancel_at_10_50_90() -> TestResult {
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("input");
    let dst = dir.path().join("output");
    let data = vec![0x4b; LENGTH];
    std::fs::write(&src, &data)?;
    for cutoff in [1, 5, 9] {
        let mut cx = context();
        let progress = Arc::new(CopyProgress::default());
        cx.copy_progress = Some(progress.clone());
        let mut policy = options();
        policy.preserve_sparse = false;
        let mut chunks = 0;
        let result = copy_inner(&uri(&src)?, &uri(&dst)?, policy, None, &cx, |point| {
            if point == Checkpoint::Chunk(CopyMethod::Buffered) {
                chunks += 1;
                if chunks == cutoff {
                    cx.cancellation.cancel();
                }
            }
        });
        assert!(
            matches!(result, Err(VfsError::Cancelled)),
            "unexpected result at chunk {cutoff}: {result:?}"
        );
        assert_eq!(chunks, cutoff);
        assert_eq!(progress.snapshot().logical_bytes, u64::try_from(cutoff * BUFFER)?);
        assert_eq!(std::fs::read(&src)?, data);
        for entry in std::fs::read_dir("/proc/self/fd")? {
            match std::fs::read_link(entry?.path()) {
                Ok(path) => {
                    assert!(!path.starts_with(dir.path()), "descriptor leak at {cutoff}: {path:?}")
                },
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error.into()),
            }
        }
        assert_eq!(
            std::fs::read_dir(dir.path())?.count(),
            1,
            "staging or output leaked at {cutoff}"
        );
    }
    Ok(())
}

#[test]
fn operation_checkpoint_worker() -> TestResult {
    let dir = tempfile::tempdir()?;
    let mode = std::env::var("HICS_FM_OPERATION_PROBE").unwrap_or_default();
    let root = if mode.is_empty() {
        dir.path().to_path_buf()
    } else {
        let path = std::path::PathBuf::from(
            std::env::var_os("HICS_FM_OPERATION_ROOT").ok_or("missing private root")?,
        );
        if !path.is_absolute() || !path.starts_with(std::env::temp_dir()) {
            return Err("worker needs a private disk fixture".into());
        }
        path
    };
    let src = root.join("input");
    let dst = root.join("output");
    if mode.is_empty() {
        File::create_new(&src)?.write_all(&vec![0x4b; LENGTH])?;
    }
    let mut cx = context();
    let progress = Arc::new(CopyProgress::default());
    cx.copy_progress = Some(progress.clone());
    let mut policy = options();
    policy.preserve_sparse = false;
    let mut chunks = 0;
    let result = copy_inner(&uri(&src)?, &uri(&dst)?, policy, roomy(), &cx, |point| {
        if point == Checkpoint::Chunk(CopyMethod::Buffered) {
            chunks += 1;
        }
        if (mode == "interrupt" && chunks == 5 && matches!(point, Checkpoint::Chunk(_)))
            || (mode == "race" && point == Checkpoint::BeforePublish)
        {
            println!("READY {chunks}");
            let mut line = String::new();
            if std::io::stdin().read_line(&mut line).is_err() || line != "publish\n" {
                cx.cancellation.cancel();
            }
        }
    });
    match (mode.as_str(), result) {
        ("full", Err(VfsError::NoSpace { uri: failed, source, quota: false, needed: None })) => {
            assert_eq!(failed, uri(&dst)?);
            assert_eq!(source.raw_os_error(), Some(libc::ENOSPC));
            assert_eq!(progress.snapshot().logical_bytes, 2 * BUFFER as u64);
            assert_eq!(chunks, 2);
            assert_eq!(std::fs::read_dir(&root)?.count(), 1, "partial output survived ENOSPC");
            println!("REFUSED ENOSPC");
        },
        ("race", Err(VfsError::Io { source, .. })) => {
            assert_eq!(source.raw_os_error(), Some(libc::EEXIST));
            println!("REFUSED EEXIST");
        },
        ("" | "race" | "restart", Ok(receipt)) => {
            assert_eq!(receipt.logical_bytes, LENGTH as u64);
            assert_eq!(std::fs::read(src)?, std::fs::read(dst)?);
            println!("PUBLISHED");
        },
        (case, other) => return Err(format!("unexpected {case} outcome {other:?}").into()),
    }
    Ok(())
}

#[test]
fn fuzz_paths() -> TestResult {
    use hics_fm_core::EntryName;
    let root = tempfile::tempdir()?;
    let src = root.path().join("source");
    std::fs::write(&src, b"raw")?;
    for raw in [vec![0xff, b'\n'], vec![b'x'; 255]] {
        let name = EntryName::new(raw.clone())?;
        let dst = root.path().join(std::ffi::OsStr::from_bytes(name.as_bytes()));
        copy_inner(&uri(&src)?, &uri(&dst)?, options(), roomy(), &context(), |_| {})?;
        assert_eq!(std::fs::read(&dst)?, b"raw");
        assert_eq!(dst.file_name().ok_or("missing leaf")?.as_bytes(), raw);
    }
    for invalid in [b"..".as_slice(), b"/", b"a/b", b"\0"] {
        assert!(EntryName::new(invalid.to_vec()).is_err(), "accepted {invalid:?}");
    }
    Ok(())
}

#[test]
fn measured_copy_syncs_only_in_strict_mode() -> TestResult {
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("input");
    std::fs::write(&src, b"content")?;
    for strict in [false, true] {
        let dst = dir.path().join(strict.to_string());
        let mut policy = options();
        policy.strict_durability = strict;
        let mut syncs = 0;
        copy_inner(&uri(&src)?, &uri(&dst)?, policy, None, &context(), |point| {
            if point == Checkpoint::Synced {
                syncs += 1;
            }
        })?;
        assert_eq!(syncs, usize::from(strict));
        assert_eq!(std::fs::read(dst)?, b"content");
    }
    Ok(())
}
