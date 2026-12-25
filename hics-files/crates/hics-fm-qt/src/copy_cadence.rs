//! Bound the rolling rate by acknowledged Qt deliveries, not worker wakeups.
use super::UPDATE_PERIOD;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::time::Instant;

// LOCK: a timer publishes one expiring scheduling hint to directory workers.
// Never held across await or Qt calls. Concurrent jobs may replace the hint,
// but cannot extend a pending batch's single bounded deferral.
static NEXT_TICK: Mutex<Option<Instant>> = Mutex::new(None);

pub(super) fn reserve(deadline: Instant) {
    *NEXT_TICK.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(deadline);
}

fn slot(now: Instant, tick: Instant) -> Option<Instant> {
    let resume = tick + Duration::from_millis(3);
    (tick <= now + Duration::from_millis(22) && now < resume).then_some(resume)
}

pub(crate) fn listing_slot() -> Option<Instant> {
    if ACTIVE.load(Ordering::Relaxed) == 0 {
        return None;
    }
    let tick = (*NEXT_TICK.lock().unwrap_or_else(std::sync::PoisonError::into_inner))?;
    slot(Instant::now(), tick)
}

// Only a scheduling hint: no data are published via this counter. Multiple
// windows share the GUI queue. Drop covers cancellation and worker failure.
static ACTIVE: AtomicUsize = AtomicUsize::new(0);
pub(super) struct ActiveCopy;
impl ActiveCopy {
    pub(super) fn enter() -> Self {
        ACTIVE.fetch_add(1, Ordering::Relaxed);
        Self
    }
}
impl Drop for ActiveCopy {
    fn drop(&mut self) {
        ACTIVE.fetch_sub(1, Ordering::Relaxed);
    }
}

pub(crate) fn listing_batch_size() -> usize {
    if ACTIVE.load(Ordering::Relaxed) == 0 { 1024 } else { 256 }
}

#[derive(Default)]
pub(super) struct Cadence {
    delivered: [Option<Instant>; 10],
    next: usize,
}

impl Cadence {
    pub(super) fn after_delivery(&mut self, scheduled: Instant, acknowledged: Instant) -> Instant {
        self.delivered[self.next] = Some(acknowledged);
        self.next = (self.next + 1) % self.delivered.len();
        // Keep the intended phase across scheduler jitter. After a long stall
        // discard missed ticks and recover at most 10 ms in a single period.
        let target = (scheduled + UPDATE_PERIOD)
            .max(acknowledged + UPDATE_PERIOD - Duration::from_millis(10));
        // Acknowledgement follows the actual signal. The eleventh signal must
        // be at least one second later than the first, even after a stall.
        self.delivered[self.next]
            .map_or(target, |oldest| target.max(oldest + Duration::from_secs(1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn listing_yields_only_inside_one_bounded_delivery_slot() {
        let now = Instant::now();
        let ms = Duration::from_millis;
        assert_eq!(slot(now, now + ms(23)), None, "distant tick must not delay listing");
        assert_eq!(slot(now, now + ms(22)), Some(now + ms(25)), "bound the deferral");
        assert_eq!(slot(now, now), Some(now + ms(3)), "let a due timer queue first");
        assert_eq!(slot(now + ms(3), now), None, "expired hint cannot delay the next batch");
    }

    #[test]
    fn bounded_recovery_never_bursts_or_exceeds_ten_signals() {
        let start = Instant::now();
        let mut scheduled = start;
        let mut cadence = Cadence::default();
        let mut signals = Vec::new();
        for n in 0..500 {
            let jitter = [0, 4, 2, 0, 17, 1, 0, 6, 2, 0, 450][n % 11];
            let signal = scheduled + Duration::from_millis(jitter);
            let ack = signal + Duration::from_millis(n as u64 % 7);
            if n >= 10 {
                assert!(
                    signal >= signals[n - 10] + Duration::from_secs(1),
                    "rolling budget at {n}"
                );
            }
            signals.push(signal);
            scheduled = cadence.after_delivery(scheduled, ack);
            assert!(scheduled >= ack + Duration::from_millis(90), "catch-up burst at {n}");
        }
    }

    #[test]
    fn small_delivery_delays_do_not_accumulate_before_window_is_full() {
        let start = Instant::now();
        let mut next = start;
        let mut cadence = Cadence::default();
        for n in 1..10 {
            next = cadence.after_delivery(next, next + Duration::from_millis(6));
            assert_eq!(next, start + UPDATE_PERIOD * n, "drift at tick {n}");
        }
    }
}
