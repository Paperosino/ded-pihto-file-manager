//! Descriptor-relative permanent deletion. Never follows the final symlink.
use crate::namespace;
use hics_fm_core::Uri;
use hics_fm_vfs::{EntryKind, Follow, LocalIdentity, StatSync, VfsError};
use std::{ffi::CStr, os::unix::fs::MetadataExt};
use std::{fs::File, io, os::fd::AsRawFd};

pub(crate) use hics_fm_vfs::check_mutation_flags as preflight;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Step {
    Admission,
    Parent,
    Pinned,
    Descriptor,
    DescriptorIdentity,
    DescriptorFlags,
    DescriptorType,
    Name,
    NameIdentity,
    NameFlags,
    NameType,
    Committed,
}

pub(crate) fn denied(error: io::Error, pin: &File, uri: &Uri) -> VfsError {
    if error.raw_os_error() == Some(libc::EPERM) {
        if let Ok(s) = super::stat_at(pin.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh) {
            if let Err(protected) = preflight(s.attributes, s.attributes_mask, uri) {
                return protected;
            }
        }
    }
    VfsError::from_io(error, uri)
}

/// Remove a single non-directory whose identity was observed by the listing.
/// Call on a blocking worker. Linux provides no atomic compare-and-unlink:
/// replacement between the final name observation and unlinkat remains possible.
pub fn remove_checked(
    uri: &Uri,
    expected: LocalIdentity,
    context: &hics_fm_vfs::OpContext,
) -> Result<(), VfsError> {
    remove_one(uri, expected, context, false, |_| {})
}

pub(crate) async fn dispatch(
    uri: Uri,
    expected: LocalIdentity,
    context: hics_fm_vfs::OpContext,
    directory: bool,
) -> Result<(), VfsError> {
    let target = uri.clone();
    let done = crate::blocking::run_mutation(context.child(), move |cx| {
        let (path, _) = namespace::split_entry(&target)?;
        if crate::mounted_read::isolate(std::slice::from_ref(&target)) {
            return Ok(false);
        }
        let Some(dir) = namespace::local_entry(path, libc::O_PATH | libc::O_DIRECTORY)
            .map_err(|e| VfsError::from_io(e, &target))?
        else {
            return Ok(false);
        };
        if crate::mounted_read::remote(&dir) {
            return Ok(false);
        }
        perform(&target, expected, cx, directory, dir, |_| {}, || cx.blocking_copy_step())?;
        Ok(true)
    })
    .await?;
    if done {
        Ok(())
    } else if context.copy_undo_link.is_some() {
        // A separate process cannot return the pinned post-unlink observation.
        Err(VfsError::SourceChanged { uri })
    } else {
        crate::mounted_read::remove::request(uri, expected, context, directory).await
    }
}

pub(crate) fn remove_one(
    uri: &Uri,
    expected: LocalIdentity,
    context: &hics_fm_vfs::OpContext,
    directory: bool,
    mut observe: impl FnMut(Step),
) -> Result<(), VfsError> {
    observe(Step::Admission);
    context.check()?;
    let (parent, _) = namespace::split_entry(uri)?;
    let dir = namespace::open(parent, uri)?;
    perform(uri, expected, context, directory, dir, observe, || Ok(()))
}

