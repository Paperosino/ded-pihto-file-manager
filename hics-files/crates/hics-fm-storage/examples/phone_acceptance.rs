//! Read-only acceptance on one explicitly prepared phone or virtual camera.
//! No filenames, serial numbers, photos or credentials go into test output.
use hics_fm_storage::{Cancellable, execute, native::Browser};
use serde_json::Value;
use std::{
    os::unix::ffi::OsStrExt,
    time::{Duration, Instant},
};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    hics_fm_storage::StoragePaths::from_environment()?.install()?;
    let devices = execute("list", "", &Cancellable::new())?;
    let phones: Vec<_> = devices["rows"]
        .as_array()
        .ok_or("list")?
        .iter()
        .filter(|item| item["mtp"] == true)
        .collect();
    let [row] = phones.as_slice() else {
        return Err("requires exactly one MTP device".into());
    };
    let begin = Instant::now();
    let (mut browser, root) = Browser::camera((*row).clone()).await?;
    let targets: Vec<_> = root["items"]
        .as_array()
        .ok_or("root")?
        .iter()
        .enumerate()
        .filter_map(|(i, v)| (v["folder"] == true && v["label"] == "HICS-MTP-test").then_some(i))
        .collect();
    let [folder] = targets.as_slice() else {
        return Err("requires one HICS-MTP-test folder".into());
    };
    let listing = browser.select(i32::try_from(*folder)?).await?;
    let list = begin.elapsed();
    let items = listing["items"].as_array().ok_or("items")?;
    if items.len() != 100
        || !items.iter().all(|v| {
            v["folder"] == false
                && v["label"].as_str().and_then(|s| s.rsplit_once('.')).is_some_and(|(_, ext)| {
                    ext.eq_ignore_ascii_case("jpg") || ext.eq_ignore_ascii_case("jpeg")
                })
        })
    {
        return Err("requires 100 JPEG fixtures only".into());
    }
    let size = |v: &Value| v["bytes"].as_str().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let total = items.iter().try_fold(0u64, |sum, v| sum.checked_add(size(v))).ok_or("size")?;
    if total > 2_000_000_000 || items.iter().any(|v| size(v) == 0) {
        return Err("invalid album size".into());
    }
    let (idx, _) =
        items.iter().enumerate().max_by_key(|(_, row)| size(row)).ok_or("no fixtures")?;
    if size(&items[idx]) <= 1024 * 1024 {
        return Err("need at least one photo larger than 1 MiB".into());
    }
    let local = tempfile::tempdir_in("/var/tmp/dpfm")?;
    let uri =
        hics_fm_core::Uri::from_absolute_bytes(local.path().as_os_str().as_bytes())?.to_string();
    let started = Instant::now();
    let mut steps = Vec::new();
    let count = browser.import_jpegs(&uri, |done, n| steps.push((done, n))).await?;
    let elapsed = started.elapsed();
    assert_eq!(count, 100);
    assert_eq!(steps, (0..=100).map(|i| (i, 100)).collect::<Vec<_>>());
    for item in items {
        let path = local.path().join(item["label"].as_str().ok_or("name")?);
        assert_eq!(std::fs::metadata(&path)?.len(), size(item));
    }
    let cancel = tempfile::tempdir_in("/var/tmp/dpfm")?;
    let cancel_uri =
        hics_fm_core::Uri::from_absolute_bytes(cancel.path().as_os_str().as_bytes())?.to_string();
    let seen = tokio::sync::Notify::new();
    tokio::select! {
        biased;
        _=seen.notified()=>{},
        result=browser.download_observing(i32::try_from(idx)?,&cancel_uri,||{},|n,_|if n>0{seen.notify_one()})=>return Err(format!("unexpected completion {result:?}").into())
    }
    let aborted = Instant::now();
    drop(browser);
    assert!(std::fs::read_dir(cancel.path())?.next().is_none());
    let reopened = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match Browser::camera((*row).clone()).await {
                Err(hics_fm_storage::StorageError::Busy) => {
                    tokio::time::sleep(Duration::from_millis(25)).await
                },
                other => break other,
            }
        }
    })
    .await??;
    assert!(
        reopened.1["items"]
            .as_array()
            .is_some_and(|rows| rows.iter().any(|r| r["label"] == "HICS-MTP-test"))
    );
    println!(
        "PASS: 100 JPEG fixtures, bytes={total} listing={list:?} copy={elapsed:?} cancel_and_reopen={:?}",
        aborted.elapsed()
    );
    Ok(())
}
