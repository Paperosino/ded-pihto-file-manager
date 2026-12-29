//! Flattening a lazily-loaded directory tree (docs/spec/12-views.md §5, REQ-VIEW-040/042).
//!
//! Tree mode shows a flat list of rows, but only the rows whose ancestors are open. The
//! list is built from whatever has been loaded so far: a collapsed node contributes one
//! row and nothing underneath, and a node whose children have not arrived yet contributes
//! a placeholder row marked as loading. Nothing here walks the filesystem — the caller
//! supplies children per directory and asks for more only when a node is opened, which is
//! what REQ-VIEW-042 means by "must not scan recursively".
use std::collections::BTreeMap;

use crate::{EntryId, EntryName, Uri};

/// One row of the flattened tree.
///
/// ```
/// use hics_fm_core::{EntryId, TreeState, Uri};
/// let root = Uri::from_absolute_bytes(b"/work").unwrap();
/// let mut tree = TreeState::new(root.clone(), vec![(EntryId(1), "src".into(), true)]);
/// let src = root.join(b"src").unwrap();
/// assert!(tree.begin_expand(&src));
/// tree.set_children(&src, vec![(EntryId(2), "main.rs".into(), false)]);
/// let rows = tree.rows(&root);
/// let file: &hics_fm_core::TreeRow<'_> = &rows[1];
/// assert_eq!(file.parent, src);
/// assert_eq!(file.depth, 1);
/// assert!(!file.directory);
/// ```
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TreeRow<'a> {
    /// The entry this row shows.
    pub id: EntryId,
    /// Folder that holds it.
    pub parent: Uri,
    /// Exact child URI, independent of its display name.
    pub uri: Uri,
    /// Display text borrows the raw name unless escaping is necessary.
    pub name: std::borrow::Cow<'a, str>,
    /// Depth below the root, for indentation.
    pub depth: u16,
    /// Whether it is a directory, which decides if it can be opened at all.
    pub directory: bool,
    /// Whether it is currently open.
    pub expanded: bool,
    /// Whether children were requested and have not arrived yet.
    pub loading: bool,
    /// Whether a directory's children were loaded and turned out to be none.
    pub empty: bool,
    /// Loading failed; distinct from a successfully loaded empty directory.
    pub failed: bool,
}

/// Children of one directory, as far as they are known.
#[derive(Clone, Debug, Default)]
struct Node {
    children: Vec<(EntryId, EntryName, bool)>,
    /// Requested but not yet delivered.
    loading: bool,
    /// Delivered and empty.
    loaded_empty: bool,
    /// A failed request remains visible until an explicit retry.
    failed: bool,
}

/// Tree state: which folders are open and what has been loaded.
///
/// Restore an expanded directory after a rebuild and surface a failed reload.
///
/// ```
/// use hics_fm_core::{EntryId, EntryName, TreeRow, TreeState, Uri};
/// let root = Uri::parse("file:///docs").unwrap();
/// let dir = root.join(b"a").unwrap();
/// let mut tree = TreeState::new(root.clone(), vec![(EntryId(1), "a".into(), true)]);
/// assert!(tree.begin_expand(&dir));
/// assert!(tree.rows(&root)[0].loading);
/// tree.set_children(&dir, vec![(EntryId(2), "b".into(), false)]);
/// assert_eq!(tree.loaded_entry_count(), 2);
/// let rows: Vec<TreeRow<'_>> = tree.rows(&root);
/// let child = &rows[1];
/// assert_eq!(child.id, EntryId(2));
/// assert_eq!(child.parent, dir);
/// assert_eq!(child.uri, dir.join(b"b").unwrap());
/// assert_eq!(child.name, "b");
/// assert_eq!(child.depth, 1);
/// assert!(!child.directory && !child.expanded);
/// assert_eq!(tree.expanded_paths(&root), vec!["a"]);
/// let saved = tree.expanded_uris();
/// tree.collapse(&dir);
/// assert!(!tree.is_expanded(&dir));
/// let name = EntryName::new(b"a".to_vec()).unwrap();
/// let mut rebuilt = TreeState::new_raw(root.clone(), vec![(EntryId(1), name, true)]);
/// rebuilt.restore_expanded(&saved);
/// assert!(rebuilt.is_expanded(&dir));
/// rebuilt.set_failed(&dir);
/// assert!(rebuilt.rows(&root)[0].failed);
/// assert!(rebuilt.begin_expand(&dir));
/// rebuilt.set_children_raw(&dir, vec![]);
/// assert!(rebuilt.rows(&root)[0].empty);
/// ```
#[derive(Debug, Default)]
pub struct TreeState {
    nodes: BTreeMap<String, Node>,
    expanded: std::collections::BTreeSet<String>,
}

