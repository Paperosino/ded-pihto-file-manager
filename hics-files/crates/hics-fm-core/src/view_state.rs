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

/// Number of resizable list columns: name, size, modified, type.
pub const COLUMN_COUNT: usize = 4;

/// Smallest width a column may be dragged to, so a header stays readable.
pub const MIN_COLUMN_WIDTH: u16 = 48;

/// Which list layout a folder uses.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
#[non_exhaustive]
pub enum ViewMode {
    /// A grid of icons.
    #[default]
    Icons,
    /// A single-column detail list.
    Details,
    /// Miller columns.
    Columns,
    /// Preview with a filmstrip.
    Gallery,
    /// The two-pane tree.
    Tree,
}

/// One folder's remembered state.
///
/// Start from the current defaults and change selected fields in place.
/// External callers cannot depend on the complete list of fields.
/// ```compile_fail,E0639
/// use hics_fm_core::ViewState;
/// let view = ViewState { zoom: 48, ..ViewState::default() };
/// ```
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct ViewState {
    /// Folder preset. Zero follows global defaults, 1..=4 are purpose profiles.
    pub purpose: u8,
    /// Layout mode.
    pub mode: ViewMode,
    /// Icon size in pixels; 0 means "use the default for the mode".
    pub zoom: u16,
    /// Sort field index and direction, kept opaque: the caller owns the meaning.
    pub sort_field: i32,
    /// Signed one-based secondary field, negative for descending, zero for none.
    pub secondary_sort: i32,
    /// Group criterion, independent of both sort keys. Zero disables grouping.
    pub group_field: i32,
    /// Exact group keys hidden in this folder only.
    pub collapsed_groups: Vec<String>,
    /// Whether the sort is descending.
    pub sort_descending: bool,
    /// Whether hidden entries are shown.
    pub show_hidden: bool,
    /// The entry the view was scrolled to, and how far above it the viewport sat.
    ///
    /// Identity plus offset rather than a pixel row: after a sort or a filter the same
    /// pixel offset points at a different file, while the identity still names one.
    pub scroll: Option<(EntryId, i32)>,
    /// Explicitly saved directory filter (needle, mode, case sensitivity). Never inherited.
    pub saved_filter: Option<(String, i32, bool)>,
    /// Column widths in pixels, in column order; 0 means "the default for that column"
    /// (REQ-VIEW-031).
    pub column_widths: [u16; COLUMN_COUNT],
    /// Optional list property identifier, scoped to this folder.
    pub property_column: String,
    /// Visibility of optional details columns, in owner and link target order.
    pub detail_columns: [bool; 2],
    /// Last time this entry was read or written, for least-recently-used eviction.
    pub used: u64,
}

/// The fields a folder can override individually (REQ-VIEW-003).
///
/// A global default applies to every folder; a folder that the user changed stores only
/// the fields they touched, so changing the global mode still affects folders that never
/// chose their own. Storing whole states per folder, as before, would freeze yesterday's
/// default into every visited directory.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Overrides(u16);

/// The three facts about a folder the store needs.
#[derive(Clone, Copy, Debug)]
pub struct FolderKey<'a> {
    /// Canonical folder URI; legacy callers may also use an absolute UTF-8 path.
    pub path: &'a str,
    /// Compatibility hint for callers without an explicit protected policy.
    /// Production installs the bounded exact Home/XDG set through set_important_paths;
    /// that policy takes precedence over this flag (REQ-VIEW-004).
    pub important: bool,
}

