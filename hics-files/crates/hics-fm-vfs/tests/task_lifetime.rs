//! Run alone in a separate process so unrelated suites cannot move the RSS baseline.
use hics_fm_core::DirGeneration;
use hics_fm_vfs::{OpContext, VfsError};
use std::{sync::Arc, time::Duration};
use tokio::task::JoinSet;
const WIDTH: usize = 10_000;
type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn rss_kib() -> Result<u64> {
    let status = std::fs::read_to_string("/proc/self/status")?;
    Ok(status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))
        .and_then(|v| v.split_whitespace().next())
        .ok_or("VmRSS missing")?
        .parse()?)
}
async fn wave() -> Result {
    let parent = OpContext::new(DirGeneration(1));
    let owner = Arc::new(());
    let weak = Arc::downgrade(&owner);
    let gate = Arc::new(tokio::sync::Barrier::new(WIDTH + 1));
    let mut tasks = JoinSet::new();
    for _ in 0..WIDTH {
        let cx = parent.child();
        let handle = owner.clone();
        let start = gate.clone();
        tasks.spawn(async move {
            start.wait().await;
            cx.cancellation.cancelled().await;
            drop(handle);
            matches!(cx.copy_step().await, Err(VfsError::Cancelled))
        });
    }
    gate.wait().await;
    assert_eq!(
        Arc::strong_count(&owner),
        WIDTH + 1,
        "all workers must coexist before cancellation"
    );
    drop(owner);
    parent.cancellation.cancel();
    parent.cancellation.cancel();
    let mut joined = 0;
    while let Some(outcome) = tasks.join_next().await {
        assert!(outcome?, "child {joined} failed to observe cancellation");
        joined += 1;
    }
    assert_eq!(joined, WIDTH, "each child must complete exactly once");
    assert!(weak.upgrade().is_none(), "worker retained its owner after join");
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn repeated_ten_thousand_task_cancellation_has_stable_resident_memory() -> Result {
    // Fixed scheduler and two warmup waves to separate allocator growth from leaks.
    let mut samples = Vec::new();
    for round in 0..7 {
        let started = std::time::Instant::now();
        tokio::time::timeout(Duration::from_secs(15), wave()).await??;
        assert!(started.elapsed() < Duration::from_secs(15), "wave exceeded wall budget");
        if round >= 2 {
            samples.push(rss_kib()?);
        }
    }
    let baseline = samples[0];
    eprintln!("10k cancellation waves, VmRSS KiB {samples:?}");
    assert!(
        samples.iter().all(|v| v.abs_diff(baseline) * 100 <= baseline * 5),
        "post-warmup RSS drift exceeds 5%: {samples:?}"
    );
    Ok(())
}
