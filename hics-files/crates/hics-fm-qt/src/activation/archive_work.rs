//! One outstanding private copy per window. Never start the editor from a worker.
use super::*;
use hics_fm_backend_archive::edit::external::Work;
use serde_json::{Value, json};
use std::path::Path;

impl qobject::FileActivation {
    pub fn archive_command(mut self: Pin<&mut Self>, action: &QString, uri: &QString) {
        let Some(runtime) = crate::runtime_handle() else { return };
        if self.rust().archive_running {
            return;
        }
        let action = action.to_string();
        let uri = uri.to_string();
        let mut work = self.as_mut().rust_mut().archive_work.take();
        self.as_mut().rust_mut().archive_running = true;
        self.as_mut().set_archive_review(QString::from(r#"{"state":"busy"}"#));
        let qt = self.qt_thread();
        runtime.spawn_blocking(move || {
            let result = crate::worker::catch_blocking("activation.archive", || {
                command(&mut work, &action, &uri)
            });
            let report = match result {
                Ok(Some(v)) => v,
                _ => json!({"state":if work.is_some(){"retry"}else{"error"}}),
            };
            let encoded = report.to_string();
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                model.as_mut().rust_mut().archive_work = work;
                model.as_mut().rust_mut().archive_running = false;
                model.set_archive_review(QString::from(&encoded));
            }));
        });
    }
}
fn command(slot: &mut Option<Work>, action: &str, uri: &str) -> Option<Value> {
    let ctx = OpContext::new(DirGeneration(1));
    if action == "begin" && slot.is_none() {
        let work = Work::begin(uri, &ctx).ok()?;
        let path = work.path();
        let location = Uri::from_absolute_bytes(path.as_os_str().as_bytes()).ok()?;
        let name = path.file_name()?.to_str()?;
        *slot = Some(work);
        return Some(json!({"state":"edit","uri":location.as_str(),"name":name}));
    }
    let work = slot.as_mut()?;
    match action {
        "review" => return work.review(&ctx).ok(),
        "commit" => {
            if work.commit(&ctx).is_err() {
                let mut review = work.review(&ctx).ok()?;
                review.as_object_mut()?.insert("failed".into(), Value::Bool(true));
                return Some(review);
            }
        },
        "export" => {
            let folder = Uri::parse(uri).ok()?;
            if !folder.is_local() {
                return None;
            }
            let path = Path::new(std::ffi::OsStr::from_bytes(folder.local_bytes()));
            if work.save_copy(path, &ctx).is_err() {
                let mut review = work.review(&ctx).ok()?;
                review.as_object_mut()?.insert("exportFailed".into(), Value::Bool(true));
                return Some(review);
            }
        },
        "discard" => (),
        _ => return None,
    }
    *slot = None;
    Some(json!({"state":action}))
}
