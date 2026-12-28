//! Exercise the real annotation supervisor, pin and journal. Only the stalled
//! provider and its side effect (a private marker) are simulated.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_ops::{Limits, MetadataRefusal, OperationEngine, OperationError};
use hics_fm_vfs::{OpContext, VfsError};
use std::{
    fs::{self, Metadata},
    os::unix::{ffi::OsStrExt, fs::MetadataExt, net::UnixStream},
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{net::UnixListener, time::timeout};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

fn worker(
    bytes: &[u8],
    admit: &mut dyn FnMut(&Metadata) -> bool,
) -> std::result::Result<(), Option<MetadataRefusal>> {
    let (dir, case, secret): (PathBuf, String, String) =
        serde_json::from_slice(bytes).map_err(|_| None)?;
    if std::env::args_os().any(|arg| arg.to_string_lossy().contains(&secret)) {
        return Err(None);
    }
    let file = fs::File::open(dir.join("file")).map_err(|_| None)?;
    if !case.starts_with("before") {
        if !admit(&file.metadata().map_err(|_| None)?) {
            return Err(Some(MetadataRefusal::Conflict));
        }
        if case == "denied" {
            return Err(Some(MetadataRefusal::NfsMetadataDenied));
        }
        fs::write(dir.join("applied"), secret).map_err(|_| None)?;
        if case == "success" {
            return Ok(());
        }
    }
    let _alive = UnixStream::connect(dir.join("ready")).map_err(|_| None)?;
    loop {
        std::thread::park();
    }
}

fn main() -> Result<()> {
    if let Some(code) = OperationEngine::metadata_process(worker) {
        return if code == std::process::ExitCode::SUCCESS {
            Ok(())
        } else {
            Err("annotation worker failed".into())
        };
    }
    std::thread::Builder::new()
        .name("annotation-probe".into())
        .spawn(|| -> Result<()> {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
            for case in [
                "success",
                "denied",
                "before-cancel",
                "before-timeout",
                "after-cancel",
                "after-timeout",
            ] {
                rt.block_on(probe(case)).map_err(|error| format!("{case}: {error}"))?;
            }
            Ok(())
        })?
        .join()
        .map_err(|_| "annotation probe failed")?
}

async fn probe(case: &str) -> Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("file");
    let journal = root.path().join("state/operations");
    fs::write(&path, b"original")?;
    let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
    let meta = path.metadata()?;
    let expected = (libc::major(meta.dev()), libc::minor(meta.dev()), meta.ino());
    let engine =
        OperationEngine::open(journal.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    let secret = "private annotation bytes";
    let request = serde_json::to_vec(&(root.path(), case, secret))?;
    let mut cx = OpContext::new(DirGeneration(1));
    cx.deadline = Some(Instant::now() + Duration::from_secs(2));
    let token = cx.cancellation.clone();
    let stall = case.contains('-');
    let after = case.starts_with("after");
    let cancel = case.ends_with("cancel");
    let watch = async {
        if stall {
            let listener = UnixListener::bind(root.path().join("ready"))?;
            let (peer, _) = listener.accept().await?;
            let pid = peer.peer_cred()?.pid().ok_or("missing pid")?;
            assert_ne!(u32::try_from(pid)?, std::process::id());
            let text = fs::read_to_string(&journal)?;
            assert_eq!(text.lines().count(), usize::from(after));
            if after {
                assert_eq!(
                    fs::read_to_string(root.path().join("applied"))?,
                    secret,
                    "fixture mutation: {case}"
                );
            } else {
                hics_fm_test_fs::assert_absent!(root.path().join("applied"));
            }
            if cancel {
                token.cancel();
            }
            loop {
                peer.readable().await?;
                match peer.try_read(&mut [0]) {
                    Ok(0) => break,
                    Ok(_) => return Err("unexpected bytes on liveness socket".into()),
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {},
                    Err(error) => return Err(error.into()),
                }
            }
        }
        Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
    };
    let (observed, result) = timeout(Duration::from_secs(5), async {
        tokio::join!(biased;watch,engine.edit_mounted_metadata(uri.clone(),cx,expected,request))
    })
    .await?;
    observed?;
    let text = fs::read_to_string(&journal)?;
    assert!(!text.contains(secret), "private value in journal");
    assert_eq!(fs::read(&path)?, b"original");
    if stall && after {
        assert!(
            matches!(result, Err(OperationError::Uncertain { .. })),
            "unknown outcome was settled"
        );
        assert_eq!(text.lines().count(), 1);
        let blocked = engine.edit_metadata(uri, OpContext::new(DirGeneration(2)), |_| Ok(())).await;
        assert!(matches!(blocked, Err(OperationError::RecoveryRequired)), "not paused");
    } else if stall {
        assert!(
            matches!(
                (cancel, result),
                (true, Err(OperationError::Backend(VfsError::Cancelled)))
                    | (false, Err(OperationError::Backend(VfsError::Timeout)))
            ),
            "incorrect interruption"
        );
        assert!(text.is_empty(), "unexpected metadata intent before grant: {case}");
    } else if case == "denied" {
        assert!(matches!(result, Ok(Err(MetadataRefusal::NfsMetadataDenied))), "lost NFS denial");
        assert!(text.contains("metadata.nfs_server_denied"), "missing durable NFS refusal");
        hics_fm_test_fs::assert_absent!(root.path().join("applied"));
    } else {
        assert!(matches!(result, Ok(Ok(()))), "successful edit failed");
        assert_eq!(fs::read_to_string(root.path().join("applied"))?, secret);
        assert_eq!(text.lines().count(), 3);
    }
    println!("PASS supervised annotation {case}");
    Ok(())
}
