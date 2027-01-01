//! listing module for model.
use super::*;
impl FolderModelRust {
    pub(super) fn initial_timeout(&self) -> bool {
        self.listing_failure == QString::from("timeout")
            && self.entries.is_empty()
            && self.watch_cancellation.is_cancelled()
    }

    pub(super) fn retryable_listing(&self) -> bool {
        self.listing_failure == QString::from("cancelled") || self.initial_timeout()
    }

    fn begin_retry(&self, uri: &Uri) -> bool {
        if self.uri.as_ref() != Some(uri) || !self.retryable_listing() {
            return false;
        }
        // Retrying rebuilds the watcher via begin_listing, bypassing request_refresh.
        hics_fm_vfs::view_cache::invalidate();
        true
    }
}

impl qobject::FolderModel {
    /// Reap abandoned mounts once per process, after a real window swap.
    /// Both sweepers use nonblocking ownership locks to skip live mounts.
    pub fn after_first_frame(&self) {
        static START: std::sync::Once = std::sync::Once::new();
        let Some(runtime) = crate::runtime_handle() else { return };
        crate::host_runtime::window_presented();
        START.call_once(|| {
            runtime.spawn(async {
                if tokio::task::spawn_blocking(|| {
                    crate::cleanup_standalone_bridge();
                    if let Err(e) = crate::sweep_archive_mounts() {
                        tracing::warn!(target: "hics_files", component = "main", detail = %e, "archive mount cleanup");
                    }
                }).await.is_err() {
                    tracing::warn!(target: "hics_files", "mount cleanup worker failed");
                }
            });
        });
    }

    /// Revoke the current directory transaction before emitting any Qt signals.
    /// The same busy flag also covers independent operations such as archive
    /// decoding. Only an initial directory transaction is cancellable here.
    pub fn cancel_listing(mut self: Pin<&mut Self>) {
        if !self.rust().listing_active || !self.rust().busy {
            return;
        }
        let Some(next) = self.rust().generation.checked_add(1) else {
            self.set_error(internal_state("directory_generation_exhausted"));
            return;
        };
        let retired = {
            let mut state = self.as_mut().rust_mut();
            state.generation = next;
            state.cancellation.cancel();
            state.refresh_cancellation.cancel();
            state.refresh_pending = refresh::Pending::Idle;
            state.metadata_window = None;
            state.selection_observation = None;
            state.entry_serial = 0;
            state.visible.clear();
            state.selection.clear();
            (std::mem::take(&mut state.entries), std::mem::take(&mut state.row_by_id))
        };
        if let Some(runtime) = crate::runtime_handle() {
            runtime.spawn_blocking(move || drop(retired));
        }
        // Signal handlers may synchronously start a different location.
        self.as_mut().set_listing_active(false);
        if self.rust().generation == next {
            self.as_mut().stop_listing_feedback();
        }
        if self.rust().generation != next {
            return;
        }
        self.as_mut().stop_watching();
        self.as_mut().set_selected_count(0);
        self.as_mut().set_total_count(0);
        if self.rust().generation != next {
            return;
        }
        self.as_mut().clear_rows(true);
        if self.rust().generation != next {
            return;
        }
        self.as_mut().set_listing_failure(QString::from("cancelled"));
        if self.rust().generation != next {
            return;
        }
        self.as_mut().set_error(message(codes::OPERATION_CANCELLED, &[]));
        if self.rust().generation == next {
            self.set_busy(false);
        }
    }

    /// Recreate the observation, watcher and token even when retrying the same URI.
    pub fn retry_listing(mut self: Pin<&mut Self>) {
        if !self.rust().busy
            && self.rust().retryable_listing()
            && let Some(uri) = self.rust().uri.clone()
        {
            self.as_mut().start_listing(uri);
        }
    }

    fn finish_listing(mut self: Pin<&mut Self>, generation: u64) {
        if self.rust().generation == generation {
            self.as_mut().set_listing_active(false);
            if self.rust().generation == generation {
                self.as_mut().stop_listing_feedback();
            }
            if self.rust().generation == generation {
                self.set_busy(false);
            }
        }
    }

