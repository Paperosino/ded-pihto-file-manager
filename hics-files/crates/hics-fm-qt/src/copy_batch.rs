//! Execution and publication of a preflighted local copy batch.
use super::*;

#[path = "copy_dispatch.rs"]
mod dispatch;
#[path = "copy_resolution.rs"]
mod resolution;
#[path = "copy_window.rs"]
mod window;
use window::{Group, Window};

use super::preflight::preflight_step;

#[derive(Clone, Copy)]
enum NamedCopy<'a> {
    File(CopyFileOptions),
    Link(SymlinkCopyOptions),
    Hardlink(hics_fm_vfs::LocalIdentity, hics_fm_vfs::LocalIdentity),
    Tree(&'a TreePlan, CopyFileOptions),
}
pub(super) async fn run_batch(
    engine: &OperationEngine,
    backend: &dyn VfsBackend,
    sources: Vec<Source>,
    target: Uri,
    context: OpContext,
    batch: BatchOptions,
    progress: &mut impl FnMut(&Report),
) -> Report {
    let mut report = Report {
        symbolic_links: batch.symbolic_links,
        hardlinks: batch.hardlinks,
        phase: 1,
        total: sources.len(),
        ..Report::default()
    };
    progress(&report);
    // Rate checks and interval ticks must share one clock, including paused runtimes.
    let mut last = tokio::time::Instant::now();
    if context.check().is_err() {
        report.phase = 4;
        return report;
    }
    let Ok(settings) = tokio::task::spawn_blocking(crate::preferences::copy_settings).await else {
        report.phase = 5;
        report.error = crate::model::message("vfs.worker", &[]).to_string();
        return report;
    };
    let mounts = hics_fm_vfs::mounts::MountPlan::load().await;
    let target_identity = match preflight_step(
        &context,
        || {
            mounts.preflight(&target, &context, |ctx| {
                backend.stat(&target, Follow::NoFollow, StatSync::Refresh, ctx)
            })
        },
        &mut report,
        &mut last,
        progress,
    )
    .await
    {
        Ok(metadata) if metadata.kind == EntryKind::Directory => match metadata.local_identity {
            Some(identity) => identity,
            None => {
                report.phase = 5;
                report.error = copy_text("copy_target_identity", &[]);
                return report;
            },
        },
        Ok(_) => {
            report.phase = 5;
            report.error = copy_text("copy_target_kind", &[]);
            return report;
        },
        Err(VfsError::Cancelled | VfsError::Timeout) => {
            report.phase = 4;
            return report;
        },
        Err(error) => {
            report.phase = 5;
            report.error = copy_text("copy_unavailable", &[&error.to_string()]);
            return report;
        },
    };
    if context.destination_guard.as_ref().is_some_and(|(uri, expected)| {
        uri != &target || !expected.matches_observation(target_identity)
    }) {
        return Report {
            total: sources.len(),
            ..Report::failure(copy_text("copy_paste_changed", &[]))
        };
    }
    let mut preflight = Vec::with_capacity(sources.len());
    let mut estimated = std::collections::BTreeSet::new();
    let mut trees = BTreeMap::new();
    let mut tree_entries = 0_usize;
    let mut tree_uri_bytes = 0_usize;
    let mut group = Vec::new().into_iter();
    let mut next_group = 0;
    let mut metadata_window = Window::new();
    // A replacement backup must not claim any input's intended basename,
    // including names which do not yet exist at the destination.
    let mut reserved = std::collections::BTreeSet::new();
    if batch.resolutions.values().any(|(action, _)| *action == Resolution::Replace) {
        for input in &sources {
            if let Some(leaf) = input.uri.local_bytes().rsplit(|b| *b == b'/').next() {
                reserved.insert(leaf.to_vec());
            }
        }
    }
    for (index, captured) in sources.iter().enumerate() {
        let source = &captured.uri;
        if context.check().is_err() {
            report.phase = 4;
            return report;
        }
        report.current = source.to_string();
        if index >= next_group && group.len() == 0 && mounts.lookup(source).is_none() {
            // Group adjacent local siblings only. Mounted sources retain their
            // individual mount deadlines and admission controls.
            let bytes = source.local_bytes();
            let prefix = bytes
                .iter()
                .rposition(|b| *b == b'/')
                .and_then(|i| bytes.get(..=i))
                .unwrap_or_default();
            let siblings = sources
                .iter()
                .skip(index)
                .take(metadata_window.0)
                .take_while(|item| {
                    item.uri
                        .local_bytes()
                        .strip_prefix(prefix)
                        .is_some_and(|leaf| !leaf.contains(&b'/'))
                        && mounts.lookup(&item.uri).is_none()
                })
                .map(|item| item.uri.clone())
                .collect::<Vec<_>>();
            next_group = index + siblings.len();
            if siblings.len() > 1 {
                if let Some(request) =
                    backend.stat_siblings(&siblings, StatSync::Refresh, 64, context.child())
                {
                    let started = Instant::now();
                    match preflight_step(&context, || request, &mut report, &mut last, progress)
                        .await
                    {
                        Err(VfsError::SourceChanged { .. }) => {
                            report.phase = 5;
                            report.error = copy_text("copy_source_identity", &[]);
                            return report;
                        },
                        Ok(rows) if rows.len() == siblings.len() => {
                            metadata_window.observe(
                                rows.len(),
                                started.elapsed(),
                                rows.iter().any(Result::is_err),
                            );
                            group = rows.into_iter();
                        },
                        Err(VfsError::Cancelled | VfsError::Timeout) => {
                            report.phase = 4;
                            return report;
                        },
                        _ => metadata_window.observe(siblings.len(), started.elapsed(), true),
                    }
                }
            }
        }
        // Retry only failed observations, before any mutation. Cancellation and
        // source substitution are terminal evidence and must never be masked by a retry.
        let grouped = group.next().filter(|row| {
            matches!(
                row,
                Ok(_)
                    | Err(VfsError::Cancelled | VfsError::Timeout | VfsError::SourceChanged { .. })
            )
        });
        let observed = if let Some(row) = grouped {
            preflight_step(&context, || async move { row }, &mut report, &mut last, progress).await
        } else {
            preflight_step(
                &context,
                || {
                    mounts.preflight(source, &context, |ctx| {
                        backend.stat(source, Follow::NoFollow, StatSync::Refresh, ctx)
                    })
                },
                &mut report,
                &mut last,
                progress,
            )
            .await
        };
        if matches!(observed, Err(VfsError::Cancelled | VfsError::Timeout)) {
            report.phase = 4;
            return report;
        }
        let mut metadata = observed.and_then(|metadata| {
            let expected = captured
                .expected
                .ok_or_else(|| VfsError::InvalidInput(copy_text("copy_missing_source", &[])))?;
            if !metadata.local_identity.is_some_and(|actual| expected.matches_observation(actual)) {
                return Err(VfsError::SourceChanged { uri: source.clone() });
            }
            if batch.hardlinks
                && (metadata.kind != EntryKind::File
                    || !metadata.local_identity.is_some_and(|id| {
                        hics_fm_backend_local::same_link_volume(id, target_identity)
                    }))
            {
                return Err(VfsError::Unsupported { op: "hard link", scheme: "file" });
            }
            Ok(metadata)
        });
        if let Ok(m) = &metadata {
            if m.kind == EntryKind::Directory {
                let planned = preflight_step(
                    &context,
                    || {
                        mounts.preflight(source, &context, |ctx| async move {
                            plan_tree_ref(
                                backend,
                                source.clone(),
                                m.local_identity.ok_or_else(|| {
                                    VfsError::InvalidInput(copy_text("copy_folder_identity", &[]))
                                })?,
                                TreeLimits::default(),
                                ctx,
                            )
                            .await
                        })
                    },
                    &mut report,
                    &mut last,
                    progress,
                )
                .await;
                match planned {
                    Ok(plan) => {
                        tree_entries += plan.entries.len();
                        tree_uri_bytes +=
                            plan.entries.iter().map(|n| n.source.as_str().len()).sum::<usize>();
                        if tree_entries > 100_000 || tree_uri_bytes > 16 * 1024 * 1024 {
                            report.phase = 5;
                            report.error = copy_text("copy_limit", &[]);
                            return report;
                        }
                        trees.insert(source.to_string(), plan);
                    },
                    Err(VfsError::Cancelled | VfsError::Timeout) => {
                        report.phase = 4;
                        return report;
                    },
                    Err(error) => metadata = Err(error),
                }
            }
        }
        preflight.push(metadata);
        report.checked_sources += 1;
        if last.elapsed() >= UPDATE_PERIOD {
            report.current = source.to_string();
            report.transfer = CopyProgressSnapshot::default();
            report.estimate = Estimate::default();
            progress(&report);
            last = tokio::time::Instant::now();
        }
    }
    if context.check().is_err() {
        report.phase = 4;
        return report;
    }
    if preflight_step(&context, || async { Ok(()) }, &mut report, &mut last, progress)
        .await
        .is_err()
    {
        report.phase = 4;
        return report;
    }
    if preflight.iter().all(Result::is_err)
        || (batch.hardlinks && preflight.iter().any(Result::is_err))
    {
        for (source, error) in sources.iter().zip(&preflight) {
            if let Err(error) = error {
                report.failed += 1;
                report.item(&source.uri, "error", source_error(error));
            }
        }
        report.phase = 3;
        return report;
    }
    // Count actual file transfers. Each tree has its own hardlink scope.
    // Keep logical bytes separate from allocation rounding and safe-space margins.
    let mut sizes: Vec<_> = preflight
        .iter()
        .filter_map(|m| m.as_ref().ok())
        .filter(|m| {
            m.kind == EntryKind::File
                && (!batch.resolutions.is_empty()
                    || m.local_identity.is_none_or(|id| estimated.insert(link_key(id))))
        })
        .map(|m| m.size)
        .collect();
    for tree in trees.values() {
        let aliases: std::collections::BTreeSet<_> =
            tree.hardlink_groups.iter().flat_map(|g| g.iter().skip(1).copied()).collect();
        sizes.extend(
            tree.entries
                .iter()
                .enumerate()
                .filter(|(i, n)| n.entry.kind == EntryKind::File && !aliases.contains(i))
                .map(|(_, n)| n.entry.size),
        );
    }
    if batch.hardlinks {
        sizes.clear();
    }
    report.bytes_total = estimate_bytes(sizes.iter().copied(), 1);
    // A full-data estimate is deliberately conservative for sparse files/reflinks.
    // It is neither a reservation nor a bound on metadata/quota usage.
    let max_name_bytes;
    let space = preflight_step(
        &context,
        || mounts.preflight(&target, &context, |ctx| backend.filesystem_space(&target, ctx)),
        &mut report,
        &mut last,
        progress,
    )
    .await;
    if context.check().is_err() {
        report.phase = 4;
        return report;
    }
    if matches!(space, Err(VfsError::Cancelled | VfsError::Timeout)) {
        report.phase = 4;
        return report;
    }
    match space {
        Ok(space) => {
            max_name_bytes = space
                .max_name_bytes
                .and_then(|size| usize::try_from(size).ok())
                .filter(|size| *size > 0)
                .unwrap_or(usize::MAX);
            if space.read_only {
                report.phase = 5;
                report.error = copy_text("copy_readonly", &[]);
                return report;
            }
            report.available_bytes = Some(space.available_bytes);
            report.required_bytes = estimate_bytes(sizes.into_iter(), space.allocation_unit);
            // REQ-OPS-948: the warning states the mode, the reason and the consequence
            // before anything is copied. The text is built in QML from these numbers, because
            // a message assembled here can only ever be in one language.
            let mode = hics_fm_core::choose_mode(
                report.required_bytes.unwrap_or(0),
                Some(space.available_bytes),
                space.total_bytes,
            );
            report.copy_safety = mode.report_name().to_string();
            match report.required_bytes {
                Some(required)
                    if !batch.hardlinks && mode.mode == hics_fm_core::CopyMode::Direct =>
                {
                    // Show the same safe-copy threshold that selected direct mode.
                    report.required_bytes =
                        Some(required.saturating_add(hics_fm_core::headroom(space.total_bytes)));
                    report.space_warning_kind = "short".into();
                },
                None => report.space_warning_kind = "unknown".into(),
                _ => {},
            }
        },
        Err(error)
            if matches!(&error, VfsError::NotFound { .. } | VfsError::PermissionDenied { .. })
                || matches!(&error, VfsError::Io { source, .. } if source.kind() == std::io::ErrorKind::NotADirectory) =>
        {
            report.phase = 5;
            report.error = copy_text("copy_lost", &[&error.to_string()]);
            return report;
        },
        Err(error) => {
            // REQ-OPS-953: an unmeasured filesystem is reported, not assumed to be roomy.
            report.space_warning_kind = "unreadable".into();
            report.phase = 5;
            report.error = copy_text("copy_space_failed", &[&error.to_string()]);
            return report;
        },
    }
    if preflight_step(&context, || async { Ok(()) }, &mut report, &mut last, progress)
        .await
        .is_err()
    {
        report.phase = 4;
        return report;
    }
    if !report.space_warning_kind.is_empty() && !batch.allow_low_space {
        report.phase = 6;
        report.current.clear();
        return report;
    }
    report.phase = 2;
    report.current = sources.first().map(|source| source.uri.to_string()).unwrap_or_default();
    progress(&report);
    last = tokio::time::Instant::now();
    // REQ-OPS-952: the up-front figure is a forecast. Another program can fill the disk while
    // this batch runs, and every remaining element would then fail. The space is therefore
    // re-measured as the batch proceeds, and an element that no longer fits stops it with an
    // honest report instead of a run of identical failures.
    let mut published = BTreeMap::<_, (Uri, Option<hics_fm_vfs::LocalIdentity>, _)>::new();
    let mut context = context;
    let mut groups = Group::new(
        batch.resolutions.is_empty()
            && report.total > 1
            && !batch.allow_low_space
            && mounts.lookup(&target).is_none(),
    );
    let mut pending = std::collections::VecDeque::new();
    let mut next_dispatch = 0;
    let mut recent = std::collections::VecDeque::new();
    // Drained window receipts never start a second transfer or publish direct writes.
    let idle_transfer = Arc::new(CopyProgress::default());
    let mut rest = preflight.into_iter();
    for (index, captured) in sources.iter().enumerate() {
        // Decisions are keyed by original source index, never by position in a filtered list.
        let keep_both = batch.keep_both ^ batch.exceptions.contains(&index);
        let Some(metadata) = rest.next() else {
            report.phase = 5;
            report.error = copy_text("copy_source_identity", &[]);
            return report;
        };
        let source = captured.uri.clone();
        let completed = pending.pop_front();
        if completed.is_none() {
            let regular = metadata
                .as_ref()
                .ok()
                .filter(|m| m.kind == EntryKind::File)
                .and_then(|m| m.size)
                .filter(|_| mounts.lookup(&source).is_none());
            groups.admit(regular, report.failed, &target, &mut context).await;
        }
        let group = metadata
            .as_ref()
            .ok()
            .filter(|m| m.kind == EntryKind::File)
            .and_then(|m| m.local_identity)
            .map(link_key);
        let sibling = group.and_then(|key| published.get(&key)).cloned();
        let next_needed =
            if batch.hardlinks || (sibling.is_some() && !batch.resolutions.contains_key(&index)) {
                0
            } else {
                metadata.as_ref().ok().and_then(|value| value.size).map_or(0, u128::from)
            };
        // Drain every returned receipt before observing a later cancellation,
        // mount change or shortage. The group checked space before each mutation.
        if completed.is_none() {
            // Consent covers measured scarcity only. Even an empty file needs a writable
            // directory entry. Never bypass a failed measurement or a read-only remount.
            let space = mounts
                .preflight(&target, &context, |ctx| backend.filesystem_space(&target, ctx))
                .await;
            let measured = match space {
                Err(VfsError::Cancelled | VfsError::Timeout) => {
                    report.phase = 4;
                    return report;
                },
                Err(error) => {
                    report.phase = 5;
                    report.space_warning_kind = "unreadable".into();
                    report.error = copy_text("copy_space_failed", &[&error.to_string()]);
                    return report;
                },
                Ok(space) if space.read_only => {
                    report.phase = 5;
                    report.error = copy_text("copy_readonly", &[]);
                    return report;
                },
                Ok(space) => space,
            };
            if !batch.hardlinks
                && !batch.allow_low_space
                && hics_fm_core::batch_space(index, 1, next_needed, Some(measured.available_bytes))
                    == hics_fm_core::BatchSpace::Stop
            {
                report.space_warning_kind = "short".into();
                report.available_bytes = Some(measured.available_bytes);
                report.required_bytes = Some(next_needed);
                report.copy_safety = "direct".into();
                report.phase = 6;
                report.current.clear();
                return report;
            }
            if context.check().is_err() {
                report.phase = 4;
                break;
            }
        }
        report.current = source.to_string();
        report.transfer = CopyProgressSnapshot::default();
        report.estimate = Estimate::default();
        report.pause = PauseStatus::Running;
        if last.elapsed() >= UPDATE_PERIOD {
            progress(&report);
            last = tokio::time::Instant::now();
        }
        let metadata = match metadata {
            Ok(value)
                if matches!(
                    value.kind,
                    EntryKind::File | EntryKind::Directory | EntryKind::Symlink
                ) && value.local_identity.is_some() =>
            {
                value
            },
            Ok(_) => {
                report.failed += 1;
                report.item(&source, "error", copy_text("copy_special", &[]));
                continue;
            },
            Err(error) => {
                report.failed += 1;
                report.item(&source, "error", source_error(&error));
                continue;
            },
        };
        let name = match source
            .local_bytes()
            .rsplit(|b| *b == b'/')
            .next()
            .and_then(|name| EntryName::new(name.to_vec()).ok())
        {
            Some(name) => name,
            None => {
                report.failed += 1;
                report.item(&source, "error", copy_text("copy_invalid_name", &[]));
                continue;
            },
        };
        let destination = match target.join(name.as_bytes()) {
            Ok(uri) => uri,
            Err(error) => {
                report.failed += 1;
                report.item(
                    &source,
                    "error",
                    copy_text("copy_address_failed", &[&error.to_string()]),
                );
                continue;
            },
        };
        let mut options = CopyFileOptions::private_data();
        options.reflink = settings.reflink;
        options.expected_source = metadata.local_identity;
        options.expected_target_parent = Some(target_identity);
        options.preserve_mode = true;
        options.preserve_owner = true;
        options.preserve_times = true;
        options.preserve_xattrs = true;
        options.preserve_acl = true;
        options.allow_metadata_warnings = true;
        options.strict_durability = true;
        let transfer;
        report.current_is_tree = metadata.kind == EntryKind::Directory;
        let tree = trees.remove(source.as_str());
        let mut tree_receipts = Vec::new();
        let decision = batch.resolutions.get(&index).copied();
        let replacing = matches!(decision, Some((Resolution::Replace, _)));
        let merging = matches!(decision, Some((Resolution::Merge, _)));
        let mut backup = None;
        let mut submitted = 0;
        let result = if let Some(result) = completed {
            transfer = Arc::clone(&idle_transfer);
            result
        } else {
            transfer = Arc::new(CopyProgress::default());
            let mut copy_context = mounts.copy_context(&source, &destination, &context);
            copy_context.copy_progress = Some(Arc::clone(&transfer));
            let pause_handle = context.copy_pause.clone();
            let copying = async {
                if let Some((action, observed)) = decision {
                    if mounts.lookup(&target).is_some()
                        || mounts.lookup(&source).is_some()
                        || batch.hardlinks
                        || batch.symbolic_links
                    {
                        return Err(
                            VfsError::DestinationChanged { uri: destination.clone() }.into()
                        );
                    }
                    return resolution::Pair {
                        reserved: &reserved,
                        source: &source,
                        source_info: &metadata,
                        destination: &destination,
                        parent: &target,
                        parent_id: target_identity,
                        observed,
                        tree: tree.as_ref(),
                        options,
                        max_name_bytes,
                    }
                    .execute(action, engine, backend, copy_context, &mut tree_receipts, &mut backup)
                    .await;
                }
                if batch.hardlinks {
                    let id = metadata
                        .local_identity
                        .ok_or_else(|| VfsError::SourceChanged { uri: source.clone() })?;
                    return single_receipt(
                        copy_named(
                            engine,
                            backend,
                            source.clone(),
                            destination.clone(),
                            NamedCopy::Hardlink(id, target_identity),
                            ConflictNaming { reserved: None, keep_both, max_name_bytes },
                            copy_context,
                        )
                        .await
                        .map_err(|f| f.error)?,
                    );
                }
                if !keep_both
                    && batch.exceptions.is_empty()
                    && batch.resolutions.is_empty()
                    && !batch.allow_low_space
                    && sibling.is_none()
                    && index >= next_dispatch
                    && context.batch_directory.is_some()
                {
                    let candidates = dispatch::Candidates {
                        normal_batch: settings.normal_batch,
                        recent: &recent,
                        sources: sources.get(index..).unwrap_or_default(),
                        first: &metadata,
                        rest: rest.as_slice(),
                        directory: &target,
                        mounts: &mounts,
                        options,
                    };
                    let outcomes = candidates.submit(engine, context.child()).await?;
                    next_dispatch = index + if outcomes.is_empty() { 64 } else { outcomes.len() };
                    if outcomes.is_empty() {
                        context.batch_directory = None;
                        groups.decline();
                    }
                    if !outcomes.is_empty() {
                        submitted = outcomes.len();
                        let outcomes_ok = outcomes.iter().all(Result::is_ok);
                        pending.extend(outcomes);
                        context.batch_directory = None;
                        groups = Group::new(outcomes_ok);
                        if let Some(result) = pending.pop_front() {
                            return result;
                        }
                    }
                }
                if let Some(plan) = &tree {
                    match copy_tree_with_policy(
                        engine,
                        backend,
                        plan,
                        destination.clone(),
                        options,
                        ConflictNaming { reserved: None, keep_both, max_name_bytes },
                        copy_context,
                    )
                    .await
                    {
                        Ok(receipts) => {
                            tree_receipts = receipts;
                            tree_receipts.last().cloned().ok_or_else(|| {
                                OperationError::Backend(VfsError::InvalidInput(copy_text(
                                    "copy_empty_result",
                                    &[],
                                )))
                            })
                        },
                        Err(failure) => {
                            tree_receipts = failure.completed;
                            Err(failure.error)
                        },
                    }
                } else if let Some((first, identity, stamp)) = sibling {
                    // The receipt names the newly copied inode, never the original.
                    // Reject a replaced or edited alias before linking to that receipt.
                    let current = backend
                        .stat(&source, Follow::NoFollow, StatSync::Refresh, copy_context.child())
                        .await?;
                    if current.kind != EntryKind::File
                        || !metadata
                            .local_identity
                            .zip(current.local_identity)
                            .is_some_and(|(a, b)| a.matches_observation(b))
                        || (current.size, current.mtime, current.ctime) != stamp
                    {
                        return Err(VfsError::SourceChanged { uri: source.clone() }.into());
                    }
                    let id = identity
                        .ok_or_else(|| VfsError::DestinationChanged { uri: first.clone() })?;
                    single_receipt(
                        copy_named(
                            engine,
                            backend,
                            first,
                            destination.clone(),
                            NamedCopy::Hardlink(id, target_identity),
                            ConflictNaming { reserved: None, keep_both, max_name_bytes },
                            copy_context,
                        )
                        .await
                        .map_err(|f| f.error)?,
                    )
                } else if metadata.kind == EntryKind::Symlink {
                    let symlink_options =
                        SymlinkCopyOptions::from_source(&metadata, target_identity, options)?;
                    copy_link_with_policy(
                        engine,
                        backend,
                        source.clone(),
                        destination.clone(),
                        symlink_options,
                        ConflictNaming { reserved: None, keep_both, max_name_bytes },
                        copy_context,
                    )
                    .await
                } else {
                    copy_with_policy(
                        engine,
                        backend,
                        source.clone(),
                        destination.clone(),
                        options,
                        ConflictNaming { reserved: None, keep_both, max_name_bytes },
                        copy_context,
                    )
                    .await
                }
            };
            tokio::pin!(copying);
            let mut estimator = TransferEstimate::default();
            let mut pause_changes = pause_handle.as_ref().map(|pause| pause.subscribe());
            let period = UPDATE_PERIOD;
            let mut ticks = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
            ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    biased;
                    result = &mut copying => break result,
                    _ = ticks.tick() => {
                        report.transfer = if tree.is_some() { CopyProgressSnapshot::default() } else { transfer.snapshot() };
                        let pause_changed = pause_changes.as_mut().is_some_and(|changes| {
                            let changed = changes.has_changed().unwrap_or(true);
                            drop(changes.borrow_and_update());
                            changed
                        });
                        if pause_changed { estimator = TransferEstimate::default(); }
                        report.pause = pause_handle.as_ref().map_or(PauseStatus::Running, |pause| pause.status());
                        if report.pause == PauseStatus::Running {
                            report.estimate = estimator.observe(report.transfer, Instant::now());
                        } else {
                            estimator = TransferEstimate::default();
                            report.estimate = Estimate::default();
                        }
                        if last.elapsed() >= period {
                            progress(&report);
                            last = tokio::time::Instant::now();
                        }
                    }
                }
            }
        };
        if submitted > 0 {
            // Count admitted backend windows represented in the returned prefix.
            report.windows += submitted.div_ceil(OperationEngine::COPY_PROBE_FILES);
            report.window_items += submitted;
        }
        report.changed |= !tree_receipts.is_empty();
        if decision.is_some() {
            let direct = tree_receipts
                .iter()
                .filter(|r| r.copied.is_some_and(|c| c.safety == hics_fm_vfs::CopySafety::Direct))
                .count();
            if direct > 0 {
                report.copy_safety = "direct".into();
                report.direct_copies += direct;
            }
        }
        let tree_bytes = tree_receipts
            .iter()
            .filter_map(|r| r.copied)
            .map(|r| u128::from(r.logical_bytes))
            .sum::<u128>();
        report.bytes += tree_bytes;
        report.transfer =
            if tree.is_some() { CopyProgressSnapshot::default() } else { transfer.snapshot() };
        report.estimate = Estimate::default();
        report.pause = PauseStatus::Running;
        match result {
            Ok(receipt) => {
                if let Some(backup) = backup {
                    // Staging receipts refer to a name now occupied by the old
                    // object. They must never authorize removal by batch Undo.
                    report.copied += 1;
                    let name = EntryName::new(
                        backup
                            .local_bytes()
                            .rsplit(|b| *b == b'/')
                            .next()
                            .unwrap_or_default()
                            .to_vec(),
                    )
                    .map(|name| name.display_one_line().into_owned())
                    .unwrap_or_else(|_| backup.to_string());
                    let warnings = tree_receipts.iter().any(receipt_has_warnings);
                    report.warnings += usize::from(warnings);
                    let mut detail = copy_text("copy_backup", &[&name]);
                    if warnings {
                        detail = format!("{} · {detail}", copy_text("copy_done_metadata", &[]));
                    }
                    report.committed(
                        &source,
                        if warnings { "warning" } else { "ok" },
                        detail,
                        &receipt,
                    );
                    if let Some(row) = report.rows.last_mut() {
                        row["backupUri"] = json!(backup.as_str());
                    }
                    report.completed_steps(&tree_receipts, false);
                    continue;
                }
                if let (Some(key), Some(copy)) = (group, receipt.copied) {
                    published.insert(
                        key,
                        (
                            receipt.target.clone(),
                            copy.published_identity,
                            (metadata.size, metadata.mtime, metadata.ctime),
                        ),
                    );
                }
                if !merging && receipt.copied.is_some() && created_identity(&receipt).is_some() {
                    if recent.len() == hics_fm_ops::Limits::default().operations {
                        recent.pop_front();
                    }
                    recent.push_back(receipt.op);
                }
                report.copied += 1;
                if tree.is_some() {
                    for item in &tree_receipts {
                        if let Some(identity) = created_identity(item) {
                            report.created_targets.push((item.target.to_string(), identity));
                        }
                    }
                } else if let Some(identity) = created_identity(&receipt) {
                    report.created_targets.push((receipt.target.to_string(), identity));
                }
                // REQ-OPS-955/951: the report has to say which mode actually ran, per item.
                // A direct copy is not hidden behind an aggregate count: the user needs to
                // know which files could have been left incomplete.
                if !merging
                    && receipt
                        .copied
                        .is_some_and(|copy| copy.safety == hics_fm_vfs::CopySafety::Direct)
                {
                    report.copy_safety = "direct".into();
                    report.direct_copies += 1;
                }
                let bytes = receipt.target.local_bytes();
                let name = String::from_utf8_lossy(
                    bytes.rsplit(|b| *b == b'/').next().unwrap_or_default(),
                );
                let detail = |plain, renamed| {
                    if merging || receipt.target == destination {
                        copy_text(plain, &[])
                    } else {
                        copy_text(renamed, &[&name])
                    }
                };
                if tree.is_some() {
                    let warnings = tree_receipts.iter().any(receipt_has_warnings);
                    if warnings {
                        report.warnings += 1;
                    }
                    let status = if warnings { "warning" } else { "ok" };
                    let description = if warnings {
                        detail("copy_done_metadata", "copy_renamed_metadata")
                    } else {
                        detail("copy_done", "copy_renamed")
                    };
                    if merging {
                        // The last child is not the reused destination directory.
                        // Child operation IDs belong in completedSteps only.
                        report.item(&source, status, description);
                        if let Some(row) = report.rows.last_mut() {
                            row["targetUri"] = json!(destination.as_str());
                            row["logicalBytes"] = json!(tree_bytes.to_string());
                        }
                    } else {
                        report.committed(&source, status, description, &receipt);
                    }
                    report.completed_steps(&tree_receipts, false);
                    continue;
                }
                if receipt.symlink.is_some_and(|copy| !copy.warnings.is_empty()) {
                    report.warnings += 1;
                    report.committed(
                        &source,
                        "warning",
                        detail("copy_done_metadata", "copy_renamed_metadata"),
                        &receipt,
                    );
                    continue;
                }
                if let Some(copy) = receipt.copied {
                    report.bytes += u128::from(copy.logical_bytes);
                    if !copy.warnings.is_empty() {
                        report.warnings += 1;
                        report.committed(
                            &source,
                            "warning",
                            detail("copy_done_attributes", "copy_renamed_attributes"),
                            &receipt,
                        );
                        continue;
                    }
                }
                let outcome = if batch.hardlinks {
                    detail("hardlink_done", "hardlink_renamed")
                } else if batch.symbolic_links {
                    detail("symlink_done", "symlink_renamed")
                } else {
                    detail("copy_done", "copy_renamed")
                };
                report.committed(&source, "ok", outcome, &receipt);
            },
            Err(error) => {
                let fatal = report.phase == 5
                    || matches!(
                        error,
                        OperationError::Backend(VfsError::DestinationChanged { .. })
                            | OperationError::Uncertain { .. }
                            | OperationError::Worker(_)
                            | OperationError::WorkerFailure { .. }
                            | OperationError::Journal(_)
                            | OperationError::RecoveryRequired
                    );
                let cancelled = matches!(
                    error,
                    OperationError::Backend(VfsError::Cancelled | VfsError::Timeout)
                );
                for item in tree_receipts.iter().filter(|_| !replacing) {
                    if let Some(identity) = created_identity(item) {
                        report.created_targets.push((item.target.to_string(), identity));
                    }
                }
                if cancelled && !fatal {
                    report.item(&source, "cancelled", error_message(&error));
                    report.completed_steps(&tree_receipts, false);
                    report.phase = 4;
                    break;
                }
                report.failed += 1;
                // Keep v1 failed (all unsuccessful items) for existing report readers.
                let skipped = !keep_both
                    && (merging || tree_receipts.is_empty())
                    && matches!(&error, OperationError::Backend(VfsError::Io { source, .. })
                        if source.kind() == std::io::ErrorKind::AlreadyExists);
                if skipped {
                    report.skipped += 1;
                }
                report.item(
                    &source,
                    if skipped { "skipped" } else { "error" },
                    error_message(&error),
                );
                report.completed_steps(&tree_receipts, error.nfs_metadata_denied());
                if let OperationError::Uncertain { op, .. } = &error {
                    if let Some(actual) = transfer.direct_path() {
                        report.uncertain_direct =
                            Some((actual.to_string(), transfer.snapshot().logical_bytes));
                    }
                    if let Some(Value::Object(row)) = report.rows.last_mut() {
                        row.insert("uncertain".into(), Value::Bool(true));
                        row.insert("operationId".into(), Value::String(op.to_string()));
                    }
                }
                if fatal {
                    report.phase = 5;
                    report.error = if error.nfs_metadata_denied() {
                        // The row already carries the localized server restriction.
                        copy_text("copy_stopped", &[""]).trim_end().to_owned()
                    } else if matches!(
                        error,
                        OperationError::Backend(VfsError::DestinationChanged { .. })
                    ) {
                        error_message(&error)
                    } else {
                        copy_text(
                            "copy_stopped",
                            &[&error_message(&error).chars().take(1024).collect::<String>()],
                        )
                    };
                    // A shared fence failure invalidates every unpublished
                    // receipt in this window. Drain those errors, but never
                    // start a new mutation after the first fatal result.
                    if pending.is_empty() {
                        break;
                    }
                }
            },
        }
    }
    if report.phase == 2 {
        report.phase = 3;
    }
    report.current.clear();
    report
}
fn created_identity(r: &hics_fm_ops::Receipt) -> Option<hics_fm_vfs::LocalIdentity> {
    r.created_directory
        .or(r.created_file)
        .or(r.linked_file)
        .or_else(|| r.copied.and_then(|c| c.published_identity))
        .or_else(|| r.symlink.map(|s| s.identity))
}
fn receipt_has_warnings(r: &hics_fm_ops::Receipt) -> bool {
    r.copied.is_some_and(|c| !c.warnings.is_empty())
        || r.symlink.is_some_and(|c| !c.warnings.is_empty())
        || r.directory_metadata.is_some_and(|c| !c.warnings.is_empty())
}
fn link_key(id: hics_fm_vfs::LocalIdentity) -> (u32, u32, u64, Option<(i64, u32)>) {
    (id.device_major, id.device_minor, id.inode, id.birth)
}
fn single_receipt(
    mut receipts: Vec<hics_fm_ops::Receipt>,
) -> Result<hics_fm_ops::Receipt, OperationError> {
    receipts.pop().ok_or_else(|| VfsError::InvalidInput(copy_text("copy_empty_copy", &[])).into())
}
pub(super) async fn copy_with_policy(
    engine: &OperationEngine,
    backend: &dyn VfsBackend,
    source: Uri,
    destination: Uri,
    options: CopyFileOptions,
    naming: ConflictNaming<'_>,
    context: OpContext,
) -> Result<hics_fm_ops::Receipt, OperationError> {
    single_receipt(
        copy_named(engine, backend, source, destination, NamedCopy::File(options), naming, context)
            .await
            .map_err(|f| f.error)?,
    )
}
async fn copy_link_with_policy(
    engine: &OperationEngine,
    backend: &dyn VfsBackend,
    source: Uri,
    destination: Uri,
    options: SymlinkCopyOptions,
    naming: ConflictNaming<'_>,
    context: OpContext,
) -> Result<hics_fm_ops::Receipt, OperationError> {
    single_receipt(
        copy_named(engine, backend, source, destination, NamedCopy::Link(options), naming, context)
            .await
            .map_err(|f| f.error)?,
    )
}
async fn copy_tree_with_policy(
    engine: &OperationEngine,
    backend: &dyn VfsBackend,
    plan: &TreePlan,
    destination: Uri,
    options: CopyFileOptions,
    naming: ConflictNaming<'_>,
    context: OpContext,
) -> Result<Vec<hics_fm_ops::Receipt>, hics_fm_ops::TreeCopyError> {
    copy_named(
        engine,
        backend,
        plan.entries
            .first()
            .ok_or_else(|| hics_fm_ops::TreeCopyError {
                completed: Vec::new(),
                error: VfsError::InvalidInput(copy_text("copy_empty_tree", &[])).into(),
            })?
            .source
            .clone(),
        destination,
        NamedCopy::Tree(plan, options),
        naming,
        context,
    )
    .await
}
async fn copy_named(
    engine: &OperationEngine,
    backend: &dyn VfsBackend,
    source: Uri,
    destination: Uri,
    request: NamedCopy<'_>,
    naming: ConflictNaming<'_>,
    context: OpContext,
) -> Result<Vec<hics_fm_ops::Receipt>, hics_fm_ops::TreeCopyError> {
    let mut completed = Vec::new();
    let result: Result<Vec<hics_fm_ops::Receipt>, OperationError> = async {
        let raw = destination.local_bytes();
        let split = raw
            .iter()
            .rposition(|b| *b == b'/')
            .ok_or_else(|| VfsError::InvalidInput(copy_text("copy_invalid_target", &[])))?;
        let (prefix, leaf) = raw
            .split_at_checked(split + 1)
            .ok_or_else(|| VfsError::InvalidInput(copy_text("copy_invalid_target", &[])))?;
        let name = EntryName::new(leaf.to_vec())
            .map_err(|error| VfsError::InvalidInput(error.to_string()))?;
        let prefix = prefix.to_vec();
        let first = if naming.reserved.is_some() { 2 } else { 1 };
        for number in first..=10_000 {
            context.copy_step().await?;
            let candidate = if number == 1 {
                destination.clone()
            } else {
                let name = name
                    .numbered(number, naming.max_name_bytes)
                    .ok_or_else(|| VfsError::InvalidInput(copy_text("copy_name_limit", &[])))?;
                if naming.reserved.is_some_and(|set| set.contains(name.as_bytes())) {
                    continue;
                }
                let mut bytes = prefix.clone();
                bytes.extend_from_slice(name.as_bytes());
                Uri::from_absolute_bytes(&bytes)
                    .map_err(|error| VfsError::InvalidInput(error.to_string()))?
            };
            if naming.keep_both {
                match backend
                    .stat(&candidate, Follow::NoFollow, StatSync::Refresh, context.child())
                    .await
                {
                    Ok(_) => continue,
                    Err(VfsError::NotFound { .. }) => {},
                    Err(error) => return Err(error.into()),
                }
            }
            // The stat probe only avoids wasted transfers. Atomic no-clobber publication
            // in the shared engine remains authoritative if a writer wins this race.
            match match request {
                NamedCopy::File(options) => engine
                    .execute(
                        Mutation::CopyFile { source: source.clone(), target: candidate, options },
                        context.child(),
                    )
                    .await
                    .map(|r| vec![r]),
                NamedCopy::Hardlink(expected_source, expected_parent) => engine
                    .execute(
                        Mutation::Hardlink {
                            source: source.clone(),
                            target: candidate,
                            expected_source,
                            expected_parent,
                        },
                        context.child(),
                    )
                    .await
                    .map(|r| vec![r]),
                NamedCopy::Link(options) => engine
                    .execute(
                        Mutation::CopySymlink {
                            source: source.clone(),
                            target: candidate,
                            options,
                        },
                        context.child(),
                    )
                    .await
                    .map(|r| vec![r]),
                NamedCopy::Tree(plan, options) => {
                    let parent = options.expected_target_parent.ok_or_else(|| {
                        VfsError::InvalidInput(copy_text("copy_no_identity", &[]))
                    })?;
                    match engine.copy_tree(plan, candidate, parent, options, context.child()).await
                    {
                        Ok(receipts) => Ok(receipts),
                        Err(failure) => {
                            completed = failure.completed;
                            Err(failure.error)
                        },
                    }
                },
            } {
                Err(OperationError::Backend(VfsError::Io { source, .. }))
                    if completed.is_empty()
                        && naming.keep_both
                        && source.kind() == std::io::ErrorKind::AlreadyExists =>
                {
                    continue;
                },
                result => return result,
            }
        }
        Err(VfsError::InvalidInput(copy_text("copy_exhausted", &[])).into())
    }
    .await;
    result.map_err(|error| hics_fm_ops::TreeCopyError { completed, error })
}

