//! Atomic no-clobber rename using pinned parent descriptors.
use hics_fm_core::Uri;
use hics_fm_vfs::{OpContext, RenameFlags, VfsError};
use std::os::fd::AsRawFd;

pub(crate) fn rename(
    from: Uri,
    to: Uri,
    flags: RenameFlags,
    context: OpContext,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), VfsError>> + Send + Sync>> {
    hics_fm_vfs::boxed_request(async move {
        let pair = [from.clone(), to.clone()];
        let local = crate::blocking::run_mutation(context.child(), move |cx| {
            if crate::mounted_read::isolate(&pair) {
                return Ok(false);
            }
            let [a, b] = pair;
            perform(a, b, flags, cx, |_| {}, true, || cx.blocking_copy_step())
        })
        .await?;
        if local {
            Ok(())
        } else {
            crate::mounted_read::rename::request(from, to, flags, context).await
        }
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Step {
    Admission,
    SourceParent,
    TargetParent,
    NamePolicy,
    SourceGuard,
    TargetGuard,
    SourceStat,
    Ancestry,
    Pinned,
    Descriptor,
    NameChecked,
    Committed,
}

#[cfg(test)]
pub(super) fn rename_inner(
    from: Uri,
    to: Uri,
    flags: RenameFlags,
    context: &OpContext,
    observe: impl FnMut(Step),
) -> Result<(), VfsError> {
    perform(from, to, flags, context, observe, false, || Ok(())).map(|_| ())
}

/// False requests isolated execution before either directory is mutated.
pub(super) fn perform(
    from: Uri,
    to: Uri,
    flags: RenameFlags,
    context: &OpContext,
    mut observe: impl FnMut(Step),
    local_only: bool,
    authorize: impl FnOnce() -> Result<(), VfsError>,
) -> Result<bool, VfsError> {
    observe(Step::Admission);
    context.check()?;
    let native_flags = match flags {
        RenameFlags::NoReplace | RenameFlags::NoReplaceChecked { .. } => libc::RENAME_NOREPLACE,
        _ => return Err(VfsError::Unsupported { op: "rename policy", scheme: "file" }),
    };
    let (source_parent, source_name) = crate::namespace::split(&from)?;
    let (target_parent, target_name) = crate::namespace::split(&to)?;
    let pin = |path: &[u8], uri: &Uri| {
        if !local_only {
            return crate::namespace::open(path, uri).map(Some);
        }
        let file = crate::namespace::local_entry(path, libc::O_PATH | libc::O_DIRECTORY)
            .map_err(|e| VfsError::from_io(e, uri))?;
        Ok(file.filter(|f| !crate::mounted_read::remote(f)))
    };
    let Some(source) = pin(source_parent, &from)? else { return Ok(false) };
    observe(Step::SourceParent);
    context.check()?;
    // A same-parent rename uses one pinned directory, even if its pathname is replaced.
    let target = if source_parent == target_parent {
        None
    } else {
        let Some(file) = pin(target_parent, &to)? else { return Ok(false) };
        Some(file)
    };
    observe(Step::TargetParent);
    context.check()?;
    let destination = target.as_ref().unwrap_or(&source);
    crate::name_policy::check(destination, target_name.as_bytes(), &to)?;
    observe(Step::NamePolicy);
    context.check()?;
    let target_fd = destination.as_raw_fd();
    for (guard, parent, fd, uri, input) in [
        (&context.rename_source_guard, source_parent, source.as_raw_fd(), &from, true),
        (&context.destination_guard, target_parent, target_fd, &to, false),
    ] {
        let Some((guarded_parent, expected)) = guard else { continue };
        let actual_parent = Uri::from_absolute_bytes(parent)
            .map_err(|error| VfsError::InvalidInput(error.to_string()))?;
        let observed = crate::sys::stat_at(
            fd,
            b"",
            hics_fm_vfs::Follow::NoFollow,
            hics_fm_vfs::StatSync::Refresh,
        )
        .map_err(|error| VfsError::from_io(error, uri))?;
        observe(if input { Step::SourceGuard } else { Step::TargetGuard });
        context.check()?;
        if &actual_parent != guarded_parent
            || !observed.local_identity.is_some_and(|actual| expected.matches_observation(actual))
        {
            return Err(if input {
                VfsError::SourceChanged { uri: from.clone() }
            } else {
                VfsError::DestinationChanged { uri: to.clone() }
            });
        }
    }
    // Never follow a source link. Only the destination is checked atomically by renameat2.
    let source_stat = crate::sys::stat_at(
        source.as_raw_fd(),
        source_name.as_bytes(),
        hics_fm_vfs::Follow::NoFollow,
        hics_fm_vfs::StatSync::Refresh,
    )
    .map_err(|error| VfsError::from_io(error, &from))?;
    observe(Step::SourceStat);
    context.check()?;
    crate::sys::removal::preflight(source_stat.attributes, source_stat.attributes_mask, &from)?;
    if source_stat.kind == hics_fm_vfs::EntryKind::Directory {
        let id = source_stat
            .local_identity
            .ok_or_else(|| VfsError::SourceChanged { uri: from.clone() })?;
        crate::ancestry::guard_move(destination, &to, id, context)?;
        observe(Step::Ancestry);
        context.check()?;
    }
    // Keep the checked inode alive, including symlinks/FIFOs/devices, without opening
    // content. Holding this fd does not make renameat2 conditional on its inode.
    let _pin = if let RenameFlags::NoReplaceChecked { expected_source } = flags {
        let pinned =
            crate::namespace::opened(&source, &source_name, libc::O_PATH | libc::O_NOFOLLOW, 0)
                .map_err(|error| VfsError::from_io(error, &from))?;
        observe(Step::Pinned);
        context.check()?;
        let observed = crate::sys::stat_at(
            pinned.as_raw_fd(),
            b"",
            hics_fm_vfs::Follow::NoFollow,
            hics_fm_vfs::StatSync::Refresh,
        )
        .map_err(|error| VfsError::from_io(error, &from))?;
        observe(Step::Descriptor);
        context.check()?;
        crate::sys::removal::preflight(observed.attributes, observed.attributes_mask, &from)?;
        let observed = observed.local_identity;
        if !observed.is_some_and(|actual| expected_source.matches_observation(actual)) {
            return Err(VfsError::SourceChanged { uri: from.clone() });
        }
        // The name can change while waiting for permission. Recheck after the wait.
        authorize()?;
        let current = crate::sys::stat_at(
            source.as_raw_fd(),
            source_name.as_bytes(),
            hics_fm_vfs::Follow::NoFollow,
            hics_fm_vfs::StatSync::Refresh,
        )
        .map_err(|error| VfsError::from_io(error, &from))?
        .local_identity;
        if current != observed {
            return Err(VfsError::SourceChanged { uri: from.clone() });
        }
        Some(pinned)
    } else {
        authorize()?;
        None
    };
    observe(Step::NameChecked);
    context.check()?;
    // SAFETY: both FDs are owned live directories; both names are validated
    // NUL-terminated single components. Kernel checks destination atomically.
    let result = crate::linux::rename(
        source.as_raw_fd(),
        &source_name,
        target_fd,
        &target_name,
        native_flags,
    );
    if result == 0 {
        observe(Step::Committed);
        return Ok(true);
    }
    let error = std::io::Error::last_os_error();
    if matches!(error.raw_os_error(), Some(libc::ENOSYS) | Some(libc::EOPNOTSUPP)) {
        return Err(VfsError::Unsupported {
            op: "atomic rename without replacement",
            scheme: "file",
        });
    }
    if error.kind() == std::io::ErrorKind::NotFound {
        return Err(VfsError::from_io(error, &from));
    }
    if error.raw_os_error() == Some(libc::ENAMETOOLONG)
        && crate::name_policy::exceeded_limit(destination, target_name.as_bytes()).is_none()
        && crate::name_policy::exceeded_limit(&source, source_name.as_bytes()).is_some()
    {
        return Err(crate::name_policy::leaf_error(error, &source, source_name.as_bytes(), &from));
    }
    Err(crate::name_policy::leaf_error(error, destination, target_name.as_bytes(), &to))
}
