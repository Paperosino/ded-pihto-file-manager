//! navigation module for model.
use super::*;

impl qobject::FolderModel {
    pub fn archive_candidate(&self, name: &QString) -> bool {
        let lower = name.to_string().to_ascii_lowercase();
        [
            ".zip", ".tar", ".tar.gz", ".tgz", ".tar.zst", ".tzst", ".tar.bz2", ".tbz2", ".tar.xz",
            ".txz", ".7z", ".rar", ".cab",
        ]
        .iter()
        .any(|suffix| lower.ends_with(suffix))
    }
    #[must_use = "check whether the requested location was accepted"]
    pub fn open_picker_archive(mut self: Pin<&mut Self>, path: &QString, enter: bool) -> bool {
        let text = path.to_string();
        let parsed = Uri::parse(&text).ok().and_then(|uri| {
            if enter {
                hics_fm_backend_archive::Address::container_root(&uri).ok()
            } else {
                Some(uri)
            }
        });
        match parsed {
            Some(uri) if uri.is_virtual() => {
                self.start_listing(uri);
                true
            },
            _ => {
                self.as_mut().set_error(message(
                    "action_location",
                    &[&hics_fm_core::UriError::Invalid.to_string()],
                ));
                false
            },
        }
    }

    pub fn picker_folder(&self, category: &QString) -> QString {
        QString::from(crate::view_store::picker_folder(&category.to_string()).as_str())
    }

    pub fn remember_picker_folder(&self, category: &QString) {
        if *self.busy() || *self.refreshing() || !self.error().is_empty() {
            return;
        }
        if let Some(uri) = self.rust().uri.as_ref() {
            crate::view_store::remember_picker_folder(&category.to_string(), uri);
        }
    }

    // One bounded pass over the current projection. Never read a file to find a candidate.
    pub fn image_candidate(&self, start: i32) -> i32 {
        let state = self.rust();
        let cache = state.mime_rows.try_read().ok().filter(|rows| !rows.is_empty());
        for row in start..start.saturating_add(128) {
            let Some(entry) = self.entry_at_row(row) else { break };
            if entry.kind != EntryKind::File {
                continue;
            }
            let mime = cache.as_ref().and_then(|rows| {
                let uri = entry.resolve_uri(state.uri.as_ref()?).ok()?;
                crate::row::cached_mime_at(uri.as_str(), entry, rows)
            });
            let candidate = match mime {
                None | Some("" | "application/octet-stream") => entry
                    .name
                    .as_bytes()
                    .rsplitn(2, |byte| *byte == b'.')
                    .next()
                    .filter(|_| entry.name.as_bytes().contains(&b'.'))
                    .is_some_and(|ext| {
                        ["png", "jpg", "jpeg", "webp", "gif", "bmp", "tiff", "tif", "avif", "heic"]
                            .iter()
                            .any(|suffix| ext.eq_ignore_ascii_case(suffix.as_bytes()))
                    }),
                Some(name) => name.starts_with("image/"),
            };
            if candidate {
                return row;
            }
        }
        -1
    }

    pub fn is_file_row(&self, row: i32) -> bool {
        self.entry_at_row(row).is_some_and(|entry| {
            entry.kind == EntryKind::File
                && (entry.local_identity.is_some()
                    || self.rust().uri.as_ref().is_some_and(Uri::is_virtual))
        })
    }

    pub fn primary_folder_uri(&self) -> QString {
        match crate::view_store::fresh_window_target() {
            Some(folder) => QString::from(folder),
            None => QString::from(crate::view_store::primary_folder().as_str()),
        }
    }

