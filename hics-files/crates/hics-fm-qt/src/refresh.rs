//! Same-directory refresh. Navigation still creates a distinct view generation.
use super::*;
use std::time::Instant;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Pending {
    #[default]
    Idle,
    Manual(Instant),
    // A watcher or required scan removes Stop, but must retain the space probe.
    Hard(Option<Instant>),
    Required,
}

impl Pending {
    fn request(self, manual: Option<Instant>) -> Self {
        match (self, manual) {
            (Self::Idle, Some(start)) => Self::Manual(start),
            (Self::Manual(_) | Self::Hard(_), Some(_)) => self,
            (Self::Hard(_), None) => Self::Hard(None),
            _ => Self::Required,
        }
    }

    fn with_space(self) -> Self {
        Self::Hard(self.manual_start(false))
    }

    fn manual_start(self, watcher_pending: bool) -> Option<Instant> {
        match self {
            Self::Manual(start) | Self::Hard(Some(start)) if !watcher_pending => Some(start),
            _ => None,
        }
    }
}

impl FolderModelRust {
    fn owns_refresh(&self, generation: u64, serial: u64) -> bool {
        self.generation == generation && self.refresh_serial == serial
    }
}

impl qobject::FolderModel {
    pub fn refresh(self: Pin<&mut Self>) {
        if self.rust().initial_timeout() {
            self.retry_listing();
            return;
        }
        self.request_refresh(None, false);
    }

    /// An explicit retry after a cancelled initial listing must restore its watcher.
    pub fn request_manual_refresh(self: Pin<&mut Self>) {
        self.manual_refresh(false);
    }

    pub fn request_hard_refresh(self: Pin<&mut Self>) {
        self.manual_refresh(true);
    }

    fn manual_refresh(self: Pin<&mut Self>, hard: bool) {
        if self.rust().retryable_listing() {
            self.retry_listing();
            return;
        }
        // A second F5 must not queue a fresh scan behind the user's Stop.
        if self.rust().refreshing || self.rust().busy {
            return;
        }
        if self.rust().uri.is_some() {
            self.request_refresh(Some(Instant::now()), hard);
        }
    }

    /// Withdraw this read only. Keep the last complete projection and drain
    /// notifications that arrived after the explicit request was admitted.
    pub fn cancel_refresh(mut self: Pin<&mut Self>) {
        if !self.rust().manual_refresh_active || !self.rust().refreshing {
            return;
        }
        let serial = self.rust().refresh_serial;
        let generation = self.rust().generation;
        self.rust().refresh_cancellation.cancel();
        hics_fm_vfs::view_cache::invalidate();
        self.as_mut().rust_mut().selection_observation = None;
        self.as_mut().set_manual_refresh_active(false);
        // Each notification can synchronously navigate without changing refresh_serial.
        if !self.rust().owns_refresh(generation, serial) {
            return;
        }
        self.as_mut().stop_listing_feedback();
        if !self.rust().owns_refresh(generation, serial) {
            return;
        }
        self.as_mut().set_refreshing(false);
        if self.rust().owns_refresh(generation, serial) {
            self.flush_refresh();
        }
    }