    pub(super) fn resume_listing(mut self: Pin<&mut Self>, uri: Uri, projection: bool) {
        self.as_mut().rust_mut().loading_projection = projection;
        // A deferred navigation keeps the deadline of the original request.
        self.as_mut().begin_listing(uri);
        self.as_mut().rust_mut().loading_projection = false;
    }
    pub(super) fn start_listing(mut self: Pin<&mut Self>, uri: Uri) {
        if self.as_mut().redirect_locked(&uri) {
            return;
        }
        self.as_mut().arm_listing_feedback(0);
        self.begin_listing(uri);
    }
    pub(super) fn begin_listing(mut self: Pin<&mut Self>, uri: Uri) {
        self.as_mut().rust_mut().metadata_window = None;
        self.rust().filter_cancel.cancel();
        if !self.rust().tabs.switching {
            self.as_mut().rust_mut().tabs.incoming = None;
        }
        let remember = !self.rust().tabs.switching
            && !self.rust().loading_projection
            && !self.rust().busy
            && !self.rust().projecting
            && self.rust().error.is_empty()
            && self.rust().uri.as_ref().is_some_and(|old| *old != uri);
        if remember {
            self.as_mut().leaving_directory();
        }
        if !self.restored_from().is_empty() {
            self.as_mut().rust_mut().restored_from = QString::default();
            self.as_mut().restored_from_changed();
        }
        if !self.rust().loading_projection {
            self.as_mut().navigate_selection(&uri);
        }
        self.as_mut().apply_remembered_view(&uri);
        if self.rust().pending_created.as_ref().is_some_and(|pending| pending.parent != uri) {
            self.as_mut().rust_mut().pending_created = None;
        }
        self.as_mut().clear_type_ahead();
        if self.rust().projecting {
            let projection = self.rust().loading_projection;
            self.as_mut().rust_mut().pending_navigation = Some((uri, projection));
            return;
        }
        let Some(runtime) = crate::runtime_handle() else {
            self.set_error(message(codes::RUNTIME_UNAVAILABLE, &[]));
            return;
        };
        self.rust().sort_cancellation.cancel();
        self.as_mut().set_sorting(false);
        self.rust().cancellation.cancel();
        let Some(generation) = self.rust().generation.checked_add(1) else {
            self.set_error(internal_state("directory_generation_exhausted"));
            return;
        };
        self.as_mut().rust_mut().history.visit(uri.clone());
        let can_back = self.rust().history.can_back();
        let can_forward = self.rust().history.can_forward();
        self.as_mut().set_can_back(can_back);
        self.as_mut().set_can_forward(can_forward);
        let context = OpContext::new(DirGeneration(generation));
        self.as_mut().rust_mut().cancellation = context.cancellation.clone();
        self.as_mut().rust_mut().generation = generation;
        self.rust().refresh_cancellation.cancel();
        self.as_mut().rust_mut().refresh_pending = refresh::Pending::Idle;
        self.as_mut().rust_mut().watch_gate = Default::default();
        self.as_mut().set_manual_refresh_active(false);
        self.as_mut().set_refreshing(false);
        self.as_mut().rust_mut().entry_serial = 0;
        let observation = self
            .rust()
            .selection_context
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .begin_observation(uri.as_str());
        self.as_mut().rust_mut().selection_observation = Some(observation);
        let projection = self.rust().loading_projection;
        let retry = self.rust().begin_retry(&uri);
        let changed_folder = !projection && self.rust().uri.as_ref().is_some_and(|old| old != &uri);
        if changed_folder {
            self.as_mut().rust_mut().hidden_rules.leave();
        }
        let rules = self.rust().hidden_rules.snapshot(&uri);
        self.as_mut().set_personal_hidden(rules.has_rules());
        self.as_mut().set_hidden_count(0);
        // Publish the provider restriction before locationChanged can run commands.
        let read_only = navigation::initial_read_only(
            self.rust().uri.as_ref(),
            &uri,
            self.rust().volume_read_only,
        );
        self.as_mut().rust_mut().uri = Some(uri.clone());
        self.as_mut().set_volume_read_only(read_only);
        // Avoid walking the previous folder's entire index on the UI thread
        // before beginResetModel. Keep it owned until the listing task runs.
        let retired = {
            let mut state = self.as_mut().rust_mut();
            (std::mem::take(&mut state.entries), std::mem::take(&mut state.row_by_id))
        };
        self.as_mut().rust_mut().visible.clear();
        self.as_mut().set_selected_count(0);
        self.as_mut().set_total_count(0);
        self.as_mut().set_archive_truncated(false);
        self.as_mut().set_archive_ambiguous(false);
        self.as_mut().set_archive_encoding(0);
        self.as_mut().clear_rows(changed_folder);
        self.as_mut().set_busy(true);
        if changed_folder || self.rust().tabs.switching {
            // The old rows are already gone. Reapplying a filter here would
            // incorrectly publish an empty selection for the incoming folder.
            self.as_mut().rust_mut().highlights = None;
            self.as_mut().rust_mut().filter.clear();
            self.as_mut().rust_mut().published_filter = Arc::default();
            self.as_mut().set_filter_error(QString::default());
            self.as_mut().set_filter_error_span(None);
            self.as_mut().set_filter_candidate_count(0);
            self.as_mut().filter_state_changed();
        }
        self.as_mut().set_listing_failure(QString::default());
        self.as_mut().set_location(QString::from(location_text(&uri)));
        self.as_mut().set_error(QString::default());
        if uri.is_virtual() {
            self.as_mut().stop_watching();
            self.as_mut().rust_mut().selection.clear();
        } else {
            self.as_mut().start_watching(uri.clone());
        }
        self.as_mut().set_listing_active(true);
        if self.rust().generation != generation {
            return;
        }
        let qt_thread = self.qt_thread();
        let descending = self.rust().sort_descending;
        let field = decode_sort_field(self.rust().sort_field).unwrap_or_default();
        let sort = EntrySort {
            group: self.rust().group_field,
            secondary: secondary_key(self.rust().secondary_sort),
            field,
            descending,
            directories_first: !self.rust().mix_directories,
        };
        let mime_rows = Arc::clone(&self.rust().mime_rows);
        let collapsed = self.rust().collapsed_groups.clone();
        let show_hidden = self.rust().show_hidden;
        let cancellation = context.cancellation.clone();
        let failure_target = qt_thread.clone();
        let work = async move {
            #[cfg(test)]
            if crate::trash_model::panic_probe_enabled() && uri.local_bytes().ends_with(b"/broken")
            {
                tokio::task::yield_now().await;
                std::panic::resume_unwind(Box::new("private payload"));
            }
            use hics_fm_vfs::view_cache;
            if retired.0.len() > 1024 {
                if tokio::task::spawn_blocking(move || drop(retired)).await.is_err() {
                    tracing::warn!("directory snapshot cleanup failed");
                }
            } else {
                drop(retired);
            }
            if cancellation.is_cancelled() {
                return;
            }
            let order = format!("{sort:?}");
            let ticket = view_cache::generation();
            // The preview and its immediate miss share one scheduling decision.
            // A subsequent refresh always resolves the mount again.
            let mount = collection::listing_mount(&uri).await;
            let cached = if changed_folder && !uri.is_virtual() {
                view_cache::preview(&uri, &order, mount.is_some(), false)
            } else {
                None
            };
            let provisional = cached.is_some();
            let result = if let Some(rows) = cached {
                Ok((rows, false, false))
            } else {
                let result = collection::initial(
                    &uri,
                    context.child(),
                    sort,
                    show_hidden,
                    retry,
                    mount,
                    Arc::clone(&mime_rows),
                )
                .await;
                if cancellation.is_cancelled() {
                    return;
                }
                if let Ok((rows, false, _)) = &result {
                    view_cache::publish(ticket, &uri, &order, rows);
                }
                result
            };
            match result {
                Ok((mut entries, deferred, batch_mime)) => {
                    let hidden_count = rules.apply(&mut entries);
                    let total = entries.len();
                    let mut batches = listing_batches(entries);
                    let mut next_delivery = None;
                    let mut pace = super::listing_pace::Pace::default();
                    loop {
                        if cancellation.is_cancelled() {
                            return;
                        }
                        let Some(batch) = batches.next() else { break };
                        let batch = if batch_mime {
                            match collection::describe_batch(
                                uri.clone(),
                                batch,
                                context.child(),
                                Arc::clone(&mime_rows),
                            )
                            .await
                            {
                                Ok(batch) => batch,
                                Err(error) => {
                                    let failure = listing_failure_kind(&error);
                                    let message = crate::model::message(
                                        "action_location",
                                        &[&error.to_string()],
                                    )
                                    .to_string();
                                    crate::delivery(qt_thread.queue(move |mut model| {
                                        crate::require_gui_thread();
                                        if model.rust().generation == generation {
                                            model
                                                .as_mut()
                                                .set_listing_failure(QString::from(failure));
                                            model.as_mut().set_error(QString::from(&message));
                                            model.as_mut().finish_listing(generation);
                                        }
                                    }));
                                    return;
                                },
                            }
                        } else {
                            batch
                        };
                        let mut visibility = Vec::with_capacity(batch.len());
                        let mut serial = 0;
                        let mut ambiguous = false;
                        let mut projected = match batch
                            .iter()
                            .map(|entry| {
                                serial = serial.max(entry.id.0);
                                ambiguous |=
                                    entry.archive_names.as_ref().is_some_and(|n| n.uncertain);
                                visibility.push((
                                    entry.id,
                                    entry.hidden_in_view(),
                                    sort.folded(entry, &collapsed),
                                ));
                                make_row(&uri, entry, &mime_rows)
                            })
                            .collect::<Result<Vec<_>, _>>()
                        {
                            Ok(rows) => rows,
                            Err(_) => {
                                if qt_thread
                                    .queue(move |mut model| {
                                        crate::require_gui_thread();
                                        if model.rust().generation == generation {
                                            model
                                                .as_mut()
                                                .set_error(internal_state("directory_row_invalid"));
                                            model.as_mut().finish_listing(generation);
                                        }
                                    })
                                    .is_err()
                                {
                                    return;
                                }
                                return;
                            },
                        };
                        // Prepare the next batch during the quiet period. Start the
                        // interval at GUI acknowledgement so stalls cannot cause bursts.
                        if let Some(deadline) = next_delivery {
                            tokio::select! {
                                biased;
                                _ = cancellation.cancelled() => return,
                                _ = pace.wait(deadline) => {}
                            }
                        }
                        let (ack, received) = tokio::sync::oneshot::channel();
                        if qt_thread
                            .queue(move |mut model| {
                                crate::require_gui_thread();
                                if model.rust().generation == generation {
                                    let offset = model.rust().entries.len();
                                    if offset == 0 && deferred {
                                        model.as_mut().rust_mut().metadata_window =
                                            Some(window::Request::initial(generation));
                                    }
                                    if offset == 0 {
                                        if let Some(n) =
                                            batch.first().and_then(|e| e.archive_names.as_ref())
                                        {
                                            model.as_mut().set_archive_encoding(
                                                i32::try_from(n.selected).unwrap_or_default(),
                                            );
                                        }
                                        model.as_mut().set_archive_truncated(
                                            batch.first().is_some_and(|e| e.archive_truncated),
                                        );
                                    }
                                    if ambiguous {
                                        model.as_mut().set_archive_ambiguous(true);
                                    }
                                    if model.rust().generation != generation {
                                        return;
                                    }
                                    // Reject a shared snapshot before changing row indexes.
                                    // No signals can re-enter between this check and commit.
                                    if Arc::get_mut(&mut model.as_mut().rust_mut().entries)
                                        .is_none()
                                    {
                                        model
                                            .as_mut()
                                            .set_error(internal_state("directory_snapshot_shared"));
                                        model.as_mut().finish_listing(generation);
                                        return;
                                    }
                                    // The worker has built a contiguous row array. Recheck
                                    // live visibility without allocating a second copy of it.
                                    let state = model.as_mut().rust_mut().get_mut();
                                    state.entry_serial = state.entry_serial.max(serial);
                                    if !state.filter.needle().is_empty() {
                                        projected.clear();
                                    } else {
                                        project_visible(
                                            &mut projected, visibility, state.show_hidden, offset,
                                            &mut state.visible, &mut state.row_by_id,
                                        );
                                    }
                                    if let Some(entries) =
                                        Arc::get_mut(&mut model.as_mut().rust_mut().entries)
                                    {
                                        append_batch(entries, batch, total);
                                        model.as_mut().append_rows(&projected);
                                    } else {
                                        model
                                            .as_mut()
                                            .set_error(internal_state("directory_snapshot_shared"));
                                        model.as_mut().finish_listing(generation);
                                    }
                                } else {
                                    return;
                                }
                                // Acknowledge immediately after synchronous publication.
                                // Destruction of the worker rows overlaps the quiet period.
                                if ack.send(()).is_err() { tracing::debug!(target:"hics_files", component="model/listing", "Request closed before reply"); }
                            })
                            .is_err()
                        {
                            return;
                        }
                        tokio::select! {
                            biased;
                            _ = cancellation.cancelled() => return,
                            result = received => if result.is_err() { return; }
                        }
                        next_delivery = Some(
                            tokio::time::Instant::now() + std::time::Duration::from_millis(16),
                        );
                    }
                    crate::delivery(qt_thread.queue(move |mut model| {
                        crate::require_gui_thread();
                        if model.rust().generation == generation {
                            model.as_mut().set_hidden_count(hidden_count);
                            if provisional {
                                model.as_mut().finish_listing(generation);
                                if model.rust().generation == generation {
                                    model.as_mut().rust_mut().refresh_pending =
                                        refresh::Pending::Required;
                                    model.flush_refresh();
                                }
                                return;
                            }
                            model.as_mut().publish_total_count();
                            model.as_mut().observe_selection_parent();
                            if !model.rust().filter.needle().is_empty() {
                                model.as_mut().apply_filter();
                            } else if !projection {
                                let saved = if let Some(view) = model.rust().tabs.incoming.as_ref()
                                {
                                    view.saved_filter.clone()
                                } else {
                                    model.rust().uri.as_ref().and_then(|current| {
                                        let (path, important) = folder_state_key(current);
                                        let key =
                                            hics_fm_core::FolderKey { path: &path, important };
                                        crate::view_store::store(|store| {
                                            store.resolve(&key).saved_filter
                                        })
                                    })
                                };
                                if let Some((text, kind, case_sensitive)) = saved {
                                    model.as_mut().set_filter(
                                        &QString::from(text),
                                        kind,
                                        case_sensitive,
                                    );
                                }
                            }
                            if model.rust().generation != generation {
                                return;
                            }
                            model.as_mut().finish_listing(generation);
                            if model.rust().generation != generation {
                                return;
                            }
                            model.as_mut().publish_pending_created(generation);
                            if deferred && model.rust().generation == generation {
                                model.as_mut().rust_mut().refresh_pending =
                                    refresh::Pending::Required;
                                model.flush_refresh();
                            }
                        }
                    }));
                },
                Err(error) => {
                    let failure = listing_failure_kind(&error);
                    let message = if matches!(
                        error,
                        VfsError::Unsupported { op: "read_rar", scheme: "archive" }
                    ) {
                        crate::model::message("archive_rar_disabled", &[])
                    } else if matches!(
                        error,
                        VfsError::Unsupported { op: "solid_over_limit", scheme: "archive" }
                    ) {
                        crate::model::message("archive_solid_limit", &[])
                    } else {
                        crate::model::message("action_location", &[&error.to_string()])
                    }
                    .to_string();
                    crate::delivery(qt_thread.queue(move |mut model| {
                        crate::require_gui_thread();
                        if model.rust().generation == generation {
                            // Polls queued while the first batch was stalled must not
                            // immediately disable Retry with another background scan.
                            if failure == "timeout" && model.rust().entries.is_empty() {
                                model.as_mut().rust_mut().refresh_pending = refresh::Pending::Idle;
                                model.as_mut().stop_watching();
                                if model.rust().generation != generation {
                                    return;
                                }
                            }
                            model.as_mut().set_listing_failure(QString::from(failure));
                            if model.rust().generation != generation {
                                return;
                            }
                            model.as_mut().set_error(QString::from(&message));
                            model.as_mut().finish_listing(generation);
                        }
                    }));
                },
            }
        };
        runtime.spawn(async move {
            if crate::worker::recover_worker("folder.list", work).await.is_ok() {
                return;
            }
            crate::delivery(failure_target.queue(move |mut model| {
                crate::require_gui_thread();
                if model.rust().generation != generation || !model.rust().busy {
                    return;
                }
                model.as_mut().set_listing_failure(QString::from("other"));
                if model.rust().generation == generation {
                    model.as_mut().set_error(message("vfs.worker", &[]));
                    model.as_mut().finish_listing(generation);
                }
            }));
        });
    }
}

