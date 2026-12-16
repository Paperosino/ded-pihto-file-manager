//! Read only local mount paths. Neither peer addresses nor mount options enter Qt.
pub(crate) mod nfs;
use super::{Cancellable, Result, Value, json, local};
use gio::prelude::*;
use std::{ffi::OsStr, os::unix::ffi::OsStrExt, path::Path};

use hics_fm_vfs::mounts::{self, MountIssue, unescape};
pub use hics_fm_vfs::mounts::{MountedKind, listing_kind};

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
    let file = mounts::mountinfo_bytes().map_err(|_| "unavailable")?;
    let mut rows = Vec::new();
    for line in file.split(|b| *b == b'\n') {
        if cancel.is_cancelled() {
            return Err("cancelled");
        }
        if let Some(mut row) = entry(line) {
            if let Some(issue) =
                row["id"].as_str().and_then(|v| v.parse().ok()).and_then(mounts::issue)
            {
                row["issue"] = json!(match issue {
                    MountIssue::Stale => "staleMount",
                    MountIssue::Disconnected => "disconnectedMount",
                });
            }
            rows.push(row);
        }
    }
    Ok(rows)
}

pub(super) fn open(row: &Value, cancel: &Cancellable) -> Result<Value> {
    let _connection = crate::connection::ConnectionId::start(if row["nfs"] == true {
        "nfs"
    } else if row["fuse"] == true {
        "fuse"
    } else {
        "mounted"
    });
    let mut first = true;
    loop {
        if cancel.is_cancelled() {
            return Err("cancelled");
        }
        // Revalidate mountinfo even on retry. Never follow a substituted mount.
        let identity = |mut v: Value| {
            if let Some(obj) = v.as_object_mut() {
                obj.remove("issue");
            }
            v
        };
        let expected = identity(row.clone());
        if !list(cancel)?.into_iter().any(|v| identity(v) == expected) {
            return Err("changed");
        }
        let uri = row["uri"].as_str().ok_or("invalid")?;
        let location = hics_fm_core::Uri::parse(uri).map_err(|_| "invalid")?;
        let path = Path::new(OsStr::from_bytes(location.local_bytes()));
        let id = row["id"].as_str().and_then(|v| v.parse().ok()).ok_or("invalid")?;
        match probe(path, id) {
            Ok(true) if !cancel.is_cancelled() => {
                mounts::mark(id, None);
                return Ok(json!({"open":uri}));
            },
            Ok(true) => return Err("cancelled"),
            Ok(false) => return Err("changed"),
            Err(error) => match failure(row, error, first) {
                "retry" => {
                    mounts::mark(id, Some(MountIssue::Stale));
                    first = false;
                    let (tx, rx) = std::sync::mpsc::channel::<()>();
                    let handler = cancel.connect_cancelled(move |_| drop(tx));
                    let _wake = rx.recv_timeout(std::time::Duration::from_secs(2));
                    if let Some(id) = handler {
                        cancel.disconnect_cancelled(id);
                    }
                },
                "disconnectedMount" => {
                    mounts::mark(id, Some(MountIssue::Disconnected));
                    return Err("disconnectedMount");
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mount_failure_policy() -> Result<()> {
        use rustix::io::Errno;
        let row = entry(b"1 0 0:1 / /mnt rw - nfs server:/ rw").ok_or("missing")?;
        assert_eq!(failure(&row, Errno::STALE, true), "retry");
        assert_eq!(failure(&row, Errno::STALE, false), "staleMount");
        for fs in ["fuse.portal", "fuse.gvfsd-fuse"] {
            assert!(
                entry(format!("2 0 0:2 / /mnt rw - {fs} peer rw").as_bytes()).is_none(),
                "unsupported mount type {fs:?} produced a shared location"
            );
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
        assert!(
            !row.to_string().contains("private"),
            "network share exposed the private peer marker"
        );
        assert!(
            entry(b"1 0 0:1 / /local ro - ext4 node ro").is_none(),
            "local ext4 mount entered network shares"
        );
        assert!(
            entry(br"1 0 0:1 / /bad\777 ro - cifs node ro").is_none(),
            "invalid octal escape 777 yielded a CIFS mount"
        );
        let smb = entry(b"3 1 0:5 / /mnt/\xff rw - cifs //peer/share rw").ok_or("SMB missing")?;
        assert_eq!(smb["uri"], "file:///mnt/%FF");
        assert_eq!(open(&smb, &Cancellable::new()), Err("changed"));
        Ok(())
    }
}
