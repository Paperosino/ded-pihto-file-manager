//! Descriptor-anchored single-entry observation and extended-ACL lookup.
use hics_fm_core::Uri;
use hics_fm_vfs::{AclSnapshot, Follow, OpContext, StatSync, StatxLike, VfsError};
#[cfg(test)]
use std::os::unix::ffi::OsStrExt;
use std::{ffi::CString, fs::File, future::Future, io, os::fd::AsRawFd, pin::Pin};

mod flight;

pub(crate) fn siblings(
    uris: &[Uri],
    sync: StatSync,
    concurrency: usize,
    mut context: OpContext,
) -> Option<hics_fm_vfs::StatGroup> {
    if concurrency == 0 || !(2..=1024).contains(&uris.len()) {
        return None;
    }
    let first = uris.first()?.local_bytes();
    let prefix = first.get(..=first.iter().rposition(|b| *b == b'/')?)?;
    if !uris.iter().all(|u| {
        u.local_bytes()
            .strip_prefix(prefix)
            .is_some_and(|n| !n.is_empty() && n != b"." && n != b".." && !n.contains(&b'/'))
    }) {
        return None;
    }
    let offset = prefix.len();
    let uris = uris.to_vec();
    let bound = std::time::Instant::now() + hics_fm_vfs::mounts::STAT_LIMIT;
    context.deadline = Some(context.deadline.map_or(bound, |d| d.min(bound)));
    Some(crate::blocking::run(context.child(), move || {
        context.blocking_copy_step()?;
        let first =
            uris.first().ok_or_else(|| VfsError::InvalidInput("empty sibling batch".into()))?;
        let prefix = first
            .local_bytes()
            .get(..offset)
            .ok_or_else(|| VfsError::InvalidInput("missing parent".into()))?;
        // Drop the separator unless this is the filesystem root. No temporary
        // CString for a leaf that the batch will never open individually.
        let parent = prefix.strip_suffix(b"/").filter(|p| !p.is_empty()).unwrap_or(prefix);
        let directory = crate::namespace::open(parent, first)?;
        let fd = directory.as_raw_fd();
        let mut batch = crate::sys::stat_batch::Batch::default();
        let mut out = Vec::with_capacity(uris.len());
        for group in uris.chunks(concurrency.min(crate::sys::stat_batch::WIDTH)) {
            context.blocking_copy_step()?;
            let names = group
                .iter()
                .map(|u| u.local_bytes().get(offset..))
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| VfsError::InvalidInput("missing sibling name".into()))?;
            let _timer = hics_fm_vfs::telemetry::StatBatchTimer::start(names.len());
            if let Some(rows) = batch.observe(fd, &names, sync, crate::sys::LAZY_MASK, &context) {
                for (u, row) in group.iter().zip(rows) {
                    out.push(row.map_err(|e| VfsError::from_io(e, u)));
                }
            } else {
                for (u, name) in group.iter().zip(names) {
                    context.blocking_copy_step()?;
                    out.push(
                        crate::sys::stat_at(fd, name, Follow::NoFollow, sync)
                            .map_err(|e| VfsError::from_io(e, u)),
                    );
                }
            }
        }
        context.check()?;
        Ok(out)
    }))
}

pub(crate) fn stat(
    uri: Uri,
    follow: Follow,
    sync: StatSync,
    context: OpContext,
) -> Pin<Box<dyn Future<Output = Result<StatxLike, VfsError>> + Send + Sync>> {
    Box::pin(async move {
        context.check()?;
        let mut context = context;
        let limit = std::time::Instant::now() + hics_fm_vfs::mounts::STAT_LIMIT;
        context.deadline = Some(context.deadline.map_or(limit, |d| d.min(limit)));
        let work = || {
            let target = uri.clone();
            crate::blocking::run(context.child(), move || {
                observe(&target, follow, sync).map_err(|error| VfsError::from_io(error, &target))
            })
        };
        if sync == StatSync::Cached {
            flight::lookup(&uri, follow, &context, work).await
        } else {
            work().await
        }
    })
}

/// The extended access ACL of one entry, read by the properties panel (REQ-META-118).
pub(crate) fn access_acl(
    uri: Uri,
    context: OpContext,
) -> Pin<Box<dyn Future<Output = Result<AclSnapshot, VfsError>> + Send + Sync>> {
    crate::blocking::run(context.clone(), move || read_acl(&uri, &context))
}

