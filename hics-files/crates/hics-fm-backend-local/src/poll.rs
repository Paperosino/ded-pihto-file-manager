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
    time::{Duration, Instant, SystemTime},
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
struct PollSubscription {
    target: Uri,
    context: OpContext,
    stamp: Stamp,
    policy: PollPolicy,
    next_due: Instant,
    reconcile_at: Option<Instant>,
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
// ext4 can coalesce a namespace mutation with the preceding directory
// change in one timestamp tick. A fresh stamp is not yet a stable baseline.
// Reconcile it once on a later scheduled poll. Never enumerate children here.
fn reconcile_after(
    stamp: &Stamp,
    policy: &PollPolicy,
    wall: SystemTime,
    now: Instant,
) -> Option<Instant> {
    let Stamp::Present { kind: EntryKind::Directory, ctime: Some(change), .. } = stamp else {
        return None;
    };
    if policy.is_network() || change.nsec >= 1_000_000_000 {
        return None;
    }
    let timestamp = Duration::new(u64::try_from(change.sec).ok()?, change.nsec);
    let age = wall.duration_since(SystemTime::UNIX_EPOCH).ok()?.abs_diff(timestamp);
    (age < Duration::from_secs(1)).then(|| now + Duration::from_secs(1))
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
                let sampled = Instant::now();
                self.next_due = sampled + interval;
                if stamp != self.stamp {
                    self.reconcile_at =
                        reconcile_after(&stamp, &self.policy, SystemTime::now(), sampled);
                    self.stamp = stamp;
                } else if self.reconcile_at.is_some_and(|due| sampled >= due) {
                    self.reconcile_at = None;
                } else {
                    continue;
                }
                return Ok(Some(WatchEvent::Rescan { reason: RescanReason::Changed }));
            }
        })
    }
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
    let reconcile_at = reconcile_after(&stamp, &policy, SystemTime::now(), now);
    Ok(Box::new(PollSubscription {
        target,
        context,
        stamp,
        policy,
        next_due: now + delay,
        reconcile_at,
    }))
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
    #[tokio::test]
    async fn fresh_directory_observes_first_insertion_without_touching_timestamps()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let uri = Uri::from_absolute_bytes(temp.path().as_os_str().as_bytes())?;
        let context = OpContext::new(DirGeneration(1));
        let mut stream = open(uri, context).await?;
        std::fs::write(temp.path().join("created"), b"new")?;
        stream.set_poll_state(PollState::Active);
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(3), stream.next_event()).await??,
            Some(WatchEvent::Rescan { reason: RescanReason::Changed })
        );
        assert_eq!(std::fs::read(temp.path().join("created"))?, b"new");
        Ok(())
    }

    #[tokio::test]
    async fn fresh_stamp_reconciles_once_even_if_first_tick_matches()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let uri = Uri::from_absolute_bytes(temp.path().as_os_str().as_bytes())?;
        let context = OpContext::new(DirGeneration(1));
        let stamp = probe(&uri, &context).await?;
        let Stamp::Present { ctime: Some(change), .. } = &stamp else {
            return Err("missing directory ctime".into());
        };
        let wall = SystemTime::UNIX_EPOCH + Duration::new(u64::try_from(change.sec)?, change.nsec);
        let now = Instant::now();
        let policy = PollPolicy::new(now);
        let deadline = reconcile_after(&stamp, &policy, wall, now);
        assert_eq!(deadline, Some(now + Duration::from_secs(1)));
        assert_eq!(reconcile_after(&stamp, &policy, wall + Duration::from_secs(1), now), None);
        assert_eq!(reconcile_after(&stamp, &PollPolicy::network(now), wall, now), None);
        let mut stream = PollSubscription {
            target: uri,
            context,
            stamp: stamp.clone(),
            policy,
            next_due: now,
            reconcile_at: Some(now),
        };
        let event = tokio::time::timeout(Duration::from_secs(3), stream.next_event()).await??;
        assert_eq!(event, Some(WatchEvent::Rescan { reason: RescanReason::Changed }));
        assert_eq!(stream.stamp, stamp);
        assert_eq!(stream.reconcile_at, None);
        stream.set_poll_state(PollState::Active);
        assert!(
            tokio::time::timeout(Duration::from_millis(50), stream.next_event()).await.is_err(),
            "unchanged fresh stamp produced a second rescan"
        );
        Ok(())
    }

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
        std::fs::File::open(&path)?.set_modified(SystemTime::UNIX_EPOCH)?;
        let stamp = probe(&target, &context).await?;
        let now = Instant::now();
        let mut stream = PollSubscription {
            target,
            context: context.clone(),
            stamp,
            policy: PollPolicy::new(now),
            next_due: now,
            reconcile_at: None,
        };
        std::fs::write(path.join("created"), b"data")?;
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(3), stream.next_event()).await??,
            Some(WatchEvent::Rescan { reason: RescanReason::Changed })
        );
        let moved = temp.path().join("moved");
        std::fs::rename(&path, &moved)?;
        stream.set_poll_state(PollState::Active);
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(3), stream.next_event()).await??,
            Some(WatchEvent::Rescan { reason: RescanReason::Changed })
        );
        assert_eq!(stream.stamp, Stamp::Missing);
        std::fs::rename(&moved, &path)?;
        stream.set_poll_state(PollState::Active);
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(3), stream.next_event()).await??,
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