pub(crate) fn perform(
    uri: &Uri,
    expected: LocalIdentity,
    context: &hics_fm_vfs::OpContext,
    directory: bool,
    dir: File,
    mut observe: impl FnMut(Step),
    mut authorize: impl FnMut() -> Result<(), VfsError>,
) -> Result<(), VfsError> {
    context.check()?;
    let (_, name) = namespace::split(uri)?;
    if let Some(parent_id) = context.copy_undo.map(|g| g.parent).or(context.creation_parent) {
        let current = super::stat_at(dir.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)
            .map_err(|e| VfsError::from_io(e, uri))?;
        if !current.local_identity.is_some_and(|id| parent_id.matches_observation(id)) {
            return Err(VfsError::SourceChanged { uri: uri.clone() });
        }
    }
    observe(Step::Parent);
    context.check()?;
    let pin = namespace::opened(&dir, &name, libc::O_PATH | libc::O_NOFOLLOW, 0)
        .map_err(|e| VfsError::from_io(e, uri))?;
    observe(Step::Pinned);
    context.check()?;
    // Listings may omit birth time and mount ID. Once pinned, require all fields
    // returned by the descriptor observation on the final name lookup as well.
    let mut required = expected;
    for (file, component) in [(&pin, b"".as_slice()), (&dir, name.as_bytes())] {
        // Re-read identity, flags, type and Undo emptiness after any pause.
        if !component.is_empty() {
            authorize()?;
        }
        let current =
            super::stat_at(file.as_raw_fd(), component, Follow::NoFollow, StatSync::Refresh)
                .map_err(|e| VfsError::from_io(e, uri))?;
        if context.copy_undo_link.as_ref().is_some_and(|link| {
            let minimum = if context.copy_undo.is_some_and(|guard| guard.paired) { 1 } else { 2 };
            link.before < minimum
                || current.nlink != Some(link.before)
                || current.kind != EntryKind::File
        }) || context.copy_undo.is_some_and(|guard| !guard.matches(&current))
        {
            return Err(VfsError::SourceChanged { uri: uri.clone() });
        }
        if context.creation_parent.is_some()
            && !directory
            && (current.kind != EntryKind::File || current.size != Some(0))
        {
            return Err(VfsError::SourceChanged { uri: uri.clone() });
        }
        let pinned = component.is_empty();
        observe(if pinned { Step::Descriptor } else { Step::Name });
        context.check()?;
        let Some(actual) = current.local_identity else {
            return Err(VfsError::SourceChanged { uri: uri.clone() });
        };
        if !required.matches_observation(actual) || current.kind == EntryKind::Unknown {
            return Err(VfsError::SourceChanged { uri: uri.clone() });
        }
        observe(if pinned { Step::DescriptorIdentity } else { Step::NameIdentity });
        preflight(current.attributes, current.attributes_mask, uri)?;
        observe(if pinned { Step::DescriptorFlags } else { Step::NameFlags });
        required = actual;
        if (current.kind == EntryKind::Directory) != directory {
            return Err(VfsError::from_io(
                io::Error::from_raw_os_error(if directory { libc::ENOTDIR } else { libc::EISDIR }),
                uri,
            ));
        }
        observe(if pinned { Step::DescriptorType } else { Step::NameType });
        context.check()?;
    }
    let flags = if directory { libc::AT_REMOVEDIR } else { 0 };
    // SAFETY: live parent descriptor and a validated single component. The
    // kernel rejects nonempty directories including late arrivals.
    if unsafe { libc::unlinkat(dir.as_raw_fd(), name.as_ptr(), flags) } != 0 {
        return Err(denied(io::Error::last_os_error(), &pin, uri));
    }
    if let (Some(link), Some((size, modified, _))) =
        (&context.copy_undo_link, context.copy_undo.and_then(|guard| guard.version))
    {
        // Never learn a replacement identity by looking up another name.
        // On any ambiguity leave the cell empty, prohibiting the next unlink.
        if let Ok(after) = super::stat_at(pin.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)
        {
            if after.local_identity == Some(required)
                && after.nlink == link.before.checked_sub(1)
                && after.size == Some(size)
                && after.mtime == Some(modified)
            {
                if let Some(changed) = after.ctime {
                    // The unlink already succeeded. Never let a reused observation
                    // authorize the next removal in a hardlink group.
                    link.after.set(changed).map_err(|_| VfsError::Published {
                        uri: uri.clone(),
                        source: io::Error::other("duplicate hardlink unlink observation"),
                    })?;
                }
            }
        }
    }
    observe(Step::Committed);
    Ok(())
}

