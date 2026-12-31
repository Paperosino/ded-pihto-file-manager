//! tree module for model.
use super::*;

/// Preserve display facts from the same observation as the selection token.
/// Never resolve a row by path on the accessibility thread.
pub(super) struct Observation {
    snapshot: String,
    other_links: bool,
    bytes: Option<u64>,
    modified: Option<i64>,
}

impl qobject::FolderModel {
    pub(super) fn tree_context_order(&self) -> Vec<(String, hics_fm_vfs::LocalIdentity)> {
        let Some(root) = self.rust().uri.as_ref() else { return Vec::new() };
        // List selection also asks for tree totals. Without observations there
        // are no receipts, and touching tree_state would materialize every row.
        if self
            .rust()
            .tree_sources
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_empty()
        {
            return Vec::new();
        }
        let rows: Vec<_> =
            tree_state(self.rust()).rows(root).into_iter().map(|row| row.uri).collect();
        let sources =
            self.rust().tree_sources.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        rows.into_iter()
            .filter_map(|uri| {
                let source = crate::copy_sources::decode(&sources.get(uri.as_str())?.snapshot)
                    .ok()?
                    .into_iter()
                    .next()?;
                Some((source.uri.to_string(), source.expected?))
            })
            .collect()
    }
    pub(super) fn tree_selected_receipts(&self) -> Vec<(String, hics_fm_vfs::LocalIdentity)> {
        let order = self.tree_context_order();
        let context =
            self.rust().selection_context.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        order.into_iter().filter(|(uri, identity)| context.contains(uri, identity)).collect()
    }
    pub fn tree_select_uri(mut self: Pin<&mut Self>, path: &QString, modifiers: i32) {
        let order = self.tree_context_order();
        let path = path.to_string();
        let Some(target) = order.iter().find(|(uri, _)| uri == &path) else { return };
        self.rust()
            .selection_context
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .select(target, modifiers, &order);
        self.as_mut().sync_selection_context();
    }
    pub fn tree_move_selection_cursor(mut self: Pin<&mut Self>, path: &QString) {
        if self.rust().busy || self.rust().projecting {
            return;
        }
        let uri = path.to_string();
        let visible = self.rust().uri.as_ref().is_some_and(|root| {
            tree_state(self.rust()).rows(root).iter().any(|row| row.uri.as_str() == uri)
        });
        if !visible {
            return;
        }
        self.rust()
            .selection_context
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .move_lead(&uri);
        self.as_mut().sync_selection_context();
    }
    pub fn tree_anchor_range(mut self: Pin<&mut Self>, path: &QString) {
        let uri = path.to_string();
        if self.tree_context_order().iter().any(|(visible, _)| visible == &uri) {
            self.rust()
                .selection_context
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .anchor_if_absent(&uri);
            self.as_mut().sync_selection_context();
        }
    }
    pub fn tree_select_sources(mut self: Pin<&mut Self>, sources: &QString) -> i32 {
        let text = sources.to_string();
        let wanted = if text == "[]" {
            Vec::new()
        } else {
            let Ok(sources) = crate::copy_sources::decode(&text) else { return -1 };
            sources
        };
        let order: Vec<_> = self
            .tree_context_order()
            .into_iter()
            .filter(|(uri, identity)| {
                wanted
                    .iter()
                    .any(|source| source.uri.as_str() == uri && source.expected == Some(*identity))
            })
            .collect();
        self.rust()
            .selection_context
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .select_all(&order);
        self.as_mut().sync_selection_context();
        i32::try_from(order.len()).unwrap_or(i32::MAX)
    }
    pub fn tree_select_all(mut self: Pin<&mut Self>) {
        let order = self.tree_context_order();
        self.rust()
            .selection_context
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .select_all(&order);
        self.as_mut().sync_selection_context();
    }
    pub fn tree_invert_selection(mut self: Pin<&mut Self>) {
        let order = self.tree_context_order();
        self.rust()
            .selection_context
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .invert(&order);
        self.as_mut().sync_selection_context();
    }
    pub fn tree_clear_selection(self: Pin<&mut Self>) {
        self.clear_selection();
    }
    /// Advisory snapshot only. Never use a cached link count to authorize removal.
    pub fn selection_has_other_links(&self, tree: bool) -> bool {
        if tree {
            let selected = self.tree_selected_receipts();
            let sources =
                self.rust().tree_sources.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            return selected.iter().any(|(uri, _)| sources.get(uri).is_some_and(|s| s.other_links));
        }
        let state = self.rust();
        state
            .selection
            .ids()
            .filter_map(|id| state.row_by_id.get(&id))
            .filter_map(|row| self.entry_at_row(*row))
            .any(|entry| {
                hics_fm_core::has_other_links(entry.nlink, entry.kind == EntryKind::Directory)
            })
    }

