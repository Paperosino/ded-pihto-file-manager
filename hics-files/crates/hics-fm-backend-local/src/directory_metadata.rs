//! Descriptor-relative directory finalization after child population.
use crate::mounted_read::links::{self, Parents, Plan, Receipt};
use hics_fm_core::Uri;
use hics_fm_vfs::{
    CopyFileOptions, DirectoryMetadataOptions, DirectoryMetadataReceipt, EntryKind, Follow,
    OpContext, StatSync, StatxLike, VfsError,
};
use std::{
    fs::File,
    os::{fd::AsRawFd, unix::fs::PermissionsExt},
};
fn metadata(file: &File, uri: &Uri) -> Result<StatxLike, VfsError> {
    crate::sys::stat_at(file.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)
        .map_err(|e| VfsError::from_io(e, uri))
}
fn check_source(
    meta: &StatxLike,
    options: DirectoryMetadataOptions,
    uri: &Uri,
) -> Result<(), VfsError> {
    if meta.kind != EntryKind::Directory
        || !meta.local_identity.is_some_and(|id| options.expected_source.matches_observation(id))
        || options.source_ctime.is_some_and(|time| meta.ctime != Some(time))
    {
        return Err(VfsError::SourceChanged { uri: uri.clone() });
    }
    Ok(())
}
pub(crate) fn apply(
    from: Uri,
    to: Uri,
    options: DirectoryMetadataOptions,
    context: OpContext,
) -> std::pin::Pin<
    Box<dyn std::future::Future<Output = Result<DirectoryMetadataReceipt, VfsError>> + Send + Sync>,
