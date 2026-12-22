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
    assert!(matches!(stream.next().await, Some(Ok(_))));
    assert!(matches!(stream.next().await, Some(Err(VfsError::Worker(_)))));
    assert!(stream.next().await.is_none());
    stream.close().await?;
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
    assert!(matches!(stream.next().await, Some(Err(VfsError::Timeout))));
    stream.close().await?;
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn delayed_stream_gets_its_full_first_batch_budget() -> Test {
    advance(Duration::from_secs(8)).await;
    let (tx, rx) = mpsc::channel(1);
    let worker = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(tx.send(Ok(batch())).await.is_ok());
    });
    let mut stream = DirStream::new(rx, context(), worker);
    assert!(matches!(stream.next().await, Some(Ok(_))));
    assert!(stream.next().await.is_none());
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
    assert!(matches!(stream.next().await, Some(Err(VfsError::InvalidInput(_)))));
    assert!(token.is_cancelled());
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
    assert!(matches!(stream.next().await, Some(Ok(_))));
    advance(Duration::from_secs(3)).await;
    assert!(matches!(stream.next().await, Some(Err(VfsError::Timeout))));
    assert!(stream.next().await.is_none());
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
    assert!(matches!(ctx.copy_step().await, Err(VfsError::Timeout)));
    assert_eq!(pause.status(), PauseStatus::Requested);
}

#[tokio::test(start_paused = true)]
async fn cancellation_wins_over_simultaneous_resume_and_timeout() -> Test {
    let (ctx, pause) = parked();
    let child = ctx.child();
    let mut task = Box::pin(child.copy_step());
    std::future::poll_fn(|cx| {
        assert!(task.as_mut().poll(cx).is_pending());
        std::task::Poll::Ready(())
    })
    .await;
    assert_eq!(pause.status(), PauseStatus::Paused);
    tokio::time::advance(Duration::from_secs(5)).await;
    ctx.cancellation.cancel();
    pause.request(false);
    assert!(matches!(task.await, Err(VfsError::Cancelled)));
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
    assert!(matches!(stream.next().await, Some(Err(VfsError::Cancelled))));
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
    assert!(matches!(stream.next().await, Some(Ok(_))));
    ctx.cancellation.cancel();
    assert!(matches!(stream.next().await, Some(Err(VfsError::Cancelled))));
    assert!(stream.next().await.is_none());
    stream.close().await?;
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn queued_blocking_request_cannot_mutate_after_parent_cancellation() -> Test {
    let ctx = context();
    let (tx, rx) = tokio::sync::oneshot::channel();
    let request = hics_fm_vfs::blocking::run(ctx.clone(), move |_| Ok(tx.send(42)));
    ctx.cancellation.cancel();
    assert!(matches!(request.await, Err(VfsError::Cancelled)));
    assert!(rx.await.is_err());
    Ok(())
}
