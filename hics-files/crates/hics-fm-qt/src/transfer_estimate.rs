//! Estimates logical data preparation for one observed copy attempt, never finalization.
use hics_fm_vfs::{CopyProgressSnapshot, CopyStage};
use std::time::{Duration, Instant};

const WINDOW_SECONDS: f64 = 3.0;
const STALE_AFTER: Duration = Duration::from_secs(3);
const MIN_ETA_AGE: Duration = Duration::from_secs(2);
const MAX_ETA_SECONDS: f64 = 7.0 * 24.0 * 3600.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Estimate {
    pub speed_bps: Option<f64>,
    pub eta_seconds: Option<f64>,
    pub stalled: bool,
}
#[derive(Default)]
pub(crate) struct TransferEstimate {
    baseline: Option<Baseline>,
}
struct Baseline {
    attempt: u64,
    total: u64,
    started: Instant,
    previous_at: Instant,
    previous_bytes: u64,
    previous_logical: u64,
    last_advance: Instant,
    ema: Option<f64>,
    coverage_ema: Option<f64>,
}
impl TransferEstimate {
    pub(crate) fn observe(&mut self, sample: CopyProgressSnapshot, now: Instant) -> Estimate {
        let Some(total) = sample.total_bytes.filter(|&n| n > 0) else {
            self.baseline = None;
            return Estimate::default();
        };
        let transferred = sample.data_bytes.unwrap_or(sample.logical_bytes);
        if sample.stage != CopyStage::Data
            || sample.attempt == 0
            || sample.logical_bytes > total
            || transferred > sample.logical_bytes
        {
            self.baseline = None;
            return Estimate::default();
        }
        let reset = self.baseline.as_ref().is_none_or(|previous| {
            previous.attempt != sample.attempt
                || previous.total != total
                || previous.previous_bytes > transferred
                || previous.previous_logical > sample.logical_bytes
                || now < previous.previous_at
        });
        if reset {
            self.baseline = Some(Baseline {
                attempt: sample.attempt,
                total,
                started: now,
                previous_at: now,
                previous_bytes: transferred,
                previous_logical: sample.logical_bytes,
                last_advance: now,
                ema: None,
                coverage_ema: None,
            });
            return Estimate::default();
        }
        let Some(previous) = self.baseline.as_mut() else {
            return Estimate::default();
        };
        let elapsed = now.duration_since(previous.previous_at).as_secs_f64();
        if elapsed > 0.0 {
            // Subtract integers first so small advances near u64::MAX are not rounded away.
            let delta = transferred - previous.previous_bytes;
            let coverage = sample.logical_bytes - previous.previous_logical;
            if coverage > 0 {
                previous.last_advance = now;
            }
            let alpha = -(-elapsed / WINDOW_SECONDS).exp_m1();
            let smooth = |rate: Option<f64>, change: u64| {
                let instantaneous = change as f64 / elapsed;
                match rate {
                    Some(old) => Some(old + alpha * (instantaneous - old)),
                    None if change > 0 => Some(instantaneous),
                    None => None,
                }
            };
            previous.ema = smooth(previous.ema, delta);
            previous.coverage_ema = smooth(previous.coverage_ema, coverage);
            previous.previous_logical = sample.logical_bytes;
            previous.previous_at = now;
            previous.previous_bytes = transferred;
        }
        if now.duration_since(previous.last_advance) >= STALE_AFTER {
            return Estimate { stalled: true, ..Estimate::default() };
        }
        let speed = previous.ema.filter(|rate| rate.is_finite() && *rate > 0.0);
        // ETA divides a logical distance by logical coverage per second.
        let eta = previous.coverage_ema.and_then(|rate| {
            let old_enough = now.duration_since(previous.started) >= MIN_ETA_AGE;
            let enough_data = u128::from(sample.logical_bytes) * 100 >= u128::from(total) * 5;
            let remaining = total.saturating_sub(sample.logical_bytes);
            if !old_enough || !enough_data || remaining == 0 {
                return None;
            }
            let seconds = (remaining as f64 / rate).ceil();
            (seconds.is_finite() && seconds > 0.0 && seconds <= MAX_ETA_SECONDS).then_some(seconds)
        });
        Estimate { speed_bps: speed, eta_seconds: eta, stalled: false }
    }
}

