//! Reopen a pinned regular source without resolving its original spelling.
use super::*;
use crate::namespace::{CopyObservation, ProcDirectory};
use hics_fm_vfs::{EntryKind, StatxLike};

pub(super) fn table(slot: &mut Option<ProcDirectory>) -> io::Result<&ProcDirectory> {
    match slot {
        Some(dir) => Ok(dir),
        None => Ok(slot.insert(ProcDirectory::open()?)),
    }
}

pub(super) fn source(
    pin: &File,
    initial: &Metadata,
    observation: Option<CopyObservation<'_>>,
    same_local_mount: bool,
    directory: Option<&ProcDirectory>,
) -> io::Result<(File, Option<StatxLike>)> {
    if !initial.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // namespace owns the single empty-path attempt and its EINVAL fallback.
    // Reuse a table already pinned for publication, but never require procfs
    // just to reopen a source on a kernel with empty-path support.
    if let Some(directory) = directory {
        return match observation {
            Some(checked) => checked.reopen(directory, same_local_mount),
            None => directory.reopen_regular(pin, false).map(|file| (file, None)),
        };
    }
    let file = crate::namespace::reopen_pin(pin, false)?;
    // Without an earlier identity observation, reopen_pin already compared
    // both handles' type, device, inode and mount. As with reopen_regular
    // above, leave the mandatory forced baseline to execute after SourceOpened.
    if observation.is_none() {
        return Ok((file, None));
    }
    let expected = observation.as_ref().and_then(CopyObservation::identity);
    let sync = if same_local_mount { StatSync::Refresh } else { StatSync::Cached };
    let current = crate::sys::stat_at(file.as_raw_fd(), b"", Follow::NoFollow, sync)?;
    verify(initial, expected, &current)?;
    Ok((file, same_local_mount.then_some(current)))
}

fn verify(
    initial: &Metadata,
    expected: Option<hics_fm_vfs::LocalIdentity>,
    current: &StatxLike,
) -> io::Result<()> {
    if current.kind != EntryKind::File || !source_check::same_inode(initial, current) {
        return Err(io::Error::from_raw_os_error(libc::ESTALE));
    }
    // reopen_pin already compared STATX_MNT_ID on both live descriptors
    // together with device, inode and type. Only a separate unique mount
    // observation needs another comparison, never against a legacy ID.
    if expected.is_some_and(|id| id.mount_id.is_some()) && current.local_identity != expected {
        return Err(io::Error::from_raw_os_error(libc::ESTALE));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustix::fs::{Mode, OFlags, ResolveFlags};
    use rustix::io::Errno;
    use std::io::{Read, Seek, Write};

    #[test]
    fn only_unknown_flag_allows_legacy_reopen() -> io::Result<()> {
        let pin = tempfile::tempfile()?;
        let initial = pin.metadata()?;
        let strict = crate::namespace::confined(
            &pin,
            c"",
            OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::from_bits_retain(1 << 26),
            Mode::empty(),
            ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_XDEV,
        );
        let opened = source(&pin, &initial, None, false, None);
        match strict {
            Ok(_) | Err(Errno::INVAL) => drop(opened?),
            Err(error) => {
                assert_eq!(opened.err().and_then(|e| e.raw_os_error()), Some(error.raw_os_error()));
            },
        }
        let errors =
            [Errno::ACCESS, Errno::PERM, Errno::XDEV, Errno::LOOP, Errno::IO, Errno::AGAIN];
        for error in errors {
            let mut attempts = 0;
            let result = crate::namespace::retry_resolution::<()>(|| {
                attempts += 1;
                Err(error)
            });
            assert_eq!(attempts, if error == Errno::AGAIN { 4 } else { 1 });
            assert_eq!(result, Err(error));
        }
        Ok(())
    }

    #[test]
    fn detached_pin_keeps_read_only_cursor_and_rejects_replacement_link() -> io::Result<()> {
        use std::{fs, os::unix::fs::symlink};
        let root = tempfile::tempdir()?;
        let dir = File::open(root.path())?;
        let path = root.path().join("input");
        fs::write(&path, b"pinned")?;
        let pin = || {
            let flags = OFlags::PATH | OFlags::NOFOLLOW;
            crate::namespace::beneath(&dir, c"input", flags, Mode::empty()).map(File::from)
        };
        let original = pin()?;
        fs::remove_file(&path)?;
        fs::write(root.path().join("other"), b"foreign")?;
        symlink("other", &path)?;
        let (mut reader, _) = source(&original, &original.metadata()?, None, false, None)?;
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes)?;
        assert_eq!(bytes, b"pinned");
        let link = pin()?;
        assert_eq!(
            source(&link, &link.metadata()?, None, false, None).err().map(|e| e.kind()),
            Some(io::ErrorKind::InvalidInput)
        );
        let mut grant = tempfile::tempfile()?;
        grant.write_all(b"grant")?;
        let (mut input, _) = source(&grant, &grant.metadata()?, None, false, None)?;
        assert_eq!(input.stream_position()?, 0);
        assert_eq!(grant.stream_position()?, 5);
        assert_eq!(input.write(b"x").err().and_then(|e| e.raw_os_error()), Some(libc::EBADF));
        Ok(())
    }

    #[test]
    fn direct_reopen_requires_same_inode_kind_and_mount() -> io::Result<()> {
        let pin = tempfile::tempfile()?;
        let initial = pin.metadata()?;
        let mut current =
            crate::sys::stat_at(pin.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)?;
        let mut other = current.local_identity.ok_or_else(|| io::Error::other("missing inode"))?;
        verify(&initial, None, &current)?;
        verify(&initial, Some(other), &current)?;
        other.mount_id = Some(other.mount_id.unwrap_or_default() ^ 1);
        let stale = |result: io::Result<()>| {
            assert_eq!(result.err().and_then(|e| e.raw_os_error()), Some(libc::ESTALE));
        };
        stale(verify(&initial, Some(other), &current));
        let foreign = tempfile::tempfile()?;
        stale(verify(&foreign.metadata()?, None, &current));
        current.kind = EntryKind::Symlink;
        stale(verify(&initial, None, &current));
        current.kind = EntryKind::File;
        current.local_identity = None;
        stale(verify(&initial, None, &current));
        Ok(())
    }
}