    pub fn initial_workspace(&self) -> QString {
        QString::from(crate::view_store::initial_workspace())
    }
    pub fn manage_workspaces(self: Pin<&mut Self>, name: &QString, layout: &QString) {
        let Some(runtime) = crate::runtime_handle() else {
            self.workspaces_ready(&QString::default());
            return;
        };
        let qt = self.qt_thread();
        let name = name.to_string();
        let text = layout.to_string();
        runtime.spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                crate::view_store::workspaces::manage(&name, &text)
            })
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default();
            crate::delivery(qt.queue(move |model| {
                crate::require_gui_thread();
                model.workspaces_ready(&QString::from(result));
            }));
        });
    }
    pub fn saved_tabs(&self) -> QString {
        QString::from(crate::view_store::tabs_json())
    }
    pub fn remember_tabs(&self, tabs: &QString) {
        if !*self.busy() && self.error().is_empty() {
            crate::view_store::remember_tabs(&tabs.to_string());
        }
    }
    pub fn remember_primary(&self) {
        if *self.busy() || !self.error().is_empty() {
            return;
        }
        if let Some(uri) = self.rust().uri.as_ref() {
            let key = crate::view_store::folder_key(uri);
            let home = self.home_location().to_string();
            crate::view_store::set_primary_folder(
                if key == home || (home.is_empty() && key == "file:///") {
                    String::new()
                } else {
                    key
                },
            );
        }
    }

    pub fn restore_directory(mut self: Pin<&mut Self>, location: &QString) {
        let (Ok(original), Some(runtime)) =
            (canonical_location_uri(&location.to_string()), crate::runtime_handle())
        else {
            if !self.as_mut().open_directory(location) {
                debug_assert!(
                    !self.error().is_empty(),
                    "rejected restore must explain the failure"
                );
            }
            return;
        };
        // A fresh window has an explicit target, not a stale saved directory.
        if crate::view_store::fresh_window_target() == Some(original.as_str()) {
            self.start_listing(original);
            return;
        }
        // This entry point is used only for the initial pane. A navigation
        // accepted during lookup supersedes it, even if it goes to the same URI.
        let generation = self.rust().generation;
        let qt = self.qt_thread();
        self.as_mut().set_busy(true);
        runtime.spawn(async move {
            let requested = original.clone();
            let resolved = tokio::time::timeout(
                std::time::Duration::from_secs(2),
                tokio::task::spawn_blocking(move || restored_directory(&requested)),
            )
            .await
            .unwrap_or_else(|_| Ok(original.clone()))
            .unwrap_or_else(|_| original.clone());
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if model.rust().generation != generation {
                    return;
                }
                model.as_mut().start_listing(resolved.clone());
                if resolved != original && model.rust().uri.as_ref() == Some(&resolved) {
                    model.as_mut().rust_mut().restored_from = QString::from(original.as_str());
                    model.as_mut().restored_from_changed();
                }
            }));
        });
    }

    pub fn toolbar_profile(&self) -> QString {
        QString::from(&crate::view_store::toolbar::load())
    }
    pub fn save_toolbar_profile(&self, profile: &QString) -> bool {
        crate::view_store::toolbar::save(&profile.to_string())
    }
    pub fn context_menu_profile(&self) -> QString {
        QString::from(&crate::view_store::context_menus::load())
    }
    pub fn save_context_menu_profile(&self, profile: &QString) -> bool {
        crate::view_store::context_menus::save(&profile.to_string())
    }
    pub fn primary_percent(&self) -> i32 {
        crate::view_store::primary_percent()
    }
    pub fn remember_primary_percent(&self, value: i32) {
        crate::view_store::set_primary_percent(value);
    }
    pub fn places_width(&self) -> i32 {
        crate::view_store::places_width()
    }
    pub fn remember_places_width(&self, value: i32) {
        crate::view_store::set_places_width(value);
    }
    pub fn split_folder(&self) -> QString {
        QString::from(crate::view_store::split_folder())
    }
    pub fn remember_split(&self, path: &QString) {
        if path.is_empty() {
            crate::view_store::set_split_folder(String::new());
        } else if let Ok(uri) = canonical_location_uri(&path.to_string()) {
            crate::view_store::set_split_folder(crate::view_store::folder_key(&uri));
        }
    }
    pub fn preferred_mode(&self) -> QString {
        self.rust()
            .uri
            .as_ref()
            .map(|uri| QString::from(crate::view_store::mode_preference(uri, None)))
            .unwrap_or_default()
    }
    pub fn remember_mode(&self, mode: &QString, global: bool) {
        use hics_fm_core::ViewMode;
        let Some(uri) = self.rust().uri.as_ref() else { return };
        let mode = match mode.to_string().as_str() {
            "list" => ViewMode::Details,
            "icons" => ViewMode::Icons,
            "tree" => ViewMode::Tree,
            "gallery" => ViewMode::Gallery,
            "columns" => ViewMode::Columns,
            _ => return,
        };
        if !global && !*self.busy() && !self.rust().projecting && self.filter_error().is_empty() {
            let (path, important) = folder_state_key(uri);
            let key = hics_fm_core::FolderKey { path: &path, important };
            let text = self.rust().filter.needle();
            let kind = super::filter_mode_id(self.rust().filter.mode());
            let saved = (!text.is_empty() && text.len() <= 4096)
                .then(|| (text.to_owned(), kind, self.rust().filter_case_sensitive));
            crate::view_store::store(|store| {
                let mut state = store.resolve(&key);
                state.saved_filter = saved;
                store.remember_if_changed(&key, &state)
            });
        }
        crate::view_store::mode_preference(uri, Some((mode, global)));
    }
    pub fn local_destination(&self, path: &QString) -> QString {
        canonical_location_uri(&path.to_string())
            .map(|uri| QString::from(uri.as_str()))
            .unwrap_or_default()
    }
    pub fn canonical_location(&self, path: &QString) -> QString {
        navigation_uri(&path.to_string()).map(|uri| QString::from(uri.as_str())).unwrap_or_default()
    }
    /// Return the first matching visual row, -1 while publishing, -2 for no match.
    pub fn select_published(mut self: Pin<&mut Self>, snapshot: &QString) -> i32 {
        let state = self.rust();
        if state.busy
            || state.refreshing
            || state.sorting
            || state.projecting
            || state.refresh_pending != refresh::Pending::Idle
        {
            return -1;
        }
        let Some(parent) = state.uri.as_ref() else { return -2 };
        let Ok(sources) = crate::copy_sources::decode(&snapshot.to_string()) else { return -2 };
        let ids = matching_visible_source_ids(parent, &state.entries, &state.visible, &sources);
        let Some(row) = ids.first().and_then(|id| state.row_by_id.get(id)).copied() else {
            return -2;
        };
        self.as_mut().replace_context_ids(&ids);
        self.publish_selection();
        row
    }
    pub fn restore_selection_sources(mut self: Pin<&mut Self>, sources_json: &QString) -> i32 {
        if self.rust().busy
            || self.rust().refreshing
            || self.rust().sorting
            || self.rust().projecting
        {
            return -1;
        }
        // Invalid/empty snapshots restore nothing and clear an unrelated old selection.
        // In particular, a missing identity never degrades into URI-only restoration.
        let sources = crate::copy_sources::decode(&sources_json.to_string()).unwrap_or_default();
        let ids = self
            .rust()
            .uri
            .as_ref()
            .map(|parent| {
                matching_visible_source_ids(
                    parent,
                    &self.rust().entries,
                    &self.rust().visible,
                    &sources,
                )
            })
            .unwrap_or_default();
        self.as_mut().replace_context_ids(&ids);
        let restored = i32::try_from(ids.len()).unwrap_or(i32::MAX);
        self.publish_selection();
        restored
    }
    pub fn begin_selection_preview(self: Pin<&mut Self>, additive: bool) -> bool {
        self.rust()
            .selection_context
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .begin_preview(additive)
    }
    pub fn finish_selection_preview(mut self: Pin<&mut Self>, commit: bool) {
        self.rust()
            .selection_context
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .finish_preview(commit);
        self.as_mut().sync_selection_context();
    }
    pub fn load_projection(mut self: Pin<&mut Self>, path: &QString) -> bool {
        self.as_mut().rust_mut().loading_projection = true;
        let result = self.as_mut().open_directory(path);
        self.as_mut().rust_mut().loading_projection = false;
        result
    }
    pub fn begin_selection_navigation(mut self: Pin<&mut Self>, path: &QString) -> bool {
        let text = path.to_string();
        let uri = if text.starts_with("file://")
            || text.starts_with("archive://")
            || text.starts_with("search://")
        {
            Uri::parse(&text)
        } else {
            Uri::from_absolute_bytes(text.as_bytes())
        };
        let Ok(uri) = uri else { return false };
        if self.as_mut().redirect_locked(&uri) {
            return false;
        }
        self.navigate_selection(&uri);
        true
    }

    pub(super) fn navigate_selection(mut self: Pin<&mut Self>, uri: &Uri) {
        self.rust()
            .selection_context
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .navigate(uri.as_str());
        self.as_mut().sync_selection_context();
    }
    #[must_use = "check whether the requested location was accepted"]
    pub fn open_directory(self: Pin<&mut Self>, path: &QString) -> bool {
        self.open_resolved_directory(path, 0)
    }
    #[must_use = "check whether the resolved location was accepted"]
    pub fn open_resolved_directory(
        mut self: Pin<&mut Self>,
        path: &QString,
        elapsed_ms: i32,
    ) -> bool {
        let text = path.to_string();
        let parsed = if text.starts_with("file://")
            || text.starts_with("archive://")
            || text.starts_with("search://")
        {
            Uri::parse(&text)
        } else {
            Uri::from_absolute_bytes(text.as_bytes())
        };
        match parsed {
            Ok(uri) => {
                if self.as_mut().redirect_locked(&uri) {
                    return true;
                }
                self.as_mut().arm_listing_feedback(elapsed_ms);
                self.begin_listing(uri);
                true
            },
            Err(error) => {
                self.as_mut()
                    .set_error(crate::model::message("action_location", &[&error.to_string()]));
                false
            },
        }
    }
    pub fn drop_sources(
        &self,
        payload: &QString,
        target: &QString,
        gnome: &QString,
        kde: &QString,
        cut: bool,
    ) -> QString {
        let Ok(target) = Uri::parse(&target.to_string()) else { return QString::default() };
        if crate::model::local_uri_bytes(&target).is_err() {
            return QString::default();
        }
        let payload = payload.to_string();
        if payload.contains(char::REPLACEMENT_CHARACTER) {
            return QString::default();
        }
        if !valid_drop_effect(&payload, &gnome.to_string(), &kde.to_string(), cut) {
            return QString::default();
        }
        let Ok(offer) = hics_fm_core::parse_copy_drop(payload.as_bytes(), &target) else {
            return QString::default();
        };
        let urls: Vec<_> = offer.uris.iter().map(Uri::as_str).collect();
        QString::from(&serde_json::to_string(&urls).unwrap_or_default())
    }
    pub fn probe_drop_mime(mut self: Pin<&mut Self>, sources: &QString) {
        let Ok(raw) = serde_json::from_str::<Vec<String>>(&sources.to_string()) else { return };
        let Some(first) = raw.first() else { return };
        let Ok(uri) = Uri::parse(first) else { return };
        if !uri.local_bytes().starts_with(b"/") {
            return;
        }
        let Some(runtime) = crate::runtime_handle() else { return };
        let Some(serial) = self.rust().drop_mime_serial.checked_add(1) else { return };
        self.as_mut().rust_mut().drop_mime_serial = serial;
        self.as_mut().set_drop_mime(QString::default());
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let context = OpContext::new(DirGeneration(serial));
            let Ok(stat) = LocalBackend
                .stat(&uri, hics_fm_vfs::Follow::NoFollow, StatSync::Refresh, context.child())
                .await
            else {
                return;
            };
            let Some((parent, entry)) = crate::properties::sniff_target_for(&uri, &stat) else {
                return;
            };
            let result = tokio::task::spawn_blocking(move || {
                crate::row::sniff_entry(&parent, &entry, &context)
            })
            .await;
            let mime = result.ok().and_then(Result::ok).unwrap_or_default();
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if model.rust().drop_mime_serial == serial {
                    model.as_mut().set_drop_mime(QString::from(&mime));
                }
            }));
        });
    }
    pub fn command_key(&self, value: &QString) -> QString {
        let text = value.to_string();
        let folded = hics_fm_unicode::prepare(&text).map_or(text, |key| key.folded);
        QString::from(&folded)
    }
    pub fn home_location(&self) -> QString {
        QString::from(
            &std::env::var_os("HOME")
                .filter(|home| std::path::Path::new(home).is_absolute())
                .and_then(|home| Uri::from_absolute_bytes(home.as_bytes()).ok())
                .map(|uri| uri.to_string())
                .unwrap_or_default(),
        )
    }
    pub fn go_home(mut self: Pin<&mut Self>) {
        match std::env::var_os("HOME")
            .filter(|home| std::path::Path::new(home).is_absolute())
            .and_then(|home| Uri::from_absolute_bytes(home.as_bytes()).ok())
        {
            Some(uri) => self.start_listing(uri),
            None => self.as_mut().set_error(message(codes::HOME_NOT_ABSOLUTE, &[])),
        }
    }
    pub fn root_location(&self) -> QString {
        QString::from("file:///")
    }
    pub fn crumb_labels(&self, uri: &QString) -> QString {
        let labels =
            navigation_uri(&uri.to_string()).map(|uri| crumb_labels_for(&uri)).unwrap_or_default();
        QString::from(&serde_json::to_string(&labels).unwrap_or_else(|_| "[]".into()))
    }
    pub fn ancestor_location(&self, uri: &QString, levels: i32) -> QString {
        navigation_uri(&uri.to_string())
            .ok()
            .and_then(|uri| ancestor_at(&uri, levels))
            .map_or_else(QString::default, |parent| QString::from(parent.as_str()))
    }
    pub fn parent_location(&self, uri: &QString) -> QString {
        navigation_uri(&uri.to_string())
            .ok()
            .and_then(|uri| parent_of(&uri))
            .map_or_else(QString::default, |parent| QString::from(parent.as_str()))
    }
    pub fn folder_label(&self, uri: &QString) -> QString {
        navigation_uri(&uri.to_string())
            .map_or_else(|_| QString::default(), |uri| QString::from(&folder_label_for(&uri)))
    }
    pub fn home_child(&self, text: &QString) -> QString {
        Uri::parse(&self.home_location().to_string())
            .ok()
            .and_then(|home| child_from_home(home, &text.to_string()))
            .map_or_else(QString::default, |uri| QString::from(uri.as_str()))
    }
    pub fn go_up(self: Pin<&mut Self>) {
        let uri = self.rust().uri.as_ref().and_then(parent_of);
        if let Some(uri) = uri {
            self.start_listing(uri);
        }
    }
    /// Whether the row is a directory (REQ-SEL-015: the quick view says which it is).
    pub fn is_directory_row(&self, row: i32) -> bool {
        self.entry_at_row(row).is_some_and(|entry| entry.kind == EntryKind::Directory)
    }
    pub fn is_row_selected(&self, row: i32) -> bool {
        self.entry_at_row(row).is_some_and(|entry| self.rust().selection.contains(entry.id))
    }

    pub fn desktop_rows(&self, uris: &QString) -> QString {
        let Ok(paths) = serde_json::from_str::<Vec<String>>(&uris.to_string()) else {
            return QString::from("[]");
        };
        let Some(parent) = self.rust().uri.as_ref() else { return QString::from("[]") };
        let rows = super::support::desktop_row_indices(
            parent,
            &self.rust().entries,
            &self.rust().visible,
            &paths,
        );
        QString::from(&serde_json::json!(rows).to_string())
    }
    pub fn row_uri(&self, row: i32) -> QString {
        let uri = self
            .entry_at_row(row)
            .and_then(|entry| entry.resolve_uri(self.rust().uri.as_ref()?).ok());
        QString::from(&uri.map(|uri| uri.to_string()).unwrap_or_default())
    }
    /// Only visible indices cross the bridge. Preview never rewrites the selection.
    pub fn selected_preview_rows_json(&self) -> QString {
        let state = self.rust();
        let mut rows: Vec<_> =
            state.selection.ids().filter_map(|id| state.row_by_id.get(&id).copied()).collect();
        rows.sort_unstable();
        QString::from(&serde_json::json!(rows).to_string())
    }
    pub fn selected_uris_json(&self) -> QString {
        let Some(parent) = self.rust().uri.as_ref() else {
            return QString::from("[]");
        };
        let mut uris = Vec::new();
        let mut bytes = 0_usize;
        let mut rows: Vec<_> = self
            .rust()
            .selection
            .ids()
            .filter_map(|id| self.rust().row_by_id.get(&id).copied())
            .collect();
        if rows.len() > 10_000 {
            return QString::default();
        }
        rows.sort_unstable();
        for row in rows {
            let Some(entry) = self.entry_at_row(row) else {
                return QString::default();
            };
            let Ok(uri) = entry.resolve_uri(parent) else {
                return QString::default();
            };
            bytes += uri.as_str().len() + 4;
            if uris.len() >= 10_000 || bytes > 4 * 1024 * 1024 {
                return QString::default();
            }
            uris.push(uri.to_string());
        }
        QString::from(&serde_json::to_string(&uris).unwrap_or_default())
    }
    pub fn selected_sources_json(&self) -> QString {
        let Some(parent) = self.rust().uri.as_ref() else {
            return QString::from("[]");
        };
        let mut rows: Vec<_> = self
            .rust()
            .selection
            .ids()
            .filter_map(|id| self.rust().row_by_id.get(&id).copied())
            .collect();
        if rows.len() > 10_000 {
            return QString::default();
        }
        rows.sort_unstable();
        let mut sources = Vec::with_capacity(rows.len());
        let mut bytes = 0usize;
        for row in rows {
            let Some(entry) = self.entry_at_row(row) else {
                return QString::default();
            };
            let Ok(uri) = entry.resolve_uri(parent) else {
                return QString::default();
            };
            bytes += uri.as_str().len();
            if bytes > crate::copy_sources::MAX_BYTES {
                return QString::default();
            }
            sources.push(crate::copy_sources::Source { uri, expected: entry.local_identity });
        }
        QString::from(&crate::copy_sources::encode(&sources).unwrap_or_default())
    }
    /// Display labels from the exact captured sources, including mixed-parent Tree selections.
    /// No filesystem access or live selection lookup is needed.
    pub fn source_names_json(&self, sources_json: &QString) -> QString {
        QString::from(&source_names_snapshot(&sources_json.to_string()).unwrap_or_default())
    }
    /// The same snapshot shape as `selected_sources_json`, for an explicit list of rows.
    ///
    /// The rubber band decides its hits itself and then needs them in the form
    /// `selectSources` accepts; passing plain URIs made `decode` reject the snapshot and the
    /// model answered `-1` without selecting anything.
    pub fn sources_snapshot_for_rows(&self, rows_json: &QString) -> QString {
        let Some(parent) = self.rust().uri.as_ref() else {
            return QString::from("[]");
        };
        let Ok(rows) = serde_json::from_str::<Vec<i32>>(&rows_json.to_string()) else {
            return QString::default();
        };
        let mut sources = Vec::with_capacity(rows.len());
        let mut bytes = 0usize;
        for row in rows {
            let Some(entry) = self.entry_at_row(row) else {
                return QString::default();
            };
            let Ok(uri) = entry.resolve_uri(parent) else {
                return QString::default();
            };
            bytes += uri.as_str().len();
            if bytes > crate::copy_sources::MAX_BYTES {
                return QString::default();
            }
            sources.push(crate::copy_sources::Source { uri, expected: entry.local_identity });
        }
        QString::from(&crate::copy_sources::encode(&sources).unwrap_or_default())
    }
}

