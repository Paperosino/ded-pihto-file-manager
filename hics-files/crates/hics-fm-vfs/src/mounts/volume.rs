//! Separate stable display identity from a generation-specific lookup key.
use super::unescape;
use crate::resolution;
use hics_fm_core::VolumeId;
use rustix::fs::{self, Mode, OFlags, ResolveFlags};
use std::{
    collections::BTreeMap,
    ffi::OsStr,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

/// Do not coalesce bind mounts, including two views of the same device.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct VolumeKey {
    /// Kernel mountinfo row, only valid in this namespace snapshot.
    pub mount: u64,
    /// Non-reusable kernel ID when the native reader supplied one.
    pub unique: Option<u64>,
    /// Device major and minor.
    pub device: (u32, u32),
    /// Kernel type, including subtype.
    pub filesystem: Vec<u8>,
    /// Root within the mounted filesystem.
    pub root: Vec<u8>,
}
/// Snapshot record. The stable ID is not a guard for file operations.
#[derive(Clone, Debug)]
pub struct Volume {
    /// Identity for presentation across remounts.
    pub id: VolumeId,
    /// Full filesystem UUID when correlated with a local device by udev.
    pub filesystem_uuid: Option<String>,
    /// Cache key within the observed generation.
    pub key: VolumeKey,
    /// Namespace path.
    pub point: PathBuf,
}
pub(super) type Records = BTreeMap<VolumeKey, Volume>;
fn number<T: std::str::FromStr>(v: &[u8]) -> Option<T> {
    std::str::from_utf8(v).ok()?.parse().ok()
}
fn stable(fields: &[&[u8]]) -> VolumeId {
    let mut hash = 2166136261u32;
    for field in fields {
        for byte in field.iter().copied().chain([0]) {
            hash = (hash ^ u32::from(byte)).wrapping_mul(16777619);
        }
    }
    VolumeId(hash)
}
/// Shared display identity for block devices reported by UDisks and the kernel.
pub fn uuid_id(uuid: &[u8]) -> VolumeId {
    stable(&[b"uuid", uuid])
}

/// Stable display identity for shares without a local block device.
pub fn share_id(line: &[u8]) -> Option<VolumeId> {
    record(line, &BTreeMap::new()).map(|r| r.id)
}

pub(super) fn record(line: &[u8], uuid: &BTreeMap<Vec<u8>, Vec<u8>>) -> Option<Volume> {
    let mut parts = line.split(|b| *b == 32);
    let mount = number(parts.next()?)?;
    parts.next()?;
    let mut dev = parts.next()?.split(|b| *b == b':');
    let device = (number(dev.next()?)?, number(dev.next()?)?);
    let root = unescape(parts.next()?)?;
    let point = unescape(parts.next()?)?;
    let mut unique = None;
    for field in parts.by_ref() {
        if field == b"-" {
            break;
        }
        if let Some(raw) = field.strip_prefix(b"hics-unique:") {
            unique = Some(number(raw)?);
        }
    }
    let filesystem = unescape(parts.next()?)?;
    let source = unescape(parts.next()?)?;
    let id = if let Some(value) = uuid.get(&source) {
        uuid_id(value)
    } else {
        stable(&[&point, &filesystem, &source, &root])
    };
    Some(Volume {
        id,
        filesystem_uuid: uuid
            .get(&source)
            .and_then(|bytes| std::str::from_utf8(bytes).ok())
            .filter(|text| !text.is_empty())
            .map(str::to_owned),
        key: VolumeKey { mount, unique, device, filesystem, root },
        point: Path::new(OsStr::from_bytes(&point)).to_owned(),
    })
}
// For mountinfo correlation only. O_PATH never activates the underlying device.
fn device_path(dev: &std::fs::File, path: &Path) -> std::io::Result<PathBuf> {
    // udev links commonly point two levels up, still beneath /dev.
    let fd = resolution::retry(|| {
        fs::openat2(
            dev,
            path,
            OFlags::PATH | OFlags::CLOEXEC,
            Mode::empty(),
            ResolveFlags::BENEATH | ResolveFlags::NO_MAGICLINKS | ResolveFlags::NO_XDEV,
        )
    })?;
    resolution::path_hint(&fd.into())
}

pub(super) fn uuids() -> BTreeMap<Vec<u8>, Vec<u8>> {
    let mut map = BTreeMap::new();
    let Ok(dev) = resolution::endpoint(Path::new("/dev"), OFlags::PATH | OFlags::DIRECTORY) else {
        return map;
    };
    let folder = Path::new("disk/by-uuid");
    let rows = resolution::retry(|| {
        fs::openat2(
            &dev,
            folder,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
            ResolveFlags::BENEATH
                | ResolveFlags::NO_MAGICLINKS
                | ResolveFlags::NO_SYMLINKS
                | ResolveFlags::NO_XDEV,
        )
    });
    if let Ok(rows) = rows.and_then(fs::Dir::new) {
        for row in rows.take(4098).flatten() {
            let name = row.file_name().to_bytes();
            if matches!(name, b"." | b"..") {
                continue;
            }
            if let Ok(path) = device_path(&dev, &folder.join(OsStr::from_bytes(name))) {
                map.insert(path.as_os_str().as_bytes().to_vec(), name.to_vec());
            }
        }
    }
    map
}
/// Suppress pseudo filesystems in discovery, never in direct URI resolution.
#[must_use]
pub fn pseudo(fs: &[u8]) -> bool {
    matches!(
        fs,
        b"proc"
            | b"sysfs"
            | b"devtmpfs"
            | b"devpts"
            | b"cgroup"
            | b"cgroup2"
            | b"securityfs"
            | b"debugfs"
            | b"tracefs"
            | b"pstore"
            | b"bpf"
            | b"configfs"
            | b"fusectl"
            | b"mqueue"
            | b"hugetlbfs"
            | b"binfmt_misc"
            | b"autofs"
            | b"rpc_pipefs"
            | b"nsfs"
            | b"efivarfs"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_alias_uses_path_handle() -> std::io::Result<()> {
        let dev = resolution::endpoint(Path::new("/dev"), OFlags::PATH | OFlags::DIRECTORY)?;
        assert!(
            device_path(&dev, Path::new("../dev/null")).is_err(),
            "device lookup must reject parent directory traversal"
        );
        assert!(
            device_path(&dev, Path::new("/dev/null")).is_err(),
            "device lookup must reject absolute paths even under /dev"
        );
        assert_eq!(device_path(&dev, Path::new("null"))?, Path::new("/dev/null"));
        assert_eq!(
            device_path(&dev, Path::new("null/missing")).err().and_then(|e| e.raw_os_error()),
            Some(libc::ENOTDIR)
        );
        Ok(())
    }
}
