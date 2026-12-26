//! Keep inactive tab state in memory, keyed by tab identity, not directory.
//! Only the active tab owns a listing, watcher and projection job.
use super::*;

// LOCK: Keep the same mutable selection owner when moving or restoring a tab.
type Owner = Arc<std::sync::Mutex<hics_fm_core::SelectionContext<hics_fm_vfs::LocalIdentity>>>;

#[derive(Default)]
pub(super) struct Deck {
    parked: BTreeMap<u32, Parked>,
    pub(super) switching: bool,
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

impl qobject::FolderModel {
    pub fn activate_location_tab(
        mut self: Pin<&mut Self>,
        location: &QString,
        transition: &QString,
    ) -> bool {
        let Ok((old, next, duplicate, live)) =
            serde_json::from_str::<(u32, u32, u32, Vec<u32>)>(&transition.to_string())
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
        let kind = match model.filter.mode() {
            hics_fm_core::MatchMode::Plain => 0,
            hics_fm_core::MatchMode::Glob => 1,
            hics_fm_core::MatchMode::Regex => 2,
            hics_fm_core::MatchMode::Fuzzy => 3,
        };
        let view = hics_fm_core::ViewState {
            sort_field: model.sort_field,
            secondary_sort: model.secondary_sort,
            group_field: model.group_field,
            collapsed_groups: model.collapsed_groups.clone(),
            sort_descending: model.sort_descending,
            show_hidden: model.show_hidden,
            saved_filter: (!model.filter.needle().is_empty())
                .then(|| (model.filter.needle().to_owned(), kind, model.filter_case_sensitive)),
            ..Default::default()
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
            model.published_filter = Arc::default();
            model.highlights = None;
        }
        self.as_mut().start_listing(uri);
        self.as_mut().rust_mut().tabs.switching = false;
        true
    }
}
