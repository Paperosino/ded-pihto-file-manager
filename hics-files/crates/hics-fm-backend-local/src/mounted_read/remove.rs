//! Single-entry deletion. The operation kind is bound to the executable flag and permit.
use super::stat_wire::Wire;
use super::{mkdir, mutation_wire, open, stat_wire};
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{LocalIdentity, OpContext, VfsError};
use std::io::{self, Write};

pub(super) const FILE: &str = "--hics-mounted-unlink";
pub(super) const DIR: &str = "--hics-mounted-rmdir";

fn command(directory: bool) -> (&'static str, &'static [u8]) {
    if directory { (DIR, b"rmdir") } else { (FILE, b"del") }
}

pub(crate) async fn request(
    uri: Uri,
    expected: LocalIdentity,
    cx: OpContext,
    directory: bool,
) -> Result<(), VfsError> {
    let (flag, token) = command(directory);
    let encode = |id| stat_wire::put_identity(id).map_err(|e| VfsError::from_io(e, &uri));
    let mut guard = encode(cx.creation_parent)?;
    if let Some(copy) = cx.copy_undo {
        copy.put(&mut guard).map_err(|e| VfsError::from_io(e, &uri))?;
    }
    let packets = [encode(Some(expected))?, guard];
    let (data, sent) = mkdir::exchange(&uri, 0, flag, token, &packets, cx).await?;
    match data.as_slice() {
        [0 | 1 | 4 | 5] | [8 | 9, 0, ..] => mutation_wire::decode(&data, sent, uri.clone(), uri),
        _ => Err(mkdir::uncertain(&uri)),
    }
}

pub(super) fn serve(operation: &str, input: &io::Stdin, out: &mut impl Write) -> io::Result<()> {
    let invalid = || io::Error::from(io::ErrorKind::InvalidData);
    let uri = Uri::from_absolute_bytes(&open::receive_name(input)?).map_err(|_| invalid())?;
    let identity = || {
        let mut packet = vec![0; mkdir::MAX_REPLY];
        open::receive_packet(input, &mut packet)?;
        stat_wire::get_identity(&packet)
    };
    let expected = identity()?.ok_or_else(invalid)?;
    let mut cx = OpContext::new(DirGeneration(0));
    let mut packet = vec![0; 128];
    open::receive_packet(input, &mut packet)?;
    let mut bytes = packet.as_slice();
    cx.creation_parent = Option::get(&mut bytes)?;
    if !bytes.is_empty() {
        cx.copy_undo = Some(Wire::get(&mut bytes)?);
        if !bytes.is_empty() || cx.creation_parent.is_some() {
            return Err(invalid());
        }
    }
    let directory = operation == DIR;
    let result = (|| {
        let (parent, _) = crate::namespace::split_entry(&uri)?;
        let dir = crate::namespace::open(parent, &uri)?;
        crate::sys::removal::perform(
            &uri,
            expected,
            &cx,
            directory,
            dir,
            |_| {},
            || {
                mkdir::authorize(input, command(directory).1)
                    .map_err(|source| VfsError::Io { source, uri: None })
            },
        )
    })();
    mutation_wire::encode(out, &uri, result)
}

impl Wire for hics_fm_vfs::CopyUndoGuard {
    fn put(self, out: &mut Vec<u8>) -> io::Result<()> {
        if self.paired {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.parent.put(out)?;
        self.version.map(|v| v.0).put(out)?;
        if let Some((_, modified, changed)) = self.version {
            modified.put(out)?;
            changed.put(out)?;
        }
        Ok(())
    }

    fn get(input: &mut &[u8]) -> io::Result<Self> {
        let parent = LocalIdentity::get(input)?;
        let version = match Option::<u64>::get(input)? {
            Some(size) => Some((size, Wire::get(input)?, Wire::get(input)?)),
            None => None,
        };
        Ok(Self { parent, version, paired: false })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_vfs::{CopyUndoGuard, Timestamp};

    #[test]
    fn copy_undo_wire_preserves_parent_and_version() -> io::Result<()> {
        let parent = LocalIdentity {
            device_major: 1,
            device_minor: 2,
            inode: 3,
            mount_id: Some(4),
            birth: Some((5, 6)),
        };
        let version = (7, Timestamp { sec: 8, nsec: 9 }, Timestamp { sec: 10, nsec: 11 });
        for guard in [None, Some(version)] {
            let expected = CopyUndoGuard { parent, version: guard, paired: false };
            let mut packet = stat_wire::put_identity(None)?;
            expected.put(&mut packet)?;
            assert!(packet.len() <= 128, "guard exceeds the mounted removal packet");
            let mut bytes = packet.as_slice();
            assert_eq!(Option::<LocalIdentity>::get(&mut bytes)?, None, "creation Undo mixed in");
            for cut in 0..bytes.len() {
                assert!(
                    CopyUndoGuard::get(&mut &bytes[..cut]).is_err(),
                    "truncated guard accepted at {cut}"
                );
            }
            assert_eq!(CopyUndoGuard::get(&mut bytes)?, expected, "mounted guard changed");
            assert!(bytes.is_empty(), "mounted removal left trailing bytes");
        }
        Ok(())
    }
}
