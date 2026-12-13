//! Read only local mount paths. Neither peer addresses nor mount options enter Qt.
pub(crate) mod nfs;
use super::{Cancellable, Result, Value, json, local};
use gio::prelude::*;
use std::{
    ffi::OsStr,
    fs::File,
    io::{BufRead, BufReader, Read},
    os::unix::ffi::OsStrExt,
    path::Path,
};

fn unescape(mut bytes: &[u8]) -> Option<Vec<u8>> {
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

fn entry(line: &[u8]) -> Option<Value> {
    let mut fields = line.split(|b| *b == b' ');
    let id = std::str::from_utf8(fields.next()?).ok()?.parse::<u64>().ok()?;
    let mount = fields.nth(3)?;
    fields.find(|field| *field == b"-")?;
    let fs = fields.next()?;
    let kind = match fs {
        b"nfs" | b"nfs4" => "NFS",
        b"cifs" | b"smb3" => "SMB",
        b"davfs" | b"davfs2" | b"fuse.davfs" | b"fuse.davfs2" => "WebDAV",
        b"fuse.sshfs" => "SSHFS",
        b"fuse.rclone" => "rclone",
        b"fuse.jmtpfs" | b"fuse.simple-mtpfs" | b"fuse.go-mtpfs" => "MTP",
        b"fuse.portal" | b"fuse.gvfsd-fuse" => return None,
        fs if fs.starts_with(b"fuse.") => "FUSE",
        _ => return None,
    };
    let bytes = unescape(mount)?;
    let path = Path::new(OsStr::from_bytes(&bytes));
    let uri = local(path).ok()?;
    let label = path.file_name()?.to_string_lossy().replace(char::is_control, " ");
    Some(
        json!({"network":true,"fuse":fs.starts_with(b"fuse."),"nfs":kind=="NFS","id":id.to_string(),"label":format!("{kind} · {label}"),"uri":uri}),
    )
}

pub(super) fn list(cancel: &Cancellable) -> Result<Vec<Value>> {
    let file = File::open("/proc/self/mountinfo").map_err(|_| "unavailable")?;
    let mut rows = Vec::new();
    for line in BufReader::new(file.take(8 * 1024 * 1024)).split(b'\n') {
        if cancel.is_cancelled() {
            return Err("cancelled");
        }
        if let Some(row) = entry(&line.map_err(|_| "unavailable")?) {
            rows.push(row);
        }
    }
    Ok(rows)
}

pub(super) fn open(row: &Value, cancel: &Cancellable) -> Result<Value> {
    let mut first = true;
    loop {
        if cancel.is_cancelled() {
            return Err("cancelled");
        }
        // Re-read mountinfo even on retry. Never follow a substituted mount.
        if !list(cancel)?.contains(row) {
            return Err("changed");
        }
        let uri = row["uri"].as_str().ok_or("invalid")?;
        let location = hics_fm_core::Uri::parse(uri).map_err(|_| "invalid")?;
        let path = Path::new(OsStr::from_bytes(location.local_bytes()));
        let id = row["id"].as_str().and_then(|v| v.parse().ok()).ok_or("invalid")?;
        match probe(path, id) {
            Ok(true) if !cancel.is_cancelled() => return Ok(json!({"open":uri})),
            Ok(true) => return Err("cancelled"),
            Ok(false) => return Err("changed"),
            Err(error) => match failure(row, error, first) {
                "retry" => {
                    first = false;
                    let (tx, rx) = std::sync::mpsc::channel::<()>();
                    let handler = cancel.connect_cancelled(move |_| drop(tx));
                    let _wake = rx.recv_timeout(std::time::Duration::from_secs(2));
                    if let Some(id) = handler {
                        cancel.disconnect_cancelled(id);
                    }
                },
                code => return Err(code),
            },
        }
    }
}

fn failure(row: &Value, error: rustix::io::Errno, first: bool) -> &'static str {
    use rustix::io::Errno;
    match error {
        Errno::STALE if row["nfs"] == true => {
            if first {
                "retry"
            } else {
                "staleMount"
            }
        },
        Errno::NOTCONN | Errno::IO if row["fuse"] == true => "disconnectedMount",
        Errno::ACCESS | Errno::PERM => "denied",
        _ => "changed",
    }
}

