//! Best-effort attribution of open descriptors, never an assertion of lock ownership.
use hics_fm_vfs::{LocalIdentity, VfsError};
use std::os::unix::fs::MetadataExt;
use std::time::{Duration, Instant};

static SCAN: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
const BUDGET: Duration = Duration::from_millis(100);

pub(crate) fn is_busy(error: &VfsError) -> bool {
    matches!(error, VfsError::Io { source, .. }
        if matches!(source.raw_os_error(), Some(libc::EBUSY | libc::ETXTBSY)))
}

fn open_by(id: LocalIdentity, deadline: Instant) -> Option<u32> {
    let owner = std::fs::metadata("/proc/self").ok()?.uid();
    let procs = std::fs::read_dir("/proc").ok()?;
    // Check this process first. Only inspect descriptor lists of matching users.
    let own = std::process::id();
    let others = procs.flatten().filter_map(|process| {
        let pid = process.file_name().to_str()?.parse::<u32>().ok()?;
        (pid != own && process.metadata().ok()?.uid() == owner).then_some(pid)
    });
    for pid in std::iter::once(own).chain(others) {
        if Instant::now() >= deadline {
            return None;
        }
        let Ok(entries) = std::fs::read_dir(format!("/proc/{pid}/fd")) else { continue };
        for fd in entries.flatten() {
            if Instant::now() >= deadline {
                return None;
            }
            // stat the kernel descriptor link, never resolve the original user path.
            if std::fs::metadata(fd.path()).is_ok_and(|meta| {
                meta.ino() == id.inode
                    && libc::major(meta.dev()) == id.device_major
                    && libc::minor(meta.dev()) == id.device_minor
            }) {
                return Some(pid);
            }
        }
    }
    None
}

async fn lookup(id: LocalIdentity) -> Option<u32> {
    let permit = SCAN.try_acquire().ok()?;
    let deadline = Instant::now() + BUDGET;
    let task = tokio::task::spawn_blocking(move || {
        // Keep the permit until the worker really exits, even on a stalled filesystem.
        let _permit = permit;
        open_by(id, deadline)
    });
    tokio::time::timeout(BUDGET, task).await.ok()?.ok()?
}

pub(crate) async fn detail(id: LocalIdentity) -> String {
    match lookup(id).await {
        Some(pid) => crate::model::message("busy_open_by", &[&pid.to_string()]),
        None => crate::model::message("busy_unknown", &[]),
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn busy_lookup_is_bounded_and_matches_the_open_inode() -> std::io::Result<()> {
        let file = tempfile::tempfile()?;
        let meta = file.metadata()?;
        let id = LocalIdentity {
            inode: meta.ino(),
            device_major: libc::major(meta.dev()),
            device_minor: libc::minor(meta.dev()),
            birth: None,
            mount_id: None,
        };
        assert_eq!(open_by(id, Instant::now()), None, "expired lookup for {id:?}");
        assert_eq!(lookup(id).await, Some(std::process::id()), "private open inode {id:?}");
        let other = LocalIdentity { device_major: u32::MAX, ..id };
        assert_eq!(lookup(other).await, None, "matching inode on the wrong device {other:?}");
        let _busy = SCAN.acquire().await.map_err(std::io::Error::other)?;
        assert_eq!(lookup(id).await, None, "another lookup must never queue for {id:?}");
        Ok(())
    }
}
