//! Checked no-clobber regular-file hard links for copied inode groups.
use hics_fm_core::Uri;
use hics_fm_vfs::{EntryKind, Follow, LocalIdentity, OpContext, StatSync, VfsError};
use std::os::fd::AsRawFd;

pub(crate) fn create(
    from: Uri,
    to: Uri,
    expected_source: LocalIdentity,
    expected_parent: LocalIdentity,
    context: OpContext,
) -> std::pin::Pin<
    Box<dyn std::future::Future<Output = Result<LocalIdentity, VfsError>> + Send + Sync>,
> {
    hics_fm_vfs::boxed_request(async move {
        use crate::mounted_read::links::{self, Plan, Receipt};
        let plan = Plan::Hard(expected_source, expected_parent);
        match links::dispatch(from, to.clone(), plan, context).await? {
            Receipt::Hard(identity) => Ok(identity),
            _ => Err(links::unknown(&to)),
        }
    })
}
#[cfg(test)]
fn create_inner(
    from: Uri,
    to: Uri,
    expected_source: LocalIdentity,
    expected_parent: LocalIdentity,
    context: &OpContext,
    before_link: impl FnOnce() -> Result<(), VfsError>,
) -> Result<LocalIdentity, VfsError> {
    let parents = crate::mounted_read::links::Parents::open(&from, &to)?;
    perform(from, to, expected_source, expected_parent, context, parents, before_link)
}
pub(crate) fn perform(
    from: Uri,
    to: Uri,
    expected_source: LocalIdentity,
    expected_parent: LocalIdentity,
    context: &OpContext,
    parents: crate::mounted_read::links::Parents,
    before_link: impl FnOnce() -> Result<(), VfsError>,
) -> Result<LocalIdentity, VfsError> {
    context.blocking_copy_step()?;
    let (_, source_name) = crate::namespace::split(&from)?;
    let (_, target_name) = crate::namespace::split(&to)?;
    let source_parent = &parents.source;
    let pinned =
        crate::namespace::opened(source_parent, &source_name, libc::O_PATH | libc::O_NOFOLLOW, 0)
            .map_err(|error| VfsError::from_io(error, &from))?;
    let metadata =
        crate::sys::stat_at(pinned.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)
            .map_err(|error| VfsError::from_io(error, &from))?;
    if metadata.kind != EntryKind::File {
        return Err(VfsError::Unsupported {
            op: "hard link requires a regular file",
            scheme: "file",
        });
    }
    let observed = metadata
        .local_identity
        .filter(|id| expected_source.matches_observation(*id))
        .ok_or_else(|| VfsError::SourceChanged { uri: from.clone() })?;
    crate::sys::removal::preflight(metadata.attributes, metadata.attributes_mask, &from)?;
    let descriptor =
        crate::namespace::ProcPin::new(&pinned).map_err(|error| VfsError::from_io(error, &from))?;
    let sync_source = descriptor.reader().map_err(|error| VfsError::from_io(error, &from))?;
    let target = &parents.target;
    let actual = crate::sys::stat_at(target.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)
        .map_err(|error| VfsError::from_io(error, &to))?;
    if actual.kind != EntryKind::Directory
        || !actual.local_identity.is_some_and(|id| expected_parent.matches_observation(id))
    {
        return Err(VfsError::DestinationChanged { uri: to });
    }
    // Compare fresh observations, not the potentially weaker identities from the listing.
    // linkat remains authoritative when unique mount IDs are unavailable.
    if actual.local_identity.is_some_and(|parent| !same_link_volume(observed, parent)) {
        return Err(VfsError::from_io(std::io::Error::from_raw_os_error(libc::EXDEV), &to));
    }
    let sync_parent = crate::namespace::opened(target, c".", libc::O_RDONLY | libc::O_DIRECTORY, 0)
        .map_err(|error| VfsError::from_io(error, &to))?;
    context.blocking_copy_step()?;
    parents.authorize()?;
    let current = crate::sys::stat_at(
        source_parent.as_raw_fd(),
        source_name.as_bytes(),
        Follow::NoFollow,
        StatSync::Refresh,
    )
    .map_err(|error| VfsError::from_io(error, &from))?;
    if current.kind != EntryKind::File
        || !current.local_identity.is_some_and(|id| observed.matches_observation(id))
    {
        return Err(VfsError::SourceChanged { uri: from });
    }
    before_link()?;
    context.blocking_copy_step()?;
    // A rename during admission must not silently publish in a detached
    // destination. Always mutate through the original descriptor.
    let live_parent = parents.reopen(&to)?;
    let live =
        crate::sys::stat_at(live_parent.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)
            .map_err(|error| VfsError::from_io(error, &to))?;
    if live.local_identity != actual.local_identity {
        return Err(VfsError::DestinationChanged { uri: to });
    }
    context.check()?;
    // A pause can outlive the version observed above. Do not refresh the
    // stored publication from a new path or from a post-link ctime alone.
    let before = context.copy_publications.as_ref().and_then(|_| {
        crate::sys::stat_at(pinned.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh).ok()
    });
    // Use the descriptor itself when the kernel permits an empty source name.
    // Unprivileged callers on older kernels need the numeric procfs alias.
    // Never retry conflicts, access failures or an uncertain publication.
    use rustix::fs::{AtFlags, linkat};
    use rustix::io::Errno;
    match linkat(&pinned, c"", target, target_name.as_c_str(), AtFlags::EMPTY_PATH) {
        Err(Errno::NOENT | Errno::INVAL | Errno::OPNOTSUPP) => {
            descriptor.publish(target, &target_name)
        },
        result => result.map_err(std::io::Error::from),
    }
    .map_err(|error| VfsError::from_io(error, &to))?;
    // No cancellation checks after publication: a committed new name is not a rollback.
    let finish = || -> std::io::Result<LocalIdentity> {
        sync_source.sync_all()?;
        sync_parent.sync_all()?;
        let actual = crate::sys::stat_at(
            target.as_raw_fd(),
            target_name.as_bytes(),
            Follow::NoFollow,
            StatSync::Refresh,
        )?;
        let identity = actual
            .local_identity
            .ok_or_else(|| std::io::Error::other("hard link target identity unavailable"))?;
        if actual.kind != EntryKind::File || !observed.matches_observation(identity) {
            return Err(std::io::Error::other(
                "hard link target identity changed after publication",
            ));
        }
        if let (Some(rows), Some(before)) = (&context.copy_publications, &before) {
            if let Ok(after) =
                crate::sys::stat_at(pinned.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)
            {
                if after.local_identity == actual.local_identity
                    && after.ctime == actual.ctime
                    && after.mtime == actual.mtime
                    && after.size == actual.size
                    && after.nlink == actual.nlink
                {
                    rows.record_link(&from, &to, expected_parent, before, &after);
                }
            }
        }
        Ok(identity)
    };
    finish().map_err(|source| VfsError::Published { uri: to, source })
}

