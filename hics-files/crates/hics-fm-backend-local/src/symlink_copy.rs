//! Bounded literal link copy via pinned O_PATH source and checked destination parent.
use hics_fm_core::Uri;
use hics_fm_vfs::{
    CopyFileOptions, EntryKind, Follow, OpContext, StatSync, StatxLike, SymlinkCopyOptions,
    SymlinkCopyReceipt, VfsError,
};
use std::{ffi::CString, fs::File, io, os::fd::AsRawFd};
const MAX_LINK: usize = 64 * 1024;
fn observed(file: &File, uri: &Uri) -> Result<StatxLike, VfsError> {
    crate::sys::stat_at(file.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)
        .map_err(|e| VfsError::from_io(e, uri))
}
fn check_source(meta: &StatxLike, options: SymlinkCopyOptions, uri: &Uri) -> Result<(), VfsError> {
    // The comparison is delegated to `matches_observation` so that an expectation captured
    // from a listing row (no birth time, no mount id under REQ-META-036) still authorizes
    // the pinned inode once a lazy observation strengthens those fields. Comparing the
    // full identity for equality instead rejected every fresh observation of the right
    // link, and the caller reported the correct copy as `SourceChanged`.
    if meta.kind != EntryKind::Symlink
        || !meta.local_identity.is_some_and(|id| options.expected_source.matches_observation(id))
        || options.source_ctime.is_some_and(|t| meta.ctime != Some(t))
    {
        return Err(VfsError::SourceChanged { uri: uri.clone() });
    }
    Ok(())
}
fn read_link(file: &File, uri: &Uri, context: &OpContext) -> Result<Vec<u8>, VfsError> {
    read_link_limited(file, uri, context, MAX_LINK)
}
fn read_link_limited(
    file: &File,
    uri: &Uri,
    context: &OpContext,
    limit: usize,
) -> Result<Vec<u8>, VfsError> {
    if limit == 0 || limit > MAX_LINK {
        return Err(VfsError::InvalidInput("invalid link-read budget".into()));
    }
    let mut bytes = vec![0_u8; limit + 1];
    loop {
        context.check()?;
        // SAFETY: retained symlink fd and a writable bounded buffer; empty path uses this inode.
        let size = crate::sys::copy_io::read_link(file, &mut bytes);
        if size < 0 {
            let error = io::Error::last_os_error();
            if error.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(VfsError::from_io(error, uri));
        }
        let size = usize::try_from(size).map_err(|e| VfsError::InvalidInput(e.to_string()))?;
        if size == 0 || size > limit {
            return Err(VfsError::InvalidInput(
                "symlink text is empty or exceeds 64 KiB budget".into(),
            ));
        }
        bytes.truncate(size);
        return Ok(bytes);
    }
}
pub(crate) fn copy(
    from: Uri,
    to: Uri,
    options: SymlinkCopyOptions,
    context: OpContext,
) -> std::pin::Pin<
    Box<dyn std::future::Future<Output = Result<SymlinkCopyReceipt, VfsError>> + Send + Sync>,
