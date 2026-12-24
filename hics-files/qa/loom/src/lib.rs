//! Controlled schedules for production admission policies.
#[cfg(test)]
#[path = "../../../crates/hics-fm-qt/src/watch_admission.rs"]
mod admission;

#[cfg(test)]
mod tests {
    use crate::admission::{Admission, WatchGate, current};
    use loom::{
        sync::{Arc, Mutex, mpsc},
        thread,
    };
    use std::time::{Duration, Instant};

    // Count outside Loom's virtual scheduler. Exhaustion must fail, not
    // silently truncate exploration as max_permutations would do.
    fn bounded(limit: usize, run: impl Fn() + Send + Sync + 'static) {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let count = std::sync::Arc::new(AtomicUsize::new(0));
        let seen = count.clone();
        let mut builder = loom::model::Builder::new();
        builder.preemption_bound = Some(2);
        builder.max_permutations = None;
        builder.max_duration = None;
        builder.checkpoint_file = None;
        builder.check(move || {
            assert!(seen.fetch_add(1, Ordering::Relaxed) < limit, "model budget exceeded");
            run();
        });
        assert!(count.load(Ordering::Relaxed) >= 2, "model did not vary scheduling");
    }

    #[test]
    fn concurrent_hints_share_one_timer_and_flush() {
        let start = Instant::now();
        bounded(200_000, move || {
            let state = Arc::new(Mutex::new(WatchGate::default()));
            state.lock().unwrap().applied(start);
            let push = || {
                let state = state.clone();
                thread::spawn(move || {
                    let mut gate = state.lock().unwrap();
                    gate.pending = true;
                    gate.admit(start, false)
                })
            };
            let (a, b) = (push(), push());
            let decisions = [a.join().unwrap(), b.join().unwrap()];
            let deadline = start + Duration::from_millis(200);
            assert!(decisions.contains(&Admission::Schedule(deadline)));
            assert!(decisions.contains(&Admission::Waiting));
            let mut gate = state.lock().unwrap();
            gate.scheduled = false;
            assert_eq!(gate.admit(deadline, false), Admission::Start);
            assert_eq!(gate.admit(deadline, false), Admission::Waiting);
        });
    }

    #[test]
    fn old_callback_never_updates_replacement() {
        bounded(100_000, || {
            let registry = Arc::new(Mutex::new((1_u64, false, 0)));
            let delivery = registry.clone();
            let callback = thread::spawn(move || {
                let mut state = delivery.lock().unwrap();
                if current(state.1, state.0, 1) {
                    state.2 += 1;
                }
            });
            {
                let mut state = registry.lock().unwrap();
                state.1 = true;
                state.2 = 0;
            }
            *registry.lock().unwrap() = (2, false, 0);
            callback.join().unwrap();
            assert_eq!(*registry.lock().unwrap(), (2, false, 0));
            assert!(current(false, 2, 2));
        });
    }

    #[test]
    fn discarded_callback_stops_subscription() {
        assert!(!crate::admission::may_advance(Err(()), false));
    }

    // Model the one-outstanding-callback protocol, not Qt's event loop itself.
    #[test]
    fn acknowledged_batches_keep_order_through_overflow() {
        bounded(200_000, || {
            use loom::sync::atomic::{AtomicUsize, Ordering};
            // The producer cannot start another publication while one
            // callback is outstanding. An observer samples that invariant.
            let slot = Arc::new(AtomicUsize::new(0));
            let monitor = slot.clone();
            let observer = thread::spawn(move || {
                assert!(monitor.load(Ordering::Acquire) <= 1, "two callbacks pending");
            });
            let producer = slot.clone();
            let (tx, rx) = mpsc::channel();
            let (ack, wait) = mpsc::channel();
            let worker = thread::spawn(move || {
                let mut sent = 0;
                for (revision, overflow) in [(1, false), (2, true), (3, false), (4, false)] {
                    if overflow {
                        continue;
                    }
                    assert_eq!(producer.fetch_add(1, Ordering::AcqRel), 0);
                    tx.send((sent, revision)).unwrap();
                    let delivered = wait.recv().map(|value| assert_eq!(value, revision));
                    let advance = crate::admission::may_advance(delivered, revision == 4);
                    assert_eq!(advance, revision != 4);
                    if !advance {
                        break;
                    }
                    sent = revision;
                }
            });
            let mut applied = Vec::new();
            for expected in [1, 3, 4] {
                let (previous, revision) = rx.recv().unwrap();
                assert_eq!(previous, applied.len());
                assert_eq!(revision, expected);
                applied.extend(previous + 1..=revision);
                assert_eq!(slot.fetch_sub(1, Ordering::AcqRel), 1);
                ack.send(revision).unwrap();
            }
            worker.join().unwrap();
            observer.join().unwrap();
            assert_eq!(slot.load(Ordering::Acquire), 0);
            assert_eq!(applied, [1, 2, 3, 4]);
        });
    }
}