pub(super) fn estimate_bytes(
    mut sizes: impl Iterator<Item = Option<u64>>,
    allocation_unit: u64,
) -> Option<u128> {
    if allocation_unit == 0 {
        return None;
    }
    let unit = u128::from(allocation_unit);
    sizes.try_fold(0_u128, |sum, size| {
        let size = u128::from(size?);
        sum.checked_add(size.div_ceil(unit) * unit)
    })
}
fn source_error(error: &VfsError) -> String {
    match error {
        VfsError::SourceChanged { .. } => copy_text("copy_source_identity", &[]),
        _ => copy_text("copy_source_failed", &[&crate::model::vfs_guidance(error).to_string()]),
    }
}
pub(super) fn error_message(error: &OperationError) -> String {
    match error {
        OperationError::Backend(VfsError::Io { source, .. })
            if source.kind() == std::io::ErrorKind::AlreadyExists =>
        {
            copy_text("copy_conflict", &[])
        },
        OperationError::Backend(VfsError::PermissionDenied { .. }) => copy_text("copy_denied", &[]),
        OperationError::Backend(VfsError::NfsMetadataDenied { .. }) => {
            copy_text("copy_nfs_denied", &[])
        },
        OperationError::Uncertain { .. } if error.nfs_metadata_denied() => {
            format!("{} {}", copy_text("copy_nfs_denied", &[]), copy_text("vfs.published", &[]))
        },
        OperationError::Backend(VfsError::DestinationInsideSource { .. }) => {
            copy_text("copy_recursive", &[])
        },
        OperationError::Backend(VfsError::DestinationChanged { .. }) => {
            copy_text("copy_target_changed", &[])
        },
        OperationError::Backend(VfsError::SourceChanged { .. }) => copy_text("copy_changed", &[]),
        OperationError::Backend(VfsError::Cancelled) => copy_text("copy_cancelled", &[]),
        OperationError::Backend(reason) => crate::model::vfs_guidance(reason).to_string(),
        _ => copy_text("copy_operation_failed", &[&error.to_string()]),
    }
}