impl qobject::FolderModel {
    pub fn choose_archive_encoding(mut self: Pin<&mut Self>, mode: i32) {
        if !(0..=5).contains(&mode)
            || self.rust().busy
            || self.rust().sorting
            || self.rust().projecting
            || self.rust().refreshing
        {
            return;
        }
        let Some(uri) = self.rust().uri.clone().filter(Uri::is_archive) else { return };
        let Some(handle) = crate::runtime_handle() else { return };
        let state = self.rust();
        let Some(names) = state.entries.first().and_then(|e| e.archive_names.as_ref()) else {
            return;
        };
        let key = names.key.clone();
        let generation = state.generation;
        let cancellation = state.cancellation.clone();
        let snapshot = state.entries.clone();
        let visible = state.visible.clone();
        let mimes = state.mime_rows.clone();
        let qt = self.qt_thread();
        self.as_mut().set_busy(true);
        handle.spawn(async move {
            let selected = usize::try_from(mode).unwrap_or_default();
            let result = tokio::task::spawn_blocking(move || {
                // PERF: row/ownership_100k. The previous projection stays readable.
                let mut entries = Arc::unwrap_or_clone(snapshot);
                for entry in &mut entries {
                    if cancellation.is_cancelled() {
                        return None;
                    }
                    hics_fm_backend_archive::select_encoding(entry, selected);
                }
                let updates = visible
                    .into_iter()
                    .enumerate()
                    .map(|(i, index)| {
                        Some(qobject::RowInsertion {
                            row: i32::try_from(i).ok()?,
                            entry: make_row(&uri, entries.get(index)?, &mimes).ok()?,
                        })
                    })
                    .collect::<Option<Vec<_>>>()?;
                Some((entries, updates))
            })
            .await;
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if model.rust().generation != generation {
                    return;
                }
                if let Some((entries, _)) =
                    result.ok().flatten().filter(|(_, updates)| model.as_mut().update_rows(updates))
                {
                    model.as_mut().rust_mut().entries = Arc::new(entries);
                    crate::view_store::archive_encoding(&key, Some(selected));
                    model.as_mut().set_archive_encoding(mode);
                } else {
                    model.as_mut().set_error(internal_state("archive_encoding"));
                }
                model.as_mut().set_busy(false);
            }));
        });
    }
}