    pub fn tree_selected_sources_json(&self) -> QString {
        let sources: Vec<_> = self
            .tree_selected_receipts()
            .into_iter()
            .filter_map(|(uri, identity)| {
                let uri = Uri::parse(&uri).ok()?;
                crate::model::local_uri_bytes(&uri).ok()?;
                Some(crate::copy_sources::Source { uri, expected: Some(identity) })
            })
            .collect();
        if sources.is_empty() {
            return QString::from("[]");
        }
        QString::from(&crate::copy_sources::encode(&sources).unwrap_or_default())
    }
    pub fn tree_selected_uris_json(&self) -> QString {
        let uris: Vec<_> = self.tree_selected_receipts().into_iter().map(|(uri, _)| uri).collect();
        if uris.len() > 10_000 {
            return QString::default();
        }
        let encoded = serde_json::to_string(&uris).unwrap_or_default();
        if encoded.len() > crate::copy_sources::MAX_BYTES {
            return QString::default();
        }
        QString::from(&encoded)
    }
    pub fn tree_selected_count(&self) -> i32 {
        i32::try_from(self.tree_selected_receipts().len()).unwrap_or(i32::MAX)
    }
    pub fn tree_selection_lead_uri(&self) -> QString {
        self.selection_lead_uri().clone()
    }
    pub fn tree_is_selected(&self, path: &QString) -> bool {
        let path = path.to_string();
        self.tree_selected_receipts().iter().any(|(uri, _)| uri == &path)
    }
    pub(super) fn compute_tree_selected_size_bytes(&self) -> (u128, i32) {
        let selected = self.tree_selected_receipts();
        let sources =
            self.rust().tree_sources.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        selected
            .iter()
            .filter_map(|(uri, _)| sources.get(uri).and_then(|fact| fact.bytes))
            .fold((0u128, 0i32), |(total, n), bytes| {
                (total.saturating_add(u128::from(bytes)), n.saturating_add(1))
            })
    }

