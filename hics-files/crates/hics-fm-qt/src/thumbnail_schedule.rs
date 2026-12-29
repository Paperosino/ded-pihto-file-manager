//! Shared admission for full previews, the gallery ribbon and cached hover.
//! Nothing awaits while holding the queue lock. Dropping a ticket unlinks it.
use super::{CancellationToken, Duration, Instant};
use std::collections::VecDeque;
use std::sync::{
    LazyLock, Mutex,
    atomic::{AtomicUsize, Ordering},
};
use tokio::sync::Notify;
const ROUND: [usize; 11] = [0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 2];

static QUEUE: LazyLock<Mutex<Queue>> = LazyLock::new(Mutex::default);
static WAKE: Notify = Notify::const_new();

// One charge per GUI consumer is one MiB, covering the 512 KiB compressed,
// base64, UTF-16 strings, the 256² raster and texture conservatively. The
// configured budget is in MiB, so the unit must match the limit. Held until
// cancellation/destruction.
const COST: usize = 1;
static USED: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Priority {
    Visible,
    Prefetch,
    Background,
}

#[derive(Default)]
struct Queue {
    lanes: [VecDeque<(u64, bool)>; 3],
    cursor: usize,
    next: u64,
    running: usize,
    heavy: bool,
    battery: bool,
    paused: bool,
}
pub(super) struct Ticket {
    id: u64,
    heavy: bool,
    active: bool,
}
pub(super) struct Lease;

impl Queue {
    fn permits_source(&self, mime: &str) -> bool {
        !self.battery
            || matches!(mime, "image/jpeg" | "image/png" | "image/webp" | "image/gif" | "image/bmp")
    }
    fn push(&mut self, lane: Priority, heavy: bool) -> u64 {
        self.next += 1;
        let [visible, prefetch, background] = &mut self.lanes;
        match lane {
            Priority::Visible => visible,
            Priority::Prefetch => prefetch,
            Priority::Background => background,
        }
        .push_back((self.next, heavy));
        self.next
    }
    fn candidate(&self, limit: usize) -> Option<(usize, usize, u64)> {
        if self.paused || self.running >= if self.battery { 1 } else { limit } {
            return None;
        }
        (0..ROUND.len()).find_map(|i| {
            let pos = (self.cursor + i) % ROUND.len();
            let lane = *ROUND.get(pos)?;
            let &(id, heavy) = self.lanes.get(lane)?.front()?;
            (!heavy || !self.heavy).then_some((pos, lane, id))
        })
    }
    fn take(&mut self, id: u64, limit: usize) -> bool {
        let Some((pos, lane, head)) = self.candidate(limit) else { return false };
        if head != id {
            return false;
        }
        let Some((_, heavy)) = self.lanes.get_mut(lane).and_then(VecDeque::pop_front) else {
            return false;
        };
        self.heavy |= heavy;
        self.running += 1;
        self.cursor = (pos + 1) % ROUND.len();
        true
    }
}
impl Drop for Ticket {
    fn drop(&mut self) {
        {
            let mut q = crate::worker::lock(&QUEUE);
            if self.active {
                q.running -= 1;
                if self.heavy {
                    q.heavy = false;
                }
            } else {
                for lane in &mut q.lanes {
                    lane.retain(|(id, _)| *id != self.id);
                }
            }
        }
        WAKE.notify_waiters();
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        USED.fetch_sub(COST, Ordering::Relaxed);
    }
}

pub(super) fn set_paused(paused: bool) {
    // Admission and the last active ticket share a lock. No new ticket can
    // slip between observing an empty queue and acknowledging suspend.
    crate::worker::lock(&QUEUE).paused = paused;
    WAKE.notify_waiters();
}
pub(super) async fn drained(timeout: Duration) -> bool {
    let until = tokio::time::Instant::now() + timeout;
    loop {
        let wake = WAKE.notified();
        {
            let q = crate::worker::lock(&QUEUE);
            if !q.paused {
                return false;
            }
            if q.running == 0 {
                return true;
            }
        }
        if tokio::time::timeout_at(until, wake).await.is_err() {
            return false;
        }
    }
}

// Allow cached results on battery, but do not start a video, a text/SVG
// source the raster thumbnail helper refuses, or an unknown generator. The
// caller supplies the input signature, not the extension.
pub(super) fn permits_source(mime: &str) -> bool {
    crate::worker::lock(&QUEUE).permits_source(mime)
}

