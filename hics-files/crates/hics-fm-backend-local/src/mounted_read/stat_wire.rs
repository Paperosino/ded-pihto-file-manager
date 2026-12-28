//! Child IPC only. Preserve the kernel mask independently of optional field tags.
use hics_fm_vfs::{EntryKind, LocalIdentity, StatxLike, Timestamp};
use std::io::{self, Read};

pub(super) const MAX_BYTES: usize = 512;

pub(super) trait Wire: Sized {
    fn put(self, out: &mut Vec<u8>) -> io::Result<()>;
    fn get(input: &mut &[u8]) -> io::Result<Self>;
}

macro_rules! integer {
    ($ty:ty) => {
        impl Wire for $ty {
            fn put(self, out: &mut Vec<u8>) -> io::Result<()> {
                out.extend_from_slice(&self.to_le_bytes());
                Ok(())
            }

            fn get(input: &mut &[u8]) -> io::Result<Self> {
                let mut bytes = [0; size_of::<Self>()];
                input.read_exact(&mut bytes)?;
                Ok(Self::from_le_bytes(bytes))
            }
        }
    };
}
integer!(u8);
integer!(u32);
integer!(u64);
integer!(i64);

impl<T: Wire> Wire for Option<T> {
    fn put(self, out: &mut Vec<u8>) -> io::Result<()> {
        out.push(u8::from(self.is_some()));
        if let Some(value) = self {
            value.put(out)?;
        }
        Ok(())
    }

    fn get(input: &mut &[u8]) -> io::Result<Self> {
        match u8::get(input)? {
            0 => Ok(None),
            1 => T::get(input).map(Some),
            _ => Err(invalid()),
        }
    }
}

impl Wire for Timestamp {
    fn put(self, out: &mut Vec<u8>) -> io::Result<()> {
        if self.nsec >= 1_000_000_000 {
            return Err(invalid());
        }
        self.sec.put(out)?;
        self.nsec.put(out)
    }

    fn get(input: &mut &[u8]) -> io::Result<Self> {
        let value = Self { sec: i64::get(input)?, nsec: u32::get(input)? };
        if value.nsec >= 1_000_000_000 {
            return Err(invalid());
        }
        Ok(value)
    }
}

impl Wire for LocalIdentity {
    fn put(self, out: &mut Vec<u8>) -> io::Result<()> {
        self.device_major.put(out)?;
        self.device_minor.put(out)?;
        self.inode.put(out)?;
        self.mount_id.put(out)?;
        self.birth.map(|(sec, nsec)| Timestamp { sec, nsec }).put(out)
    }

    fn get(input: &mut &[u8]) -> io::Result<Self> {
        Ok(Self {
            device_major: Wire::get(input)?,
            device_minor: Wire::get(input)?,
            inode: Wire::get(input)?,
            mount_id: Wire::get(input)?,
            birth: Option::<Timestamp>::get(input)?.map(|t| (t.sec, t.nsec)),
        })
    }
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid mounted stat payload")
}

pub(super) fn put_identity(id: Option<LocalIdentity>) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    id.put(&mut bytes)?;
    Ok(bytes)
}

pub(super) fn get_identity(mut input: &[u8]) -> io::Result<Option<LocalIdentity>> {
    let id = Option::<LocalIdentity>::get(&mut input)?;
    if !input.is_empty() {
        return Err(invalid());
    }
    Ok(id)
}

pub(super) fn encode(value: &StatxLike) -> io::Result<Vec<u8>> {
    let mut out = Vec::with_capacity(MAX_BYTES);
    value.mask.put(&mut out)?;
    out.push(match value.kind {
        EntryKind::Unknown => 0,
        EntryKind::Directory => 1,
        EntryKind::File => 2,
        EntryKind::Symlink => 3,
        EntryKind::Special => 4,
        _ => return Err(invalid()),
    });
    for field in [value.mode, value.nlink, value.uid, value.gid] {
        field.put(&mut out)?;
    }
    for field in [value.ino, value.size, value.blocks] {
        field.put(&mut out)?;
    }
    value.blksize.put(&mut out)?;
    for field in [value.atime, value.mtime, value.ctime, value.btime] {
        field.put(&mut out)?;
    }
    for (major, minor) in [value.dev, value.rdev] {
        major.put(&mut out)?;
        minor.put(&mut out)?;
    }
    value.mnt_id.put(&mut out)?;
    value.attributes.put(&mut out)?;
    value.attributes_mask.put(&mut out)?;
    value.local_identity.put(&mut out)?;
    Ok(out)
}