impl TreeState {
    /// A tree with `root`'s children known and everything collapsed.
    ///
    /// ```
    /// use hics_fm_core::{EntryId, TreeState, Uri};
    /// let root = Uri::from_absolute_bytes(b"/work").unwrap();
    /// let tree = TreeState::new(root.clone(), vec![(EntryId(1), "src".into(), true)]);
    /// let rows = tree.rows(&root);
    /// assert_eq!(rows.len(), 1);
    /// assert!(rows[0].directory && !rows[0].expanded);
    /// ```
    #[must_use]
    pub fn new(root: Uri, children: Vec<(EntryId, String, bool)>) -> Self {
        Self::new_raw(
            root,
            children
                .into_iter()
                .filter_map(|(id, name, directory)| {
                    EntryName::new(name.into_bytes()).ok().map(|name| (id, name, directory))
                })
                .collect(),
        )
    }

    /// Create a tree from exact directory-entry bytes, never display text.
    ///
    /// ```
    /// use hics_fm_core::{EntryId, TreeState, Uri};
    /// let root = Uri::from_absolute_bytes(b"/work").unwrap();
    /// let name = hics_fm_core::EntryName::new(b"raw-\xff".to_vec()).unwrap();
    /// let tree = TreeState::new_raw(root.clone(), vec![(EntryId(7), name, false)]);
    /// assert_eq!(tree.rows(&root)[0].uri, root.join(b"raw-\xff").unwrap());
    /// ```
    #[must_use]
    pub fn new_raw(root: Uri, children: Vec<(EntryId, EntryName, bool)>) -> Self {
        let mut state = Self::default();
        state.nodes.insert(
            root.to_string(),
            Node { children, loading: false, loaded_empty: false, failed: false },
        );
        state
    }

    /// Entries retained across all loaded directories, including collapsed ones.
    ///
    /// ```
    /// use hics_fm_core::{EntryId, TreeState, Uri};
    /// let root = Uri::from_absolute_bytes(b"/work").unwrap();
    /// let mut tree = TreeState::new(root.clone(), vec![(EntryId(1), "src".into(), true)]);
    /// let src = root.join(b"src").unwrap();
    /// assert!(tree.begin_expand(&src));
    /// tree.set_children(&src, vec![(EntryId(2), "main.rs".into(), false)]);
    /// tree.collapse(&src);
    /// assert_eq!(tree.rows(&root).len(), 1);
    /// assert_eq!(tree.loaded_entry_count(), 2);
    /// ```
    #[must_use]
    pub fn loaded_entry_count(&self) -> usize {
        self.nodes.values().map(|node| node.children.len()).sum()
    }

    /// Whether `uri` is open.
    ///
    /// ```
    /// use hics_fm_core::{EntryId, TreeState, Uri};
    /// let root = Uri::from_absolute_bytes(b"/work").unwrap();
    /// let mut tree = TreeState::new(root.clone(), vec![(EntryId(1), "src".into(), true)]);
    /// let src = root.join(b"src").unwrap();
    /// assert!(!tree.is_expanded(&src));
    /// assert!(tree.begin_expand(&src));
    /// assert!(tree.is_expanded(&src));
    /// ```
    #[must_use]
    pub fn is_expanded(&self, uri: &Uri) -> bool {
        self.expanded.contains(uri.as_str())
    }

