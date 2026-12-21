use super::*;
impl qobject::FolderModel {
    pub(super) fn resume_listing(mut self: Pin<&mut Self>, uri: Uri, projection: bool) {
        self.as_mut().rust_mut().loading_projection = projection;
        self.as_mut().start_listing(uri);
        self.as_mut().rust_mut().loading_projection = false;
    }
    pub(super) fn start_listing(mut self: Pin<&mut Self>, uri: Uri) {
        self.rust().filter_cancel.cancel();
        let remember = !self.rust().loading_projection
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
            let path = QString::from(uri.as_str());
            self.as_mut().begin_selection_navigation(&path);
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
        self.as_mut().rust_mut().refresh_pending = false;
        self.as_mut().rust_mut().watch_gate = Default::default();
        self.as_mut().set_refreshing(false);
        self.as_mut().rust_mut().entry_serial = 0;
        let observation = self
            .rust()
            .selection_context
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .begin_observation(uri.as_str());
        self.as_mut().rust_mut().selection_observation = Some(observation);
        let changed_folder = !self.rust().loading_projection
            && self.rust().uri.as_ref().is_some_and(|old| old != &uri);
        self.as_mut().rust_mut().uri = Some(uri.clone());
        self.as_mut().rust_mut().entries = Arc::new(Vec::new());
        self.as_mut().rust_mut().visible.clear();
        self.as_mut().rust_mut().row_by_id.clear();
        self.as_mut().set_selected_count(0);
        self.as_mut().set_total_count(0);
        self.as_mut().clear_rows();
        self.as_mut().set_busy(true);
        if changed_folder {
            // The old rows are already gone. Reapplying a filter here would
            // incorrectly publish an empty selection for the incoming folder.
            self.as_mut().rust_mut().highlights = None;
            self.as_mut().rust_mut().filter.clear();
            self.as_mut().set_filter_error(QString::default());
            self.as_mut().set_filter_error_span(None);
            self.as_mut().set_filter_candidate_count(0);
            self.as_mut().filter_state_changed();
        }
        self.as_mut().set_location(QString::from(location_text(&uri)));
        self.as_mut().set_error(QString::default());
        self.as_mut().set_listing_failure(QString::default());
        if uri.is_archive() {
            self.as_mut().stop_watching();
            self.as_mut().rust_mut().selection.clear();
        } else {
            self.as_mut().start_watching(uri.clone());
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
        runtime.spawn(async move {
            use hics_fm_vfs::view_cache;
            let order = format!("{sort:?}");
            let ticket = view_cache::generation();
            let cached = if changed_folder && !uri.is_archive() {
                let remote = hics_fm_vfs::mounts::listing_kind(&uri).await.is_some();
                view_cache::preview(&uri, &order, remote, false)
            } else {
                None
            };
            let provisional = cached.is_some();
            let result = if let Some(rows) = cached {
                Ok(rows)
            } else {
                let result = collect(&uri, context, sort, false, Arc::clone(&mime_rows)).await;
                if let Ok(rows) = &result {
                    view_cache::publish(ticket, &uri, &order, rows);
                }
                result
            };
            match result {
                Ok(entries) => {
                    let mut iter = entries.into_iter();
                    loop {
                        let batch: Vec<_> = iter.by_ref().take(1024).collect();
                        if batch.is_empty() {
                            break;
                        }
                        let rows = match batch
                            .iter()
                            .map(|entry| make_row(&uri, entry, &mime_rows))
                            .collect::<Result<Vec<_>, _>>()
                        {
                            Ok(rows) => rows,
                            Err(_) => return,
                        };
                        let (ack, received) = tokio::sync::oneshot::channel();
                        if qt_thread
                            .queue(move |mut model| {
                                crate::require_gui_thread();
                                if model.rust().generation == generation {
                                    let offset = model.rust().entries.len();
                                    let serial = batch
                                        .iter()
                                        .map(|entry| entry.id.0)
                                        .max()
                                        .unwrap_or(0)
                                        .max(model.rust().entry_serial);
                                    model.as_mut().rust_mut().entry_serial = serial;
                                    let mut projected = Vec::new();
                                    for ((index, entry), row) in batch.iter().enumerate().zip(rows)
                                    {
                                        if !model.rust().show_hidden && entry.name.is_hidden() {
                                            continue;
                                        }
                                        if let Ok(position) =
                                            i32::try_from(model.rust().visible.len())
                                        {
                                            model
                                                .as_mut()
                                                .rust_mut()
                                                .row_by_id
                                                .insert(entry.id, position);
                                            model.as_mut().rust_mut().visible.push(offset + index);
                                            projected.push(row);
                                        }
                                    }
                                    if let Some(entries) =
                                        Arc::get_mut(&mut model.as_mut().rust_mut().entries)
                                    {
                                        entries.extend(batch);
                                        model.as_mut().append_rows(&projected);
                                    } else {
                                        model
                                            .as_mut()
                                            .set_error(internal_state("directory_snapshot_shared"));
                                        model.as_mut().set_busy(false);
                                    }
                                }
                                let _ = ack.send(());
                            })
                            .is_err()
                        {
                            return;
                        }
                        if received.await.is_err() {
                            return;
                        }
                    }
                    let _ = qt_thread.queue(move |mut model| {
                        crate::require_gui_thread();
                        if model.rust().generation == generation {
                            if provisional {
                                model.as_mut().set_busy(false);
                                if model.rust().generation == generation {
                                    model.as_mut().rust_mut().refresh_pending = true;
                                    model.flush_refresh();
                                }
                                return;
                            }
                            model.as_mut().observe_selection_parent();
                            if !model.rust().loading_projection
                                && model.rust().filter.needle().is_empty()
                            {
                                let saved = model.rust().uri.as_ref().and_then(|current| {
                                    let (path, important) = folder_state_key(current);
                                    let key = hics_fm_core::FolderKey { path: &path, important };
                                    crate::view_store::store(|store| {
                                        store.resolve(&key).saved_filter
                                    })
                                });
                                if let Some((text, kind, case_sensitive)) = saved {
                                    model.as_mut().set_filter(
                                        &QString::from(text),
                                        kind,
                                        case_sensitive,
                                    );
                                }
                            }
                            model.as_mut().set_busy(false);
                            if model.rust().generation != generation {
                                return;
                            }
                            model.as_mut().publish_pending_created(generation);
                        }
                    });
                },
                Err(error) => {
                    let failure = listing_failure_kind(&error);
                    let message =
                        crate::model::message("action_location", &[&error.to_string()]).to_string();
                    let _ = qt_thread.queue(move |mut model| {
                        crate::require_gui_thread();
                        if model.rust().generation == generation {
                            model.as_mut().set_listing_failure(QString::from(failure));
                            model.as_mut().set_error(QString::from(&message));
                            model.as_mut().set_busy(false);
                        }
                    });
                },
            }
        });
    }
}