fn purge_pin(parent: &File, name: &CStr) -> io::Result<File> {
    use rustix::fs::{Mode, OFlags, ResolveFlags};
    if matches!(name.to_bytes(), b"" | b"." | b"..") || name.to_bytes().contains(&b'/') {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(namespace::confined(
        parent,
        name,
        OFlags::PATH | OFlags::NOFOLLOW,
        Mode::empty(),
        ResolveFlags::NO_XDEV | ResolveFlags::NO_SYMLINKS,
    )?
    .into())
}

pub(crate) fn verify_purge_target(parent: &File, name: &CStr, expected: &File) -> io::Result<()> {
    let current = purge_pin(parent, name)?.metadata()?;
    let original = expected.metadata()?;
    if current.dev() != original.dev() || current.ino() != original.ino() {
        return Err(io::Error::from_raw_os_error(libc::ESTALE));
    }
    Ok(())
}

/// Only for explicitly approved recursive purges. Each level holds an open
/// directory until rmdir. Never cross a mount, including same-device binds.
/// An error may follow partial progress. Linux cannot compare-and-unlink.
/// # Errors
/// Refuses unverified roots, mount crossings, and deletion failures.
pub fn purge_directory(parent: &File, name: &std::ffi::CStr, selected: &File) -> io::Result<()> {
    use rustix::fs::{AtFlags, Dir, Mode, OFlags, unlinkat};
    use std::ffi::CString;

    struct Frame {
        name: CString,
        dir: File,
        rows: Dir,
    }
    impl Frame {
        fn new(name: &CStr, dir: File) -> io::Result<Self> {
            let rows = Dir::new(namespace::beneath(
                &dir,
                c".",
                OFlags::RDONLY | OFlags::DIRECTORY,
                Mode::empty(),
            )?)?;
            Ok(Self { name: name.to_owned(), dir, rows })
        }
    }

    verify_purge_target(parent, name, selected)?;
    let mut stack = vec![Frame::new(name, selected.try_clone()?)?];
    while let Some(frame) = stack.last_mut() {
        if let Some(row) = frame.rows.next() {
            let row = row?;
            let leaf = row.file_name();
            if matches!(leaf.to_bytes(), b"." | b"..") {
                continue;
            }
            let child = purge_pin(&frame.dir, leaf)?;
            if child.metadata()?.is_dir() {
                stack.push(Frame::new(leaf, child)?);
            } else {
                verify_purge_target(&frame.dir, leaf, &child)?;
                unlinkat(&frame.dir, leaf, AtFlags::empty())?;
            }
        } else {
            let completed = stack.pop().ok_or_else(|| io::Error::other("missing purge frame"))?;
            let base = stack.last().map_or(parent, |ancestor| &ancestor.dir);
            verify_purge_target(base, &completed.name, &completed.dir)?;
            unlinkat(base, completed.name.as_c_str(), AtFlags::REMOVEDIR)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};
    #[test]
    fn purge_admission_rejects_mounts_and_non_components() -> io::Result<()> {
        // Admission only. No deletion calls on the host filesystem.
        let root = File::open("/")?;
        assert_eq!(
            purge_pin(&root, c"proc").err().and_then(|e| e.raw_os_error()),
            Some(libc::EXDEV)
        );
        for name in [c".", c"..", c"", c"etc/passwd", c"/"] {
            assert!(
                matches!(purge_pin(&root, name), Err(e) if e.kind() == io::ErrorKind::InvalidInput),
                "accepted invalid purge component {name:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn purge_refuses_swapped_roots_and_never_descends_into_links() -> io::Result<()> {
        let work = tempfile::tempdir()?;
        let parent = File::open(work.path())?;
        let root = work.path().join("tree");
        let other = work.path().join("replacement");
        fs::create_dir_all(root.join("child"))?;
        fs::write(root.join("child/file"), b"remove")?;
        fs::create_dir(&other)?;
        fs::write(other.join("keep"), b"untouched")?;
        symlink(&other, root.join("child/link"))?;
        let selected = File::open(&root)?;
        fs::rename(&root, work.path().join("old"))?;
        fs::create_dir(&root)?;
        assert_eq!(
            purge_directory(&parent, c"tree", &selected).err().and_then(|e| e.raw_os_error()),
            Some(libc::ESTALE)
        );
        assert!(root.is_dir(), "replacement at {root:?} was removed");
        assert_eq!(fs::read(work.path().join("old/child/file"))?, b"remove");
        purge_directory(&parent, c"old", &selected)?;
        let removed = work.path().join("old");
        hics_fm_test_fs::assert_absent!(removed, "purge left the selected directory: {removed:?}");
        assert_eq!(fs::read(other.join("keep"))?, b"untouched");
        Ok(())
    }

    #[test]
    fn copy_undo_rechecks_after_authorization() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("item");
        fs::write(&path, b"copy")?;
        let uri = Uri::from_absolute_bytes(path.as_os_str().as_encoded_bytes())?;
        let stat = |path: &std::path::Path| {
            super::super::stat_at(
                libc::AT_FDCWD,
                path.as_os_str().as_encoded_bytes(),
                Follow::NoFollow,
                StatSync::Refresh,
            )
        };
        let parent = stat(root.path())?.local_identity.ok_or("no parent")?;
        let leaf = stat(&path)?;
        let expected = leaf.local_identity.ok_or("no child")?;
        let mut context = hics_fm_vfs::OpContext::new(hics_fm_core::DirGeneration(0));
        let guard = hics_fm_vfs::CopyUndoGuard::capture(parent, &leaf).ok_or("no version")?;
        context.copy_undo = Some(guard);
        let result = perform(
            &uri,
            expected,
            &context,
            false,
            File::open(root.path())?,
            |_| {},
            || fs::write(&path, b"changed").map_err(|e| VfsError::from_io(e, &uri)),
        );
        assert!(
            matches!(result, Err(VfsError::SourceChanged { .. })),
            "final name observation ignored a change after pinning"
        );
        assert_eq!(fs::read(path)?, b"changed", "late user edit lost");
        Ok(())
    }

    #[test]
    fn replacement_refused_and_link_removal_preserves_target()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("item");
        let old = root.path().join("original");
        let uri = Uri::from_absolute_bytes(path.as_os_str().as_encoded_bytes())?;
        let identity = || -> io::Result<LocalIdentity> {
            super::super::stat_at(
                libc::AT_FDCWD,
                uri.local_bytes(),
                Follow::NoFollow,
                StatSync::Refresh,
            )?
            .local_identity
            .ok_or_else(|| io::Error::other("missing local identity"))
        };
        fs::write(&path, b"original")?;
        let context = hics_fm_vfs::OpContext::new(hics_fm_core::DirGeneration(0));
        let first = identity()?;
        fs::rename(&path, &old)?;
        symlink(&old, &path)?;
        assert!(
            matches!(remove_checked(&uri, first, &context), Err(VfsError::SourceChanged { .. })),
            "replacement was not rejected by identity check at {path:?}"
        );
        let listing = LocalIdentity { birth: None, mount_id: None, ..identity()? };
        remove_checked(&uri, listing, &context)?;
        hics_fm_test_fs::assert_absent!(path, "removed link still present");
        assert_eq!(fs::read(old)?, b"original");
        fs::create_dir(&path)?;
        assert!(
            remove_checked(&uri, identity()?, &context).is_err(),
            "leaf removal accepted a directory at {path:?}"
        );
        assert!(path.is_dir(), "refused directory removed at {path:?}");
        Ok(())
    }
    #[test]
    fn immutable_requires_both_support_and_attribute() -> Result<(), Box<dyn std::error::Error>> {
        let flag = u64::try_from(libc::STATX_ATTR_IMMUTABLE)?;
        let uri = Uri::from_absolute_bytes(b"/example")?;
        assert!(
            matches!(preflight(flag, flag, &uri), Err(VfsError::Immutable { .. })),
            "supported flag ignored"
        );
        assert!(preflight(flag, 0, &uri).is_ok(), "unsupported flag");
        assert!(preflight(0, flag, &uri).is_ok(), "clear flag");
        Ok(())
    }
}