impl qobject::FolderModel {
    pub fn checkpoint_journal(self: Pin<&mut Self>, cycle: i32) {
        let Some(runtime) = crate::runtime_handle() else {
            self.journal_checkpointed(false, cycle, false);
            return;
        };
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let success = match crate::operations::active_engine() {
                Some(engine) => engine.checkpoint().await.is_ok(),
                None => true, // No open journal in this process.
            };
            let timeout = std::time::Duration::from_millis(1800);
            let (index, previews) = tokio::join!(
                crate::index_search::drained(timeout),
                crate::preview::drained(timeout)
            );
            crate::delivery(qt.queue(move |model| {
                crate::require_gui_thread();
                model.journal_checkpointed(success, cycle, index && previews);
            }));
        });
    }

    pub fn refresh_volume_space(mut self: Pin<&mut Self>) {
        let context = self.as_mut().rust_mut().begin_volume_probe();
        let token = context.cancellation.clone();
        let Some(uri) = self.rust().uri.clone() else {
            self.as_mut().set_volume_free_bytes(QString::default());
            return;
        };
        if provider_read_only(uri.scheme())
            || self.rust().listing_failure == QString::from("disconnected")
        {
            self.as_mut().set_volume_read_only(true);
            self.set_volume_free_bytes(QString::default());
            return;
        }
        let Some(runtime) = crate::runtime_handle() else {
            self.as_mut().set_volume_free_bytes(QString::default());
            return;
        };
        let epoch = hics_fm_vfs::view_cache::generation();
        let generation = self.rust().generation;
        self.as_mut().set_volume_free_bytes(QString::default());
        // Clearing the label can synchronously navigate or start a newer probe.
        if token.is_cancelled() {
            return;
        }
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let Ok(space) = read_volume_space(&uri, context).await else {
                // ENOENT/statfs failures convey nothing about write access. Keep
                // the last confirmed state for this directory, including RO.
                return;
            };
            if token.is_cancelled() {
                return;
            }
            let free = space.available_bytes.to_string();
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                let current = |state: &FolderModelRust| {
                    state.volume_probe_current(
                        &token,
                        &uri,
                        (generation, epoch),
                        hics_fm_vfs::view_cache::generation(),
                    )
                };
                if current(model.rust()) {
                    model.as_mut().set_volume_read_only(space.read_only);
                    let value = QString::from(&free);
                    if current(model.rust()) && model.volume_free_bytes() != &value {
                        model.as_mut().set_volume_free_bytes(value);
                    }
                }
            }));
        });
    }
}

