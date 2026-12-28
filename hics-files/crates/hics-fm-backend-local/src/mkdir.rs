//! Descriptor-relative creation shared by mkdir and exclusive empty files.
use hics_fm_core::Uri;
use hics_fm_vfs::{OpContext, VfsError};
use std::os::fd::AsRawFd;

pub(crate) fn create(
    uri: Uri,
    mode: u32,
    context: OpContext,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), VfsError>> + Send + Sync>> {
    hics_fm_vfs::boxed_request(async move {
        dispatch(uri, mode, Creation::Directory(None), context).await.map(|_| ())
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
    hics_fm_vfs::boxed_request(async move {
        dispatch(uri.clone(), mode, Creation::Directory(Some(expected_parent)), context)
            .await?
            .ok_or_else(|| VfsError::Published {
                uri,
                source: std::io::Error::other("missing mkdir identity"),
            })
    })
}

type Identity = hics_fm_vfs::LocalIdentity;

#[derive(Clone, Copy)]
pub(crate) enum Creation {
    Directory(Option<Identity>),
    File(Identity),
}

impl Creation {
    pub(crate) fn expected(self) -> Option<Identity> {
        match self {
            Self::Directory(id) => id,
            Self::File(id) => Some(id),
        }
    }
}

pub(crate) async fn dispatch(
    uri: Uri,
    mode: u32,
    creation: Creation,
    context: OpContext,
) -> Result<Option<Identity>, VfsError> {
    context.check()?;
    if mode & !0o777 != 0 {
        return Err(VfsError::InvalidInput(
            match creation {
                Creation::Directory(_) => "mkdir mode must contain only rwx permission bits",
                Creation::File(_) => "file mode must contain only rwx permission bits",
            }
            .into(),
        ));
    }
    let target = uri.clone();
    let local = crate::blocking::run_mutation(context.child(), move |cx| {
        let (path, _) = crate::namespace::split_entry(&target)?;
        if crate::mounted_read::isolate(std::slice::from_ref(&target)) {
            return Ok(None);
        }
        let Some(parent) = crate::namespace::local_entry(path, libc::O_PATH | libc::O_DIRECTORY)
            .map_err(|error| VfsError::from_io(error, &target))?
        else {
            return Ok(None);
        };
        if crate::mounted_read::remote(&parent) {
            return Ok(None);
        }
        perform(target, parent, mode, creation, || cx.blocking_copy_step()).map(Some)
    })
    .await?;
    match local {
        Some(result) => Ok(result),
        None => crate::mounted_read::mkdir::request(uri, mode, creation, context).await,
    }
}

/// Same pinned parent and publication rules for local execution and the isolated worker.
pub(crate) fn perform(
    uri: Uri,
    parent: std::fs::File,
    mode: u32,
    creation: Creation,
    authorize: impl FnOnce() -> Result<(), VfsError>,
) -> Result<Option<Identity>, VfsError> {
    let (_, name) = crate::namespace::split(&uri)?;
    crate::name_policy::check(&parent, name.as_bytes(), &uri)?;
    let sync_parent = if let Some(expected_parent) = creation.expected() {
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
        Some(
            crate::namespace::opened(&parent, c".", libc::O_RDONLY | libc::O_DIRECTORY, 0)
                .map_err(|error| VfsError::from_io(error, &uri))?,
        )
    } else {
        None
    };
    authorize()?;
    if let Creation::File(_) = creation {
        let sync = sync_parent.ok_or_else(|| VfsError::DestinationChanged { uri: uri.clone() })?;
        return crate::create_file::publish(uri, &parent, &name, mode, &sync).map(Some);
    }
    // SAFETY: held directory fd and validated single-component C name; no replacement.
    crate::sys::mkdir_at(parent.as_raw_fd(), &name, mode)
        .map_err(|error| crate::name_policy::leaf_error(error, &parent, name.as_bytes(), &uri))?;
    let Some(sync_parent) = sync_parent else { return Ok(None) };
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
    finish().map(Some).map_err(|source| VfsError::Published { uri, source })
}
