//! Isolated mount acceptance. The caller owns the mount and controls the server.
use hics_fm_storage::{Cancellable, cancel, execute, request};
use std::os::unix::ffi::OsStrExt;
use std::time::{Duration, Instant};

static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

fn main() -> Result<(), Box<dyn std::error::Error>> {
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
    if mode == "preflight" {
        runtime.block_on(async {
            let uri = hics_fm_core::Uri::parse("file:///mnt/probe").map_err(|_| "path")?;
            let mounts = hics_fm_vfs::mounts::MountPlan::load().await;
            let ctx = hics_fm_vfs::OpContext::new(hics_fm_core::DirGeneration(1));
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
        assert_eq!(execute(action, &row.to_string(), &token), Err("invalid"));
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
            let operation = request("open".into(), row.to_string(), token.clone(), &SLOTS);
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
                operation.await
            } else {
                operation.await
            }
        } else {
            if mode == "cancel" {
                let signal = token.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    cancel(&signal);
                });
            }
            request("connect".into(), "nfs://127.0.0.1/".into(), token.clone(), &SLOTS).await
        };
        match mode.as_str() {
            "cancel" => {
                assert_eq!(result, Err("cancelled"));
                assert!(start.elapsed() < Duration::from_secs(2));
            },
            "frozen" => {
                assert_eq!(result, Err("timeout"));
                assert!((4..5).contains(&start.elapsed().as_secs()));
            },
            "stale" => {
                assert_eq!(result, Err("staleMount"));
                let fresh = execute("list", "", &Cancellable::new())?;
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
                assert_eq!(result, Err("timeout"));
                assert!((30..33).contains(&start.elapsed().as_secs()));
            },
            "mtp" => {
                let opened = result?;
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
                assert_eq!(execute("savePlace", &save.to_string(), &token), Err("invalid"));
                assert!(
                    execute("places", "", &token)?["places"].as_array().is_some_and(Vec::is_empty)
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
                assert_eq!(result, Err("mtpUnavailable"));
                assert!(start.elapsed() < Duration::from_secs(5));
            },
            "gone" => {
                assert_eq!(result, Err("disconnectedMount"));
                let fresh = execute("list", "", &Cancellable::new())?;
                assert!(
                    fresh["rows"]
                        .as_array()
                        .ok_or("rows")?
                        .iter()
                        .any(|r| r["id"] == row["id"] && r["issue"] == "disconnectedMount")
                );
            },
            "live" | "fuse" => assert_eq!(result?["open"], uri),
            _ => return Err("unknown mode"),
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
    assert_eq!(Browser::camera(row.clone()).await.err(), Some("busy"));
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
        let dcim = device.select(index("DCIM")?).await?;
        assert_eq!(dcim["items"][0]["label"], "Album");
        let album = device.select(0).await?;
        assert_eq!(album["title"], "Album");
        assert_eq!(album["items"][0]["label"], "camera.txt");
        tokio::fs::create_dir("/export/sub").await?;
        device.download(0, "file:///export/sub").await?;
        assert_eq!(tokio::fs::read("/export/sub/camera.txt").await?, b"nested");
        assert_eq!(device.select(-1).await?, dcim);
        assert_eq!(device.select(-1).await?, view);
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
        assert_eq!(device.import_jpegs(dest, |_, _| {}).await, Err("exists"));
        for action in ["move", "rename"] {
            assert_eq!(
                device.create(action, index("camera.txt")?, "", "different.txt", None).await,
                Err("unsupported")
            );
        }
        println!("PASS: MTP 100 JPEG objects, progress and conflict in {:?}", copy_start.elapsed());
        device.download(index("camera.txt")?, dest).await?;
        assert_eq!(std::fs::read("/export/camera.txt")?, b"MTP via USB\n");
        assert_eq!(device.download(index("camera.txt")?, dest).await, Err("exists"));
        let notified = tokio::sync::Notify::new();
        tokio::select! {
            biased;
            _=notified.notified()=>{},
            result=device.download_observing(index("large.bin")?,dest,||{},|done,total|{assert_eq!((done,total),(1024*1024,96*1024*1024));notified.notify_one()})=>return Err(format!("cancel failed {result:?}").into())
        }
        drop(device);
        assert!(!std::path::Path::new("/export/large.bin").exists());
        let again = tokio::time::timeout(Duration::from_secs(4), async {
            loop {
                match Browser::camera(row.clone()).await {
                    Err("busy") => tokio::time::sleep(Duration::from_millis(25)).await,
                    other => break other,
                }
            }
        })
        .await??;
        assert_eq!(again.1["items"], view["items"]);
        println!("PASS: MTP cancel with unpublished stage and reopen");
        let expiry = again.0.camera_expiry().ok_or("no expiry")?;
        println!("MTP-WAIT-EVENT");
        assert!(tokio::time::timeout(Duration::from_secs(4), expiry).await?);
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
    assert_eq!(result, Err("backendUnavailable"));
    assert!(elapsed < Duration::from_secs(5));
    assert!(!std::path::Path::new("/export/large.bin").exists());
    println!("PASS: MTP unplug after first data block {elapsed:?}");
    Ok(())
}
