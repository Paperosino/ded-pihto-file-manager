//! Advisory evidence only. No command lines, environment, paths or signals.
use rustix::fs::{AtFlags, CWD, StatxFlags, statx};
use std::{
    fs,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::Path,
    time::{Duration, Instant},
};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

static SCAN: Semaphore = Semaphore::const_new(1);

/// Inspect accessible processes of the current user after reporting DeviceBusy.
/// A missing or partial result never certifies that a mount is idle.
pub async fn inspect(target: serde_json::Value, token: CancellationToken) -> (String, bool) {
    let Ok(slot) = SCAN.try_acquire() else { return (String::new(), true) };
    let deadline = Instant::now() + Duration::from_millis(350);
    let work = tokio::task::spawn_blocking(move || {
        let _slot = slot;
        scan(&target, || token.is_cancelled() || Instant::now() >= deadline)
    });
    match tokio::time::timeout_at(deadline.into(), work).await {
        Ok(Ok(Some(report))) => report,
        _ => (String::new(), true),
    }
}

fn mount(path: &Path) -> Option<(u64, u64)> {
    let id = StatxFlags::MNT_ID;
    let info = statx(CWD, path, AtFlags::STATX_DONT_SYNC, id).ok()?;
    (info.stx_mask & id.bits() != 0)
        .then(|| (rustix::fs::makedev(info.stx_dev_major, info.stx_dev_minor), info.stx_mnt_id))
}

fn label(name: &str, pid: u32) -> String {
    let safe: String =
        name.chars().take(64).filter(|c| c.is_alphanumeric() || " ._+-".contains(*c)).collect();
    if safe.trim().is_empty() {
        format!("PID {pid}")
    } else {
        format!("{} (PID {pid})", safe.trim())
    }
}

fn scan(target: &serde_json::Value, expired: impl Fn() -> bool) -> Option<(String, bool)> {
    let uri = hics_fm_core::Uri::parse(target["uri"].as_str()?).ok()?;
    let root = Path::new(std::ffi::OsStr::from_bytes(uri.local_bytes()));
    if !root.is_absolute() || root == Path::new("/") || expired() {
        return None;
    }
    let identity = mount(root)?;
    if target["device"].as_str()?.parse::<u64>().ok()? != identity.0 {
        return None;
    }
    let mut limited = false;
    let mut names = Vec::new();
    let uid = rustix::process::geteuid().as_raw();
    for process in fs::read_dir("/proc").ok()? {
        if expired() || names.len() >= 8 {
            limited = true;
            break;
        }
        let Ok(process) = process else {
            limited = true;
            continue;
        };
        let Ok(pid) = process.file_name().to_string_lossy().parse::<u32>() else { continue };
        let dir = process.path();
        let Ok(before) = fs::metadata(&dir) else { continue };
        if before.uid() != uid {
            continue;
        }
        let mut matches = |link: &Path| match fs::read_link(link) {
            Ok(path) => path.starts_with(root) && mount(link) == Some(identity),
            Err(e) => {
                limited |= e.kind() != std::io::ErrorKind::NotFound;
                false
            },
        };
        let mut found = matches(&dir.join("cwd"));
        if !found {
            if let Ok(files) = fs::read_dir(dir.join("fd")) {
                found = files.flatten().take_while(|_| !expired()).any(|fd| matches(&fd.path()));
            } else {
                limited = true;
            }
        }
        if found {
            let name = fs::read_to_string(dir.join("comm")).unwrap_or_default();
            if fs::metadata(&dir)
                .is_ok_and(|after| after.ino() == before.ino() && after.uid() == uid)
            {
                names.push(label(&name, pid));
            }
        }
    }
    if mount(root) != Some(identity) {
        return None;
    }
    Some((names.join(", "), limited || expired()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn holder_label_is_plain_and_bounded() {
        assert_eq!(label("editor\n\u{202e}<>", 42), "editor (PID 42)");
        assert_eq!(label("", 7), "PID 7");
    }
}
