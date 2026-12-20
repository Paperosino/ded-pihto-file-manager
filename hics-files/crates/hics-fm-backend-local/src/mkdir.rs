//! Descriptor-relative single-directory creation; no recursive parents or overwrite.
use hics_fm_core::Uri;
use hics_fm_vfs::{OpContext, VfsError};
use std::os::fd::AsRawFd;

pub(crate) fn create(
    uri: Uri,
    mode: u32,
    context: OpContext,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), VfsError>> + Send + Sync>> {
    crate::blocking::run_mutation(context, move |context| {
        if mode & !0o777 != 0 {
            return Err(VfsError::InvalidInput(
                "mkdir mode must contain only rwx permission bits".into(),
            ));
        }
        let (parent, name) = crate::namespace::split(&uri)?;
        let parent = crate::namespace::open(parent, &uri)?;
        crate::name_policy::check(&parent, name.as_bytes(), &uri)?;
        context.check()?;
        // SAFETY: parent owns a live directory FD; name is a validated single
        // NUL-terminated component. mkdirat neither follows nor replaces a leaf symlink.
        let result = crate::sys::mkdir_at(parent.as_raw_fd(), &name, mode);
        if result.is_ok() {
            Ok(())
        } else {
            Err(VfsError::from_io(std::io::Error::last_os_error(), &uri))
        }
    })
}

/// Parent precondition and strict durability for recursive-copy directory creation.
pub(crate) fn create_checked(
    uri: Uri,
    mode: u32,
    expected_parent: hics_fm_vfs::LocalIdentity,
    context: OpContext,
) -> std::pin::Pin<
    Box<
        dyn std::future::Future<Output = Result<hics_fm_vfs::LocalIdentity, VfsError>>
            + Send
            + Sync,
    >,
> {
    crate::blocking::run_mutation(context, move |context| {
        if mode & !0o777 != 0 {
            return Err(VfsError::InvalidInput(
                "mkdir mode must contain only rwx permission bits".into(),
            ));
        }
        let (path, name) = crate::namespace::split(&uri)?;
        let parent = crate::namespace::open(path, &uri)?;
        crate::name_policy::check(&parent, name.as_bytes(), &uri)?;
        let actual = crate::sys::stat_at(
            parent.as_raw_fd(),
            b"",
            hics_fm_vfs::Follow::NoFollow,
            hics_fm_vfs::StatSync::Refresh,
        )
        .map_err(|error| VfsError::from_io(error, &uri))?;
        if actual.kind != hics_fm_vfs::EntryKind::Directory
            || !actual.local_identity.is_some_and(|id| expected_parent.matches_observation(id))
        {
            return Err(VfsError::DestinationChanged { uri });
        }
        let sync_parent =
            crate::namespace::opened(&parent, c".", libc::O_RDONLY | libc::O_DIRECTORY, 0)
                .map_err(|error| VfsError::from_io(error, &uri))?;
        context.blocking_copy_step()?;
        // SAFETY: held directory fd and validated single-component C name; no replacement.
        crate::sys::mkdir_at(parent.as_raw_fd(), &name, mode)
            .map_err(|error| VfsError::from_io(error, &uri))?;
        // Publication has happened. Never reinterpret any later failure as no mutation.
        let finish = || -> std::io::Result<hics_fm_vfs::LocalIdentity> {
            let child = crate::namespace::opened(
                &parent,
                &name,
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW,
                0,
            )?;
            let observed = crate::sys::stat_at(
                child.as_raw_fd(),
                b"",
                hics_fm_vfs::Follow::NoFollow,
                hics_fm_vfs::StatSync::Refresh,
            )?;
            if observed.kind != hics_fm_vfs::EntryKind::Directory {
                return Err(std::io::Error::other("created directory type changed"));
            }
            let identity = observed
                .local_identity
                .ok_or_else(|| std::io::Error::other("created directory identity unavailable"))?;
            child.sync_all()?;
            sync_parent.sync_all()?;
            Ok(identity)
        };
        finish().map_err(|source| VfsError::Published { uri, source })
    })
}
