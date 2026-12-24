//! Reproduce listings failing between delivery and worker teardown.
use hics_fm_core::DirGeneration;
use hics_fm_vfs::{CopyPause, DirStream, DirectoryBatch, OpContext, PauseStatus, VfsError};
use std::{sync::Arc, time::Duration};
use tokio::{
    sync::mpsc,
    time::{Instant, advance},
};

fn context() -> OpContext {
    OpContext::new(DirGeneration(1))
}
fn batch() -> DirectoryBatch {
    DirectoryBatch::new(DirGeneration(1), vec![], false)
}
type Test = Result<(), Box<dyn std::error::Error>>;

#[tokio::test(start_paused = true)]
async fn failed_producer_after_partial_batch_never_looks_like_clean_eof() -> Test {
    let (tx, rx) = mpsc::channel(1);
    tx.try_send(Ok(batch()))?;
    let worker = tokio::spawn(async move {
        let _hold = tx;
        std::panic::resume_unwind(Box::new("fixture"));
    });
    let mut stream = DirStream::new(rx, context(), worker);
    assert!(
        matches!(stream.next().await, Some(Ok(_))),
        "partial result missing before worker panic"
    );
    let Some(Err(error)) = stream.next().await else {
        return Err("panic was silently interpreted as EOF".into());
    };
    assert_eq!(error.code(), "vfs.worker");
    assert!(
        matches!(&error, VfsError::WorkerFailure { op: "directory.next", .. }),
        "directory.next must preserve the worker failure: {error:?}"
    );
    let cause = std::error::Error::source(&error)
        .and_then(|source| source.downcast_ref::<tokio::task::JoinError>())
        .ok_or("directory producer lost the native join failure")?;
    assert!(cause.is_panic(), "directory.next lost panic: {cause:?}");
    assert!(stream.next().await.is_none(), "worker failure was delivered twice");
    stream.close().await?;
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn explicit_close_preserves_the_failed_worker_cause() -> Test {
    let (tx, rx) = mpsc::channel(1);
    let worker = tokio::spawn(async move {
        let _hold = tx;
        std::panic::resume_unwind(Box::new("close fixture"));
    });
    let error =
        DirStream::new(rx, context(), worker).close().await.err().ok_or("close lost panic")?;
    assert!(
        matches!(&error, VfsError::WorkerFailure { op: "directory.close", .. }),
        "directory.close must preserve the worker failure: {error:?}"
    );
    let cause = std::error::Error::source(&error)
        .and_then(|source| source.downcast_ref::<tokio::task::JoinError>())
        .ok_or("close lost join cause")?;
    assert!(cause.is_panic(), "directory.close lost panic: {cause:?}");
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn early_channel_close_cannot_bypass_first_batch_timeout() -> Test {
    let (tx, rx) = mpsc::channel(1);
    let ctx = context();
    let token = ctx.cancellation.clone();
    let worker = tokio::spawn(async move {
        drop(tx);
        token.cancelled().await;
    });
    let mut stream = DirStream::new(rx, ctx, worker);
    assert!(
        matches!(stream.next().await, Some(Err(VfsError::Timeout))),
        "channel close bypassed first batch deadline"
    );
    stream.close().await?;
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn delayed_stream_gets_its_full_first_batch_budget() -> Test {
    advance(Duration::from_secs(8)).await;
    let (tx, rx) = mpsc::channel(1);
    let worker = tokio::spawn(async move {
        advance(Duration::from_millis(300)).await;
        assert!(
            tx.send(Ok(batch())).await.is_ok(),
            "receiver closed before the first budget expired"
        );
    });
    let mut stream = DirStream::new(rx, context(), worker);
    assert!(
        matches!(stream.next().await, Some(Ok(_))),
        "prior clock advance consumed the new budget"
    );
    assert!(stream.next().await.is_none(), "normal producer did not finish cleanly");
    stream.close().await?;
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn terminal_backend_error_stops_producer_even_when_stream_is_retained() -> Test {
    let (tx, rx) = mpsc::channel(1);
    tx.try_send(Err(VfsError::InvalidInput("fixture".into())))?;
    let ctx = context();
    let token = ctx.cancellation.clone();
    let worker = tokio::spawn(async move {
        tx.closed().await;
    });
    let mut stream = DirStream::new(rx, ctx, worker);
    assert!(
        matches!(stream.next().await, Some(Err(VfsError::InvalidInput(_)))),
        "backend error was lost"
    );
    assert!(token.is_cancelled(), "failed producer still has a live token");
    stream.close().await?;
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn queued_batch_cannot_escape_an_expired_total_deadline() -> Test {
    let mut ctx = context();
    ctx.deadline = Some((Instant::now() + Duration::from_secs(2)).into_std());
    let (tx, rx) = mpsc::channel(2);
    tx.try_send(Ok(batch()))?;
    tx.try_send(Ok(batch()))?;
    let worker = tokio::spawn(async move {
        tx.closed().await;
    });
    let mut stream = DirStream::new(rx, ctx, worker);
    assert!(
        matches!(stream.next().await, Some(Ok(_))),
        "first batch missing before absolute deadline"
    );
    advance(Duration::from_secs(3)).await;
    assert!(
        matches!(stream.next().await, Some(Err(VfsError::Timeout))),
        "buffered data won over total timeout"
    );
    assert!(stream.next().await.is_none(), "late rows after timeout");
    stream.close().await?;
    Ok(())
}

fn parked() -> (OpContext, Arc<CopyPause>) {
    let mut ctx = context();
    let pause = Arc::new(CopyPause::default());
    pause.request(true);
    ctx.copy_pause = Some(pause.clone());
    ctx.deadline = Some((Instant::now() + Duration::from_secs(5)).into_std());
    (ctx, pause)
}

#[tokio::test(start_paused = true)]
async fn paused_copy_times_out_and_releases_acknowledgement() {
    let (ctx, pause) = parked();
    assert!(
        matches!(ctx.copy_step().await, Err(VfsError::Timeout)),
        "paused copy did not time out"
    );
    assert_eq!(pause.status(), PauseStatus::Requested);
}

#[tokio::test(start_paused = true)]
async fn cancellation_wins_over_simultaneous_resume_and_timeout() -> Test {
    let (ctx, pause) = parked();
    let child = ctx.child();
    let mut task = Box::pin(child.copy_step());
    std::future::poll_fn(|cx| {
        assert!(task.as_mut().poll(cx).is_pending(), "copy did not park at a safe boundary");
        std::task::Poll::Ready(())
    })
    .await;
    assert_eq!(pause.status(), PauseStatus::Paused);
    tokio::time::advance(Duration::from_secs(5)).await;
    ctx.cancellation.cancel();
    pause.request(false);
    assert!(
        matches!(task.await, Err(VfsError::Cancelled)),
        "resume or timeout won over user cancellation"
    );
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn dropping_a_receive_during_worker_join_preserves_ownership() -> Test {
    let (tx, rx) = mpsc::channel(1);
    drop(tx);
    let ctx = context();
    let token = ctx.cancellation.clone();
    let worker = tokio::spawn(async move {
        token.cancelled().await;
    });
    let mut stream = DirStream::new(rx, ctx.clone(), worker);
    tokio::select! {
        biased;
        result=stream.next()=>return Err(format!("premature EOF: {result:?}").into()),
        ()=tokio::task::yield_now()=>{}
    }
    ctx.cancellation.cancel();
    assert!(
        matches!(stream.next().await, Some(Err(VfsError::Cancelled))),
        "abandoned receive lost the cancellation token"
    );
    stream.close().await?;
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn cancelled_listing_never_publishes_buffered_rows() -> Test {
    let (tx, rx) = mpsc::channel(2);
    tx.try_send(Ok(batch()))?;
    tx.try_send(Ok(batch()))?;
    let ctx = context();
    let worker = tokio::spawn(async move {
        tx.closed().await;
    });
    let mut stream = DirStream::new(rx, ctx.child(), worker);
    assert!(matches!(stream.next().await, Some(Ok(_))), "first batch missing before cancellation");
    ctx.cancellation.cancel();
    assert!(
        matches!(stream.next().await, Some(Err(VfsError::Cancelled))),
        "cached row delivered after cancellation"
    );
    assert!(stream.next().await.is_none(), "cancelled stream failed to terminate");
    stream.close().await?;
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn queued_blocking_request_cannot_mutate_after_parent_cancellation() -> Test {
    let ctx = context();
    let (tx, rx) = tokio::sync::oneshot::channel();
    let request = hics_fm_vfs::blocking::run(ctx.clone(), move |_| Ok(tx.send(42)));
    ctx.cancellation.cancel();
    assert!(
        matches!(request.await, Err(VfsError::Cancelled)),
        "cancelled blocking request returned a result"
    );
    assert!(rx.await.is_err(), "blocking closure ran after cancellation");
    Ok(())
}