    fn request_refresh(mut self: Pin<&mut Self>, requested: Option<Instant>, hard: bool) {
        // A watcher can still turn a queued F5 into a required scan. Keep only
        // the timestamp until admission, never an invisible timer for that scan.
        hics_fm_vfs::view_cache::invalidate();
        if !self.rust().watching
            && !self.rust().watch_error.to_string().is_empty()
            && let Some(uri) = self.rust().uri.clone()
        {
            let generation = self.rust().generation;
            self.as_mut().start_watching(uri);
            if self.rust().generation != generation {
                return;
            }
        }
        let pending = self.rust().refresh_pending.request(requested);
        self.as_mut().rust_mut().refresh_pending =
            if hard { pending.with_space() } else { pending };
        self.flush_refresh();
    }
    pub fn refresh_directory(self: Pin<&mut Self>, directory: &QString) {
        let text = directory.to_string();
        let parsed = if text.starts_with('/') {
            Uri::from_absolute_bytes(text.as_bytes())
        } else {
            Uri::parse(&text)
        };
        let matches = parsed.ok().is_some_and(|target| {
            let Ok(target_key) = directory_key(&target) else { return false };
            self.rust().uri.as_ref().is_some_and(|current| {
                directory_key(current).is_ok_and(|current_key| current_key == target_key)
            })
        });
        if matches {
            self.refresh();
        }
    }
    pub fn flush_refresh(mut self: Pin<&mut Self>) {
        if (self.rust().refresh_pending == Pending::Idle && !self.rust().watch_gate.needs_read())
            || self.rust().uri.is_none()
            || self.rust().busy
            || self.rust().sorting
            || self.rust().creating_directory
            || self.rust().projecting
            || self.rust().refreshing
            // Starting a refresh increments generation. Keep the pending flag until
            // the deletion has published its identity-checked successor.
            || self.rust().deletion_generation == Some(self.rust().generation)
        {
            return;
        }
        let Some(runtime) = crate::runtime_handle() else {
            return;
        };
        // Admission consumes the watcher flag. Only a standalone manual
        // read may be withdrawn, including one deferred by an in-flight sort.
        let pending = self.rust().refresh_pending;
        let start = pending.manual_start(self.rust().watch_gate.needs_read());
        if !self.as_mut().admit_refresh() {
            return;
        }
        let Some(serial) = self.rust().refresh_serial.checked_add(1) else {
            self.set_error(crate::model::message("refresh_limit", &[]));
            return;
        };
        let Some(uri) = self.rust().uri.clone() else {
            return;
        };
        let Some(generation) = self.rust().generation.checked_add(1) else {
            self.set_error(crate::model::message("refresh_generation", &[]));
            return;
        };
        // A soft refresh also retires any space lookup for the previous generation.
        self.as_mut().rust_mut().volume_probe = None;
        self.as_mut().rust_mut().generation = generation;
        let old = Arc::clone(&self.rust().entries);
        let projection = Arc::clone(&self.rust().published_filter);
        let filter_snapshot = Arc::clone(&projection);
        let old_visible = self.rust().visible.clone();
        let entry_serial = self.rust().entry_serial;
        let rules = self.rust().hidden_rules.snapshot(&uri);
        let hidden = self.rust().show_hidden;
        let collapsed = self.rust().collapsed_groups.clone();
        let sort = EntrySort {
            group: self.rust().group_field,
            secondary: crate::model::secondary_key(self.rust().secondary_sort),
            field: decode_sort_field(self.rust().sort_field).unwrap_or_default(),
            descending: self.rust().sort_descending,
            directories_first: !self.rust().mix_directories,
        };
        let owner = Arc::clone(&self.rust().selection_context);
        let observation = owner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .begin_observation(uri.as_str());
        self.as_mut().rust_mut().selection_observation = Some(observation);
        let context = OpContext::new(DirGeneration(generation));
        let token = context.cancellation.clone();
        self.as_mut().rust_mut().refresh_cancellation = token.clone();
        self.as_mut().rust_mut().refresh_serial = serial;
        self.as_mut().rust_mut().refresh_pending = Pending::Idle;
        let qt = self.qt_thread();
        self.as_mut().set_refreshing(true);
        if token.is_cancelled() || self.rust().generation != generation {
            return;
        }
        if let Some(start) = start {
            let elapsed_ms = i32::try_from(start.elapsed().as_millis()).unwrap_or(i32::MAX);
            self.as_mut().arm_listing_feedback(elapsed_ms);
            if token.is_cancelled() || !self.rust().owns_refresh(generation, serial) {
                return;
            }
        }
        let manual = start.is_some();
        self.as_mut().set_manual_refresh_active(manual);
        // Same-directory refresh changes refreshing, not busy or location.
        // Soft refresh can retire the initial free-space probe before its
        // first reply. Replace that missing observation on the new generation.
        let missing = uri.scheme() == hics_fm_core::UriScheme::File
            && self.volume_free_bytes().to_string().is_empty();
        if (matches!(pending, Pending::Hard(_)) || missing)
            && self.rust().owns_refresh(generation, serial)
            && !token.is_cancelled()
        {
            self.as_mut().refresh_volume_space();
        }
        let mime_rows = Arc::clone(&self.rust().mime_rows);
        runtime.spawn(async move {
            let result = crate::worker::recover_worker("folder.refresh", async {
                #[cfg(test)]
                if manual && crate::trash_model::panic_probe_enabled() {
                    tokio::task::yield_now().await;
                    std::panic::resume_unwind(Box::new("private payload"));
                }
                let ticket = hics_fm_vfs::view_cache::generation();
                let incoming =
                    collect(&uri, context.child(), sort, true, Arc::clone(&mime_rows)).await?;
                tokio::task::spawn_blocking(move || {
                    context.check()?;
                    hics_fm_vfs::view_cache::publish(ticket, &uri, &format!("{sort:?}"), &incoming);
                    let (mut entries, entry_serial) = reconcile(&old, incoming, entry_serial)?;
                    let hidden_count = rules.apply(&mut entries);
                    context.check()?;
                    // Prepare only strong rename receipts on the worker. Never
                    // allocate another full-directory index in the Qt callback.
                    let mut renames = Vec::new();
                    if old.len() != entries.len()
                        || old.iter().zip(&entries).any(|(a, b)| a.id != b.id || a.name != b.name)
                    {
                        let previous: BTreeMap<_, _> = old.iter().map(|e| (e.id, e)).collect();
                        for entry in &entries {
                            context.check()?;
                            let Some(from) = previous.get(&entry.id) else { continue };
                            if from.name == entry.name {
                                continue;
                            }
                            let Some(identity) = strong_identity(from)
                                .filter(|id| Some(*id) == strong_identity(entry))
                            else {
                                continue;
                            };
                            if let (Ok(a), Ok(b)) =
                                (from.resolve_uri(&uri), entry.resolve_uri(&uri))
                            {
                                renames.push((a, b, identity));
                            }
                        }
                    }
                    // Build the diff directly against the last successful filter.
                    // Publishing unfiltered rows first causes a transient disclosure
                    // and a second full remove/insert cycle in the GUI.
                    let (visible, candidates) =
                        if let Some((needle, mode, sensitive)) = filter_snapshot.as_ref() {
                            let mut filter = hics_fm_core::DirFilter::new();
                            filter.set_mode(*mode);
                            filter.set_case_sensitive(*sensitive);
                            filter.set_needle(needle);
                            let result = ordering::filtered_indices(
                                &entries,
                                Some(&uri),
                                hidden,
                                sort,
                                &collapsed,
                                &mut filter,
                                &context.cancellation,
                            );
                            context.check()?;
                            let (indices, count) = result
                                .and_then(Result::ok)
                                .ok_or_else(|| VfsError::InvalidInput("refresh_filter".into()))?;
                            (indices, Some(count))
                        } else {
                            let indices: Vec<_> = entries
                                .iter()
                                .enumerate()
                                .filter(|(_, entry)| hidden || !entry.hidden_in_view())
                                .filter(|(_, entry)| !sort.folded(entry, &collapsed))
                                .map(|(i, _)| i)
                                .collect();
                            (indices, None)
                        };
                    let mut old_ids = BTreeSet::new();
                    for &index in &old_visible {
                        context.check()?;
                        if !old_ids.insert(projected_entry(&old, index)?.id) {
                            return Err(VfsError::InvalidInput("refresh_duplicate_source".into()));
                        }
                    }
                    let mut by_id = BTreeMap::new();
                    let mut order = Vec::with_capacity(visible.len());
                    let mut inserted = Vec::new();
                    let mut updates = Vec::new();
                    let row_number = |row: usize| {
                        i32::try_from(row)
                            .map_err(|error| VfsError::InvalidInput(error.to_string()))
                    };
                    // Build exactly one payload per visible ID. A previously hidden
                    // survivor needs insertion only. Re-observe MIME for survivors
                    // even if name, size and timestamps are unchanged.
                    for (row, &index) in visible.iter().enumerate() {
                        context.check()?;
                        let entry = projected_entry(&entries, index)?;
                        let row = row_number(row)?;
                        if by_id.insert(entry.id, row).is_some() {
                            return Err(VfsError::InvalidInput("refresh_duplicate_target".into()));
                        }
                        order.push(entry.id.0);
                        let payload = qobject::RowInsertion {
                            row,
                            entry: make_row(&uri, entry, &mime_rows)
                                .map_err(|error| VfsError::InvalidInput(error.to_string()))?,
                        };
                        if old_ids.contains(&entry.id) {
                            updates.push(payload);
                        } else {
                            inserted.push(payload);
                        }
                    }
                    let mut removed = Vec::new();
                    for (row, &index) in old_visible.iter().enumerate() {
                        context.check()?;
                        if !by_id.contains_key(&projected_entry(&old, index)?.id) {
                            removed.push(row_number(row)?);
                        }
                    }
                    context.check()?;
                    Ok::<_, VfsError>((
                        Arc::new(entries),
                        candidates,
                        visible,
                        removed,
                        inserted,
                        updates,
                        by_id,
                        order,
                        renames,
                        entry_serial,
                        hidden_count,
                    ))
                })
                .await
                .map_err(|error| VfsError::worker_failure("qt.refresh.join", error))?
            })
            .await
            .unwrap_or_else(|()| {
                Err(VfsError::worker_failure("qt.refresh", std::io::Error::other("interrupted")))
            });
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if token.is_cancelled() || !model.rust().owns_refresh(generation, serial) {
                    return;
                }
                // Publication is atomic with respect to the Stop action. Do
                // not allow a signal handler to cancel half an applied diff.
                model.as_mut().set_manual_refresh_active(false);
                if manual && model.rust().owns_refresh(generation, serial) {
                    model.as_mut().stop_listing_feedback();
                }
                if token.is_cancelled() || model.rust().generation != generation {
                    return;
                }
                let stale = |state: &FolderModelRust, success| {
                    !Arc::ptr_eq(&projection, &state.published_filter)
                        || !accepts_refresh(&owner, &state.selection_context, success)
                };
                match result {
                    // A scan admitted before delete may have observed only part
                    // of the batch. Drop that snapshot and coalesce a new scan.
                    _ if model.rust().deletion_generation == Some(generation)
                        || stale(model.rust(), result.is_ok()) =>
                    {
                        model.as_mut().rust_mut().refresh_pending = Pending::Required;
                        model.as_mut().rust_mut().selection_observation = None;
                    },
                    Ok((
                        entries,
                        candidates,
                        visible,
                        removed,
                        inserted,
                        updates,
                        by_id,
                        order,
                        renames,
                        entry_serial,
                        hidden_count,
                    )) => {
                        model.as_mut().refresh_about_to_apply();
                        if token.is_cancelled() || model.rust().generation != generation {
                            return;
                        }
                        if stale(model.rust(), true) {
                            model.as_mut().rust_mut().refresh_pending = Pending::Required;
                            model.as_mut().rust_mut().selection_observation = None;
                            model.as_mut().set_refreshing(false);
                            model.flush_refresh();
                            return;
                        }
                        if model.rust().rename_target.as_ref().is_some_and(|target| {
                            target.tree_scope.is_none()
                                && !rename_draft_present(&entries, target.id, &target.name)
                        }) {
                            model.as_mut().rust_mut().rename_target = None;
                            model
                                .as_mut()
                                .set_creation_error(message(codes::RENAME_DRAFT_STALE, &[]));
                        }
                        model.as_mut().rust_mut().projecting = true;
                        let applied = model.as_mut().patch_rows(&removed, &inserted)
                            && model.as_mut().reorder_rows(&order);
                        if !applied {
                            model.as_mut().rust_mut().projecting = false;
                            // Fail coherently instead of leaving Rust/cache row mappings different.
                            let uri = model.rust().uri.clone();
                            if let Some(uri) = uri {
                                model.as_mut().start_listing(uri);
                            }
                            model.as_mut().set_error(crate::model::message("refresh_model", &[]));

                            return;
                        }
                        // The worker's reconciler preserves an EntryId across a rename only
                        // for a unique strong physical identity. Carry its frozen URI receipt,
                        // never adopt a replacement merely because its name/row matches.
                        if !renames.is_empty()
                            && Arc::ptr_eq(&owner, &model.rust().selection_context)
                        {
                            let mut selection =
                                owner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                            for (from, to, identity) in renames {
                                selection.rename_receipt(from.as_str(), to.as_str(), &identity);
                            }
                        }
                        model.as_mut().rust_mut().entries = entries;
                        model.as_mut().set_hidden_count(hidden_count);
                        model.as_mut().refresh_total_count();
                        model.as_mut().rust_mut().visible = visible;
                        model.as_mut().rust_mut().row_by_id = by_id;
                        model.as_mut().rust_mut().entry_serial = entry_serial;
                        // Projection absence is not removal (hidden/filter retention).
                        if Arc::ptr_eq(&owner, &model.rust().selection_context) {
                            model.as_mut().observe_selection_parent();
                        }
                        let updated = model.as_mut().update_rows(&updates);
                        model.as_mut().rust_mut().projecting = false;
                        if !updated {
                            if let Some(uri) = model.rust().uri.clone() {
                                model.as_mut().start_listing(uri);
                            }
                            model.as_mut().set_error(crate::model::message("refresh_rows", &[]));

                            return;
                        }
                        model.rust().type_ahead_cancellation.cancel();
                        model.as_mut().rust_mut().type_ahead_pending = None;
                        if *model.type_ahead_searching() {
                            model
                                .as_mut()
                                .set_type_ahead_error(crate::model::message("refresh_search", &[]));
                        }
                        if model.rust().type_ahead_identity.is_some_and(|id| {
                            !model.rust().row_by_id.contains_key(&id)
                                || updates.iter().any(|update| update.entry.id == id.0)
                        }) {
                            model.as_mut().rust_mut().type_ahead_identity = None;
                            model.as_mut().set_type_ahead_match(QString::default());
                            model
                                .as_mut()
                                .set_type_ahead_error(crate::model::message("refresh_result", &[]));
                        }
                        if let Some(count) = candidates {
                            model.as_mut().set_filter_candidate_count(
                                i32::try_from(count).unwrap_or(i32::MAX),
                            );
                        }
                        model.as_mut().publish_visible_selection();
                        model.as_mut().set_listing_failure(QString::default());
                        model.as_mut().set_error(QString::default());
                        model.as_mut().rust_mut().watch_gate.applied(std::time::Instant::now());
                        model.as_mut().refresh_applied();
                        model.as_mut().publish_pending_created(generation);
                    },
                    Err(error) => {
                        model
                            .as_mut()
                            .set_listing_failure(QString::from(listing_failure_kind(&error)));
                        model.as_mut().set_error(crate::model::message(
                            "refresh_previous",
                            &[&error.to_string()],
                        ));
                    },
                }
                if token.is_cancelled() || model.rust().generation != generation {
                    return;
                }
                let pending = model.as_mut().rust_mut().pending_navigation.take();
                if let Some((uri, projection)) = pending {
                    model.resume_listing(uri, projection);
                    return;
                }
                model.as_mut().rust_mut().metadata_window = None;
                model.as_mut().set_refreshing(false);
                // Destination pickers need the same coalesced drain without a FileView host.
                model.flush_refresh();
            }));
        });
    }
}

