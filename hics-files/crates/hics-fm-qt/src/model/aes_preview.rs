//! Single-use AES preflight tied to the exact selection snapshot.
use super::*;
use hics_fm_backend_archive::edit::AesPlan;

pub(super) struct Preview {
    pub(super) tree: Option<(String, AesPlan)>,
    stop: CancellationToken,
}
impl Drop for Preview {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

impl qobject::FolderModel {
    pub fn preview_aes(mut self: Pin<&mut Self>, snapshot: &QString) {
        self.as_mut().rust_mut().aes_preview = None;
        self.as_mut().set_aes_summary(QString::default());
        let snapshot = snapshot.to_string();
        if snapshot.is_empty() {
            return;
        }
        let Some(runtime) = crate::runtime_handle() else {
            self.set_aes_summary(QString::from("error"));
            return;
        };
        let ctx = OpContext::new(DirGeneration(self.rust().generation));
        self.as_mut().rust_mut().aes_preview =
            Some(Preview { tree: None, stop: ctx.cancellation.clone() });
        let qt = self.qt_thread();
        runtime.spawn_blocking(move || {
            let result = crate::worker::catch_blocking("archive.aes.plan", || {
                let items = strict_tree_sources(&snapshot).ok()?;
                let mut roots = Vec::new();
                let mut ids = Vec::new();
                for item in items {
                    roots.push(local_path_of(&item.uri)?);
                    ids.push(item.expected?);
                }
                AesPlan::scan(&roots, &ids, &ctx).ok()
            });
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if ctx.cancellation.is_cancelled() {
                    return;
                }
                let Ok(Some(tree)) = result else {
                    model.set_aes_summary(QString::from("error"));
                    return;
                };
                let summary = format!("{}:{}", tree.count(), tree.bytes());
                if let Some(preview) = model.as_mut().rust_mut().aes_preview.as_mut() {
                    preview.tree = Some((snapshot, tree));
                }
                model.set_aes_summary(QString::from(&summary));
            }));
        });
    }
}