// The shared read-only flag gates the whole local mutation surface. A provider
// with only a subset must not inherit unsupported actions via the volume probe.
fn provider_read_only(scheme: hics_fm_core::UriScheme) -> bool {
    use hics_fm_core::UriScheme;
    use hics_fm_vfs::{Capability as C, capability::Provider};
    let capabilities = match scheme {
        UriScheme::File => Provider::capabilities(&LocalBackend),
        UriScheme::Archive => {
            Provider::capabilities(&hics_fm_backend_archive::ArchiveBackend::default())
        },
        UriScheme::Search => Provider::capabilities(&hics_fm_search::SearchBackend::default()),
        _ => return true,
    };
    [C::Create, C::Mkdir, C::Copy, C::RenameNoReplace, C::Trash, C::Unlink, C::RemoveEmpty]
        .iter()
        .any(|action| !capabilities.contains(action))
}

pub(super) fn initial_read_only(previous: Option<&Uri>, next: &Uri, read_only: bool) -> bool {
    provider_read_only(next.scheme()) || (previous == Some(next) && read_only)
}

impl FolderModelRust {
    fn begin_volume_probe(&mut self) -> OpContext {
        let mut context = OpContext::new(DirGeneration(self.generation));
        let owner = if self.refreshing { &self.refresh_cancellation } else { &self.cancellation };
        context.cancellation = owner.child_token();
        // Replacement revokes the old reader and its queued reply, never the listing.
        self.volume_probe = Some(context.cancellation.clone().drop_guard());
        context
    }

