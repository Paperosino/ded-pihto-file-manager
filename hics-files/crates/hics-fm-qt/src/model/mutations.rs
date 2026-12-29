//! mutations module for model.
#[path = "mutations/portal.rs"]
mod portal;
use super::*;
impl qobject::FolderModel {
    /// Move every selected object to the freedesktop trash.
    ///
    /// This is the default Delete action (REQ-OPS-060): permanent removal is a separate
    /// explicit command. The job runs on the Rust runtime and the blocking pool; the
    /// folder is re-read only after all objects have been processed, so a partially
    /// finished batch still shows an accurate directory.
    pub fn trash_selection(mut self: Pin<&mut Self>) {
        if self.rust().trashing || self.rust().busy {
            return;
        }
        let Some(parent) = self.rust().uri.clone() else {
            return;
        };
        let mut sources = Vec::new();
        // Admit the whole selection before starting work; never skip an invalid source.
        let selected = self.visible_selected_ids();
        for id in selected {
            let source = self
                .rust()
                .row_by_id
                .get(&id)
                .copied()
                .and_then(|row| self.entry_at_row(row))
                .ok_or_else(|| message(codes::SOURCE_CHANGED, &[]))
                .and_then(|entry| {
                    let uri = entry
                        .resolve_uri(&parent)
                        .map_err(|_| message(codes::SOURCE_CHANGED, &[]))?;
                    checked_trash_source(uri, entry.local_identity)
                });
            match source {
                Ok(source) => sources.push(source),
                Err(error) => {
                    self.as_mut().set_trash_error(error);
                    return;
                },
            }
        }
        if sources.is_empty() {
            self.as_mut().set_trash_error(message(codes::NOTHING_TO_TRASH, &[]));
            return;
        }
        self.start_checked_trash(sources, false);
    }
    /// Consume only the frozen Tree snapshot, never the current flat selection.
    pub fn trash_tree_sources(mut self: Pin<&mut Self>, sources_json: &QString) {
        if self.rust().trashing || self.rust().busy {
            self.as_mut().set_trash_error(message(codes::DIRECTORY_BUSY, &[]));
            return;
        }
        let sources = strict_tree_sources(&sources_json.to_string()).and_then(|sources| {
            sources
                .into_iter()
                .map(|source| {
                    checked_trash_source(source.uri, source.expected)
                        .map_err(|error| error.to_string())
                })
                .collect::<Result<Vec<_>, _>>()
        });
        match sources {
            Ok(sources) => self.start_checked_trash(sources, true),
            Err(error) => self.as_mut().set_trash_error(QString::from(&error)),
        }
    }
    pub(super) fn start_extraction_trash(self: Pin<&mut Self>, source: CheckedTrashSource) {
        self.run_checked_trash(vec![source], true, true);
    }
    pub(super) fn start_checked_trash(
        self: Pin<&mut Self>,
        sources: Vec<CheckedTrashSource>,
        tree: bool,
    ) {
        self.run_checked_trash(sources, tree, false);
    }
    fn run_checked_trash(
        mut self: Pin<&mut Self>,
        sources: Vec<CheckedTrashSource>,
        tree: bool,
        extraction: bool,
    ) {
        if sources.is_empty() {
            self.as_mut().set_trash_error(message(codes::NOTHING_TO_TRASH, &[]));
            return;
        }
        let intent = TreeDeleteSelectionIntent::capture(self.as_ref().get_ref(), tree);
        let target_uris = sources.iter().map(|(uri, _, _)| uri.to_string()).collect();
        let candidates = intent.candidates(&target_uris);
        let Some(runtime) = crate::runtime_handle() else {
            self.as_mut().set_trash_error(message(codes::RUNTIME_UNAVAILABLE, &[]));
            return;
        };
        let Some(serial) = self.rust().trash_serial.checked_add(1) else {
            self.as_mut().set_trash_error(internal_state("trash_serial_exhausted"));
            return;
        };
        let cancellation = CancellationToken::new();
        self.as_mut().rust_mut().trash_serial = serial;
        self.as_mut().rust_mut().trash_cancellation = cancellation.clone();
        self.as_mut().rust_mut().deletion_generation = Some(intent.generation);
        self.as_mut().set_trashing(true);
        self.as_mut().set_trash_total(i32::try_from(sources.len()).unwrap_or(i32::MAX));
        self.as_mut().set_trash_processed(0);
        self.as_mut().set_trash_done(0);
        self.as_mut().set_trash_error(QString::default());
        let generation = self.rust().generation;
        let qt = self.qt_thread();
        self.spawn_mutation(&runtime, "trash", serial, generation, async move {
            let mut done = 0i32;
            let mut processed = 0i32;
            let mut failures: Vec<String> = Vec::new();
            let mut removed = Vec::new();
            let mut source_may_have_changed = false;
            let groups = if tree {
                tree_trash_groups(sources)
            } else {
                sources.into_iter().map(|source| vec![source]).collect()
            };
            let mut selection = hics_fm_ops::TrashSelection::new(groups.len());
            for group in groups {
                if cancellation.is_cancelled() {
                    failures.push(crate::model::message("operation_cancelled", &[]).to_string());
                    break;
                }
                let Some((source, path, expected)) = group.first() else { continue };
                processed =
                    processed.saturating_add(i32::try_from(group.len()).unwrap_or(i32::MAX));
                if tree {
                    if let Err(error) =
                        preflight_tree_trash(&group, generation, &cancellation).await
                    {
                        failures.push(format!("{}: {error}", path.display()));
                        continue;
                    }
                }
                // Publication is an ordinary rename. A later reversible action
                // owns Ctrl+Z even if the UI has not yet received its offer.
                if extraction && !extraction::free_undo_slot().await {
                    failures.push(message(codes::SOURCE_CHANGED, &[]).to_string());
                    break;
                }
                let expected = *expected;
                let path = path.clone();
                let source = source.clone();
                let mut context = OpContext::new(DirGeneration(generation));
                context.cancellation = cancellation.child_token();
                match portal::trash(source, expected, context, &mut selection).await {
                    Ok(portal::ResultKind::Refused) => {
                        failures.push(format!(
                            "{}: {}",
                            path.display(),
                            message("trash_portal_denied", &[])
                        ));
                    },
                    Ok(portal::ResultKind::Unconfirmed) => {
                        source_may_have_changed = true;
                        failures.push(format!(
                            "{}: {}",
                            path.display(),
                            message("trash_portal_uncertain", &[])
                        ));
                        break;
                    },
                    Ok(portal::ResultKind::Done) => {
                        done = done.saturating_add(i32::try_from(group.len()).unwrap_or(i32::MAX));
                        removed.extend(
                            group.into_iter().map(|(uri, _, identity)| (uri.to_string(), identity)),
                        );
                    },
                    Err(hics_fm_ops::OperationError::Backend(error))
                        if crate::busy::is_busy(&error) =>
                    {
                        let detail = crate::busy::detail(expected).await;
                        failures.push(format!("{}: {detail}", path.display()));
                    },
                    Err(hics_fm_ops::OperationError::Backend(error)) => failures.push(format!(
                        "{}: {}",
                        path.display(),
                        describe_checked_trash_error(&error)
                    )),
                    Err(error) => {
                        failures.push(
                            message(codes::NAMESPACE_JOURNAL_FAILED, &[&error.to_string()])
                                .to_string(),
                        );
                        break;
                    },
                }
                let report = (done, processed, failures.join("\n"));
                crate::delivery(qt.queue(move |mut model: Pin<&mut qobject::FolderModel>| {
                    crate::require_gui_thread();
                    model.as_mut().apply_trash_progress(serial, report);
                }));
                #[cfg(test)]
                if crate::trash_model::panic_probe_enabled() && done == 1 {
                    tokio::task::yield_now().await;
                    std::panic::resume_unwind(Box::new("private payload"));
                }
            }
            let backend = LocalBackend;
            let mut successor = None;
            if !cancellation.is_cancelled()
                && intent
                    .lead
                    .as_ref()
                    .is_some_and(|lead| removed.iter().any(|(uri, _)| uri == lead))
            {
                for (uri, expected) in candidates {
                    if cancellation.is_cancelled() {
                        break;
                    }
                    let Ok(parsed) = Uri::parse(&uri) else { continue };
                    let context = OpContext::new(DirGeneration(generation));
                    if let Ok(metadata) = backend
                        .stat(&parsed, hics_fm_vfs::Follow::NoFollow, StatSync::Refresh, context)
                        .await
                    {
                        if let Some(receipt) =
                            validated_tree_successor((uri, expected), metadata.local_identity)
                        {
                            successor = Some(receipt);
                            break;
                        }
                    }
                }
            }
            let summary = failures.join("\n");
            crate::delivery(qt.queue(move |mut model: Pin<&mut qobject::FolderModel>| {
                crate::require_gui_thread();
                if model.rust().trash_serial != serial || !*model.trashing() {
                    return;
                }
                model.as_mut().set_trash_done(done);
                intent.apply(
                    &model.rust().selection_context,
                    model.rust().generation,
                    &removed,
                    successor,
                    cancellation.is_cancelled(),
                );
                model.as_mut().sync_selection_context();
                model.as_mut().set_trash_processed(processed);
                model.as_mut().rust_mut().deletion_generation = None;
                if !summary.is_empty() {
                    model.as_mut().set_trash_error(QString::from(&summary));
                }
                model.as_mut().set_trashing(false);
                // Re-read the directory only if the user is still looking at it.
                if model.rust().generation == generation && (done > 0 || source_may_have_changed) {
                    model.as_mut().refresh();
                } else {
                    // A rejected or cancelled delete can still have pending watch hints.
                    model.as_mut().flush_refresh();
                }
            }));
        });
    }

