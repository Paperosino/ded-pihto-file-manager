//! Bridge for relative edits. Keep user strings out of diagnostics and the journal.
mod palette;
use super::*;
use hics_fm_meta::Error;
use hics_fm_ops::{MetadataRefusal, OperationError};
use std::os::unix::ffi::OsStrExt;

#[repr(i32)]
enum Status {
    Pending = 1,
    Saved,
    Invalid,
    Conflict,
    Unavailable,
    Review,
    Denied,
    NfsMetadataDenied,
}

impl qobject::PropertiesModel {
    pub fn edit_annotation(mut self: Pin<&mut Self>, action: &QString, value: &QString) {
        if *self.saving()
            || *self.busy()
            || *self.acl_saving()
            || *self.annotation_status() == Status::Pending as i32
        {
            return;
        }
        let (Some(uri), Some(id), Some(runtime), Some(profile)) = (
            self.rust().uri.clone(),
            self.rust().inspected_identity,
            crate::runtime_handle(),
            crate::qt_profile::current(),
        ) else {
            self.as_mut().set_annotation_status(Status::Unavailable as i32);
            return;
        };
        let action = action.to_string();
        if !uri.is_local()
            || !matches!(
                action.as_str(),
                "tag-add"
                    | "tag-remove"
                    | "tag-move"
                    | "tag-color"
                    | "field-create"
                    | "field-update"
                    | "field-remove"
                    | "field-rename"
                    | "rating"
                    | "xdg-rating"
                    | "comment"
                    | "xdg-comment"
                    | "comment-append"
                    | "xdg-comment-append"
            )
        {
            self.as_mut().set_annotation_status(Status::Invalid as i32);
            return;
        }
        let generation = self.rust().generation;
        let cancel = self.rust().cancellation.clone();
        let cache = profile.search.cache_root().join("hics-fm");
        let text = self.inspection().to_string();
        let value = value.to_string();
        let display = self.display_name().clone();
        let address = self.requested_uri().clone();
        self.as_mut().set_annotation_status(Status::Pending as i32);
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let mut context = OpContext::new(DirGeneration(generation));
            context.deadline = Some(Instant::now() + Duration::from_secs(10));
            context.cancellation = cancel.child_token();
            let result = crate::worker::recover_worker("properties.annotation", async {
                #[cfg(test)]
                crate::worker::progress_fault().await;
                if action == "tag-color" {
                    let dir = profile.search.config_root().join("hics-fm");
                    return Ok(hics_fm_vfs::blocking::run(context, move |ctx| {
                        Ok(palette::save(&dir, &text, &value, &ctx))
                    })
                    .await?);
                }
                let engine = crate::operations::engine().await?;
                let expected = (id.device_major, id.device_minor, id.inode);
                let target = uri.clone();
                let (local, edit) = hics_fm_vfs::blocking::run(context.child(), move |_| {
                    let local = hics_fm_backend_local::local_annotation(&target, &cache);
                    let mut data: serde_json::Value = serde_json::from_str(&text)
                        .map_err(|_| VfsError::InvalidInput("invalid property snapshot".into()))?;
                    let edit = Edit {
                        cache: cache.as_os_str().as_bytes().to_vec(),
                        path: target.local_bytes().to_vec(),
                        action,
                        value,
                        expected,
                        snapshot: data
                            .get_mut("own")
                            .map(serde_json::Value::take)
                            .unwrap_or_default(),
                    };
                    Ok((local, edit))
                })
                .await?;
                if local {
                    engine.edit_metadata(uri, context, move |admit| edit.apply(admit)).await
                } else {
                    let payload = serde_json::to_vec(&edit)
                        .map_err(|_| OperationError::Worker("metadata request encoding".into()))?;
                    engine.edit_mounted_metadata(uri, context, expected, payload).await
                }
            })
            .await
            .unwrap_or(Err(OperationError::RecoveryRequired));
            let status = match result {
                Ok(Ok(())) => Status::Saved,
                Ok(Err(MetadataRefusal::NfsMetadataDenied)) => Status::NfsMetadataDenied,
                Ok(Err(MetadataRefusal::Invalid)) => Status::Invalid,
                Ok(Err(MetadataRefusal::Conflict)) => Status::Conflict,
                Ok(Err(MetadataRefusal::Io(std::io::ErrorKind::PermissionDenied))) => {
                    Status::Denied
                },
                Err(
                    OperationError::Uncertain { .. }
                    | OperationError::Worker(_)
                    | OperationError::WorkerFailure { .. }
                    | OperationError::RecoveryRequired,
                ) => Status::Review,
                _ => Status::Unavailable,
            };
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if cancel.is_cancelled() || model.rust().generation != generation {
                    return;
                }
                let saved = matches!(status, Status::Saved);
                model.as_mut().set_annotation_status(status as i32);
                if saved && model.rust().generation == generation {
                    model.as_mut().inspect(&address, &display);
                }
            }));
        });
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Edit {
    cache: Vec<u8>,
    path: Vec<u8>,
    expected: (u32, u32, u64),
    action: String,
    value: String,
    snapshot: serde_json::Value,
}
impl Edit {
    fn apply(
        self,
        admit: &mut dyn FnMut(&std::fs::Metadata) -> bool,
    ) -> Result<(), Option<MetadataRefusal>> {
        use std::{ffi::OsStr, path::Path};
        hics_fm_meta::own::edit_inspected(
            Path::new(OsStr::from_bytes(&self.cache)),
            Path::new(OsStr::from_bytes(&self.path)),
            (&self.action, &self.value),
            self.expected,
            &self.snapshot,
            |meta| if admit(meta) { Ok(()) } else { Err(Error::Conflict) },
        )
        .map(drop)
        .map_err(|error| match error {
            Error::NfsMetadataDenied => Some(MetadataRefusal::NfsMetadataDenied),
            Error::Conflict => Some(MetadataRefusal::Conflict),
            Error::Invalid(_) => Some(MetadataRefusal::Invalid),
            Error::Io(error) => Some(MetadataRefusal::from(&error)),
            Error::Database(_) => Some(MetadataRefusal::Io(std::io::ErrorKind::Other)),
            _ => None,
        })
    }
}

pub(crate) fn process() -> Option<std::process::ExitCode> {
    hics_fm_ops::OperationEngine::metadata_process(|bytes, admit| {
        let edit: Edit =
            serde_json::from_slice(bytes).map_err(|_| Some(MetadataRefusal::Invalid))?;
        edit.apply(admit)
    })
}
