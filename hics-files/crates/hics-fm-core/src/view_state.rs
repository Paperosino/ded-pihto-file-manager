//! Per-folder view state (docs/spec/12-views.md §3.2).
//!
//! Each folder remembers how it was shown: the mode, the zoom, the sort, the hidden-files
//! toggle and the scroll position. Four rules shape this module:
//!
//! * the store is keyed by folder URI (REQ-VIEW-001);
//! * a folder with no entry of its own inherits from its nearest known ancestor
//!   (REQ-VIEW-002), so opening a new subfolder does not reset the view;
//! * scroll is remembered as an entry identity plus an offset, never as pixels, because
//!   pixels mean nothing after a sort (REQ-VIEW-005);
//! * the store is bounded and evicts least-recently-used folders, but keeps the places
//!   the user treats as important (REQ-VIEW-004).
use std::collections::BTreeMap;

use crate::EntryId;

/// How many folders are remembered before eviction starts.
pub const DEFAULT_LIMIT: usize = 5_000;

/// Which list layout a folder uses.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
pub enum ViewMode {
    /// A grid of icons.
    #[default]
    Icons,
    /// A single-column detail list.
    Details,
    /// The two-pane tree.
    Tree,
}

/// One folder's remembered state.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ViewState {
    /// Layout mode.
    pub mode: ViewMode,
    /// Icon size in pixels; 0 means "use the default for the mode".
    pub zoom: u16,
    /// Sort field index and direction, kept opaque: the caller owns the meaning.
    pub sort_field: i32,
    /// Whether the sort is descending.
    pub sort_descending: bool,
    /// Whether hidden entries are shown.
    pub show_hidden: bool,
    /// The entry the view was scrolled to, and how far above it the viewport sat.
    ///
    /// Identity plus offset rather than a pixel row: after a sort or a filter the same
    /// pixel offset points at a different file, while the identity still names one.
    pub scroll: Option<(EntryId, i32)>,
    /// Last time this entry was read or written, for least-recently-used eviction.
    pub used: u64,
}

impl Default for ViewState {
    fn default() -> Self {
        Self {
            mode: ViewMode::Icons,
            zoom: 0,
            sort_field: 0,
            sort_descending: false,
            show_hidden: false,
            scroll: None,
            used: 0,
        }
    }
}

impl ViewState {
    /// Whether this state differs from `other` in anything a save would record.
    #[must_use]
    pub fn differs(&self, other: &Self) -> bool {
        self.mode != other.mode
            || self.zoom != other.zoom
            || self.sort_field != other.sort_field
            || self.sort_descending != other.sort_descending
            || self.show_hidden != other.show_hidden
            || self.scroll != other.scroll
    }
}

/// The three facts about a folder the store needs.
#[derive(Clone, Copy, Debug)]
pub struct FolderKey<'a> {
    /// Absolute folder path.
    pub path: &'a str,
    /// Whether this is one of the user's important places (home, XDG directories), which
    /// eviction must not drop (REQ-VIEW-004).
    pub important: bool,
}

/// The whole store.
#[derive(Debug)]
pub struct ViewStore {
    entries: BTreeMap<String, ViewState>,
    /// Paths eviction must protect; recorded when the folder was remembered.
    important: std::collections::BTreeSet<String>,
    limit: usize,
    clock: u64,
}

impl Default for ViewStore {
    fn default() -> Self {
        Self::new(DEFAULT_LIMIT)
    }
}

impl ViewStore {
    /// Create a store bounded to `limit` folders.
    #[must_use]
    pub fn new(limit: usize) -> Self {
        Self {
            entries: BTreeMap::new(),
            important: std::collections::BTreeSet::new(),
            limit: limit.max(1),
            clock: 0,
        }
    }

