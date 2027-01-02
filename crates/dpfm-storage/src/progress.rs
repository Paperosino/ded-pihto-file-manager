//! Per-transfer observations. An offset measures local bytes accepted by the
//! transfer path. Completion still depends on the backend's publication receipt.
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Snapshot of a live network operation.
pub struct Sample {
    /// Mean data rate since the last restart in bytes per second.
    pub rate: u64,
    /// Remaining seconds when the total is known and data is moving.
    pub remaining: Option<u64>,
    /// No new data for at least ten seconds.
    pub slow: bool,
}
struct State {
    start: Instant,
    last: Instant,
    done: u64,
    total: Option<u64>,
}
#[derive(Clone)]
// LOCK: Concurrent transfers update correlated byte counts and timing in one transaction.
pub(crate) struct Meter(Arc<Mutex<State>>, Option<crate::metrics::Sample>);
impl State {
    fn new(now: Instant) -> Self {
        Self { start: now, last: now, done: 0, total: None }
    }
    fn update(&mut self, done: u64, total: Option<u64>, now: Instant) {
        if done < self.done {
            self.start = now;
        }
        if done != self.done {
            self.last = now;
        }
        self.done = done;
        self.total = total;
    }
    fn sample(&self, now: Instant) -> Sample {
        let slow = now.duration_since(self.last) >= Duration::from_secs(10);
        let millis = now.duration_since(self.start).as_millis().max(1);
        let rate = if slow {
            0
        } else {
            u64::try_from(u128::from(self.done) * 1000 / millis).unwrap_or(u64::MAX)
        };
        let remaining = self
            .total
            .filter(|&t| rate > 0 && t > self.done)
            .map(|t| (t - self.done).div_ceil(rate));
        Sample { rate, remaining, slow }
    }
}
tokio::task_local! {static ACTIVE:Meter;}
impl Meter {
    pub(crate) fn current() -> Option<Self> {
        ACTIVE.try_with(Clone::clone).ok()
    }
    pub(crate) fn record(&self, done: u64, total: Option<u64>) {
        if let Some(metric) = &self.1 {
            metric.bytes(done);
        }
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).update(
            done,
            total,
            Instant::now(),
        );
    }
}
pub(crate) fn record(done: u64, total: Option<u64>) {
    let _active = ACTIVE.try_with(|m| m.record(done, total));
}
/// Sample only while this operation is live. Dropping the owner stops updates.
pub async fn observe<T>(work: impl Future<Output = T>, mut update: impl FnMut(Sample)) -> T {
    let meter =
        // LOCK: Concurrent transfers update correlated byte counts and timing in one transaction.
        Meter(Arc::new(Mutex::new(State::new(Instant::now()))), crate::metrics::Sample::current());
    let future = ACTIVE.scope(meter.clone(), work);
    tokio::pin!(future);
    let mut clock = tokio::time::interval(Duration::from_millis(250));
    clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut last = None;
    loop {
        tokio::select! {
            biased;
            result=&mut future=>return result,
            _=clock.tick()=>{
                let sample=meter.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).sample(Instant::now());
                if (sample.rate!=0 || sample.slow || last.is_some()) && last!=Some(sample){
                    update(sample);
                    last=Some(sample);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eta_stall_retry_and_unknown_length() {
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        let mut meter = State::new(start);
        meter.update(100, Some(501), at(2));
        assert_eq!(meter.sample(at(2)), Sample { rate: 50, remaining: Some(9), slow: false });
        assert!(
            !meter.sample(at(11)).slow,
            "progress at 11 seconds was marked slow only 9 seconds after the last update"
        );
        assert_eq!(meter.sample(at(12)), Sample { rate: 0, remaining: None, slow: true });
        let mut slow_link = State::new(start);
        slow_link.update(1, Some(4), at(12));
        assert!(
            !slow_link.sample(at(12)).slow,
            "fresh 1-byte update at 12 seconds was incorrectly treated as a stalled transfer"
        );
        meter.update(0, None, at(13));
        meter.update(72, None, at(15));
        assert_eq!(meter.sample(at(15)), Sample { rate: 36, remaining: None, slow: false });
        meter.update(u64::MAX, Some(u64::MAX), at(16));
        assert!(
            meter.sample(at(16)).remaining.is_none(),
            "complete u64::MAX transfer at 16 seconds still has an ETA"
        );
    }
}
