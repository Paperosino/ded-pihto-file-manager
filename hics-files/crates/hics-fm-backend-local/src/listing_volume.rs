//! Classify the pinned directory, not an earlier path spelling.
use hics_fm_vfs::{OpContext, VfsError};
use rustix::fs::{self, AtFlags, StatxFlags};
use std::{
    fs::File,
    io,
    sync::{Condvar, Mutex},
    time::Duration,
};
static ACTIVE: Mutex<u8> = Mutex::new(0);
static FREE: Condvar = Condvar::new();
pub(super) struct Permit;
impl Permit {
    pub(super) fn acquire(context: &OpContext) -> Result<Self, VfsError> {
        let mut count = ACTIVE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        while *count >= 8 {
            context.check()?;
            count = FREE
                .wait_timeout(count, Duration::from_millis(25))
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
        *count += 1;
        Ok(Self)
    }
}
impl Drop for Permit {
    fn drop(&mut self) {
        let mut count = ACTIVE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        *count -= 1;
        FREE.notify_one();
    }
}

fn known(magic: i64) -> Option<&'static [u8]> {
    match magic {
        0xef53 => Some(b"ext4"),
        0x9123683e => Some(b"btrfs"),
        0x58465342 => Some(b"xfs"),
        0x01021994 => Some(b"tmpfs"),
        0x9fa0 => Some(b"proc"),
        0x62656572 => Some(b"sysfs"),
        0x794c7630 => Some(b"overlay"),
        0x6969 => Some(b"nfs"),
        0xff534d42 | 0xfe534d42 => Some(b"cifs"),
        0x01021997 => Some(b"9p"),
        _ => None,
    }
}
pub(super) fn pinned_mount_id(file: &File) -> io::Result<u64> {
    let result =
        fs::statx(file, "", AtFlags::EMPTY_PATH | AtFlags::STATX_DONT_SYNC, StatxFlags::MNT_ID)?;
    if result.stx_mask & StatxFlags::MNT_ID.bits() == 0 {
        return Err(io::ErrorKind::Unsupported.into());
    }
    Ok(result.stx_mnt_id)
}

pub(super) fn mounted(file: &File) -> io::Result<hics_fm_vfs::mounts::VolumeKey> {
    let mount_id = pinned_mount_id(file)?;
    let plan = hics_fm_vfs::mounts::cached_plan()?;
    let volume = plan.volume(mount_id).ok_or(io::ErrorKind::NotFound)?;
    Ok(volume.key.clone())
}
fn filesystem(file: &File) -> io::Result<Vec<u8>> {
    if let Some(kind) = known(fs::fstatfs(file)?.f_type) {
        return Ok(kind.to_vec());
    }
    Ok(mounted(file)?.filesystem)
}
pub(super) fn network(name: &[u8]) -> bool {
    matches!(
        name,
        b"nfs"
            | b"nfs4"
            | b"cifs"
            | b"smb3"
            | b"9p"
            | b"davfs"
            | b"davfs2"
            | b"ceph"
            | b"afs"
            | b"coda"
            | b"autofs"
            | b"virtiofs"
            | b"glusterfs"
    ) || hics_fm_vfs::mounts::is_fuse(name)
}
pub(super) fn remote(file: &File) -> bool {
    filesystem(file).map_or(true, |name| network(&name))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filesystem_magic_resolves_known_types_and_rejects_unknown_values() -> io::Result<()> {
        for (magic, name) in [
            (0xef53, "ext4"),
            (0x9123683e, "btrfs"),
            (0x58465342, "xfs"),
            (0x01021994, "tmpfs"),
            (0x9fa0, "proc"),
            (0x62656572, "sysfs"),
            (0x6969, "nfs"),
            (0xff534d42, "cifs"),
            (0x01021997, "9p"),
        ] {
            assert_eq!(known(magic), Some(name.as_bytes()));
        }
        for kind in
            ["cifs", "smb3", "nfs", "nfs4", "9p", "fuse", "fuseblk", "fuseblk.ntfs", "fuse.sshfs"]
        {
            assert!(network(kind.as_bytes()), "unbounded filesystem {kind}");
        }
        for kind in ["fusectl", "fuseblk2", "ext4"] {
            assert!(!network(kind.as_bytes()), "{kind}");
        }
        assert_eq!(known(0x65735546), None);
        let file = File::open("/proc/self")?;
        assert_eq!(filesystem(&file)?, b"proc");
        assert_eq!(mounted(&file)?.filesystem, b"proc");
        Ok(())
    }
    #[test]
    fn concurrent_budget() -> Result<(), Box<dyn std::error::Error>> {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let active = AtomicUsize::new(0);
        let peak = AtomicUsize::new(0);
        let context = OpContext::new(hics_fm_core::DirGeneration(1));
        let held = (0..8).map(|_| Permit::acquire(&context)).collect::<Result<Vec<_>, _>>()?;
        let cancelled = context.child();
        cancelled.cancellation.cancel();
        assert!(
            matches!(Permit::acquire(&cancelled), Err(VfsError::Cancelled)),
            "ninth request bypassed admission"
        );
        // Start the contenders with all eight permits already held. No sleep
        // or scheduler luck is needed to exercise a full pool.
        let ready = std::sync::Barrier::new(24);
        let completed = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            let mut initial = held.into_iter();
            for _ in 0..24 {
                let slot = initial.next();
                let (active, peak, context, ready, completed) =
                    (&active, &peak, &context, &ready, &completed);
                scope.spawn(move || {
                    if slot.is_some() {
                        active.fetch_add(1, Ordering::SeqCst);
                    }
                    ready.wait();
                    let _permit = match slot {
                        Some(slot) => slot,
                        None => {
                            let Ok(slot) = Permit::acquire(context) else { return };
                            active.fetch_add(1, Ordering::SeqCst);
                            slot
                        },
                    };
                    peak.fetch_max(active.load(Ordering::SeqCst), Ordering::SeqCst);
                    active.fetch_sub(1, Ordering::SeqCst);
                    completed.fetch_add(1, Ordering::SeqCst);
                });
            }
        });
        assert_eq!(peak.load(Ordering::SeqCst), 8);
        assert_eq!(completed.load(Ordering::SeqCst), 24);
        assert_eq!(active.load(Ordering::SeqCst), 0);
        Ok(())
    }
}