fn probe(path: &Path, id: u64) -> rustix::io::Result<bool> {
    use rustix::fs::{AtFlags, Mode, OFlags, StatxFlags, open};
    let dir = open(
        path,
        OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::RDONLY | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    let stat = rustix::fs::statx(
        &dir,
        "",
        AtFlags::EMPTY_PATH | AtFlags::STATX_DONT_SYNC,
        StatxFlags::MNT_ID,
    )?;
    if stat.stx_mnt_id != id {
        return Ok(false);
    }
    // The mount ID alone can be cached while the remote daemon is down.
    let mut entries = rustix::fs::Dir::read_from(&dir)?;
    for entry in &mut entries {
        if !matches!(entry?.file_name().to_bytes(), b"." | b"..") {
            break;
        }
    }
    let after = rustix::fs::statx(
        rustix::fs::CWD,
        path,
        AtFlags::SYMLINK_NOFOLLOW | AtFlags::NO_AUTOMOUNT | AtFlags::STATX_DONT_SYNC,
        StatxFlags::MNT_ID,
    )?;
    Ok(after.stx_mnt_id == id)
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

/// Resolve on the blocking pool. A mount type is only a scheduling hint.
pub async fn listing_kind(uri: &hics_fm_core::Uri) -> Option<MountedKind> {
    let uri = uri.clone();
    tokio::task::spawn_blocking(move || {
        let path = Path::new(OsStr::from_bytes(uri.local_bytes()));
        let file = File::open("/proc/self/mountinfo").ok()?;
        let mut best = None;
        for line in BufReader::new(file.take(8 * 1024 * 1024)).split(b'\n') {
            if let Some(candidate) = mounted_kind(&line.ok()?, path) {
                if best.is_none_or(|(len, _)| candidate.0 >= len) {
                    best = Some(candidate);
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
    #[test]
    fn mount_failure_policy() -> Result<()> {
        use rustix::io::Errno;
        let row = entry(b"1 0 0:1 / /mnt rw - nfs server:/ rw").ok_or("missing")?;
        assert_eq!(failure(&row, Errno::STALE, true), "retry");
        assert_eq!(failure(&row, Errno::STALE, false), "staleMount");
        for fs in ["fuse.portal", "fuse.gvfsd-fuse"] {
            assert!(entry(format!("2 0 0:2 / /mnt rw - {fs} peer rw").as_bytes()).is_none());
        }
        for fs in ["fuse.sshfs", "fuse.rclone", "fuse.other", "fuse.jmtpfs"] {
            let row =
                entry(format!("2 0 0:2 / /mnt rw - {fs} peer rw").as_bytes()).ok_or("missing")?;
            for error in [Errno::IO, Errno::NOTCONN] {
                assert_eq!(failure(&row, error, true), "disconnectedMount");
            }
            for action in ["unmount", "eject", "mount"] {
                assert_eq!(
                    super::super::execute(action, &row.to_string(), &Cancellable::new()),
                    Err("invalid")
                );
            }
        }
        Ok(())
    }

    #[test]
    fn only_explicit_network_mounts_and_no_peer_data() -> std::result::Result<(), &'static str> {
        let row = entry(br"72 41 0:7 / /media/Work\040Files rw shared:7 - nfs4 private:/secret rw")
            .ok_or("NFS missing")?;
        assert_eq!(row["label"], "NFS · Work Files");
        assert_eq!(row["uri"], "file:///media/Work%20Files");
        assert!(!row.to_string().contains("private"));
        assert!(entry(b"1 0 0:1 / /local ro - ext4 node ro").is_none());
        assert!(entry(br"1 0 0:1 / /bad\777 ro - cifs node ro").is_none());
        let smb = entry(b"3 1 0:5 / /mnt/\xff rw - cifs //peer/share rw").ok_or("SMB missing")?;
        assert_eq!(smb["uri"], "file:///mnt/%FF");
        assert_eq!(open(&smb, &Cancellable::new()), Err("changed"));
        Ok(())
    }
}