fn listing_batches<T>(entries: Vec<T>) -> impl Iterator<Item = Vec<T>> {
    const LIMIT: usize = 1024;
    let (single, rest) = if entries.len() <= LIMIT {
        ((!entries.is_empty()).then_some(entries), Vec::new())
    } else {
        (None, entries)
    };
    let mut rest = rest.into_iter();
    single.into_iter().chain(std::iter::from_fn(move || {
        (!rest.as_slice().is_empty()).then(|| rest.by_ref().take(LIMIT).collect())
    }))
}

fn append_batch<T>(entries: &mut Vec<T>, batch: Vec<T>, total: usize) {
    if entries.is_empty() {
        // A complete listing can transfer the worker allocation directly to Qt.
        if batch.len() == total {
            *entries = batch;
            return;
        }
        entries.reserve_exact(total);
    }
    entries.extend(batch);
}

/// Keep original entry offsets (including hidden and collapsed predecessors)
/// while compacting only the published rows in place.
fn project_visible<T>(
    rows: &mut Vec<T>,
    visibility: Vec<(EntryId, bool, bool)>,
    show_hidden: bool,
    offset: usize,
    visible: &mut Vec<usize>,
    positions: &mut BTreeMap<EntryId, i32>,
) {
    debug_assert_eq!(rows.len(), visibility.len());
    let mut entries = visibility.into_iter().enumerate();
    visible.reserve(rows.len());
    rows.retain(|_| {
        let Some((index, (id, hidden, folded))) = entries.next() else { return false };
        if folded || (hidden && !show_hidden) {
            return false;
        }
        let Ok(position) = i32::try_from(visible.len()) else { return false };
        positions.insert(id, position);
        visible.push(offset + index);
        true
    });
}

