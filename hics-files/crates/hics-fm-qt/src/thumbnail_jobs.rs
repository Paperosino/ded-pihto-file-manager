//! One raster pass supplies both gallery sizes. Only queued work belongs to subscribers.
use super::PreviewMode;
use super::schedule::Priority;
use super::{
    CancellationToken, Duration, Instant, LazyLock, PreparedReply, Uri, prepare, schedule,
};
use std::{
    collections::{HashMap, VecDeque},
    sync::Mutex,
};
use tokio::sync::watch;
use tokio::sync::{Semaphore, SemaphorePermit};
static JOBS: LazyLock<Mutex<Flights>> = LazyLock::new(Mutex::default);

// Admission precedes the decoder budget. Only visible list/grid delegates
// participate; explicit previews and prefetch retain their original deadlines.
const ROW_WAIT: Duration = Duration::from_secs(40);
static ROW_QUEUE: Semaphore = Semaphore::const_new(256);
static ROW_ACTIVE: Semaphore = Semaphore::const_new(8);

type Reply = Result<PreparedReply, &'static str>;
type Subscription = (watch::Receiver<Option<Reply>>, bool);
type Flights = HashMap<String, watch::Sender<Option<Reply>>>;

#[derive(Default)]
struct Rate(HashMap<String, VecDeque<Instant>>);
impl Rate {
    fn allow(&mut self, parent: &str, now: Instant) -> bool {
        self.0.retain(|_, times| {
            while times.front().is_some_and(|t| now.duration_since(*t) >= Duration::from_secs(60)) {
                times.pop_front();
            }
            !times.is_empty()
        });
        if self.0.len() >= 512 && !self.0.contains_key(parent) {
            return false;
        }
        let times = self.0.entry(parent.to_owned()).or_default();
        if times.len() >= 200 {
            return false;
        }
        times.push_back(now);
        true
    }
}

pub(super) fn budget(uri: &Uri, mode: PreviewMode) -> Duration {
    if matches!(
        mode,
        PreviewMode::Prefetch | PreviewMode::Thumbnail | PreviewMode::RefreshThumbnail
    ) {
        match uri.as_str().rsplit('.').next().unwrap_or_default().to_ascii_lowercase().as_str() {
            "nef" | "dng" | "cr2" | "arw" => Duration::from_secs(8),
            "mp4" | "mov" | "mkv" | "avi" | "webm" => Duration::from_secs(6),
            "mp3" | "ogg" | "flac" | "wav" => Duration::from_secs(4),
            _ => mode.budget(),
        }
    } else {
        mode.budget()
    }
}

pub(super) async fn admit_row(
    cancel: &CancellationToken,
    queued: Duration,
) -> Result<SemaphorePermit<'static>, &'static str> {
    wait_row(&ROW_QUEUE, &ROW_ACTIVE, cancel, queued).await
}

async fn wait_row<'a>(
    queue: &Semaphore,
    active: &'a Semaphore,
    cancel: &CancellationToken,
    queued: Duration,
) -> Result<SemaphorePermit<'a>, &'static str> {
    let _ticket = queue.try_acquire().map_err(|_| "busy")?;
    let elapsed = schedule::boot().saturating_sub(queued);
    let remaining = ROW_WAIT.checked_sub(elapsed).ok_or("timeout")?;
    tokio::select! {
        biased;
        () = cancel.cancelled() => Err("cancelled"),
        () = tokio::time::sleep(remaining) => Err("timeout"),
        permit = active.acquire() => {
            if schedule::boot().saturating_sub(queued) >= ROW_WAIT {
                return Err("timeout");
            }
            permit.map_err(|_| "busy")
        }
    }
}

fn subscribe(jobs: &mut Flights, key: &str) -> Result<Subscription, &'static str> {
    if let Some(tx) = jobs.get(key) {
        return Ok((tx.subscribe(), false));
    }
    if jobs.len() >= 256 {
        return Err("busy");
    }
    let (tx, rx) = watch::channel(None);
    jobs.insert(key.to_owned(), tx);
    Ok((rx, true))
}

