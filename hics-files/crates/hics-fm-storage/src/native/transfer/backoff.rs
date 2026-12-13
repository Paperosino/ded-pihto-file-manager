use std::time::Duration;
pub(super) const INTERACTIVE: usize = 5;

pub(super) fn delay(attempt: usize, random: u64) -> Duration {
    let base = [1000, 2000, 4000, 8000, 16000, 30000][attempt.min(INTERACTIVE)];
    Duration::from_millis(base * 4 / 5 + random % (base * 2 / 5 + 1))
}

#[test]
fn jitter_bounds_match_the_schedule() {
    assert_eq!(INTERACTIVE, 5);
    assert_eq!(delay(usize::MAX, 0), Duration::from_secs(24));
    for (attempt, base) in [1000, 2000, 4000, 8000, 16000, 30000].into_iter().enumerate() {
        for seed in [0, 1, base * 2 / 5, u64::MAX] {
            let time = delay(attempt, seed);
            assert!(time >= Duration::from_millis(base * 4 / 5));
            assert!(time <= Duration::from_millis(base * 6 / 5));
        }
    }
}
