//! Runtime teardown shares a single budget with operation drain and view persistence.
use std::time::Duration;
use tokio::runtime::Runtime;

pub(super) const BUDGET: Duration = Duration::from_secs(2);

pub(super) fn finish(runtime: Runtime, remaining: Duration) {
    runtime.shutdown_timeout(remaining.min(BUDGET));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, time::Instant};

    #[test]
    fn paused_runtime_limits_blocked_worker_shutdown_to_remaining_budget()
    -> Result<(), Box<dyn std::error::Error>> {
        // shutdown_timeout itself uses a real blocking wait. Freeze async time only.
        assert_eq!(BUDGET, Duration::from_secs(2));
        for remaining in [BUDGET, Duration::ZERO] {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .start_paused(true)
                .build()?;
            let (entered, ready) = mpsc::channel();
            let (release, gate) = mpsc::channel();
            let (finished, done) = mpsc::channel();
            let worker = rt.spawn_blocking(move || {
                if entered.send(()).is_ok() {
                    let result = gate.recv_timeout(Duration::from_secs(6));
                    assert!(
                        finished.send(result).is_ok(),
                        "shutdown lost the blocking completion receiver"
                    );
                }
            });
            ready.recv_timeout(BUDGET)?;
            let start = Instant::now();
            finish(rt, remaining);
            let elapsed = start.elapsed();
            release.send(())?;
            done.recv_timeout(BUDGET)??;
            drop(worker);
            assert!(
                elapsed >= remaining && elapsed < remaining + Duration::from_millis(500),
                "budget {remaining:?}, observed {elapsed:?}"
            );
        }
        Ok(())
    }
}
