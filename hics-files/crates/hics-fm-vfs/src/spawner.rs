//! Runtime boundary for jobs that must outlive a dropped result receiver.
use std::{future::Future, pin::Pin, sync::LazyLock};
use tokio_util::task::TaskTracker;

/// A job remains registered until completion, including cancellation or panic.
pub trait Spawner: Send + Sync {
    /// Register before returning to the caller.
    fn start(&self, job: Pin<Box<dyn Future<Output = ()> + Send>>);
    /// After admission closes, wait for the last registered job.
    fn drained(&self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>>;
}

/// Uses the calling runtime without retaining a host runtime handle.
#[derive(Default)]
pub struct TrackedSpawner(TaskTracker);

impl TrackedSpawner {
    fn start_on(
        &self,
        runtime: &tokio::runtime::Handle,
        job: impl Future<Output = ()> + Send + 'static,
    ) {
        // TaskTracker::close only enables wait(). Register before checking
        // closure so that every admitted job is visible to a concurrent drain.
        let tracked = self.0.track_future(job);
        if !self.0.is_closed() {
            drop(runtime.spawn(tracked));
        }
    }
}

impl Spawner for TrackedSpawner {
    fn start(&self, job: Pin<Box<dyn Future<Output = ()> + Send>>) {
        self.start_on(&tokio::runtime::Handle::current(), job);
    }

    fn drained(&self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        self.0.close();
        Box::pin(self.0.wait())
    }
}

static SERVICES: LazyLock<TrackedSpawner> = LazyLock::new(TrackedSpawner::default);

/// Track an adapter job whose lifetime is controlled by its own channel or token.
pub fn track_service(job: impl Future<Output = ()> + Send + 'static) {
    SERVICES.start(Box::pin(job));
}

/// Track a service from a caller that holds an explicit runtime handle
/// (for example a Qt callback that is not itself inside the runtime context).
pub fn track_service_on(
    runtime: &tokio::runtime::Handle,
    job: impl Future<Output = ()> + Send + 'static,
) {
    SERVICES.start_on(runtime, job);
}

/// Close service admission and wait for every tracked adapter job (shutdown drain).
pub fn drain_services() -> Pin<Box<dyn Future<Output = ()> + Send + 'static>> {
    let services: &'static TrackedSpawner = &SERVICES;
    services.drained()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test(start_paused = true)]
    async fn no_task_leaks() {
        let pool = TrackedSpawner::default();
        let (send, receive) = tokio::sync::oneshot::channel::<()>();
        pool.start(Box::pin(async move {
            let _ = receive.await;
        }));
        assert!(
            tokio::time::timeout(std::time::Duration::from_secs(1), pool.drained()).await.is_err(),
            "drain returned with a live job"
        );
        drop(send);
        pool.drained().await;
        assert!(pool.0.is_empty(), "job still registered after drain");
    }

    #[tokio::test(start_paused = true)]
    async fn drain_services_waits_for_tracked_jobs_and_closes_admission()
    -> Result<(), Box<dyn std::error::Error>> {
        let pool = TrackedSpawner::default();
        let (send, receive) = tokio::sync::oneshot::channel::<()>();
        pool.start(Box::pin(async move {
            let _ = receive.await;
        }));
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(10), pool.drained())
                .await
                .is_err(),
            "service drain returned with a live job"
        );
        // A cancelled wait must not reopen admission. Check rejection
        // synchronously: dropping the unpolled future closes its channel.
        let (late, mut rejected) = tokio::sync::oneshot::channel();
        pool.start(Box::pin(async move {
            let _ = late.send(());
        }));
        assert_eq!(rejected.try_recv(), Err(tokio::sync::oneshot::error::TryRecvError::Closed));
        drop(send);
        pool.drained().await;
        assert!(pool.0.is_empty(), "job still registered after service drain");
        let (late, mut rejected) = tokio::sync::oneshot::channel();
        pool.start_on(&tokio::runtime::Handle::current(), async move {
            let _ = late.send(());
        });
        assert_eq!(rejected.try_recv(), Err(tokio::sync::oneshot::error::TryRecvError::Closed));
        assert!(pool.0.is_empty(), "late task registered after service drain");
        Ok(())
    }
}