/// The whole store.
///
/// Round-trip a folder override while allowing global preferences to change.
///
/// ```
/// use hics_fm_core::{COLUMN_COUNT, DEFAULT_VIEW_LIMIT, FolderKey, MIN_COLUMN_WIDTH,
///     ViewMode, ViewOverrides as O, ViewState, ViewStore, auto_fit_width};
/// let mut store = ViewStore::new(DEFAULT_VIEW_LIMIT);
/// assert!(store.is_empty());
/// let key = FolderKey { path: "file:///docs", important: true };
/// store.set_important_paths([key.path.to_owned()]);
/// let mut global = ViewState::default();
/// global.mode = ViewMode::Icons;
/// store.set_global(&global);
/// let mut local = store.global().clone();
/// local.mode = ViewMode::Details;
/// local.show_hidden = !global.show_hidden;
/// assert!(local.differs(&global));
/// let bits = local.overrides_against(&global);
/// assert!(O::NONE.is_empty());
/// assert_eq!(O::from_bits(bits.bits()), O::MODE.union(O::HIDDEN));
/// assert!(!bits.contains(O::ZOOM.union(O::SORT).union(O::WIDTHS)));
/// assert_eq!(global.clone().apply_overrides(&local, bits).mode, ViewMode::Details);
/// store.remember(&key, &local);
/// assert!(!store.remember_if_changed(&key, &local));
/// assert_eq!(store.overrides_of(key.path), bits);
/// assert_eq!(store.len(), 1);
/// assert_eq!(store.paths(), vec![key.path]);
/// assert!(store.encode().contains(key.path));
/// let mut restored = ViewStore::new(1);
/// for (path, state, flags) in store.snapshot() {
///     restored.import(&path, state, Some(flags));
/// }
/// global.column_widths = [auto_fit_width(0.0, 0.0); COLUMN_COUNT];
/// restored.set_global(&global);
/// let resolved = restored.resolve(&key);
/// assert_eq!(resolved.mode, ViewMode::Details);
/// assert_eq!(resolved.column_widths[0], MIN_COLUMN_WIDTH);
/// ```
#[derive(Debug)]
pub struct ViewStore {
    entries: BTreeMap<String, ViewState>,
    /// Which fields each folder overrides; a folder absent here follows the global default.
    overrides: BTreeMap<String, Overrides>,
    /// The default every folder starts from (REQ-VIEW-003).
    global: ViewState,
    /// Exact paths eviction must protect; production installs a bounded Home/XDG set.
    important: std::collections::BTreeSet<String>,
    important_policy: bool,
    limit: usize,
    clock: u64,
}

impl Default for ViewState {
    fn default() -> Self {
        Self {
            purpose: 0,
            mode: ViewMode::Icons,
            zoom: 0,
            // REQ-META-009. Explicit per-folder and global choices win.
            sort_field: 2,
            secondary_sort: 0,
            group_field: 0,
            collapsed_groups: Vec::new(),
            sort_descending: false,
            show_hidden: false,
            scroll: None,
            saved_filter: None,
            column_widths: [0; COLUMN_COUNT],
            property_column: String::new(),
            detail_columns: [false; 2],
            used: 0,
        }
    }
}

impl Overrides {
    /// Nothing overridden: the folder follows the global default entirely.
    pub const NONE: Self = Self(0);
    /// The layout mode is this folder's own.
    pub const MODE: Self = Self(1 << 0);
    /// The zoom is this folder's own.
    pub const ZOOM: Self = Self(1 << 1);
    /// The sort field and direction are this folder's own.
    pub const SORT: Self = Self(1 << 2);
    /// The hidden-files toggle is this folder's own.
    pub const HIDDEN: Self = Self(1 << 3);
    /// The column widths are this folder's own.
    pub const WIDTHS: Self = Self(1 << 4);

    /// Whether every bit of `other` is present here.
    #[must_use]
    pub fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// The union of two sets.
    #[must_use]
    pub fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Whether anything is overridden.
    #[must_use]
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The raw bits, for serialisation.
    #[must_use]
    pub fn bits(self) -> u16 {
        self.0
    }

    /// Rebuild from raw bits read from the file.
    #[must_use]
    pub fn from_bits(bits: u16) -> Self {
        Self(bits & 0b1_1111)
    }
}

impl ViewState {
    fn with_purpose(mut self, purpose: u8) -> Self {
        let (widths, sort_field, descending) = match purpose {
            1 => ([0, 100, 160, 130], 2, true),
            2 => ([0, 124, 160, 152], 2, true),
            3 => ([0, 84, 138, 108], 0, false),
            4 => ([0, 96, 144, 180], 0, false),
            _ => return self,
        };
        self.purpose = purpose;
        self.column_widths = widths;
        self.sort_field = sort_field;
        self.sort_descending = descending;
        self
    }

