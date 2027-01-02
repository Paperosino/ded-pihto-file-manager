//! backoff module for transfer.
use std::time::Duration;
pub(super) const INTERACTIVE: usize = 5;

pub(super) fn delay(attempt: usize, random: u64) -> Duration {
    let base = [1000, 2000, 4000, 8000, 16000].get(attempt).copied().unwrap_or(30000);
    Duration::from_millis(base * 4 / 5 + random % (base * 2 / 5 + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jitter_bounds_match_the_schedule() {
        assert_eq!(INTERACTIVE, 5);
        assert_eq!(delay(usize::MAX, 0), Duration::from_secs(24));
        for (attempt, base) in [1000, 2000, 4000, 8000, 16000, 30000].into_iter().enumerate() {
            for seed in [0, 1, base * 2 / 5, u64::MAX] {
                let time = delay(attempt, seed);
                let lower = Duration::from_millis(base * 4 / 5);
                let upper = Duration::from_millis(base * 6 / 5);
                assert!(
                    (lower..=upper).contains(&time),
                    "backoff base {base} ms: expected {lower:?}..={upper:?}, got {time:?}"
                );
            }
        }
    }
}