pub(super) async fn acquire(
    lane: Priority,
    heavy: bool,
    cancel: &CancellationToken,
    deadline: Instant,
) -> Result<Ticket, &'static str> {
    let id = crate::worker::lock(&QUEUE).push(lane, heavy);
    let mut ticket = Ticket { id, heavy, active: false };
    loop {
        let wake = WAKE.notified();
        if cancel.is_cancelled() {
            return Err("cancelled");
        }
        if Instant::now() >= deadline {
            return Err("timeout");
        }
        if crate::worker::lock(&QUEUE).take(id, crate::pools::thumbs()) {
            ticket.active = true;
            WAKE.notify_waiters();
            return Ok(ticket);
        }
        tokio::select! {
            _=cancel.cancelled()=>return Err("cancelled"),
            _=tokio::time::sleep_until(deadline.into())=>return Err("timeout"),
            ()=wake=>{}
        }
    }
}
fn reserve(used: &AtomicUsize, limit: usize) -> bool {
    used.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
        (n + COST <= limit).then_some(n + COST)
    })
    .is_ok()
}
pub(super) async fn policy(thumbnail: bool) -> Result<Option<Lease>, &'static str> {
    static SAMPLE: Mutex<Option<(Instant, bool, usize)>> = Mutex::new(None);
    tokio::task::spawn_blocking(move || {
        let mut sample = crate::worker::lock(&SAMPLE);
        let (_, battery, limit) = *sample.get_or_insert_with(read_policy);
        let (battery, limit) =
            if sample.is_some_and(|(t, _, _)| t.elapsed() >= Duration::from_secs(1)) {
                let current = read_policy();
                *sample = Some(current);
                (current.1, current.2)
            } else {
                (battery, limit)
            };
        crate::worker::lock(&QUEUE).battery = battery;
        WAKE.notify_waiters();
        if !thumbnail {
            return Ok(None);
        }
        if !reserve(&USED, limit) {
            return Err("busy");
        }
        Ok(Some(Lease))
    })
    .await
    .map_err(|_| "worker_failed")?
}
fn read_policy() -> (Instant, bool, usize) {
    let path = crate::preferences::config_path();
    (
        Instant::now(),
        hics_fm_search::on_battery(),
        crate::preferences::thumbnail_memory_mib(path.as_deref()),
    )
}

pub(super) fn boot() -> Duration {
    let t = rustix::time::clock_gettime(rustix::time::ClockId::Boottime);
    Duration::try_from(t).unwrap_or_default()
}
pub(super) fn expired(start: Duration, now: Duration, budget: Duration) -> bool {
    now.saturating_sub(start) >= budget * 2
}
#[cfg(test)]
mod tests {
    use super::super::PreviewMode;
    use super::*;
    #[test]
    fn chapter_memory_pressure() {
        let limit = crate::preferences::thumbnail_memory_mib(None);
        let used = AtomicUsize::new(0);
        let mut admitted = 0;
        for _ in 0..4096 {
            if reserve(&used, limit) {
                admitted += 1;
            }
        }
        let peak = used.load(Ordering::Acquire);
        assert_eq!(peak, admitted * COST);
        assert_eq!(peak, limit);
        assert!(admitted < 4096, "consumer gate never refused");
        eprintln!("CHAPTER memory_mib={peak}");
    }