#[cfg(test)]
#[test]
fn projection_preserves_offsets_across_hidden_and_folded_rows() {
    for show_hidden in [true, false] {
        let mut rows = vec![1, 2, 3];
        let backing = rows.as_ptr();
        let mut visible = vec![2];
        let mut positions = BTreeMap::from([(EntryId(99), 0)]);
        project_visible(
            &mut rows,
            vec![(EntryId(1), true, false), (EntryId(2), false, true), (EntryId(3), false, false)],
            show_hidden,
            5,
            &mut visible,
            &mut positions,
        );
        assert_eq!(rows.as_ptr(), backing, "worker allocation replaced");
        assert_eq!(rows, if show_hidden { vec![1, 3] } else { vec![3] });
        assert_eq!(visible, if show_hidden { vec![2, 5, 7] } else { vec![2, 7] });
        assert_eq!(positions.get(&EntryId(3)), Some(&if show_hidden { 2 } else { 1 }));
        assert_eq!(positions.get(&EntryId(2)), None);
        assert_eq!(positions.get(&EntryId(99)), Some(&0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retry_invalidates_only_when_reopening_the_failed_location()
    -> Result<(), Box<dyn std::error::Error>> {
        use hics_fm_vfs::view_cache;
        let uri = Uri::parse("file:///retry")?;
        let other = Uri::parse("file:///other")?;
        let mut model = FolderModelRust::default();
        assert!(!model.begin_retry(&uri), "no failed location");
        model.uri = Some(uri.clone());
        assert!(!model.begin_retry(&uri), "healthy listing treated as a retry");
        model.listing_failure = QString::from("timeout");
        assert!(!model.begin_retry(&uri), "active watcher means a refresh failure");
        model.watch_cancellation.cancel();
        for failure in ["timeout", "cancelled"] {
            model.listing_failure = QString::from(failure);
            assert!(!model.begin_retry(&other), "navigation inherited retry");
            let ticket = view_cache::generation();
            assert!(model.begin_retry(&uri), "retry missed {failure}");
            assert_ne!(view_cache::generation(), ticket, "stale listing ticket survived");
            let stale =
                DirEntry::new(EntryId(1), EntryName::new(b"stale".to_vec())?, EntryKind::File);
            view_cache::publish(ticket, &uri, "retry-test", &[stale]);
            assert!(
                view_cache::preview(&uri, "retry-test", false, false).is_none(),
                "stale listing published after {failure}"
            );
        }
        Ok(())
    }

    #[test]
    fn listing_transfers_single_batch_and_preserves_delivery_boundaries() {
        for total in [0, 1, 1024, 1025, 2048, 2049, 10_000] {
            let rows: Vec<_> = (0..total).collect();
            let backing = rows.as_ptr();
            let mut published = Vec::new();
            for batch in listing_batches(rows) {
                assert!(!batch.is_empty(), "Listing batches must contain at least one row");
                assert_eq!(batch.len(), (total - published.len()).min(1024));
                append_batch(&mut published, batch, total);
            }
            assert!(
                published.iter().copied().eq(0..total),
                "Publishing batches must preserve every listing row in order"
            );
            if (1..=1024).contains(&total) {
                assert_eq!(published.as_ptr(), backing);
            }
        }
    }
}
