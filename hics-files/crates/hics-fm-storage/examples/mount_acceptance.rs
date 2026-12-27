//! Isolated mount acceptance. The caller owns the mount and controls the server.
use hics_fm_storage::{Cancellable, cancel, execute, request};
use std::os::unix::ffi::OsStrExt;
use std::time::{Duration, Instant};

static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

fn main() -> std::process::ExitCode {
    if let Some(status) = hics_fm_storage::mounted_probe_process() {
        return status;
    }
    std::process::Termination::report(run())
}
// A process may spawn the worker from any task. A missing procfs children
// interface is not evidence that the worker has been reaped.
fn child_pids() -> std::io::Result<Vec<u32>> {
    let mut ids = Vec::new();
    let mut read = false;
    for task in std::fs::read_dir("/proc/self/task")? {
        match std::fs::read_to_string(task?.path().join("children")) {
            Ok(text) => {
                read = true;
                for child in text.split_whitespace() {
                    ids.push(child.parse().map_err(std::io::Error::other)?);
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {},
            Err(e) => return Err(e),
        }
    }
    if !read {
        return Err(std::io::Error::other("cannot inspect process children"));
    }
    Ok(ids)
}

async fn see_probe() -> std::io::Result<u32> {
    loop {
        for pid in child_pids()? {
            if std::fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|bytes| {
                bytes.split(|byte| *byte == 0).nth(1)
                    == Some(b"--hics-mounted-read-probe".as_slice())
            }) {
                return Ok(pid);
            }
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

// The guest has no Qt. Prove progress of the same single-threaded executor
// and local filesystem operations while the remote reader is still running.
async fn interactive_probe(mode: &str) -> Result<(), &'static str> {
    let pid = see_probe().await.map_err(|_| "cannot inspect worker")?;
    let started = Instant::now();
    let local = tokio::task::spawn_blocking(|| -> std::io::Result<u32> {
        let root = tempfile::tempdir_in("/run")?;
        let source = root.path().join("source");
        let target = root.path().join("copy");
        std::fs::write(&source, b"still responsive")?;
        std::fs::copy(&source, &target)?;
        if std::fs::read(&target)? != b"still responsive" {
            return Err(std::io::Error::other("local copy changed"));
        }
        Ok(std::process::id())
    });
    let local_pid = tokio::time::timeout(Duration::from_secs(1), local)
        .await
        .map_err(|_| "local copy timed out")?
        .map_err(|_| "local executor failed")?
        .map_err(|_| "local copy failed")?;
    if local_pid != std::process::id()
        || local_pid == pid
        || started.elapsed() >= Duration::from_secs(1)
    {
        return Err("local operation did not progress independently");
    }
    if !child_pids().map_err(|_| "cannot inspect children")?.contains(&pid) {
        return Err("mounted worker exited during local copy");
    }
    println!("PASS: mounted {mode} local copy during child stall");
    Ok(())
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    hics_fm_storage::StoragePaths::from_environment()?.install()?;
    let mode = std::env::args().nth(1).ok_or("missing mode")?;
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let token = Cancellable::new();
    let uri = if mode.starts_with("mtp") { "mtp://[usb:001,002]/" } else { "file:///mnt" };
    let devices = execute("list", "", &token)?;
    let row = devices["rows"]
        .as_array()
        .ok_or("missing list")?
        .iter()
        .find(|v| v["uri"] == uri && v["network"] == true)
        .ok_or("missing mount")?;
    if mode == "mtp-budget" {
        return runtime.block_on(usb_budget(row.clone()));
    }
    if mode == "mtp-send" {
        return runtime.block_on(async {
            let root = tempfile::tempdir_in("/run")?;
            let mut sources = Vec::new();
            for i in 0..3 {
                let path = root.path().join(format!("pic-{i}.txt"));
                std::fs::write(&path, vec![b'a' + i; 131073])?;
                sources.push((
                    hics_fm_core::Uri::from_absolute_bytes(path.as_os_str().as_bytes())?
                        .to_string(),
                    None,
                ));
            }
            let mut progress = Vec::new();
            let result = hics_fm_storage::native::export_camera(row.clone(), sources, |n, t| {
                progress.push((n, t))
            })
            .await?;
            assert_eq!(progress, [(0, 3), (1, 3), (2, 3), (3, 3)]);
            println!("PASS: MTP sent {result} {progress:?}");
            Ok(())
        });
    }
    if mode == "preflight" {
        runtime.block_on(async {
            let uri = hics_fm_core::Uri::parse("file:///mnt/probe").map_err(|_| "path")?;
            let mounts = hics_fm_vfs::mounts::MountPlan::load().await;
            let ctx = hics_fm_vfs::OpContext::new(hics_fm_core::DirGeneration(1));
            let local = hics_fm_core::Uri::parse("file:///run/copy-source").map_err(|_| "path")?;
            let write = mounts.copy_context(&local, &uri, &ctx);
            assert!(write.deadline.is_some());
            let start = Instant::now();
            let result = mounts
                .preflight(&uri, &ctx, |child| async move {
                    assert!(child.deadline.is_some());
                    tokio::fs::metadata("/mnt/probe")
                        .await
                        .map(|_| ())
                        .map_err(|_| hics_fm_vfs::VfsError::Cancelled)
                })
                .await;
            assert!(matches!(result, Err(hics_fm_vfs::VfsError::Timeout)));
            assert!((30..32).contains(&start.elapsed().as_secs()));
            assert!(ctx.check().is_ok());
            assert!(matches!(write.blocking_copy_step(), Err(hics_fm_vfs::VfsError::Timeout)));
            println!("PASS: NFS copy publication deadline expired before commit");
            println!("PASS: NFS hard preflight timeout {:?}", start.elapsed());
            Ok::<_, &'static str>(())
        })?;
        runtime.shutdown_background();
        return Ok(());
    }
    if mode == "mtp-native" || mode == "mtp-disconnect" {
        return runtime.block_on(camera(row.clone(), mode == "mtp-disconnect"));
    }
    for action in ["unmount", "eject"] {
        assert_eq!(
            execute(action, &row.to_string(), &token).map_err(hics_fm_storage::StorageError::code),
            Err("invalid")
        );
    }
    let start = Instant::now();
    runtime.block_on(async {
        if !mode.starts_with("mtp") {
            use hics_fm_storage::{MountedKind, listing_kind};
            let path =
                hics_fm_core::Uri::parse("file:///mnt/child").map_err(|_| "invalid location")?;
            let expected = if matches!(mode.as_str(), "fuse" | "frozen" | "gone") {
                MountedKind::Fuse
            } else {
                MountedKind::Nfs
            };
            assert_eq!(listing_kind(&path).await, Some(expected));
            let actual = hics_fm_vfs::mounts::listing_mount(&path).await.ok_or("mount id")?;
            assert_eq!(row["id"], actual.1.to_string());
            assert_eq!(hics_fm_vfs::mounts::STAT_LIMIT, Duration::from_secs(4));
            assert_eq!(hics_fm_vfs::mounts::FIRST_BATCH, Duration::from_secs(5));
        }
        if mode == "mtp-drop" {
            tokio::spawn(async {
                if SLOTS.available_permits() == 1 {
                    println!("MTP-ADMITTED");
                }
            });
        }
        let result = if mode.starts_with("mtp")
            || matches!(mode.as_str(), "fuse" | "frozen" | "gone" | "stale")
        {
            let input=row.to_string();
let operation = request("open", &input, token.clone(), &SLOTS);
            if mode == "frozen" {
                let id = row["id"]
                    .as_str()
                    .ok_or("mount id")?
                    .parse()
                    .map_err(|_| "invalid mount id")?;
                let scan = hics_fm_vfs::mounts::Maintenance::for_mount(id);
                let mut monitor = scan.subscribe();
                tokio::pin!(operation);
                tokio::select! {
                    _=&mut operation=>return Err("open finished before priority was requested"),
                    result=monitor.changed()=>result.map_err(|_|"closed monitor")?,
                }
                let ctx = hics_fm_vfs::OpContext::new(hics_fm_core::DirGeneration(7));
                let mut waiting = Box::pin(scan.wait(&ctx));
                std::future::poll_fn(|cx| {
                    assert!(waiting.as_mut().poll(cx).is_pending());
                    std::task::Poll::Ready(())
                })
                .await;
                assert_eq!(monitor.borrow().status(), hics_fm_vfs::PauseStatus::Paused);
                println!("PASS: mounted maintenance paused for interactive open");
                tokio::select! {
                    _=&mut operation=>return Err("probe ended before its child was observed"),
                    seen=interactive_probe(&mode)=>seen?,
                }
                operation.await
            } else {
                operation.await
            }
        } else {
            let operation = request("connect", "nfs://127.0.0.1/", token.clone(), &SLOTS);
            tokio::pin!(operation);
            if matches!(mode.as_str(), "timeout" | "cancel") {
                tokio::select! {
                    _=&mut operation=>return Err("NFS probe ended before its child was observed"),
                    seen=interactive_probe(&mode)=>seen?,
                }
            }
            if mode == "cancel" {
                cancel(&token);
            }
            operation.await
        };
        match mode.as_str() {
            "cancel" => {
                assert_eq!(result.map_err(hics_fm_storage::StorageError::code), Err("cancelled"));
                assert!(start.elapsed() < Duration::from_secs(2));
            },
            "frozen" => {
                assert_eq!(result.map_err(hics_fm_storage::StorageError::code), Err("timeout"));
                assert!((4..5).contains(&start.elapsed().as_secs()));
            },
            "stale" => {
                assert_eq!(result.map_err(hics_fm_storage::StorageError::code), Err("staleMount"));
                let fresh = execute("list", "", &Cancellable::new()).map_err(hics_fm_storage::StorageError::code)?;
                assert!(
                    fresh["rows"]
                        .as_array()
                        .ok_or("rows")?
                        .iter()
                        .any(|r| r["id"] == row["id"] && r["issue"] == "staleMount")
                );
                assert!((2..4).contains(&start.elapsed().as_secs()));
            },
            "timeout" => {
                assert_eq!(result.map_err(hics_fm_storage::StorageError::code), Err("timeout"));
                assert!((30..33).contains(&start.elapsed().as_secs()));
            },
            "mtp" => {
                let opened = result.map_err(hics_fm_storage::StorageError::code)?;
                // Only the address, transient USB generation and display metadata may reach Qt.
                let fields = row.as_object().ok_or("missing device metadata")?;
                assert!(fields.keys().all(|name| matches!(
                    name.as_str(),
                    "id" | "label" | "uri" | "mtp" | "network"
                )));
                assert!(
                    opened
                        .as_object()
                        .is_some_and(|map| map.len() == 1 && map.contains_key("open"))
                );
                let save =
                    serde_json::json!({"address":uri,"user":"viewer","auth":"password","handle":3});
                assert_eq!(execute("savePlace", &save.to_string(), &token).map_err(hics_fm_storage::StorageError::code), Err("invalid"));
                assert!(
                    execute("places", "", &token).map_err(hics_fm_storage::StorageError::code)?["places"].as_array().is_some_and(Vec::is_empty)
                );
                let path = hics_fm_core::Uri::parse(opened["open"].as_str().ok_or("missing open")?)
                    .map_err(|_| "invalid bridge")?;
                let path = std::path::Path::new(std::ffi::OsStr::from_bytes(path.local_bytes()));
                assert!(path.starts_with("/run/user/0/gvfs"));
                assert_eq!(
                    std::fs::read(path.join("data/camera.txt")).map_err(|_| "missing payload")?,
                    b"MTP via USB\n"
                );
            },
            "mtp-drop" => {
                assert_eq!(result.map_err(hics_fm_storage::StorageError::code), Err("mtpUnavailable"));
                assert!(start.elapsed() < Duration::from_secs(5));
            },
            "gone" => {
                assert_eq!(result.map_err(hics_fm_storage::StorageError::code), Err("disconnectedMount"));
                let fresh = execute("list", "", &Cancellable::new()).map_err(hics_fm_storage::StorageError::code)?;
                assert!(
                    fresh["rows"]
                        .as_array()
                        .ok_or("rows")?
                        .iter()
                        .any(|r| r["id"] == row["id"] && r["issue"] == "disconnectedMount")
                );
            },
            "live" | "fuse" => assert_eq!(result.map_err(hics_fm_storage::StorageError::code)?["open"], uri),
            _ => return Err("unknown mode"),
        }
        if matches!(mode.as_str(), "frozen" | "timeout" | "cancel") {
            let _all = tokio::time::timeout(Duration::from_secs(2), SLOTS.acquire_many(2)).await.map_err(|_| "worker retained slot")?.map_err(|_| "slots closed")?;
            // Each waiter is a dedicated thread, so inspect every task's children.
            tokio::time::timeout(Duration::from_secs(2), async {
                loop {
                    if child_pids()?.is_empty() {
                        return Ok::<(), std::io::Error>(());
                    }
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            }).await.map_err(|_| "child not reaped")?.map_err(|_| "cannot inspect children")?;
            println!("PASS: mounted {mode} returned slots and reaped child");
        }
        Ok(())
    })?;
    runtime.shutdown_background();
    println!("PASS: mounted {mode} {:?}", start.elapsed());
    Ok(())
}

async fn camera(
    row: serde_json::Value,
    disconnect: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    use hics_fm_storage::native::Browser;
    let start = Instant::now();
    let (mut device, view) = Browser::camera(row.clone()).await?;
    let items = view["items"].as_array().ok_or("no items")?;
    assert_eq!(items.len(), 103);
    assert_eq!(
        Browser::camera(row.clone()).await.err().map(hics_fm_storage::StorageError::code),
        Some("busy")
    );
    assert!(!view.to_string().contains("handle"));
    let index = |name: &str| -> Result<i32, Box<dyn std::error::Error>> {
        Ok(i32::try_from(
            items.iter().position(|item| item["label"] == name).ok_or("missing name")?,
        )?)
    };
    let dest = "file:///export";
    if !disconnect {
        println!(
            "PASS: 100 camera images and 2 files in {:?}, exclusive admission",
            start.elapsed()
        );
        assert_eq!(view["caps"]["deviceMove"], false);
        assert_eq!(view["caps"]["rename"], false);
        let root_uri = device.picker_uri(None).ok_or("missing current camera URI")?;
        let root_file = device
            .picker_uri(Some(usize::try_from(index("camera.txt")?)?))
            .ok_or("missing file URI")?;
        let dcim_uri = device
            .picker_uri(Some(usize::try_from(index("DCIM")?)?))
            .ok_or("missing folder URI")?;
        let dcim = device.select(device.camera_picker_index(&dcim_uri)?).await?;
        assert_eq!(device.picker_uri(None), Some(dcim_uri));
        assert!(
            device.camera_picker_index(&root_file).is_err(),
            "wrong folder accepted a root file"
        );
        assert_eq!(dcim["items"][0]["label"], "Album");
        let album = device.select(0).await?;
        assert_eq!(album["title"], "Album");
        assert_eq!(album["items"][0]["label"], "camera.txt");
        tokio::fs::create_dir("/export/sub").await?;
        let nested = device.picker_uri(Some(0)).ok_or("missing nested object")?;
        assert_ne!(root_file, nested);
        device.download(device.camera_picker_index(&nested)?, "file:///export/sub").await?;
        assert_eq!(tokio::fs::read("/export/sub/camera.txt").await?, b"nested");
        assert_eq!(device.select(-1).await?, dcim);
        assert_eq!(device.select(-1).await?, view);
        assert_eq!(device.picker_uri(None), Some(root_uri));
        assert_eq!(device.camera_picker_index(&root_file)?, index("camera.txt")?);
        println!("PASS: cached MTP hierarchy and back navigation");
        let mut observed = Vec::new();
        let copy_start = Instant::now();
        assert_eq!(device.import_jpegs(dest, |n, total| observed.push((n, total))).await?, 100);
        assert_eq!(observed, (0..=100).map(|n| (n, 100)).collect::<Vec<_>>());
        for i in 1..=100 {
            assert_eq!(
                tokio::fs::read(format!("/export/photo-{i}.jpg")).await?,
                format!("image-{i}").as_bytes()
            );
        }
        assert_eq!(
            device.import_jpegs(dest, |_, _| {}).await.map_err(hics_fm_storage::StorageError::code),
            Err("exists")
        );
        for action in ["move", "rename"] {
            assert_eq!(
                device.create(action, index("camera.txt")?, "", "different.txt", None).await,
                Err(hics_fm_storage::StorageError::Unsupported)
            );
        }
        println!("PASS: MTP 100 JPEG objects, progress and conflict in {:?}", copy_start.elapsed());
        device.download(index("camera.txt")?, dest).await?;
        assert_eq!(std::fs::read("/export/camera.txt")?, b"MTP via USB\n");
        assert_eq!(
            device
                .download(index("camera.txt")?, dest)
                .await
                .map_err(hics_fm_storage::StorageError::code),
            Err("exists")
        );
        let notified = tokio::sync::Notify::new();
        tokio::select! {
            biased;
            _=notified.notified()=>{},
            result=device.download_observing(index("large.bin")?,dest,||{},|done,total|{assert_eq!((done,total),(1024*1024,96*1024*1024));notified.notify_one()})=>return Err(format!("cancel failed {result:?}").into())
        }
        drop(device);
        hics_fm_test_fs::assert_absent!(std::path::Path::new("/export/large.bin"));
        let again = tokio::time::timeout(Duration::from_secs(4), async {
            loop {
                match Browser::camera(row.clone()).await {
                    Err(hics_fm_storage::StorageError::Busy) => {
                        tokio::time::sleep(Duration::from_millis(25)).await
                    },
                    other => break other,
                }
            }
        })
        .await??;
        assert_eq!(again.1["items"], view["items"]);
        println!("PASS: MTP cancel with unpublished stage and reopen");
        assert!(
            again.0.camera_picker_index(&root_file).is_err(),
            "reopened camera accepted old URI"
        );
        let live = again.0.picker_uri(Some(0)).ok_or("no current URI")?;
        let expiry = again.0.camera_expiry().ok_or("no expiry")?;
        println!("MTP-WAIT-EVENT");
        assert!(tokio::time::timeout(Duration::from_secs(4), expiry).await?);
        assert!(again.0.camera_picker_index(&live).is_err(), "invalidated URI still usable");
        assert_eq!(again.0.picker_uri(None), None);
        println!("PASS: MTP picker generation, folder identity and invalidation");
        drop(again);
        let refreshed = Browser::camera(row.clone()).await?;
        assert!(
            refreshed.1["items"]
                .as_array()
                .is_some_and(|v| v.iter().any(|i| i["label"] == "new.jpg"))
        );
        println!("PASS: MTP cached generation invalidated and new object listed");
        return Ok(());
    }
    let before_drop = device.picker_uri(Some(0)).ok_or("no camera before disconnect")?;
    let mut first = None;
    let result = device
        .download_observing(
            index("large.bin")?,
            dest,
            || {},
            |done, total| {
                if first.is_none() && done > 0 && done < total {
                    first = Some(Instant::now());
                    println!("MTP-TRANSFER");
                }
            },
        )
        .await;
    let elapsed = first.ok_or("no bytes transferred")?.elapsed();
    assert_eq!(result.map_err(hics_fm_storage::StorageError::code), Err("backendUnavailable"));
    assert!(elapsed < Duration::from_secs(5));
    hics_fm_test_fs::assert_absent!(std::path::Path::new("/export/large.bin"));
    assert!(
        device.camera_picker_index(&before_drop).is_err(),
        "unplugged generation still resolved"
    );
    println!("PASS: MTP unplug after first data block {elapsed:?}");
    Ok(())
}

async fn usb_budget(row: serde_json::Value) -> Result<(), Box<dyn std::error::Error>> {
    use hics_fm_storage::native::{Browser, export_camera};
    if !std::path::Path::new("/usb-budget").is_file() {
        return Err("missing guest fixture".into());
    }
    let started = Instant::now();
    let (mut camera, view) = Browser::camera(row.clone()).await?;
    let list = started.elapsed();
    let entries = view["items"].as_array().ok_or("listing")?;
    assert_eq!(entries.len(), 1000);
    let idx =
        entries.iter().position(|item| item["label"] == "large.bin").ok_or("large fixture")?;
    let started = Instant::now();
    let mut first = None;
    camera
        .download_observing(
            i32::try_from(idx)?,
            "file:///export",
            || {},
            |n, total| {
                assert_eq!(total, 100_000_000);
                if n > 0 && first.is_none() {
                    first = Some(started.elapsed());
                }
            },
        )
        .await?;
    let read = 100. / started.elapsed().as_secs_f64();
    let first = first.ok_or("empty read")?;
    drop(camera);
    let started = Instant::now();
    let mut sent = 0;
    let folder = loop {
        let result =
            export_camera(row.clone(), vec![("file:///export/large.bin".into(), None)], |n, _| {
                sent = n
            })
            .await;
        match result {
            Err(hics_fm_storage::StorageError::Busy)
                if started.elapsed() < Duration::from_secs(2) =>
            {
                tokio::time::sleep(Duration::from_millis(25)).await
            },
            other => break other?,
        }
    };
    let write = 100. / started.elapsed().as_secs_f64();
    assert_eq!(sent, 1);
    println!(
        "PASS: MTP benchmark list={list:?} first_block={first:?} read_MBps={read:.2} write_MBps={write:.2} folder={folder}"
    );
    if std::path::Path::new("/enforce-budget").exists() {
        assert!(
            list <= Duration::from_millis(2500)
                && first <= Duration::from_millis(400)
                && read >= 25.
                && write >= 20.,
            "MTP §10.1 target missed"
        );
    }
    Ok(())
}