    /// Record the current view state for the folder being shown (REQ-VIEW-001/006).
    ///
    /// The write is debounced by the caller; this only updates the in-memory store.
    /// Rebuild the tree root from the current listing, keeping the open set.
    pub fn tree_reset(mut self: Pin<&mut Self>) {
        let root = self.rust().uri.clone();
        let Some(root) = root else {
            self.as_mut().sync_selection_context();
            return;
        };
        let state = self.rust();
        state.tree_epoch.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        {
            let mut cancellation =
                state.tree_cancellation.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            cancellation.cancel();
            *cancellation = state.cancellation.child_token();
        }
        // The tree follows the visible projection, so hidden entries and filtered-out rows
        // do not appear in it either.
        // PERF: scripts/view-perf.py. The tree owns names across listing generations.
        let children: Vec<(hics_fm_core::EntryId, hics_fm_core::EntryName, bool)> = state
            .visible
            .iter()
            .filter_map(|source| state.entries.get(*source))
            .map(|entry| (entry.id, entry.name.clone(), entry.kind == EntryKind::Directory))
            .collect();
        {
            let mut sources =
                state.tree_sources.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            sources.clear();
            let mut source_bytes = 0usize;
            for entry in state.visible.iter().filter_map(|source| state.entries.get(*source)) {
                if let (Ok(uri), Some(snapshot)) =
                    (entry.resolve_uri(&root), entry_source_snapshot(&root, entry))
                {
                    source_bytes = source_bytes.saturating_add(uri.as_str().len() + snapshot.len());
                    if source_bytes > 16 * 1024 * 1024 || sources.len() >= 100_000 {
                        break;
                    }
                    sources.insert(
                        uri.to_string(),
                        Observation {
                            snapshot,
                            other_links: hics_fm_core::has_other_links(
                                entry.nlink,
                                entry.kind == EntryKind::Directory,
                            ),
                            bytes: if entry.kind == EntryKind::Directory {
                                None
                            } else {
                                entry.size
                            },
                            modified: entry.modified.map(|time| time.sec),
                        },
                    );
                }
            }
        }
        let mut fresh = hics_fm_core::TreeState::new_raw(root.clone(), children);
        let expanded = crate::view_store::expanded(&root);
        fresh.restore_expanded(&expanded);
        // `state.tree` is a OnceLock, so writing a fresh state with `set` succeeds only the
        // first time; every later reset was silently dropped by `let _ =`, and the tree then
        // kept the snapshot from whichever folder happened to be current first. Replacing
        // the guarded value is what makes a reset actually reset.
        if let Err(pending) = state.tree.set(std::sync::Mutex::new(fresh)) {
            // OnceLock::set returns the unconsumed update if already initialized.
            if let Some(cell) = state.tree.get() {
                *cell.lock().unwrap_or_else(std::sync::PoisonError::into_inner) =
                    pending.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner);
            }
        }
        self.as_mut().sync_selection_context();
    }

    /// Open a directory row in the tree; `true` means its listing has to be fetched.
    pub fn tree_expand(&self, path: &QString) -> bool {
        let Ok(uri) = Uri::parse(&path.to_string()) else { return false };
        if crate::model::local_uri_bytes(&uri).is_err() {
            return false;
        }
        let mut tree = tree_state(self.rust());
        let fetch = tree.begin_expand(&uri);
        if let Some(root) = self.rust().uri.as_ref() {
            crate::view_store::remember_tree(root, &tree.expanded_uris());
        }
        fetch
    }

    /// Transient drag expansion never enters the persistent view state.
    pub fn tree_hover(&self, path: &QString, expand: bool) -> bool {
        let Ok(uri) = Uri::parse(&path.to_string()) else { return false };
        if crate::model::local_uri_bytes(&uri).is_err() {
            return false;
        }
        let mut tree = tree_state(self.rust());
        if expand {
            tree.begin_expand(&uri)
        } else {
            tree.collapse(&uri);
            false
        }
    }

    /// Closing the implicit root also clears hidden descendants. Closing an
    /// individual row retains their open state for ordinary Left/Right.
    pub fn tree_collapse(&self, path: &QString) {
        if let Ok(uri) = Uri::parse(&path.to_string()) {
            if crate::model::local_uri_bytes(&uri).is_err() {
                return;
            }
            let mut tree = tree_state(self.rust());
            if self.rust().uri.as_ref() == Some(&uri) {
                tree.restore_expanded(&[]);
            } else {
                tree.collapse(&uri);
            }
            if let Some(root) = self.rust().uri.as_ref() {
                crate::view_store::remember_tree(root, &tree.expanded_uris());
            }
        }
    }

    /// Deliver a directory's children; `failed` stops the loading indicator.
    pub fn tree_set_children(
        mut self: Pin<&mut Self>,
        path: &QString,
        names_json: &QString,
        failed: bool,
    ) {
        self.update_tree_children(path, names_json, failed);
        self.as_mut().sync_selection_context();
        self.as_mut().tree_rows_changed();
    }
    pub(super) fn update_tree_children(&self, path: &QString, names_json: &QString, failed: bool) {
        let Ok(uri) = Uri::parse(&path.to_string()) else { return };
        if crate::model::local_uri_bytes(&uri).is_err() {
            return;
        }
        let mut state = tree_state(self.rust());
        if failed {
            state.set_failed(&uri);
            return;
        }
        let Ok(values) = serde_json::from_str::<Vec<serde_json::Value>>(&names_json.to_string())
        else {
            state.set_failed(&uri);
            return;
        };
        let parsed = values
            .iter()
            .enumerate()
            .map(|(index, value)| {
                // Legacy string fixtures are only accepted for the existing low-level probes.
                if let Some(name) = value.as_str() {
                    return hics_fm_core::EntryName::new(name.as_bytes().to_vec()).ok().map(
                        |raw| {
                            let directory = uri_child_is_directory(&uri, name, self.rust());
                            (
                                hics_fm_core::EntryId(u64::try_from(index).unwrap_or(0)),
                                raw,
                                directory,
                            )
                        },
                    );
                }
                let child = Uri::parse(value.get("uri").and_then(|v| v.as_str())?).ok()?;
                let raw = crate::model::local_uri_bytes(&child).ok()?;
                let split = raw.iter().rposition(|b| *b == b'/')?;
                let parent = if split == 0 { b"/".as_slice() } else { raw.get(..split)? };
                if parent != uri.local_bytes() {
                    return None;
                }
                let name = hics_fm_core::EntryName::new(raw.get(split + 1..)?.to_vec()).ok()?;
                let id = value.get("id").and_then(|v| v.as_str())?.parse::<u64>().ok()?;
                Some((
                    hics_fm_core::EntryId(id),
                    name,
                    value.get("directory").and_then(|v| v.as_bool())?,
                ))
            })
            .collect::<Option<Vec<_>>>();
        match parsed {
            Some(children)
                if state.loaded_entry_count().saturating_add(children.len()) <= 100_000 =>
            {
                let mut sources = self
                    .rust()
                    .tree_sources
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                // A new observation invalidates old snapshots under this parent. Selection
                // keeps its own frozen source and admission must compare it on execution.
                sources.retain(|key, _| {
                    key.rsplit_once('/').map(|(parent, _)| parent)
                        != Some(uri.as_str().trim_end_matches('/'))
                });
                let mut source_bytes: usize =
                    sources.iter().map(|(uri, snapshot)| uri.len() + snapshot.snapshot.len()).sum();
                for value in &values {
                    let Some(snapshot) = value.get("sourceSnapshot").and_then(|v| v.as_str())
                    else {
                        continue;
                    };
                    let Ok(decoded) = crate::copy_sources::decode(snapshot) else { continue };
                    let [item] = decoded.as_slice() else { continue };
                    if item.expected.is_some()
                        && value.get("uri").and_then(|v| v.as_str()) == Some(item.uri.as_str())
                    {
                        source_bytes =
                            source_bytes.saturating_add(item.uri.as_str().len() + snapshot.len());
                        if source_bytes > 16 * 1024 * 1024 || sources.len() >= 100_000 {
                            break;
                        }
                        sources.insert(
                            item.uri.to_string(),
                            Observation {
                                snapshot: snapshot.to_string(),
                                other_links: value.get("otherLinks").and_then(|v| v.as_bool())
                                    == Some(true),
                                bytes: if value.get("directory").and_then(|v| v.as_bool())
                                    == Some(false)
                                {
                                    value.get("sizeBytes").and_then(|v| v.as_u64())
                                } else {
                                    None
                                },
                                modified: value.get("modified").and_then(|v| v.as_i64()),
                            },
                        );
                    }
                }
                state.set_children_raw(&uri, children);
            },
            _ => state.set_failed(&uri),
        }
    }

    /// The flattened tree as a JSON array of rows.
    pub fn tree_rows_json(&self) -> QString {
        let Some(root) = self.rust().uri.clone() else { return QString::from("[]") };
        let state = tree_state(self.rust());
        let sources =
            self.rust().tree_sources.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let rows: Vec<serde_json::Value> = state
            .rows(&root)
            .into_iter()
            .map(|row| {
                let facts = sources.get(row.uri.as_str());
                serde_json::json!({
                    "name": row.name,
                    "depth": row.depth,
                    "directory": row.directory,
                    "expanded": row.expanded,
                    "loading": row.loading,
                    "empty": row.empty,
                    "failed": row.failed,
                    "uri": row.uri.as_str(),
                    "sourceSnapshot": facts.map(|f| f.snapshot.as_str()).unwrap_or(""),
                    "bytes":facts.and_then(|f|f.bytes).map(|v|v.to_string()),
                    "modified":facts.and_then(|f|f.modified).map(|v|v.to_string()),
                })
            })
            .collect();
        QString::from(&serde_json::Value::Array(rows).to_string())
    }

    /// The open folders as paths relative to the tree root.
    pub fn tree_expanded_paths_json(&self) -> QString {
        let Some(root) = self.rust().uri.clone() else { return QString::from("[]") };
        let state = tree_state(self.rust());
        let paths = serde_json::to_value(state.expanded_paths(&root)).unwrap_or_default();
        QString::from(&paths.to_string())
    }
}