    fn volume_probe_current(
        &self,
        token: &CancellationToken,
        uri: &Uri,
        requested: (u64, u64),
        epoch: u64,
    ) -> bool {
        // refreshingChanged can start a probe between generation and URI assignment.
        !token.is_cancelled()
            && requested == (self.generation, epoch)
            && self.uri.as_ref() == Some(uri)
            && self.listing_failure != QString::from("disconnected")
    }
}

async fn read_volume_space(
    uri: &Uri,
    context: OpContext,
) -> Result<hics_fm_vfs::FilesystemSpace, VfsError> {
    hics_fm_vfs::view_cache::display_space(uri, LocalBackend.filesystem_space(uri, context)).await
}

fn navigation_uri(text: &str) -> Result<Uri, hics_fm_core::UriError> {
    if text.starts_with("archive://") {
        hics_fm_backend_archive::Address::parse(text, 2)
            .map_err(|_| hics_fm_core::UriError::Invalid)?;
        return Uri::parse(text);
    }
    if text.starts_with("search://") {
        return Uri::parse(text);
    }
    canonical_location_uri(text)
}

pub(super) fn parent_of(uri: &Uri) -> Option<Uri> {
    if uri.is_search() {
        return None;
    }
    if uri.is_archive() {
        use hics_fm_backend_archive::{Address, MAX_ARCHIVE_CHAIN_DEPTH};
        return Address::parse(uri.as_str(), MAX_ARCHIVE_CHAIN_DEPTH)
            .ok()?
            .navigation_parent()
            .ok();
    }
    ancestor_at(uri, 1)
}
pub(super) fn folder_label_for(uri: &Uri) -> String {
    let bytes = uri.path_bytes();
    let path = Path::new(std::ffi::OsStr::from_bytes(&bytes));
    path.file_name()
        .and_then(|name| hics_fm_core::EntryName::new(name.as_bytes().to_vec()).ok())
        .map_or_else(|| location_text(uri).to_owned(), |name| name.display_one_line().into_owned())
}
pub(super) fn child_from_home(home: Uri, text: &str) -> Option<Uri> {
    if text == "~" {
        return Some(home);
    }
    text.strip_prefix("~/")?
        .split('/')
        .filter(|part| !part.is_empty())
        .try_fold(home, |uri, part| uri.join(part.as_bytes()).ok())
}

