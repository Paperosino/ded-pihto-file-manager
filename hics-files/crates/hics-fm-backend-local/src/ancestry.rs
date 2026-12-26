//! Bounded descriptor-relative destination ancestry observation; never a namespace lease.
use hics_fm_core::Uri;
use hics_fm_vfs::{EntryKind, Follow, LocalIdentity, OpContext, StatSync, VfsError};
use std::{collections::HashSet, fs::File, os::fd::AsRawFd};

fn key(id: LocalIdentity) -> (u32, u32, u64) {
    (id.device_major, id.device_minor, id.inode)
}
fn identity(file: &File, uri: &Uri) -> Result<LocalIdentity, VfsError> {
    let metadata = crate::sys::stat_at(file.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)
        .map_err(|e| VfsError::from_io(e, uri))?;
    if metadata.kind != EntryKind::Directory {
        return Err(VfsError::DestinationChanged { uri: uri.clone() });
    }
    metadata
        .local_identity
        .ok_or_else(|| VfsError::InvalidInput("directory identity unavailable".into()))
}
pub(crate) fn check(
    directory: Uri,
    expected: LocalIdentity,
    sources: Vec<LocalIdentity>,
    context: OpContext,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), VfsError>> + Send + Sync>> {
    let worker_context = context.clone();
    crate::blocking::run(context, move || {
        if sources.is_empty() || sources.len() > 1_000_000 {
            return Err(VfsError::InvalidInput("invalid source ancestry budget".into()));
        }
        let forbidden: HashSet<_> = sources.into_iter().map(key).collect();
        worker_context.blocking_copy_step()?;
        let current = crate::namespace::open(directory.local_bytes(), &directory)?;
        let initial = identity(&current, &directory)?;
        if !expected.matches_observation(initial) {
            return Err(VfsError::DestinationChanged { uri: directory });
        }
        walk(current, &directory, &forbidden, &worker_context)?;
        // Revalidate the caller's path before returning an observation.
        let reopened = crate::namespace::open(directory.local_bytes(), &directory)?;
        if !expected.matches_observation(identity(&reopened, &directory)?) {
            return Err(VfsError::DestinationChanged { uri: directory });
        }
        Ok(())
    })
}

pub(crate) fn guard_move(
    destination: &File,
    directory: &Uri,
    source: LocalIdentity,
    context: &OpContext,
) -> Result<(), VfsError> {
    let current = destination.try_clone().map_err(|e| VfsError::from_io(e, directory))?;
    walk(current, directory, &HashSet::from([key(source)]), context)
}

fn walk(
    mut current: File,
    directory: &Uri,
    forbidden: &HashSet<(u32, u32, u64)>,
    worker_context: &OpContext,
) -> Result<(), VfsError> {
    let mut seen = HashSet::new();
    for _ in 0..=10_000 {
        worker_context.blocking_copy_step()?;
        let id = identity(&current, directory)?;
        // Ignore mount/birth here conservatively: aliases of one inode are unsafe too.
        if forbidden.contains(&key(id)) {
            return Err(VfsError::DestinationInsideSource { uri: directory.clone() });
        }
        let location = (key(id), id.mount_id);
        if !seen.insert(location) {
            return Err(VfsError::InvalidInput("destination ancestry cycle".into()));
        }
        // A parent walk deliberately ascends. BENEATH would reject "..".
        // No user component is accepted here, and no link may be followed.
        let parent = crate::namespace::retry_resolution(|| {
            rustix::fs::openat2(
                &current,
                c"..",
                rustix::fs::OFlags::PATH
                    | rustix::fs::OFlags::DIRECTORY
                    | rustix::fs::OFlags::NOFOLLOW
                    | rustix::fs::OFlags::CLOEXEC,
                rustix::fs::Mode::empty(),
                rustix::fs::ResolveFlags::NO_MAGICLINKS | rustix::fs::ResolveFlags::NO_SYMLINKS,
            )
        })
        .map(std::fs::File::from)
        .map_err(std::io::Error::from)
        .map_err(|e| VfsError::from_io(e, directory))?;
        let parent_id = identity(&parent, directory)?;
        if location == (key(parent_id), parent_id.mount_id) {
            return Ok(());
        }
        current = parent;
    }
    Err(VfsError::InvalidInput("destination ancestry depth budget exceeded".into()))
}