// An identical listing may outlive its tab. Only an untouched new owner
// can use those rows without a fresh observation of its own.
fn accepts_refresh(
    owner: &TreeSelectionOwner,
    current: &TreeSelectionOwner,
    success: bool,
) -> bool {
    Arc::ptr_eq(owner, current)
        || (success
            && !current
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .needs_observation_entries())
}

// Visibility is a projection, not authority to discard a frozen rename draft.
fn rename_draft_present(entries: &[DirEntry], id: EntryId, name: &EntryName) -> bool {
    entries.iter().any(|entry| entry.id == id && entry.name == *name)
}

fn reconcile(
    old: &[DirEntry],
    mut incoming: Vec<DirEntry>,
    mut serial: u64,
) -> Result<(Vec<DirEntry>, u64), VfsError> {
    let by_name: BTreeMap<_, _> = old.iter().map(|entry| (entry.name.as_bytes(), entry)).collect();
    let old_ids: BTreeSet<_> = old.iter().map(|entry| entry.id).collect();
    if by_name.len() != old.len()
        || old_ids.len() != old.len()
        || old.iter().any(|entry| entry.id.0 > serial)
    {
        return Err(VfsError::InvalidInput("invalid old refresh snapshot".into()));
    }
    // If every slot is already a validated same-name match, all old IDs
    // are reserved. No physical rename candidate can win. This also covers
    // the initial provisional -> complete transition in large folders.
    if old.len() == incoming.len()
        && old.iter().zip(&incoming).all(|(a, b)| a.name == b.name && compatible(a, b))
    {
        for (previous, entry) in old.iter().zip(&mut incoming) {
            entry.id = previous.id;
        }
        return Ok((incoming, serial));
    }
    drop(old_ids);
    let mut seen = BTreeSet::new();
    let mut old_physical = BTreeMap::<_, Option<&DirEntry>>::new();
    let mut new_physical = BTreeMap::<_, usize>::new();
    for entry in old {
        if let Some(key) = strong_identity(entry) {
            old_physical
                .entry(key)
                .and_modify(|candidate| *candidate = None)
                .or_insert(Some(entry));
        }
    }
    for entry in &incoming {
        if !seen.insert(entry.name.as_bytes()) {
            return Err(VfsError::InvalidInput("duplicate name in refreshed directory".into()));
        }
        if let Some(key) = strong_identity(entry) {
            *new_physical.entry(key).or_default() += 1;
        }
    }
    // Reserve every same-name match first: provisional records may never cause an ID
    // to be assigned twice when a strong observation of a renamed inode also appears.
    let retained: Vec<_> = incoming
        .iter()
        .map(|entry| {
            by_name
                .get(entry.name.as_bytes())
                .filter(|old| compatible(old, entry))
                .map(|entry| entry.id)
        })
        .collect();
    let mut reserved: BTreeSet<_> = retained.iter().flatten().copied().collect();
    drop(seen);
    for (entry, retained) in incoming.iter_mut().zip(retained) {
        let renamed = strong_identity(entry).and_then(|key| {
            let candidate = old_physical.get(&key).copied().flatten()?;
            if new_physical.get(&key) != Some(&1) {
                return None;
            }
            (candidate.kind == entry.kind && !reserved.contains(&candidate.id))
                .then_some(candidate.id)
        });
        entry.id = match retained.or(renamed) {
            Some(id) => {
                reserved.insert(id);
                id
            },
            None => {
                serial = serial
                    .checked_add(1)
                    .ok_or_else(|| VfsError::InvalidInput("view identity exhausted".into()))?;
                EntryId(serial)
            },
        };
    }
    Ok((incoming, serial))
}
fn strong_identity(entry: &DirEntry) -> Option<hics_fm_vfs::LocalIdentity> {
    let identity = entry.local_identity?;
    identity.birth?;
    identity.mount_id?;
    Some(identity)
}
fn compatible(old: &DirEntry, entry: &DirEntry) -> bool {
    old.kind == entry.kind
        && match (old.local_identity, entry.local_identity) {
            (Some(a), Some(b)) => {
                a.device_major == b.device_major
                    && a.device_minor == b.device_minor
                    && a.inode == b.inode
                    && !matches!((a.birth,b.birth),(Some(a),Some(b)) if a!=b)
                    && !matches!((a.mount_id,b.mount_id),(Some(a),Some(b)) if a!=b)
            },
            _ => true, // Provisional raw-name matching is not a filesystem capability.
        }
}
fn projected_entry(entries: &[DirEntry], index: usize) -> Result<&DirEntry, VfsError> {
    entries.get(index).ok_or_else(|| VfsError::InvalidInput("refresh_projection_index".into()))
}