    /// Permanently delete the selected objects. The caller must have confirmed first.
    pub fn delete_selection_permanently(self: Pin<&mut Self>) {
        let sources = self.selected_sources_json();
        self.delete_sources_permanently(&sources);
    }
    /// Consume captured sources, never the selection at confirmation time.
    pub fn delete_sources_permanently(self: Pin<&mut Self>, sources_json: &QString) {
        self.delete_sources_impl(sources_json, false);
    }
    pub fn delete_tree_sources_permanently(self: Pin<&mut Self>, sources_json: &QString) {
        self.delete_sources_impl(sources_json, true);
    }
    pub(super) fn delete_sources_impl(
        mut self: Pin<&mut Self>,
        sources_json: &QString,
        tree: bool,
    ) {
        if self.rust().trashing || self.rust().busy {
            self.as_mut().set_trash_error(message(codes::DIRECTORY_BUSY, &[]));
            return;
        }
        let targets = match destructive_sources(&sources_json.to_string()) {
            Ok(sources) => sources,
            Err(error) => {
                self.as_mut().set_trash_error(QString::from(&error));
                return;
            },
        };
        let Some(runtime) = crate::runtime_handle() else {
            self.as_mut().set_trash_error(message(codes::RUNTIME_UNAVAILABLE, &[]));
            return;
        };
        let Some(serial) = self.rust().trash_serial.checked_add(1) else {
            self.as_mut().set_trash_error(internal_state("trash_serial_exhausted"));
            return;
        };
        // Capture the published Tree order, never reconstruct a deleted cursor from a URI.
        // The operation owns this intent only until its single completion callback.
        let intent = TreeDeleteSelectionIntent::capture(self.as_ref().get_ref(), tree);
        let target_uris: BTreeSet<_> =
            targets.iter().map(|source| source.uri.to_string()).collect();
        let candidates = intent.candidates(&target_uris);
        let cancellation = CancellationToken::new();
        self.as_mut().rust_mut().trash_serial = serial;
        self.as_mut().rust_mut().trash_cancellation = cancellation.clone();
        self.as_mut().rust_mut().deletion_generation = Some(intent.generation);
        self.as_mut().set_trashing(true);
        self.as_mut().set_trash_total(i32::try_from(targets.len()).unwrap_or(i32::MAX));
        self.as_mut().set_trash_processed(0);
        self.as_mut().set_trash_done(0);
        self.as_mut().set_trash_error(QString::default());
        let generation = self.rust().generation;
        let qt = self.qt_thread();
        self.spawn_mutation(&runtime, "permanent_delete", serial, generation, async move {
            let mut done = 0i32;
            let mut processed = 0i32;
            let mut removed = Vec::new();
            let mut failures: Vec<String> = Vec::new();
            // Refuse the entire batch if it contains a real directory, as the legacy
            // selection API did. Observe only on the worker; links are not followed.
            let backend = hics_fm_backend_local::LocalBackend;
            let mut has_directory = false;
            for source in &targets {
                if cancellation.is_cancelled() {
                    break;
                }
                let mut context = OpContext::new(DirGeneration(generation));
                context.cancellation = cancellation.child_token();
                if let Ok(metadata) = backend
                    .stat(
                        &source.uri,
                        hics_fm_vfs::Follow::NoFollow,
                        hics_fm_vfs::StatSync::Refresh,
                        context,
                    )
                    .await
                {
                    if metadata.kind == EntryKind::Directory {
                        has_directory = true;
                        processed = 1;
                        failures.push(crate::model::message("folder_trash_only", &[]).to_string());
                        break;
                    }
                }
            }
            for source in targets.into_iter().filter(|_| !has_directory) {
                let uri = source.uri;
                if cancellation.is_cancelled() {
                    failures.push(crate::model::message("operation_cancelled", &[]).to_string());
                    break;
                }
                processed += 1;
                let attempt = uri.clone();
                let Some(expected) = source.expected else {
                    failures.push(message(codes::MISSING_SOURCE_IDENTITY, &[]).to_string());
                    break;
                };
                let mut context = OpContext::new(DirGeneration(generation));
                context.cancellation = cancellation.child_token();
                let outcome = match crate::operations::engine().await {
                    Ok(engine) => {
                        engine
                            .execute(
                                hics_fm_ops::Mutation::DeletePermanent {
                                    source: attempt,
                                    expected,
                                },
                                context,
                            )
                            .await
                    },
                    Err(error) => Err(error),
                };
                match outcome {
                    Ok(_) => {
                        done += 1;
                        removed.push((uri.to_string(), expected));
                    },
                    Err(hics_fm_ops::OperationError::Backend(error))
                        if crate::busy::is_busy(&error) =>
                    {
                        let detail = crate::busy::detail(expected).await;
                        failures.push(format!("{uri}: {detail}"));
                    },
                    Err(hics_fm_ops::OperationError::Backend(error)) => {
                        failures.push(format!("{uri}: {}", describe_move_error(&error)))
                    },
                    Err(error) => {
                        failures.push(
                            message(codes::NAMESPACE_JOURNAL_FAILED, &[&error.to_string()])
                                .to_string(),
                        );
                        break;
                    },
                }
            }
            let mut successor = None;
            if !cancellation.is_cancelled()
                && intent
                    .lead
                    .as_ref()
                    .is_some_and(|lead| removed.iter().any(|(uri, _)| uri == lead))
            {
                for (uri, expected) in candidates {
                    if cancellation.is_cancelled() {
                        break;
                    }
                    let Ok(parsed) = Uri::parse(&uri) else { continue };
                    let context = OpContext::new(DirGeneration(generation));
                    if let Ok(metadata) = backend
                        .stat(
                            &parsed,
                            hics_fm_vfs::Follow::NoFollow,
                            hics_fm_vfs::StatSync::Refresh,
                            context,
                        )
                        .await
                    {
                        if let Some(receipt) =
                            validated_tree_successor((uri, expected), metadata.local_identity)
                        {
                            successor = Some(receipt);
                            break;
                        }
                    }
                }
            }
            let summary = failures.join("\n");
            crate::delivery(qt.queue(move |mut model: Pin<&mut qobject::FolderModel>| {
                crate::require_gui_thread();
                if model.rust().trash_serial != serial || !*model.trashing() {
                    return;
                }
                intent.apply(
                    &model.rust().selection_context,
                    model.rust().generation,
                    &removed,
                    successor,
                    cancellation.is_cancelled(),
                );
                model.as_mut().sync_selection_context();
                model.as_mut().set_trash_done(done);
                model.as_mut().set_trash_processed(processed);
                model.as_mut().rust_mut().deletion_generation = None;
                if !summary.is_empty() {
                    model.as_mut().set_trash_error(QString::from(&summary));
                }
                model.as_mut().set_trashing(false);
                if model.rust().generation == generation && done > 0 {
                    model.as_mut().refresh();
                } else {
                    // A rejected or cancelled delete can still have pending watch hints.
                    model.as_mut().flush_refresh();
                }
            }));
        });
    }

