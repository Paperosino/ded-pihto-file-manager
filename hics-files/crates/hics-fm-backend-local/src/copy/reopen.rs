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
    slot: &mut Option<ProcDirectory>,
) -> io::Result<(File, Option<StatxLike>)> {
    if !initial.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // A verified local mount can pair the live pin's unique identity with
    // the mandatory forced baseline. No separate legacy mount IDs are needed.
    let Some(checked) = observation else {
        return crate::namespace::reopen_with_slot(pin, false, slot).map(|file| (file, None));
    };
    if same_local_mount || slot.is_some() {
        let expected = checked.identity();
        let (file, fresh) = checked.reopen(slot, same_local_mount)?;
        if let Some(ref current) = fresh {
            verify(initial, expected, current)?;
        }
        return Ok((file, fresh));
    }
    let file = crate::namespace::reopen_with_slot(pin, false, slot)?;
    let expected = checked.identity();
    let current = crate::sys::stat_at(file.as_raw_fd(), b"", Follow::NoFollow, StatSync::Cached)?;
    verify(initial, expected, &current)?;
    Ok((file, None))
}

fn verify(
    initial: &Metadata,
    expected: Option<hics_fm_vfs::LocalIdentity>,
    current: &StatxLike,
) -> io::Result<()> {
    if current.kind != EntryKind::File || !source_check::same_inode(initial, current) {
        return Err(io::Error::from_raw_os_error(libc::ESTALE));
    }
    // reopen_with_slot already compared STATX_MNT_ID on both live descriptors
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
        let mut slot = None;
        let opened = source(&pin, &initial, None, false, &mut slot);
        assert_eq!(
            slot.is_some(),
            matches!(strict, Err(Errno::INVAL)),
            "only a legacy kernel should populate the window slot"
        );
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
    fn window_slot_never_reuses_the_previous_source_or_cursor() -> io::Result<()> {
        let mut slot = None;
        for data in [b"first".as_slice(), b"second", b"third"] {
            let mut pin = tempfile::tempfile()?;
            pin.write_all(data)?;
            let (mut input, _) = source(&pin, &pin.metadata()?, None, false, &mut slot)?;
            let mut actual = Vec::new();
            input.read_to_end(&mut actual)?;
            assert_eq!(actual, data, "window reused an earlier file description");
            assert_eq!(pin.stream_position()?, data.len() as u64, "shared pin cursor");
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
        let (mut reader, _) = source(&original, &original.metadata()?, None, false, &mut None)?;
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes)?;
        assert_eq!(bytes, b"pinned");
        let link = pin()?;
        assert_eq!(
            source(&link, &link.metadata()?, None, false, &mut None).err().map(|e| e.kind()),
            Some(io::ErrorKind::InvalidInput)
        );
        let mut grant = tempfile::tempfile()?;
        grant.write_all(b"grant")?;
        let (mut input, _) = source(&grant, &grant.metadata()?, None, false, &mut None)?;
        assert_eq!(input.stream_position()?, 0);
        assert_eq!(grant.stream_position()?, 5);
        assert_eq!(input.write(b"x").err().and_then(|e| e.raw_os_error()), Some(libc::EBADF));
        Ok(())
    }

    #[test]
    fn small_window_refreshes_each_detached_pin_with_one_table_slot() -> io::Result<()> {
        use std::{fs, os::unix::fs::symlink};
        let root = tempfile::tempdir()?;
        let dir = File::open(root.path())?;
        let path = root.path().join("input");
        let mut slot = None;
        for value in [7u8, 19, 53] {
            let bytes = [value; 4096];
            fs::write(&path, bytes)?;
            let flags = OFlags::PATH | OFlags::NOFOLLOW;
            let pin = File::from(crate::namespace::beneath(&dir, c"input", flags, Mode::empty())?);
            let observed = CopyObservation::read(&pin, StatSync::Cached)?;
            let expected = observed.identity();
            let local = expected.is_some_and(|id| id.mount_id.is_some());
            let initial = pin.metadata()?;
            fs::remove_file(&path)?;
            symlink("missing", &path)?;
            let (mut reader, fresh) = source(&pin, &initial, Some(observed), local, &mut slot)?;
            if local {
                let info = fresh.ok_or_else(|| io::Error::other("missing forced baseline"))?;
                assert_eq!(info.local_identity, expected);
                assert_eq!(info.size, Some(4096));
                assert_eq!(info.kind, EntryKind::File);
            } else {
                assert!(fresh.is_none(), "partial identity authorized a baseline");
            }
            let mut actual = Vec::new();
            reader.read_to_end(&mut actual)?;
            assert_eq!(actual, bytes);
            assert_eq!(reader.write(b"x").err().and_then(|e| e.raw_os_error()), Some(libc::EBADF));
            fs::remove_file(&path)?;
        }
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
