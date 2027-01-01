//! ordering module for model.
use super::*;

struct Projection {
    kept: Vec<usize>,
    candidate_count: usize,
    by_id: BTreeMap<EntryId, i32>,
    inserted: Vec<qobject::RowInsertion>,
    removed: Vec<i32>,
    order: Vec<u64>,
}

struct ProjectionJob {
    collapsed: Vec<String>,
    previous: Vec<usize>,
    mimes: Arc<crate::row::MimeRows>,
    entries: Arc<Vec<DirEntry>>,
    filter: hics_fm_core::DirFilter,
    hidden: bool,
    uri: Option<Uri>,
    sort: EntrySort,
}
type ProjectionResult = Result<Projection, hics_fm_core::FilterError>;
type FilteredIndices = Result<(Vec<usize>, usize), hics_fm_core::FilterError>;
impl ProjectionJob {
    fn launch(
        self,
        cancel: CancellationToken,
    ) -> tokio::task::JoinHandle<Option<ProjectionResult>> {
        tokio::task::spawn_blocking(move || self.compute(&cancel))
    }
    fn compute(mut self, cancel: &CancellationToken) -> Option<ProjectionResult> {
        let entries = &self.entries;
        if cancel.is_cancelled() {
            return None;
        }
        let (kept, candidate_count) = match filtered_indices(
            entries,
            self.uri.as_ref(),
            self.hidden,
            self.sort,
            &self.collapsed,
            &mut self.filter,
            cancel,
        )? {
            Ok(value) => value,
            Err(error) => return Some(Err(error)),
        };
        let mut present = vec![false; entries.len()];
        for (position, &i) in self.previous.iter().enumerate() {
            if position % 1024 == 0 && cancel.is_cancelled() {
                return None;
            }
            let Some(slot) = present.get_mut(i) else {
                return Some(Err(hics_fm_core::FilterError::NormalizationFailed));
            };
            *slot = true;
        }
        let mut inserted = Vec::new();
        let mut order = Vec::with_capacity(kept.len());
        let mut by_id = BTreeMap::new();
        for (i, &source) in kept.iter().enumerate() {
            if i % 1024 == 0 && cancel.is_cancelled() {
                return None;
            }
            let (Some(entry), Some(slot)) = (entries.get(source), present.get_mut(source)) else {
                return Some(Err(hics_fm_core::FilterError::NormalizationFailed));
            };
            let Ok(row) = i32::try_from(i) else {
                return Some(Err(hics_fm_core::FilterError::NormalizationFailed));
            };
            by_id.insert(entry.id, row);
            order.push(entry.id.0);
            if !*slot {
                let Some(entry) =
                    self.uri.as_ref().and_then(|uri| make_row(uri, entry, &self.mimes).ok())
                else {
                    return Some(Err(hics_fm_core::FilterError::NormalizationFailed));
                };
                inserted.push(qobject::RowInsertion { row, entry });
            }
            *slot = false;
        }
        let removed = project_rows(&self.previous, cancel, |row, &index| {
            if present.get(index).copied().unwrap_or(false) {
                i32::try_from(row).ok()
            } else {
                None
            }
        })?;
        Some(Ok(Projection { kept, candidate_count, inserted, removed, order, by_id }))
    }
}

impl qobject::FolderModel {
    pub fn highlighted_name(&self, name: &QString) -> QString {
        let Some(patterns) = &self.rust().highlights else { return QString::default() };
        let text = name.to_string();
        let ranges = patterns.ranges(&text);
        if ranges.is_empty() {
            return QString::default();
        }
        let escape = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let mut out = String::new();
        let mut start = 0;
        for range in ranges {
            let (Some(before), Some(hit)) = (text.get(start..range.start), text.get(range.clone()))
            else {
                return QString::default();
            };
            out.push_str(&escape(before));
            out.push_str("<u><b>");
            out.push_str(&escape(hit));
            out.push_str("</b></u>");
            start = range.end;
        }
        let Some(tail) = text.get(start..) else { return QString::default() };
        out.push_str(&escape(tail));
        QString::from(&out)
    }
    pub fn cancel_sort(mut self: Pin<&mut Self>) {
        self.rust().sort_cancellation.cancel();
        self.as_mut().set_sorting(false);
    }
    pub fn toggle_sort(self: Pin<&mut Self>) {
        let field = self.rust().sort_field;
        let descending = !self.rust().sort_descending;
        self.sort_by(field, descending);
    }
    /// One projection and one persistence update. MIME is the outer key,
    /// followed by newest first and the existing ascending natural name key.
    pub fn sort_type_date_name(self: Pin<&mut Self>) {
        let state = self.rust();
        let group =
            if (state.group_field, state.sort_field, state.sort_descending, state.secondary_sort)
                == (9, 2, true, 1)
            {
                0
            } else {
                9
            };
        let mixed = state.mix_directories;
        self.request_sort(2, true, mixed, 1, group);
    }