/// One named entry, addressed through its parent directory's descriptor.
///
/// The parent is pinned once. The name can still be replaced, so each
/// observation must take its metadata from the descriptor it acquired.
pub(crate) struct EntryPath {
    parent: File,
    name: CString,
}

impl EntryPath {
    pub(crate) fn new(path: &[u8]) -> io::Result<Self> {
        let split = path
            .iter()
            .rposition(|byte| *byte == b'/')
            .ok_or_else(|| io::Error::other("stat requires an absolute path"))?;
        let (parent, tail) = path.split_at_checked(split).ok_or(io::ErrorKind::InvalidInput)?;
        let name = tail.strip_prefix(b"/").ok_or(io::ErrorKind::InvalidInput)?;
        let (parent, name) = if name.is_empty() {
            (path, b".".as_slice())
        } else {
            (if split == 0 { b"/".as_slice() } else { parent }, name)
        };
        // O_PATH needs search permission, not read permission on the parent directory.
        let parent = crate::namespace::entry(parent, libc::O_PATH | libc::O_DIRECTORY)?;
        let name = CString::new(name).map_err(io::Error::other)?;
        Ok(Self { parent, name })
    }

    /// Open the entry itself, without following a final symbolic link.
    ///
    /// REQ-META-037: the observation is about the link, not its target, so `O_NOFOLLOW` is
    /// not an optimisation — an opened *target* would report the target's mode, size and
    /// xattrs under the link's name. `O_PATH` avoids needing read permission.
    pub(crate) fn open_entry(&self) -> io::Result<File> {
        crate::sys::open_at(
            Some(&self.parent),
            &self.name,
            libc::O_PATH | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            0,
        )
        .map(File::from)
    }

    /// Open the entry for an attribute read, which needs a real descriptor.
    ///
    /// `fgetxattr` rejects an `O_PATH` descriptor with `EBADF`, so the ACL lookup opens a
    /// readable descriptor instead. `O_NOFOLLOW` still refuses to open a symlink (the kernel
    /// answers `ELOOP`), which is the right refusal: the ACL of a link is not the ACL of its
    /// target, and the caller reports "no ACL stored" for it rather than the target's.
    fn open_entry_readable(&self) -> io::Result<File> {
        crate::sys::open_at(
            Some(&self.parent),
            &self.name,
            libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK,
            0,
        )
        .map(File::from)
    }

    /// A descriptor for a metadata change: not following, not blocking, not leaking.
    ///
    /// `O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC`, and each flag answers a measured
    /// fact rather than a preference:
    ///
    /// * `O_PATH` is **not** enough: `fchmod` rejects an `O_PATH` descriptor with `EBADF`
    ///   (kernel 6.x, see `permission_edit::tests::an_o_path_descriptor_cannot_be_chmoded`),
    ///   so the descriptor has to be a real file description;
    /// * a real `O_RDONLY` open of a FIFO with no writer blocks forever, `O_NONBLOCK` fails
    ///   at once with `ENXIO` instead;
    /// * `O_NOFOLLOW` makes a symbolic link `ELOOP` here rather than opening its target,
    ///   which is what REQ-META-046/047 require.
    pub(crate) fn open_held(&self) -> io::Result<File> {
        crate::sys::open_at(
            Some(&self.parent),
            &self.name,
            libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC,
            0,
        )
        .map(File::from)
    }

    /// The `statx` view of the entry the descriptor pin is about.
    pub(crate) fn observe(&self, follow: Follow, sync: StatSync) -> io::Result<StatxLike> {
        let entry = match follow {
            Follow::NoFollow => self.open_entry()?,
            // Explicit navigation may follow absolute links or links to siblings.
            // Never hand the original name back to statx for a second resolution.
            Follow::Follow => {
                use rustix::fs::{Mode, OFlags, ResolveFlags, openat2};
                File::from(crate::namespace::retry_resolution(|| {
                    openat2(
                        &self.parent,
                        self.name.as_c_str(),
                        OFlags::PATH | OFlags::CLOEXEC,
                        Mode::empty(),
                        ResolveFlags::NO_MAGICLINKS,
                    )
                })?)
            },
            _ => return Err(io::ErrorKind::Unsupported.into()),
        };
        super::sys::stat_at(entry.as_raw_fd(), b"", Follow::NoFollow, sync)
    }
}