    /// Mark the children of `uri` as loading and return whether a request is needed.
    ///
    /// Opening a node asks for its children only once: a second open while the first
    /// request is in flight must not queue another, or a slow filesystem would produce a
    /// request storm.
    ///
    /// ```
    /// use hics_fm_core::{EntryId, TreeState, Uri};
    /// let root = Uri::from_absolute_bytes(b"/work").unwrap();
    /// let mut tree = TreeState::new(root.clone(), vec![(EntryId(1), "src".into(), true)]);
    /// let src = root.join(b"src").unwrap();
    /// assert!(tree.begin_expand(&src));
    /// assert!(!tree.begin_expand(&src));
    /// assert!(tree.rows(&root)[0].loading);
    /// ```
    pub fn begin_expand(&mut self, uri: &Uri) -> bool {
        let key = uri.to_string();
        self.expanded.insert(key.clone());
        let node = self.nodes.entry(key).or_default();
        if node.loading || !node.children.is_empty() || node.loaded_empty {
            return false;
        }
        node.failed = false;
        node.loading = true;
        true
    }

    /// Collapse `uri`; its loaded children stay cached.
    ///
    /// ```
    /// use hics_fm_core::{EntryId, TreeState, Uri};
    /// let root = Uri::from_absolute_bytes(b"/work").unwrap();
    /// let mut tree = TreeState::new(root.clone(), vec![(EntryId(1), "src".into(), true)]);
    /// let src = root.join(b"src").unwrap();
    /// assert!(tree.begin_expand(&src));
    /// tree.set_children(&src, vec![(EntryId(2), "main.rs".into(), false)]);
    /// tree.collapse(&src);
    /// assert!(!tree.is_expanded(&src));
    /// assert!(!tree.begin_expand(&src));
    /// assert_eq!(tree.rows(&root)[1].id, EntryId(2));
    /// ```
    pub fn collapse(&mut self, uri: &Uri) {
        self.expanded.remove(uri.as_str());
    }

    /// Deliver a node's children (REQ-VIEW-040: arriving later, not blocking).
    ///
    /// ```
    /// use hics_fm_core::{EntryId, TreeState, Uri};
    /// let root = Uri::from_absolute_bytes(b"/work").unwrap();
    /// let mut tree = TreeState::new(root.clone(), vec![(EntryId(1), "src".into(), true)]);
    /// let src = root.join(b"src").unwrap();
    /// assert!(tree.begin_expand(&src));
    /// tree.set_children(&src, vec![]);
    /// let rows = tree.rows(&root);
    /// assert!(rows[0].empty && !rows[0].loading && !rows[0].failed);
    /// ```
    pub fn set_children(&mut self, uri: &Uri, children: Vec<(EntryId, String, bool)>) {
        self.set_children_raw(
            uri,
            children
                .into_iter()
                .filter_map(|(id, name, directory)| {
                    EntryName::new(name.into_bytes()).ok().map(|name| (id, name, directory))
                })
                .collect(),
        );
    }

    /// Deliver real listing identities, raw names and type flags at any depth.
    ///
    /// ```
    /// use hics_fm_core::{EntryId, TreeState, Uri};
    /// let root = Uri::from_absolute_bytes(b"/work").unwrap();
    /// let mut tree = TreeState::new(root.clone(), vec![(EntryId(1), "src".into(), true)]);
    /// let src = root.join(b"src").unwrap();
    /// assert!(tree.begin_expand(&src));
    /// let name = hics_fm_core::EntryName::new(b"data-\xfe".to_vec()).unwrap();
    /// tree.set_children_raw(&src, vec![(EntryId(8), name, false)]);
    /// let rows = tree.rows(&root);
    /// assert_eq!(rows[1].id, EntryId(8));
    /// assert_eq!(rows[1].uri, src.join(b"data-\xfe").unwrap());
    /// ```
    pub fn set_children_raw(&mut self, uri: &Uri, children: Vec<(EntryId, EntryName, bool)>) {
        let node = self.nodes.entry(uri.to_string()).or_default();
        node.loaded_empty = children.is_empty();
        node.children = children;
        node.loading = false;
        node.failed = false;
    }

