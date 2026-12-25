//! Coordinate work on a single mounted volume, without retaining paths or
//! keeping stale mounts alive after their last request.
use crate::{CopyPause, OpContext, VfsError};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, Weak};

#[derive(Default)]
struct Traffic {
    users: Mutex<usize>,
    maintenance: CopyPause,
}
static VOLUMES: Mutex<BTreeMap<u64, Weak<Traffic>>> = Mutex::new(BTreeMap::new());

fn traffic(id: u64) -> Arc<Traffic> {
    let mut all = VOLUMES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(t) = all.get(&id).and_then(Weak::upgrade) {
        return t;
    }
    all.retain(|_, v| v.strong_count() != 0);
    let t = Arc::new(Traffic::default());
    all.insert(id, Arc::downgrade(&t));
    t
}

/// Holds priority while an interactive open or visible listing is active.
#[must_use]
pub struct Foreground(Arc<Traffic>);
impl Foreground {
    /// Maintenance resumes only when the last foreground owner leaves.
    pub fn start(id: u64) -> Self {
        let t = traffic(id);
        {
            let mut users = t.users.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if *users == 0 {
                t.maintenance.request(true);
            }
            *users += 1;
        }
        Self(t)
    }
}
impl Drop for Foreground {
    fn drop(&mut self) {
        let mut users = self.0.users.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        *users -= 1;
        if *users == 0 {
            self.0.maintenance.request(false);
        }
    }
}

/// Cooperative gate for low-priority directory scans.
pub struct Maintenance(Arc<Traffic>);
impl Maintenance {
    /// Join the same volume as an interactive operation.
    #[must_use]
    pub fn for_mount(id: u64) -> Self {
        Self(traffic(id))
    }
    /// Observe requests and acknowledgements without polling a volume.
    #[must_use]
    pub fn subscribe(&self) -> tokio::sync::watch::Receiver<crate::PauseObservation> {
        self.0.maintenance.subscribe()
    }
    /// # Errors: returns an error when the operation fails.
    /// Wait without consuming a blocking-pool slot before starting a scan.
    pub async fn wait(&self, context: &OpContext) -> Result<(), VfsError> {
        self.0.maintenance.wait(context).await
    }
    /// # Errors: returns an error when the operation fails.
    /// Recheck between syscalls on the blocking filesystem worker.
    pub fn checkpoint(&self, context: &OpContext) -> Result<(), VfsError> {
        self.0.maintenance.blocking_step(context)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_core::DirGeneration;
    use std::task::Poll;

    #[tokio::test]
    async fn priority_is_local_nested_and_cancellable() -> Result<(), VfsError> {
        let context = OpContext::new(DirGeneration(4));
        let scan = Maintenance::for_mount(12);
        scan.wait(&context).await?;
        let open = Foreground::start(12);
        let listing = Foreground::start(12);
        let mut wait = Box::pin(scan.wait(&context));
        std::future::poll_fn(|cx| {
            assert!(
                wait.as_mut().poll(cx).is_pending(),
                "first priority waiter acquired an occupied slot"
            );
            Poll::Ready(())
        })
        .await;
        Maintenance::for_mount(14).wait(&context).await?;
        drop(listing);
        std::future::poll_fn(|cx| {
            assert!(wait.as_mut().poll(cx).is_pending(), "second poll bypassed the occupied slot");
            Poll::Ready(())
        })
        .await;
        drop(open);
        wait.await?;
        let _later = Foreground::start(12);
        let mut cancelled = Box::pin(scan.wait(&context));
        std::future::poll_fn(|cx| {
            assert!(
                cancelled.as_mut().poll(cx).is_pending(),
                "cancel candidate acquired priority before cancellation"
            );
            Poll::Ready(())
        })
        .await;
        context.cancellation.cancel();
        assert!(
            matches!(cancelled.await, Err(VfsError::Cancelled)),
            "priority waiter did not report Cancelled"
        );
        Ok(())
    }
}
