//! Priority metadata for the visible portion of a provisional local listing.
//! The normal refresh remains the only publisher of durable row identities.
use super::*;

pub(crate) struct Request {
    generation: u64,
    rows: std::ops::Range<i32>,
    cancel: CancellationToken,
}
impl Request {
    pub(super) fn initial(generation: u64) -> Self {
        Self { generation, rows: 0..200, cancel: CancellationToken::new() }
    }

    fn next_rows(&self, generation: u64, row: i32, count: usize) -> Option<std::ops::Range<i32>> {
        let count = i32::try_from(count).unwrap_or(i32::MAX);
        if row < 0 || row >= count {
            return None;
        }
        let first = row / 100 * 100;
        let end = first.saturating_add(200).min(count);
        // An earlier request at the end of a batch may cover only a prefix.
        // Do not suppress a later request for newly published rows in that bucket.
        if self.generation == generation && self.rows.start == first && self.rows.end >= end {
            return None;
        }
        Some(first..end)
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
        if self.rust().projecting || self.rust().sorting {
            return;
        }
        let Some(rows) = active.next_rows(generation, first, self.rust().visible.len()) else {
            return;
        };
        let Some(runtime) = crate::runtime_handle() else { return };
        let Some(uri) = self.rust().uri.clone() else { return };
        let mut positions = BTreeMap::new();
        let mut entries = Vec::new();
        for row in rows.clone() {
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
            Some(Request { generation, rows, cancel: cancel.clone() });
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_request_tracks_the_published_prefix() {
        let initial = Request::initial(1);
        assert_eq!(initial.next_rows(1, 0, 0), None);
        assert_eq!(initial.next_rows(1, 0, 1024), None);
        assert_eq!(initial.next_rows(1, 5120, 5120), None);
        assert_eq!(initial.next_rows(1, 5100, 5120), Some(5100..5120));
        let partial = Request { generation: 1, rows: 5100..5120, cancel: CancellationToken::new() };
        assert_eq!(partial.next_rows(1, 5119, 5120), None);
        assert_eq!(partial.next_rows(1, 5150, 6144), Some(5100..5300));
        assert_eq!(partial.next_rows(2, 5100, 5120), Some(5100..5120));
        assert_eq!(partial.next_rows(1, 9999, 10_000), Some(9900..10_000));
    }
}
