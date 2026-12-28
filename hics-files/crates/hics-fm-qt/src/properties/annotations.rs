//! Bridge for relative edits. Keep user strings out of diagnostics and the journal.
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
                crate::operations::engine()
                    .await?
                    .edit_metadata(uri.clone(), context, move |admit| {
                        let snapshot: serde_json::Value = serde_json::from_str(&text)
                            .map_err(|_| Some(MetadataRefusal::Invalid))?;
                        let path =
                            std::path::Path::new(std::ffi::OsStr::from_bytes(uri.local_bytes()));
                        hics_fm_meta::own::edit_inspected(
                            &cache,
                            path,
                            (&action, &value),
                            (id.device_major, id.device_minor, id.inode),
                            snapshot.get("own").unwrap_or(&serde_json::Value::Null),
                            |meta| if admit(meta) { Ok(()) } else { Err(Error::Conflict) },
                        )
                        .map(drop)
                        .map_err(|error| match error {
                            Error::NfsMetadataDenied => Some(MetadataRefusal::NfsMetadataDenied),
                            Error::Conflict => Some(MetadataRefusal::Conflict),
                            Error::Invalid(_) => Some(MetadataRefusal::Invalid),
                            Error::Io(error) => Some(MetadataRefusal::from(&error)),
                            Error::Database(_) => {
                                Some(MetadataRefusal::Io(std::io::ErrorKind::Other))
                            },
                            _ => None,
                        })
                    })
                    .await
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