    pub fn sort_by(self: Pin<&mut Self>, field: i32, descending: bool) {
        let mixed = self.rust().mix_directories;
        let group = self.rust().group_field;
        self.request_sort(field, descending, mixed, 0, group);
    }
    pub fn add_sort_key(self: Pin<&mut Self>, field: i32) {
        if decode_sort_field(field).is_none() {
            return;
        }
        let state = self.rust();
        let secondary = if field == state.sort_field {
            0
        } else if state.secondary_sort == field + 1 {
            -(field + 1)
        } else {
            field + 1
        };
        let args = (state.sort_field, state.sort_descending, state.mix_directories);
        let group = self.rust().group_field;
        self.request_sort(args.0, args.1, args.2, secondary, group);
    }
    pub fn set_folders_first(self: Pin<&mut Self>, enabled: bool) {
        let field = self.rust().sort_field;
        let descending = self.rust().sort_descending;
        let secondary = self.rust().secondary_sort;
        let group = self.rust().group_field;
        self.request_sort(field, descending, !enabled, secondary, group);
    }
    pub fn group_by(self: Pin<&mut Self>, group: i32) {
        if !(0..=9).contains(&group) {
            return;
        }
        let s = self.rust();
        let args = (s.sort_field, s.sort_descending, s.mix_directories, s.secondary_sort);
        self.request_sort(args.0, args.1, args.2, args.3, group);
    }
    pub(super) fn request_sort(
        mut self: Pin<&mut Self>,
        field: i32,
        descending: bool,
        mixed: bool,
        secondary: i32,
        group: i32,
    ) {
        self.as_mut().clear_type_ahead();
        let Some(sort_field) = decode_sort_field(field) else {
            return;
        };
        if self.rust().busy
            || self.rust().sorting
            || self.rust().projecting
            || self.rust().refreshing
        {
            return;
        }
        let Some(runtime) = crate::runtime_handle() else {
            self.set_error(message(codes::RUNTIME_UNAVAILABLE, &[]));
            return;
        };
        let uri = self.rust().uri.clone();
        let entries = Arc::clone(&self.rust().entries);
        let mut visible = self.rust().visible.clone();
        let mimes = self.rust().mime_rows.clone();
        let generation = self.rust().generation;
        self.rust().sort_cancellation.cancel();
        let cancellation = CancellationToken::new();
        self.as_mut().rust_mut().sort_cancellation = cancellation.clone();
        self.as_mut().set_sorting(true);
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let mut context = OpContext::new(DirGeneration(generation));
            context.cancellation = cancellation.clone();
            context.deadline = Some(std::time::Instant::now() + std::time::Duration::from_secs(30));
            let extra = secondary_key(secondary);
            let enriched = crate::worker::recover_worker("sort", async {
                let entries =
                    enrich_sort_metadata(entries, uri.clone(), sort_field, context.child()).await?;
                let entries = if matches!(group, 8 | 9) {
                    let root = uri.clone().ok_or(VfsError::Cancelled)?;
                    let ctx = context.child();
                    let mounted =
                        group == 8 && hics_fm_vfs::mounts::listing_mount(&root).await.is_some();
                    tokio::task::spawn_blocking(move || {
                        let mut rows = entries;
                        crate::row::prepare_groups(
                            group,
                            &root,
                            Arc::make_mut(&mut rows).as_mut_slice(),
                            &ctx,
                            mounted,
                            |entry| {
                                crate::row::cached_mime(&root, entry, &mimes)
                                    .map(std::borrow::Cow::Owned)
                            },
                        )?;
                        Ok::<_, VfsError>(rows)
                    })
                    .await
                    .map_err(|e| VfsError::InvalidInput(e.to_string()))??
                } else {
                    entries
                };
                match extra {
                    Some((key, _)) => enrich_sort_metadata(entries, uri, key, context).await,
                    None => Ok(entries),
                }
            })
            .await
            .unwrap_or_else(|()| Err(VfsError::Worker("sort".into())));
            if cancellation.is_cancelled() {
                return;
            }
            let entries = match enriched {
                Ok(entries) => entries,
                Err(error) => {
                    crate::delivery(qt.queue(move |mut model| {
                        crate::require_gui_thread();
                        if !cancellation.is_cancelled() && model.rust().generation == generation {
                            model.as_mut().set_error(crate::model::message(
                                "action_sort",
                                &[&error.to_string()],
                            ));
                            model.as_mut().set_sorting(false);
                        }
                    }));
                    return;
                },
            };
            let published_entries = Arc::clone(&entries);
            let worker_token = cancellation.clone();
            let result = tokio::task::spawn_blocking(move || {
                if worker_token.is_cancelled() {
                    return None;
                }
                sort_until(
                    &entries,
                    &mut visible,
                    EntrySort {
                        group,
                        secondary: extra,
                        field: sort_field,
                        descending,
                        directories_first: !mixed,
                    },
                    || worker_token.is_cancelled(),
                )?;
                let mut identities = Vec::with_capacity(visible.len());
                let mut by_id = BTreeMap::new();
                for (row, source) in visible.iter().enumerate() {
                    if row % 1024 == 0 && worker_token.is_cancelled() {
                        return None;
                    }
                    let id = entries.get(*source)?.id;
                    let Ok(index) = i32::try_from(row) else {
                        return None;
                    };
                    by_id.insert(id, index);
                    identities.push(id.0);
                }
                Some((visible, by_id, identities))
            })
            .await;
            if cancellation.is_cancelled() {
                return;
            }
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if cancellation.is_cancelled() || model.rust().generation != generation {
                    return;
                }
                match result {
                    Ok(Some((visible, by_id, identities))) => {
                        model.as_mut().sort_about_to_apply();
                        if cancellation.is_cancelled() || model.rust().generation != generation {
                            return;
                        }
                        let old_map =
                            std::mem::replace(&mut model.as_mut().rust_mut().row_by_id, by_id);
                        let old_visible =
                            std::mem::replace(&mut model.as_mut().rust_mut().visible, visible);
                        model.as_mut().rust_mut().projecting = true;
                        let applied = model.as_mut().reorder_rows(&identities);
                        model.as_mut().rust_mut().projecting = false;
                        if applied {
                            model.as_mut().rust_mut().entries = published_entries;
                            model.as_mut().publish_total_count();
                            model.as_mut().set_mix_directories(mixed);
                            model.as_mut().set_error(QString::default());
                            let reset_folds = !model.rust().collapsed_groups.is_empty()
                                && (model.rust().group_field != group
                                    || (group == 1 && model.rust().sort_field != field));
                            model.as_mut().set_sort_field(field);

                            model.as_mut().set_group_field(group);
                            model.as_mut().set_secondary_sort(secondary);
                            model.as_mut().set_sort_descending(descending);
                            if reset_folds {
                                model.as_mut().set_folds(Vec::new());
                                model.as_mut().apply_filter();
                            }
                            // The new sort is now this folder's view state (REQ-VIEW-001).
                            model.as_mut().remember_view();
                            model.as_mut().sort_applied();
                        } else {
                            model.as_mut().rust_mut().row_by_id = old_map;
                            model.as_mut().rust_mut().visible = old_visible;
                            model.as_mut().set_error(internal_state("sort_projection"));
                        }
                    },
                    Err(_) => model.as_mut().set_error(message("vfs.worker", &[])),
                    Ok(None) => model.as_mut().set_error(internal_state("sort_projection")),
                }
                model.as_mut().set_sorting(false);
                let pending = model.as_mut().rust_mut().pending_navigation.take();
                if let Some((uri, projection)) = pending {
                    model.resume_listing(uri, projection);
                }
            }));
        });
    }
    pub(super) fn entry_at_row(&self, row: i32) -> Option<&DirEntry> {
        if self.rust().projecting {
            return None;
        }
        let source = self.rust().visible.get(usize::try_from(row).ok()?)?;
        self.rust().entries.get(*source)
    }
    /// Set the filter needle and re-evaluate the visible projection.
    ///
    /// Spec §09: the filter works on the entries already loaded and never touches the
    /// disk. The source order is kept, so the current sort survives (REQ-SEARCH-009).
    pub fn set_filter(mut self: Pin<&mut Self>, needle: &QString, mode: i32, case_sensitive: bool) {
        let text = needle.to_string();
        let mode = match mode {
            1 => hics_fm_core::MatchMode::Glob,
            2 => hics_fm_core::MatchMode::Regex,
            3 => hics_fm_core::MatchMode::Fuzzy,
            _ => hics_fm_core::MatchMode::Plain,
        };
        // Re-applying an unchanged draft is not a new projection. A redundant
        // reset would discard the viewport's scroll even though no rows changed.
        if self.rust().filter.needle() == text
            && self.rust().filter.mode() == mode
            && self.rust().filter_case_sensitive == case_sensitive
        {
            return;
        }
        self.as_mut().rust_mut().filter.set_mode(mode);
        self.as_mut().rust_mut().filter_case_sensitive = case_sensitive;
        self.as_mut().rust_mut().filter.set_case_sensitive(case_sensitive);
        self.as_mut().rust_mut().filter.set_needle(&text);
        // User filter edits still have a coherent old entries/visible pair here.
        // Internal refresh/toggle-hidden rebuilds have their own cursor lifecycle.
        self.as_mut().filter_about_to_apply();
        self.as_mut().apply_filter();
    }

    /// Publish the span of a filter error, converted from the parser's byte offsets into
    /// the units a QML string uses.
    ///
    /// The text the user typed is passed through the same preparation the filter applies
    /// to the needle, because the error's span indexes that prepared text. QML strings
    /// count UTF-16 code units, so a non-ASCII needle would shift the highlight if the
    /// byte offsets were taken as they are (REQ-SEARCH-002).
    pub(super) fn set_filter_error_span(
        mut self: Pin<&mut Self>,
        span: Option<hics_fm_core::Span>,
    ) {
        let Some(span) = span else {
            // A normalization failure has no reliable position in the editor.
            self.as_mut().set_filter_error_start(-1);
            self.as_mut().set_filter_error_length(0);
            return;
        };
        let needle = if self.rust().filter.mode() == hics_fm_core::MatchMode::Regex {
            self.rust().filter.needle().to_owned()
        } else {
            match hics_fm_unicode::prepare(self.rust().filter.needle()) {
                Ok(text) => text.original,
                Err(_) => self.rust().filter.needle().to_owned(),
            }
        };
        // A range that does not land on character boundaries is a programming error, not
        // a user-facing one; it reports -1 rather than truncating a character.
        let (start, length) = match needle.get(span.clone()) {
            None => (-1_i64, 0_i64),
            Some(text) => {
                let before = needle.get(..span.start);
                (
                    before.map_or(0_i64, |text| text.encode_utf16().count() as i64),
                    text.encode_utf16().count() as i64,
                )
            },
        };
        let start = i32::try_from(start).unwrap_or(-1);
        let length = i32::try_from(length).unwrap_or(0);
        self.as_mut().set_filter_error_start(start);
        self.as_mut().set_filter_error_length(length);
    }

    /// Clear the filter and show every entry again.
    pub fn clear_filter(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().filter.clear();
        self.as_mut().filter_about_to_apply();
        self.as_mut().apply_filter();
    }
    /// Rebuild the visible projection with the current filter applied.
    ///
    /// A pattern that cannot be applied leaves the previous projection in place and
    /// reports the reason, rather than emptying the list (REQ-SEARCH-011).
    pub(crate) fn apply_filter(mut self: Pin<&mut Self>) {
        self.rust().filter_cancel.cancel();
        let cancel = CancellationToken::new();
        self.as_mut().rust_mut().filter_cancel = cancel.clone();
        let state = self.rust();
        let mut filter = hics_fm_core::DirFilter::new();
        filter.set_mode(state.filter.mode());
        filter.set_case_sensitive(state.filter_case_sensitive);
        filter.set_needle(state.filter.needle());
        let job = ProjectionJob {
            collapsed: state.collapsed_groups.clone(),
            entries: state.entries.clone(),
            previous: state.visible.clone(),
            mimes: state.mime_rows.clone(),
            uri: state.uri.clone(),
            filter,
            hidden: state.show_hidden,
            sort: EntrySort {
                group: state.group_field,
                secondary: secondary_key(state.secondary_sort),
                field: decode_sort_field(state.sort_field).unwrap_or_default(),
                descending: state.sort_descending,
                directories_first: !state.mix_directories,
            },
        };
        if state.entries.len() <= 4096 {
            if let Some(result) = job.compute(&cancel) {
                self.finish_projection(result)
            }
            return;
        }
        let Some(runtime) = crate::runtime_handle() else {
            self.set_error(message(codes::RUNTIME_UNAVAILABLE, &[]));
            return;
        };
        let qt = self.qt_thread();
        let snapshot = Arc::downgrade(&state.entries);
        let sorting = (
            state.group_field,
            state.sort_field,
            state.secondary_sort,
            state.sort_descending,
            state.mix_directories,
        );
        runtime.spawn(async move {
            let worker = cancel.clone();
            let result = job.launch(worker).await;
            if cancel.is_cancelled() {
                return;
            }
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if cancel.is_cancelled() {
                    return;
                }
                let state = model.rust();
                if !snapshot.ptr_eq(&Arc::downgrade(&state.entries))
                    || sorting
                        != (
                            state.group_field,
                            state.sort_field,
                            state.secondary_sort,
                            state.sort_descending,
                            state.mix_directories,
                        )
                {
                    model.as_mut().apply_filter();
                    return;
                }
                match result {
                    Ok(Some(value)) => model.as_mut().finish_projection(value),
                    Ok(None) => {},
                    Err(_) => model.set_error(internal_state("filter_worker")),
                }
            }));
        });
    }
    fn finish_projection(mut self: Pin<&mut Self>, result: ProjectionResult) {
        let previous = std::mem::take(&mut self.as_mut().rust_mut().visible);
        match result {
            Ok(Projection { kept, candidate_count, by_id, inserted, removed, order }) => {
                // Republish the projection: rows, the id→row map and the count all follow
                // the filtered list, so selection and keyboard navigation stay consistent.
                let Some(uri) = self.rust().uri.clone() else {
                    self.as_mut().rust_mut().visible = previous;
                    return;
                };
                let old_map = std::mem::replace(&mut self.as_mut().rust_mut().row_by_id, by_id);
                self.as_mut().rust_mut().visible = kept;
                self.as_mut().rust_mut().projecting = true;
                let applied = self.as_mut().patch_rows(&removed, &inserted);
                let ordered = applied && self.as_mut().reorder_rows(&order);
                self.as_mut().rust_mut().projecting = false;
                if !applied {
                    self.as_mut().rust_mut().visible = previous;
                    self.as_mut().rust_mut().row_by_id = old_map;
                    self.set_error(internal_state("filter_patch"));
                    return;
                }
                if !ordered {
                    self.as_mut().start_listing(uri);
                    self.set_error(internal_state("filter_order"));
                    return;
                }
                let state = self.rust();
                let published = (!state.filter.needle().is_empty()).then(|| {
                    (
                        state.filter.needle().to_owned(),
                        state.filter.mode(),
                        state.filter_case_sensitive,
                    )
                });
                self.as_mut().rust_mut().published_filter = Arc::new(published);
                self.as_mut()
                    .set_filter_candidate_count(i32::try_from(candidate_count).unwrap_or(i32::MAX));
                self.as_mut().set_filter_error(QString::default());
                self.as_mut().set_filter_error_span(None);
                let highlights = self.rust().filter.highlights().ok();
                self.as_mut().rust_mut().highlights = highlights;
                // Filtering changes visibility, not existence: retain hidden identities.
                self.as_mut().publish_visible_selection();
                self.as_mut().publish_total_count();
            },
            Err(error) => {
                // Keep the previous result: an unusable pattern must not blank the list.
                self.as_mut().rust_mut().visible = previous;
                let (code, span) = match (&error, error.span()) {
                    (hics_fm_core::FilterError::QueryParse { code, .. }, Some((_, span))) => {
                        (code.key(), Some(span))
                    },
                    (hics_fm_core::FilterError::InvalidRegex, _) => {
                        ("filter_invalid_regex", regex_error_span(self.rust().filter.needle()))
                    },
                    (hics_fm_core::FilterError::InvalidGlob, _) => ("filter_invalid_glob", None),
                    _ => ("filter_normalization_failed", None),
                };
                // The range goes to QML so the bar can mark the offending text
                // (REQ-SEARCH-002); without it the message alone would say "not a number"
                // without saying which part of what the user typed is the number.
                self.as_mut().set_filter_error(message(code, &[]));
                self.as_mut().set_filter_error_span(span);
            },
        }
        self.as_mut().filter_state_changed();
    }

    pub(super) fn visible_order(&self) -> Vec<EntryId> {
        self.rust()
            .visible
            .iter()
            .filter_map(|source| self.rust().entries.get(*source))
            .map(|entry| entry.id)
            .collect()
    }
    pub fn toggle_hidden(mut self: Pin<&mut Self>, current: i32) -> i32 {
        if self.rust().projecting || self.rust().sorting || self.rust().refreshing {
            return current;
        }
        self.as_mut().clear_type_ahead();
        let next = !self.rust().show_hidden;
        let order = EntrySort {
            group: self.rust().group_field,
            field: decode_sort_field(self.rust().sort_field).unwrap_or_default(),
            ..EntrySort::default()
        };
        let identity = self.entry_at_row(current).map(|entry| entry.id);
        let mut visible: Vec<_> = self
            .rust()
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| next || !entry.hidden_in_view())
            .filter(|(_, entry)| !order.folded(entry, &self.rust().collapsed_groups))
            .map(|(source, _)| source)
            .collect();
        sort_indices(
            &self.rust().entries,
            &mut visible,
            EntrySort {
                group: self.rust().group_field,
                secondary: secondary_key(self.rust().secondary_sort),
                field: decode_sort_field(self.rust().sort_field).unwrap_or_default(),
                descending: self.rust().sort_descending,
                directories_first: !self.rust().mix_directories,
            },
        );
        let Some(uri) = self.rust().uri.as_ref() else {
            self.set_show_hidden(next);
            return current;
        };
        let by_id: Result<BTreeMap<_, _>, _> = visible
            .iter()
            .enumerate()
            .map(|(row, source)| {
                let entry = self
                    .rust()
                    .entries
                    .get(*source)
                    .ok_or_else(|| "invalid visible row".to_string())?;
                i32::try_from(row).map(|row| (entry.id, row)).map_err(|e| e.to_string())
            })
            .collect();
        let by_id = match by_id {
            Ok(map) => map,
            Err(error) => {
                self.set_error(crate::model::message("action_hidden", &[&error.to_string()]));
                return current;
            },
        };
        let count = match i32::try_from(visible.len()) {
            Ok(count) => count,
            Err(error) => {
                self.set_error(crate::model::message("action_hidden", &[&error.to_string()]));
                return current;
            },
        };
        let removed: Result<Vec<_>, _> = self
            .rust()
            .visible
            .iter()
            .enumerate()
            .filter(|(_, source)| {
                self.rust().entries.get(**source).is_none_or(|entry| !by_id.contains_key(&entry.id))
            })
            .map(|(row, _)| i32::try_from(row))
            .collect();
        let removed = match removed {
            Ok(rows) => rows,
            Err(error) => {
                self.set_error(crate::model::message("action_hidden", &[&error.to_string()]));
                return current;
            },
        };
        let inserted: Result<Vec<_>, _> = visible
            .iter()
            .filter_map(|source| {
                let entry = self.rust().entries.get(*source)?;
                if self.rust().row_by_id.contains_key(&entry.id) {
                    return None;
                }
                by_id.get(&entry.id).map(|row| {
                    make_row(uri, entry, &self.rust().mime_rows)
                        .map(|entry| qobject::RowInsertion { row: *row, entry })
                })
            })
            .collect();
        let inserted = match inserted {
            Ok(rows) => rows,
            Err(error) => {
                self.set_error(crate::model::message("action_hidden", &[&error.to_string()]));
                return current;
            },
        };
        let cursor = identity
            .and_then(|id| by_id.get(&id).copied())
            .unwrap_or_else(|| if count == 0 { -1 } else { current.max(0).min(count - 1) });
        let old_map = std::mem::replace(&mut self.as_mut().rust_mut().row_by_id, by_id);
        let old_visible = std::mem::replace(&mut self.as_mut().rust_mut().visible, visible);
        self.as_mut().rust_mut().projecting = true;
        let applied = self.as_mut().patch_rows(&removed, &inserted);
        self.as_mut().rust_mut().projecting = false;
        if !applied {
            self.as_mut().rust_mut().row_by_id = old_map;
            self.as_mut().rust_mut().visible = old_visible;
            self.as_mut().set_error(internal_state("visibility_projection_patch"));
            let pending = self.as_mut().rust_mut().pending_navigation.take();
            if let Some((uri, projection)) = pending {
                self.resume_listing(uri, projection);
                return -1;
            }
            return current;
        }
        self.as_mut().set_show_hidden(next);
        if !self.rust().filter.needle().is_empty() {
            self.as_mut().apply_filter();
        } else {
            self.as_mut().publish_visible_selection();
        }
        // Remember the change for this folder (REQ-VIEW-001); the disk write is debounced.
        self.as_mut().remember_view();
        let pending = self.as_mut().rust_mut().pending_navigation.take();
        if let Some((uri, projection)) = pending {
            self.resume_listing(uri, projection);
            return -1;
        }
        // An active filter may have changed the row order/count again.
        identity.and_then(|id| self.rust().row_by_id.get(&id).copied()).unwrap_or_else(|| {
            let count = i32::try_from(self.rust().visible.len()).unwrap_or(i32::MAX);
            if count == 0 { -1 } else { cursor.max(0).min(count - 1) }
        })
    }
    /// Apply the remembered view state for `uri`, or its nearest ancestor's (REQ-VIEW-002).
    ///
    /// Called before the first batch arrives so the listing is drawn in the right mode and
    /// sort from the start, rather than being re-sorted after it appears.
    pub(super) fn apply_remembered_view(mut self: Pin<&mut Self>, uri: &Uri) {
        let (path, important) = folder_state_key(uri);
        let key = hics_fm_core::FolderKey { path: &path, important };
        let state = self
            .rust()
            .tabs
            .incoming
            .clone()
            .unwrap_or_else(|| crate::view_store::store(|store| store.resolve(&key)));
        self.as_mut().set_sort_field(state.sort_field);
        self.as_mut().set_group_field(state.group_field);
        self.as_mut().set_folds(state.collapsed_groups);
        self.as_mut().set_secondary_sort(state.secondary_sort);
        self.as_mut().set_show_hidden(state.show_hidden);
        self.as_mut().set_sort_descending(state.sort_descending);
    }
}