    /// Number of remembered folders.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether nothing is remembered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The state for `folder`, or the nearest ancestor's state.
    ///
    /// Spec §3.2: “При первом открытии каталога наследуется состояние ближайшего предка”.
    /// The returned state's `scroll` is always cleared when it came from an ancestor: the
    /// ancestor's scroll names a file in another folder.
    #[must_use]
    pub fn resolve(&mut self, folder: &FolderKey<'_>) -> ViewState {
        self.clock = self.clock.saturating_add(1);
        let now = self.clock;
        if let Some(state) = self.entries.get_mut(folder.path) {
            state.used = now;
            return state.clone();
        }
        // Nearest ancestor wins: walk up one component at a time.
        let mut path = folder.path;
        let mut inherited = None;
        while let Some(cut) = path.rfind('/') {
            if cut == 0 {
                break;
            }
            path = path.get(..cut).unwrap_or("/");
            if let Some(state) = self.entries.get(path) {
                inherited = Some(state.clone());
                break;
            }
        }
        let mut state = inherited.unwrap_or_default();
        // A different folder: the remembered scroll does not apply.
        state.scroll = None;
        state.used = now;
        state
    }

    /// Record `state` for `folder` and evict if the store grew past its limit.
    pub fn remember(&mut self, folder: &FolderKey<'_>, state: &ViewState) {
        self.clock = self.clock.saturating_add(1);
        let mut stored = state.clone();
        stored.used = self.clock;
        if folder.important {
            self.important.insert(folder.path.to_owned());
        } else {
            self.important.remove(folder.path);
        }
        self.entries.insert(folder.path.to_owned(), stored);
        self.evict();
    }

    /// Remember only if something actually changed, which is what a debounce needs.
    ///
    /// Returns whether a write happened.
    pub fn remember_if_changed(&mut self, folder: &FolderKey<'_>, state: &ViewState) -> bool {
        match self.entries.get(folder.path) {
            Some(existing) if !existing.differs(state) => false,
            _ => {
                self.remember(folder, state);
                true
            },
        }
    }

    /// Drop least-recently-used folders until the store fits.
    ///
    /// Important places are never evicted while a non-important entry exists; if every
    /// entry is important the store stops evicting rather than forgetting them.
    fn evict(&mut self) {
        while self.entries.len() > self.limit {
            let victim = self
                .entries
                .iter()
                .filter(|(path, _)| !self.important.contains(*path))
                .min_by_key(|(_, state)| state.used)
                .map(|(path, _)| path.clone());
            let Some(path) = victim else { break };
            self.entries.remove(&path);
        }
    }

    /// Every remembered path, for tests and for a settings view.
    #[must_use]
    pub fn paths(&self) -> Vec<&str> {
        self.entries.keys().map(String::as_str).collect()
    }

    /// Serialise to the compact JSON-ish form the file uses.
    ///
    /// The real file format is JSON; this writes the same field names in a stable order so
    /// a diff is readable and a round-trip is exact.
    #[must_use]
    pub fn encode(&self) -> String {
        let mut out = String::from("{\"views\":{");
        let mut first = true;
        for (path, state) in &self.entries {
            if !first {
                out.push(',');
            }
            first = false;
            out.push_str(&format!(
                "{}:{{\"mode\":\"{}\",\"zoom\":{},\"sortField\":{},\"sortDescending\":{},\"showHidden\":{},\"scroll\":{}}}",
                json_string(path),
                match state.mode {
                    ViewMode::Icons => "icons",
                    ViewMode::Details => "details",
                    ViewMode::Tree => "tree",
                },
                state.zoom,
                state.sort_field,
                state.sort_descending,
                state.show_hidden,
                state.scroll.map_or_else(
                    || "null".to_owned(),
                    |(id, offset)| format!("[{},{}]", id.0, offset)
                ),
            ));
        }
        out.push_str("}}");
        out
    }
}

