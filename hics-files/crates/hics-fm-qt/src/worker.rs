//! Keep terminal delivery outside the worker's unwind boundary.
use std::{
    future::{Future, poll_fn},
    panic::{AssertUnwindSafe, catch_unwind},
    task::Poll,
};

/// Poll in place so cancellation still drops the work and its permits immediately.
/// Never poll a panicked future again. Only the operation identifier is safe to log.
pub(crate) async fn recover_worker<F: Future>(op_id: &str, work: F) -> Result<F::Output, ()> {
    let mut work = std::pin::pin!(work);
    poll_fn(|cx| match catch_unwind(AssertUnwindSafe(|| work.as_mut().poll(cx))) {
        Ok(poll) => poll.map(Ok),
        Err(_) => {
            tracing::error!(target: "hics_files", op_id, "background task panicked");
            Poll::Ready(Err(()))
        },
    })
    .await
}

/// Keep terminal delivery outside blocking jobs that have no JoinHandle consumer.
pub(crate) fn recover_blocking<T>(
    op_id: &'static str,
    work: impl FnOnce() -> std::io::Result<T>,
) -> std::io::Result<T> {
    catch_blocking(op_id, work)
        .unwrap_or_else(|()| Err(std::io::Error::other("worker interrupted")))
}

pub(crate) fn catch_blocking<T>(op_id: &'static str, work: impl FnOnce() -> T) -> Result<T, ()> {
    catch_unwind(AssertUnwindSafe(work)).map_err(|_| {
        tracing::error!(target: "hics_files", op_id, "blocking task panicked");
    })
}

#[cfg(test)]
pub(crate) async fn progress_fault() {
    if crate::trash_model::panic_probe_enabled() {
        tokio::task::yield_now().await;
        std::panic::resume_unwind(Box::new("private payload"));
    }
}

/// For gates and independently valid cache entries only. Stateful protocols
/// must discard a potentially incomplete transaction before resuming.
// LOCK: Preserve exclusive access after an interrupted cache operation.
pub(crate) fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocking_panic_discards_payload() {
        let result = recover_blocking::<()>("test", || {
            std::panic::resume_unwind(Box::new("private payload"))
        });
        assert_eq!(result.err().map(|e| e.to_string()).as_deref(), Some("worker interrupted"));
    }

    #[tokio::test]
    async fn panic_after_yield_releases_gate_and_reports_failure() {
        let gate = std::sync::Mutex::new(0);
        let result = recover_worker("test", async {
            tokio::task::yield_now().await;
            let mut value = lock(&gate);
            *value = 1;
            std::panic::resume_unwind(Box::new("private payload"))
        })
        .await;
        assert!(result.is_err(), "panic was not reported");
        assert_eq!(recover_worker("next", async { *lock(&gate) }).await, Ok(1));
    }
}
