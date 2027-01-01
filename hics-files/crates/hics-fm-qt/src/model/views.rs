//! views module for model.
use super::*;
impl qobject::FolderModel {
    pub fn folder_art(&self) -> QString {
        QString::from(&crate::view_store::folder_art::load())
    }
    pub fn save_folder_art(&self, payload: &QString) -> bool {
        crate::view_store::folder_art::save(&payload.to_string())
    }
    pub fn view_purpose(&self) -> i32 {
        let Some(uri) = self.rust().uri.as_ref() else { return 0 };
        let (path, important) = folder_state_key(uri);
        let key = hics_fm_core::FolderKey { path: &path, important };
        crate::view_store::store(|store| i32::from(store.resolve(&key).purpose))
    }

    pub fn choose_purpose(self: Pin<&mut Self>, purpose: i32) -> bool {
        let state = self.rust();
        let Some(uri) = state.uri.as_ref() else { return false };
        if state.busy
            || state.sorting
            || state.projecting
            || state.refreshing
            || !(0..=4).contains(&purpose)
        {
            return false;
        }
        let (path, important) = folder_state_key(uri);
        let key = hics_fm_core::FolderKey { path: &path, important };
        let Ok(preset) = u8::try_from(purpose) else { return false };
        let next = crate::view_store::store(|store| store.choose_purpose(&key, preset));
        crate::view_store::request_save();
        if (state.sort_field, state.sort_descending) != (next.sort_field, next.sort_descending) {
            let mixed = state.mix_directories;
            self.request_sort(
                next.sort_field,
                next.sort_descending,
                mixed,
                next.secondary_sort,
                next.group_field,
            );
        }
        true
    }

    /// Negative commands restore the most recent group (-1) or all (-2).
    pub fn fold_group(mut self: Pin<&mut Self>, row: i32) {
        let s = self.rust();
        if s.busy
            || s.refreshing
            || s.sorting
            || s.projecting
            || s.group_field == 0
            || !s.filter_error.is_empty()
        {
            return;
        }
        let mut keys = s.collapsed_groups.clone();
        match row {
            -2 => keys.clear(),
            -1 => {
                keys.pop();
            },
            _ => {
                let Some(entry) = self.entry_at_row(row) else { return };
                let order = EntrySort {
                    group: s.group_field,
                    field: decode_sort_field(s.sort_field).unwrap_or_default(),
                    ..EntrySort::default()
                };
                let Some(key) = order.fold_key(entry) else { return };
                if keys.contains(&key) || keys.len() >= 256 || key.len() > 4096 {
                    return;
                }
                keys.push(key);
            },
        }
        if keys == s.collapsed_groups {
            return;
        }
        self.as_mut().filter_about_to_apply();
        self.as_mut().set_folds(keys);
        self.as_mut().remember_view();
        self.apply_filter();
    }
    pub(super) fn set_folds(mut self: Pin<&mut Self>, keys: Vec<String>) {
        let count = i32::try_from(keys.len()).unwrap_or(i32::MAX);
        self.as_mut().rust_mut().collapsed_groups = keys;
        self.set_collapsed_count(count);
    }

    pub fn group_summary(&self, row: i32) -> QString {
        let state = self.rust();
        let Ok(index) = usize::try_from(row) else { return QString::default() };
        let order = EntrySort {
            group: state.group_field,
            field: decode_sort_field(state.sort_field).unwrap_or_default(),
            ..EntrySort::default()
        };
        QString::from(order.summary(&state.entries, &state.visible, index).unwrap_or_default())
    }

    /// Zero for text, one for numbers and -1 for an unknown property.
    pub fn property_class(&self, id: &QString) -> i32 {
        crate::properties::column_class(&id.to_string()).map_or(-1, i32::from)
    }
    pub fn property_column(&self) -> QString {
        let Some(uri) = self.rust().uri.as_ref() else { return QString::default() };
        let (path, important) = folder_state_key(uri);
        let key = hics_fm_core::FolderKey { path: &path, important };
        QString::from(&crate::view_store::store(|store| store.resolve(&key).property_column))
    }
    pub fn remember_property(&self, id: &QString) -> bool {
        let Some(uri) = self.rust().uri.as_ref() else { return false };
        let id = id.to_string();
        if !id.is_empty() && crate::properties::column_class(&id).is_none() {
            return false;
        }
        let (path, important) = folder_state_key(uri);
        let key = hics_fm_core::FolderKey { path: &path, important };
        if crate::view_store::store(|store| {
            let mut state = store.resolve(&key);
            state.property_column = id;
            store.remember_if_changed(&key, &state)
        }) {
            crate::view_store::request_save();
        }
        true
    }

