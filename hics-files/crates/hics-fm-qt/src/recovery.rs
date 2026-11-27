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
        #[qproperty(QString, warnings)]
        #[qproperty(QString, entries)]
        #[qproperty(QString, error)]
        #[qproperty(bool, busy)]
        type RecoveryModel = super::RecoveryModelRust;
        #[qinvokable]
        fn refresh(self: Pin<&mut RecoveryModel>);
        #[qinvokable]
        fn acknowledge(self: Pin<&mut RecoveryModel>, id: &QString);
    }
    impl cxx_qt::Threading for RecoveryModel {}
}
use cxx_qt::Threading;
use cxx_qt_lib::QString;
use std::pin::Pin;
#[derive(Default)]
pub struct RecoveryModelRust {
    entries: QString,
    warnings: QString,
    error: QString,
    busy: bool,
}
impl qobject::RecoveryModel {
    pub fn refresh(self: Pin<&mut Self>) {
        self.request(None);
    }
    pub fn acknowledge(mut self: Pin<&mut Self>, id: &QString) {
        if *self.busy() {
            return;
        }
        match hics_fm_ops::OpId::try_from(id.to_string()) {
            Ok(op) => self.request(Some(op)),
            Err(_) => self.as_mut().set_error(QString::from("Некорректный ID операции")),
        }
    }
    fn request(mut self: Pin<&mut Self>, ack: Option<hics_fm_ops::OpId>) {
        if *self.busy() {
            return;
        }
        let Some(runtime) = crate::RUNTIME.get() else {
            return;
        };
        self.as_mut().set_error(QString::default());
        self.as_mut().set_busy(true);
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let result = crate::operations::review(ack).await.and_then(|report| {
                let pending = serde_json::to_string(&report.pending).map_err(|e| e.to_string())?;
                let warnings =
                    serde_json::to_string(&report.warnings).map_err(|e| e.to_string())?;
                Ok((pending, warnings))
            });
            let _ = qt.queue(move |mut model| {
                match result {
                    Ok((rows, warnings)) => {
                        model.as_mut().set_entries(QString::from(&rows));
                        model.as_mut().set_warnings(QString::from(&warnings));
                    },
                    Err(error) => {
                        model.as_mut().set_entries(QString::from("[]"));
                        model.as_mut().set_warnings(QString::from("[]"));
                        model.as_mut().set_error(QString::from(&error));
                    },
                }
                model.set_busy(false);
            });
        });
    }
}
