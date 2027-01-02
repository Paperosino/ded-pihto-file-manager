//! selection module for model.
use super::*;
impl qobject::FolderModel {
    pub fn selected_names_json(&self) -> QString {
        let mut names = Vec::new();
        let mut rows: Vec<i32> = self
            .rust()
            .selection
            .ids()
            .filter_map(|id| self.rust().row_by_id.get(&id).copied())
            .collect();
        rows.sort_unstable();
        for row in rows.into_iter().take(50) {
            if let Some(name) = self.entry_at_row(row) {
                names.push(name.name.display_one_line().into_owned());
            }
        }
        QString::from(&serde_json::to_string(&names).unwrap_or_else(|_| String::from("[]")))
    }

    pub fn tree_list(self: Pin<&mut Self>, path: &QString) {
        let text = path.to_string();
        let parsed = if text.starts_with("file://") {
            Uri::parse(&text)
        } else {
            Uri::from_absolute_bytes(text.as_bytes())
        };
        let Ok(uri) = parsed else {
            self.tree_set_children(path, &QString::from("[]"), true);
            return;
        };
        let requested = path.clone();
        let Some(runtime) = crate::runtime_handle() else {
            self.tree_set_children(&requested, &QString::from("[]"), true);
            return;
        };
        let semaphore = self
            .rust()
            .tree_parallel
            .get_or_init(|| Arc::new(tokio::sync::Semaphore::new(8)))
            .clone();
        let Ok(permit) = semaphore.try_acquire_owned() else {
            self.tree_set_children(&requested, &QString::from("[]"), true);
            return;
        };
        let cancellation = self
            .rust()
            .tree_cancellation
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .child_token();
        let generation = self.rust().generation;
        let show_hidden = self.rust().show_hidden;
        let rules = self.rust().hidden_rules.snapshot_child(&uri);
        let tree_epoch = self.rust().tree_epoch.load(std::sync::atomic::Ordering::Relaxed);
        let selection_owner = Arc::clone(&self.rust().selection_context);
        let observation = selection_owner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .begin_observation(uri.as_str());
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let _permit = permit;
            let mut context = OpContext::new(DirGeneration(generation));
            context.cancellation = cancellation;
            let listed = crate::worker::recover_worker("tree.children", async {
                #[cfg(test)]
                crate::worker::progress_fault().await;
                let names = crate::model::list_tree_children(&uri, context.child(), true).await?;
                let excluded = if !show_hidden && uri.is_local() && names.contains("/.hidden") {
                    hidden::local_names(&uri, &context).await
                } else {
                    Default::default()
                };
                Ok::<_, VfsError>((names, excluded))
            })
            .await;
            // The Qt thread delivers the result; the model is not touched from here.
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if model.rust().generation != generation
                    || model.rust().tree_epoch.load(std::sync::atomic::Ordering::Relaxed)
                        != tree_epoch
                {
                    return;
                }
                match listed {
                    Ok(Ok((names, excluded))) => {
                        let Ok(mut values) = serde_json::from_str::<Vec<serde_json::Value>>(&names)
                        else {
                            return;
                        };
                        let receipts: Vec<_> = values
                            .iter()
                            .filter_map(|value| {
                                let source = crate::copy_sources::decode(
                                    value.get("sourceSnapshot").and_then(|v| v.as_str())?,
                                )
                                .ok()?
                                .into_iter()
                                .next()?;
                                Some((source.uri.to_string(), source.expected?))
                            })
                            .collect();
                        if Arc::ptr_eq(&selection_owner, &model.rust().selection_context) {
                            selection_owner
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner)
                                .finish_observation(
                                    &observation,
                                    &receipts,
                                    receipts.len() == values.len(),
                                );
                        }
                        if !show_hidden {
                            values.retain(|value| {
                                value
                                    .get("uri")
                                    .and_then(|v| v.as_str())
                                    .and_then(|text| Uri::parse(text).ok())
                                    .is_some_and(|uri| {
                                        !uri.local_bytes()
                                            .rsplit(|byte| *byte == b'/')
                                            .next()
                                            .is_some_and(|name| {
                                                name.starts_with(b".")
                                                    || excluded.contains(name)
                                                    || rules.contains(name)
                                            })
                                    })
                            });
                        }
                        let visible = serde_json::to_string(&values).unwrap_or_default();
                        model.as_mut().tree_set_children(
                            &requested,
                            &QString::from(&visible),
                            false,
                        );
                        model.as_mut().sync_selection_context();
                    },
                    Ok(Err(_)) | Err(()) => {
                        model.as_mut().tree_set_children(&requested, &QString::from("[]"), true)
                    },
                }
            }));
        });
    }

    pub fn escape_layer(&self, flags: u32) -> i32 {
        // A bitmask rather than seven booleans: the layer order is the interesting part and
        // seven positional flags make a call site unreadable and easy to mis-order.
        let state = hics_fm_core::EscapeState {
            filter: flags & escape_flags::FILTER != 0,
            quick_view: flags & escape_flags::QUICK_VIEW != 0,
            dialog: flags & escape_flags::DIALOG != 0,
            menu: flags & escape_flags::MENU != 0,
            rename: flags & escape_flags::RENAME != 0,
            new_folder: flags & escape_flags::NEW_FOLDER != 0,
            type_ahead: flags & escape_flags::TYPE_AHEAD != 0,
            selection: !self.rust().selection.is_empty(),
        };
        match state.next_layer() {
            hics_fm_core::EscapeLayer::Filter => 1,
            hics_fm_core::EscapeLayer::QuickView => 2,
            hics_fm_core::EscapeLayer::Dialog => 3,
            hics_fm_core::EscapeLayer::Menu => 4,
            hics_fm_core::EscapeLayer::Rename => 5,
            hics_fm_core::EscapeLayer::NewFolder => 6,
            hics_fm_core::EscapeLayer::TypeAhead => 7,
            hics_fm_core::EscapeLayer::Selection => 8,
            _ => 0,
        }
    }

    /// Prefer a visible non-ASCII member without scanning the entire archive.
    pub fn archive_name_sample(&self) -> QString {
        let sample = (0..32)
            .map_while(|row| self.entry_at_row(row))
            .find(|entry| !entry.name.as_bytes().is_ascii())
            .or_else(|| self.entry_at_row(0));
        sample.map(|entry| QString::from(&crate::row::display_row_name(entry))).unwrap_or_default()
    }
    pub fn row_name(&self, row: i32) -> QString {
        QString::from(
            &self
                .entry_at_row(row)
                .map(|entry| String::from_utf8_lossy(entry.name.as_bytes()).into_owned())
                .unwrap_or_default(),
        )
    }
    pub fn open_row(self: Pin<&mut Self>, row: i32) {
        let uri = self
            .entry_at_row(row)
            .filter(|entry| entry.kind == EntryKind::Directory)
            .and_then(|entry| entry.resolve_uri(self.rust().uri.as_ref()?).ok());
        if let Some(uri) = uri {
            self.start_listing(uri);
        }
    }
    pub fn go_back(mut self: Pin<&mut Self>) {
        let uri = if self.rust().tabs.locked {
            self.rust().history.clone().back()
        } else {
            self.as_mut().rust_mut().history.back()
        };
        if let Some(uri) = uri {
            self.start_listing(uri);
        }
    }
    pub fn go_forward(mut self: Pin<&mut Self>) {
        let uri = if self.rust().tabs.locked {
            self.rust().history.clone().forward()
        } else {
            self.as_mut().rust_mut().history.forward()
        };
        if let Some(uri) = uri {
            self.start_listing(uri);
        }
    }
    /// The active history, shared with goBack/goForward, in visit order.
    pub fn history_json(&self) -> QString {
        let history = &self.rust().history;
        QString::from(
            &serde_json::json!({
                "items": history.visits().iter().map(Uri::as_str).collect::<Vec<_>>(),
                "at": history.cursor(),
            })
            .to_string(),
        )
    }
    /// Reject a stale dialog or a pending navigation before editing either branch.
    pub fn forget_history(mut self: Pin<&mut Self>, index: i32, snapshot: &QString) -> bool {
        if index < -1
            || self.rust().busy
            || self.rust().refreshing
            || &self.history_json() != snapshot
        {
            return false;
        }
        if !self.as_mut().rust_mut().history.forget(usize::try_from(index).ok()) {
            return false;
        }
        let history = &self.rust().history;
        let (back, forward) = (history.can_back(), history.can_forward());
        self.as_mut().set_can_back(back);
        self.as_mut().set_can_forward(forward);
        true
    }
    /// Seek to a retained visit and start listing it through the normal navigation path.
    pub fn go_history(mut self: Pin<&mut Self>, index: i32) -> bool {
        let Ok(index) = usize::try_from(index) else { return false };
        let Some(uri) = (if self.rust().tabs.locked {
            self.rust().history.clone().seek(index)
        } else {
            self.as_mut().rust_mut().history.seek(index)
        }) else {
            return false;
        };
        self.start_listing(uri);
        true
    }
    pub fn select_row(mut self: Pin<&mut Self>, row: i32, modifiers: i32) {
        if self.rust().busy || self.rust().projecting {
            return;
        }
        let Some(id) = self.entry_at_row(row).map(|entry| entry.id) else {
            return;
        };
        if self.rust().uri.as_ref().is_some_and(Uri::is_virtual) {
            // Archive entry IDs live only within this listing generation.
            let order = self.visible_order();
            let selection = &mut self.as_mut().rust_mut().selection;
            match modifiers & 3 {
                1 => selection.toggle(id),
                2 => selection.select_range(id, &order),
                3 => selection.add_range(id, &order),
                _ => selection.replace(id),
            }
            self.sync_selection_context();
            return;
        }
        let order = self.context_order();
        let Some(target) = self.entry_receipt(id) else { return };
        self.rust()
            .selection_context
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .select(&target, modifiers, &order);
        self.sync_selection_context();
    }
    pub fn move_selection_cursor(mut self: Pin<&mut Self>, row: i32) {
        if self.rust().busy || self.rust().projecting || self.entry_at_row(row).is_none() {
            return;
        }
        let uri = self.row_uri(row).to_string();
        if uri.is_empty() {
            return;
        }
        self.rust()
            .selection_context
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .move_lead(&uri);
        self.as_mut().sync_selection_context();
    }
    pub fn anchor_range(mut self: Pin<&mut Self>, row: i32) {
        if let Some(target) = self.entry_at_row(row).and_then(|entry| self.entry_receipt(entry.id))
        {
            self.rust()
                .selection_context
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .anchor_if_absent(&target.0);
            self.as_mut().sync_selection_context();
        }
    }
    /// Only the current preview accepts projection indices. A structural
    /// change cancels it before the projection can reassign an index.
    pub fn preview_rows(mut self: Pin<&mut Self>, rows: &QString) {
        if self.rust().busy || self.rust().projecting {
            return;
        }
        let Ok(rows) = serde_json::from_str::<Vec<i32>>(&rows.to_string()) else { return };
        let Some(receipts) = rows
            .into_iter()
            .map(|row| self.entry_receipt(self.entry_at_row(row)?.id))
            .collect::<Option<Vec<_>>>()
        else {
            return;
        };
        {
            let mut context = self
                .rust()
                .selection_context
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if !context.preview_active() {
                return;
            }
            context.select_all(&receipts);
        }
        self.as_mut().sync_selection_context();
        self.publish_total_count();
    }

    /// Replace the selection with the visible rows named by `sources_json`.
    ///
    /// The rubber band already knows which rows it intersects; this only maps those
    /// URIs onto the current projection, so the hit test stays where the rectangles are
    /// and the model never guesses geometry. Unmatched URIs are dropped rather than
    /// selected by name, and the empty set is a legitimate result of a band over empty
    /// space (REQ-SEL-037 restores through `restore_selection_sources`).
    pub fn select_sources(mut self: Pin<&mut Self>, sources_json: &QString) -> i32 {
        if self.rust().busy || self.rust().projecting {
            return -1;
        }
        let Some(parent) = self.rust().uri.clone() else {
            return -1;
        };
        let text = sources_json.to_string();
        let wanted = if text == "[]" {
            Vec::new()
        } else {
            let Ok(wanted) = crate::copy_sources::decode(&text) else { return -1 };
            wanted
        };
        let wanted: BTreeMap<String, Option<hics_fm_vfs::LocalIdentity>> =
            wanted.into_iter().map(|source| (source.uri.to_string(), source.expected)).collect();
        let order = self.visible_order();
        let selected: Vec<EntryId> = order
            .iter()
            .filter(|id| {
                self.rust()
                    .row_by_id
                    .get(id)
                    .and_then(|row| self.entry_at_row(*row))
                    .and_then(|entry| entry.resolve_uri(&parent).ok())
                    .is_some_and(|uri| {
                        wanted.get(uri.as_str()).is_some_and(|identity| {
                            self.entry_receipt(**id)
                                .is_some_and(|(_, actual)| *identity == Some(actual))
                        })
                    })
            })
            .copied()
            .collect();
        self.as_mut().replace_context_ids(&selected);
        self.publish_selection();
        i32::try_from(selected.len()).unwrap_or(i32::MAX)
    }
    /// Republish how many entries the folder holds.
    ///
    /// The count changes on a listing, on a hidden toggle and on a filter, so every path
    /// that rebuilds `visible` or `entries` ends here; QML compares it for the "of M"
    /// part of REQ-SEL-024 and nothing else reads it.
    pub(crate) fn refresh_total_count(mut self: Pin<&mut Self>) {
        self.as_mut().publish_total_count();
    }
    pub(super) fn publish_total_count(mut self: Pin<&mut Self>) {
        let total = i32::try_from(self.rust().entries.len()).unwrap_or(i32::MAX);
        self.as_mut().set_total_count(total);
    }
    pub fn select_all(mut self: Pin<&mut Self>) {
        if self.rust().busy || self.rust().projecting {
            return;
        }
        if self.rust().uri.as_ref().is_some_and(Uri::is_virtual) {
            let order = self.visible_order();
            self.as_mut().rust_mut().selection.select_all(&order);
            self.sync_selection_context();
            return;
        }
        let order: Vec<_> = self.visible_order();
        self.as_mut().replace_context_ids(&order);
        self.publish_selection();
    }
    pub fn cancel_pattern(self: Pin<&mut Self>) {
        self.rust().pattern_cancel.cancel();
    }

    pub fn select_pattern(mut self: Pin<&mut Self>, pattern: &QString, action: i32, tree: bool) {
        self.as_mut().cancel_pattern();
        let Some(runtime) = crate::runtime_handle() else {
            self.pattern_finished(2);
            return;
        };
        let state = self.rust();
        if state.busy
            || state.projecting
            || state.sorting
            || state.refreshing
            || !(0..=2).contains(&action)
        {
            self.pattern_finished(2);
            return;
        }
        let order = if tree { self.tree_context_order() } else { self.context_order() };
        let generation = state.generation;
        let sensitive = state.filter_case_sensitive;
        let owner = Arc::clone(&state.selection_context);
        let revision = owner.lock().unwrap_or_else(std::sync::PoisonError::into_inner).revision();
        let cancel = CancellationToken::new();
        self.as_mut().rust_mut().pattern_cancel = cancel.clone();
        let pattern = pattern.to_string();
        let qt = self.qt_thread();
        runtime.spawn_blocking(move || {
            let result = crate::worker::catch_blocking("selection.pattern", || {
                #[cfg(test)]
                if crate::trash_model::panic_probe_enabled() {
                    std::panic::resume_unwind(Box::new("private payload"));
                }
                pattern_matches(&order, &pattern, sensitive, || cancel.is_cancelled())
            })
            .unwrap_or(Err(2));
            // A debug smoke fixture holds a real completed match before delivery.
            // Only the first expression is delayed; the retry exercises normal delivery.
            #[cfg(debug_assertions)]
            if pattern == "*"
                && std::env::var_os("HICS_FM_SMOKE_PATTERN").is_some()
                && std::env::var_os("HICS_FM_TEST_PATTERN_PROGRESS").is_some()
            {
                let stopped = tokio::runtime::Handle::current().block_on(async {
                    tokio::time::timeout(std::time::Duration::from_secs(3), cancel.cancelled())
                        .await
                        .is_ok()
                });
                if stopped {
                    crate::delivery(qt.queue(move |mut model| {
                        crate::require_gui_thread();
                        model.as_mut().pattern_checkpoint(generation);
                    }));
                }
                // Timeout must never reach the normal publication observer as an ACK.
                return;
            }
            if cancel.is_cancelled() {
                return;
            }
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                #[cfg(debug_assertions)]
                model.as_mut().pattern_checkpoint(generation);
                if cancel.is_cancelled() {
                    return;
                }
                let matches = match result {
                    Ok(matches) => matches,
                    Err(code) => {
                        model.pattern_finished(code);
                        return;
                    },
                };
                let state = model.rust();
                if state.generation != generation
                    || state.filter_case_sensitive != sensitive
                    || state.busy
                    || state.projecting
                    || state.sorting
                    || state.refreshing
                    || !Arc::ptr_eq(&state.selection_context, &owner)
                    || order
                        != if tree { model.tree_context_order() } else { model.context_order() }
                {
                    model.pattern_finished(2);
                    return;
                }
                let mut selection = owner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                if selection.revision() != revision {
                    drop(selection);
                    model.pattern_finished(2);
                    return;
                }
                selection.apply_matches(
                    &matches,
                    match action {
                        1 => Some(true),
                        2 => Some(false),
                        _ => None,
                    },
                );
                drop(selection);
                model.as_mut().sync_selection_context();
                if !cancel.is_cancelled() {
                    model.pattern_finished(0);
                }
            }));
        });
    }

    pub fn invert_selection(mut self: Pin<&mut Self>) {
        if self.rust().busy || self.rust().projecting {
            return;
        }
        if self.rust().uri.as_ref().is_some_and(Uri::is_virtual) {
            let order = self.visible_order();
            self.as_mut().rust_mut().selection.invert(&order);
            self.sync_selection_context();
            return;
        }
        let receipts = self.context_order();
        self.rust()
            .selection_context
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .invert(&receipts);
        self.publish_selection();
    }
    pub fn clear_selection(mut self: Pin<&mut Self>) {
        if self.rust().projecting {
            return;
        }
        if self.rust().uri.as_ref().is_some_and(Uri::is_virtual) {
            self.as_mut().rust_mut().selection.clear();
            self.sync_selection_context();
            return;
        }
        self.rust()
            .selection_context
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
        self.publish_selection();
    }
    /// Operation targets remain the visible selection, even while filtered identities
    /// are retained for restoration. Never expand a command to off-projection files.
    pub(super) fn visible_selected_ids(&self) -> Vec<EntryId> {
        visible_selection_ids(&self.rust().selection, &self.rust().row_by_id)
    }

    pub(crate) fn publish_selected_count(mut self: Pin<&mut Self>) {
        // Resolve the visible intersection once. Sorting and filtering can
        // change row numbers independently of the underlying entry order.
        let state = self.rust();
        let indices: Vec<_> = state
            .selection
            .ids()
            .filter_map(|id| {
                let row = usize::try_from(*state.row_by_id.get(&id)?).ok()?;
                let index = *state.visible.get(row)?;
                (state.entries.get(index)?.id == id).then_some(index)
            })
            .collect();
        let count = i32::try_from(indices.len()).unwrap_or(i32::MAX);
        let mut total = 0u128;
        let mut sized = 0i32;
        let mut summary = crate::properties_registry::Summary::default();
        let parent = state.uri.as_ref().filter(|_| count > 1);
        let cache = parent.and_then(|_| state.mime_rows.read().ok()).filter(|c| !c.is_empty());
        for index in indices {
            let Some(entry) = state.entries.get(index) else { continue };
            if let Some(uri) = parent {
                let mime = cache
                    .as_ref()
                    .and_then(|rows| {
                        let key = entry.resolve_uri(uri).ok()?;
                        crate::row::cached_mime_at(key.as_str(), entry, rows)
                    })
                    .filter(|m| !m.is_empty())
                    .unwrap_or(match entry.kind {
                        hics_fm_vfs::EntryKind::Directory => "inode/directory",
                        hics_fm_vfs::EntryKind::Symlink => "inode/symlink",
                        _ => "application/octet-stream",
                    });
                summary.add(mime, entry.size, entry.modified.map(|stamp| stamp.sec));
            }
            // Directory inode lengths do not measure their contents.
            if entry.kind != hics_fm_vfs::EntryKind::Directory
                && let Some(bytes) = entry.size
            {
                sized = sized.saturating_add(1);
                total = total.saturating_add(u128::from(bytes));
            }
        }
        drop(cache);
        self.as_mut().set_sized_selection_count(sized);
        self.as_mut().set_selected_count(count);
        self.as_mut().set_selection_facts(QString::from(&summary.json()));
        self.as_mut().set_selected_size_bytes(QString::from(&total.to_string()));
    }

    /// A rebuilt projection has fresh cached rows, even when the identity set did not
    /// change. Restore their selected role before notifying count consumers.
    pub(crate) fn publish_visible_selection(self: Pin<&mut Self>) {
        self.sync_selection_context();
    }

    pub(super) fn publish_selection(mut self: Pin<&mut Self>) {
        self.as_mut().sync_selection_context();
        self.publish_total_count();
    }
    pub(super) fn entry_receipt(
        &self,
        id: EntryId,
    ) -> Option<(String, hics_fm_vfs::LocalIdentity)> {
        let entry = self
            .rust()
            .row_by_id
            .get(&id)
            .and_then(|row| self.entry_at_row(*row))
            .or_else(|| self.rust().entries.iter().find(|entry| entry.id == id))?;
        Some((
            entry.resolve_uri(self.rust().uri.as_ref()?).ok()?.to_string(),
            entry.local_identity?,
        ))
    }
    pub(super) fn context_order(&self) -> Vec<(String, hics_fm_vfs::LocalIdentity)> {
        self.visible_order().into_iter().filter_map(|id| self.entry_receipt(id)).collect()
    }
    pub(super) fn replace_context_ids(self: Pin<&mut Self>, ids: &[EntryId]) {
        let receipts: Vec<_> = ids.iter().filter_map(|id| self.entry_receipt(*id)).collect();
        self.rust()
            .selection_context
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .select_all(&receipts);
    }
    pub fn filter_state_json(&self) -> QString {
        let mode = super::filter_mode_id(self.rust().filter.mode());
        QString::from(
            &serde_json::json!({
                "text": self.rust().filter.needle(),
                "mode": mode,
                "caseSensitive": self.rust().filter_case_sensitive,
            })
            .to_string(),
        )
    }
    pub fn copy_filter(mut self: Pin<&mut Self>, owner: &Self) {
        let mode = super::filter_mode_id(owner.rust().filter.mode());
        let needle = QString::from(owner.rust().filter.needle());
        self.as_mut().set_filter(&needle, mode, owner.rust().filter_case_sensitive);
    }
    pub fn share_selection_context(mut self: Pin<&mut Self>, owner: &Self) {
        self.as_mut().copy_filter(owner);
        self.as_mut().rust_mut().selection_observation = None;
        self.as_mut().rust_mut().selection_context = Arc::clone(&owner.rust().selection_context);
        self.as_mut().rust_mut().selection_seen_revision = None;
        self.sync_selection_context();
    }
    pub fn sync_selection_context(self: Pin<&mut Self>) {
        self.sync_selection_rows(None);
    }

    fn publish_selection_roles(mut self: Pin<&mut Self>) {
        let state = self.rust();
        let changes =
            selection_changes(&state.selection, &state.row_by_id, state.selection_roles_written);
        if !changes.is_empty() {
            // dataChanged can synchronously re-enter and clear this selection.
            self.as_mut().rust_mut().selection_roles_written = true;
            self.update_selection(&changes);
        }
    }

    fn sync_selection_rows(
        mut self: Pin<&mut Self>,
        mut observed: Option<&[(String, hics_fm_vfs::LocalIdentity)]>,
    ) {
        if self.rust().uri.as_ref().is_some_and(Uri::is_virtual) {
            let state = self.rust();
            let lead = state
                .selection
                .lead()
                .and_then(|id| state.row_by_id.get(&id))
                .map(|&row| self.row_uri(row))
                .unwrap_or_default();
            let count = i32::try_from(state.selection.len()).unwrap_or(i32::MAX);
            self.as_mut().publish_selection_roles();
            self.as_mut().publish_selected_count();
            self.as_mut().rust_mut().retained_selection_count = count;
            self.as_mut().rust_mut().selection_lead_uri = lead;
            self.as_mut().retained_selection_count_changed();
            self.as_mut().selection_lead_uri_changed();
            return;
        }
        loop {
            let owner = Arc::clone(&self.rust().selection_context);
            let (ids, revision, count, lead) = {
                let context = self
                    .rust()
                    .selection_context
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let ids: Vec<_> = if context.is_empty() {
                    Vec::new()
                } else if let Some(rows) = observed.take() {
                    self.rust()
                        .entries
                        .iter()
                        .zip(rows)
                        .filter_map(|(entry, (uri, identity))| {
                            context.contains(uri, identity).then_some(entry.id)
                        })
                        .collect()
                } else {
                    self.rust()
                        .entries
                        .iter()
                        .filter_map(|entry| {
                            let uri = entry.resolve_uri(self.rust().uri.as_ref()?).ok()?;
                            let identity = entry.local_identity?;
                            context.contains(uri.as_str(), &identity).then_some(entry.id)
                        })
                        .collect()
                };
                (ids, context.revision(), context.len(), context.lead().unwrap_or("").to_string())
            };
            // Any Qt signal below can replace the listing. Only the first
            // projection may reuse the complete observation in its original order.
            observed = None;
            self.as_mut().rust_mut().selection.select_all(&ids);
            self.as_mut().publish_selection_roles();
            self.as_mut().publish_selected_count();
            let (tree_size, sized) = self.compute_tree_selected_size_bytes();
            self.as_mut().set_tree_sized_selection_count(sized);
            let tree_size = QString::from(&tree_size.to_string());
            if self.rust().tree_selected_size_bytes != tree_size {
                self.as_mut().set_tree_selected_size_bytes(tree_size);
            }
            // dataChanged and selectedCountChanged handlers may synchronously select,
            // navigate, or attach this projection to a different owner.
            let current_revision = self
                .rust()
                .selection_context
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .revision();
            if !Arc::ptr_eq(&owner, &self.rust().selection_context) || current_revision != revision
            {
                continue;
            }
            if self.rust().selection_seen_revision == Some(revision) {
                return;
            }
            self.as_mut().rust_mut().selection_seen_revision = Some(revision);
            self.as_mut().rust_mut().selection_revision = QString::from(&revision.to_string());
            self.as_mut().rust_mut().retained_selection_count =
                i32::try_from(count).unwrap_or(i32::MAX);
            self.as_mut().rust_mut().selection_lead_uri = QString::from(&lead);
            self.as_mut().selection_revision_changed();
            self.as_mut().retained_selection_count_changed();
            self.as_mut().selection_lead_uri_changed();
            self.as_mut().selection_context_changed();
            return;
        }
    }
    pub(crate) fn observe_selection_parent(mut self: Pin<&mut Self>) {
        let observation = self.as_mut().rust_mut().selection_observation.take();
        if let Some(observation) = observation {
            let state = self.rust();
            // An incomplete observation has no removal authority. Check this
            // before allocating even a single URI for provisional rows.
            if let Some(parent) = state.uri.as_ref()
                && state.entries.iter().all(|e| e.local_identity.is_some())
            {
                // PERF: scripts/view-perf.py, Ctrl+T on 10k rows. An idle context
                // needs no per-row URI allocation. Consume the observation under
                // one lock, then release it before any Qt signal can re-enter.
                {
                    let mut context = state
                        .selection_context
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    if !context.needs_observation_entries() {
                        context.finish_observation(&observation, &[], true);
                        drop(context);
                        return self.sync_selection_context();
                    }
                }
                let receipts: Option<Vec<_>> = state
                    .entries
                    .iter()
                    .map(|e| Some((e.resolve_uri(parent).ok()?.to_string(), e.local_identity?)))
                    .collect();
                if let Some(receipts) = receipts {
                    state
                        .selection_context
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .finish_observation(&observation, &receipts, true);
                    return self.sync_selection_rows(Some(&receipts));
                }
            }
        }
        self.as_mut().sync_selection_context();
    }
    /// One captured URI/identity observation; never resolve metadata on the UI thread.
    pub fn row_source_snapshot(&self, row: i32) -> QString {
        let state = self.rust();
        if state.busy {
            return QString::default();
        }
        let Some(parent) = state.uri.as_ref() else { return QString::default() };
        let Some(entry) = self.entry_at_row(row) else { return QString::default() };
        QString::from(&entry_source_snapshot(parent, entry).unwrap_or_default())
    }
    /// -1 means retry after pending work; -2 means invalid, missing or replaced.
    pub fn row_for_source_snapshot(&self, snapshot: &QString) -> i32 {
        let state = self.rust();
        if state.busy || state.refreshing || state.sorting || state.projecting {
            return -1;
        }
        let Some(parent) = state.uri.as_ref() else { return -2 };
        let Ok(sources) = crate::copy_sources::decode(&snapshot.to_string()) else { return -2 };
        if sources.len() != 1 || sources.first().is_none_or(|s| s.expected.is_none()) {
            return -2;
        }
        matching_visible_source_ids(parent, &state.entries, &state.visible, &sources)
            .first()
            .and_then(|id| state.row_by_id.get(id))
            .copied()
            .unwrap_or(-2)
    }
    pub fn row_identity(&self, row: i32) -> QString {
        QString::from(
            &self.entry_at_row(row).map(|entry| entry.id.0.to_string()).unwrap_or_default(),
        )
    }
    pub fn row_for_identity(&self, identity: &QString) -> i32 {
        identity
            .to_string()
            .parse::<u64>()
            .ok()
            .and_then(|id| self.rust().row_by_id.get(&EntryId(id)).copied())
            .unwrap_or(-1)
    }
}