> {
    hics_fm_vfs::boxed_request(async move {
        use crate::mounted_read::links::{self, Plan, Receipt};
        let plan = Plan::Soft(options);
        match links::dispatch(from, to.clone(), plan, context).await? {
            Receipt::Soft(receipt) => Ok(receipt),
            _ => Err(links::unknown(&to)),
        }
    })
}
#[cfg(test)]
fn copy_inner(
    from: Uri,
    to: Uri,
    options: SymlinkCopyOptions,
    context: &OpContext,
    before_create: impl FnOnce() -> Result<(), VfsError>,
) -> Result<SymlinkCopyReceipt, VfsError> {
    let parents = crate::mounted_read::links::Parents::open(&from, &to)?;
    perform(from, to, options, context, parents, before_create)
}
pub(crate) fn perform(
    from: Uri,
    to: Uri,
    options: SymlinkCopyOptions,
    context: &OpContext,
    parents: crate::mounted_read::links::Parents,
    before_create: impl FnOnce() -> Result<(), VfsError>,
) -> Result<SymlinkCopyReceipt, VfsError> {
    options.validate()?;
    context.blocking_copy_step()?;
    let (_, source_name) = crate::namespace::split(&from)?;
    let (_, target_name) = crate::namespace::split(&to)?;
    let source_parent = &parents.source;
    let source =
        crate::namespace::opened(source_parent, &source_name, libc::O_PATH | libc::O_NOFOLLOW, 0)
            .map_err(|e| VfsError::from_io(e, &from))?;
    check_source(&observed(&source, &from)?, options, &from)?;
    let bytes = read_link(&source, &from, context)?;
    let text = CString::new(bytes.clone()).map_err(|e| VfsError::InvalidInput(e.to_string()))?;
    let mut flags = CopyFileOptions::private_data();
    flags.preserve_xattrs = options.preserve_xattrs;
    flags.allow_metadata_warnings = options.allow_metadata_warnings;
    let extra = crate::copy_metadata::Snapshot::read_symlink(&source, &from, flags, context)?;
    check_source(&observed(&source, &from)?, options, &from)?;
    let target = &parents.target;
    let parent = observed(target, &to)?;
    if parent.kind != EntryKind::Directory
        || !parent.local_identity.is_some_and(|id| options.expected_parent.matches_observation(id))
    {
        return Err(VfsError::DestinationChanged { uri: to });
    }
    let sync_parent = if options.sync_parent {
        Some(
            crate::namespace::opened(target, c".", libc::O_RDONLY | libc::O_DIRECTORY, 0)
                .map_err(|e| VfsError::from_io(e, &to))?,
        )
    } else {
        None
    };
    context.blocking_copy_step()?;
    check_source(&observed(&source, &from)?, options, &from)?;
    parents.authorize()?;
    let current = crate::sys::stat_at(
        source_parent.as_raw_fd(),
        source_name.as_bytes(),
        Follow::NoFollow,
        StatSync::Refresh,
    )
    .map_err(|e| VfsError::from_io(e, &from))?;
    check_source(&current, options, &from)?;
    before_create()?;
    if observed(&parents.reopen(&to)?, &to)?.local_identity != parent.local_identity {
        return Err(VfsError::DestinationChanged { uri: to });
    }
    context.check()?;
    // SAFETY: raw target bytes are NUL-free; destination is one validated component under held fd.
    if crate::sys::copy_io::symlink(&text, target.as_raw_fd(), &target_name) != 0 {
        return Err(VfsError::from_io(io::Error::last_os_error(), &to));
    }
    // No rollback/delete or false cancellation after this boundary.
    let finish = || -> Result<SymlinkCopyReceipt, VfsError> {
        let created =
            crate::namespace::opened(target, &target_name, libc::O_PATH | libc::O_NOFOLLOW, 0)
                .map_err(|e| VfsError::from_io(e, &to))?;
        let first = observed(&created, &to)?;
        if first.kind != EntryKind::Symlink {
            return Err(VfsError::InvalidInput("created symlink type changed".into()));
        }
        let identity = first
            .local_identity
            .ok_or_else(|| VfsError::InvalidInput("created symlink identity unavailable".into()))?;
        // Read back BEFORE restoring times so our own read does not alter the preserved atime.
        if read_link(&created, &to, context)? != bytes {
            return Err(VfsError::InvalidInput("created symlink text changed".into()));
        }
        let warnings = extra.apply_symlink(&created, &to, context)?;
        if options.atime.is_some() || options.mtime.is_some() {
            let stamp = |time: Option<hics_fm_vfs::Timestamp>| {
                time.map_or(libc::timespec { tv_sec: 0, tv_nsec: libc::UTIME_OMIT }, |t| {
                    libc::timespec { tv_sec: t.sec, tv_nsec: i64::from(t.nsec) }
                })
            };
            let times = [stamp(options.atime), stamp(options.mtime)];
            // SAFETY: pinned symlink inode, empty path, explicit NOFOLLOW and two initialized times.
            if crate::sys::copy_io::link_times(created.as_raw_fd(), &times) != 0 {
                return Err(VfsError::from_io(io::Error::last_os_error(), &to));
            }
        }
        if let Some(parent) = &sync_parent {
            parent.sync_all().map_err(|e| VfsError::from_io(e, &to))?;
        }
        let actual = observed(&created, &to)?;
        if actual.kind != EntryKind::Symlink
            || !actual.local_identity.is_some_and(|id| identity.matches_observation(id))
            || options.atime.is_some_and(|t| actual.atime != Some(t))
            || options.mtime.is_some_and(|t| actual.mtime != Some(t))
            || (identity.device_major == options.expected_source.device_major
                && identity.device_minor == options.expected_source.device_minor
                && identity.inode == options.expected_source.inode)
        {
            return Err(VfsError::InvalidInput(
                "symlink identity/timestamps changed after publication".into(),
            ));
        }
        Ok(SymlinkCopyReceipt { identity, link_bytes: bytes.len() as u64, warnings })
    };
    finish().map_err(|e| VfsError::Published { uri: to, source: io::Error::other(e) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_vfs::VfsBackend;
    use std::os::unix::{ffi::OsStrExt, fs::symlink};
    #[tokio::test]
    async fn literal_copy_keeps_pinned_source_when_last_path_check_is_raced_and_read_budget_never_truncates()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let from = root.path().join("source");
        let to = root.path().join("copy");
        let retained = root.path().join("retained");
        symlink(std::ffi::OsStr::from_bytes(b"../raw-\xff\n"), &from)?;
        let from_uri = Uri::from_absolute_bytes(from.as_os_str().as_bytes())?;
        let to_uri = Uri::from_absolute_bytes(to.as_os_str().as_bytes())?;
        let parent = Uri::from_absolute_bytes(root.path().as_os_str().as_bytes())?;
        let context = OpContext::new(hics_fm_core::DirGeneration(1));
        let meta = crate::LocalBackend
            .stat(&from_uri, Follow::NoFollow, StatSync::Refresh, context.child())
            .await?;
        let parent = crate::LocalBackend
            .stat(&parent, Follow::NoFollow, StatSync::Refresh, context.child())
            .await?
            .local_identity
            .ok_or("parent")?;
        let options =
            SymlinkCopyOptions::from_source(&meta, parent, CopyFileOptions::private_data())?;
        let source_path = from.clone();
        tokio::task::spawn_blocking(move || {
            copy_inner(from_uri.clone(), to_uri, options, &context, || {
                std::fs::rename(&source_path, &retained)
                    .map_err(|e| VfsError::from_io(e, &from_uri))?;
                symlink("replacement-referent", &source_path)
                    .map_err(|e| VfsError::from_io(e, &from_uri))?;
                Ok(())
            })
        })
        .await??;
        assert_eq!(std::fs::read_link(&to)?.as_os_str().as_bytes(), b"../raw-\xff\n");
        assert_eq!(std::fs::read_link(&from)?.as_os_str().as_bytes(), b"replacement-referent");
        let uri = Uri::from_absolute_bytes(to.as_os_str().as_bytes())?;
        let (parent, name) = crate::namespace::split(&uri)?;
        let parent = crate::namespace::open(parent, &uri)?;
        let file = crate::namespace::opened(&parent, &name, libc::O_PATH | libc::O_NOFOLLOW, 0)?;
        let scope = OpContext::new(hics_fm_core::DirGeneration(1));
        assert!(
            read_link_limited(&file, &uri, &scope, 3).is_err(),
            "symlink read accepted a target exceeding 3 bytes at {uri:?}"
        );
        assert_eq!(
            read_link_limited(&file, &uri, &scope, b"../raw-\xff\n".len())?,
            b"../raw-\xff\n"
        );
        Ok(())
    }

    /// A link's precondition must survive a listing observation (REQ-META-036).
    ///
    /// A listing row is read with `STATX_BASIC_STATS` only, so the identity captured from
    /// it has no birth time or mount id. `matches_observation` treats those as unknown and
    /// may strengthen them, but the old `check_source` demanded the observation have every
    /// field the *expectation* had — with a strong expectation a stale listing matched
    /// while every fresh lazy observation was rejected as `SourceChanged`, and the copy
    /// failed as partial. Both directions must accept the same object.
    #[tokio::test]
    async fn listing_shaped_and_lazy_observations_both_authorize_the_pinned_source()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let from = root.path().join("source");
        let to = root.path().join("copy");
        symlink("referent", &from)?;
        let from_uri = Uri::from_absolute_bytes(from.as_os_str().as_bytes())?;
        let to_uri = Uri::from_absolute_bytes(to.as_os_str().as_bytes())?;
        let parent_uri = Uri::from_absolute_bytes(root.path().as_os_str().as_bytes())?;
        let context = OpContext::new(hics_fm_core::DirGeneration(1));
        let lazy = std::fs::symlink_metadata(&from)?;
        use std::os::unix::fs::MetadataExt;
        let full = hics_fm_vfs::LocalIdentity {
            device_major: libc::major(lazy.dev()),
            device_minor: libc::minor(lazy.dev()),
            inode: lazy.ino(),
            mount_id: Some(1),
            birth: Some((2, 3)),
        };
        let listing = hics_fm_vfs::LocalIdentity { mount_id: None, birth: None, ..full };
        let kind = |identity: hics_fm_vfs::LocalIdentity| StatxLike {
            mask: 0,
            kind: EntryKind::Symlink,
            mode: None,
            nlink: None,
            uid: None,
            gid: None,
            ino: None,
            size: None,
            blocks: None,
            blksize: 0,
            atime: None,
            mtime: None,
            ctime: None,
            btime: None,
            dev: (0, 0),
            rdev: (0, 0),
            mnt_id: None,
            attributes: 0,
            attributes_mask: 0,
            local_identity: Some(identity),
        };

        // `SymlinkCopyOptions` is non-exhaustive, so tests build it through the public
        // constructor and then weaken only the identity, exactly as a listing would.
        let options = |expected_source| -> Result<SymlinkCopyOptions, Box<dyn std::error::Error>> {
            let source = kind(expected_source);
            let mut options =
                SymlinkCopyOptions::from_source(&source, listing, CopyFileOptions::private_data())?;
            options.expected_source = expected_source;
            options.expected_parent = listing;
            Ok(options)
        };
        // The stale listing identity still names the pinned inode: the fresh lazy
        // observation strengthens the unknown fields rather than contradicting them.
        for fresh in [listing, full] {
            check_source(&kind(fresh), options(listing)?, &from_uri)?;
        }
        // And the reverse: a strong expectation is satisfied by a full observation.
        check_source(&kind(full), options(full)?, &from_uri)?;
        // A different inode is refused whichever mask observed it.
        let other = hics_fm_vfs::LocalIdentity { inode: full.inode.wrapping_add(7), ..full };
        for fresh in [listing, full] {
            assert!(
                check_source(&kind(fresh), options(other)?, &from_uri).is_err(),
                "source identity mismatch accepted for {from_uri:?}"
            );
        }
        // The end-to-end path succeeds when the caller holds a listing-shaped identity:
        // that is the batch case which failed as a partial copy.
        let parent = crate::LocalBackend
            .stat(&parent_uri, Follow::NoFollow, StatSync::Refresh, context.child())
            .await?;
        let listing_parent = parent
            .local_identity
            .map(|id| hics_fm_vfs::LocalIdentity { mount_id: None, birth: None, ..id })
            .ok_or("parent identity")?;
        let mut listing_options =
            options(hics_fm_vfs::LocalIdentity { mount_id: None, birth: None, ..full })?;
        listing_options.expected_parent = listing_parent;
        copy_inner(from_uri.clone(), to_uri.clone(), listing_options, &context, || Ok(()))?;
        assert_eq!(std::fs::read_link(&to)?.to_string_lossy(), "referent");
        Ok(())
    }
}
