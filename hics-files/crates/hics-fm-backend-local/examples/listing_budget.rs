//! Warm VFS budgets. Fixture construction, verification and teardown are outside the timer.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{ListOptions, OpContext, VfsBackend, VfsError};
use std::time::{Duration, Instant};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn request() -> OpContext {
    OpContext::new(DirGeneration(1))
}

async fn pass(uri: &Uri, count: usize, eager: bool) -> Result<(Duration, Duration)> {
    let mut options = ListOptions::default();
    options.stat_all = eager;
    let mut entries = Vec::with_capacity(count);
    let mut first = None;
    let start = Instant::now();
    let mut stream = LocalBackend.list(uri, options, request())?;
    let elapsed = loop {
        let batch = stream.next().await.ok_or("incomplete listing")??;
        let now = start.elapsed();
        first.get_or_insert(now);
        entries.extend(batch.entries);
        if batch.complete {
            break now;
        }
    };
    stream.close().await?;
    if entries.len() != count {
        return Err("wrong row count".into());
    }
    let mut seen = vec![false; count];
    for entry in entries {
        let index = std::str::from_utf8(entry.name.as_bytes())?.parse::<usize>()?;
        let hit = seen.get_mut(index).ok_or("unexpected filename")?;
        if *hit || (eager && entry.size != Some(0)) || (!eager && entry.size.is_some()) {
            return Err("duplicate or incorrect metadata policy".into());
        }
        *hit = true;
    }
    Ok((first.ok_or("missing first batch")?, elapsed))
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let uri = Uri::from_absolute_bytes(dir.path().as_os_str().as_encoded_bytes())?;
    let mut previous = 0;
    for count in [10_000, 100_000] {
        for i in previous..count {
            std::fs::File::create_new(dir.path().join(i.to_string()))?;
        }
        previous = count;
        let cx = request();
        let mut stream = LocalBackend.list(&uri, ListOptions::default(), cx.clone())?;
        let first = stream.next().await.ok_or("no partial batch")??;
        if first.complete || first.entries.is_empty() {
            return Err("unexpected first batch".into());
        }
        cx.cancellation.cancel();
        if !matches!(stream.next().await, Some(Err(VfsError::Cancelled)))
            || stream.next().await.is_some()
        {
            return Err("cancelled stream published rows or a false EOF".into());
        }
        stream.close().await?;
        for eager in [false, true] {
            pass(&uri, count, eager).await?;
        }
        let mut measurements = [(Vec::new(), Vec::new()), (Vec::new(), Vec::new())];
        for round in 0..5 {
            for eager in [round % 2 == 0, round % 2 != 0] {
                let (first, total) = pass(&uri, count, eager).await?;
                let (starts, totals) = &mut measurements[usize::from(eager)];
                starts.push(first.as_nanos());
                totals.push(total.as_nanos());
            }
        }
        for (policy, (mut starts, mut totals)) in ["lazy", "eager"].into_iter().zip(measurements) {
            starts.sort_unstable();
            totals.sort_unstable();
            println!("LIST {count} {policy} {} {}", starts[2], totals[2]);
        }
    }
    Ok(())
}
