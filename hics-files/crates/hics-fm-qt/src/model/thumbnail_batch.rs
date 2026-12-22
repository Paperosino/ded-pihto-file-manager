use super::*;
use std::pin::Pin;

static THUMBNAIL_BATCH_PENDING: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Mark that at least one thumbnail became available since the last frame.
pub(crate) fn note_thumbnail_ready() {
    THUMBNAIL_BATCH_PENDING.store(true, std::sync::atomic::Ordering::Release);
}

impl qobject::FolderModel {
    pub fn set_thumbnail_paused(self: Pin<&mut Self>, paused: bool) {
        crate::preview::set_thumbnail_paused(paused);
    }

    /// One coalesced model notification per rendered frame (REQ-THM-029).
    pub fn flush_thumbnail_batch(self: Pin<&mut Self>) {
        if THUMBNAIL_BATCH_PENDING.swap(false, std::sync::atomic::Ordering::AcqRel) {
            self.thumbnails_batch_changed();
        }
    }
}

impl Drop for FolderModelRust {
    fn drop(&mut self) {
        self.tree_cancellation
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .cancel();
        self.pattern_cancel.cancel();
        self.watch_cancellation.cancel();
        self.refresh_cancellation.cancel();
        self.cancellation.cancel();
        self.creation_cancellation.cancel();
        if let Some(job) = self.archive_job.take() {
            job.cancel();
        }
        self.filter_cancel.cancel();
        self.sort_cancellation.cancel();
        self.type_ahead_cancellation.cancel();
        self.trash_cancellation.cancel();
    }
}
