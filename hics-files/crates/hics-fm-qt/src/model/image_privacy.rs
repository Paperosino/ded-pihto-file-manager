//! D12. Explicit single-image export, independent of the inspector's GPS preference.
use super::*;
use hics_fm_backend_local::LocalBackend;
use hics_fm_vfs::{EntryKind, Follow, StatSync, VfsBackend};

impl qobject::FolderModel {
    pub fn inspect_privacy(mut self: Pin<&mut Self>, snapshot: &QString) {
        if let Some(old) = self.as_mut().rust_mut().privacy_stop.take() {
            old.cancel();
        }
        self.as_mut().set_export_width(0);
        self.as_mut().set_export_height(0);
        self.as_mut().set_privacy_mask(-2);
        let Some(runtime) = crate::runtime_handle() else { return };
        let Ok(mut sources) = crate::copy_sources::decode(&snapshot.to_string()) else { return };
        if sources.len() != 1 {
            return;
        }
        let Some(source) = sources.pop().filter(|s| s.uri.is_local() && s.expected.is_some())
        else {
            return;
        };
        let cx = OpContext::new(DirGeneration(self.rust().generation));
        self.as_mut().rust_mut().privacy_stop = Some(cx.cancellation.clone());
        self.as_mut().set_privacy_mask(-1);
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let stop = cx.cancellation.clone();
            let (mask, width, height) =
                tokio::time::timeout(std::time::Duration::from_secs(6), inspect(source, cx))
                    .await
                    .ok()
                    .flatten()
                    .unwrap_or((-2, 0, 0));
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if !stop.is_cancelled() {
                    model.as_mut().set_export_width(width);
                    model.as_mut().set_export_height(height);
                    model.as_mut().set_privacy_mask(mask);
                }
            }));
        });
    }
}
async fn inspect(source: crate::copy_sources::Source, cx: OpContext) -> Option<(i32, u32, u32)> {
    let stat = || LocalBackend.stat(&source.uri, Follow::NoFollow, StatSync::Refresh, cx.child());
    let before = stat().await.ok()?;
    if before.kind != EntryKind::File
        || !source.expected?.matches_observation(before.local_identity?)
    {
        return None;
    }
    let reader = LocalBackend.open_read(&source.uri, cx.child()).await.ok()?;
    let end = before.size?.min(256 * 1024);
    let mut bytes = Vec::new();
    while (bytes.len() as u64) < end {
        let offset = bytes.len() as u64;
        let part =
            reader.read_at(offset, u32::try_from(end - offset).ok()?, cx.child()).await.ok()?;
        if part.is_empty() || part.len() as u64 > end - offset {
            return None;
        }
        bytes.extend_from_slice(&part);
    }
    let jpeg = bytes.starts_with(&[255, 216]);
    if !jpeg && !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    let after = stat().await.ok()?;
    if before.local_identity != after.local_identity
        || before.size != after.size
        || before.ctime != after.ctime
        || before.mtime != after.mtime
    {
        return None;
    }
    tokio::task::spawn_blocking(move || crate::preview::privacy_flags(&bytes, &cx.cancellation))
        .await
        .ok()?
        .map(|(flags, w, h)| (if jpeg { flags } else { -3 }, w, h))
}
