//! A single isolated USB writer acknowledges complete objects. On cancellation
//! the original files stay local and the device may retain a partial folder.
use super::*;
use std::{collections::HashSet, process::Stdio};
use tokio::{io::AsyncWriteExt, process::Command};

const STALL: Duration = Duration::from_secs(4);
type Source = (String, Option<hics_fm_vfs::LocalIdentity>);

async fn send(tx: &mut tokio::process::ChildStdin, buf: &[u8]) -> Result<()> {
    tokio::time::timeout(STALL, tx.write_all(buf))
        .await
        .map_err(|_| "mtpPartial")?
        .map_err(|_| "mtpPartial")
}

async fn name(tx: &mut tokio::process::ChildStdin, label: &str) -> Result<()> {
    send(tx, &u32::try_from(label.len()).map_err(|_| "invalid")?.to_le_bytes()).await?;
    send(tx, label.as_bytes()).await
}

async fn ack(rx: &mut tokio::process::ChildStdout, expected: u32) -> Result<()> {
    let n = tokio::time::timeout(STALL, rx.read_u32_le())
        .await
        .map_err(|_| "mtpPartial")?
        .map_err(|_| "mtpPartial")?;
    if n != expected {
        return Err("mtpPartial");
    }
    Ok(())
}

/// Export only captured regular files. The helper creates a new folder on
/// a single writable storage. It never recycles an existing directory.
pub async fn export_camera(
    row: Value,
    sources: Vec<Source>,
    mut progress: impl FnMut(usize, usize) + Send,
) -> Result<String> {
    let count = sources.len();
    if !(1..=1000).contains(&count) {
        return Err("invalid");
    }
    let mut seen = HashSet::new();
    let mut names = Vec::with_capacity(count);
    for (source, _) in &sources {
        let path = transfer::local_path(source)?;
        let label = path.file_name().and_then(|v| v.to_str()).ok_or("invalid")?;
        if !valid_name(label)
            || label.len() > 255
            || label.ends_with(['.', ' '])
            || label.contains([':', '*', '?', '"', '<', '>', '|'])
        {
            return Err("invalid");
        }
        if !seen.insert(label.to_lowercase()) {
            return Err("exists");
        }
        names.push(label.to_owned());
    }
    let _slot = crate::mtp::SESSION.try_acquire().map_err(|_| "busy")?;
    camera::present(row.clone()).await?;
    let bus = row["uri"]
        .as_str()
        .and_then(|s| s.strip_prefix("mtp://[usb:"))
        .and_then(|s| s.strip_suffix("]/"))
        .ok_or("invalid")?;
    let (bus, num) = bus.split_once(',').ok_or("invalid")?;
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|_| "local")?;
    let folder = format!("HICS-{:032x}", u128::from_le_bytes(random));
    progress(0, count);
    let exe = std::env::current_exe().map_err(|_| "mtpNative")?.with_file_name("hics-fm-mtp");
    let mut child = Command::new(exe)
        .args([bus, num, "export"])
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| "mtpNative")?;
    let mut tx = child.stdin.take().ok_or("mtpNative")?;
    let mut rx = child.stdout.take().ok_or("mtpNative")?;
    let mut buf = vec![0; 65536];
    for (i, ((source, expected), label)) in sources.into_iter().zip(names).enumerate() {
        let (mut file, stamp) = transfer::open_source(&source, expected)
            .await
            .map_err(|e| if i == 0 { e } else { "mtpPartial" })?;
        if i == 0 {
            name(&mut tx, &folder).await?;
            send(&mut tx, &u32::try_from(count).map_err(|_| "limit")?.to_le_bytes()).await?;
            ack(&mut rx, 0).await?;
        }
        name(&mut tx, &label).await?;
        send(&mut tx, &stamp.2.to_le_bytes()).await?;
        let mut left = stamp.2;
        while left > 0 {
            let n = usize::try_from(left.min(65536)).map_err(|_| "limit")?;
            file.read_exact(&mut buf[..n]).await.map_err(|_| "mtpPartial")?;
            send(&mut tx, &buf[..n]).await?;
            left -= n as u64;
        }
        ack(&mut rx, u32::try_from(i + 1).map_err(|_| "limit")?).await?;
        if transfer::identity(&file.metadata().await.map_err(|_| "mtpPartial")?) != stamp {
            return Err("mtpPartial");
        }
        progress(i + 1, count);
    }
    drop(tx);
    let status = tokio::time::timeout(STALL, child.wait())
        .await
        .map_err(|_| "mtpPartial")?
        .map_err(|_| "mtpPartial")?;
    if !status.success() {
        return Err("mtpPartial");
    }
    Ok(folder)
}