fn pattern_matches(
    order: &[(String, hics_fm_vfs::LocalIdentity)],
    pattern: &str,
    sensitive: bool,
    mut cancelled: impl FnMut() -> bool,
) -> Result<Vec<(String, hics_fm_vfs::LocalIdentity)>, i32> {
    if cancelled() {
        return Err(2);
    }
    let glob = hics_fm_core::NameGlob::compile(pattern, sensitive).map_err(|_| 1)?;
    let mut matches = Vec::new();
    for (encoded, id) in order {
        if cancelled() {
            return Err(2);
        }
        let uri = Uri::parse(encoded).map_err(|_| 2)?;
        let bytes = crate::model::local_uri_bytes(&uri).map_err(|_| 2)?;
        let name = bytes.rsplit(|b| *b == b'/').next().ok_or(2)?;
        if glob.matches(&String::from_utf8_lossy(name)).map_err(|_| 2)? {
            matches.push((encoded.clone(), *id));
        }
    }
    if cancelled() { Err(2) } else { Ok(matches) }
}

// PERF: scripts/view-perf.py, startup and Ctrl+T. BatchText::project initializes
// every Qt row unselected. Until the first role write, an empty projection
// needs no row scan. After that, even a cleared Rust selection can correspond
// to selected Qt rows, e.g. during tab reuse. Always reconcile in that case.
fn selection_changes(
    selection: &Selection,
    rows: &BTreeMap<EntryId, i32>,
    roles_written: bool,
) -> Vec<qobject::SelectionChange> {
    if !roles_written && selection.is_empty() {
        return Vec::new();
    }
    rows.iter()
        .map(|(id, row)| qobject::SelectionChange { row: *row, selected: selection.contains(*id) })
        .collect()
}

