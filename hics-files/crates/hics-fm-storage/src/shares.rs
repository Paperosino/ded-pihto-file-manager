//! Read only local mount paths. Neither peer addresses nor mount options enter Qt.
pub(crate) mod isolated;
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
    if mounts::pseudo(fs) {
        return None;
    }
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
        json!({"network":true,"volumeId":mounts::share_id(line)?.0,"fuse":fs.starts_with(b"fuse."),"nfs":kind=="NFS","id":id.to_string(),"label":format!("{kind} · {label}"),"uri":uri}),
    )
}

/// # Errors: returns an error when the operation fails.
pub(super) fn list(cancel: &Cancellable) -> Result<Vec<Value>> {
    let file = mounts::mountinfo_bytes().map_err(|_| crate::StorageError::Unavailable)?;
    let mut rows = Vec::new();
    for line in file.split(|b| *b == b'\n') {
        if cancel.is_cancelled() {
            return Err(crate::StorageError::Cancelled);
        }
        if let Some(mut row) = entry(line) {
            if let Some(issue) = row
                .get("id")
                .and_then(Value::as_str)
                .and_then(|v| v.parse().ok())
                .and_then(mounts::issue)
            {
                row.as_object_mut().ok_or(crate::StorageError::Invalid)?.insert(
                    "issue".into(),
                    json!(match issue {
                        MountIssue::Stale => "staleMount",
                        MountIssue::Disconnected => "disconnectedMount",
                        _ => "disconnectedMount",
                    }),
                );
            }
            rows.push(row);
        }
    }
    Ok(rows)
}

/// # Errors: returns an error when the operation fails.
#[must_use = "handle the opened resource or propagate the failure"]
pub(super) fn open(row: &Value, cancel: &Cancellable) -> Result<Value> {
    let _connection = crate::connection::ConnectionId::start(
        if row.get("nfs").and_then(Value::as_bool) == Some(true) {
            "nfs"
        } else if row.get("fuse").and_then(Value::as_bool) == Some(true) {
            "fuse"
        } else {
            "mounted"
        },
    );
    let mut first = true;
    loop {
        if cancel.is_cancelled() {
            return Err(crate::StorageError::Cancelled);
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
            return Err(crate::StorageError::Changed);
        }
        let uri = row.get("uri").and_then(Value::as_str).ok_or(crate::StorageError::Invalid)?;
        let id = row
            .get("id")
            .and_then(Value::as_str)
            .and_then(|v| v.parse().ok())
            .ok_or(crate::StorageError::Invalid)?;
        match isolated::run(id, cancel)? {
            Ok(true) if !cancel.is_cancelled() => {
                if !list(cancel)?.into_iter().any(|v| identity(v) == expected) {
                    return Err(crate::StorageError::Changed);
                }
                mounts::mark(id, None);
                return Ok(json!({"open":uri}));
            },
            Ok(true) => return Err(crate::StorageError::Cancelled),
            Ok(false) => return Err(crate::StorageError::Changed),
            Err(error) => match failure(row, error, first) {
                crate::StorageError::Retry => {
                    mounts::mark(id, Some(MountIssue::Stale));
                    first = false;
                    let (tx, rx) = std::sync::mpsc::channel::<()>();
                    let handler = cancel.connect_cancelled(move |_| drop(tx));
                    let _wake = rx.recv_timeout(std::time::Duration::from_secs(2));
                    if let Some(id) = handler {
                        cancel.disconnect_cancelled(id);
                    }
                },
                crate::StorageError::DisconnectedMount => {
                    mounts::mark(id, Some(MountIssue::Disconnected));
                    return Err(crate::StorageError::DisconnectedMount);
                },
                code => return Err(code),
            },
        }
    }
}

fn failure(row: &Value, error: rustix::io::Errno, first: bool) -> crate::StorageError {
    use rustix::io::Errno;
    match error {
        Errno::STALE if row.get("nfs").and_then(Value::as_bool) == Some(true) => {
            if first {
                crate::StorageError::Retry
            } else {
                crate::StorageError::StaleMount
            }
        },
        Errno::NOTCONN | Errno::IO if row.get("fuse").and_then(Value::as_bool) == Some(true) => {
            crate::StorageError::DisconnectedMount
        },
        Errno::ACCESS | Errno::PERM => crate::StorageError::Denied,
        _ => crate::StorageError::Changed,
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
        let row =
            entry(b"1 0 0:1 / /mnt rw - nfs server:/ rw").ok_or(crate::StorageError::Missing)?;
        assert_eq!(failure(&row, Errno::STALE, true), crate::StorageError::Retry);
        assert_eq!(failure(&row, Errno::STALE, false), crate::StorageError::StaleMount);
        for fs in ["fuse.portal", "fuse.gvfsd-fuse"] {
            assert!(
                entry(format!("2 0 0:2 / /mnt rw - {fs} peer rw").as_bytes()).is_none(),
                "unsupported mount type {fs:?} produced a shared location"
            );
        }
        for fs in ["fuse.sshfs", "fuse.rclone", "fuse.other", "fuse.jmtpfs"] {
            let row = entry(format!("2 0 0:2 / /mnt rw - {fs} peer rw").as_bytes())
                .ok_or(crate::StorageError::Missing)?;
            for error in [Errno::IO, Errno::NOTCONN] {
                assert_eq!(failure(&row, error, true), crate::StorageError::DisconnectedMount);
            }
            for action in ["unmount", "eject", "mount"] {
                assert_eq!(
                    super::super::execute(action, &row.to_string(), &Cancellable::new()),
                    Err(crate::StorageError::Invalid)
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
        assert_eq!(open(&smb, &Cancellable::new()), Err(crate::StorageError::Changed));
        Ok(())
    }
}
