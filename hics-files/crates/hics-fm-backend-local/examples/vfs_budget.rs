//! Release-only VFS §13.1 workloads. The controller checks placement and budgets.
use hics_fm_backend_local::{LocalBackend, budget};
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{ListOptions, OpContext, PollState, VfsBackend, WatchMode, mounts, view_cache};
use std::{
    fs::{self, File},
    os::unix::fs::FileExt,
    path::Path,
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn request() -> OpContext {
    OpContext::new(DirGeneration(1))
}
fn uri(path: &Path) -> Result<Uri> {
    Ok(Uri::from_absolute_bytes(path.as_os_str().as_encoded_bytes())?)
}

async fn listing(path: &Path, n: usize, memory: bool) -> Result<(u128, u128, usize)> {
    let dir = uri(path)?;
    let mut seen = vec![false; n];
    let mut first = None;
    let mut peak = 0;
    let baseline = if memory { budget::allocated()? } else { 0 };
    let start = Instant::now();
    let mut stream = LocalBackend.list(&dir, ListOptions::default(), request())?;
    let total = loop {
        let batch = stream.next().await.ok_or("incomplete stream")??;
        let elapsed = start.elapsed().as_nanos();
        if first.is_none() && (batch.complete || batch.entries.is_empty()) {
            return Err("no partial batch".into());
        }
        first.get_or_insert(elapsed);
        if memory {
            peak = peak.max(budget::allocated()?.saturating_sub(baseline));
        }
        for entry in batch.entries {
            let i = std::str::from_utf8(entry.name.as_bytes())?.parse::<usize>()?;
            if std::mem::replace(seen.get_mut(i).ok_or("bad filename")?, true) {
                return Err("duplicate".into());
            }
        }
        if batch.complete {
            break elapsed;
        }
    };
    stream.close().await?;
    if seen.contains(&false) {
        return Err("missing file".into());
    }
    Ok((first.ok_or("empty")?, total, peak))
}

async fn cache(path: &Path) -> Result<()> {
    if std::env::var("HICS_FM_MEMSTATS").as_deref() != Ok("1") {
        return Err("missing HICS_FM_MEMSTATS".into());
    }
    let baseline = budget::allocated()?;
    let mut peak = 0;
    for i in 0..32 {
        let folder = path.join(i.to_string());
        fs::create_dir(&folder)?;
        for j in 0..1024 {
            File::create_new(folder.join(j.to_string()))?;
        }
        let dir = uri(&folder)?;
        let mut options = ListOptions::default();
        options.stat_all = true;
        options.persistent_identity = true;
        let mut stream = LocalBackend.list(&dir, options, request())?;
        let mut rows = Vec::new();
        loop {
            let batch = stream.next().await.ok_or("cache listing ended early")??;
            rows.extend(batch.entries);
            if batch.complete {
                break;
            }
        }
        stream.close().await?;
        if rows.len() != 1024 || rows.iter().any(|r| r.local_identity.is_none()) {
            return Err("no attributes".into());
        }
        view_cache::publish(view_cache::generation(), &dir, "name", &rows);
        drop(rows);
        if view_cache::preview(&dir, "name", false, false).is_none_or(|v| v.len() != 1024) {
            return Err("no cache hit".into());
        }
        peak = peak.max(budget::allocated()?.saturating_sub(baseline));
    }
    println!("cache {peak}");
    Ok(())
}

fn mount(path: &Path) -> Result<()> {
    use rustix::mount::{UnmountFlags, mount_bind, unmount};
    let src = path.join("src");
    let dst = path.join("dst");
    fs::create_dir(&src)?;
    fs::create_dir(&dst)?;
    let current =
        || -> Result<u64> { Ok(mounts::cached_plan()?.at(&dst).ok_or("missing mount")?.key.mount) };
    let original = current()?;
    mount_bind(&src, &dst)?;
    let start = Instant::now();
    let bound = current();
    let mounted = start.elapsed();
    unmount(&dst, UnmountFlags::empty())?;
    let start = Instant::now();
    let restored = current()?;
    let removed = start.elapsed();
    if original == bound? || original != restored {
        return Err("stale mount generation".into());
    }
    println!("mount {}", mounted.max(removed).as_nanos());
    Ok(())
}

async fn watcher(path: &Path) -> Result<()> {
    let mut jobs = tokio::task::JoinSet::new();
    for i in 0..50 {
        let folder = path.join(i.to_string());
        fs::create_dir(&folder)?;
        let mut watch = LocalBackend.observe(&uri(&folder)?, WatchMode::Shallow, request()).await?;
        watch.set_poll_state(PollState::Background);
        jobs.spawn(async move { watch.next_event().await });
    }
    tokio::task::yield_now().await;
    println!("WATCH_BEGIN");
    if tokio::time::timeout(Duration::from_secs(60), jobs.join_next()).await.is_ok() {
        return Err("watch ended or fired in idle period".into());
    }
    println!("WATCH_END");
    for i in 0..50 {
        File::create_new(path.join(i.to_string()).join("probe"))?;
    }
    while let Some(event) = jobs.join_next().await {
        event??.ok_or("dead watcher")?;
    }
    Ok(())
}

fn micro(path: &Path, report: &Path) -> Result<()> {
    use rustix::fs::{Mode, OFlags, ResolveFlags, openat2};
    let dir = File::open(path)?;
    File::create_new(path.join("0"))?.write_all_at(&[42; 4096], 0)?;
    let mut c = criterion::Criterion::default().without_plots().output_directory(report);
    c.bench_function("stat", |b| {
        b.iter(|| assert!(matches!(budget::single(&dir), Ok(Some(4096)))))
    });
    let read = || -> Result<()> {
        let file = File::from(openat2(
            &dir,
            "0",
            OFlags::RDONLY | OFlags::CLOEXEC,
            Mode::empty(),
            ResolveFlags::BENEATH,
        )?);
        let mut buf = [0; 4096];
        if file.read_at(&mut buf, 0)? != 4096 || buf != [42; 4096] {
            return Err("bad read".into());
        }
        Ok(())
    };
    read()?;
    c.bench_function("read", |b| b.iter(|| assert!(read().is_ok())));
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    hics_fm_backend_local::install_mount_reader();
    let mut args = std::env::args_os().skip(1);
    let mode = args.next().ok_or("mode")?;
    let root = args.next().ok_or("root")?;
    let path = Path::new(&root);
    match mode.to_str().ok_or("mode")? {
        "list" => {
            let n = args.next().ok_or("size")?.to_str().ok_or("size")?.parse()?;
            listing(path, n, false).await?;
            let mut first = Vec::new();
            let mut last = Vec::new();
            for _ in 0..5 {
                let (a, b, _) = listing(path, n, false).await?;
                first.push(a);
                last.push(b);
            }
            first.sort_unstable();
            last.sort_unstable();
            println!("list {} {}", first[2], last[2]);
        },
        "memory" => println!("memory {}", listing(path, 100_000, true).await?.2),
        "ring" | "fallback" => {
            let dir = File::open(path)?;
            let names = (0..100_000).map(|i| i.to_string()).collect::<Vec<_>>();
            let refs = names.iter().map(|name| name.as_bytes()).collect::<Vec<_>>();
            let run = || budget::statx(&dir, &refs, mode == "ring");
            run()?;
            let mut samples = [0; 5];
            for v in &mut samples {
                let start = Instant::now();
                run()?;
                *v = start.elapsed().as_nanos();
            }
            samples.sort_unstable();
            println!("{} {}", mode.to_string_lossy(), samples[2]);
        },
        "mount" => mount(path)?,
        "watch" => watcher(path).await?,
        "cache" => cache(path).await?,
        "micro" => micro(path, Path::new(&args.next().ok_or("report path")?))?,
        _ => return Err("unknown workload".into()),
    }
    Ok(())
}