/// One budget for preflight and transfer, including phase transitions.
pub(crate) const UPDATE_PERIOD: Duration = Duration::from_millis(100);

pub(crate) struct ProgressClock(Instant);

impl ProgressClock {
    pub fn new() -> Self {
        Self(Instant::now())
    }

    pub fn take(&mut self, now: Instant) -> bool {
        if now.saturating_duration_since(self.0) < UPDATE_PERIOD {
            return false;
        }
        self.0 = now;
        true
    }
}

#[test]
fn phase_changes_and_late_ticks_do_not_burst() {
    let mut clock = ProgressClock::new();
    let start = clock.0;
    for (ms, due) in
        [(0, false), (99, false), (100, true), (100, false), (399, true), (400, false), (499, true)]
    {
        assert_eq!(clock.take(start + Duration::from_millis(ms)), due);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn data(attempt: u64, bytes: u64, total: u64) -> CopyProgressSnapshot {
        CopyProgressSnapshot {
            attempt,
            logical_bytes: bytes,
            data_bytes: None,
            total_bytes: Some(total),
            stage: CopyStage::Data,
        }
    }
    fn close(actual: Option<f64>, expected: f64) {
        assert!(
            actual.is_some_and(|n| (n - expected).abs() <= expected.abs().max(1.0) * 1e-10),
            "{actual:?} != {expected}"
        );
    }
    #[test]
    fn time_weighted_ema_decays_on_zero_delta_and_recovers_after_stall() {
        let mut estimator = TransferEstimate::default();
        let t = Instant::now();
        estimator.observe(data(1, 0, 10000), t);
        close(
            estimator.observe(data(1, 1000, 10000), t + Duration::from_secs(1)).speed_bps,
            1000.0,
        );
        let at_two = estimator.observe(data(1, 1000, 10000), t + Duration::from_secs(2));
        close(at_two.speed_bps, 1000.0 * (-1.0_f64 / 3.0).exp());
        assert!(at_two.eta_seconds.is_some(), "two-second estimate missing ETA");
        let stalled = estimator.observe(data(1, 1000, 10000), t + Duration::from_secs(4));
        assert_eq!(stalled, Estimate { stalled: true, ..Estimate::default() });
        let resumed = estimator.observe(data(1, 1100, 10000), t + Duration::from_millis(4100));
        assert!(!resumed.stalled, "resumed transfer still stalled");
        assert!(
            resumed.speed_bps.is_some_and(|n| n > 0.0 && n < 1000.0),
            "resumed speed outside (0,1000): {:?}",
            resumed.speed_bps
        );
    }
    #[test]
    fn eta_requires_both_age_and_five_percent_and_excludes_finalization() {
        let mut estimator = TransferEstimate::default();
        let t = Instant::now();
        estimator.observe(data(1, 0, 1000), t);
        assert!(
            estimator.observe(data(1, 49, 1000), t + Duration::from_secs(1)).eta_seconds.is_none(),
            "ETA appeared before warmup"
        );
        assert!(
            estimator.observe(data(1, 49, 1000), t + Duration::from_secs(2)).eta_seconds.is_none(),
            "ETA appeared below five percent"
        );
        assert!(
            estimator
                .observe(data(1, 50, 1000), t + Duration::from_millis(2100))
                .eta_seconds
                .is_some(),
            "ETA missing after both thresholds"
        );
        let mut finalizing = data(1, 1000, 1000);
        finalizing.stage = CopyStage::Finalizing;
        assert_eq!(estimator.observe(finalizing, t + Duration::from_secs(3)), Estimate::default());
        estimator.observe(data(2, 0, 1000), t + Duration::from_secs(4));
        assert!(
            estimator.observe(data(2, 500, 1000), t + Duration::from_secs(5)).eta_seconds.is_none(),
            "finalization still exposes ETA"
        );
        assert!(
            estimator.observe(data(2, 750, 1000), t + Duration::from_secs(6)).eta_seconds.is_some(),
            "active transfer did not regain ETA"
        );
    }
    #[test]
    fn retries_size_changes_backwards_counters_and_clock_reset_baseline() {
        let mut estimator = TransferEstimate::default();
        let t = Instant::now();
        estimator.observe(data(1, 0, 1000), t);
        assert!(
            estimator.observe(data(1, 100, 1000), t + Duration::from_secs(1)).speed_bps.is_some(),
            "second sample has no speed"
        );
        for (sample, seconds) in [
            (data(2, 200, 1000), 2),
            (data(2, 300, 2000), 3),
            (data(2, 250, 2000), 4),
            (data(2, 300, 2000), 3),
        ] {
            assert_eq!(
                estimator.observe(sample, t + Duration::from_secs(seconds)),
                Estimate::default()
            );
        }
        assert_eq!(estimator.observe(CopyProgressSnapshot::default(), t), Estimate::default());
        assert_eq!(estimator.observe(data(0, 1, 2), t), Estimate::default());
        assert_eq!(estimator.observe(data(1, 0, 0), t), Estimate::default());
    }
    #[test]
    fn irregular_sampling_and_same_instant_do_not_double_count_bytes() {
        let mut estimator = TransferEstimate::default();
        let t = Instant::now();
        estimator.observe(data(1, 0, 10000), t);
        for (milliseconds, bytes) in
            [(100, 50), (1000, 500), (1000, 525), (1050, 525), (3000, 1500)]
        {
            close(
                estimator
                    .observe(data(1, bytes, 10000), t + Duration::from_millis(milliseconds))
                    .speed_bps,
                500.0,
            );
        }
    }
    #[test]
    fn large_integer_deltas_survive_and_unbounded_eta_is_hidden() {
        let mut estimator = TransferEstimate::default();
        let t = Instant::now();
        estimator.observe(data(1, u64::MAX - 3, u64::MAX), t);
        close(
            estimator
                .observe(data(1, u64::MAX - 2, u64::MAX), t + Duration::from_secs(1))
                .speed_bps,
            1.0,
        );
        let next = estimator.observe(data(1, u64::MAX - 1, u64::MAX), t + Duration::from_secs(2));
        close(next.speed_bps, 1.0);
        close(next.eta_seconds, 1.0);
        estimator.observe(data(2, 0, u64::MAX), t + Duration::from_secs(3));
        estimator.observe(data(2, 1, u64::MAX), t + Duration::from_secs(4));
        let huge = estimator.observe(data(2, u64::MAX / 20, u64::MAX), t + Duration::from_secs(5));
        assert!(
            huge.speed_bps.is_some_and(f64::is_finite),
            "large delta yielded invalid speed: {:?}",
            huge.speed_bps
        );
        assert!(huge.eta_seconds.is_none(), "huge transfer displayed unbounded ETA"); // Just under 5%, integer comparison must not round up.
        let baseline = u64::MAX / 20 + 1;
        estimator.observe(data(3, baseline, u64::MAX), t + Duration::from_secs(6));
        estimator.observe(data(3, baseline + 1, u64::MAX), t + Duration::from_secs(7));
        let too_long =
            estimator.observe(data(3, baseline + 2, u64::MAX), t + Duration::from_secs(8));
        close(too_long.speed_bps, 1.0);
        assert!(too_long.eta_seconds.is_none(), "ETA beyond representable horizon displayed");
    }
}
