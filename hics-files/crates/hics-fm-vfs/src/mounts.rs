//! Shared Linux mount classification for watch and listing scheduling.
use std::{
    ffi::OsStr,
    fs::File,
    io::{BufRead, BufReader, Read},
    os::unix::ffi::OsStrExt,
    path::Path,
};
/// Decode kernel mountinfo field escapes, preserving non-UTF8 bytes.
pub fn unescape(mut bytes: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(bytes.len());
    while let Some((&byte, rest)) = bytes.split_first() {
        bytes = rest;
        if byte == b'\\' {
            let octal = bytes.get(..3)?;
            out.push(match octal {
                b"040" => b' ',
                b"011" => b'\t',
                b"012" => b'\n',
                b"134" => b'\\',
                _ => return None,
            });
            bytes = &bytes[3..];
        } else {
            out.push(byte);
        }
    }
    Some(out)
}

/// Classify using mountinfo without statting a possibly blocked mount point.
/// The longest component prefix wins, including nested local mounts.
fn mounted_kind(line: &[u8], path: &Path) -> Option<(usize, Option<MountedKind>)> {
    let mut fields = line.split(|b| *b == b' ');
    let mount = unescape(fields.nth(4)?)?;
    if !path.starts_with(Path::new(OsStr::from_bytes(&mount))) {
        return None;
    }
    fields.find(|f| *f == b"-")?;
    let kind = match fields.next()? {
        b"nfs" | b"nfs4" => Some(MountedKind::Nfs),
        fs if fs.starts_with(b"fuse.") => Some(MountedKind::Fuse),
        _ => None,
    };
    Some((mount.len(), kind))
}

/// Mounted paths with blocking remote directory operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MountedKind {
    /// Kernel NFS client.
    Nfs,
    /// User-space file system including the GVfs bridge.
    Fuse,
}

/// Upper bound for individual observations even when the kernel cannot interrupt a syscall.
pub const STAT_LIMIT: std::time::Duration = std::time::Duration::from_secs(4);
/// Bound the first listing response from a user-space mount.
pub const FIRST_BATCH: std::time::Duration = std::time::Duration::from_secs(5);
/// Foreground attribute revalidation interval for remote volumes.
pub const ACTIVE_TTL: std::time::Duration = std::time::Duration::from_secs(5);
/// Background attribute revalidation interval.
pub const BACKGROUND_TTL: std::time::Duration = std::time::Duration::from_secs(30);

/// Observed volume state, keyed by Linux mount ID, never by server address.
#[derive(Clone, Copy, Eq, PartialEq, Debug)]
pub enum MountIssue {
    /// The exported object no longer has a valid file handle.
    Stale,
    /// A userspace filesystem stopped serving requests.
    Disconnected,
}
static ISSUES: std::sync::Mutex<std::collections::BTreeMap<u64, MountIssue>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());
/// Mark the failing mount until a successful fresh probe.
pub fn mark(id: u64, issue: Option<MountIssue>) {
    let mut map = ISSUES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(issue) = issue {
        if map.len() >= 256 && !map.contains_key(&id) {
            map.pop_first();
        }
        map.insert(id, issue);
    } else {
        map.remove(&id);
    }
}
/// Get the last unresolved issue of a volume.
pub fn issue(id: u64) -> Option<MountIssue> {
    ISSUES.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&id).copied()
}

/// Resolve on the blocking pool. A mount type is only a scheduling hint.
pub async fn listing_kind(uri: &hics_fm_core::Uri) -> Option<MountedKind> {
    listing_mount(uri).await.map(|(kind, _)| kind)
}

/// Return the classification and mount ID in one mountinfo traversal.
pub async fn listing_mount(uri: &hics_fm_core::Uri) -> Option<(MountedKind, u64)> {
    let uri = uri.clone();
    tokio::task::spawn_blocking(move || {
        let path = Path::new(OsStr::from_bytes(uri.local_bytes()));
        let file = File::open("/proc/self/mountinfo").ok()?;
        let mut best = None;
        for line in BufReader::new(file.take(8 * 1024 * 1024)).split(b'\n') {
            let line = line.ok()?;
            if let Some(candidate) = mounted_kind(&line, path) {
                if best.is_none_or(|(len, _)| candidate.0 >= len) {
                    let id = std::str::from_utf8(line.split(|c| *c == b' ').next()?)
                        .ok()?
                        .parse()
                        .ok()?;
                    best = Some((candidate.0, candidate.1.map(|kind| (kind, id))));
                }
            }
        }
        best?.1
    })
    .await
    .ok()
    .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mounted_path_uses_component_boundaries() {
        let line = br"2 0 0:1 / /mnt/team\040files rw - nfs4 server:/ rw";
        assert_eq!(
            mounted_kind(line, Path::new("/mnt/team files/a")),
            Some((15, Some(MountedKind::Nfs)))
        );
        assert_eq!(mounted_kind(line, Path::new("/mnt/team files2/a")), None);
        assert_eq!(
            mounted_kind(b"3 0 0:1 / /mnt rw - fuse.sshfs peer rw", Path::new("/mnt/a")),
            Some((4, Some(MountedKind::Fuse)))
        );
        assert_eq!(
            mounted_kind(b"3 0 0:1 / /mnt/a rw - ext4 local rw", Path::new("/mnt/a")),
            Some((6, None))
        );
    }
}