fn directory_key(uri: &Uri) -> Result<&[u8], hics_fm_core::UriError> {
    // Local refresh keys only. Archive URIs are accepted by Uri::parse but are
    // not local; reject them explicitly instead of slicing the empty
    // local_bytes() projection as if it were the local root.
    let bytes = crate::model::local_uri_bytes(uri)?;
    let end =
        bytes.iter().rposition(|byte| *byte != b'/').map_or(bytes.len().min(1), |index| index + 1);
    bytes.get(..end).ok_or(hics_fm_core::UriError::Invalid)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn deferred_refresh_preserves_manual_cancel_until_required_work_arrives() {
        let start = Instant::now();
        let queued = Pending::default().request(Some(start));
        assert_eq!(queued.manual_start(false), Some(start), "deferred F5 lost its deadline");
        assert_eq!(
            queued.request(Some(start + std::time::Duration::from_secs(1))),
            queued,
            "repeated F5 restarted the pending deadline"
        );
        assert_eq!(queued.manual_start(true), None, "watcher inherited an invisible F5 timer");
        for pending in [Pending::Idle, Pending::Required, queued.request(None)] {
            assert_eq!(pending.manual_start(false), None, "unexpected Stop for {pending:?}");
        }
        assert_eq!(
            Pending::Required.request(Some(start)),
            Pending::Required,
            "F5 displaced a required refresh"
        );
    }

    #[test]
    fn hard_refresh_keeps_space_probe_without_making_required_work_cancellable() {
        let start = Instant::now();
        let hard = Pending::Idle.request(Some(start)).with_space();
        assert_eq!(Pending::Required.request(Some(start)).with_space(), Pending::Hard(None));
        assert_eq!(hard.manual_start(false), Some(start));
        assert_eq!(hard.manual_start(true), None);
        assert_eq!(hard.request(Some(Instant::now())), hard);
        let required = hard.request(None);
        assert_eq!(required, Pending::Hard(None));
        assert_eq!(required.manual_start(false), None);
        assert_eq!(required.request(Some(start)), required);
    }

    #[test]
    fn navigation_revokes_the_previous_refresh_timer_even_with_the_same_serial() {
        let mut model = FolderModelRust::default();
        let generation = model.generation;
        let serial = model.refresh_serial;
        assert!(model.owns_refresh(generation, serial), "initial refresh lost ownership");
        model.generation += 1;
        assert!(!model.owns_refresh(generation, serial), "old F5 could stop the new listing");
        let current = model.generation;
        model.refresh_serial += 1;
        assert!(!model.owns_refresh(current, serial), "old F5 could stop a newer refresh");
    }

    fn entry(id: u64, name: &[u8], inode: Option<u64>) -> Result<DirEntry, VfsError> {
        let mut entry = DirEntry::new(
            EntryId(id),
            EntryName::new(name.to_vec())
                .map_err(|error| VfsError::InvalidInput(error.to_string()))?,
            EntryKind::File,
        );
        entry.local_identity = inode.map(|inode| hics_fm_vfs::LocalIdentity {
            device_major: 1,
            device_minor: 2,
            inode,
            mount_id: Some(3),
            birth: Some((4, 5)),
        });
        Ok(entry)
    }
    #[test]
    fn tab_refresh_only_shares_successful_rows_with_idle_owner() {
        let old = TreeSelectionOwner::default();
        let fresh = TreeSelectionOwner::default();
        assert!(accepts_refresh(&old, &old, false), "same owner must see its error");
        assert!(!accepts_refresh(&old, &fresh, false), "retry errors for the new owner");
        assert!(accepts_refresh(&old, &fresh, true), "unchanged listing can be reused");
        fresh.lock().unwrap_or_else(std::sync::PoisonError::into_inner).move_lead("file:///next");
        assert!(!accepts_refresh(&old, &fresh, true), "cursor requires a fresh observation");
        assert!(accepts_refresh(&fresh, &fresh, true), "current observation remains valid");
    }

    #[test]
    fn refresh_projection_rejects_stale_indices() -> Result<(), VfsError> {
        let entries = [entry(9, b"visible", Some(42))?];
        assert_eq!(projected_entry(&entries, 0)?.id, EntryId(9));
        for index in [1, usize::MAX] {
            assert!(
                matches!(projected_entry(&entries, index), Err(VfsError::InvalidInput(_))),
                "stale index {index} accepted for one entry"
            );
        }
        assert!(projected_entry(&[], 0).is_err(), "empty projection accepted index zero");
        Ok(())
    }

    #[test]
    fn hidden_rename_draft_uses_complete_snapshot_but_rejects_replacement_or_external_rename()
    -> Result<(), VfsError> {
        let original = entry(1, b".hidden-\xff", Some(10))?;
        let name = original.name.clone();
        let (unchanged, _) = reconcile(
            std::slice::from_ref(&original),
            vec![entry(8, b".hidden-\xff", Some(10))?],
            1,
        )?;
        assert!(
            rename_draft_present(&unchanged, EntryId(1), &name),
            "unchanged row lost draft for {name:?}"
        );
        let (replaced, _) = reconcile(
            std::slice::from_ref(&original),
            vec![entry(8, b".hidden-\xff", Some(11))?],
            1,
        )?;
        assert!(
            !rename_draft_present(&replaced, EntryId(1), &name),
            "replacement inherited stale rename draft"
        );
        let (renamed, _) = reconcile(&[original], vec![entry(8, b".renamed", Some(10))?], 1)?;
        assert!(
            !rename_draft_present(&renamed, EntryId(1), &name),
            "renamed row kept original draft"
        );
        assert!(!rename_draft_present(&[], EntryId(1), &name), "empty model kept rename draft");
        Ok(())
    }
    #[test]
    fn refresh_keeps_raw_identity_and_allocates_new_ids_for_replacement_and_new_names()
    -> Result<(), VfsError> {
        let old = vec![
            entry(1, b"raw-\xff", Some(10))?,
            entry(2, b"deleted", Some(11))?,
            entry(3, b"replaced", Some(12))?,
        ];
        let (new, serial) = reconcile(
            &old,
            vec![
                entry(90, b"new", Some(13))?,
                entry(91, b"raw-\xff", Some(10))?,
                entry(92, b"replaced", Some(14))?,
            ],
            7,
        )?;
        assert_eq!(new.iter().map(|e| e.id.0).collect::<Vec<_>>(), vec![8, 1, 9]);
        assert_eq!(serial, 9);
        let mut selection = Selection::default();
        selection.toggle(EntryId(1));
        selection.toggle(EntryId(3));
        selection.reconcile(&new.iter().map(|entry| entry.id).collect());
        assert_eq!(selection.ids().collect::<Vec<_>>(), vec![EntryId(1)]);
        Ok(())
    }
    #[test]
    fn refresh_identity_strengthening_and_directory_hints_are_lossless()
    -> Result<(), Box<dyn std::error::Error>> {
        let old = vec![entry(1, b"same", Some(3))?];
        let mut weak = entry(9, b"same", Some(3))?;
        if let Some(id) = weak.local_identity.as_mut() {
            id.birth = None;
            id.mount_id = None;
        }
        assert_eq!(reconcile(&old, vec![weak], 1)?.0[0].id, EntryId(1));
        let mut replaced = entry(9, b"same", Some(3))?;
        if let Some(id) = replaced.local_identity.as_mut() {
            id.birth = Some((6, 7));
        }
        assert_ne!(reconcile(&old, vec![replaced], 1)?.0[0].id, EntryId(1));
        assert_eq!(
            directory_key(&Uri::from_absolute_bytes(b"/raw-\xff/")?)?,
            directory_key(&Uri::from_absolute_bytes(b"/raw-\xff")?)?
        );
        assert_eq!(directory_key(&Uri::from_absolute_bytes(b"///")?)?, b"/");
        assert_ne!(
            directory_key(&Uri::from_absolute_bytes(b"/a")?)?,
            directory_key(&Uri::from_absolute_bytes(b"/ab")?)?
        );
        Ok(())
    }
    #[test]
    fn refresh_provisional_names_duplicate_rejection_and_counter_exhaustion_are_explicit()
    -> Result<(), VfsError> {
        let old = vec![entry(1, b"same", None)?];
        assert_eq!(reconcile(&old, vec![entry(2, b"same", Some(3))?], 1)?.0[0].id, EntryId(1));
        assert!(
            reconcile(&old, vec![entry(2, b"same", None)?, entry(3, b"same", None)?], 1).is_err(),
            "duplicate names accepted during reconciliation"
        );
        assert!(
            reconcile(&old, vec![entry(2, b"new", None)?], u64::MAX).is_err(),
            "exhausted row ID space accepted new entry"
        );
        assert!(reconcile(&old, Vec::new(), 0).is_err(), "zero next ID accepted");
        Ok(())
    }
    #[test]
    fn strong_unique_physical_renames_keep_ids_including_swaps_and_raw_names()
    -> Result<(), VfsError> {
        let old = vec![entry(1, b"a", Some(10))?, entry(2, b"b", Some(11))?];
        let (new, serial) =
            reconcile(&old, vec![entry(9, b"b", Some(10))?, entry(8, b"a", Some(11))?], 2)?;
        assert_eq!(
            new.iter().map(|entry| entry.id).collect::<Vec<_>>(),
            vec![EntryId(1), EntryId(2)]
        );
        assert_eq!(serial, 2);
        let (raw, serial) = reconcile(
            &old,
            vec![entry(9, b"raw-\xff\n", Some(10))?, entry(8, b"b", Some(11))?],
            2,
        )?;
        assert_eq!(raw[0].id, EntryId(1));
        assert_eq!(serial, 2);
        let mut selection = Selection::default();
        selection.toggle(EntryId(1));
        selection.reconcile(&raw.iter().map(|entry| entry.id).collect());
        assert_eq!(selection.ids().collect::<Vec<_>>(), vec![EntryId(1)]);
        Ok(())
    }
    #[test]
    fn ambiguous_or_incomplete_rename_identity_never_duplicates_or_steals_ids()
    -> Result<(), VfsError> {
        let old = vec![entry(1, b"a", Some(10))?];
        let (provisional, _) =
            reconcile(&old, vec![entry(8, b"a", None)?, entry(9, b"renamed", Some(10))?], 1)?;
        assert_eq!(provisional[0].id, EntryId(1));
        assert_ne!(provisional[1].id, EntryId(1));
        let mut weak = entry(1, b"a", Some(10))?;
        if let Some(identity) = weak.local_identity.as_mut() {
            identity.birth = None;
        }
        assert_ne!(reconcile(&[weak], vec![entry(9, b"b", Some(10))?], 1)?.0[0].id, EntryId(1));
        let links = vec![entry(1, b"a", Some(10))?, entry(2, b"link", Some(10))?];
        let (new, _) =
            reconcile(&links, vec![entry(9, b"b", Some(10))?, entry(8, b"link", Some(10))?], 2)?;
        assert_ne!(new[0].id, EntryId(1));
        assert_eq!(new[1].id, EntryId(2));
        let mut wrong_birth = entry(9, b"renamed", Some(10))?;
        if let Some(identity) = wrong_birth.local_identity.as_mut() {
            identity.birth = Some((99, 0));
        }
        assert_ne!(reconcile(&old, vec![wrong_birth], 1)?.0[0].id, EntryId(1));
        let duplicate = vec![entry(1, b"a", Some(10))?, entry(1, b"b", Some(11))?];
        assert!(reconcile(&duplicate, vec![], 1).is_err(), "duplicate prior rows accepted");
        Ok(())
    }
}
