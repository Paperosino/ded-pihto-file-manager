//! Decode the GVfs wire representation of GFileInfo. Never infer local identity.
use hics_fm_core::VolumeId;
use hics_fm_vfs::{EntryKind, StatxLike, Timestamp, VfsError};
use std::collections::HashMap;
use zbus::zvariant::OwnedValue;

pub(crate) type Attributes = Vec<(String, u32, OwnedValue)>;

/// A remote observation. The name is a single byte component, not display text.
pub struct Info {
    /// Backends can omit the name for a stat request.
    pub name: Option<Vec<u8>>,
    /// Session-local interning of id::filesystem. A missing ID is not a volume.
    pub volume: Option<VolumeId>,
    /// Optional metadata; the raw Linux statx mask is not available.
    pub metadata: StatxLike,
    /// Provider identity, distinct from a session-local Linux inode.
    pub file_id: Option<String>,
    /// Opaque provider generation, when available.
    pub etag: Option<String>,
    /// Provider permission hints, never authorization to mutate.
    pub can_read: Option<bool>,
    /// Provider write permission hint.
    pub can_write: Option<bool>,
    /// Provider delete permission hint.
    pub can_delete: Option<bool>,
}

#[derive(Default)]
pub(crate) struct Volumes(HashMap<String, VolumeId>);
impl Volumes {
    fn intern(&mut self, id: &str) -> Result<VolumeId, VfsError> {
        if let Some(v) = self.0.get(id) {
            return Ok(*v);
        }
        if self.0.len() >= 65536 || id.len() > 4096 {
            return Err(super::invalid());
        }
        let v = VolumeId(u32::try_from(self.0.len() + 1).map_err(|_| super::invalid())?);
        self.0.insert(id.to_owned(), v);
        Ok(v)
    }
    pub(crate) fn decode(&mut self, attrs: Attributes) -> Result<Info, VfsError> {
        let mut map = HashMap::new();
        for (key, status, v) in attrs {
            if status != 2 && map.insert(key, v).is_some() {
                return Err(super::invalid());
            }
        }
        let u32_at = |key: &str| u32::try_from(map.get(key)?).ok();
        let u64_at = |key: &str| u64::try_from(map.get(key)?).ok();
        let stamp = |key: &str| {
            let sec = i64::try_from(u64_at(key)?).ok()?;
            let nsec = u32_at(&format!("{key}-nsec"))
                .or_else(|| u32_at(&format!("{key}-usec"))?.checked_mul(1000))
                .unwrap_or(0);
            (nsec < 1_000_000_000).then_some(Timestamp { sec, nsec })
        };
        let volume = map
            .get("id::filesystem")
            .and_then(|v| <&str>::try_from(v).ok())
            .filter(|s| !s.is_empty())
            .map(|id| self.intern(id))
            .transpose()?;
        let text = |key: &str| <&str>::try_from(map.get(key)?).ok().map(str::to_owned);
        let flag = |key: &str| bool::try_from(map.get(key)?).ok();
        let file_id = text("id::file");
        let etag = text("etag::value");
        let can_read = flag("access::can-read");
        let can_write = flag("access::can-write");
        let can_delete = flag("access::can-delete");
        let file_type = u32_at("standard::type");
        let metadata = StatxLike {
            mask: 0,
            kind: match file_type {
                Some(1) => EntryKind::File,
                Some(2) => EntryKind::Directory,
                Some(3) => EntryKind::Symlink,
                Some(4) => EntryKind::Special,
                _ => EntryKind::Unknown,
            },
            mode: u32_at("unix::mode").map(|m| m & 0o177777),
            nlink: u32_at("unix::nlink"),
            uid: u32_at("unix::uid"),
            gid: u32_at("unix::gid"),
            ino: u64_at("unix::inode"),
            size: u64_at("standard::size")
                .filter(|size| *size != u64::MAX && !(file_type == Some(2) && *size == 0)),
            blocks: u64_at("unix::blocks"),
            blksize: 0,
            atime: stamp("time::access"),
            mtime: stamp("time::modified"),
            ctime: stamp("time::changed"),
            btime: stamp("time::created"),
            dev: (0, 0),
            rdev: (0, 0),
            mnt_id: None,
            attributes: 0,
            attributes_mask: 0,
            local_identity: None,
        };
        let name = map
            .remove("standard::name")
            .map(|v| {
                let mut raw = Vec::<u8>::try_from(v).map_err(|_| super::invalid())?;
                if raw.pop() != Some(0)
                    || raw.is_empty()
                    || raw.contains(&0)
                    || raw.contains(&b'/')
                    || raw == b"."
                    || raw == b".."
                {
                    return Err(super::invalid());
                }
                Ok(raw)
            })
            .transpose()?;
        Ok(Info { name, volume, metadata, file_id, etag, can_read, can_write, can_delete })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::Str;
    #[test]
    fn omitted_and_zero_fields_are_distinct() -> Result<(), VfsError> {
        let mut ids = Volumes::default();
        let info = ids.decode(vec![
            ("standard::size".into(), 0, 0u64.into()),
            ("unix::uid".into(), 0, 0u32.into()),
            ("unix::gid".into(), 2, 0u32.into()),
        ])?;
        assert_eq!(info.volume, None);
        assert_eq!(info.metadata.size, Some(0));
        assert_eq!(info.metadata.uid, Some(0));
        assert_eq!(info.metadata.gid, None);
        assert_eq!(info.metadata.kind, EntryKind::Unknown);
        assert_eq!(info.metadata.local_identity, None);
        assert_eq!(info.metadata.btime, None);
        assert_eq!(ids.decode(vec![])?.metadata.size, None);
        Ok(())
    }
    #[test]
    fn directory_placeholders_do_not_become_sizes_or_permissions() -> Result<(), VfsError> {
        let mut ids = Volumes::default();
        for size in [0u64, u64::MAX] {
            let attrs = vec![
                ("standard::type".into(), 0, 2u32.into()),
                ("standard::size".into(), 0, size.into()),
                ("time::modified".into(), 0, 10u64.into()),
                ("time::modified-usec".into(), 0, 123u32.into()),
                ("access::can-read".into(), 0, false.into()),
            ];
            let info = ids.decode(attrs)?;
            assert_eq!(info.metadata.size, None);
            assert_eq!(info.metadata.mtime, Some(Timestamp { sec: 10, nsec: 123000 }));
            assert_eq!(info.can_read, Some(false));
            assert_eq!(info.can_delete, None);
        }
        Ok(())
    }

    #[test]
    fn volume_identity_uses_only_filesystem_attribute() -> Result<(), VfsError> {
        let mut ids = Volumes::default();
        let row =
            |id: &'static str| vec![("id::filesystem".into(), 0, OwnedValue::from(Str::from(id)))];
        let a = ids.decode(row("alpha"))?.volume;
        assert!(a.is_some(), "filesystem alpha decoded without a volume ID");
        assert_ne!(a, ids.decode(row("beta"))?.volume);
        assert_eq!(a, ids.decode(row("alpha"))?.volume);
        assert_eq!(ids.decode(row(""))?.volume, None);
        Ok(())
    }
}
