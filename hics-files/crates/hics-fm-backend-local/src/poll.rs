//! Directory-only fallback; no hidden recursion or per-child stat scan.
use crate::LocalBackend;
use hics_fm_core::Uri;
use hics_fm_vfs::{
    EntryKind, Follow, OpContext, PollPolicy, PollState, RescanReason, StatSync, StatxLike,
    VfsBackend, VfsError, WatchEvent, WatchMechanism, WatchSubscription,
};
use std::{
    future::Future,
    pin::Pin,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Eq, PartialEq)]
enum Stamp {
    Missing,
    Present {
        kind: EntryKind,
        dev: (u32, u32),
        ino: Option<u64>,
        mount: Option<u64>,
        birth: Option<hics_fm_vfs::Timestamp>,
        mtime: Option<hics_fm_vfs::Timestamp>,
        ctime: Option<hics_fm_vfs::Timestamp>,
        size: Option<u64>,
    },
}
impl From<StatxLike> for Stamp {
    fn from(stat: StatxLike) -> Self {
        Self::Present {
            kind: stat.kind,
            dev: stat.dev,
            ino: stat.ino,
            mount: stat.mnt_id,
            birth: stat.btime,
            mtime: stat.mtime,
            ctime: stat.ctime,
            size: stat.size,
        }
    }
}
struct PollSubscription {
    target: Uri,
    context: OpContext,
    stamp: Stamp,
    policy: PollPolicy,
    next_due: Instant,
}
#[must_use = "handle the opened resource or propagate the failure"]
pub(crate) async fn open(
    target: Uri,
    context: OpContext,
) -> Result<Box<dyn WatchSubscription>, VfsError> {
    open_with_policy(target, context, PollPolicy::new(Instant::now())).await
}
pub(crate) async fn open_with_policy(
    target: Uri,
    context: OpContext,
    policy: PollPolicy,
) -> Result<Box<dyn WatchSubscription>, VfsError> {
    let stamp = probe(&target, &context).await?;
    let now = Instant::now();
    let delay = policy.interval(now).unwrap_or(Duration::ZERO);
    Ok(Box::new(PollSubscription { target, context, stamp, policy, next_due: now + delay }))
}
async fn probe(target: &Uri, context: &OpContext) -> Result<Stamp, VfsError> {
    let mut request = context.child();
    let deadline = Instant::now() + Duration::from_secs(5);
    request.deadline = Some(request.deadline.map_or(deadline, |at| at.min(deadline)));
    match LocalBackend.stat(target, Follow::Follow, StatSync::Cached, request).await {
        Ok(stat) => Ok(stat.into()),
        Err(VfsError::NotFound { .. }) => Ok(Stamp::Missing),
        Err(error) => Err(error),
    }
}
impl WatchSubscription for PollSubscription {
    fn mechanism(&self) -> WatchMechanism {
        WatchMechanism::Polling
    }
    fn set_poll_state(&mut self, state: PollState) {
        let now = Instant::now();
        self.policy.set_state(state, now);
        self.next_due = if state == PollState::Active && !self.policy.is_network() {
            now
        } else {
            now + self.policy.interval(now).unwrap_or(Duration::ZERO)
        };
    }
    fn touch(&mut self) {
        let now = Instant::now();
        let paused = self.policy.interval(now).is_none();
        self.policy.touch(now);
        if paused && self.policy.interval(now).is_some() {
            self.next_due = if self.policy.is_network() {
                now + self.policy.interval(now).unwrap_or_default()
            } else {
                now
            };
        }
    }
    fn next_event(
        &mut self,
    ) -> Pin<Box<dyn Future<Output = Result<Option<WatchEvent>, VfsError>> + Send + Sync + '_>>
    {
        Box::pin(async move {
            loop {
                self.context.check()?;
                let due = self.policy.interval(Instant::now()).map(|_| self.next_due);
                let deadline = self.context.deadline;
                tokio::select! {
                    biased;
                    _=self.context.cancellation.cancelled()=>return Err(VfsError::Cancelled),
                    _=wait(deadline)=>return Err(VfsError::Timeout),
                    _=wait(due)=>{},
                }
                let now = Instant::now();
                let Some(interval) = self.policy.interval(now) else {
                    continue;
                };
                let stamp = probe(&self.target, &self.context).await?;
                // Skip missed ticks. No catch-up storm after a blocked filesystem or resume.
                self.next_due = Instant::now() + interval;
                if stamp != self.stamp {
                    self.stamp = stamp;
                    return Ok(Some(WatchEvent::Rescan { reason: RescanReason::Changed }));
                }
            }
        })
    }
}
async fn wait(at: Option<Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(tokio::time::Instant::from_std(at)).await,
        None => std::future::pending::<()>().await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_core::DirGeneration;
    use std::os::unix::ffi::OsStrExt;
    // Real stat workers can queue behind a different runtime. Auto-advancing
    // virtual time while awaiting a shared permit can expire the I/O deadline.
    #[tokio::test]
    async fn directory_stamp_observes_raw_namespace_missing_return_and_paused_cancel()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join(std::ffi::OsStr::from_bytes(b"raw-\xff\n"));
        std::fs::create_dir(&path)?;
        let target = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
        let context = OpContext::new(DirGeneration(1));
        let stamp = probe(&target, &context).await?;
        let now = Instant::now();
        let mut stream = PollSubscription {
            target,
            context: context.clone(),
            stamp,
            policy: PollPolicy::new(now),
            next_due: now,
        };
        std::fs::write(path.join("created"), b"data")?;
        assert_eq!(
            stream.next_event().await?,
            Some(WatchEvent::Rescan { reason: RescanReason::Changed })
        );
        let moved = temp.path().join("moved");
        std::fs::rename(&path, &moved)?;
        stream.set_poll_state(PollState::Active);
        assert_eq!(
            stream.next_event().await?,
            Some(WatchEvent::Rescan { reason: RescanReason::Changed })
        );
        assert_eq!(stream.stamp, Stamp::Missing);
        std::fs::rename(&moved, &path)?;
        stream.set_poll_state(PollState::Active);
        assert_eq!(
            stream.next_event().await?,
            Some(WatchEvent::Rescan { reason: RescanReason::Changed })
        );
        assert_ne!(stream.stamp, Stamp::Missing);
        stream.set_poll_state(PollState::Suspended);
        assert!(
            tokio::time::timeout(Duration::from_millis(20), stream.next_event()).await.is_err(),
            "idle poll returned an event before the 20 ms deadline"
        );
        context.cancellation.cancel();
        let outcome = stream.next_event().await;
        assert!(
            matches!(outcome, Err(VfsError::Cancelled)),
            "cancelled poll must report Cancelled, got {outcome:?}"
        );
        assert_eq!(std::fs::read(path.join("created"))?, b"data");
        Ok(())
    }
}
