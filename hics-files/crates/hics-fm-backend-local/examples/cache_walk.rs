//! Exercise the public watcher and directory size APIs on an isolated disk fixture.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, EntryId, EntryName, Uri};
use hics_fm_vfs::{
    BackendRegistry, DirEntry, EntryKind, OpContext, VfsBackend, WatchMode, view_cache as cache,
};
use std::{
    fs,
    os::unix::{ffi::OsStrExt, fs::PermissionsExt},
    sync::Arc,
    time::Duration,
};
fn context() -> OpContext {
    OpContext::new(DirGeneration(1))
}
fn rss() -> std::io::Result<u64> {
    let text = fs::read_to_string("/proc/self/status")?;
    text.lines()
        .find(|l| l.starts_with("VmRSS:"))
        .and_then(|l| l.split_whitespace().nth(1)?.parse().ok())
        .ok_or_else(|| std::io::Error::other("no RSS"))
}
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    hics_fm_backend_local::install_mount_reader();
    let root = std::path::PathBuf::from(std::env::args_os().nth(2).ok_or("missing fixture path")?);
    let uri = Uri::from_absolute_bytes(root.as_os_str().as_bytes())?;
    if std::env::args().nth(1).as_deref() == Some("bind") {
        let mut lost = hics_fm_vfs::mounts::removals();
        let path = root.join("loop");
        let plan = hics_fm_vfs::mounts::cached_plan()?;
        let key = &plan.at(&path).ok_or("missing bind")?.key;
        let tally = tokio::time::timeout(
            Duration::from_secs(4),
            LocalBackend.directory_size(&uri, context()),
        )
        .await??;
        assert_eq!(tally.skipped, 1);
        assert_eq!(tally.entries(), 2);
        let before = cache::generation();
        if !std::process::Command::new("umount").arg(&path).status()?.success() {
            return Err("umount failed".into());
        }
        hics_fm_vfs::mounts::cached_plan()?;
        assert_eq!(&lost.try_recv()?.0.key, key);
        assert_ne!(before, cache::generation());
        println!("PASS bind boundary and removal");
        return Ok(());
    }
    fs::create_dir(root.join("locked"))?;
    fs::write(root.join("locked/hidden"), b"ignored")?;
    fs::write(root.join("visible"), b"a")?;
    fs::set_permissions(root.join("locked"), fs::Permissions::from_mode(0o000))?;
    let tally = LocalBackend.directory_size(&uri, context()).await;
    fs::set_permissions(root.join("locked"), fs::Permissions::from_mode(0o700))?;
    let tally = tally?;
    assert_eq!(tally.skipped, 1);
    assert_eq!(tally.entries(), 2);
    println!("PASS denied subtree");
    fs::File::open(root.join("visible"))?.set_modified(std::time::UNIX_EPOCH)?;
    let target = Uri::from_absolute_bytes(root.join("visible").as_os_str().as_bytes())?;
    let read = || {
        LocalBackend.stat(
            &target,
            hics_fm_vfs::Follow::NoFollow,
            hics_fm_vfs::StatSync::Cached,
            context(),
        )
    };
    let original = read().await?;
    let mut watch = LocalBackend.observe(&uri, WatchMode::Shallow, context()).await?;
    let mut row = DirEntry::new(EntryId(1), EntryName::new(b"visible".to_vec())?, EntryKind::File);
    row.local_identity = original.local_identity;
    row.modified = original.mtime;
    let put = || cache::publish(cache::generation(), &uri, "name", std::slice::from_ref(&row));
    let hit = || cache::preview(&uri, "name", false, false).is_some();
    put();
    let (release, gate) = tokio::sync::oneshot::channel::<()>();
    let refreshed = tokio::spawn({
        let target = target.clone();
        let uri = uri.clone();
        let mut row = row.clone();
        async move {
            gate.await.map_err(|_| std::io::Error::other("gate closed"))?;
            let ticket = cache::generation();
            let stat = LocalBackend
                .stat(
                    &target,
                    hics_fm_vfs::Follow::NoFollow,
                    hics_fm_vfs::StatSync::Cached,
                    context(),
                )
                .await?;
            row.modified = stat.mtime;
            cache::publish(ticket, &uri, "name", &[row]);
            Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
        }
    });
    let started = std::time::Instant::now();
    assert!(hit(), "missing immediate preview");
    println!("preview_us {}", started.elapsed().as_micros());
    assert!(!refreshed.is_finished(), "refresh bypassed gate");
    fs::write(root.join("visible"), b"changed")?;
    tokio::time::timeout(Duration::from_secs(5), watch.next_event())
        .await??
        .ok_or("watch ended")?;
    assert!(!hit(), "watch retained stale view");
    let fresh = read().await?;
    assert_ne!(fresh.mtime, original.mtime);
    release.send(()).map_err(|()| "refresh gone")?;
    refreshed.await?.map_err(|e| e.to_string())?;
    let result = cache::preview(&uri, "name", false, false).ok_or("lost refresh")?;
    assert_eq!(result[0].modified, fresh.mtime);
    println!("PASS immediate preview and refresh");
    let mut registry = BackendRegistry::default();
    registry.register("file", "first", 1, Arc::new(LocalBackend))?;
    put();
    registry.register("file", "second", 2, Arc::new(LocalBackend))?;
    assert!(!hit(), "provider switch retained stale view");
    println!("PASS watch and provider");
    let limit: usize =
        fs::read_to_string("/proc/sys/fs/inotify/max_queued_events")?.trim().parse()?;
    if limit > 262144 {
        return Err("host event queue exceeds test budget".into());
    }
    for _ in 0..=limit / 2 {
        fs::rename(root.join("visible"), root.join("alternate"))?;
        fs::rename(root.join("alternate"), root.join("visible"))?;
    }
    tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            put();
            let event = watch.next_event().await?.ok_or("lost watch")?;
            if event == hics_fm_vfs::WatchEvent::Overflow {
                assert!(!hit(), "overflow kept cached rows");
                return Ok::<(), Box<dyn std::error::Error>>(());
            }
        }
    })
    .await??;
    println!("PASS kernel overflow");
    let mut rows = vec![row; 4096];
    for (i, item) in rows.iter_mut().enumerate() {
        item.local_identity.as_mut().ok_or("missing inode")?.inode = u64::try_from(i)?;
    }
    let before = rss()?;
    for n in 0..80 {
        let dir = Uri::parse(&format!("file:///cache{n}"))?;
        cache::publish(cache::generation(), &dir, "name", &rows);
    }
    let growth = rss()?.saturating_sub(before);
    assert!(growth < 64 * 1024, "RSS exceeded budget");
    println!("RSS delta KiB {growth}");
    println!("PASS bounded previews");
    Ok(())
}