    /// Apply `folder`'s overrides on top of `global`, which is what the view shows.
    ///
    /// Restore sort and column groups together. Recency stays independent of appearance.
    ///
    /// ```
    /// use hics_fm_core::{EntryId, ViewState, ViewOverrides};
    /// let mut folder = ViewState::default();
    /// folder.sort_field = 2;
    /// folder.secondary_sort = 1;
    /// folder.sort_descending = true;
    /// folder.group_field = 1;
    /// folder.collapsed_groups = vec!["images".into()];
    /// folder.property_column = "size".into();
    /// folder.detail_columns = [true, false];
    /// folder.zoom = 125;
    /// folder.saved_filter = Some(("png".into(), 0, false));
    /// folder.scroll = Some((EntryId(42), -30));
    /// let mut global = ViewState::default();
    /// global.used = 7;
    /// let groups = ViewOverrides::SORT.union(ViewOverrides::WIDTHS).union(ViewOverrides::ZOOM);
    /// let restored = global.apply_overrides(&folder, groups);
    /// assert!(!restored.differs(&folder));
    /// assert_eq!(restored.used, 7);
    /// ```
    #[must_use]
    pub fn apply_overrides(mut self, folder: &Self, overrides: Overrides) -> Self {
        self = self.with_purpose(folder.purpose);
        if overrides.contains(Overrides::MODE) {
            self.mode = folder.mode;
        }
        if overrides.contains(Overrides::ZOOM) {
            self.zoom = folder.zoom;
        }
        if overrides.contains(Overrides::SORT) {
            self.sort_field = folder.sort_field;
            self.secondary_sort = folder.secondary_sort;
            self.group_field = folder.group_field;
            self.collapsed_groups.clone_from(&folder.collapsed_groups);
            self.sort_descending = folder.sort_descending;
        }
        if overrides.contains(Overrides::HIDDEN) {
            self.show_hidden = folder.show_hidden;
        }
        if overrides.contains(Overrides::WIDTHS) {
            self.column_widths = folder.column_widths;
            self.detail_columns = folder.detail_columns;
            self.property_column.clone_from(&folder.property_column);
        }
        // Scroll is always the folder's own: the global has no meaningful scroll.
        self.scroll = folder.scroll;
        self.saved_filter.clone_from(&folder.saved_filter);
        self
    }

    /// Which fields of `self` differ from `global` and must therefore be overridden.
    #[must_use]
    pub fn overrides_against(&self, global: &Self) -> Overrides {
        let base;
        let global = if self.purpose == 0 {
            global
        } else {
            base = global.clone().with_purpose(self.purpose);
            &base
        };
        let mut bits = Overrides::NONE;
        if self.mode != global.mode {
            bits = bits.union(Overrides::MODE);
        }
        if self.zoom != global.zoom {
            bits = bits.union(Overrides::ZOOM);
        }
        if self.sort_field != global.sort_field
            || self.group_field != global.group_field
            || self.collapsed_groups != global.collapsed_groups
            || self.secondary_sort != global.secondary_sort
            || self.sort_descending != global.sort_descending
        {
            bits = bits.union(Overrides::SORT);
        }
        if self.show_hidden != global.show_hidden {
            bits = bits.union(Overrides::HIDDEN);
        }
        if self.property_column != global.property_column
            || self.detail_columns != global.detail_columns
            || self.column_widths != global.column_widths
        {
            bits = bits.union(Overrides::WIDTHS);
        }
        bits
    }

