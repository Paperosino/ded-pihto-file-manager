//! D02. Preserve captured selection identities and the explicit page order.
use super::*;
use crate::copy_sources::Source;
use hics_fm_backend_local::LocalBackend;
use hics_fm_ops::OperationError;
use hics_fm_vfs::{EntryKind, Follow, StatSync, VfsBackend};

pub(super) struct Job {
    images: Vec<Source>,
    format: String,
    degrees: i32,
    edge: i32,
}

impl qobject::FolderModel {
    pub fn create_image_document(
        mut self: Pin<&mut Self>,
        name: &QString,
        sources: &QString,
        format: &QString,
        degrees: i32,
        edge: i32,
    ) {
        if self.rust().creating_directory || self.rust().busy {
            return;
        }
        let format = format.to_string();
        let images = crate::copy_sources::decode(&sources.to_string()).unwrap_or_default();
        let limit = if format == "pdf" { 64 } else { 1 };
        if !(1..=limit).contains(&images.len())
            || !matches!(format.as_str(), "pdf" | "png" | "jpeg")
            || !matches!(degrees, 0 | 90 | 180 | 270)
            || !(0..=32768).contains(&edge)
            || !self.rust().uri.as_ref().is_some_and(Uri::is_local)
            || images.iter().any(|s| !s.uri.is_local() || s.expected.is_none())
        {
            self.set_creation_error(message(codes::SOURCE_CHANGED, &[]));
            return;
        }
        let Ok(name) = EntryName::new(name.to_string().into_bytes()) else {
            self.set_creation_error(message(codes::INVALID_ENTRY_NAME, &[]));
            return;
        };
        let job = Job { images, format, degrees, edge };
        self.as_mut().rust_mut().rename_target = None;
        self.start_namespace_change(name, None, true, Some(clipboard_document::Input::Image(job)));
    }
}

impl Job {
    pub(super) async fn render(self, cx: &OpContext) -> Result<Vec<u8>, OperationError> {
        let mut frames = Vec::new();
        for source in self.images {
            cx.check()?;
            let changed = || VfsError::SourceChanged { uri: source.uri.clone() };
            let stat =
                || LocalBackend.stat(&source.uri, Follow::NoFollow, StatSync::Refresh, cx.child());
            let before = stat().await?;
            if before.kind != EntryKind::File
                || !before
                    .local_identity
                    .zip(source.expected)
                    .is_some_and(|(actual, expected)| expected.matches_observation(actual))
            {
                return Err(changed().into());
            }
            let size = before
                .size
                .and_then(|n| u32::try_from(n).ok())
                .filter(|n| (1..=64 * 1024 * 1024).contains(n))
                .ok_or_else(|| OperationError::Worker("image size".into()))?;
            if frames.len() + 4 + size as usize > 256 * 1024 * 1024 {
                return Err(OperationError::Worker("image selection size".into()));
            }
            frames.extend_from_slice(&size.to_be_bytes());
            let reader = LocalBackend.open_read(&source.uri, cx.child()).await?;
            let mut offset = 0u32;
            while offset < size {
                cx.check()?;
                let count = (size - offset).min(256 * 1024);
                let bytes = reader.read_at(u64::from(offset), count, cx.child()).await?;
                let len = u32::try_from(bytes.len()).map_err(|_| changed())?;
                if len == 0 || len > count {
                    return Err(changed().into());
                }
                frames.extend_from_slice(&bytes);
                offset += len;
            }
            let after = stat().await?;
            if before.local_identity != after.local_identity
                || before.size != after.size
                || before.ctime != after.ctime
                || before.mtime != after.mtime
            {
                return Err(changed().into());
            }
        }
        let cancel = cx.cancellation.clone();
        let deadline =
            cx.deadline.ok_or_else(|| OperationError::Worker("image deadline".into()))?;
        let result = tokio::task::spawn_blocking(move || {
            crate::preview::render_images(
                frames,
                cancel,
                deadline,
                &self.format,
                self.degrees,
                self.edge,
            )
        })
        .await
        .map_err(|_| OperationError::Worker("image worker".into()))?;
        cx.check()?;
        result.map_err(|code| OperationError::Worker(code.into()))
    }
}
