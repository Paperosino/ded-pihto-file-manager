//! REQ-ENG-065. Exercise the private refresh flight, not a shared row revision.
use super::super::{Prepared, run_helper_observed};
use super::*;
use tokio::sync::oneshot;

type TestResult = Result<(), Box<dyn std::error::Error>>;

async fn refresh(
    cancel: &CancellationToken,
    deadline: Instant,
    work: impl FnOnce(Uri, CancellationToken) -> Reply + Send + 'static,
) -> Reply {
    let (lane, revision) = dispatch(PreviewMode::RefreshThumbnail, "unchanged-row");
    assert!(lane == Priority::Visible, "refresh lost visible admission");
    assert!(revision.is_none(), "refresh accidentally joined an existing row");
    let uri = Uri::parse("file:///refresh-cancellation.png").map_err(|_| "fixture URI")?;
    run(uri, cancel, deadline, lane, revision, work).await
}

fn image(id: &str) -> Reply {
    Ok(PreparedReply { prepared: Ok(Prepared::Image(id.into())), isolation: String::new() })
}

async fn retry() -> TestResult {
    let fresh = CancellationToken::new();
    let result = refresh(&fresh, Instant::now() + Duration::from_secs(5), |_, token| {
        if token.is_cancelled() {
            return Err("inherited cancellation");
        }
        image("fresh")
    })
    .await?;
    assert_eq!(result.prepared?, Prepared::Image("fresh".into()), "retry received stale pixels");
    Ok(())
}

#[tokio::test]
async fn refresh_cancel_queued_releases_flight_and_retries() -> TestResult {
    let _queue = tests::LIVE_QUEUE.lock().await;
    let deadline = Instant::now() + Duration::from_secs(5);
    let hold = CancellationToken::new();
    let mut tickets = Vec::new();
    for _ in 0..crate::pools::thumbs() {
        tickets.push(schedule::acquire(Priority::Visible, false, &hold, deadline).await?);
    }
    let stop = CancellationToken::new();
    let (started, observed) = oneshot::channel();
    let job = refresh(&stop, deadline, move |_, _| {
        let _ = started.send(());
        image("stale")
    });
    tokio::pin!(job);
    // Poll to registration with every decoder slot occupied. No new subscriber
    // is created by observing the sender, so tx.closed() remains meaningful.
    tokio::select! {
        biased;
        _ = &mut job => return Err("refresh completed while all slots were held".into()),
        () = std::future::ready(()) => {}
    }
    let (key, sender) = {
        let jobs = crate::worker::lock(&JOBS);
        let mut pending = jobs.iter().filter(|(k, _)| k.starts_with("refresh:"));
        let (key, sender) = pending.next().ok_or("missing private flight")?;
        assert!(pending.next().is_none(), "unexpected second private flight");
        (key.clone(), sender.clone())
    };
    tokio::task::yield_now().await;
    assert_eq!(sender.receiver_count(), 1, "unexpected subscribers on private refresh");
    stop.cancel();
    assert_eq!(job.await.err(), Some("cancelled"), "queued cancellation lost");
    // The work closure owns the sender. A closed channel before capacity
    // returns proves that the dispatcher dropped the closure without running it.
    assert!(
        tokio::time::timeout(Duration::from_secs(1), observed).await?.is_err(),
        "cancelled decode started while waiting for capacity"
    );
    assert!(!crate::worker::lock(&JOBS).contains_key(&key), "cancelled refresh key leaked");
    assert!(sender.borrow().is_none(), "queued work published a reply");
    drop(tickets);
    retry().await
}

#[tokio::test]
async fn refresh_cancel_running_reaps_helper_and_discards_late_image() -> TestResult {
    let _queue = tests::LIVE_QUEUE.lock().await;
    let root = tempfile::tempdir()?;
    let gate = root.path().join("gate");
    rustix::fs::mkfifoat(rustix::fs::CWD, gate.as_path(), rustix::fs::Mode::RUSR)?;
    let input = tempfile::tempfile()?;
    let deadline = Instant::now() + Duration::from_secs(5);
    let stop = CancellationToken::new();
    let (started, pid) = oneshot::channel();
    let (done, outcome) = oneshot::channel();
    let job = refresh(&stop, deadline, move |_, token| {
        // A FIFO without a writer keeps a real child alive until ChildGuard reaps it.
        let result = run_helper_observed(
            &input,
            std::path::Path::new("/bin/cat"),
            &token,
            deadline,
            false,
            &[gate.to_str().ok_or("fixture path")?],
            |id| {
                let _ = started.send(id);
            },
        );
        let _ = done.send((result.err(), token.is_cancelled()));
        // Deliberately model a decoder that returned stale data despite cancellation.
        image("stale")
    });
    tokio::pin!(job);
    let raw = tokio::select! {
        _ = &mut job => return Err("refresh returned before helper PID".into()),
        id = pid => id?,
    };
    let id = rustix::process::Pid::from_raw(i32::try_from(raw)?).ok_or("invalid helper PID")?;
    rustix::process::test_kill_process(id)?;
    stop.cancel();
    assert_eq!(job.await.err(), Some("cancelled"), "cancelled subscriber received pixels");
    let result = tokio::time::timeout(Duration::from_secs(1), outcome).await??;
    assert_eq!(result, (Some("cancelled"), true), "helper missed worker cancellation");
    assert_eq!(
        rustix::process::test_kill_process(id),
        Err(rustix::io::Errno::SRCH),
        "refresh left a live or unreaped helper"
    );
    retry().await
}