pub(super) async fn request(
    uri: Uri,
    cancel: &CancellationToken,
    deadline: Instant,
    mode: super::PreviewMode,
    revision: &str,
) -> Reply {
    // Refuse automatic reads before opening the source, including mounts
    // exposed as file: by sshfs/GVfs. Explicit full previews remain available.
    if !hics_fm_vfs::mounts::MountPlan::load().await.allows_automatic_thumbnail(&uri) {
        return Err("unsupported");
    }
    let (lane, revision) = dispatch(mode, revision);
    run(uri, cancel, deadline, lane, revision, move |uri, token| {
        prepare(&uri, &token, deadline, mode)
    })
    .await
}

fn dispatch(mode: PreviewMode, revision: &str) -> (Priority, Option<&str>) {
    let lane = match mode {
        super::PreviewMode::CacheOnly => Priority::Background,
        super::PreviewMode::Prefetch => Priority::Prefetch,
        _ => Priority::Visible,
    };
    let revision = (mode != PreviewMode::RefreshThumbnail).then_some(revision);
    (lane, revision)
}

// Never attach a recycled delegate to a decode started before a row change.
// This snapshot partitions subscribers only. Backend validation still owns file identity.
fn flight_key(uri: &str, lane: Priority, revision: Option<&str>) -> String {
    // A user refresh must not join an earlier flight, even if its final
    // subscriber has cancelled but the worker has not retired the key yet.
    let Some(revision) = revision else {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        return format!("refresh:{}", NEXT.fetch_add(1, Ordering::Relaxed));
    };
    if lane == Priority::Background {
        format!("cached:{uri}")
    } else if revision.is_empty() {
        uri.to_owned()
    } else {
        format!("row:{}:{revision}:{uri}", revision.len())
    }
}

async fn run(
    uri: Uri,
    cancel: &CancellationToken,
    deadline: Instant,
    lane: Priority,
    revision: Option<&str>,
    work: impl FnOnce(Uri, CancellationToken) -> Reply + Send + 'static,
) -> Reply {
    let key = flight_key(uri.as_str(), lane, revision);
    let (mut rx, leader) = subscribe(&mut crate::worker::lock(&JOBS), &key)?;
    if leader {
        let tx = crate::worker::lock(&JOBS).get(&key).cloned().ok_or("worker_failed")?;
        hics_fm_vfs::spawner::track_service(async move {
            let token = CancellationToken::new();
            let worker = token.clone();
            let generate = crate::worker::recover_worker("thumbnail", async {
                let permit = schedule::acquire(lane, false, &worker, deadline).await?;
                tokio::task::spawn_blocking(move || {
                    let _permit = permit;
                    work(uri, worker)
                })
                .await
                .unwrap_or(Err("worker_failed"))
            });
            tokio::pin!(generate);
            loop {
                tokio::select! {
                    outcome=&mut generate=>{
                        crate::worker::lock(&JOBS).remove(&key);
                        // All subscribers can disappear between completion and publication.
                        tx.send(Some(outcome.unwrap_or(Err("worker_failed")))).ok();
                        return;
                    }
                    ()=tx.closed()=>{
                        // Recheck under the subscribe lock before retiring this flight.
                        {
                            let mut jobs = crate::worker::lock(&JOBS);
                            if tx.receiver_count()>0 {continue}
                            jobs.remove(&key);
                        }
                        if Instant::now()<deadline { token.cancel(); }
                        return;
                    }
                }
            }
        });
    }
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err("cancelled"),
        _ = tokio::time::sleep_until(deadline.into()) => Err("timeout"),
        ready = rx.changed() => {
            ready.map_err(|_| "worker_failed")?;
            rx.borrow().clone().unwrap_or(Err("worker_failed"))
        }
    }
}
pub(super) fn admit(uri: &str) -> Result<(), &'static str> {
    static RATE: LazyLock<Mutex<Rate>> = LazyLock::new(Mutex::default);
    let parent = uri.rsplit_once('/').ok_or("unsupported")?.0;
    crate::worker::lock(&RATE).allow(parent, Instant::now()).then_some(()).ok_or("busy")
}

