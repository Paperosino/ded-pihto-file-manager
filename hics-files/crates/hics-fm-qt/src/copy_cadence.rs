//! Bound the rolling rate by acknowledged Qt deliveries, not worker wakeups.
use super::UPDATE_PERIOD;
use std::time::Duration;
use tokio::time::Instant;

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
