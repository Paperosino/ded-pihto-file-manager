//! extensions module for properties.
use super::*;
use hics_fm_api::unstable::actions::Catalog;
use serde_json::json;
use std::sync::Arc;

#[derive(Clone)]
pub(super) struct Session {
    catalog: Arc<Catalog>,
    uri: Uri,
    mime: String,
}

impl Session {
    fn rows(&self) -> String {
        let rows = self.catalog.matching(&self.uri, &self.mime);
        json!({"rows":rows,"issues":self.catalog.rejected()}).to_string()
    }
    async fn execute(&self, index: usize) -> String {
        let rows = self.catalog.matching(&self.uri, &self.mime);
        let Some(row) = rows.get(index) else { return "error".into() };
        match self
            .catalog
            .invoke_once(row.plugin, row.action, &self.uri, &self.mime, row.permissions)
            .await
        {
            Ok(bytes) => json!({"text":String::from_utf8_lossy(&bytes)}).to_string(),
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => "timeout".into(),
            Err(e) => {
                use std::io::Write;
                // Last-resort stderr diagnostic. Do not recurse if the sink is closed.
                writeln!(std::io::stderr().lock(), "extension execution failed: {:?}", e.kind())
                    .ok();
                "error".into()
            },
        }
    }
}

impl qobject::PropertiesModel {
    // -2 releases the snapshot, -1 reads it, non-negative indices refer only to that snapshot.
    pub fn extension_request(mut self: Pin<&mut Self>, index: i32) {
        if index == -2 {
            self.rust().extension_token.cancel();
            self.as_mut().rust_mut().extension_session = None;
            self.as_mut().set_extensions(QString::default());
            self.as_mut().set_extension_result(QString::default());
            self.set_extension_busy(false);
            return;
        }
        if *self.extension_busy() {
            return;
        }
        let Some(runtime) = crate::runtime_handle() else {
            self.set_extension_result(QString::from("error"));
            return;
        };
        let Some(uri) = self.rust().uri.clone() else {
            self.set_extension_result(QString::from("error"));
            return;
        };
        let folder = *self.kind() == 1;
        let host = crate::model::action_builder::host();
        let snapshot = self.rust().extension_session.clone();
        let token = self.rust().cancellation.child_token();
        self.as_mut().rust_mut().extension_token = token.clone();
        self.as_mut().set_extension_result(QString::default());
        self.as_mut().set_extension_busy(true);
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let work = async {
                #[cfg(test)]
                crate::worker::progress_fault().await;
                if let Ok(i) = usize::try_from(index) {
                    if let Some(session) = snapshot {
                        let result = session.execute(i).await;
                        return (Some(session), result);
                    }
                } else if let Ok(catalog) = host.discover().await {
                    for issue in catalog.rejected() {
                        use std::io::Write;
                        // Last-resort stderr diagnostic. Do not recurse if the sink is closed.
                        writeln!(std::io::stderr().lock(), "extension rejected: {issue}").ok();
                    }
                    let mime = if folder {
                        "inode/directory".to_owned()
                    } else {
                        uri.try_local_bytes()
                            .and_then(|b| b.rsplit(|c| *c == b'/').next())
                            .and_then(|b| EntryName::new(b.to_vec()).ok())
                            .and_then(|name| {
                                hics_fm_backend_local::mime_by_name(&name.display_one_line())
                            })
                            .unwrap_or_else(|| "application/octet-stream".into())
                    };
                    return (
                        Some(Session { catalog: Arc::new(catalog), uri, mime }),
                        String::new(),
                    );
                }
                (None, "error".to_owned())
            };
            let guarded = crate::worker::recover_worker("properties.extensions", async {
                let (session, result) = work.await;
                let rows = session.as_ref().map(Session::rows).unwrap_or_default();
                (session, result, rows)
            });
            let (session, result, rows) = tokio::select! {
                _ = token.cancelled() => return,
                answer = guarded => answer.unwrap_or_else(|()| (None, "error".to_owned(), String::new())),
            };
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if token.is_cancelled() {
                    return;
                }
                model.as_mut().rust_mut().extension_session = session;
                model.as_mut().set_extensions(QString::from(&rows));
                model.as_mut().set_extension_result(QString::from(&result));
                model.set_extension_busy(false);
            }));
        });
    }
}
