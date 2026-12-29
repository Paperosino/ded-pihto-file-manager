//! Reopen a pinned regular source without resolving its original spelling.
use super::*;
use crate::namespace::{CopyObservation, ProcDirectory};
use hics_fm_vfs::{EntryKind, StatxLike};
use rustix::fs::{Mode, OFlags, ResolveFlags};

pub(super) fn table(slot: &mut Option<ProcDirectory>) -> io::Result<&ProcDirectory> {
    match slot {
        Some(dir) => Ok(dir),
        None => Ok(slot.insert(ProcDirectory::open()?)),
    }
}

// Older kernels reject unknown openat2 flags with EINVAL. Do not retry
// permission, resolution, resource or exhausted EAGAIN errors through procfs.
fn supported<T>(result: rustix::io::Result<T>) -> io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(rustix::io::Errno::INVAL) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn source(
    pin: &File,
    initial: &Metadata,
    observation: Option<CopyObservation<'_>>,
    same_local_mount: bool,
    slot: &mut Option<ProcDirectory>,
) -> io::Result<(File, Option<StatxLike>)> {
    if !initial.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // Linux UAPI asm-generic/fcntl.h O_EMPTYPATH, not named by rustix 1.1.6.
    // confined adds CLOEXEC, BENEATH, NO_MAGICLINKS and the shared retry limit.
    let empty_path = OFlags::from_bits_retain(1 << 26);
    let direct = crate::namespace::confined(
        pin,
        c"",
        OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOCTTY | empty_path,
        Mode::empty(),
        ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_XDEV,
    );
    let Some(fd) = supported(direct)? else {
        let directory = table(slot)?;
        // The VFS procfs probe checks the numeric leaf before following it.
        // Never resolve the reported spelling, including for portal grants.
        // This probe is not atomic with the open. Retain NOCTTY and the
        // independent post-open identity checks in both compatibility paths.
        drop(hics_fm_vfs::resolution::path_hint(pin)?);
        return match observation {
            Some(checked) => checked.reopen(directory, same_local_mount),
            None => directory.reopen_regular(pin, false).map(|file| (file, None)),
        };
    };
    let file = File::from(fd);
    let expected = observation.as_ref().and_then(CopyObservation::identity);
    let sync = if same_local_mount { StatSync::Refresh } else { StatSync::Cached };
    let current = crate::sys::stat_at(file.as_raw_fd(), b"", Follow::NoFollow, sync)?;
    verify(pin, initial, expected, &file, &current)?;
    Ok((file, same_local_mount.then_some(current)))
}

fn verify(
    pin: &File,
    initial: &Metadata,
    expected: Option<hics_fm_vfs::LocalIdentity>,
    file: &File,
    current: &StatxLike,
) -> io::Result<()> {
    if current.kind != EntryKind::File || !source_check::same_inode(initial, current) {
        return Err(io::Error::from_raw_os_error(libc::ESTALE));
    }
    // Compare unique IDs only with unique IDs. Otherwise read both legacy
    // IDs while the two handles are live, including for portal grants.
    let matches = if expected.is_some_and(|id| id.mount_id.is_some()) {
        current.local_identity == expected
    } else {
        use crate::listing_volume::pinned_mount_id;
        pinned_mount_id(pin)? == pinned_mount_id(file)?
    };
    if !matches {
        return Err(io::Error::from_raw_os_error(libc::ESTALE));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustix::io::Errno;
    use std::io::{Read, Seek, Write};

    #[test]
    fn only_unknown_flag_allows_legacy_reopen() -> io::Result<()> {
        assert_eq!(supported(Ok(7))?, Some(7));
        assert_eq!(supported::<()>(Err(Errno::INVAL))?, None);
        let errors =
            [Errno::ACCESS, Errno::PERM, Errno::XDEV, Errno::LOOP, Errno::IO, Errno::AGAIN];
        for error in errors {
            let mut attempts = 0;
            let result = crate::namespace::retry_resolution::<()>(|| {
                attempts += 1;
                Err(error)
            });
            assert_eq!(attempts, if error == Errno::AGAIN { 4 } else { 1 });
            let raw = supported(result).err().and_then(|e| e.raw_os_error());
            assert_eq!(raw, Some(error.raw_os_error()));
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
        let mut slot = None;
        let (mut reader, _) = source(&original, &original.metadata()?, None, false, &mut slot)?;
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes)?;
        assert_eq!(bytes, b"pinned");
        let link = pin()?;
        assert_eq!(
            source(&link, &link.metadata()?, None, false, &mut slot).err().map(|e| e.kind()),
            Some(io::ErrorKind::InvalidInput)
        );
        let mut grant = tempfile::tempfile()?;
        grant.write_all(b"grant")?;
        let (mut input, _) = source(&grant, &grant.metadata()?, None, false, &mut slot)?;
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
        verify(&pin, &initial, None, &pin, &current)?;
        other.mount_id = Some(other.mount_id.unwrap_or_default() ^ 1);
        let stale = |result: io::Result<()>| {
            assert_eq!(result.err().and_then(|e| e.raw_os_error()), Some(libc::ESTALE));
        };
        stale(verify(&pin, &initial, Some(other), &pin, &current));
        let foreign = tempfile::tempfile()?;
        stale(verify(&pin, &foreign.metadata()?, None, &pin, &current));
        current.kind = EntryKind::Symlink;
        stale(verify(&pin, &initial, None, &pin, &current));
        current.kind = EntryKind::File;
        current.local_identity = None;
        stale(verify(&pin, &initial, None, &pin, &current));
        Ok(())
    }
}
