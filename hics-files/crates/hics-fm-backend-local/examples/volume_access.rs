//! Test read-only error classification and live loss notifications in a private namespace.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{OpContext, VfsBackend, VfsError, mounts};
use std::{os::unix::ffi::OsStrExt, path::PathBuf, time::Duration};
fn context() -> OpContext {
    OpContext::new(DirGeneration(1))
}
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = PathBuf::from(std::env::args_os().nth(1).ok_or("missing fixture")?);
    let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
    let target = Uri::from_absolute_bytes(path.join("new").as_os_str().as_bytes())?;
    let space = LocalBackend.filesystem_space(&uri, context()).await?;
    assert!(space.read_only, "did not report MS_RDONLY");
    let result = LocalBackend.mkdir(&target, 0o700, context()).await;
    assert!(
        matches!(result,Err(VfsError::ReadOnly{uri,source}) if uri==target && source.raw_os_error()==Some(libc::EROFS)),
        "missing EROFS"
    );
    println!("PASS mount read-only");
    let mut first = mounts::VolumeWatch::subscribe(&uri).await.ok_or("no mount")?;
    let mut second = mounts::VolumeWatch::subscribe(&target).await.ok_or("no descendant")?;
    let mut host =
        mounts::VolumeWatch::subscribe(&Uri::parse("file:///")?).await.ok_or("no root")?;
    let (send, ready) = tokio::sync::oneshot::channel();
    let monitor = tokio::spawn(hics_fm_backend_local::monitor_namespace(Some(send)));
    tokio::time::timeout(Duration::from_secs(5), ready).await??;
    // The listener reloads the table on initial registration and after kernel notification.
    let status = std::process::Command::new("umount").arg(path).status()?;
    if !status.success() {
        return Err("umount failed".into());
    }
    tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(first.detached(), second.detached());
    })
    .await?;
    assert!(
        tokio::time::timeout(Duration::from_millis(100), host.detached()).await.is_err(),
        "unrelated tab marked disconnected"
    );
    assert!(!monitor.is_finished(), "kernel monitor stopped");
    monitor.abort();
    println!("PASS detached tabs");
    Ok(())
}