/// Intersect retained identities with the published projection. Display consumers and
/// operation snapshots deliberately keep their existing visible-only contract.
fn visible_selection_ids(selection: &Selection, rows: &BTreeMap<EntryId, i32>) -> Vec<EntryId> {
    selection.ids().filter(|id| rows.contains_key(id)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_pattern_never_returns_a_partial_selection() {
        let identity = hics_fm_vfs::LocalIdentity {
            device_major: 1,
            device_minor: 0,
            inode: 1,
            mount_id: None,
            birth: None,
        };
        let order = vec![("file:///a".to_owned(), identity), ("file:///b".to_owned(), identity)];
        for stop in 0..=3 {
            let mut checks = 0;
            let result = pattern_matches(&order, "*", false, || {
                checks += 1;
                checks > stop
            });
            assert_eq!(result, Err(2), "checkpoint {stop}");
            assert_eq!(checks, stop + 1);
        }
        assert_eq!(pattern_matches(&order, "[z-a]", false, || true), Err(2));
        assert_eq!(pattern_matches(&order, "[z-a]", false, || false), Err(1));
        assert_eq!(pattern_matches(&order, "*", false, || false), Ok(order));
    }

    #[test]
    fn pristine_selection_skips_rows_but_reused_rows_are_cleared() {
        let rows: BTreeMap<_, _> =
            (0..10_000_u16).map(|row| (EntryId(u64::from(row)), i32::from(row))).collect();
        let mut selection = Selection::default();
        assert!(
            selection_changes(&selection, &rows, false).is_empty(),
            "pristine model should need no role changes"
        );
        selection.select_all(&[EntryId(9999)]);
        let first = selection_changes(&selection, &rows, false);
        assert_eq!(first.iter().filter(|change| change.selected).count(), 1);
        assert!(
            first.iter().any(|change| change.row == 9999 && change.selected),
            "selected last row missing from role updates"
        );
        selection.clear();
        let clear = selection_changes(&selection, &rows, true);
        assert_eq!(clear.len(), rows.len());
        assert!(clear.iter().all(|change| !change.selected), "stale selection survived tab reuse");
    }

    #[test]
    fn filtering_retains_identity_but_limits_count_and_command_targets() {
        let mut selection = Selection::default();
        selection.select_all(&[EntryId(1), EntryId(2)]);
        let filtered = BTreeMap::from([(EntryId(2), 0)]);
        assert_eq!(visible_selection_ids(&selection, &filtered), vec![EntryId(2)]);
        assert_eq!(selection.ids().collect::<Vec<_>>(), vec![EntryId(1), EntryId(2)]);
        let all = BTreeMap::from([(EntryId(1), 0), (EntryId(2), 1)]);
        assert_eq!(visible_selection_ids(&selection, &all).len(), 2);
        // Only a confirmed removal prunes the retained hidden identity.
        selection.reconcile(&BTreeSet::from([EntryId(2)]));
        assert_eq!(selection.ids().collect::<Vec<_>>(), vec![EntryId(2)]);
    }

    #[test]
    fn confirmed_removal_preserves_the_lead_of_a_surviving_focused_row() {
        let mut selection = Selection::default();
        selection.select_all(&[EntryId(1), EntryId(2), EntryId(3)]);
        selection.reconcile(&BTreeSet::from([EntryId(1), EntryId(3)]));
        assert_eq!(
            selection.lead(),
            Some(EntryId(3)),
            "removing another row must not move focus off the surviving lead"
        );
        assert_eq!(
            selection.ids().collect::<Vec<_>>(),
            vec![EntryId(1), EntryId(3)],
            "only the confirmed removed identity may be pruned"
        );
        let filtered = BTreeMap::from([(EntryId(1), 0)]);
        assert_eq!(visible_selection_ids(&selection, &filtered), vec![EntryId(1)]);
        assert_eq!(
            selection.lead(),
            Some(EntryId(3)),
            "filtering must not drop the remembered focus identity before removal is confirmed"
        );
    }
}
