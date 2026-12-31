//! Keep inactive tab state in memory, keyed by tab identity, not directory.
//! Only the active tab owns a listing, watcher and projection job.
use super::*;

// LOCK: Keep the same mutable selection owner when moving or restoring a tab.
type Owner = Arc<std::sync::Mutex<hics_fm_core::SelectionContext<hics_fm_vfs::LocalIdentity>>>;

#[derive(Default)]
pub(super) struct Deck {
    parked: BTreeMap<u32, Parked>,
    pub(super) switching: bool,
    pub(super) locked: bool,
    pub(super) incoming: Option<hics_fm_core::ViewState>,
}

#[derive(Default)]
struct Parked {
    history: NavigationHistory,
    owner: Owner,
    view: Option<hics_fm_core::ViewState>,
}

impl Parked {
    // A duplicated tab must not receive later selection edits or callbacks
    // that still hold the old tab's owner.
    fn duplicate(&self) -> Self {
        let selection =
            self.owner.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        Self {
            history: self.history.clone(),
            // LOCK: Keep the same mutable selection owner when moving or restoring a tab.
            owner: Arc::new(std::sync::Mutex::new(selection)),
            view: self.view.clone(),
        }
    }
}

impl FolderModelRust {
    // Only the active model owns rows. A fresh tab with the same projection
    // can take over the live model without withdrawing or reinserting rows.
    fn reusable_listing(&self, uri: &Uri) -> bool {
        if !uri.is_local()
            || self.uri.as_ref() != Some(uri)
            || !self.watching
            || !self.watch_error.is_empty()
            || !self.error.is_empty()
            || !self.listing_failure.is_empty()
            || self.sorting
            || self.loading_projection
            || self.pending_navigation.is_some()
            || self.pending_created.is_some()
            || self.creating_directory
            || self.trashing
            || self.rename_target.is_some()
            || self.deletion_generation.is_some()
            || self.type_ahead_searching
            || self.type_ahead_pending.is_some()
            || !self.filter.needle().is_empty()
            || self.published_filter.is_some()
            || !self.filter_error.is_empty()
            || !self.restored_from.is_empty()
            || self.selected_count != 0
            || self.retained_selection_count != 0
            || (self.selection_observation.is_some() && !self.refreshing)
        {
            return false;
        }
        let (path, important) = folder_state_key(uri);
        let key = hics_fm_core::FolderKey { path: &path, important };
        let saved = crate::view_store::store(|store| store.resolve(&key));
        saved.saved_filter.is_none()
            && saved.sort_field == self.sort_field
            && saved.sort_descending == self.sort_descending
            && saved.show_hidden == self.show_hidden
            && saved.group_field == self.group_field
            && saved.secondary_sort == self.secondary_sort
            && saved.collapsed_groups == self.collapsed_groups
    }
}

impl qobject::FolderModel {
    pub fn set_tab_root_locked(mut self: Pin<&mut Self>, locked: bool) {
        self.as_mut().rust_mut().tabs.locked = locked;
    }

    pub(super) fn redirect_locked(self: Pin<&mut Self>, target: &Uri) -> bool {
        let state = self.rust();
        if state.tabs.locked
            && !state.tabs.switching
            && state.uri.as_ref().is_some_and(|uri| uri != target)
        {
            self.tab_redirect_requested(&QString::from(target.as_str()));
            return true;
        }
        false
    }

    pub fn activate_location_tab(
        mut self: Pin<&mut Self>,
        location: &QString,
        transition: &QString,
    ) -> bool {
        let Ok((old, next, duplicate, live, allow_reuse)) =
            serde_json::from_str::<(u32, u32, u32, Vec<u32>, bool)>(&transition.to_string())
        else {
            return false;
        };
        if next == 0 || !live.contains(&next) || self.rust().busy || self.rust().projecting {
            return false;
        }
        if old == next {
            self.as_mut().rust_mut().tabs.parked.retain(|key, _| live.contains(key));
            return true;
        }
        let text = location.to_string();
        let uri = if text.starts_with('/') {
            Uri::from_absolute_bytes(text.as_bytes())
        } else {
            Uri::parse(&text)
        };
        let Ok(uri) = uri else { return false };
        let model = self.rust();
        let reuse = allow_reuse
            && old != 0
            && duplicate == 0
            && !model.tabs.parked.contains_key(&next)
            && model.reusable_listing(&uri);
        let kind = super::filter_mode_id(model.filter.mode());
        let view = {
            let mut settings = hics_fm_core::ViewState::default();
            settings.sort_field = model.sort_field;
            settings.secondary_sort = model.secondary_sort;
            settings.group_field = model.group_field;
            settings.collapsed_groups = model.collapsed_groups.clone();
            settings.sort_descending = model.sort_descending;
            settings.show_hidden = model.show_hidden;
            settings.saved_filter = (!model.filter.needle().is_empty())
                .then(|| (model.filter.needle().to_owned(), kind, model.filter_case_sensitive));
            settings
        };
        {
            let mut model = self.as_mut().rust_mut();
            model.pattern_cancel.cancel();
            let parked = Parked {
                history: std::mem::take(&mut model.history),
                owner: std::mem::take(&mut model.selection_context),
                view: Some(view),
            };
            model.tabs.parked.insert(old, parked);
            let restored = if duplicate == 0 {
                model.tabs.parked.remove(&next)
            } else {
                model.tabs.parked.get(&duplicate).map(Parked::duplicate)
            }
            .unwrap_or_default();
            model.tabs.parked.retain(|key, _| live.contains(key));
            model.tabs.switching = true;
            model.tabs.incoming = restored.view;
            model.history = restored.history;
            model.selection_context = restored.owner;
            model.selection_observation = None;
            model.selection_seen_revision = None;
            model.selection.clear();
            model.filter.clear();
            // Only a new tab reusing the very same unfiltered listing can
            // keep an in-flight automatic refresh. Never carry its receipts.
            if !reuse || !model.refreshing || model.manual_refresh_active {
                model.published_filter = Arc::default();
            }
            model.highlights = None;
        }
        if reuse {
            self.as_mut().rust_mut().history.visit(uri.clone());
            self.as_mut().set_can_back(false);
            self.as_mut().set_can_forward(false);
            self.as_mut().clear_type_ahead();
            self.as_mut().navigate_selection(&uri);
            self.as_mut().flush_refresh();
        } else {
            self.as_mut().start_listing(uri);
        }
        self.as_mut().rust_mut().tabs.switching = false;
        true
    }
}
