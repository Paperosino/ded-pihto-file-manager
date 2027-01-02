//! Stop an admitted volume request before the filesystem thread is released.
use super::*;

#[test]
fn hard_refresh_stop_retires_volume_worker_and_allows_retry()
-> Result<(), Box<dyn std::error::Error>> {
    use std::os::unix::ffi::OsStrExt;
    use std::time::Duration;
    use tokio::time::timeout;
    let root = tempfile::tempdir()?;
    let uri = Uri::from_absolute_bytes(root.path().as_os_str().as_bytes())?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .max_blocking_threads(1)
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let limit = Duration::from_secs(2);
        // Keep the real filesystem query pending without sleeping or mocking its token.
        let (release, gate) = std::sync::mpsc::channel();
        let (entered, busy) = tokio::sync::oneshot::channel();
        let held = tokio::task::spawn_blocking(move || {
            assert!(entered.send(()).is_ok(), "blocking queue observer disappeared");
            gate.recv_timeout(Duration::from_secs(10))
        });
        timeout(limit, busy).await??;
        let mut model = FolderModelRust::default();
        let initial = model.begin_volume_probe();
        model.uri = Some(uri.clone());
        model.refreshing = true;
        let context = model.begin_volume_probe();
        assert!(initial.cancellation.is_cancelled(), "old reader survived refresh");
        let token = context.cancellation.clone();
        let (started, ready) = tokio::sync::oneshot::channel();
        let target = uri.clone();
        let worker = tokio::spawn(async move {
            let read = read_volume_space(&target, context);
            tokio::pin!(read);
            tokio::select! {
                biased;
                result = &mut read => return result,
                () = std::future::ready(()) => {},
            }
            assert!(started.send(()).is_ok(), "probe owner disappeared");
            read.await
        });
        timeout(limit, ready).await??;
        model.refresh_cancellation.cancel();
        let result = timeout(limit, worker).await??;
        assert!(matches!(result, Err(VfsError::Cancelled)), "worker did not stop");
        assert!(
            !model.volume_probe_current(&token, &uri, (model.generation, 1), 1),
            "late space reply accepted"
        );
        assert!(!model.cancellation.is_cancelled(), "refresh stop revoked the listing");
        release.send(())?;
        held.await??;
        model.refresh_cancellation = CancellationToken::new();
        let retry = model.begin_volume_probe();
        let space = timeout(limit, read_volume_space(&uri, retry.clone())).await??;
        assert!(space.allocation_unit > 0, "fresh lookup did not return filesystem space");
        retry.check()?;
        drop(model);
        assert!(retry.cancellation.is_cancelled(), "destroyed owner retained its reader");
        Ok(())
    })
}

#[test]
fn volume_reply_rechecks_uri_within_one_generation() -> Result<(), Box<dyn std::error::Error>> {
    let source = Uri::parse("file:///previous")?;
    let mut model = FolderModelRust::default();
    model.generation += 1;
    model.uri = Some(source.clone());
    let probe = model.begin_volume_probe();
    let request = (model.generation, 7);
    let current = |state: &FolderModelRust| {
        state.volume_probe_current(&probe.cancellation, &source, request, 7)
    };
    assert!(current(&model), "matching location rejected before notification");
    // Simulate synchronous URI installation without a new token, generation or cache epoch.
    model.uri = Some(Uri::parse("file:///next")?);
    probe.check()?;
    assert!(!current(&model), "old location accepted after notification");
    model.uri = None;
    assert!(!current(&model), "reply accepted without a location");
    Ok(())
}