fn observe(uri: &Uri, follow: Follow, sync: StatSync) -> io::Result<StatxLike> {
    EntryPath::new(uri.local_bytes())?.observe(follow, sync)
}

fn read_acl(uri: &Uri, context: &OpContext) -> Result<AclSnapshot, VfsError> {
    let io_error = |error: io::Error| VfsError::from_io(error, uri);
    let path = EntryPath::new(uri.local_bytes()).map_err(io_error)?;
    let entry = match path.open_entry_readable() {
        Ok(entry) => entry,
        // A symbolic link cannot be opened without following it. Its own xattrs are empty
        // on virtually every filesystem, and the caller shows the plain mode.
        Err(error) if error.raw_os_error() == Some(libc::ELOOP) => {
            let observed = path.observe(Follow::NoFollow, StatSync::Cached).map_err(io_error)?;
            return Ok(AclSnapshot::mirrors_mode(observed.mode.unwrap_or_default()));
        },
        // O_RDONLY needs read permission a filesystem may deny while still allowing the
        // listing. Falling back to the descriptor-less observation keeps the row correct
        // instead of turning a permission rule into "no ACL" or into an error.
        Err(error)
            if matches!(error.kind(), std::io::ErrorKind::PermissionDenied)
                || error.raw_os_error() == Some(libc::EACCES) =>
        {
            let observed = path.observe(Follow::NoFollow, StatSync::Cached).map_err(io_error)?;
            return Ok(AclSnapshot::mirrors_mode(observed.mode.unwrap_or_default()));
        },
        Err(error) => return Err(io_error(error)),
    };
    match crate::acl::access_acl(&entry, context)? {
        Some(snapshot) => Ok(snapshot),
        // The mount stores no ACLs. "We did not look" is reported as the mode projection
        // with the marker off, so a caller can still show the permissions it knows.
        None => {
            let observed =
                super::sys::stat_at(entry.as_raw_fd(), b"", Follow::NoFollow, StatSync::Cached)
                    .map_err(io_error)?;
            let mode = observed.mode.unwrap_or_default();
            Ok(AclSnapshot::mirrors_mode(mode))
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocking::SLOTS as STAT_SLOTS;
    use hics_fm_core::DirGeneration;

    // Other runtimes share the real semaphore. A paused clock can expire
    // immediately while their blocking workers are still returning permits.
    #[tokio::test]
    async fn admission_wait_is_cancellable_without_starting_a_worker()
    -> Result<(), Box<dyn std::error::Error>> {
        let held = STAT_SLOTS.clone().acquire_many_owned(8).await?;
        let uri = Uri::from_absolute_bytes(b"/")?;
        let context = OpContext::new(DirGeneration(1));
        let mut pending = stat(uri.clone(), Follow::NoFollow, StatSync::Cached, context.clone());
        std::future::poll_fn(|cx| {
            assert!(
                pending.as_mut().poll(cx).is_pending(),
                "saturated worker admission must leave query pending"
            );
            std::task::Poll::Ready(())
        })
        .await;
        context.cancellation.cancel();
        assert!(
            matches!(pending.await, Err(VfsError::Cancelled)),
            "cancel queued metadata request before worker starts"
        );
        let independent = OpContext::new(DirGeneration(2));
        let mut dropped = stat(uri, Follow::NoFollow, StatSync::Cached, independent.clone());
        std::future::poll_fn(|cx| {
            assert!(
                dropped.as_mut().poll(cx).is_pending(),
                "second request must still be waiting for admission"
            );
            std::task::Poll::Ready(())
        })
        .await;
        drop(dropped);
        assert!(
            !independent.cancellation.is_cancelled(),
            "dropping the first future must preserve independent cancellation scope"
        );
        drop(held);
        // Other tests legitimately acquire this shared pool after `held` is released.
        // Reacquiring its full capacity proves our cancelled/dropped requests leaked no permit.
        let recovered = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            STAT_SLOTS.clone().acquire_many_owned(8),
        )
        .await??;
        drop(recovered);
        Ok(())
    }
}
