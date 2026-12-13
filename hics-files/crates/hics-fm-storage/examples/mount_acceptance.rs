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
    for action in ["unmount", "eject"] {
        assert_eq!(execute(action, &row.to_string(), &token), Err("invalid"));
    }
    let start = Instant::now();
    runtime.block_on(async {
        if !mode.starts_with("mtp") {
            use hics_fm_storage::{MountedKind, listing_kind};
            let path =
                hics_fm_core::Uri::parse("file:///mnt/child").map_err(|_| "invalid location")?;
            let expected = if matches!(mode.as_str(), "fuse" | "gone") {
                MountedKind::Fuse
            } else {
                MountedKind::Nfs
            };
            assert_eq!(listing_kind(&path).await, Some(expected));
        }
        if mode == "mtp-drop" {
            tokio::spawn(async {
                if SLOTS.available_permits() == 1 {
                    println!("MTP-ADMITTED");
                }
            });
        }
        let result =
            if mode.starts_with("mtp") || matches!(mode.as_str(), "fuse" | "gone" | "stale") {
                request("open".into(), row.to_string(), token.clone(), &SLOTS).await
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
            "stale" => {
                assert_eq!(result, Err("staleMount"));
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
            "gone" => assert_eq!(result, Err("disconnectedMount")),
            "live" | "fuse" => assert_eq!(result?["open"], uri),
            _ => return Err("unknown mode"),
        }
        Ok(())
    })?;
    runtime.shutdown_background();
    println!("PASS: mounted {mode} {:?}", start.elapsed());
    Ok(())
}