pub(crate) fn secondary_key(code: i32) -> Option<(hics_fm_core::SortField, bool)> {
    decode_sort_field(code.checked_abs()? - 1).map(|field| (field, code < 0))
}
// Keep comparison transitive even when the owner cancels during a sort.
// Each run is sorted independently and only the private projection is mutated.
fn sort_until(
    entries: &[DirEntry],
    rows: &mut [usize],
    sort: EntrySort,
    mut cancelled: impl FnMut() -> bool,
) -> Option<()> {
    const RUN: usize = 2048;
    for chunk in rows.chunks_mut(RUN) {
        if cancelled() {
            return None;
        }
        sort_indices(entries, chunk, sort);
    }
    let mut width = RUN;
    let mut scratch = Vec::new();
    while width < rows.len() {
        for pair in rows.chunks_mut(width * 2) {
            if cancelled() {
                return None;
            }
            if pair.len() <= width {
                continue;
            }
            let (left, right) = pair.split_at(width);
            let compare = |a: &usize, b: &usize| {
                Some(crate::row::compare_entries(sort, entries.get(*a)?, entries.get(*b)?))
            };
            if !compare(left.last()?, right.first()?)?.is_gt() {
                continue;
            }
            scratch.clear();
            let (mut a, mut b) = (left.iter().peekable(), right.iter().peekable());
            while let (Some(x), Some(y)) = (a.peek(), b.peek()) {
                if scratch.len() % RUN == 0 && cancelled() {
                    return None;
                }
                scratch.push(if compare(x, y)?.is_gt() { *b.next()? } else { *a.next()? });
            }
            scratch.extend(a.copied());
            scratch.extend(b.copied());
            pair.copy_from_slice(&scratch);
        }
        width *= 2;
    }
    (!cancelled()).then_some(())
}