// Keep only labels in the model. Building a full URI for every prefix would
// duplicate a quadratic amount of data for a deeply nested path.
pub(super) fn crumb_labels_for(uri: &Uri) -> Vec<String> {
    let bytes = uri.path_bytes();
    Path::new(std::ffi::OsStr::from_bytes(&bytes))
        .components()
        .rev()
        .map(|part| {
            let raw = part.as_os_str().as_bytes();
            hics_fm_core::EntryName::new(raw.to_vec()).map_or_else(
                |_| String::from_utf8_lossy(raw).into_owned(),
                |name| name.display_one_line().into_owned(),
            )
        })
        .collect()
}
pub(super) fn ancestor_at(uri: &Uri, levels: i32) -> Option<Uri> {
    if uri.is_search() {
        return None;
    }
    if uri.is_archive() {
        if levels < 0 {
            return None;
        }
        let mut current = uri.clone();
        for _ in 0..levels {
            current = parent_of(&current)?;
        }
        return Some(current);
    }
    let path = Path::new(std::ffi::OsStr::from_bytes(uri.local_bytes()));
    let ancestor = path.ancestors().nth(usize::try_from(levels).ok()?)?;
    Uri::from_absolute_bytes(ancestor.as_os_str().as_bytes()).ok()
}
// Restore only. Ordinary navigation must never silently open a different
// directory. Do not mask access, transport or I/O errors by climbing higher.
fn restored_directory(original: &Uri) -> Uri {
    let Some(path) = local_path_of(original) else { return original.clone() };
    for candidate in path.ancestors() {
        match std::fs::metadata(candidate) {
            Ok(meta) if meta.is_dir() => {
                return Uri::from_absolute_bytes(candidate.as_os_str().as_bytes())
                    .unwrap_or_else(|_| original.clone());
            },
            Ok(_) => {},
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                ) => {},
            Err(_) => return original.clone(),
        }
    }
    original.clone()
}