    /// Whether this state differs from `other` in anything a save would record.
    #[must_use]
    pub fn differs(&self, other: &Self) -> bool {
        self.purpose != other.purpose
            || self.mode != other.mode
            || self.zoom != other.zoom
            || self.sort_field != other.sort_field
            || self.group_field != other.group_field
            || self.collapsed_groups != other.collapsed_groups
            || self.secondary_sort != other.secondary_sort
            || self.sort_descending != other.sort_descending
            || self.show_hidden != other.show_hidden
            || self.saved_filter != other.saved_filter
            || self.scroll != other.scroll
            || self.property_column != other.property_column
            || self.detail_columns != other.detail_columns
            || self.column_widths != other.column_widths
    }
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
            overrides: BTreeMap::new(),
            global: ViewState::default(),
            important: std::collections::BTreeSet::new(),
            important_policy: false,
            limit: limit.max(1),
            clock: 0,
        }
    }

    /// Replace the exact protected Home/XDG URI set, before importing entries.
    /// There can be at most Home plus eight user directories, all within the limit.
    /// Invalid policy updates leave the old policy untouched.
    pub fn set_important_paths(&mut self, paths: impl IntoIterator<Item = String>) -> bool {
        let paths: std::collections::BTreeSet<_> = paths.into_iter().collect();
        if paths.len() > 9 || paths.len() > self.limit {
            return false;
        }
        self.important = paths;
        self.important_policy = true;
        self.evict();
        true
    }

    fn tick(&mut self) -> u64 {
        if self.clock == u64::MAX {
            // Rebase ranks without changing ordering, including malicious/old timestamps.
            let mut ages: Vec<_> =
                self.entries.iter().map(|(path, state)| (state.used, path.clone())).collect();
            ages.sort();
            self.clock = 0;
            for (_, path) in ages {
                self.clock += 1;
                if let Some(state) = self.entries.get_mut(&path) {
                    state.used = self.clock;
                }
            }
        }
        self.clock += 1;
        self.clock
    }

    /// Read-only persistence snapshot: exporting must not count as a user visit.
    #[must_use]
    pub fn snapshot(&self) -> Vec<(String, ViewState, Overrides)> {
        self.entries
            .iter()
            .map(|(path, state)| (path.clone(), state.clone(), self.overrides_of(path)))
            .collect()
    }

    /// Import an existing observation without changing its recorded LRU age.
    /// Install the protected set first; imported override bits win over inference.
    pub fn import(&mut self, path: &str, state: ViewState, bits: Option<Overrides>) {
        let path = path.to_owned();
        self.clock = self.clock.max(state.used);
        let bits = bits.unwrap_or_else(|| state.overrides_against(&self.global));
        if bits.is_empty() {
            self.overrides.remove(&path);
        } else {
            self.overrides.insert(path.clone(), bits);
        }
        self.entries.insert(path, state);
        self.evict();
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
        let now = self.tick();
        if let Some(state) = self.entries.get_mut(folder.path) {
            state.used = now;
            // A folder that stored a non-overridden field copied the *old* global value;
            // replaying only its overrides on today's global keeps it current.
            let bits = self.overrides.get(folder.path).copied().unwrap_or(Overrides::NONE);
            let stored = state.clone();
            return self.global.clone().apply_overrides(&stored, bits);
        }
        // No entry of its own: the folder shows the global default with the nearest
        // ancestor's overrides applied on top (REQ-VIEW-002/003).
        let mut state = self.global.clone();
        if let Some((ancestor_path, ancestor)) = self.nearest_ancestor(folder.path) {
            let bits = self.overrides.get(ancestor_path).copied().unwrap_or(Overrides::NONE);
            state = state.apply_overrides(ancestor, bits);
        }
        // A different folder: the remembered scroll does not apply.
        state.scroll = None;
        state.collapsed_groups.clear();
        state.saved_filter = None;
        state.used = now;
        state
    }

    /// The closest remembered ancestor of `path`, with its path.
    fn nearest_ancestor(&self, path: &str) -> Option<(&String, &ViewState)> {
        let mut current = path;
        while let Some(cut) = current.rfind('/') {
            if cut == 0 {
                break;
            }
            current = if current.starts_with("file:///") && cut == "file://".len() {
                "file:///"
            } else {
                current.get(..cut).unwrap_or("/")
            };
            if let Some((key, state)) = self.entries.get_key_value(current) {
                return Some((key, state));
            }
            if current == "file:///" {
                break;
            }
        }
        None
    }

    /// Rebase on another preset without converting its defaults into manual
    /// settings. Keep explicit groups even if they match the new defaults.
    pub fn choose_purpose(&mut self, folder: &FolderKey<'_>, purpose: u8) -> ViewState {
        let mut current = self.resolve(folder);
        if purpose > 4 || current.purpose == purpose {
            return current;
        }
        let bits = self.overrides_of(folder.path).union(current.overrides_against(&self.global));
        current.purpose = purpose;
        let next = self.global.clone().apply_overrides(&current, bits);
        self.remember(folder, &next);
        if !bits.is_empty() && self.entries.contains_key(folder.path) {
            self.overrides.insert(folder.path.to_owned(), bits);
        }
        next
    }

    /// The global default every folder starts from.
    #[must_use]
    pub fn global(&self) -> &ViewState {
        &self.global
    }

    /// Which fields `path` overrides.
    #[must_use]
    pub fn overrides_of(&self, path: &str) -> Overrides {
        self.overrides.get(path).copied().unwrap_or(Overrides::NONE)
    }

    /// Change the global default (REQ-VIEW-003).
    ///
    /// Folders that never chose their own value follow it immediately; folders that did
    /// keep theirs.
    pub fn set_global(&mut self, global: &ViewState) {
        self.global = global.clone();
        self.global.scroll = None;
    }

    /// Record `state` for `folder` and evict if the store grew past its limit.
    pub fn remember(&mut self, folder: &FolderKey<'_>, state: &ViewState) {
        let now = self.tick();
        // Compatibility hints cannot grow an unbounded protected set. Production
        // installs the exact Home/XDG policy, which takes precedence over hints.
        if !self.important_policy
            && folder.important
            && !self.important.contains(folder.path)
            && self.important.len() >= self.limit.min(9)
        {
            return;
        }
        let mut stored = state.clone();
        stored.used = now;
        // Only the fields that differ from the global default are this folder's own.
        let mut bits = state.overrides_against(&self.global);
        if state.purpose != 0
            && let Some(old) = self.entries.get(folder.path)
        {
            let previous = self.overrides_of(folder.path);
            let mut comparison = state.clone();
            comparison.purpose = 0;
            let changed = comparison.overrides_against(old);
            for group in [Overrides::SORT, Overrides::WIDTHS] {
                if previous.contains(group) && !changed.contains(group) {
                    bits = bits.union(group);
                }
            }
        }
        if bits.is_empty() {
            self.overrides.remove(folder.path);
        } else {
            self.overrides.insert(folder.path.to_owned(), bits);
        }
        if !self.important_policy {
            if folder.important {
                self.important.insert(folder.path.to_owned());
            } else {
                self.important.remove(folder.path);
            }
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
    /// The protected set is bounded to the configured capacity. Therefore an
    /// overflowing store always has a non-protected victim, including after import.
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
            self.overrides.remove(&path);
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
                "{}:{{\"mode\":\"{}\",\"zoom\":{},\"sortField\":{},\"sortDescending\":{},\"secondarySort\":{},\"showHidden\":{},\"scroll\":{},\"used\":{}}}",
                json_string(path),
                match state.mode {
                    ViewMode::Icons => "icons",
                    ViewMode::Details => "details",
                    ViewMode::Tree => "tree",
                    ViewMode::Columns => "columns",
                    ViewMode::Gallery => "gallery",
                },
                state.zoom,
                state.sort_field,
                state.sort_descending,
                state.secondary_sort,
                state.show_hidden,
                state.scroll.map_or_else(
                    || "null".to_owned(),
                    |(id, offset)| format!("[{},{}]", id.0, offset)
                ),
                state.used,
            ));
        }
        out.push_str("}}");
        out
    }
}