> {
    hics_fm_vfs::boxed_request(async move {
        match links::dispatch(from, to.clone(), Plan::Directory(options), context).await? {
            Receipt::Directory(r) => Ok(r),
            _ => Err(links::unknown(&to)),
        }
    })
}
pub(crate) fn perform(
    from: Uri,
    to: Uri,
    options: DirectoryMetadataOptions,
    context: &OpContext,
    parents: Parents,
    after_mode: impl FnOnce() -> Result<(), VfsError>,
) -> Result<DirectoryMetadataReceipt, VfsError> {
    options.validate()?;
    context.blocking_copy_step()?;
    let source = &parents.source;
    let target = &parents.target;
    let source_meta = metadata(source, &from)?;
    check_source(&source_meta, options, &from)?;
    let target_meta = metadata(target, &to)?;
    if target_meta.kind != EntryKind::Directory
        || !target_meta
            .local_identity
            .is_some_and(|id| options.expected_target.matches_observation(id))
    {
        return Err(VfsError::DestinationChanged { uri: to });
    }
    if source_meta.local_identity.zip(target_meta.local_identity).is_some_and(|(s, t)| {
        s.device_major == t.device_major && s.device_minor == t.device_minor && s.inode == t.inode
    }) {
        return Err(VfsError::InvalidInput(
            "source and target directory are the same object".into(),
        ));
    }
    crate::sys::removal::preflight(target_meta.attributes, target_meta.attributes_mask, &to)?;
    let mut flags = CopyFileOptions::private_data();
    flags.preserve_mode = options.mode.is_some();
    flags.preserve_acl = options.preserve_acl;
    flags.preserve_xattrs = options.preserve_xattrs;
    flags.allow_metadata_warnings = options.allow_metadata_warnings;
    let extra = crate::copy_metadata::Snapshot::read(source, &from, flags, context)?;
    check_source(&metadata(source, &from)?, options, &from)?;
    context.blocking_copy_step()?;
    parents.authorize()?;
    let current_source = links::directory(&from, parents.isolated())?
        .ok_or_else(|| VfsError::SourceChanged { uri: from.clone() })?;
    check_source(&metadata(&current_source, &from)?, options, &from)?;
    let current_target = links::directory(&to, parents.isolated())?
        .ok_or_else(|| VfsError::DestinationChanged { uri: to.clone() })?;
    let held = metadata(&current_target, &to)?;
    if !held.local_identity.is_some_and(|id| options.expected_target.matches_observation(id)) {
        return Err(VfsError::DestinationChanged { uri: to });
    }
    crate::sys::removal::preflight(held.attributes, held.attributes_mask, &to)?;
    // A pause may have lasted long after the xattr/ACL snapshot.
    check_source(&metadata(source, &from)?, options, &from)?;
    // From the first possible metadata mutation onward there is no atomic rollback.
    let finish = || -> Result<DirectoryMetadataReceipt, VfsError> {
        // Do not unmask inherited named ACL entries via chmod before replacing the ACL.
        let warnings = extra.apply_directory(target, &to, context)?;
        if let Some(mode) = options.mode {
            target
                .set_permissions(std::fs::Permissions::from_mode(mode))
                .map_err(|e| VfsError::from_io(e, &to))?;
        }
        after_mode()?;
        context.check()?;
        if options.atime.is_some() || options.mtime.is_some() {
            let stamp = |time: Option<hics_fm_vfs::Timestamp>| {
                time.map_or(libc::timespec { tv_sec: 0, tv_nsec: libc::UTIME_OMIT }, |time| {
                    libc::timespec { tv_sec: time.sec, tv_nsec: i64::from(time.nsec) }
                })
            };
            let times = [stamp(options.atime), stamp(options.mtime)];
            // SAFETY: owned directory fd and two initialized timespec values.
            if crate::sys::copy_io::times(target.as_raw_fd(), &times) != 0 {
                return Err(VfsError::from_io(std::io::Error::last_os_error(), &to));
            }
        }
        if options.strict_durability {
            target.sync_all().map_err(|e| VfsError::from_io(e, &to))?;
        }
        let actual = metadata(target, &to)?;
        if options.mode.is_some_and(|mode| actual.mode.map(|m| m & 0o7777) != Some(mode))
            || options.atime.is_some_and(|time| actual.atime != Some(time))
            || options.mtime.is_some_and(|time| actual.mtime != Some(time))
        {
            return Err(VfsError::InvalidInput(
                "directory metadata did not preserve requested mode/times exactly".into(),
            ));
        }
        let identity = actual.local_identity.ok_or_else(|| {
            VfsError::InvalidInput(
                "directory identity unavailable after metadata application".into(),
            )
        })?;
        if actual.kind != EntryKind::Directory
            || !options.expected_target.matches_observation(identity)
        {
            return Err(VfsError::DestinationChanged { uri: to.clone() });
        }
        Ok(DirectoryMetadataReceipt { identity, warnings })
    };
    finish().map_err(|error| VfsError::Published { uri: to, source: std::io::Error::other(error) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_vfs::VfsBackend;
    use std::os::unix::ffi::OsStrExt;
    #[tokio::test]
    async fn cancellation_after_mode_change_is_published_not_a_false_rollback()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let from = root.path().join("source");
        let to = root.path().join("target");
        std::fs::create_dir(&from)?;
        std::fs::create_dir(&to)?;
        std::fs::set_permissions(&from, std::fs::Permissions::from_mode(0o750))?;
        std::fs::set_permissions(&to, std::fs::Permissions::from_mode(0o700))?;
        let from = Uri::from_absolute_bytes(from.as_os_str().as_bytes())?;
        let target_path = to.clone();
        let to = Uri::from_absolute_bytes(to.as_os_str().as_bytes())?;
        let context = OpContext::new(hics_fm_core::DirGeneration(1));
        let source = crate::LocalBackend
            .stat(&from, Follow::NoFollow, StatSync::Refresh, context.child())
            .await?;
        let target = crate::LocalBackend
            .stat(&to, Follow::NoFollow, StatSync::Refresh, context.child())
            .await?
            .local_identity
            .ok_or("target")?;
        let mut policy = CopyFileOptions::private_data();
        policy.preserve_mode = true;
        let options = DirectoryMetadataOptions::from_source(&source, target, policy)?;
        let cancel = context.cancellation.clone();
        let result = tokio::task::spawn_blocking(move || {
            let pair = Parents::directories(&from, &to)?;
            perform(from, to, options, &context, pair, || {
                cancel.cancel();
                Ok(())
            })
        })
        .await?;
        assert!(
            matches!(result, Err(VfsError::Published { .. })),
            "cancellation after metadata publication must return Published, got {result:?}"
        );
        use std::os::unix::fs::MetadataExt;
        assert_eq!(std::fs::metadata(target_path)?.mode() & 0o777, 0o750);
        Ok(())
    }

    #[test]
    fn protected_directory_target() -> crate::tests::protected::Test {
        use crate::tests::protected::{fixture, refused, stat, uri};
        fixture(true, |path, to, identity, cx| {
            let src = path.with_file_name("other");
            std::fs::create_dir(&src)?;
            let from = uri(&src)?;
            let options = DirectoryMetadataOptions::from_source(
                &stat(&src)?,
                identity,
                CopyFileOptions::private_data(),
            )?;
            refused(path, || {
                perform(
                    from.clone(),
                    to.clone(),
                    options,
                    cx,
                    Parents::directories(&from, to)?,
                    || Ok(()),
                )
            })
        })
    }
}
