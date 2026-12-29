//! Asynchronous journal review controller. No filesystem work on the Qt thread.
#[cxx_qt::bridge(namespace = "hics")]
mod qobject {
    #[namespace = ""]
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(i32, retained_offset, cxx_name = "retainedOffset")]
        #[qproperty(QString, retained)]
        #[qproperty(QString, warnings)]
        #[qproperty(QString, entries)]
        #[qproperty(QString, error)]
        #[qproperty(QString, restore_status, cxx_name = "restoreStatus")]
        #[qproperty(QString, restored_op, cxx_name = "restoredOp")]
        #[qproperty(bool, busy)]
        type RecoveryModel = super::RecoveryModelRust;
        #[qinvokable]
        fn refresh(self: Pin<&mut RecoveryModel>);
        #[qinvokable]
        #[cxx_name = "cancelReview"]
        fn cancel_review(self: Pin<&mut RecoveryModel>);
        #[qinvokable]
        #[cxx_name = "loadRetainedPage"]
        fn load_retained_page(self: Pin<&mut RecoveryModel>, offset: i32);
        #[qinvokable]
        fn acknowledge(self: Pin<&mut RecoveryModel>, id: &QString);
        #[qinvokable]
        #[cxx_name = "restoreRetained"]
        fn restore_retained(self: Pin<&mut RecoveryModel>, id: &QString);
        #[qinvokable]
        #[cxx_name = "purgeRetained"]
        fn purge_retained(self: Pin<&mut RecoveryModel>, id: &QString);
    }
    impl cxx_qt::Threading for RecoveryModel {}
}
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use std::pin::Pin;
use tokio_util::sync::CancellationToken;
#[derive(Default)]
pub struct RecoveryModelRust {
    entries: QString,
    retained: QString,
    retained_offset: i32,
    warnings: QString,
    error: QString,
    restore_status: QString,
    restored_op: QString,
    busy: bool,
    review: Option<CancellationToken>,
}
impl qobject::RecoveryModel {
    pub fn refresh(self: Pin<&mut Self>) {
        self.request(None, None, None);
    }
    pub fn cancel_review(mut self: Pin<&mut Self>) {
        if let Some(token) = self.as_mut().rust_mut().review.take() {
            token.cancel();
            self.set_busy(false);
        }
    }
    pub fn load_retained_page(mut self: Pin<&mut Self>, offset: i32) {
        if *self.busy() || !(0..=100_000).contains(&offset) {
            return;
        }
        self.as_mut().set_retained_offset(offset);
        self.request(None, None, None);
    }
    pub fn acknowledge(mut self: Pin<&mut Self>, id: &QString) {
        if *self.busy() {
            return;
        }
        match hics_fm_ops::OpId::try_from(id.to_string()) {
            Ok(op) => self.request(Some(op), None, None),
            Err(_) => self.as_mut().set_error(crate::model::message("recovery_invalid", &[])),
        }
    }
    pub fn restore_retained(mut self: Pin<&mut Self>, id: &QString) {
        if *self.busy() {
            return;
        }
        match hics_fm_ops::OpId::try_from(id.to_string()) {
            Ok(op) => self.request(None, Some(op), None),
            Err(error) => self
                .as_mut()
                .set_error(crate::model::message("restore_source_failed", &[&error.to_string()])),
        }
    }
    pub fn purge_retained(mut self: Pin<&mut Self>, id: &QString) {
        if *self.busy() {
            return;
        }
        match hics_fm_ops::OpId::try_from(id.to_string()) {
            Ok(op) => self.request(None, None, Some(op)),
            Err(error) => self
                .as_mut()
                .set_error(crate::model::message("purge_source_failed", &[&error.to_string()])),
        }
    }
    fn request(
        mut self: Pin<&mut Self>,
        ack: Option<hics_fm_ops::OpId>,
        restore: Option<hics_fm_ops::OpId>,
        purge: Option<hics_fm_ops::OpId>,
    ) {
        if *self.busy() {
            return;
        }
        let Some(runtime) = crate::runtime_handle() else {
            return;
        };
        self.as_mut().set_error(QString::default());
        self.as_mut().set_restore_status(QString::default());
        self.as_mut().set_restored_op(QString::default());
        // Closing the viewer may discard a read, never an acknowledged mutation.
        let token = CancellationToken::new();
        let read_only = ack.is_none() && restore.is_none() && purge.is_none();
        self.as_mut().rust_mut().review = read_only.then(|| token.clone());
        let failure_token = token.clone();
        self.as_mut().set_busy(true);
        let offset = usize::try_from(*self.retained_offset()).unwrap_or(0);
        let qt = self.qt_thread();
        let host = runtime.clone();
        let fallback = qt.clone();
        let work = async move {
            if token.is_cancelled() {
                return;
            }
            let restored = if let Some(op) = restore {
                Some((op.to_string(), crate::operations::restore_retained(op).await))
            } else {
                None
            };
            let purged = if let Some(op) = purge {
                Some((op.to_string(), crate::operations::purge_retained(op).await))
            } else {
                None
            };
            let report = crate::operations::review(ack).await;
            if token.is_cancelled() {
                return;
            }
            let report = report.and_then(|report| {
                let pending =
                    serde_json::to_string(&report.pending).map_err(|error| error.to_string())?;
                let warnings =
                    serde_json::to_string(&report.warnings).map_err(|error| error.to_string())?;
                Ok((pending, warnings))
            });
            // A malformed/torn journal may still contain a readable retained-source
            // prefix. Keep that read-only evidence visible, with the review error.
            if token.is_cancelled() {
                return;
            }
            let retained = crate::operations::retained_history(offset)
                .await
                .and_then(|page| serde_json::to_string(&page).map_err(|error| error.to_string()));
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if token.is_cancelled() {
                    return;
                }
                model.as_mut().rust_mut().review = None;
                let mut errors = Vec::new();
                if let Some((op, purged)) = purged {
                    match purged {
                        Ok(hics_fm_ops::RetainedSourceRestore::Purged { .. }) => {
                            model.as_mut().set_restore_status(crate::model::message(
                                "purge_source_done",
                                &[],
                            ));
                            model.as_mut().set_restored_op(QString::from(&op));
                        },
                        Ok(hics_fm_ops::RetainedSourceRestore::Unknown { claim, confirmed, detail }) => {
                            errors.push(
                                crate::model::message(
                                    "purge_source_unknown",
                                    &[&claim, confirmed.as_deref().unwrap_or("—"), &detail],
                                )
                                .to_string(),
                            )
                        },
                        Ok(_) => errors.push(
                            "purge returned an unexpected non-purge result; review retained history"
                                .to_string(),
                        ),
                        Err(error) => errors.push(
                            crate::model::message("purge_source_failed", &[&error]).to_string(),
                        ),
                    }
                }
                if let Some((op, restored)) = restored {
                    match restored {
                        Ok(hics_fm_ops::RetainedSourceRestore::Restored { source, .. }) => {
                            model.as_mut().set_restored_op(QString::from(&op));
                            model.as_mut().set_restore_status(crate::model::message(
                                "restore_source_done",
                                &[&source],
                            ))
                        },
                        Ok(hics_fm_ops::RetainedSourceRestore::Unknown {
                            claim,
                            confirmed,
                            detail,
                        }) => errors.push(
                            crate::model::message(
                                "restore_source_unknown",
                                &[&claim, confirmed.as_deref().unwrap_or("—"), &detail],
                            )
                            .to_string(),
                        ),
                        Ok(_) => errors.push(
                            "restore returned an unexpected result; review retained history"
                                .to_string(),
                        ),
                        Err(error) => errors.push(
                            crate::model::message("restore_source_failed", &[&error]).to_string(),
                        ),
                    }
                }
                match report {
                    Ok((rows, warnings)) => {
                        model.as_mut().set_entries(QString::from(&rows));
                        model.as_mut().set_warnings(QString::from(&warnings));
                    },
                    Err(error) => {
                        model.as_mut().set_entries(QString::from("[]"));
                        model.as_mut().set_warnings(QString::from("[]"));
                        errors.push(error);
                    },
                }
                match retained {
                    Ok(page) => model.as_mut().set_retained(QString::from(&page)),
                    Err(error) => {
                        model.as_mut().set_retained(QString::default());
                        errors.push(error);
                    },
                }
                model.as_mut().set_error(QString::from(&errors.join("\n")));
                model.set_busy(false);
            }));
        };
        host.spawn(async move {
            if crate::worker::recover_worker("recovery", work).await.is_err() {
                crate::delivery(fallback.queue(move |mut model| {
                    crate::require_gui_thread();
                    if failure_token.is_cancelled() {
                        return;
                    }
                    model.as_mut().rust_mut().review = None;
                    model.as_mut().set_error(crate::model::message("vfs.worker", &[]));
                    model.set_busy(false);
                }));
            }
        });
    }
}
