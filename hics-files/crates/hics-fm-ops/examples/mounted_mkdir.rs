//! Test only in the private mount namespace of qa/mounted-mkdir/run.sh.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_ops::{Journal, Limits, Mutation, OperationEngine, OperationError};
use hics_fm_vfs::{CopyPause, Follow, OpContext, PauseStatus, StatSync, VfsBackend, VfsError};
use std::{
    os::unix::ffi::OsStrExt,
    process::ExitCode,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::time::{sleep, timeout};

fn main() -> ExitCode {
    if let Some(code) = hics_fm_backend_local::mounted_read_process() {
        return code;
    }
    std::process::Termination::report(run())
}
fn run() -> Result<(), Box<dyn std::error::Error>> {
    tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(exercise())
}

async fn exercise() -> Result<(), Box<dyn std::error::Error>> {
    let base = std::path::PathBuf::from(std::env::args_os().nth(1).ok_or("missing fixture")?);
    if !base.is_absolute() {
        return Err("absolute fixture required".into());
    }
    let mount = base.join("mount");
    let parent = Uri::from_absolute_bytes(mount.as_os_str().as_bytes())?;
    if hics_fm_vfs::mounts::listing_kind(&parent).await
        != Some(hics_fm_vfs::mounts::MountedKind::Fuse)
    {
        return Err("requires private FUSE fixture".into());
    }
    let cx = || OpContext::new(DirGeneration(1));
    let expected = LocalBackend
        .stat(&parent, Follow::NoFollow, StatSync::Refresh, cx())
        .await?
        .local_identity
        .ok_or("no mount identity")?;
    let target = |name: &str| Uri::from_absolute_bytes(mount.join(name).as_os_str().as_bytes());
    let pause = Arc::new(CopyPause::default());
    pause.request(true);
    let mut before = cx();
    before.copy_pause = Some(pause.clone());
    let path = target("before")?;
    let mut pending = LocalBackend.mkdir_checked(&path, 0o700, expected, before.child());
    timeout(Duration::from_secs(3), async {
        while pause.status() != PauseStatus::Paused {
            tokio::select! {
                result=&mut pending=>return Err(format!("early mkdir {result:?}")),
                ()=sleep(Duration::from_millis(10))=>{}
            }
        }
        Ok::<_, String>(())
    })
    .await??;
    before.cancellation.cancel();
    assert!(matches!(pending.await, Err(VfsError::Cancelled)), "pause cancellation not honoured");
    assert!(!base.join("backing/before").try_exists()?, "cancelled mkdir published");
    println!("PASS mkdir cancelled after parent check before authorisation");
    for name in ["success", "sync-error", "cancel", "timeout"] {
        let journal = base.join(name).join("undo.jsonl");
        let engine =
            OperationEngine::open(journal.clone(), Arc::new(LocalBackend), Limits::default())
                .await?;
        let mut context = cx();
        if name == "timeout" {
            context.deadline = Some(Instant::now() + Duration::from_secs(2));
        }
        let mut request = Box::pin(engine.execute(
            Mutation::MkdirChecked {
                target: target(name)?,
                mode: 0o700,
                expected_parent: expected,
            },
            context.child(),
        ));
        let backing = base.join("backing").join(name);
        let delayed = matches!(name, "cancel" | "timeout");
        if delayed {
            timeout(Duration::from_secs(2), async {
                while !backing.try_exists().map_err(|e| e.to_string())? {
                    tokio::select! {
                        result=&mut request=>return Err(format!("early {name}: {result:?}")),
                        ()=sleep(Duration::from_millis(10))=>{}
                    }
                }
                Ok::<_, String>(())
            })
            .await??;
            if name == "cancel" {
                context.cancellation.cancel();
            }
        }
        let result = timeout(Duration::from_secs(4), request).await?;
        if delayed {
            std::fs::write(base.join("backing").join(format!("release-{name}")), b"ok")?;
        }
        timeout(Duration::from_secs(2), async {
            while children()? {
                sleep(Duration::from_millis(10)).await;
            }
            Ok::<_, std::io::Error>(())
        })
        .await??;
        assert!(backing.is_dir(), "missing backing directory {name}");
        if name == "success" {
            result?;
        } else {
            assert!(
                matches!(result, Err(OperationError::Uncertain { .. })),
                "unexpected {name}: {result:?}"
            );
        }
        drop(engine);
        let history = Journal::open(&journal, Limits::default())?;
        let rows = std::fs::read_to_string(&journal)?;
        let first: hics_fm_ops::Event =
            serde_json::from_str(rows.lines().next().ok_or("missing begin")?)?;
        let expected_state = if name == "success" {
            hics_fm_ops::State::Committed
        } else {
            hics_fm_ops::State::Pending
        };
        assert_eq!(
            history.state(first.op),
            Some(expected_state),
            "wrong terminal state for {name}"
        );
        assert_eq!(
            history.unresolved().count(),
            usize::from(name != "success"),
            "wrong journal outcome {name}"
        );
        println!("PASS mkdir {name} backing directory and reopened journal");
    }
    Ok(())
}

fn children() -> std::io::Result<bool> {
    for task in std::fs::read_dir("/proc/self/task")? {
        match std::fs::read_to_string(task?.path().join("children")) {
            Ok(pids) if !pids.trim().is_empty() => return Ok(true),
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            _ => {},
        }
    }
    Ok(false)
}
