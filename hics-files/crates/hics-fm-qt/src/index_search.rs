//! One active query per dialog. Late deliveries cannot replace a newer snapshot.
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
        #[qproperty(bool, busy)]
        #[qproperty(QString, snapshot)]
        type SearchModel = super::SearchModelRust;
        #[qinvokable]
        fn run(self: Pin<&mut SearchModel>, root: QString, text: QString, walk: bool);
        #[qinvokable]
        fn clear_catalog(self: Pin<&mut SearchModel>);
        #[qinvokable]
        fn cancel(self: Pin<&mut SearchModel>);
    }
    impl cxx_qt::Threading for SearchModel {}
}
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use std::pin::Pin;
use tokio_util::sync::CancellationToken;
static WORK: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
#[derive(Default)]
pub struct SearchModelRust {
    busy: bool,
    snapshot: QString,
    token: CancellationToken,
}
impl Drop for SearchModelRust {
    fn drop(&mut self) {
        self.token.cancel();
    }
}
impl qobject::SearchModel {
    fn cancel(mut self: Pin<&mut Self>) {
        self.rust().token.cancel();
        self.as_mut().set_snapshot(QString::default());
        self.set_busy(false);
    }
    fn clear_catalog(self: Pin<&mut Self>) {
        self.start(None)
    }
    fn run(self: Pin<&mut Self>, root: QString, text: QString, walk: bool) {
        self.start(Some((root.to_string(), text.to_string(), walk)))
    }
    fn start(mut self: Pin<&mut Self>, request: Option<(String, String, bool)>) {
        self.as_mut().cancel();
        if request.as_ref().is_some_and(|(_, q, _)| q.trim().is_empty()) {
            return;
        }
        let Some(runtime) = crate::RUNTIME.get() else { return };
        let token = CancellationToken::new();
        self.as_mut().rust_mut().token = token.clone();
        let qt = self.qt_thread();
        self.set_busy(true);
        runtime.spawn(async move {
            let permit = tokio::select! {
                Ok(permit) = WORK.acquire() => permit,
                _ = token.cancelled() => return,
            };
            if token.is_cancelled() {
                return;
            }
            let worker = token.clone();
            let updates = qt.clone();
            // Priority changes belong to a dedicated thread, never the shared Tokio pool.
            let result = tokio::task::spawn_blocking(move || {
                let _permit = permit;
                std::thread::Builder::new()
                    .name("hics-search".into())
                    .spawn(move || {
                        if worker.is_cancelled() {
                            return None;
                        }
                        match request {
                            Some((uri, query, walk)) => {
                                hics_fm_search::follow(
                                    &uri,
                                    &query,
                                    walk,
                                    || worker.is_cancelled(),
                                    |snapshot| {
                                        let current = worker.clone();
                                        updates
                                            .queue(move |mut model| {
                                                if current.is_cancelled() {
                                                    return;
                                                }
                                                model
                                                    .as_mut()
                                                    .set_snapshot(QString::from(&snapshot));
                                                if !current.is_cancelled() {
                                                    model.set_busy(false);
                                                }
                                            })
                                            .is_ok()
                                    },
                                )
                                .ok()?;
                                Some(None)
                            },
                            None => hics_fm_search::clear_index()
                                .ok()
                                .map(|()| Some(r#"{"cleared":true}"#.to_owned())),
                        }
                    })
                    .ok()?
                    .join()
                    .ok()?
            })
            .await
            .ok()
            .flatten();
            if token.is_cancelled() {
                return;
            }
            let snapshot = match result {
                Some(None) => return,
                Some(Some(value)) => value,
                None => r#"{"failed":true,"rows":[]}"#.to_owned(),
            };
            let _ = qt.queue(move |mut model| {
                if token.is_cancelled() {
                    return;
                }
                model.as_mut().set_snapshot(QString::from(&snapshot));
                if !token.is_cancelled() {
                    model.set_busy(false);
                }
            });
        });
    }
}