/// Quote a string as a JSON string literal.
fn json_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(path: &str) -> FolderKey<'_> {
        FolderKey { path, important: false }
    }

    #[test]
    fn a_new_folder_inherits_its_nearest_ancestor() {
        let mut store = ViewStore::new(10);
        let base = ViewState { mode: ViewMode::Details, zoom: 48, ..ViewState::default() };
        store.remember(&key("/home/anna/work"), &base);
        // A deeper folder with no entry of its own takes the ancestor's mode and zoom.
        let inherited = store.resolve(&key("/home/anna/work/project/src"));
        assert_eq!(inherited.mode, ViewMode::Details);
        assert_eq!(inherited.zoom, 48);
        // The nearest ancestor wins over a farther one.
        let nearer = ViewState { mode: ViewMode::Tree, ..ViewState::default() };
        store.remember(&key("/home/anna/work/project"), &nearer);
        assert_eq!(store.resolve(&key("/home/anna/work/project/src")).mode, ViewMode::Tree);
    }

    #[test]
    fn an_unknown_tree_falls_back_to_defaults() {
        let mut store = ViewStore::new(10);
        let state = store.resolve(&key("/srv/nothing/here"));
        assert_eq!(state.mode, ViewMode::Icons);
        assert_eq!(state.zoom, 0);
    }

    #[test]
    fn an_inherited_state_does_not_carry_the_scroll() {
        let mut store = ViewStore::new(10);
        let scrolled = ViewState { scroll: Some((EntryId(7), 120)), ..ViewState::default() };
        store.remember(&key("/home/anna"), &scrolled);
        let inherited = store.resolve(&key("/home/anna/work"));
        assert_eq!(inherited.scroll, None, "another folder's scroll means nothing here");
    }

    /// REQ-VIEW-005: scroll is an identity plus an offset, so a wrong pixel value cannot
    /// be stored even by accident.
    #[test]
    fn scroll_survives_a_round_trip_as_identity_and_offset() {
        let mut store = ViewStore::new(10);
        let state = ViewState { scroll: Some((EntryId(42), -30)), ..ViewState::default() };
        store.remember(&key("/a"), &state);
        let restored = store.resolve(&key("/a"));
        assert_eq!(restored.scroll, Some((EntryId(42), -30)));
    }

    /// REQ-VIEW-006 needs to know whether anything changed; an unchanged state must not
    /// cause a write.
    #[test]
    fn an_unchanged_state_is_not_written() {
        let mut store = ViewStore::new(10);
        let state = ViewState { zoom: 32, ..ViewState::default() };
        assert!(store.remember_if_changed(&key("/a"), &state), "the first write counts");
        assert!(!store.remember_if_changed(&key("/a"), &state), "an identical state does not");
        let changed = ViewState { zoom: 48, ..state.clone() };
        assert!(store.remember_if_changed(&key("/a"), &changed));
    }

    /// REQ-VIEW-004: the store is bounded and evicts the least recently used folder.
    #[test]
    fn the_store_evicts_the_least_recently_used_folder() {
        let mut store = ViewStore::new(2);
        store.remember(&key("/a"), &ViewState::default());
        store.remember(&key("/b"), &ViewState::default());
        // Touch `/a` so `/b` becomes the oldest.
        let _ = store.resolve(&key("/a"));
        store.remember(&key("/c"), &ViewState::default());
        let paths = store.paths();
        assert_eq!(store.len(), 2);
        assert!(paths.contains(&"/a"), "a recently used folder survives: {paths:?}");
        assert!(paths.contains(&"/c"));
        assert!(!paths.contains(&"/b"), "the least recently used one goes: {paths:?}");
    }

    #[test]
    fn an_empty_folder_list_encodes_as_empty_object() {
        let store = ViewStore::new(10);
        assert_eq!(store.encode(), "{\"views\":{}}");
        assert!(store.is_empty());
    }

    #[test]
    fn encoding_escapes_a_path_that_needs_it() {
        let mut store = ViewStore::new(10);
        store.remember(&key("/a/\"quoted\"\n"), &ViewState::default());
        let encoded = store.encode();
        assert!(encoded.contains("\\\""), "{encoded}");
        assert!(encoded.contains("\\n"), "{encoded}");
    }
}
