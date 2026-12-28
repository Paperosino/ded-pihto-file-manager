//! Blocking-pool handoff for backends without their own runtime dependency.
use crate::{DirStream, DirectoryBatch, OpContext, VfsError};
use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, LazyLock},
    time::Instant,
};
use tokio::sync::Semaphore;

static SLOTS: LazyLock<Arc<Semaphore>> = LazyLock::new(|| Arc::new(Semaphore::new(8)));

struct Request<T> {
    context: OpContext,
    worker: tokio::task::JoinHandle<Result<T, VfsError>>,
}
impl<T> Drop for Request<T> {
    fn drop(&mut self) {
        self.context.cancellation.cancel();
        // Tokio can abort queued blocking work, but cannot interrupt an already running syscall.
        self.worker.abort();
    }
}

/// Debug hook: a blocking operation must never be scheduled from the Qt main thread.
#[cfg(debug_assertions)]
pub fn debug_assert_not_main_thread(operation: &str) {
    let ui_thread =
        std::thread::current().name().is_some_and(|name| name == "main" || name.starts_with("Qt"));
    assert!(!ui_thread, "HICS_FM_DEBUG_IO: blocking I/O on main thread: {operation}");
}

/// # Errors: returns an error when the operation fails.
/// Run one backend blocking operation on Tokio's blocking pool.
///
/// Cancellation and the absolute deadline are honored before the closure starts and after it
/// returns. The closure receives its own child context so it may check progress internally.
pub fn run<T, F>(
    context: OpContext,
    operation: F,
) -> Pin<Box<dyn Future<Output = Result<T, VfsError>> + Send + Sync>>
where
    T: Send + 'static,
    F: FnOnce(OpContext) -> Result<T, VfsError> + Send + 'static,
{
    #[cfg(debug_assertions)]
    debug_assert_not_main_thread("blocking.run");
    let context = context.child();
    // Polling needs exclusive access. Keep support for Send-only worker captures.
    crate::boxed_request(async move {
        context.check()?;
        let runtime = tokio::runtime::Handle::try_current().map_err(|_| {
            VfsError::InvalidInput("filesystem request requires a running Tokio runtime".into())
        })?;
        let permit = tokio::select! {
            biased;
            _ = context.cancellation.cancelled() => return Err(VfsError::Cancelled),
            _ = wait_deadline(context.deadline) => return Err(VfsError::Timeout),
            result = SLOTS.clone().acquire_owned() => {
                result.map_err(|error| VfsError::worker_failure("blocking.admit", error))?
            },
        };
        context.check()?;
        let worker_context = context.clone();
        let worker = runtime.spawn_blocking(move || {
            let _permit = permit;
            worker_context.check()?;
            let result = operation(worker_context.clone());
            worker_context.check()?;
            result
        });
        let mut request = Request { context, worker };
        let token = request.context.cancellation.clone();
        let deadline = request.context.deadline;
        tokio::select! {
            biased;
            _ = token.cancelled() => Err(VfsError::Cancelled),
            _ = wait_deadline(deadline) => Err(VfsError::Timeout),
            result = &mut request.worker => {
                request.context.check()?;
                result.map_err(|error| VfsError::worker_failure("blocking.join", error))?
            },
        }
    })
}

