//! A cancellation token alone cannot wake a task waiting on unrelated input.
use hics_fm_core::DirGeneration;
use hics_fm_vfs::{DirStream, FileHandle, OpContext, ReadRequest, ReadSource};
use std::{
    future::{Future, pending},
    sync::{Arc, Mutex},
    task::{Context, Waker},
    time::Duration,
};
use tokio::sync::{mpsc, oneshot};

fn poll_once<F: Future>(future: std::pin::Pin<&mut F>) {
    assert!(
        future.poll(&mut Context::from_waker(Waker::noop())).is_pending(),
        "fixture did not suspend"
    );
}

#[tokio::test(start_paused = true)]
async fn dropping_listing_or_interrupted_close_releases_worker()
-> Result<(), Box<dyn std::error::Error>> {
    for close in [false, true] {
        let (sender, receiver) = mpsc::channel(1);
        let (held, released) = oneshot::channel::<()>();
        let task = tokio::spawn(async move {
            let _guard = (sender, held);
            pending::<()>().await;
        });
        let context = OpContext::new(DirGeneration(1));
        let stream = DirStream::new(receiver, context.clone(), task);
        if close {
            let mut shutdown = Box::pin(stream.close());
            poll_once(shutdown.as_mut());
            drop(shutdown);
        } else {
            drop(stream);
        }
        assert!(context.cancellation.is_cancelled(), "listing token stayed live");
        assert!(
            tokio::time::timeout(Duration::from_secs(2), released).await?.is_err(),
            "unexpected sender value"
        );
    }
    Ok(())
}

struct Reader(Arc<Mutex<Option<OpContext>>>);
impl ReadSource for Reader {
    fn read_at(&self, _: u64, _: usize, cx: OpContext) -> ReadRequest {
        *self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(cx);
        Box::pin(pending())
    }
}

#[test]
fn abandoned_read_cancels_child_and_close_revokes_clones() -> Result<(), Box<dyn std::error::Error>>
{
    let captured = Arc::new(Mutex::new(None));
    let handle = FileHandle::new(Reader(captured.clone()));
    let other = handle.clone();
    let context = OpContext::new(DirGeneration(7));
    let mut read = Box::pin(handle.read_at(0, 4, context.clone()));
    poll_once(read.as_mut());
    let child = captured.lock().map_err(|_| "poisoned probe")?.take().ok_or("no read")?;
    assert!(!child.cancellation.is_cancelled(), "read already cancelled");
    drop(read);
    assert!(child.cancellation.is_cancelled(), "read worker outlived its request");
    assert!(!context.cancellation.is_cancelled(), "sibling work was cancelled");
    drop(handle);
    assert_eq!(Arc::strong_count(&captured), 2);
    other.close();
    other.close();
    assert_eq!(Arc::strong_count(&captured), 1);
    Ok(())
}
