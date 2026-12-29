//! Client of the private peers in qa/cancel-routes. No desktop bus or remote endpoint.
use hics_fm_storage::{Cancellable, StorageError, StoragePaths, native::Browser};
use std::time::Duration;
use tokio::io::AsyncReadExt;
use zeroize::Zeroizing;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn volume() -> Result<serde_json::Value> {
    let list = hics_fm_storage::execute("list", "", &Cancellable::new())?;
    let rows = list["rows"].as_array().ok_or("no volume rows")?;
    let row = rows.iter().find(|row| row["uuid"] == "fixture").ok_or("missing private volume")?;
    if row["id"] != "/org/freedesktop/UDisks2/block_devices/test" || row["uri"] != "" {
        return Err("unexpected volume or mount state".into());
    }
    Ok(row.clone())
}

fn fixture_root() -> Result<std::path::PathBuf> {
    let root = std::path::PathBuf::from(std::env::var("HICS_CANCEL_ROOT")?);
    if !root.is_absolute() {
        return Err("expected absolute fixture path".into());
    }
    Ok(root)
}

fn udisks() -> Result<()> {
    let bus = fixture_root()?.join("mock-bus");
    if std::env::var("DBUS_SYSTEM_BUS_ADDRESS")? != format!("unix:path={}", bus.display()) {
        return Err("expected private fixture bus".into());
    }
    let before = volume()?;
    let token = Cancellable::new();
    let worker = token.clone();
    let stop = std::thread::spawn(move || {
        let mut line = String::new();
        if std::io::stdin().read_line(&mut line).is_ok() && line == "mount-pending\n" {
            hics_fm_storage::cancel(&worker);
            return true;
        }
        false
    });
    let outcome = hics_fm_storage::execute("mount", &before.to_string(), &token);
    if !stop.join().map_err(|_| "stop thread failed")? || outcome != Err(StorageError::Cancelled) {
        return Err("pending mount did not return cancellation".into());
    }
    if volume()? != before {
        return Err("cancelled volume changed on refresh".into());
    }
    Ok(())
}

async fn multipart() -> Result<()> {
    let mut peer = tokio::net::UnixStream::connect(fixture_root()?.join("control.sock")).await?;
    let port = std::env::var("HICS_S3_PORT")?.parse::<u16>()?;
    let url = format!("s3://127.0.0.1:{port}/fixture/docs/");
    let secret = Zeroizing::new(std::env::var("HICS_S3_FIXTURE")?);
    let (mut browser, _) = Browser::connect(&url, "fixture", secret).await?;
    let path = fixture_root()?.join("payload.bin");
    let source = hics_fm_core::Uri::from_absolute_bytes(path.as_os_str().as_encoded_bytes())?;
    // Dropping the actual upload future must trigger AbortMultipartUpload.
    tokio::select! {
        signal = peer.read_u8() => {
            if signal? != 1 {
                return Err("unexpected part checkpoint".into());
            }
        },
        result = browser.create("upload", -1, source.as_str(), "a.txt", None) => {
            return Err(format!("upload ended before stop: {:?}", result.err()).into());
        },
    }
    if peer.read_u8().await? != 2 {
        return Err("missing abort acknowledgement".into());
    }
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    StoragePaths::from_environment()?.install()?;
    match std::env::args().nth(1).as_deref() {
        Some("udisks") => udisks(),
        Some("multipart") => tokio::time::timeout(Duration::from_secs(20), multipart()).await?,
        _ => Err("choose udisks or multipart".into()),
    }
}