/// # Errors: returns an error when the operation fails.
/// Stream bounded directory batches from a backend-owned blocking producer.
///
/// The producer runs on the blocking pool, never on a runtime worker. At most one pending
/// batch is buffered. Cancellation closes the stream; the producer must check the context it
/// receives between expensive steps and must return at most `batch_max` entries per batch.
pub fn dir_stream<F>(context: OpContext, produce: F) -> Result<DirStream, VfsError>
where
    F: FnOnce(&OpContext) -> Result<Vec<DirectoryBatch>, VfsError> + Send + 'static,
{
    #[cfg(debug_assertions)]
    debug_assert_not_main_thread("blocking.dir_stream");
    context.check()?;
    let runtime = tokio::runtime::Handle::try_current()
        .map_err(|_| VfsError::InvalidInput("listing requires a running Tokio runtime".into()))?;
    let context = context.child();
    let stream_context = context.clone();
    let (sender, receiver) = tokio::sync::mpsc::channel(1);
    let worker = tokio::task::spawn_blocking(move || {
        let send = |value: Result<DirectoryBatch, VfsError>| -> Result<(), VfsError> {
            runtime.block_on(async {
                let deadline = async {
                    match context.deadline {
                        Some(at) => {
                            tokio::time::sleep_until(tokio::time::Instant::from_std(at)).await
                        },
                        None => std::future::pending::<()>().await,
                    }
                };
                tokio::select! {
                    biased;
                    _ = context.cancellation.cancelled() => Err(VfsError::Cancelled),
                    _ = deadline => Err(VfsError::Timeout),
                    result = sender.send(value) => result.map_err(|_| VfsError::Cancelled),
                }
            })
        };
        match produce(&context) {
            Ok(batches) => {
                for batch in batches {
                    if send(Ok(batch)).is_err() {
                        break;
                    }
                }
            },
            Err(error) => {
                if send(Err(error)).is_err() {
                    tracing::debug!(target:"hics_files", "Directory stream closed before error delivery");
                }
            },
        }
    });
    Ok(DirStream::new(receiver, stream_context, worker))
}

/// Prepare a listing asynchronously before taking a blocking slot. In particular,
/// loading a saved query must not wait for a second slot inside a blocking job.
/// # Errors
/// Returns an error for an expired context or missing Tokio runtime.
pub fn prepared_dir_stream<T, P, F>(
    context: OpContext,
    prepare: impl FnOnce(OpContext) -> P + Send + 'static,
    produce: F,
) -> Result<DirStream, VfsError>
where
    T: Send + 'static,
    P: Future<Output = Result<T, VfsError>> + Send + 'static,
    F: FnOnce(&OpContext, T) -> Result<Vec<DirectoryBatch>, VfsError> + Send + 'static,
{
    context.check()?;
    let runtime = tokio::runtime::Handle::try_current()
        .map_err(|_| VfsError::InvalidInput("listing requires a running Tokio runtime".into()))?;
    let stream = context.child();
    let cx = stream.clone();
    let (sender, receiver) = tokio::sync::mpsc::channel(1);
    let worker = runtime.spawn(async move {
        let work = async {
            let input = prepare(cx.child()).await?;
            let batches = run(cx.child(), move |worker| produce(&worker, input)).await?;
            for batch in batches {
                sender.send(Ok(batch)).await.map_err(|_| VfsError::Cancelled)?;
            }
            Ok::<_, VfsError>(())
        };
        tokio::select! {
            biased;
            () = cx.cancellation.cancelled() => (),
            () = wait_deadline(cx.deadline) => (),
            result = work => if let Err(error) = result {
                if sender.send(Err(error)).await.is_err() {
                    tracing::debug!(target:"hics_files", "Prepared stream closed before error delivery");
                }
            },
        }
    });
    Ok(DirStream::new(receiver, stream, worker))
}

async fn wait_deadline(deadline: Option<Instant>) {
    match deadline {
        Some(at) => tokio::time::sleep_until(tokio::time::Instant::from_std(at)).await,
        None => std::future::pending::<()>().await,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn debug_hook_rejects_the_named_main_thread_and_accepts_workers()
    -> Result<(), Box<dyn std::error::Error>> {
        let panicked = std::thread::Builder::new()
            .name("main".into())
            .spawn(|| std::panic::catch_unwind(|| super::debug_assert_not_main_thread("test")))?
            .join()
            .map_err(|_| "main thread join failed")?;
        assert!(panicked.is_err(), "main-thread hook did not panic");
        let worker = std::thread::Builder::new()
            .name("worker".into())
            .spawn(|| std::panic::catch_unwind(|| super::debug_assert_not_main_thread("test")))?
            .join()
            .map_err(|_| "worker thread join failed")?;
        assert!(worker.is_ok(), "worker thread was rejected by main-thread hook");
        Ok(())
    }
}