/// Reject known cross-device and cross-mount pairs. The kernel still decides at linkat.
pub fn same_link_volume(source: LocalIdentity, parent: LocalIdentity) -> bool {
    (source.device_major, source.device_minor) == (parent.device_major, parent.device_minor)
        && source.mount_id.zip(parent.mount_id).is_none_or(|(a, b)| a == b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_vfs::VfsBackend;
    use std::os::unix::ffi::OsStrExt;
    #[tokio::test]
    async fn pinned_inode_is_linked_when_source_path_is_replaced_after_final_check()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        let retained = root.path().join("retained");
        std::fs::write(&source, b"selected")?;
        let from = Uri::from_absolute_bytes(source.as_os_str().as_bytes())?;
        let to = Uri::from_absolute_bytes(target.as_os_str().as_bytes())?;
        let parent = Uri::from_absolute_bytes(root.path().as_os_str().as_bytes())?;
        let context = OpContext::new(hics_fm_core::DirGeneration(1));
        let expected_source = crate::LocalBackend
            .stat(&from, Follow::NoFollow, StatSync::Refresh, context.child())
            .await?
            .local_identity
            .ok_or("source")?;
        let expected_parent = crate::LocalBackend
            .stat(&parent, Follow::NoFollow, StatSync::Refresh, context.child())
            .await?
            .local_identity
            .ok_or("parent")?;
        let source_copy = source.clone();
        let retained_copy = retained.clone();
        tokio::task::spawn_blocking(move || {
            create_inner(from.clone(), to, expected_source, expected_parent, &context, || {
                std::fs::rename(&source_copy, &retained_copy)
                    .map_err(|e| VfsError::from_io(e, &from))?;
                std::fs::write(&source_copy, b"replacement victim")
                    .map_err(|e| VfsError::from_io(e, &from))?;
                Ok(())
            })
        })
        .await??;
        use std::os::unix::fs::MetadataExt;
        assert_eq!(std::fs::read(&target)?, b"selected");
        assert_eq!(std::fs::read(&source)?, b"replacement victim");
        assert_eq!(std::fs::metadata(&target)?.ino(), std::fs::metadata(&retained)?.ino());
        assert_ne!(std::fs::metadata(&target)?.ino(), std::fs::metadata(&source)?.ino());
        Ok(())
    }

    #[test]
    fn copy_undo_link_does_not_adopt_an_edit_during_admission()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let source = root.path().join("first");
        let target = root.path().join("second");
        std::fs::write(&source, b"copy")?;
        let from = Uri::from_absolute_bytes(source.as_os_str().as_bytes())?;
        let to = Uri::from_absolute_bytes(target.as_os_str().as_bytes())?;
        let stat = |path: &std::path::Path| {
            crate::sys::stat_at(
                libc::AT_FDCWD,
                path.as_os_str().as_bytes(),
                Follow::NoFollow,
                StatSync::Refresh,
            )
        };
        let parent = stat(root.path())?.local_identity.ok_or("no parent")?;
        let first = stat(&source)?;
        let identity = first.local_identity.ok_or("no file")?;
        let mut job = OpContext::new(hics_fm_core::DirGeneration(1));
        let rows = std::sync::Arc::new(hics_fm_vfs::CopyPublications::default());
        rows.record(&from, parent, &first);
        job.copy_publications = Some(rows.clone());
        create_inner(from.clone(), to.clone(), identity, parent, &job, || {
            std::fs::write(&source, b"edited").map_err(|e| VfsError::from_io(e, &from))
        })?;
        let guard = rows.guard(&from, identity).ok_or("lost first observation")?;
        assert!(guard.matches(&first), "link creation replaced the recorded version");
        assert!(!guard.matches(&stat(&source)?), "late edit inherited Undo authority");
        assert!(rows.guard(&to, identity).is_none(), "unverified second name authorized Undo");
        assert_eq!(std::fs::read(target)?, b"edited", "link bytes changed");
        Ok(())
    }

    #[test]
    fn rechecks_target_parent_and_refuses_dangling_link() -> crate::tests::protected::Test {
        use crate::tests::protected::{fixture, id, uri};
        use std::{fs, os::unix::fs::symlink};
        fixture(false, |path, from, identity, cx| {
            let dir = path.with_file_name("dir");
            let saved = path.with_file_name("saved");
            let target = dir.join("child");
            fs::create_dir(&dir)?;
            let parent = id(&dir)?;
            let changed = create_inner(from.clone(), uri(&target)?, identity, parent, cx, || {
                fs::rename(&dir, &saved)
                    .and_then(|()| fs::create_dir(&dir))
                    .map_err(|e| VfsError::from_io(e, from))
            });
            assert!(
                matches!(changed, Err(VfsError::DestinationChanged { .. })),
                "stale parent accepted: {changed:?}"
            );
            hics_fm_test_fs::assert_absent!(saved.join("child"), "published under detached parent");
            hics_fm_test_fs::assert_absent!(target, "published under replacement parent");
            symlink("missing", &target)?;
            let collision =
                create_inner(from.clone(), uri(&target)?, identity, id(&dir)?, cx, || Ok(()));
            assert!(collision.is_err(), "published over a dangling symlink");
            assert_eq!(fs::read_link(&target)?, std::path::Path::new("missing"));
            hics_fm_test_fs::assert_absent!(dir.join("missing"), "followed destination link");
            Ok(())
        })
    }

    #[test]
    fn protected_link() -> crate::tests::protected::Test {
        use crate::tests::protected::{fixture, id, refused, uri};
        fixture(false, |path, from, identity, cx| {
            let dest = path.with_file_name("new");
            let to = uri(&dest)?;
            let parent = id(path.parent().ok_or("missing parent")?)?;
            refused(path, || {
                create_inner(from.clone(), to.clone(), identity, parent, cx, || Ok(()))
            })?;
            assert_eq!(
                std::fs::symlink_metadata(dest).err().map(|e| e.kind()),
                Some(std::io::ErrorKind::NotFound)
            );
            Ok(())
        })
    }

    #[test]
    fn rejects_directory_before_link() -> crate::tests::protected::Test {
        use crate::tests::protected::{fixture, id, uri};
        fixture(true, |path, from, identity, cx| {
            let dest = path.with_file_name("new");
            let parent = id(path.parent().ok_or("missing parent")?)?;
            let result = create_inner(from.clone(), uri(&dest)?, identity, parent, cx, || {
                Err(VfsError::Cancelled)
            });
            assert!(
                matches!(result, Err(VfsError::Unsupported { .. })),
                "directories cannot be hardlinked"
            );
            assert_eq!(
                std::fs::symlink_metadata(dest).err().map(|e| e.kind()),
                Some(std::io::ErrorKind::NotFound)
            );
            Ok(())
        })
    }

    #[test]
    fn rejects_other_volume_before_link() -> crate::tests::protected::Test {
        use crate::tests::protected::{fixture, id, uri};
        fixture(false, |path, from, identity, cx| {
            let Some(volume) = hics_fm_test_fs::verified_second_filesystem(
                path,
                "rejects_other_volume_before_link",
            )?
            else {
                return Ok(());
            };
            let root = tempfile::tempdir_in(volume)?;
            let dest = root.path().join("new");
            let result =
                create_inner(from.clone(), uri(&dest)?, identity, id(root.path())?, cx, || {
                    Err(VfsError::Cancelled)
                });
            assert!(
                matches!(result,Err(VfsError::Io{source,..}) if source.raw_os_error()==Some(libc::EXDEV)),
                "cross-volume link must report EXDEV"
            );
            assert_eq!(std::fs::read_dir(root.path())?.count(), 0);
            Ok(())
        })
    }
}