fn valid_drop_effect(raw: &str, gnome: &str, kde: &str, cut: bool) -> bool {
    use hics_fm_core::{ClipboardEffect, FileClipboardOffer, parse_file_clipboard};
    if gnome.is_empty() && kde.is_empty() {
        return !cut;
    }
    parse_file_clipboard(FileClipboardOffer {
        uri_list: Some(raw.as_bytes()),
        gnome: (!gnome.is_empty()).then_some(gnome.as_bytes()),
        kde_cut: (!kde.is_empty()).then_some(kde.as_bytes()),
        text: None,
    })
    .is_ok_and(|offer| (offer.effect == ClipboardEffect::Cut) == cut)
}

#[cfg(test)]
#[path = "volume_probe_tests.rs"]
mod volume_probe_tests;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn volume_access_follows_declared_provider_operations() {
        use hics_fm_core::UriScheme;
        assert!(!provider_read_only(UriScheme::File), "local mutation support lost");
        for scheme in [UriScheme::Archive, UriScheme::Search] {
            assert!(provider_read_only(scheme), "{scheme:?} must block namespace writes");
        }
    }

    #[test]
    fn reload_keeps_confirmed_read_only_without_leaking_to_another_folder()
    -> Result<(), Box<dyn std::error::Error>> {
        let local = Uri::parse("file:///local")?;
        let other = Uri::parse("file:///other")?;
        assert!(initial_read_only(Some(&local), &local, true), "reload dropped confirmed RO");
        assert!(!initial_read_only(Some(&local), &other, true), "stale restriction leaked");
        assert!(!initial_read_only(None, &local, false), "new local folder locked");
        Ok(())
    }

    #[test]
    fn late_volume_reply_cannot_reenable_mutations() -> Result<(), Box<dyn std::error::Error>> {
        let uri = Uri::parse("file:///original")?;
        let mut model = FolderModelRust::default();
        let old = model.begin_volume_probe();
        model.uri = Some(uri.clone());
        let fresh = model.begin_volume_probe();
        let request = (model.generation, 1);
        let token = &fresh.cancellation;
        assert!(!model.volume_probe_current(token, &uri, request, 2), "stale mount reply");
        assert!(model.volume_probe_current(token, &uri, request, 1), "latest request rejected");
        assert!(
            !model.volume_probe_current(&old.cancellation, &uri, request, 1),
            "newer probe ignored"
        );
        model.listing_failure = QString::from("disconnected");
        assert!(!model.volume_probe_current(token, &uri, request, 1), "unmount ignored");
        model.listing_failure = QString::default();
        model.generation += 1;
        assert!(!model.volume_probe_current(token, &uri, request, 1), "folder changed");
        model.cancellation.cancel();
        assert!(token.is_cancelled(), "navigation left the space probe alive");
        Ok(())
    }

    #[test]
    fn reusable_locations_preserve_raw_bytes_and_escape_controls()
    -> Result<(), Box<dyn std::error::Error>> {
        for path in [b"/folder-\xff\n".as_slice(), b"/line\nbreak", b"/tab\tname"] {
            let uri = Uri::from_absolute_bytes(path)?;
            assert_eq!(
                location_text(&uri),
                uri.as_str(),
                "a path with control bytes must fall back to the URI form"
            );
            assert_eq!(
                Uri::parse(location_text(&uri))?.local_bytes(),
                path,
                "the shown location must parse back to the exact path bytes"
            );
            assert!(
                !location_text(&uri).chars().any(char::is_control),
                "the address bar must never contain a raw control character: {:?}",
                location_text(&uri)
            );
        }
        let normal = Uri::from_absolute_bytes("/Новая папка/100%".as_bytes())?;
        assert_eq!(
            location_text(&normal),
            "/Новая папка/100%",
            "a printable path is shown as itself, not percent-encoded"
        );
        Ok(())
    }

    #[test]
    fn parent_and_label_preserve_raw_names_without_decoding_as_utf8()
    -> Result<(), Box<dyn std::error::Error>> {
        let uri = canonical_location_uri("file:///a%FF/100%25%20b/")?;
        let parent = navigation::parent_of(&uri).ok_or("missing parent")?;
        assert_eq!(parent.as_str(), "file:///a%FF");
        assert_eq!(navigation::folder_label_for(&uri), "100% b");
        assert_eq!(
            navigation::folder_label_for(&parent),
            hics_fm_core::EntryName::new(b"a\xff".to_vec())?.display_one_line()
        );
        let root = navigation::parent_of(&parent).ok_or("missing root")?;
        assert_eq!(navigation::parent_of(&root), None);
        assert_eq!(navigation::folder_label_for(&root), "/");
        assert_eq!(
            navigation::child_from_home(parent.clone(), "~/x //%2F")
                .ok_or("lost literal name")?
                .as_str(),
            "file:///a%FF/x%20/%252F"
        );
        for bad in ["~/..", "~/a/./b", "/tmp", "~user", "~/a\0"] {
            assert_eq!(
                navigation::child_from_home(parent.clone(), bad),
                None,
                "invalid Home shortcut {bad:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn crumbs_keep_duplicate_names_and_literal_percent_segments_distinct()
    -> Result<(), Box<dyn std::error::Error>> {
        let uri = canonical_location_uri("file:///a%FF/x/x/%252F/")?;
        let labels = navigation::crumb_labels_for(&uri);
        assert_eq!(&labels[..3], ["%2F", "x", "x"]);
        assert_eq!(labels.len(), 5);
        for (levels, expected) in
            [(1, "file:///a%FF/x/x"), (2, "file:///a%FF/x"), (3, "file:///a%FF"), (4, "file:///")]
        {
            let parent = navigation::ancestor_at(&uri, levels).ok_or("lost ancestor")?;
            assert_eq!(parent.as_str(), expected, "parent {levels} for {uri:?}");
        }
        for levels in [-1, 5, i32::MAX] {
            assert_eq!(
                navigation::ancestor_at(&uri, levels),
                None,
                "invalid depth {levels} for {uri:?}"
            );
        }
        Ok(())
    }
    mod drop {
        #[test]
        fn inconsistent_cut_must_never_move_another_uri() {
            let raw = "file:///a\r\n";
            for (gnome, kde, cut) in [
                ("cut\nfile:///b", "", true),
                ("copy\nfile:///a", "1", true),
                ("", "1", false),
                ("", "0", true),
                ("", "invalid", false),
            ] {
                assert!(
                    !super::super::valid_drop_effect(raw, gnome, kde, cut),
                    "ambiguous drop admitted: {gnome}/{kde}"
                );
            }
            assert!(
                super::super::valid_drop_effect(raw, "cut\nfile:///a", "1", true),
                "consistent cut refused"
            );
        }
    }
}
