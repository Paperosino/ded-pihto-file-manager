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
    let kind = match fields.next()? {
        b"nfs" | b"nfs4" => "NFS",
        b"cifs" | b"smb3" => "SMB",
        b"davfs" | b"davfs2" | b"fuse.davfs" => "WebDAV",
        b"fuse.sshfs" => "SSHFS",
        b"fuse.rclone" => "rclone",
        _ => return None,
    };
    let bytes = unescape(mount)?;
    let path = Path::new(OsStr::from_bytes(&bytes));
    let uri = local(path).ok()?;
    let label = path.file_name()?.to_string_lossy().replace(char::is_control, " ");
    Some(json!({"network":true,"id":id.to_string(),"label":format!("{kind} · {label}"),"uri":uri}))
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
    let rows = list(cancel)?;
    let current = rows.iter().find(|v| *v == row).ok_or("changed")?;
    let uri = current["uri"].as_str().ok_or("invalid")?;
    let location = hics_fm_core::Uri::parse(uri).map_err(|_| "invalid")?;
    let path = Path::new(OsStr::from_bytes(location.local_bytes()));
    // A mount hidden by another mount may still occur in mountinfo.
    let stat = rustix::fs::statx(
        rustix::fs::CWD,
        path,
        rustix::fs::AtFlags::SYMLINK_NOFOLLOW | rustix::fs::AtFlags::NO_AUTOMOUNT,
        rustix::fs::StatxFlags::MNT_ID | rustix::fs::StatxFlags::TYPE,
    )
    .map_err(|_| "changed")?;
    if current["id"].as_str().and_then(|s| s.parse::<u64>().ok()) != Some(stat.stx_mnt_id)
        || rustix::fs::FileType::from_raw_mode(stat.stx_mode.into())
            != rustix::fs::FileType::Directory
    {
        return Err("changed");
    }
    Ok(json!({"open":uri}))
}

#[cfg(test)]
mod tests {
    use super::*;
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