// Count input rows, including folded groups and unchanged rows that emit nothing.
fn project_rows<T, U>(
    rows: &[T],
    cancel: &CancellationToken,
    mut select: impl FnMut(usize, &T) -> Option<U>,
) -> Option<Vec<U>> {
    let mut result = Vec::new();
    for (row, value) in rows.iter().enumerate() {
        if row % 1024 == 0 && cancel.is_cancelled() {
            return None;
        }
        if let Some(item) = select(row, value) {
            result.push(item);
        }
    }
    (!cancel.is_cancelled()).then_some(result)
}

pub(super) fn filtered_indices(
    entries: &[DirEntry],
    uri: Option<&Uri>,
    hidden: bool,
    sort: EntrySort,
    collapsed: &[String],
    filter: &mut hics_fm_core::DirFilter,
    cancel: &CancellationToken,
) -> Option<FilteredIndices> {
    // This projection owns a disposable filter. Clearing it requires no display strings.
    if filter.needle().is_empty() {
        let mut candidates = 0;
        let mut kept = project_rows(entries, cancel, |index, entry| {
            if !hidden && entry.hidden_in_view() {
                return None;
            }
            candidates += 1;
            (!sort.folded(entry, collapsed)).then_some(index)
        })?;
        sort_until(entries, &mut kept, sort, || cancel.is_cancelled())?;
        return Some(Ok((kept, candidates)));
    }
    // Prepare only visible names. A colon in a regex or ext: filter
    // does not justify allocating a full path for every entry.
    let mut sources = Vec::with_capacity(entries.len());
    let mut names = Vec::with_capacity(entries.len());
    let mut paths = Vec::new();
    let needs_paths = filter.needs_paths();
    let parent = uri.map(Uri::path_bytes).unwrap_or_default();
    for (index, entry) in entries.iter().enumerate() {
        if index % 1024 == 0 && cancel.is_cancelled() {
            return None;
        }
        if !hidden && entry.hidden_in_view() {
            continue;
        }
        sources.push(index);
        names.push(entry.name.display());
        if needs_paths {
            let mut bytes = Vec::with_capacity(parent.len() + 1 + entry.name.as_bytes().len());
            bytes.extend_from_slice(&parent);
            if !bytes.ends_with(b"/") {
                bytes.push(b'/');
            }
            bytes.extend_from_slice(entry.name.as_bytes());
            paths.push(
                String::from_utf8(bytes)
                    .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()),
            );
        }
    }
    let mut list = Vec::with_capacity(sources.len());
    for (index, (&source, name)) in sources.iter().zip(&names).enumerate() {
        if index % 1024 == 0 && cancel.is_cancelled() {
            return None;
        }
        let Some(entry) = entries.get(source) else {
            return Some(Err(hics_fm_core::FilterError::NormalizationFailed));
        };
        list.push(hics_fm_core::FilterEntry {
            id: entry.id,
            name: name.as_ref(),
            size: entry.size,
            modified: entry.modified.map(|time| time.sec),
            kind: match entry.kind {
                EntryKind::Directory => hics_fm_core::EntryClass::Directory,
                EntryKind::Symlink => hics_fm_core::EntryClass::Symlink,
                EntryKind::File => hics_fm_core::EntryClass::File,
                _ => hics_fm_core::EntryClass::Special,
            },
            // The path is the parent plus the name; it is built here rather than kept
            // per row so a filtered listing does not carry a second string per entry.
            path: paths.get(index).map(String::as_str),
        });
    }

    if cancel.is_cancelled() {
        return None;
    }
    let visible = match filter.apply_until(&list, || cancel.is_cancelled()) {
        Ok(v) => v?,
        Err(e) => return Some(Err(e)),
    };
    if cancel.is_cancelled() {
        return None;
    }
    let mut kept = project_rows(visible, cancel, |_, &index| {
        let source = *sources.get(usize::try_from(index).ok()?)?;
        (!sort.folded(entries.get(source)?, collapsed)).then_some(source)
    })?;
    sort_until(entries, &mut kept, sort, || cancel.is_cancelled())?;
    Some(Ok((kept, sources.len())))
}