#[cfg(test)]
#[path = "thumbnail_refresh_tests.rs"]
mod refresh_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn row_admission_is_bounded_and_releases_waiters()
    -> Result<(), Box<dyn std::error::Error>> {
        let queue = Semaphore::new(1);
        let active = Semaphore::new(1);
        let cancel = CancellationToken::new();
        let held = active.acquire().await?;
        let queued = schedule::boot();
        let first = wait_row(&queue, &active, &cancel, queued);
        tokio::pin!(first);
        tokio::select! {
            biased;
            _ = &mut first => return Err("admitted without capacity".into()),
            () = tokio::task::yield_now() => {}
        }
        assert!(
            matches!(wait_row(&queue, &active, &cancel, queued).await, Err("busy")),
            "a full thumbnail queue should reject the second waiter as busy"
        );
        cancel.cancel();
        assert!(
            matches!(first.await, Err("cancelled")),
            "the first thumbnail waiter should report cancellation"
        );
        let next = CancellationToken::new();
        assert!(
            matches!(wait_row(&queue, &active, &next, queued).await, Err("timeout")),
            "the next thumbnail waiter should time out while the active permit is held"
        );
        assert_eq!(queue.available_permits(), 1);
        drop(held);
        let permit = wait_row(&queue, &active, &next, schedule::boot()).await?;
        assert_eq!(active.available_permits(), 0);
        drop(permit);
        assert_eq!(active.available_permits(), 1);
        Ok(())
    }

    // Both paused runtimes compete for the same process-wide decoder queue.
    // Wait before arming deadlines so one clock cannot jump to timeout while
    // the other runtime is still running its real helper.
    pub(super) static LIVE_QUEUE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    #[tokio::test(start_paused = true)]
    async fn last_subscriber_stops_process() -> Result<(), Box<dyn std::error::Error>> {
        use std::os::unix::fs::PermissionsExt;
        let _queue = LIVE_QUEUE.lock().await;
        for lane in [Priority::Visible, Priority::Prefetch] {
            let tmp = tempfile::tempdir()?;
            let helper = tmp.path().join("wait");
            rustix::fs::mkfifoat(rustix::fs::CWD, tmp.path().join("gate"), rustix::fs::Mode::RUSR)?;
            std::fs::write(&helper, b"#!/bin/sh\nexec /bin/cat \"$(dirname \"$0\")/gate\"\n")?;
            std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o700))?;
            let uri = Uri::parse("file:///cancel-last.bmp")?;
            let input = std::fs::File::open(&helper)?;
            let deadline = Instant::now() + Duration::from_secs(5);
            let stop = CancellationToken::new();
            let cancel = stop.clone();
            let (started, pid) = tokio::sync::oneshot::channel();
            let (done, result) = tokio::sync::oneshot::channel();
            let task = tokio::spawn(async move {
                run(uri, &cancel, deadline, lane, Some(""), move |_, token| {
                    let reply = super::super::run_helper_observed(
                        &input,
                        &helper,
                        &token,
                        deadline,
                        false,
                        &[],
                        |id| {
                            assert!(started.send(id).is_ok(), "PID receiver closed");
                        },
                    );
                    assert!(done.send(reply.err()).is_ok(), "outcome receiver closed");
                    Err("cancelled")
                })
                .await
            });
            let id = rustix::process::Pid::from_raw(i32::try_from(pid.await?)?).ok_or("pid")?;
            let cancelled_at = Instant::now();
            stop.cancel();
            assert_eq!(task.await?.err(), Some("cancelled"));
            assert_eq!(
                tokio::time::timeout(Duration::from_secs(1), result).await??,
                Some("cancelled")
            );
            // Paused time cannot measure the OS process reap.
            assert!(cancelled_at.elapsed() <= Duration::from_secs(1), "slow helper cancellation");
            assert_eq!(rustix::process::test_kill_process(id), Err(rustix::io::Errno::SRCH));
        }
        Ok(())
    }
    #[tokio::test(start_paused = true)]
    async fn running_work_survives_cancellation_and_serves_late_subscribers()
    -> Result<(), Box<dyn std::error::Error>> {
        let _queue = LIVE_QUEUE.lock().await;
        let uri = Uri::parse("file:///test-cancel.bmp")?;
        let deadline = Instant::now() + Duration::from_secs(3);
        let cancel = CancellationToken::new();
        let token = cancel.clone();
        let first = uri.clone();
        let (started, ready) = tokio::sync::oneshot::channel();
        let (release, wait) = std::sync::mpsc::channel();
        let leader = run(first, &token, deadline, Priority::Visible, Some(""), move |_, _| {
            started.send(()).map_err(|()| "start")?;
            wait.recv().map_err(|_| "test aborted")?;
            Err("original")
        });
        tokio::pin!(leader);
        tokio::select! {
            reply = &mut leader => return Err(format!("leader completed before registration: {:?}", reply.err()).into()),
            signal = ready => signal?,
        }
        let (follower, first) = subscribe(&mut crate::worker::lock(&JOBS), uri.as_str())?;
        assert!(!first, "follower must join the running job");
        cancel.cancel();
        // Fail immediately instead of blocking the sender behind the worker.
        tokio::select! {
            biased;
            reply = &mut leader => assert_eq!(reply.err(), Some("cancelled")),
            () = std::future::ready(()) => return Err("leader still waiting after cancellation".into()),
        }
        let token = CancellationToken::new();
        let (a, b, released) = tokio::join!(
            run(uri.clone(), &token, deadline, Priority::Visible, Some(""), |_, _| Err(
                "duplicate"
            )),
            run(uri, &token, deadline, Priority::Visible, Some(""), |_, _| Err("duplicate")),
            async {
                tokio::task::yield_now().await;
                release.send(())
            }
        );
        drop(follower);
        released?;
        assert_eq!((a.err(), b.err()), (Some("original"), Some("original")));
        Ok(())
    }
    #[test]
    fn rolling_window_is_per_directory() {
        let start = Instant::now();
        let mut rate = Rate::default();
        for _ in 0..200 {
            assert!(rate.allow("a", start), "directory a refused on its first request");
        }
        assert!(
            !rate.allow("a", start + Duration::from_secs(59)),
            "directory a budget reset before 60 seconds"
        );
        assert!(rate.allow("b", start), "directory b shared the depleted budget of a");
        assert!(
            rate.allow("a", start + Duration::from_secs(60)),
            "directory a budget did not reset at 60 seconds"
        );
    }
    #[test]
    fn refresh_never_joins_an_older_thumbnail_flight() {
        let key = |revision| flight_key("file:///same.png", Priority::Visible, revision);
        let fresh = key(None);
        assert_ne!(fresh, key(Some("")), "refresh must not consume a prefetched image");
        assert_ne!(fresh, key(Some("42:1")), "refresh must not consume a cached row");
        assert_ne!(fresh, key(None), "a second refresh must supersede the first");
    }

    #[test]
    fn row_revision_separates_inflight_decodes() -> Result<(), &'static str> {
        let mut jobs = Flights::new();
        let key = |rev| flight_key("file:///same.png", Priority::Visible, Some(rev));
        let (old, first) = subscribe(&mut jobs, &key("42:1"))?;
        let (new, changed) = subscribe(&mut jobs, &key("42:2"))?;
        let (peer, duplicate) = subscribe(&mut jobs, &key("42:2"))?;
        assert!(first && changed && !duplicate, "each revision needs exactly one leader");
        assert!(new.same_channel(&peer), "same revision must share its decode");
        assert!(!old.same_channel(&new), "changed content reused the old decode");
        Ok(())
    }

    #[test]
    fn three_subscriptions_one_dispatch() -> Result<(), &'static str> {
        let mut jobs = Flights::new();
        let (a, first) = subscribe(&mut jobs, "x")?;
        let (b, second) = subscribe(&mut jobs, "x")?;
        let (c, third) = subscribe(&mut jobs, "x")?;
        assert_eq!([first, second, third], [true, false, false]);
        drop(a);
        assert_eq!(jobs["x"].receiver_count(), 2);
        assert!(
            jobs["x"].send(Some(Err("unsupported"))).is_ok(),
            "thumbnail dispatch lost all subscribers for x"
        );
        assert!(
            b.has_changed().unwrap_or(false) && c.has_changed().unwrap_or(false),
            "coalesced result did not reach both subscribers for x"
        );
        Ok(())
    }
}
