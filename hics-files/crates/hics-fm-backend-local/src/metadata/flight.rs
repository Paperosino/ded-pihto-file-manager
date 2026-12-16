//! Coalesce overlapping observation requests only. The last result is never reused
//! by a later request. Explicit refresh and mutation checks bypass this table.
use super::*;
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
};
use tokio::sync::watch;

type Key = (Vec<u8>, bool);
type Receiver = watch::Receiver<Option<StatxLike>>;
static ACTIVE: LazyLock<Mutex<HashMap<Key, Receiver>>> = LazyLock::new(Mutex::default);
struct Leader(Key);
impl Drop for Leader {
    fn drop(&mut self) {
        ACTIVE.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&self.0);
    }
}

pub(super) async fn lookup<F, Fut>(
    uri: &Uri,
    follow: Follow,
    ctx: &OpContext,
    work: F,
) -> Result<StatxLike, VfsError>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<StatxLike, VfsError>>,
{
    let key = (uri.local_bytes().to_vec(), follow == Follow::Follow);
    loop {
        ctx.check()?;
        let (mut rx, lead) = {
            let mut active = ACTIVE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(rx) = active.get(&key) {
                (rx.clone(), None)
            } else if active.len() >= 256 {
                break;
            } else {
                let (tx, rx) = watch::channel(None);
                active.insert(key.clone(), rx.clone());
                (rx, Some((Leader(key.clone()), tx)))
            }
        };
        if let Some((guard, tx)) = lead {
            let result = work().await;
            drop(guard);
            if let Ok(value) = &result {
                tx.send_replace(Some(value.clone()));
            }
            return result;
        }
        let deadline = async {
            if let Some(end) = ctx.deadline {
                tokio::time::sleep_until(end.into()).await;
            } else {
                std::future::pending::<()>().await;
            }
        };
        tokio::select! {
            biased;
            _=ctx.cancellation.cancelled()=>return Err(VfsError::Cancelled),
            _=deadline=>return Err(VfsError::Timeout),
            result=rx.changed()=>{
                if result.is_ok(){
                    if let Some(value)=rx.borrow().clone(){ return Ok(value); }
                }
                // Failure or cancellation belongs to its original caller only.
            }
        }
    }
    work().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_core::DirGeneration;
    use std::sync::atomic::{AtomicUsize, Ordering};
    #[tokio::test]
    async fn scroll_profile_joins_overlapping_stats_only() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = tempfile::tempdir()?;
        let count = AtomicUsize::new(0);
        let ctx = OpContext::new(DirGeneration(10));
        let start = std::time::Instant::now();
        for name in 0..50 {
            let path = dir.path().join(name.to_string());
            std::fs::write(&path, b"first")?;
            let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
            let work = || async {
                count.fetch_add(1, Ordering::Relaxed);
                tokio::task::yield_now().await;
                observe(&uri, Follow::NoFollow, StatSync::Cached)
                    .map_err(|e| VfsError::from_io(e, &uri))
            };
            let row = || lookup(&uri, Follow::NoFollow, &ctx, work);
            let results = tokio::try_join!(row(), row(), row(), row())?;
            for stat in [results.0, results.1, results.2, results.3] {
                assert_eq!(stat.size, Some(5));
            }
            std::fs::write(&path, b"new")?;
            assert_eq!(row().await?.size, Some(3));
        }
        let reads = count.load(Ordering::Relaxed);
        eprintln!("scroll: 250 requests, {reads} observations, {:?}", start.elapsed());
        assert_eq!(reads, 100);
        Ok(())
    }

    #[tokio::test]
    async fn a_dropped_leader_does_not_poison_its_followers()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let uri = Uri::from_absolute_bytes(dir.path().as_os_str().as_bytes())?;
        let ctx = OpContext::new(DirGeneration(12));
        let mut leader = Box::pin(lookup(&uri, Follow::NoFollow, &ctx, std::future::pending));
        let fresh = || async {
            observe(&uri, Follow::NoFollow, StatSync::Cached)
                .map_err(|e| VfsError::from_io(e, &uri))
        };
        let mut waiting = Box::pin(lookup(&uri, Follow::NoFollow, &ctx, fresh));
        let cancelled = ctx.child();
        let mut other = Box::pin(lookup(&uri, Follow::NoFollow, &cancelled, fresh));
        std::future::poll_fn(|cx| {
            assert!(
                leader.as_mut().poll(cx).is_pending(),
                "leader unexpectedly completed during first poll for {uri:?}"
            );
            assert!(
                waiting.as_mut().poll(cx).is_pending(),
                "same-key follower did not wait for leader at {uri:?}"
            );
            assert!(
                other.as_mut().poll(cx).is_pending(),
                "cancellation candidate unexpectedly completed at {uri:?}"
            );
            std::task::Poll::Ready(())
        })
        .await;
        cancelled.cancellation.cancel();
        assert!(
            matches!(other.await, Err(VfsError::Cancelled)),
            "cancelled follower returned a value for {uri:?}"
        );
        assert!(
            lookup(&uri, Follow::Follow, &ctx, fresh).await.is_ok(),
            "follow lookup blocked by no-follow flight at {uri:?}"
        );
        drop(leader);
        waiting.await?;
        assert!(
            !ACTIVE
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .contains_key(&(uri.local_bytes().to_vec(), false)),
            "completed flight leaked its key at {uri:?}"
        );
        Ok(())
    }
}