/// Point at the invalid token in the editor's original text. A size-limit
/// rejection has no syntax error, so mark the rejected expression as a whole.
fn regex_error_span(text: &str) -> Option<hics_fm_core::Span> {
    if text.is_empty() {
        return None;
    }
    if text.len() > 4096 {
        return Some(0..text.len());
    }
    let span = match regex_syntax::Parser::new().parse(text) {
        Err(regex_syntax::Error::Parse(error)) => *error.span(),
        Err(regex_syntax::Error::Translate(error)) => *error.span(),
        _ => return Some(0..text.len()),
    };
    let start = span.start.offset;
    let end = span.end.offset;
    if start < end {
        return Some(start..end);
    }
    if let Some(ch) = text.get(start..)?.chars().next() {
        return Some(start..start + ch.len_utf8());
    }
    text.char_indices().next_back().map(|(last, _)| last..text.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn regex_range_uses_source_bytes_even_after_unicode_prefix() {
        let needle = "я😺(";
        assert_eq!(regex_error_span(needle), Some(6..7), "unclosed group after a surrogate pair");
        assert_eq!(regex_error_span("["), Some(0..1), "empty class");
        let long = "a".repeat(4097);
        assert_eq!(
            regex_error_span(&long),
            Some(0..long.len()),
            "budget rejection covers expression"
        );
    }
    mod projection {
        use super::super::*;
        fn corpus(n: usize) -> Result<Arc<Vec<DirEntry>>, Box<dyn std::error::Error>> {
            let mut entries = Vec::with_capacity(n);
            for i in 0..n {
                let name = format!("item-{i:06}.txt");
                entries.push(DirEntry::new(
                    EntryId(u64::try_from(i)?),
                    EntryName::new(name.into_bytes())?,
                    EntryKind::File,
                ));
            }
            Ok(Arc::new(entries))
        }
        fn job(entries: &Arc<Vec<DirEntry>>, needle: &str) -> ProjectionJob {
            let mut filter = hics_fm_core::DirFilter::new();
            filter.set_needle(needle);
            ProjectionJob {
                collapsed: Vec::new(),
                entries: entries.clone(),
                previous: (0..entries.len()).collect(),
                mimes: Arc::default(),
                filter,
                hidden: false,
                uri: None,
                sort: EntrySort::default(),
            }
        }
        #[test]
        fn path_exclusions_apply_to_the_displayed_projection()
        -> Result<(), Box<dyn std::error::Error>> {
            let entries = corpus(3)?;
            for (text, expected) in [
                ("-path:000001", vec![0, 2]),
                ("-in:/home/TEST", vec![]),
                ("in:/home/test -path:000002", vec![0, 1]),
                ("ext:txt", vec![0, 1, 2]),
            ] {
                let mut work = job(&entries, text);
                work.uri = Some(Uri::from_absolute_bytes(b"/home/test")?);
                let result = work
                    .compute(&CancellationToken::new())
                    .ok_or("cancelled")?
                    .map_err(|error| format!("{text}: {error:?}"))?;
                assert_eq!(result.kept, expected, "{text}");
            }
            let mut stale = job(&entries, "item");
            stale.previous.push(usize::MAX);
            assert!(
                matches!(stale.compute(&CancellationToken::new()), Some(Err(_))),
                "stale row should not index a new snapshot"
            );
            Ok(())
        }

        #[test]
        fn cancelled_projection_stops_sparse_scan_and_discards_tail() {
            let rows: Vec<_> = (0..4097).rev().collect();
            for (stop, expected) in [(17, 1024), (rows.len() - 1, rows.len())] {
                let token = CancellationToken::new();
                let mut visited = 0;
                let result = project_rows(&rows, &token, |row, value| {
                    visited += 1;
                    if row == stop {
                        token.cancel();
                    }
                    (row == 0).then_some(*value)
                });
                assert!(result.is_none(), "cancel at {stop} returned a partial projection");
                assert_eq!(visited, expected, "wrong scan boundary after cancel at {stop}");
            }
            let retry = project_rows(&rows, &CancellationToken::new(), |row, value| {
                (row % 2048 == 0).then_some(*value)
            });
            assert_eq!(retry, Some(vec![4096, 2048, 0]), "retry changed source order");
        }

        #[test]
        fn cancelled_sort_discards_partial_merge() -> Result<(), Box<dyn std::error::Error>> {
            let entries = corpus(6197)?;
            let sort = EntrySort::default();
            let mut rows: Vec<_> = (0..entries.len()).rev().collect();
            let mut expected = rows.clone();
            sort_indices(&entries, &mut expected, sort);
            let mut checks = 0;
            assert!(
                sort_until(&entries, &mut rows, sort, || {
                    checks += 1;
                    checks == 6
                })
                .is_none(),
                "interrupted merge reported success"
            );
            assert_ne!(rows, expected);
            sort_until(&entries, &mut rows, sort, || false).ok_or("cancelled retry")?;
            assert_eq!(rows, expected);
            Ok(())
        }

        #[tokio::test]
        async fn off_thread_projection() -> Result<(), Box<dyn std::error::Error>> {
            let entries = corpus(500_000)?;
            let task = job(&entries, "499999");
            let cancelled = CancellationToken::new();
            cancelled.cancel();
            assert!(
                job(&entries, "old").compute(&cancelled).is_none(),
                "cancelled projection returned rows"
            );
            let work = task.launch(CancellationToken::new());
            tokio::task::yield_now().await;
            assert!(!work.is_finished(), "500k projection must leave the event loop free");
            let Projection { kept, candidate_count: total, removed, .. } =
                work.await?.ok_or("cancelled")?.map_err(|_| "projection failed")?;
            assert_eq!(removed.len(), 499_999);
            assert_eq!((kept, total), (vec![499_999], 500_000));
            Ok(())
        }

        #[cfg(not(debug_assertions))]
        #[test]
        fn projection_latency() -> Result<(), Box<dyn std::error::Error>> {
            use std::time::Instant;
            let entries = corpus(100_000)?;
            let visible: Vec<_> = (0..entries.len()).collect();
            let context = OpContext::new(DirGeneration(1));
            let mut filtering = Vec::new();
            let mut typing = Vec::new();
            for i in 0..100 {
                let query = format!("{:04}", i * 97);
                let start = Instant::now();
                let Projection { kept, candidate_count: total, .. } = job(&entries, &query)
                    .compute(&context.cancellation)
                    .ok_or("cancelled")?
                    .map_err(|_| "filter failed")?;
                filtering.push(start.elapsed().as_micros());
                assert_eq!(total, 100_000);
                assert!(!kept.is_empty(), "filter lost all matches for {query}");
                let start = Instant::now();
                let found = crate::type_ahead::search(
                    &entries, &visible, &query, None, false, true, &context,
                )?;
                typing.push(start.elapsed().as_micros());
                assert!(found.is_some(), "type-ahead missed {query}");
            }
            filtering.sort_unstable();
            typing.sort_unstable();
            println!("100k filter p95 {} us, type-ahead p99 {} us", filtering[94], typing[98]);
            println!("100k filter max {} us", filtering[99]);
            assert!(
                filtering[99] <= 50000 && typing[98] <= 16000,
                "filter max {} us, type-ahead p99 {} us",
                filtering[99],
                typing[98]
            );
            Ok(())
        }
    }
}