fn copy_text(code: &str, args: &[&str]) -> String {
    crate::model::message(code, args).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nfs_metadata_strict_report_roundtrip() -> Result<(), Box<dyn std::error::Error>> {
        let mut report = Report { phase: 4, total: 2, failed: 2, ..Report::default() };
        let mut requested = Vec::new();
        for (path, remote) in [("file:///a", true), ("file:///b", false)] {
            let source = Uri::parse(path)?;
            let target = Uri::parse("file:///destination")?;
            let failure = OperationError::Backend(if remote {
                VfsError::NfsMetadataDenied {
                    uri: target,
                    source: std::io::Error::from_raw_os_error(libc::EPERM),
                }
            } else {
                VfsError::PermissionDenied { uri: target }
            });
            requested.push(json!(path));
            report.item(&source, "error", error_message(&failure));
            report.completed_steps(&[], failure.nfs_metadata_denied());
        }
        let archive = archive_report(report, requested, "file:///destination".into());
        let root = tempfile::tempdir()?;
        let directory = root.path().join("reports");
        crate::report_store::save(&archive, &directory)?;
        let saved = crate::report_store::load(&directory)?.ok_or("missing archive")?.report;
        let reason = copy_text("copy_nfs_denied", &[]);
        assert_eq!(reason, "The NFS server restricts changes to file metadata.");
        assert_eq!(report_errors(&saved).matches(&reason).count(), 1);
        assert!(
            saved["results"][1].get("metadataWarnings").is_none(),
            "local refusal acquired NFS metadata"
        );
        let pages = crate::report_pages::ReportPages::new(Arc::new(saved));
        let page: Value = serde_json::from_str(&pages.search(
            0,
            true,
            "nfs",
            &tokio_util::sync::CancellationToken::new(),
        )?)?;
        assert_eq!(page["count"], 1);
        let row = &page["rows"][0];
        assert_eq!(row["uri"], "file:///a");
        assert_eq!(row["status"], "error");
        assert_eq!(row["metadataWarnings"]["nfsServerDenied"], true);
        assert_eq!(row["nfsInDetail"], true);
        assert_eq!(row["detail"], reason);
        assert!(row.get("completedSteps").is_none(), "fabricated completed steps");
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn pending_preflight_publishes_once_per_virtual_period() -> Result<(), VfsError> {
        let context = OpContext::new(DirGeneration(1));
        let mut report = Report::default();
        let start = tokio::time::Instant::now();
        let mut last = start;
        let mut observed = Vec::new();
        // Keep one request pending for 3.5 periods without disk, threads or wall-clock sleeps.
        let result = preflight_step(
            &context,
            || async {
                let timeout = tokio::time::timeout(
                    UPDATE_PERIOD * 3 + UPDATE_PERIOD / 2,
                    std::future::pending::<()>(),
                )
                .await;
                assert!(timeout.is_err(), "a pending request must not finish early");
                Ok(42)
            },
            &mut report,
            &mut last,
            &mut |_| observed.push(start.elapsed()),
        )
        .await?;
        assert_eq!(result, 42);
        assert_eq!(observed, [UPDATE_PERIOD, UPDATE_PERIOD * 2, UPDATE_PERIOD * 3]);
        Ok(())
    }
}