pub(super) fn decode(mut bytes: &[u8]) -> io::Result<StatxLike> {
    if bytes.len() > MAX_BYTES {
        return Err(invalid());
    }
    let input = &mut bytes;
    let value = StatxLike {
        mask: Wire::get(input)?,
        kind: match u8::get(input)? {
            0 => EntryKind::Unknown,
            1 => EntryKind::Directory,
            2 => EntryKind::File,
            3 => EntryKind::Symlink,
            4 => EntryKind::Special,
            _ => return Err(invalid()),
        },
        mode: Wire::get(input)?,
        nlink: Wire::get(input)?,
        uid: Wire::get(input)?,
        gid: Wire::get(input)?,
        ino: Wire::get(input)?,
        size: Wire::get(input)?,
        blocks: Wire::get(input)?,
        blksize: Wire::get(input)?,
        atime: Wire::get(input)?,
        mtime: Wire::get(input)?,
        ctime: Wire::get(input)?,
        btime: Wire::get(input)?,
        dev: (Wire::get(input)?, Wire::get(input)?),
        rdev: (Wire::get(input)?, Wire::get(input)?),
        mnt_id: Wire::get(input)?,
        attributes: Wire::get(input)?,
        attributes_mask: Wire::get(input)?,
        local_identity: Wire::get(input)?,
    };
    if !input.is_empty() {
        return Err(invalid());
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> StatxLike {
        StatxLike {
            mask: 0x12345678,
            kind: EntryKind::Symlink,
            mode: Some(0o120777),
            nlink: None,
            uid: Some(0),
            gid: Some(u32::MAX),
            ino: Some(1),
            size: Some(u64::MAX),
            blocks: None,
            blksize: 4096,
            atime: None,
            mtime: Some(Timestamp { sec: -1, nsec: 999_999_999 }),
            ctime: Some(Timestamp { sec: 0, nsec: 0 }),
            btime: None,
            dev: (8, 2),
            rdev: (9, 3),
            mnt_id: Some(42),
            attributes: 5,
            attributes_mask: 7,
            local_identity: Some(LocalIdentity {
                device_major: 8,
                device_minor: 2,
                inode: 1,
                mount_id: Some(u64::MAX),
                birth: Some((i64::MIN, 17)),
            }),
        }
    }

    #[test]
    fn preserves_sparse_metadata_and_distinct_mount_ids() -> io::Result<()> {
        let value = sample();
        let bytes = encode(&value)?;
        assert_eq!(&bytes[..4], &[0x78, 0x56, 0x34, 0x12], "little-endian stat mask");
        let got = decode(&bytes)?;
        assert_eq!(got.kind, value.kind, "entry kind");
        assert_eq!((got.nlink, got.uid, got.gid), (None, Some(0), Some(u32::MAX)), "IDs");
        assert_eq!(got.mtime, value.mtime, "pre-epoch modification time");
        assert_eq!(got.local_identity, value.local_identity, "identity and birth time");
        assert_eq!(got.mnt_id, Some(42), "session mount ID");
        assert_eq!(encode(&got)?, bytes, "canonical payload");
        Ok(())
    }

    #[test]
    fn rejects_malformed_payloads() -> io::Result<()> {
        let bytes = encode(&sample())?;
        for end in 0..bytes.len() {
            assert!(decode(&bytes[..end]).is_err(), "accepted truncated stat at {end}");
        }
        for offset in [4, 5, bytes.len() - 1] {
            let mut bad = bytes.clone();
            bad[offset] = 255;
            assert!(decode(&bad).is_err(), "accepted invalid tag or nsec at {offset}");
        }
        let mut trailing = bytes;
        trailing.push(0);
        assert!(decode(&trailing).is_err(), "accepted trailing zero after identity");
        Ok(())
    }
}