    /// Two visibility bits, owner first. Reading a location never saves it.
    pub fn detail_columns(&self) -> i32 {
        let Some(uri) = self.rust().uri.as_ref() else { return 0 };
        let (path, important) = folder_state_key(uri);
        let key = hics_fm_core::FolderKey { path: &path, important };
        let [owner, target] = crate::view_store::store(|store| store.resolve(&key).detail_columns);
        i32::from(owner) | (i32::from(target) << 1)
    }
    /// Store the choice only on explicit user action, preserving widths and sort.
    pub fn remember_columns(&self, owner: bool, target: bool) {
        let Some(uri) = self.rust().uri.as_ref() else { return };
        let (path, important) = folder_state_key(uri);
        let key = hics_fm_core::FolderKey { path: &path, important };
        if crate::view_store::store(|store| {
            let mut state = store.resolve(&key);
            state.detail_columns = [owner, target];
            store.remember_if_changed(&key, &state)
        }) {
            crate::view_store::request_save();
        }
    }
    /// The current folder's remembered column widths as a JSON array.
    pub fn column_widths_json(&self) -> QString {
        let Some(uri) = self.rust().uri.as_ref() else { return QString::default() };
        let (path, important) = folder_state_key(uri);
        let key = hics_fm_core::FolderKey { path: &path, important };
        let widths = crate::view_store::store(|store| store.resolve(&key).column_widths);
        let text = widths.iter().map(u16::to_string).collect::<Vec<_>>().join(",");
        QString::from(&format!("[{text}]"))
    }

    /// Remember the column widths for the current folder.
    pub fn set_column_widths(&self, widths_json: &QString) {
        let text = widths_json.to_string();
        let parsed: Vec<u16> = serde_json::from_str::<Vec<u16>>(&text).unwrap_or_default();
        let mut widths = [0u16; hics_fm_core::COLUMN_COUNT];
        for (slot, value) in widths.iter_mut().zip(parsed) {
            *slot = value;
        }
        let Some(uri) = self.rust().uri.clone() else { return };
        let (path, important) = folder_state_key(&uri);
        let key = hics_fm_core::FolderKey { path: &path, important };
        let changed = crate::view_store::store(|store| {
            let state = {
                let mut settings = store.resolve(&key);
                settings.column_widths = widths;
                settings
            };
            store.remember_if_changed(&key, &state)
        });
        if changed {
            crate::view_store::request_save();
        }
    }

    /// Auto-fit one column: the widest visible cell at a nominal glyph advance.
    ///
    /// The exact width comes from the font in QML; this returns a pixel estimate from the
    /// longest string, which is what the header can compute without measuring every row.
    pub fn auto_fit_column(&self, index: i32) -> i32 {
        let widest = self
            .rust()
            .visible
            .iter()
            .filter_map(|source| self.rust().entries.get(*source))
            .map(|entry| {
                let name = String::from_utf8_lossy(entry.name.as_bytes()).into_owned();
                match index {
                    // Size and date are short and fixed by the format; the name is the
                    // column that actually grows with its content.
                    0 => name.chars().count(),
                    // A size cell is at most "999,99 МиБ": a dozen glyphs.
                    1 => 12,
                    _ => 12,
                }
            })
            .max()
            .unwrap_or(0);
        // Roughly eight pixels per glyph plus the header arrow and padding.
        i32::from(hics_fm_core::auto_fit_width(widest as f64 * 8.0, 32.0))
    }

    /// Set the global view default that every untouched folder follows (REQ-VIEW-003).
    ///
    /// Folders that chose their own value keep it; the caller re-opens a folder to see the
    /// new default take effect.
    pub fn set_global_view(&self, mode: i32, zoom: u16, show_hidden: bool) {
        let global = {
            let mut settings = hics_fm_core::ViewState::default();
            settings.mode = match mode {
                1 => hics_fm_core::ViewMode::Details,
                2 => hics_fm_core::ViewMode::Tree,
                _ => hics_fm_core::ViewMode::Icons,
            };
            settings.zoom = zoom;
            settings.show_hidden = show_hidden;
            settings
        };
        crate::view_store::store(|store| store.set_global(&global));
        crate::view_store::request_save();
    }

    pub(super) fn remember_view(self: Pin<&mut Self>) {
        let Some(uri) = self.rust().uri.clone() else { return };
        let (path, important) = folder_state_key(&uri);
        let key = hics_fm_core::FolderKey { path: &path, important };
        let changed = crate::view_store::store(|store| {
            let state = {
                let mut settings = store.resolve(&key);
                settings.sort_field = self.rust().sort_field;
                settings.secondary_sort = self.rust().secondary_sort;
                settings.group_field = self.rust().group_field;
                settings.collapsed_groups = self.rust().collapsed_groups.clone();
                settings.sort_descending = self.rust().sort_descending;
                settings.show_hidden = self.rust().show_hidden;
                settings
            };
            store.remember_if_changed(&key, &state)
        });
        if changed {
            crate::view_store::request_save();
        }
    }
}

/// Persistent identity is an exact URI, never a lossy display path. In particular,
/// raw 0xFF and the UTF-8 replacement character must not share folder preferences.
pub(super) fn folder_state_key(uri: &Uri) -> (String, bool) {
    (crate::view_store::folder_key(uri), crate::view_store::is_important_uri(uri))
}