    /// Move every selected object into `destination`.
    ///
    /// The job runs on the blocking pool one object at a time and reports progress
    /// through the same `trashing`/`trashTotal`/`trashDone`/`trashError` properties the
    /// trash flow uses, because both are "objects leave this folder" operations.
    pub fn move_selection_to(self: Pin<&mut Self>, destination: &QString) {
        let sources = self.selected_sources_json();
        self.move_sources_to(&sources, destination);
    }
    pub fn group_into_folder(mut self: Pin<&mut Self>, snapshot: &QString, name: &QString) -> bool {
        let Some(parent) = self.rust().uri.clone() else { return false };
        if !parent.is_local()
            || self.rust().creating_directory
            || self.rust().trashing
            || self.rust().busy
        {
            self.set_creation_error(message(codes::DIRECTORY_BUSY, &[]));
            return false;
        }
        let Ok(leaf) = EntryName::new(name.to_string().into_bytes()) else {
            self.set_creation_error(message(codes::INVALID_ENTRY_NAME, &[]));
            return false;
        };
        if leaf.contains_bidi_controls() {
            self.set_creation_error(message(codes::INVALID_ENTRY_NAME, &[]));
            return false;
        }
        let Ok(target) = child_uri(&parent, &leaf) else {
            self.set_creation_error(message(codes::INVALID_DESTINATION, &[]));
            return false;
        };
        let captured = snapshot.to_string();
        let complete = destructive_sources(&captured).is_ok_and(|sources| {
            !sources.is_empty()
                && usize::try_from(self.rust().selected_count) == Ok(sources.len())
                && sources.iter().all(|s| {
                    s.expected.is_some() && navigation::parent_of(&s.uri).as_ref() == Some(&parent)
                })
        });
        if !complete || captured != self.selected_sources_json().to_string() {
            self.set_creation_error(message(codes::SOURCE_CHANGED, &[]));
            return false;
        }
        self.as_mut().start_move(snapshot, &QString::from(target.as_str()), true);
        self.rust().trashing
    }
    pub fn move_sources_to(self: Pin<&mut Self>, sources_json: &QString, destination: &QString) {
        self.start_move(sources_json, destination, false);
    }
    fn start_move(
        mut self: Pin<&mut Self>,
        sources_json: &QString,
        destination: &QString,
        create_folder: bool,
    ) {
        if self.rust().trashing || self.rust().busy {
            // Say why nothing happened instead of silently ignoring the request.
            self.as_mut().set_trash_error(message(codes::DIRECTORY_BUSY, &[]));
            return;
        }
        let destination_text = destination.to_string();
        let parsed = if destination_text.starts_with("file://") {
            Uri::parse(&destination_text)
        } else {
            Uri::from_absolute_bytes(destination_text.as_bytes())
        };
        let Ok(destination_uri) = parsed else {
            self.as_mut().set_trash_error(message(codes::INVALID_DESTINATION, &[]));
            return;
        };
        let sources = match destructive_sources(&sources_json.to_string()) {
            Ok(sources) => sources,
            Err(error) => {
                self.as_mut().set_trash_error(QString::from(&error));
                return;
            },
        };
        let mut targets = Vec::with_capacity(sources.len());
        for source in sources {
            let bytes = source.uri.local_bytes();
            let name = bytes.rsplit(|byte| *byte == b'/').next().unwrap_or_default();
            let Ok(name) = EntryName::new(name.to_vec()) else {
                self.as_mut().set_trash_error(internal_state("move_source_name"));
                return;
            };
            let Ok(target) = child_uri(&destination_uri, &name) else {
                self.as_mut().set_trash_error(internal_state("move_source_uri"));
                return;
            };
            let Some(expected) = source.expected else {
                self.as_mut().set_trash_error(message(codes::MISSING_SOURCE_IDENTITY, &[]));
                return;
            };
            targets.push((source.uri, target, expected));
        }
        let Some(runtime) = crate::runtime_handle() else {
            self.as_mut().set_trash_error(message(codes::RUNTIME_UNAVAILABLE, &[]));
            return;
        };
        let Some(serial) = self.rust().trash_serial.checked_add(1) else {
            self.as_mut().set_trash_error(internal_state("move_serial_exhausted"));
            return;
        };
        let cancellation = CancellationToken::new();
        self.as_mut().rust_mut().trash_serial = serial;
        self.as_mut().rust_mut().trash_cancellation = cancellation.clone();
        self.as_mut().set_trashing(true);
        self.as_mut().set_trash_total(i32::try_from(targets.len()).unwrap_or(i32::MAX));
        self.as_mut().set_trash_processed(0);
        self.as_mut().set_trash_done(0);
        self.as_mut().set_trash_error(QString::default());
        let generation = self.rust().generation;
        let qt = self.qt_thread();
        self.spawn_mutation(&runtime, "move", serial, generation, async move {
            let backend = hics_fm_backend_local::LocalBackend;
            let mut done = 0i32;
            let mut processed = 0i32;
            let mut failures: Vec<String> = Vec::new();
            let mut source_may_have_changed = false;
            let mut review_op = None;
            let count = targets.len();
            let mut receipt = String::new();
            if create_folder || count > 1 {
                let mut cx=OpContext::new(DirGeneration(generation));
                cx.cancellation=cancellation.child_token();
                let inputs=targets.iter().map(|(uri,_,id)|(uri.clone(),*id)).collect::<Vec<_>>();
                let group=async {
                    let engine = crate::operations::engine().await?;
                    if create_folder {
                        engine.folder_with_selection(&inputs, &destination_uri, cx).await.map(Some)
                    } else {
                        engine.try_move_group(&inputs, &destination_uri, cx).await
                    }
                }.await;
                match group {
                    Ok(Some(batch)) => {
                        done=i32::try_from(batch.entries.len()).unwrap_or(i32::MAX);
                        processed=done;
                        receipt=batch.op.to_string();
                        targets.clear();
                    }
                    Ok(None) => {}
                    Err(error) => {
                        source_may_have_changed=true;
                        processed=i32::try_from(count).unwrap_or(i32::MAX);
                        let detail = match &error {
                            hics_fm_ops::OperationError::Backend(VfsError::Io { source, .. })
                                if create_folder && source.kind() == std::io::ErrorKind::AlreadyExists =>
                                    message(codes::DESTINATION_EXISTS, &[&destination_text]),
                            hics_fm_ops::OperationError::Backend(problem) if create_folder =>
                                vfs_guidance(problem),
                            hics_fm_ops::OperationError::Uncertain { op, detail } => {
                                review_op = Some(op.to_string());
                                message(codes::NAMESPACE_UNCERTAIN, &[&op.to_string(), detail])
                            },
                            _ => message(codes::BATCH_RENAME_FAILED, &[&error.to_string()]),
                        };
                        failures.push(detail.to_string());
                        targets.clear();
                    }
                }
            }
            for (source, target, expected) in targets {
                if cancellation.is_cancelled() {
                    failures.push(message(codes::OPERATION_CANCELLED, &[]).to_string());
                    break;
                }
                let mut context = OpContext::new(DirGeneration(generation));
                context.cancellation = cancellation.child_token();
                processed += 1;
                // Freeze the selected identity, never accept a freshly substituted object.
                match backend.stat(&source, hics_fm_vfs::Follow::NoFollow, hics_fm_vfs::StatSync::Refresh, context.child()).await {
                    Ok(metadata) if metadata.local_identity.is_some_and(|actual| expected.matches_observation(actual)) => {},
                    Ok(_) => { failures.push(describe_move_error(&VfsError::SourceChanged { uri: source.clone() }).to_string()); continue; },
                    Err(error) => { failures.push(describe_move_error(&error).to_string()); continue; },
                }
                match crate::operations::move_entry(source.clone(), target.clone(), expected, context.child()).await {
                    Ok(crate::operations::MoveResult::Review(review)) => {
                        match *review {
                            Ok(outcome) => {
                                source_may_have_changed = true;
                                // A mixed failure report must outlive restoration of one item.
                                if failures.is_empty() {
                                    review_op = Some(outcome.recovery.op.to_string());
                                }
                                let retained = outcome.recovery.payload.as_ref().map(ToString::to_string)
                                    .unwrap_or_else(|| message("move_retained_unknown", &[]).to_string());
                                failures.push(message("move_retained_review", &[
                                    &outcome.source.to_string(), &outcome.target.to_string(), &retained,
                                    &format!("op={}; state={:?}; intended={}; quarantine={}; observation={:?}; {}", outcome.recovery.op, outcome.disposition, outcome.recovery.intended_payload, outcome.recovery.quarantine, outcome.recovery.disposition, outcome.detail),
                                ]).to_string());
                            },
                            Err(error) => {
                                source_may_have_changed |= error.destination_may_exist;
                                failures.push(error.user_message());
                            },
                        }
                        // No later selection is moved while the retained result needs review.
                        break;
                    },
                    Ok(crate::operations::MoveResult::Renamed(op)) => {
                        if count == 1 { receipt = op.to_string(); }
                        done += 1;
                    },
                    Ok(crate::operations::MoveResult::Busy) => {
                        failures.push(format!("{source}: {}",crate::operations::busy_move_detail(expected).await));
                        break;
                    },
                    Ok(crate::operations::MoveResult::SourceRetained(receipt)) => {
                        source_may_have_changed = true;
                        failures.push(message("move_source_kept", &[
                            &source.to_string(), &target.to_string(),
                            &format!("copy_op={}; warnings={:?}", receipt.op, receipt.copied.as_ref().map(|copy| copy.warnings)),
                        ]).to_string());
                        break;
                    },
                    Err(hics_fm_ops::OperationError::Backend(error)) => {
                        source_may_have_changed = true;
                        failures.push(format!("{source}: {}", describe_move_error(&error)))
                    },
                    Err(error) => {
                        source_may_have_changed = true;
                        failures.push(message("move_tree_incomplete", &[&error.to_string()]).to_string());
                        break;
                    },
                }
            }
            let summary = failures.join("\n");
            crate::delivery(qt.queue(move |mut model: Pin<&mut qobject::FolderModel>| { crate::require_gui_thread();
                if model.rust().trash_serial != serial || !*model.trashing() {
                    return;
                }
                model.as_mut().set_trash_done(done);
                model.as_mut().set_trash_processed(processed);
                if !summary.is_empty() {
                    // QML captures the operation ID synchronously with this specific error.
                    if let Some(op) = review_op {
                        model.as_mut().set_review_op(QString::from(&op));
                    }
                    model.as_mut().set_trash_error(QString::from(&summary));
                    model.as_mut().set_review_op(QString::default());
                }
                model.as_mut().set_trashing(false);
                if summary.is_empty() && done > 0 && usize::try_from(done) == Ok(count) {
                    model.as_mut().move_committed(&QString::from(destination_uri.as_str()), &QString::from(&receipt));
                }
                if model.rust().generation == generation && (done > 0 || source_may_have_changed) {
                    if model.rust().busy || model.rust().refreshing {
                        model.as_mut().rust_mut().refresh_pending = refresh::Pending::Required;
                    } else {
                        model.as_mut().refresh();
                    }
                }
            }));
        });
    }