/// Width one column needs for `text`, given the measured advance of the whole string.
///
/// Auto-fit (a double click on the divider) uses this: the column takes the width of its
/// widest cell plus padding, never less than [`MIN_COLUMN_WIDTH`].
#[must_use]
pub fn auto_fit_width(measured: f64, padding: f64) -> u16 {
    let wanted = (measured + padding).ceil();
    if !wanted.is_finite() || wanted <= 0.0 {
        return MIN_COLUMN_WIDTH;
    }
    // Around 128 screen widths: any sane measurement fits far below this.
    const LIMIT: f64 = 16_384.0;
    let width = num_traits::ToPrimitive::to_u16(&wanted.min(LIMIT)).unwrap_or(MIN_COLUMN_WIDTH);
    width.max(MIN_COLUMN_WIDTH)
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

    #[test]
    fn purpose_preserves_manual_columns_and_sort_across_profiles() {
        let mut store = ViewStore::new(12);
        let folder = key("/sample");
        let mut state = store.choose_purpose(&folder, 1);
        assert!(state.sort_descending);
        assert_eq!(state.column_widths[1], 100);
        state.column_widths[1] = 177;
        store.remember(&folder, &state);
        let mut code = store.choose_purpose(&folder, 3);
        assert_eq!(code.sort_field, 0);
        assert_eq!(code.column_widths[1], 177);
        code.sort_field = 2;
        code.sort_descending = true;
        store.remember(&folder, &code);
        let mut downloads = store.choose_purpose(&folder, 2);
        downloads.zoom = 48;
        store.remember(&folder, &downloads);
        let docs = store.choose_purpose(&folder, 4);
        assert_eq!(docs.sort_field, 2);
        assert!(docs.sort_descending);
        assert_eq!(docs.column_widths[1], 177);
        assert_eq!(store.resolve(&key("/other")).purpose, 0);
        assert_eq!(store.choose_purpose(&folder, 0).column_widths[1], 177);
    }

    fn key(path: &str) -> FolderKey<'_> {
        FolderKey { path, important: false }
    }

    #[test]
    fn folds_are_exact_folder_overrides() {
        let mut store = ViewStore::new(10);
        let mut view = ViewState {
            group_field: 2,
            collapsed_groups: vec!["suffix:txt".into()],
            ..ViewState::default()
        };
        let parent = key("/home/group");
        assert!(store.remember_if_changed(&parent, &view), "folding must dirty the parent view");
        assert_eq!(store.resolve(&parent).collapsed_groups, view.collapsed_groups);
        let child = store.resolve(&key("/home/group/child"));
        assert_eq!(child.group_field, 2);
        assert!(child.collapsed_groups.is_empty(), "descendants must not inherit hidden groups");
        view.collapsed_groups.clear();
        assert!(
            store.remember_if_changed(&parent, &view),
            "expanding the last group must dirty the view"
        );
        assert!(
            store.resolve(&parent).collapsed_groups.is_empty(),
            "expanded groups must stay visible on reopen"
        );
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
        assert!(
            store.remember_if_changed(&key("/a"), &changed),
            "a changed zoom must count as a write"
        );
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
        assert!(paths.contains(&"/c"), "the newest folder survives: {paths:?}");
        assert!(!paths.contains(&"/b"), "the least recently used one goes: {paths:?}");
    }

    #[test]
    fn an_empty_folder_list_encodes_as_empty_object() {
        let store = ViewStore::new(10);
        assert_eq!(store.encode(), "{\"views\":{}}");
        assert!(
            store.is_empty(),
            "new store with capacity 10 should be empty, encoded {}",
            store.encode()
        );
    }

    #[test]
    fn encoding_escapes_a_path_that_needs_it() {
        let mut store = ViewStore::new(10);
        store.remember(&key("/a/\"quoted\"\n"), &ViewState::default());
        let encoded = store.encode();
        assert!(
            encoded.contains("\\\""),
            "a quote in a path must be escaped in the JSON: {encoded}"
        );
        assert!(
            encoded.contains("\\n"),
            "a newline in a path must be escaped in the JSON: {encoded}"
        );
    }

    /// REQ-VIEW-003: a folder that never chose its own mode follows the global one.
    #[test]
    fn the_global_default_applies_to_untouched_folders() {
        let mut store = ViewStore::new(10);
        store.set_global(&ViewState { mode: ViewMode::Details, zoom: 32, ..ViewState::default() });
        let state = store.resolve(&key("/home/anna/work"));
        assert_eq!(state.mode, ViewMode::Details);
        assert_eq!(state.zoom, 32);
    }

    /// A folder that changed one field overrides only that field.
    #[test]
    fn a_folder_overrides_one_field_and_inherits_the_rest() {
        let mut store = ViewStore::new(10);
        store.set_global(&ViewState { mode: ViewMode::Details, zoom: 32, ..ViewState::default() });
        // This folder switches to icons but leaves the zoom alone.
        store.remember(
            &key("/a"),
            &ViewState { mode: ViewMode::Icons, zoom: 32, ..ViewState::default() },
        );
        assert_eq!(store.overrides_of("/a"), Overrides::MODE);
        assert_eq!(store.resolve(&key("/a")).mode, ViewMode::Icons);
        assert_eq!(store.resolve(&key("/a")).zoom, 32);
    }

    /// Changing the global must not disturb folders that chose their own value, but must
    /// move the ones that did not.
    #[test]
    fn changing_the_global_updates_untouched_folders_only() {
        let mut store = ViewStore::new(10);
        store.set_global(&ViewState { zoom: 32, ..ViewState::default() });
        store.remember(&key("/own"), &ViewState { zoom: 64, ..ViewState::default() });
        // A folder with no entry of its own follows the global.
        store.set_global(&ViewState { zoom: 48, ..ViewState::default() });
        assert_eq!(store.resolve(&key("/own")).zoom, 64, "an explicit choice survives");
        assert_eq!(store.resolve(&key("/other")).zoom, 48, "the default moved");
    }

    /// A folder that matches the global exactly stores no overrides at all.
    #[test]
    fn a_folder_matching_the_global_has_no_overrides() {
        let mut store = ViewStore::new(10);
        let global = ViewState { mode: ViewMode::Tree, ..ViewState::default() };
        store.set_global(&global);
        store.remember(&key("/same"), &global);
        assert!(
            store.overrides_of("/same").is_empty(),
            "a folder that only repeats the global state has no overrides"
        );
        assert_eq!(store.resolve(&key("/same")).mode, ViewMode::Tree);
    }

    /// A descendant with no entry inherits the ancestor's overrides, not its whole state.
    #[test]
    fn a_descendant_inherits_the_ancestors_overrides() {
        let mut store = ViewStore::new(10);
        store.set_global(&ViewState { zoom: 32, sort_field: 1, ..ViewState::default() });
        // The ancestor overrides the zoom only.
        store.remember(&key("/a"), &ViewState { zoom: 64, sort_field: 1, ..ViewState::default() });
        let inherited = store.resolve(&key("/a/b/c"));
        assert_eq!(inherited.zoom, 64, "the ancestor's choice comes through");
        assert_eq!(inherited.sort_field, 1, "the global sort still applies");
    }

    #[test]
    fn an_override_set_reports_its_bits() {
        let bits = Overrides::MODE.union(Overrides::HIDDEN);
        assert!(bits.contains(Overrides::MODE), "the union holds MODE: {bits:?}");
        assert!(bits.contains(Overrides::HIDDEN), "the union holds HIDDEN: {bits:?}");
        assert!(!bits.contains(Overrides::ZOOM), "an absent bit is not reported: {bits:?}");
        assert_eq!(Overrides::from_bits(bits.bits()), bits);
    }

    #[test]
    fn canonical_uri_descendant_inherits_root_without_raw_name_collision() {
        let mut store = ViewStore::default();
        let root = ViewState { zoom: 64, ..ViewState::default() };
        store.remember(&FolderKey { path: "file:///", important: true }, &root);
        assert_eq!(
            store.resolve(&FolderKey { path: "file:///tmp/raw-%FF/child", important: false }).zoom,
            64
        );
    }

    #[test]
    fn exact_places_survive_6000_home_descendants_under_the_hard_limit() {
        let mut store = ViewStore::default();
        assert!(
            store.set_important_paths(["file:///home/user".into(), "file:///mnt/Documents".into()]),
            "important paths /home/user and /mnt/Documents were not accepted"
        );
        store.remember(&key("file:///home/user"), &ViewState::default());
        store.remember(&key("file:///mnt/Documents"), &ViewState::default());
        for index in 0..6000 {
            store.remember(
                &key(&format!("file:///home/user/sub-{index:04}")),
                &ViewState::default(),
            );
        }
        assert_eq!(store.len(), DEFAULT_LIMIT);
        let paths = store.paths();
        assert!(
            paths.contains(&"file:///home/user") && paths.contains(&"file:///mnt/Documents"),
            "important places must survive the LRU pressure: omitted from {paths:?}"
        );
        assert!(
            !paths.contains(&"file:///home/user/sub-0000"),
            "ordinary descendants are still evicted: present in {paths:?}"
        );
    }
    #[test]
    fn export_import_preserves_age_and_does_not_visit_every_entry() {
        let mut store = ViewStore::new(2);
        store.remember(&key("/z"), &ViewState::default());
        store.remember(&key("/a"), &ViewState::default());
        let _ = store.resolve(&key("/z"));
        let before = store.snapshot();
        assert_eq!(store.snapshot(), before);
        let mut restored = ViewStore::new(2);
        assert!(restored.set_important_paths([]), "an empty important list is valid");
        for (path, state, bits) in before {
            restored.import(&path, state, Some(bits));
        }
        for candidate in [&mut store, &mut restored] {
            candidate.remember(&key("/new"), &ViewState::default());
            assert!(
                candidate.paths().contains(&"/z"),
                "the recently resolved folder survives the import: {:?}",
                candidate.paths()
            );
            assert!(
                !candidate.paths().contains(&"/a"),
                "the least recently used folder is evicted: {:?}",
                candidate.paths()
            );
        }
    }
    #[test]
    fn import_protects_old_places_and_policy_can_change_without_touching_age() {
        let mut store = ViewStore::new(3);
        assert!(
            store.set_important_paths(["/home".into(), "/external/Documents".into()]),
            "two important places are accepted"
        );
        for (path, used) in [("/home", 1), ("/external/Documents", 2), ("/a", 10), ("/b", 20)] {
            store.import(path, ViewState { used, ..ViewState::default() }, None);
        }
        assert_eq!(store.paths(), vec!["/b", "/external/Documents", "/home"]);
        let ages = store.snapshot();
        assert!(
            store.set_important_paths(["/home".into(), "/new/Documents".into()]),
            "the policy can be replaced while the store is full"
        );
        assert_eq!(store.snapshot(), ages);
        store.remember(&key("/new/Documents"), &ViewState::default());
        assert!(
            !store.paths().contains(&"/external/Documents"),
            "a replaced important place becomes evictable: {:?}",
            store.paths()
        );
        assert!(store.paths().contains(&"/new/Documents"), "the new important place is kept");
        assert!(
            !store.set_important_paths((0..10).map(|i| format!("/{i}"))),
            "more important places than the limit is refused"
        );
        assert_eq!(store.len(), 3);
    }
    #[test]
    fn maximum_persisted_clock_rebases_without_losing_recency() {
        let mut store = ViewStore::new(2);
        store.import("/old", ViewState { used: u64::MAX, ..ViewState::default() }, None);
        store.import("/touched", ViewState { used: 1, ..ViewState::default() }, None);
        let _ = store.resolve(&key("/touched"));
        store.remember(&key("/new"), &ViewState::default());
        assert!(
            store.paths().contains(&"/touched"),
            "a rebased clock keeps the recently resolved folder: {:?}",
            store.paths()
        );
        assert!(
            !store.paths().contains(&"/old"),
            "the oldest folder is still evicted after the rebase: {:?}",
            store.paths()
        );
    }

    /// REQ-VIEW-031: widths are stored with the folder, so reopening it restores them.
    #[test]
    fn column_widths_round_trip_with_the_folder() {
        let mut choices = ViewStore::new(10);
        let a = key("file:///a");
        let b = key("file:///b");
        let mut state = choices.resolve(&a);
        state.detail_columns = [true, false];
        state.property_column = "field:year".into();
        choices.remember_if_changed(&a, &state);
        assert_eq!(choices.resolve(&b).detail_columns, [false, false]);
        assert!(choices.resolve(&b).property_column.is_empty(), "property escaped folder");
        state.property_column = "uid".into();
        state.detail_columns = [false, true];
        choices.remember_if_changed(&b, &state);
        assert_eq!(choices.resolve(&a).detail_columns, [true, false]);
        assert_eq!(choices.resolve(&b).detail_columns, [false, true]);
        assert_eq!(choices.resolve(&a).property_column, "field:year");
        assert_eq!(choices.resolve(&b).property_column, "uid");

        let mut store = ViewStore::new(10);
        let state = ViewState { column_widths: [320, 90, 140, 60], ..ViewState::default() };
        store.remember(&key("/a"), &state);
        assert_eq!(store.resolve(&key("/a")).column_widths, [320, 90, 140, 60]);
    }

    /// Widths take part in the override scheme, so a folder that only changed them still
    /// follows the global for everything else.
    #[test]
    fn widths_are_an_override_like_any_other_field() {
        let mut store = ViewStore::new(10);
        store.set_global(&ViewState { zoom: 48, ..ViewState::default() });
        let own = ViewState { zoom: 48, column_widths: [400, 0, 0, 0], ..ViewState::default() };
        store.remember(&key("/a"), &own);
        assert_eq!(store.overrides_of("/a"), Overrides::WIDTHS);
        let resolved = store.resolve(&key("/a"));
        assert_eq!(resolved.column_widths, [400, 0, 0, 0]);
        assert_eq!(resolved.zoom, 48, "the global zoom still applies");
    }

    /// A descendant inherits the ancestor's widths, because they are overrides.
    #[test]
    fn a_subfolder_inherits_the_ancestors_widths() {
        let mut store = ViewStore::new(10);
        let parent = ViewState { column_widths: [300, 80, 0, 0], ..ViewState::default() };
        store.remember(&key("/a"), &parent);
        assert_eq!(store.resolve(&key("/a/b/c")).column_widths, [300, 80, 0, 0]);
    }

    /// The stored width must come back after the folder is closed and reopened, which is
    /// the whole point of remembering it.
    #[test]
    fn a_width_survives_navigation_away_and_back() {
        let mut store = ViewStore::new(10);
        let state = ViewState { column_widths: [512, 120, 180, 64], ..ViewState::default() };
        store.remember(&key("/a"), &state);
        // Navigate elsewhere, then back.
        let _ = store.resolve(&key("/b"));
        assert_eq!(store.resolve(&key("/a")).column_widths, [512, 120, 180, 64]);
    }

    #[test]
    fn auto_fit_never_returns_less_than_the_minimum() {
        assert_eq!(auto_fit_width(10.0, 8.0), MIN_COLUMN_WIDTH);
        assert_eq!(auto_fit_width(0.0, 0.0), MIN_COLUMN_WIDTH);
        // A normal measurement plus padding becomes the width.
        assert_eq!(auto_fit_width(100.0, 16.0), 116);
    }

    #[test]
    fn auto_fit_handles_a_silly_measurement_without_wrapping() {
        assert_eq!(auto_fit_width(100.01, 0.0), 101);
        assert_eq!(auto_fit_width(65536.0, 0.0), 16384);
        // A NaN or an enormous value must not produce a tiny column through an overflow.
        assert_eq!(auto_fit_width(f64::NAN, 8.0), MIN_COLUMN_WIDTH);
        assert!(
            auto_fit_width(1.0e9, 8.0) >= MIN_COLUMN_WIDTH,
            "an enormous measurement must clamp to at least the minimum width"
        );
        assert_eq!(auto_fit_width(-50.0, 8.0), MIN_COLUMN_WIDTH);
    }
}