    #[test]
    fn paused_acquire_times_out_and_resumes() -> Result<(), Box<dyn std::error::Error>> {
        // Suspend state belongs to the whole process. Isolate the real queue
        // from the concurrent decoders exercised by other tests.
        const CHILD: &str = "HICS_FM_PAUSED_ACQUIRE_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let name = "preview::schedule::tests::paused_acquire_times_out_and_resumes";
            let output = std::process::Command::new(std::env::current_exe()?)
                .args(["--exact", name, "--test-threads=1"])
                .env(CHILD, "1")
                .output()?;
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                output.status.success() && stdout.contains("1 passed"),
                "pause child failed: {stdout} {}",
                String::from_utf8_lossy(&output.stderr)
            );
            return Ok(());
        }
        struct Unpause;
        impl Drop for Unpause {
            fn drop(&mut self) {
                set_paused(false);
            }
        }
        let _unpause = Unpause;
        let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build()?;
        runtime.block_on(async {
            let cancel = CancellationToken::new();
            set_paused(true);
            let deadline = Instant::now() + Duration::from_millis(40);
            let paused = tokio::time::timeout(
                Duration::from_secs(1),
                acquire(Priority::Visible, false, &cancel, deadline),
            )
            .await;
            match paused {
                Ok(Err("timeout")) => {},
                Ok(Err(other)) => return Err(format!("paused acquire failed with {other}")),
                Ok(Ok(_)) => return Err("paused acquire succeeded".to_string()),
                Err(_) => return Err("paused acquire exceeded the short deadline".to_string()),
            }

            set_paused(false);
            let deadline = Instant::now() + Duration::from_secs(1);
            match acquire(Priority::Visible, false, &cancel, deadline).await {
                Ok(ticket) => drop(ticket),
                Err(other) => return Err(format!("resumed acquire failed with {other}")),
            }
            Ok(())
        })?;
        Ok(())
    }

    #[test]
    fn sleep_blocks_admission_without_losing_waiters() {
        let mut queue = Queue::default();
        let heavy = queue.push(Priority::Visible, true);
        assert!(queue.take(heavy, 8), "visible decoder did not get the first slot");
        let waiting = queue.push(Priority::Background, false);
        queue.paused = true;
        assert!(!queue.take(waiting, 8), "background decode admitted during sleep");
        assert_eq!(queue.running, 1, "sleep lost the active decoder ticket");
        queue.running -= 1;
        queue.heavy = false;
        assert!(!queue.take(waiting, 8), "free slot bypassed sleep admission");
        queue.paused = false;
        assert!(queue.take(waiting, 8), "resume lost the queued background ticket");
    }

    #[test]
    fn weighted_fairness() -> Result<(), &'static str> {
        let mut q = Queue::default();
        for _ in 0..1000 {
            q.push(Priority::Background, false);
        }
        for _ in 0..10 {
            q.push(Priority::Visible, false);
        }
        for _ in 0..20 {
            q.push(Priority::Prefetch, false);
        }
        let mut lanes = Vec::new();
        for _ in 0..1030 {
            let (_, lane, id) = q.candidate(8).ok_or("lost queued work")?;
            assert!(q.take(id, 8), "ticket {id} rejected");
            lanes.push(lane);
            q.running -= 1;
        }
        assert_eq!(&lanes[..11], &[0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 2]);
        assert_eq!(lanes.iter().filter(|lane| **lane == 2).count(), 1000);
        assert_eq!(q.candidate(8), None);
        Ok(())
    }
    #[test]
    fn admission_limits() {
        for (cpu, max) in [(1, 1), (2, 1), (4, 2), (6, 3), (8, 4), (64, 4)] {
            let mut q = Queue::default();
            for i in 0..100 {
                let id = q.push(Priority::Visible, false);
                assert_eq!(q.take(id, (cpu / 2).clamp(1, 4)), i < max, "cpu {cpu} at {i}");
            }
            assert_eq!(q.running, max);
        }
        let mut q = Queue::default();
        let first = q.push(Priority::Visible, true);
        let second = q.push(Priority::Visible, true);
        assert!(q.take(first, 16), "first heavy job rejected");
        assert!(!q.take(second, 16), "two heavy jobs admitted");
        q.battery = true;
        assert!(!q.permits_source("video/mp4"), "video admitted on battery");
        assert!(
            !q.permits_source("application/octet-stream"),
            "unknown binary source admitted on battery"
        );
        assert!(
            !q.permits_source("text/plain"),
            "plain text admitted on battery although the thumbnail helper only renders rasters"
        );
        assert!(
            !q.permits_source("image/svg+xml"),
            "SVG admitted on battery although the thumbnail helper only renders rasters"
        );
        assert!(q.permits_source("image/png"), "PNG blocked on battery");
        let other = q.push(Priority::Background, false);
        assert!(!q.take(other, 16), "extra worker on battery");
        q.battery = false;
        assert!(q.take(other, 16), "AC did not release background work");
    }
    #[test]
    fn memory_config() -> Result<(), Box<dyn std::error::Error>> {
        use crate::preferences::thumbnail_memory_mib;
        let root = tempfile::tempdir()?;
        let path = root.path().join("config.toml");
        assert_eq!(thumbnail_memory_mib(Some(&path)), 192);
        for key in ["thumbs.memory_budget_mib", r#""org.hics.files.thumbs.memory_budget_mib""#] {
            std::fs::write(&path, format!("version=1\n{key}=12\n"))?;
            let limit = thumbnail_memory_mib(Some(&path));
            assert_eq!(limit, 12);
            let used = AtomicUsize::new(0);
            for i in 0..5000 {
                assert_eq!(reserve(&used, limit), i < 12, "consumer {i}");
            }
            assert_eq!(used.load(Ordering::Relaxed), 12);
        }
        Ok(())
    }
    #[test]
    fn resumed_requests_expire_after_their_mode_budget() {
        let start = boot();
        for (mode, secs) in [
            (PreviewMode::Full, 2),
            (PreviewMode::Thumbnail, 5),
            (PreviewMode::RefreshThumbnail, 5),
            (PreviewMode::Prefetch, 5),
            (PreviewMode::CacheOnly, 10),
        ] {
            let limit = Duration::from_secs(secs);
            assert_eq!(mode.budget(), limit);
            assert!(!expired(start, start + limit, limit), "valid request expired at {secs}s");
            assert!(
                expired(start, start + limit * 2 + Duration::from_secs(60), limit),
                "resumed stale request exposed"
            );
        }
    }
}
