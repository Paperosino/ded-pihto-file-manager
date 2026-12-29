//! Atomic no-clobber rename and sibling exchange using pinned parent descriptors.
mod exchange;
use hics_fm_core::Uri;
use hics_fm_vfs::{OpContext, RenameFlags, VfsError};
use std::os::fd::AsRawFd;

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
        RenameFlags::ExchangeChecked { expected_source, expected_target, expected_parent } => {
            let pair = exchange::Pair {
                staged: expected_source,
                original: expected_target,
                parent: expected_parent,
            };
            return pair.publish(&from, &to, context, observe, authorize);
        },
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::protected::{Test, id, uri};
    use hics_fm_core::DirGeneration;
    use std::{fs, io, os::unix::fs::symlink, path::Path};

    fn fixture_error(source: io::Error) -> VfsError {
        VfsError::Io { source, uri: None }
    }

    #[test]
    fn exchange_detects_same_inode_writes_in_files_and_nested_trees() -> Test {
        for tree in [false, true] {
            for late in [false, true] {
                let root = tempfile::tempdir()?;
                let src = root.path().join("backup");
                let dst = root.path().join("current");
                let data = |path: &Path| {
                    if tree { path.join("nested/data") } else { path.to_owned() }
                };
                if tree {
                    fs::create_dir_all(src.join("nested"))?;
                    fs::create_dir_all(dst.join("nested"))?;
                }
                fs::write(data(&src), b"copy")?;
                fs::write(data(&dst), b"original")?;
                let written = id(&data(&src))?;
                let flags = RenameFlags::ExchangeChecked {
                    expected_source: id(&src)?,
                    expected_target: id(&dst)?,
                    expected_parent: id(root.path())?,
                };
                let mut race = Ok(());
                let result = perform(
                    uri(&src)?,
                    uri(&dst)?,
                    flags,
                    &OpContext::new(DirGeneration(1)),
                    |step| {
                        if late && step == Step::NameChecked {
                            race = fs::write(data(&src), b"fake");
                        }
                    },
                    false,
                    || {
                        if !late {
                            fs::write(data(&src), b"fake").map_err(fixture_error)?;
                        }
                        Ok(())
                    },
                );
                race?;
                let (modified, preserved) = if late {
                    assert!(
                        matches!(result, Err(VfsError::Published { .. })),
                        "late write requires uncertain publication, tree={tree}: {result:?}"
                    );
                    (&dst, &src)
                } else {
                    assert!(
                        matches!(result, Err(VfsError::SourceChanged { .. })),
                        "authorized a changed copy, tree={tree}: {result:?}"
                    );
                    (&src, &dst)
                };
                assert_eq!(id(&data(modified))?, written, "writer changed inode");
                assert_eq!(fs::read(data(modified))?, b"fake");
                assert_eq!(fs::read(data(preserved))?, b"original");
            }
        }
        Ok(())
    }

    #[test]
    fn exchange_guard_checks_prepared_bytes_and_membership_before_publication() -> Test {
        use crate::tests::protected::stat;
        use hics_fm_vfs::exchange::{Guard, Prepared, Version};
        use std::{collections::BTreeMap, sync::Arc};

        for case in ["clean", "edited", "extra", "removed", "redirected"] {
            let root = tempfile::tempdir()?;
            let src = root.path().join("backup");
            let dst = root.path().join("current");
            let original = root.path().join("input");
            fs::create_dir(&src)?;
            fs::create_dir(&dst)?;
            fs::write(&original, b"copy")?;
            fs::write(dst.join("old"), b"original")?;
            let leaf = src.join("leaf");
            fs::write(&leaf, b"copy")?;
            if case == "edited" {
                // Capture matching metadata *after* tampering. The source bytes
                // still have to match, even on a coarse timestamp filesystem.
                fs::write(&leaf, b"fake")?;
            }
            if case == "extra" {
                fs::write(src.join("extra"), b"unexpected")?;
            }
            let capture = |path: &Path| -> Test<Version> {
                Version::capture(&stat(path)?).ok_or_else(|| "missing version".into())
            };
            let file = Prepared {
                version: capture(&leaf)?,
                source: Some((uri(&original)?, id(&original)?)),
            };
            if case == "removed" || case == "redirected" {
                fs::remove_file(&leaf)?;
                if case == "redirected" {
                    symlink("../input", &leaf)?;
                }
            }
            let directory = Prepared { version: capture(&src)?, source: None };
            let guard = Guard {
                original: capture(&dst)?,
                staged: BTreeMap::from([(Vec::new(), directory), (b"leaf".to_vec(), file)]),
            };
            let mut cx = OpContext::new(DirGeneration(1));
            cx.exchange_guard = Some(Arc::new(guard));
            let result = perform(
                uri(&src)?,
                uri(&dst)?,
                RenameFlags::ExchangeChecked {
                    expected_source: id(&src)?,
                    expected_target: id(&dst)?,
                    expected_parent: id(root.path())?,
                },
                &cx.child(),
                |_| {},
                false,
                || Ok(()),
            );
            if case == "clean" {
                assert!(result?, "prepared directory was not exchanged");
                assert_eq!(fs::read(dst.join("leaf"))?, b"copy");
                assert_eq!(fs::read(src.join("old"))?, b"original");
            } else {
                assert!(
                    matches!(result, Err(VfsError::SourceChanged { .. })),
                    "unexpected exchange for {case}: {result:?}"
                );
                assert_eq!(fs::read(dst.join("old"))?, b"original");
                assert!(src.is_dir(), "lost staging directory for {case}");
            }
            assert_eq!(fs::read(&original)?, b"copy");
        }
        Ok(())
    }

    #[test]
    fn exchange_rechecks_target_after_permission_and_reports_last_instant_substitution() -> Test {
        for late in [false, true] {
            let root = tempfile::tempdir()?;
            let src = root.path().join("backup");
            let dst = root.path().join("current");
            let saved = root.path().join("saved");
            fs::write(&src, b"copy")?;
            fs::write(&dst, b"original")?;
            let flags = RenameFlags::ExchangeChecked {
                expected_source: id(&src)?,
                expected_target: id(&dst)?,
                expected_parent: id(root.path())?,
            };
            let substitute = || -> io::Result<()> {
                fs::rename(&dst, &saved)?;
                symlink("saved", &dst)
            };
            let mut race = Ok(());
            let result = perform(
                uri(&src)?,
                uri(&dst)?,
                flags,
                &OpContext::new(DirGeneration(1)),
                |step| {
                    if late && step == Step::NameChecked {
                        race = substitute();
                    }
                },
                false,
                || if late { Ok(()) } else { substitute().map_err(fixture_error) },
            );
            race?;
            assert_eq!(fs::read(&saved)?, b"original", "lost original, late={late}");
            if late {
                assert!(
                    matches!(result, Err(VfsError::Published { .. })),
                    "late substitution mistook exchange for clean success or rollback: {result:?}"
                );
                assert_eq!(fs::read_link(&src)?, Path::new("saved"), "lost foreign link");
                assert_eq!(fs::read(&dst)?, b"copy", "lost published copy");
            } else {
                assert!(
                    matches!(result, Err(VfsError::DestinationChanged { .. })),
                    "changed target must stop exchange: {result:?}"
                );
                assert_eq!(fs::read_link(&dst)?, Path::new("saved"), "overwrote foreign link");
                assert_eq!(fs::read(&src)?, b"copy", "lost staged copy");
            }
        }
        Ok(())
    }

    #[test]
    fn checked_name_is_reobserved_after_authorization() -> Test {
        for replacement in ["file", "link", "missing"] {
            let root = tempfile::tempdir()?;
            let src = root.path().join("src");
            let saved = root.path().join("saved");
            let dst = root.path().join("dst");
            fs::write(&src, b"original")?;
            let expected_source = id(&src)?;
            let from = uri(&src)?;
            let mut steps = Vec::new();
            let result = perform(
                from.clone(),
                uri(&dst)?,
                RenameFlags::NoReplaceChecked { expected_source },
                &OpContext::new(DirGeneration(1)),
                |step| steps.push(step),
                false,
                || {
                    fs::rename(&src, &saved).map_err(fixture_error)?;
                    match replacement {
                        "file" => fs::write(&src, b"foreign").map_err(fixture_error),
                        // Following this link would falsely confirm the pinned inode.
                        "link" => symlink("saved", &src).map_err(fixture_error),
                        _ => Ok(()),
                    }
                },
            );
            assert_eq!(steps.last(), Some(&Step::Descriptor), "{replacement}: {result:?}");
            assert_eq!(id(&saved)?, expected_source);
            assert_eq!(fs::read(&saved)?, b"original");
            hics_fm_test_fs::assert_absent!(dst, "published after {replacement} substitution");
            if replacement == "missing" {
                assert!(
                    matches!(&result, Err(VfsError::NotFound { uri }) if uri == &from),
                    "lost source disappearance: {result:?}"
                );
                hics_fm_test_fs::assert_absent!(src, "missing source reappeared");
            } else {
                assert!(
                    matches!(&result, Err(VfsError::SourceChanged { uri }) if uri == &from),
                    "accepted {replacement} after authorization: {result:?}"
                );
                if replacement == "link" {
                    assert_eq!(fs::read_link(&src)?, Path::new("saved"));
                } else {
                    assert_eq!(fs::read(&src)?, b"foreign");
                }
            }
        }
        Ok(())
    }

    #[test]
    fn authorization_refusal_stops_before_rename() -> Test {
        let root = tempfile::tempdir()?;
        let src = root.path().join("src");
        let dst = root.path().join("dst");
        fs::write(&src, b"original")?;
        let expected_source = id(&src)?;
        for flags in [RenameFlags::NoReplace, RenameFlags::NoReplaceChecked { expected_source }] {
            let mut called = false;
            let mut steps = Vec::new();
            let result = perform(
                uri(&src)?,
                uri(&dst)?,
                flags,
                &OpContext::new(DirGeneration(1)),
                |step| steps.push(step),
                false,
                || {
                    called = true;
                    Err(fixture_error(io::Error::from_raw_os_error(libc::EACCES)))
                },
            );
            assert!(called, "authorization was bypassed: {result:?}");
            assert!(
                matches!(&result, Err(VfsError::Io { source, .. }) if source.raw_os_error() == Some(libc::EACCES)),
                "authorization error changed: {result:?}"
            );
            assert!(
                !steps.contains(&Step::NameChecked) && !steps.contains(&Step::Committed),
                "continued after refusal: {steps:?}"
            );
            assert_eq!(id(&src)?, expected_source);
            assert_eq!(fs::read(&src)?, b"original");
            hics_fm_test_fs::assert_absent!(dst, "published without authorization");
        }
        Ok(())
    }

    #[test]
    fn checked_rename_keeps_both_parent_fds_across_authorization() -> Test {
        let root = tempfile::tempdir()?;
        let input = root.path().join("input");
        let output = root.path().join("output");
        let held_input = root.path().join("held-input");
        let held_output = root.path().join("held-output");
        fs::create_dir(&input)?;
        fs::create_dir(&output)?;
        let src = input.join("src");
        let dst = output.join("dst");
        fs::write(&src, b"original")?;
        let expected_source = id(&src)?;
        let moved = perform(
            uri(&src)?,
            uri(&dst)?,
            RenameFlags::NoReplaceChecked { expected_source },
            &OpContext::new(DirGeneration(1)),
            |_| {},
            true,
            || {
                fs::rename(&input, &held_input).map_err(fixture_error)?;
                fs::rename(&output, &held_output).map_err(fixture_error)?;
                fs::create_dir(&input).map_err(fixture_error)?;
                fs::create_dir(&output).map_err(fixture_error)?;
                fs::write(&src, b"foreign").map_err(fixture_error)
            },
        )?;
        assert!(moved, "local rename unexpectedly delegated");
        assert_eq!(id(&held_output.join("dst"))?, expected_source);
        assert_eq!(fs::read(held_output.join("dst"))?, b"original");
        assert_eq!(fs::read(&src)?, b"foreign");
        hics_fm_test_fs::assert_absent!(held_input.join("src"), "old source retained");
        hics_fm_test_fs::assert_absent!(dst, "redirected destination used");
        Ok(())
    }

    #[test]
    fn late_destination_is_protected_by_noreplace() -> Test {
        let root = tempfile::tempdir()?;
        let src = root.path().join("src");
        let dst = root.path().join("dst");
        fs::write(&src, b"original")?;
        let expected_source = id(&src)?;
        let mut inserted = None;
        let result = perform(
            uri(&src)?,
            uri(&dst)?,
            RenameFlags::NoReplaceChecked { expected_source },
            &OpContext::new(DirGeneration(1)),
            |step| {
                if step == Step::NameChecked {
                    inserted = Some(symlink("missing", &dst));
                }
            },
            false,
            || Ok(()),
        );
        inserted.ok_or("final source check not reached")??;
        assert!(
            matches!(&result, Err(VfsError::Io { source, .. }) if source.raw_os_error() == Some(libc::EEXIST)),
            "late destination was not protected: {result:?}"
        );
        assert_eq!(id(&src)?, expected_source);
        assert_eq!(fs::read(&src)?, b"original");
        assert_eq!(fs::read_link(&dst)?, Path::new("missing"));
        Ok(())
    }
}