    /// Record that loading `uri` failed; the row stops showing a spinner.
    ///
    /// ```
    /// use hics_fm_core::{EntryId, TreeState, Uri};
    /// let root = Uri::from_absolute_bytes(b"/work").unwrap();
    /// let mut tree = TreeState::new(root.clone(), vec![(EntryId(1), "src".into(), true)]);
    /// let src = root.join(b"src").unwrap();
    /// assert!(tree.begin_expand(&src));
    /// tree.set_failed(&src);
    /// assert!(tree.rows(&root)[0].failed);
    /// assert!(!tree.is_expanded(&src));
    /// assert!(tree.begin_expand(&src));
    /// assert!(!tree.rows(&root)[0].failed);
    /// ```
    pub fn set_failed(&mut self, uri: &Uri) {
        self.expanded.remove(uri.as_str());
        let node = self.nodes.entry(uri.to_string()).or_default();
        node.loading = false;
        node.failed = true;
    }

    /// The flat list of visible rows under `root`.
    ///
    /// Order follows the loaded children lists; a collapsed node stops the walk, so the
    /// cost is proportional to what is visible, not to the size of the tree.
    ///
    /// ```
    /// use hics_fm_core::{EntryId, TreeState, Uri};
    /// let root = Uri::from_absolute_bytes(b"/work").unwrap();
    /// let mut tree = TreeState::new(root.clone(), vec![(EntryId(1), "src".into(), true)]);
    /// let src = root.join(b"src").unwrap();
    /// assert!(tree.begin_expand(&src));
    /// tree.set_children(&src, vec![(EntryId(2), "main.rs".into(), false)]);
    /// let rows = tree.rows(&root);
    /// assert_eq!(rows.iter().map(|r| r.depth).collect::<Vec<_>>(), [0, 1]);
    /// tree.collapse(&src);
    /// assert_eq!(tree.rows(&root).len(), 1);
    /// ```
    #[must_use]
    pub fn rows(&self, root: &Uri) -> Vec<TreeRow<'_>> {
        let mut rows = Vec::new();
        self.walk(root, 0, &mut rows, 0);
        rows
    }

    fn walk<'a>(&'a self, parent: &Uri, depth: u16, rows: &mut Vec<TreeRow<'a>>, guard: u32) {
        // A symlink cycle or a corrupt cache could make the tree infinitely deep; the
        // guard keeps rendering bounded instead of hanging the interface.
        if guard > 4096 {
            return;
        }
        let Some(node) = self.nodes.get(parent.as_str()) else { return };
        for (id, name, directory) in &node.children {
            let Ok(child) = parent.join(name.as_bytes()) else { continue };
            let expanded = self.expanded.contains(child.as_str());
            let (loading, empty) = match self.nodes.get(child.as_str()) {
                Some(child_node) if *directory => {
                    (child_node.loading && expanded, child_node.loaded_empty && expanded)
                },
                _ => (false, false),
            };
            let failed = self.nodes.get(child.as_str()).is_some_and(|node| node.failed);
            // PERF: uri/clone_1m. Only recursive calls need a second child handle.
            let descend = (expanded && *directory).then(|| child.clone());
            rows.push(TreeRow {
                id: *id,
                parent: parent.clone(),
                uri: child,
                name: name.display_one_line(),
                depth,
                directory: *directory,
                expanded,
                loading,
                empty,
                failed,
            });
            if let Some(child) = descend {
                self.walk(&child, depth.saturating_add(1), rows, guard + 1);
            }
        }
    }

    /// Every open folder, so it can be restored on the next visit (REQ-VIEW-041).
    ///
    /// ```
    /// use hics_fm_core::{EntryId, TreeState, Uri};
    /// let root = Uri::from_absolute_bytes(b"/work").unwrap();
    /// let mut tree = TreeState::new(root.clone(), vec![(EntryId(1), "src".into(), true)]);
    /// let src = root.join(b"src").unwrap();
    /// assert!(tree.begin_expand(&src));
    /// assert_eq!(tree.expanded_uris(), vec![src.clone()]);
    /// tree.collapse(&src);
    /// assert!(tree.expanded_uris().is_empty());
    /// ```
    #[must_use]
    pub fn expanded_uris(&self) -> Vec<Uri> {
        // The keys are the URI's text form (`file://…`), so they parse back with `parse`,
        // not with the path-only constructor.
        self.expanded.iter().filter_map(|text| Uri::parse(text).ok()).collect()
    }

    /// Re-open folders recorded by [`TreeState::expanded_uris`].
    ///
    /// ```
    /// use hics_fm_core::{EntryId, TreeState, Uri};
    /// let root = Uri::from_absolute_bytes(b"/work").unwrap();
    /// let mut tree = TreeState::new(root.clone(), vec![(EntryId(1), "src".into(), true)]);
    /// let src = root.join(b"src").unwrap();
    /// assert!(tree.begin_expand(&src));
    /// tree.set_children(&src, vec![(EntryId(2), "main.rs".into(), false)]);
    /// let saved = tree.expanded_uris();
    /// tree.collapse(&src);
    /// tree.restore_expanded(&saved);
    /// assert!(tree.is_expanded(&src));
    /// assert_eq!(tree.rows(&root).len(), 2);
    /// ```
    pub fn restore_expanded(&mut self, uris: &[Uri]) {
        self.expanded = uris.iter().map(Uri::to_string).collect();
    }

    /// Which descendants of `root` are open, in order, as paths relative to it.
    ///
    /// The caller stores paths rather than identities: a row identity is valid only for one
    /// listing, so remembering it across sessions would restore nothing.
    ///
    /// ```
    /// use hics_fm_core::{EntryId, TreeState, Uri};
    /// let root = Uri::from_absolute_bytes(b"/work").unwrap();
    /// let mut tree = TreeState::new(root.clone(), vec![(EntryId(1), "src".into(), true)]);
    /// let src = root.join(b"src").unwrap();
    /// assert!(tree.begin_expand(&src));
    /// assert!(tree.begin_expand(&src.join(b"bin").unwrap()));
    /// assert_eq!(tree.expanded_paths(&root), ["src", "src/bin"]);
    /// ```
    #[must_use]
    pub fn expanded_paths(&self, root: &Uri) -> Vec<String> {
        let root_text = root.as_str();
        self.expanded
            .iter()
            .filter_map(|text| {
                let rest = text.strip_prefix(root_text)?;
                Some(rest.trim_start_matches('/').to_owned())
            })
            .filter(|rest| !rest.is_empty())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a URI the way the folder model does: a `file://` scheme plus an absolute path.
    fn uri(text: &str) -> Uri {
        Uri::parse(&format!("file://{text}"))
            .unwrap_or_else(|_| Uri::parse("file:///").unwrap_or_else(|_| never()))
    }

    /// A URI the grammar cannot reject; reaching it means the grammar is broken.
    fn never() -> Uri {
        std::process::abort()
    }

    fn tree() -> (Uri, TreeState) {
        let root = uri("/root");
        // a/ , b.txt, c/
        let state = TreeState::new(
            root.clone(),
            vec![
                (EntryId(1), "a".to_owned(), true),
                (EntryId(2), "b.txt".to_owned(), false),
                (EntryId(3), "c".to_owned(), true),
            ],
        );
        (root, state)
    }

    /// The real request storm: collapse and re-open while the first load is still in
    /// flight. The `expanded` set cannot help here, only the loading flag can.
    #[test]
    fn reopening_while_still_loading_does_not_queue_a_second_request() {
        let (_root, mut state) = tree();
        let folder = uri("/root/a");
        assert!(state.begin_expand(&folder), "the first open requests children");
        state.collapse(&folder);
        assert!(
            !state.begin_expand(&folder),
            "the request is still in flight, so re-opening must not queue another"
        );
    }

    /// REQ-VIEW-042: with nothing expanded only the root's children appear — no recursion.
    #[test]
    fn a_collapsed_tree_shows_only_the_first_level() {
        let (root, state) = tree();
        let rows = state.rows(&root);
        assert_eq!(rows.len(), 3, "root with three children and nothing open: {rows:?}");
        assert!(
            rows.iter().all(|row| row.depth == 0),
            "a collapsed tree must not show grandchildren: {rows:?}"
        );
    }

    /// REQ-VIEW-040: opening a node returns "request needed" and shows a loading row, and
    /// a second open does not queue another request.
    #[test]
    fn opening_a_node_requests_children_exactly_once() -> Result<(), &'static str> {
        let (root, mut state) = tree();
        let folder = uri("/root/a");
        assert!(state.begin_expand(&folder), "the first open requests children");
        assert!(!state.begin_expand(&folder), "no second request while loading");
        let rows = state.rows(&root);
        let row = rows.iter().find(|row| row.name == "a").ok_or("the folder row")?;
        assert!(row.expanded, "the requested node is open: {row:?}");
        assert!(row.loading, "the row shows that it is loading");
        assert_eq!(rows.len(), 3, "no children have arrived, so no extra rows");
        Ok(())
    }

    #[test]
    fn delivered_children_appear_under_the_open_node() -> Result<(), &'static str> {
        let (root, mut state) = tree();
        let folder = uri("/root/a");
        state.begin_expand(&folder);
        state.set_children(&folder, vec![(EntryId(10), "inner.txt".to_owned(), false)]);
        let rows = state.rows(&root);
        assert_eq!(rows.len(), 4);
        let inner = rows.iter().find(|row| row.name == "inner.txt").ok_or("the child row")?;
        assert_eq!(inner.depth, 1, "the child sits one level under the root: {inner:?}");
        Ok(())
    }

    #[test]
    fn collapsing_hides_children_and_caches_them() {
        let (root, mut state) = tree();
        let folder = uri("/root/a");
        state.begin_expand(&folder);
        state.set_children(&folder, vec![(EntryId(10), "inner.txt".to_owned(), false)]);
        state.collapse(&folder);
        let rows = state.rows(&root);
        assert_eq!(rows.len(), 3, "the child is hidden");
        // Re-opening needs no new request: the children are cached.
        assert!(!state.begin_expand(&folder), "cached children mean no request");
        assert_eq!(state.rows(&root).len(), 4);
    }

    #[test]
    fn an_empty_folder_reports_empty_and_does_not_reload() -> Result<(), &'static str> {
        let (root, mut state) = tree();
        let folder = uri("/root/c");
        state.begin_expand(&folder);
        state.set_children(&folder, Vec::new());
        let row =
            state.rows(&root).into_iter().find(|row| row.name == "c").ok_or("the folder row")?;
        assert!(row.empty, "the user should see that it is empty, not a spinner");
        assert!(!row.loading, "a loaded empty folder must stop the spinner: {row:?}");
        assert!(!state.begin_expand(&folder), "an empty folder is not re-requested");
        Ok(())
    }

    /// A failed load must stop the spinner, otherwise the row claims to be working forever.
    #[test]
    fn a_failed_load_stops_the_spinner() -> Result<(), &'static str> {
        let (root, mut state) = tree();
        let folder = uri("/root/a");
        state.begin_expand(&folder);
        state.set_failed(&folder);
        let row =
            state.rows(&root).into_iter().find(|row| row.name == "a").ok_or("the folder row")?;
        assert!(!row.loading, "a failed load must stop the spinner: {row:?}");
        Ok(())
    }

    /// REQ-VIEW-041: the set of open folders can be stored and restored.
    #[test]
    fn expansion_state_survives_a_round_trip() {
        let (root, mut state) = tree();
        let folder = uri("/root/a");
        state.begin_expand(&folder);
        let saved = state.expanded_uris();
        let mut restored = TreeState::new(root.clone(), vec![(EntryId(1), "a".to_owned(), true)]);
        restored.restore_expanded(&saved);
        assert!(restored.is_expanded(&folder), "the saved expansion set must reopen the folder");
    }

    /// Stored paths are relative to the root, because row identities do not survive a
    /// re-listing and a full URI would break when the tree is opened elsewhere.
    #[test]
    fn expansion_paths_are_relative_to_the_root() {
        let (root, mut state) = tree();
        state.begin_expand(&uri("/root/a"));
        state.begin_expand(&uri("/root/a/deep"));
        let mut paths = state.expanded_paths(&root);
        paths.sort();
        assert_eq!(paths, vec!["a", "a/deep"]);
    }

    /// A single component of the URI grammar must not be able to escape: a child named
    /// `..` would otherwise address the parent.
    #[test]
    fn a_child_named_dot_dot_cannot_address_the_parent() {
        let (root, mut state) = tree();
        let folder = uri("/root/a");
        state.begin_expand(&folder);
        state.set_children(&folder, vec![(EntryId(20), "..".to_owned(), true)]);
        // Whatever `child_uri` does, the flattened row must not reach the root's parent.
        for row in state.rows(&root) {
            assert!(
                !row.parent.to_string().ends_with("/.."),
                "a row must not be anchored at a traversal name: {row:?}"
            );
        }
    }
    #[test]
    fn projection_borrows_plain_names_and_owns_only_escaped_text()
    -> Result<(), Box<dyn std::error::Error>> {
        use std::borrow::Cow;
        let root = Uri::from_absolute_bytes(b"/root")?;
        let ordinary = EntryName::new(b"regular.txt".to_vec())?;
        let original = ordinary.as_bytes().as_ptr();
        let state = TreeState::new_raw(
            root.clone(),
            vec![
                (EntryId(1), ordinary, false),
                (EntryId(2), EntryName::new(vec![0xff, b'\n'])?, false),
            ],
        );
        let rows = state.rows(&root);
        let [plain, escaped] = rows.as_slice() else {
            return Err("wrong row count".into());
        };
        assert!(matches!(plain.name, Cow::Borrowed(_)), "plain display allocated");
        assert_eq!(plain.name.as_ptr(), original);
        assert!(matches!(escaped.name, Cow::Owned(_)), "escaped bytes must have separate storage");
        assert_eq!(escaped.uri.local_bytes(), b"/root/\xff\n");
        Ok(())
    }

    #[test]
    fn raw_nested_directories_keep_exact_uri_and_can_be_expanded()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = Uri::from_absolute_bytes(b"/root")?;
        let raw = EntryName::new(b"raw-\xff\n".to_vec())?;
        let mut state = TreeState::new_raw(root.clone(), vec![(EntryId(7), raw, true)]);
        let row = state.rows(&root).into_iter().next().ok_or("root row")?;
        assert_eq!(row.uri.local_bytes(), b"/root/raw-\xff\n");
        assert!(
            !row.name.contains('\n'),
            "the display name must not keep the raw newline: {row:?}"
        );
        let row_uri = row.uri;
        assert!(state.begin_expand(&row_uri), "a raw-named directory must be expandable");
        state.set_children_raw(
            &row_uri,
            vec![(EntryId(8), EntryName::new(b"nested".to_vec())?, true)],
        );
        let nested = state.rows(&root).into_iter().find(|r| r.depth == 1).ok_or("nested row")?;
        assert!(nested.directory, "the nested raw entry is a directory: {nested:?}");
        let nested_uri = nested.uri;
        assert!(state.begin_expand(&nested_uri), "the nested raw directory must be expandable");
        state.set_children_raw(
            &nested_uri,
            vec![(EntryId(9), EntryName::new(b"file".to_vec())?, false)],
        );
        let leaf = state.rows(&root).into_iter().find(|r| r.depth == 2).ok_or("leaf row")?;
        assert_eq!(leaf.uri.local_bytes(), b"/root/raw-\xff\n/nested/file");
        state.collapse(&row_uri);
        assert_eq!(state.rows(&root).len(), 1);
        assert!(!state.begin_expand(&row_uri), "the collapsed children are cached, so no reload");
        assert_eq!(state.rows(&root).len(), 3);
        Ok(())
    }

    #[test]
    fn restored_expansion_requests_missing_children_and_failed_load_can_retry() {
        let (root, mut state) = tree();
        let folder = uri("/root/a");
        state.restore_expanded(std::slice::from_ref(&folder));
        assert!(state.begin_expand(&folder), "a restored folder without children requests them");
        assert!(!state.begin_expand(&folder), "a second open must not queue another request");
        state.set_failed(&folder);
        assert!(!state.is_expanded(&folder), "a failed load must not stay expanded");
        assert!(
            state
                .rows(&root)
                .into_iter()
                .find(|row| row.uri == folder)
                .is_some_and(|row| row.failed && !row.empty && !row.loading),
            "a failed load shows failed, never empty and never loading"
        );
        assert!(state.begin_expand(&folder), "a failed folder must be retryable");
        assert!(
            state
                .rows(&root)
                .into_iter()
                .find(|row| row.uri == folder)
                .is_some_and(|row| !row.failed),
            "a retry must clear the failed marker"
        );
        assert!(
            state.rows(&root).iter().any(|row| row.loading),
            "a retry shows the spinner until the children arrive"
        );
    }
}
