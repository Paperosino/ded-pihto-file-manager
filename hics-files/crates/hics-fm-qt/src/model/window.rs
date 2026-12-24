//! Priority metadata for the visible portion of a provisional local listing.
//! The normal refresh remains the only publisher of durable row identities.
use super::*;

pub(crate) struct Request {
    generation: u64,
    first: i32,
    cancel: CancellationToken,
}
impl Request {
    pub(super) fn initial(generation: u64) -> Self {
        Self { generation, first: 0, cancel: CancellationToken::new() }
    }
}
impl Drop for Request {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl qobject::FolderModel {
    pub fn prioritize_metadata(mut self: Pin<&mut Self>, first: i32) {
        let Some(active) = self.rust().metadata_window.as_ref() else { return };
        let generation = self.rust().generation;
        if first < 0 || self.rust().projecting || self.rust().sorting {
            return;
        }
        let first = first / 100 * 100;
        if active.generation == generation && active.first == first {
            return;
        }
        let Some(runtime) = crate::runtime_handle() else { return };
        let Some(uri) = self.rust().uri.clone() else { return };
        let mut positions = BTreeMap::new();
        let mut entries = Vec::new();
        for row in first..first.saturating_add(200) {
            let Some(entry) = self.entry_at_row(row) else { break };
            if entry.local_identity.is_some() {
                continue;
            }
            positions.insert(entry.id, row);
            // PERF: qa/listing/window.sh. Only missing rows in a bounded window;
            // retaining the model Arc would prevent subsequent batch appends.
            entries.push(entry.clone());
        }
        let context = OpContext::new(DirGeneration(generation));
        let cancel = context.cancellation.clone();
        self.as_mut().rust_mut().metadata_window =
            Some(Request { generation, first, cancel: cancel.clone() });
        if entries.is_empty() {
            return;
        }
        let qt = self.qt_thread();
        runtime.spawn(async move {
            if collection::fill_window(&uri, &mut entries, true, &context).await.is_err()
                || cancel.is_cancelled()
            {
                return;
            }
            let built = tokio::task::spawn_blocking(move || {
                let mimes = crate::row::collect_mimes(&uri, &entries, &context).ok()?;
                let cache = std::sync::RwLock::new(mimes);
                entries
                    .iter()
                    .map(|entry| {
                        Some(qobject::RowInsertion {
                            row: *positions.get(&entry.id)?,
                            entry: make_row(&uri, entry, &cache).ok()?,
                        })
                    })
                    .collect::<Option<Vec<_>>>()
            })
            .await;
            let Ok(Some(updates)) = built else { return };
            if cancel.is_cancelled() {
                return;
            }
            if qt
                .queue(move |mut model| {
                    crate::require_gui_thread();
                    if cancel.is_cancelled()
                        || model.rust().generation != generation
                        || model.rust().projecting
                    {
                        return;
                    }
                    // update_rows verifies every row/ID pair before changing anything.
                    if !model.as_mut().update_rows(&updates) {
                        tracing::debug!("discarded obsolete viewport metadata");
                    }
                })
                .is_err()
            {
                tracing::debug!("metadata viewport closed");
            }
        });
    }
}
