//! tree snapshot module for model.
use super::*;
/// Access the tree state kept alongside the model's Rust state.
///
/// The state is per model instance so two panels opening different trees do not share
/// expansion.
pub(super) fn tree_state(
    state: &FolderModelRust,
) -> std::sync::MutexGuard<'_, hics_fm_core::TreeState> {
    let cell = state.tree.get_or_init(|| {
        let root = state.uri.clone();
        let children = root
            .as_ref()
            .map(|_uri| {
                state
                    .visible
                    .iter()
                    .filter_map(|source| state.entries.get(*source))
                    .map(|entry| (entry.id, entry.name.clone(), entry.kind == EntryKind::Directory))
                    .collect()
            })
            .unwrap_or_default();
        std::sync::Mutex::new(match root {
            Some(uri) => hics_fm_core::TreeState::new_raw(uri, children),
            None => hics_fm_core::TreeState::default(),
        })
    });
    cell.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Whether a child name is a directory, judged from the listing that produced it.
pub(super) fn uri_child_is_directory(parent: &Uri, name: &str, state: &FolderModelRust) -> bool {
    if state.uri.as_ref() != Some(parent) {
        // A deeper level: the name came from a listing the model does not hold, so the
        // caller's own listing is authoritative and this says "not known to be a folder".
        return false;
    }
    state
        .entries
        .iter()
        .find(|entry| entry.name.display_one_line() == name)
        .is_some_and(|entry| entry.kind == EntryKind::Directory)
}
