//! One raster pass supplies both gallery sizes. Only queued work belongs to subscribers.
use super::{CancellationToken, Duration, Instant, LazyLock, PreparedReply, SLOTS, Uri, prepare};
use std::{
    collections::{HashMap, VecDeque},
    sync::Mutex,
};
use tokio::sync::watch;

type Reply = Result<PreparedReply, &'static str>;
type Subscription = (watch::Receiver<Option<Reply>>, bool);
type Flights = HashMap<String, watch::Sender<Option<Reply>>>;
static JOBS: LazyLock<Mutex<Flights>> = LazyLock::new(Mutex::default);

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
) -> Reply {
    // Refuse automatic reads before opening the source, including mounts
    // exposed as file: by sshfs/GVfs. Explicit full previews remain available.
    if !hics_fm_vfs::mounts::MountPlan::load().await.allows_automatic_thumbnail(&uri) {
        return Err("unsupported");
    }
    run(uri, cancel, deadline, mode == super::PreviewMode::CacheOnly, move |uri| {
        prepare(&uri, &CancellationToken::new(), deadline, mode)
    })
    .await
}

async fn run(
    uri: Uri,
    cancel: &CancellationToken,
    deadline: Instant,
    cache_only: bool,
    work: impl FnOnce(Uri) -> Reply + Send + 'static,
) -> Reply {
    let key = if cache_only { format!("cached:{}", uri.as_str()) } else { uri.as_str().to_owned() };
    let (mut rx, leader) = subscribe(&mut *JOBS.lock().map_err(|_| "worker_failed")?, &key)?;
    if leader {
        tokio::spawn(async move {
            let mut retired = false;
            let outcome = async {
                let permit = tokio::select! {
                    _ = tokio::time::sleep_until(deadline.into()) => return Err("timeout"),
                    slot = SLOTS.clone().acquire_owned() => slot.map_err(|_| "worker_failed")?,
                };
                // Removal and the final subscriber check must be atomic with subscribe.
                {
                    let mut jobs = JOBS.lock().map_err(|_| "worker_failed")?;
                    if jobs.get(&key).is_some_and(|tx| tx.receiver_count() == 0) {
                        jobs.remove(&key);
                        retired = true;
                        return Err("cancelled");
                    }
                }
                tokio::task::spawn_blocking(move || {
                    let _permit = permit;
                    work(uri)
                })
                .await
                .unwrap_or(Err("worker_failed"))
            }
            .await;
            if retired {
                return;
            }
            if let Ok(mut jobs) = JOBS.lock() {
                if let Some(tx) = jobs.remove(&key) {
                    let _ = tx.send(Some(outcome));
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
pub(super) fn admit(uri: &str) -> Result<(), &'static str> {
    static RATE: LazyLock<Mutex<Rate>> = LazyLock::new(Mutex::default);
    let parent = uri.rsplit_once('/').ok_or("unsupported")?.0;
    RATE.lock()
        .map_err(|_| "worker_failed")?
        .allow(parent, Instant::now())
        .then_some(())
        .ok_or("busy")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test(flavor = "current_thread")]
    async fn running_work_survives_cancellation_and_serves_late_subscribers()
    -> Result<(), Box<dyn std::error::Error>> {
        let uri = Uri::parse("file:///test-cancel.bmp")?;
        let deadline = Instant::now() + Duration::from_secs(3);
        let cancel = CancellationToken::new();
        let token = cancel.clone();
        let first = uri.clone();
        let (started, ready) = tokio::sync::oneshot::channel();
        let (release, wait) = std::sync::mpsc::channel();
        let leader = tokio::spawn(async move {
            run(first, &token, deadline, false, move |_| {
                started.send(()).map_err(|()| "start")?;
                wait.recv_timeout(Duration::from_secs(2)).map_err(|_| "timeout")?;
                Err("original")
            })
            .await
        });
        ready.await?;
        cancel.cancel();
        assert_eq!(leader.await?.err(), Some("cancelled"));
        let token = CancellationToken::new();
        let (a, b, released) = tokio::join!(
            run(uri.clone(), &token, deadline, false, |_| Err("duplicate")),
            run(uri, &token, deadline, false, |_| Err("duplicate")),
            async {
                tokio::task::yield_now().await;
                release.send(())
            }
        );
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