    fn apply_trash_progress(mut self: Pin<&mut Self>, serial: u64, report: (i32, i32, String)) {
        if self.rust().trash_serial != serial || !*self.trashing() {
            return;
        }
        self.as_mut().set_trash_processed(report.1);
        self.as_mut().set_trash_done(report.0);
        if !report.2.is_empty() {
            self.as_mut().set_trash_error(QString::from(&report.2));
        }
    }

    fn spawn_mutation(
        &self,
        runtime: &tokio::runtime::Handle,
        operation: &'static str,
        serial: u64,
        generation: u64,
        work: impl std::future::Future<Output = ()> + Send + 'static,
    ) {
        let qt = self.qt_thread();
        #[cfg(test)]
        let partial_trash = operation == "trash" && *self.trash_total() == 2;
        runtime.spawn(async move {
            #[cfg(test)]
            let work = async move {
                if crate::trash_model::panic_probe_enabled() && !partial_trash {
                    tokio::task::yield_now().await;
                    std::panic::resume_unwind(Box::new("private payload"));
                }
                work.await;
            };
            if crate::worker::recover_worker(operation, work).await.is_ok() {
                return;
            }
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if model.rust().trash_serial != serial || !*model.trashing() {
                    return;
                }
                model.rust().trash_cancellation.cancel();
                model.as_mut().rust_mut().deletion_generation = None;
                model
                    .as_mut()
                    .set_trash_error(message(codes::NAMESPACE_WORKER_FAILED, &[operation]));
                // QML consumes the final result synchronously on trashingChanged.
                model.as_mut().set_trashing(false);
                #[cfg(test)]
                if crate::trash_model::panic_probe_enabled() {
                    crate::delivery(model.qt_thread().queue(move |mut target| {
                        crate::require_gui_thread();
                        target.as_mut().apply_trash_progress(serial, (99, 99, "stale".into()));
                        crate::trash_model::LATE_PROGRESS
                            .fetch_add(1, std::sync::atomic::Ordering::Release);
                    }));
                }
                // A namespace change may have completed before the worker failed.
                if model.rust().generation == generation {
                    if model.rust().busy || model.rust().refreshing {
                        model.as_mut().rust_mut().refresh_pending = refresh::Pending::Required;
                    } else {
                        model.as_mut().refresh();
                    }
                } else {
                    model.as_mut().flush_refresh();
                }
            }));
        });
    }

    /// Cancel a running trash job. Objects already moved stay in the trash.
    pub fn cancel_trash(self: Pin<&mut Self>) {
        if !self.rust().trashing {
            return;
        }
        self.rust().trash_cancellation.cancel();
    }
}
