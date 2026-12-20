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
        #[qproperty(u32, revision)]
        #[qproperty(QString, snapshot)]
        type SearchModel = super::SearchModelRust;
        #[qinvokable]
        fn recent(self: Pin<&mut SearchModel>);
        #[qinvokable]
        #[cxx_name = "resolveRecent"]
        fn resolve_recent(self: Pin<&mut SearchModel>, uri: QString);
        #[qsignal]
        #[cxx_name = "recentResolved"]
        fn recent_resolved(self: Pin<&mut SearchModel>, result: QString);
        #[qinvokable]
        fn idle(self: Pin<&mut SearchModel>);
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
    revision: u32,
    suspended: bool,
    snapshot: QString,
    token: CancellationToken,
}
impl Drop for SearchModelRust {
    fn drop(&mut self) {
        self.token.cancel();
    }
}
impl qobject::SearchModel {
    fn recent(mut self: Pin<&mut Self>) {
        self.as_mut().cancel();
        let Some(runtime) = crate::runtime_handle() else { return };
        let token = CancellationToken::new();
        self.as_mut().rust_mut().token = token.clone();
        let qt = self.qt_thread();
        self.set_busy(true);
        runtime.clone().spawn(async move {
            let permit = tokio::select! {
                _=token.cancelled()=>return,
                Ok(permit)=WORK.acquire()=>permit,
            };
            let worker = token.clone();
            let result = runtime
                .spawn_blocking(move || {
                    let _permit = permit;
                    hics_fm_search::recent(|| worker.is_cancelled())
                })
                .await;
            if token.is_cancelled() {
                return;
            }
            let snapshot = result
                .ok()
                .and_then(Result::ok)
                .unwrap_or_else(|| r#"{"failed":true,"rows":[]}"#.to_owned());
            let _ = qt.queue(move |mut model| {
                crate::require_gui_thread();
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

    fn resolve_recent(self: Pin<&mut Self>, uri: QString) {
        if self.rust().busy {
            return;
        }
        let Some(runtime) = crate::runtime_handle() else { return };
        let token = self.rust().token.clone();
        let qt = self.qt_thread();
        let address = uri.to_string();
        self.set_busy(true);
        runtime.clone().spawn(async move{
            // A stalled mount must not consume unbounded worker slots or delay
            // the search index. A running stat retains its permit until it exits.
            static SLOTS:tokio::sync::Semaphore=tokio::sync::Semaphore::const_new(2);
            let worker=token.clone();
            let request=async move{
                let permit=SLOTS.acquire().await.ok()?;
                runtime.spawn_blocking(move||{
                    let _permit=permit;
                    if worker.is_cancelled(){return None}
                    hics_fm_search::recent_target(&address).ok()
                }).await.ok().flatten()
            };
            let result=tokio::select!{
                _=token.cancelled()=>return,
                value=tokio::time::timeout(std::time::Duration::from_millis(200),request)=>value.ok().flatten(),
            };
            let _=qt.queue(move|mut model|{ crate::require_gui_thread();
                if token.is_cancelled(){return}
                model.as_mut().set_busy(false);
                if !token.is_cancelled(){model.recent_resolved(QString::from(&result.unwrap_or_default()));}
            });
        });
    }

    fn cancel(mut self: Pin<&mut Self>) {
        self.rust().token.cancel();
        self.as_mut().set_snapshot(QString::default());
        self.set_busy(false);
    }
    fn idle(mut self: Pin<&mut Self>) {
        if self.rust().suspended {
            return;
        }
        self.as_mut().cancel();
        let Some(paths) = crate::host_runtime::search_paths() else { return };
        let Some(runtime) = crate::runtime_handle() else {
            return;
        };
        let token = CancellationToken::new();
        self.as_mut().rust_mut().token = token.clone();
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let permit = tokio::select! {
                Ok(permit)=WORK.acquire()=>permit,
                _=token.cancelled()=>return,
            };
            let _permit = permit;
            let ok = crate::index_worker::run(&paths, None, &token, |_| {
                let live = token.clone();
                qt.queue(move |mut model| {
                    crate::require_gui_thread();
                    if !live.is_cancelled() {
                        let next = model.rust().revision.wrapping_add(1);
                        model.as_mut().set_revision(next);
                    }
                })
                .is_ok()
            })
            .await;
            if !ok && !token.is_cancelled() {
                eprintln!("hics-fm: background indexing unavailable");
            }
        });
    }
    fn clear_catalog(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().suspended = true;
        self.start(None)
    }
    fn run(mut self: Pin<&mut Self>, root: QString, text: QString, walk: bool) {
        if !walk {
            self.as_mut().rust_mut().suspended = false;
        }
        self.start(Some((root.to_string(), text.to_string(), walk)))
    }
    fn start(mut self: Pin<&mut Self>, request: Option<(String, String, bool)>) {
        self.as_mut().cancel();
        if request.as_ref().is_some_and(|(_, q, _)| q.trim().is_empty()) {
            return;
        }
        let Some(paths) = crate::host_runtime::search_paths() else {
            self.set_snapshot(QString::from(r#"{"failed":true,"rows":[]}"#));
            return;
        };
        let Some(runtime) = crate::runtime_handle() else { return };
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
            let _permit = permit;
            let snapshot = if let Some(request) = request {
                let updates = qt.clone();
                let success = crate::index_worker::run(&paths, Some(request), &token, |snapshot| {
                    let current = token.clone();
                    updates
                        .queue(move |mut model| {
                            crate::require_gui_thread();
                            if current.is_cancelled() {
                                return;
                            }
                            model.as_mut().set_snapshot(QString::from(&snapshot));
                            if !current.is_cancelled() {
                                model.set_busy(false);
                            }
                        })
                        .is_ok()
                })
                .await;
                if success || token.is_cancelled() {
                    return;
                }
                r#"{"failed":true,"rows":[]}"#.to_owned()
            } else if matches!(
                tokio::task::spawn_blocking(move || hics_fm_search::clear_index(&paths)).await,
                Ok(Ok(()))
            ) {
                r#"{"cleared":true}"#.to_owned()
            } else {
                r#"{"failed":true,"rows":[]}"#.to_owned()
            };
            let _ = qt.queue(move |mut model| {
                crate::require_gui_thread();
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

pub(crate) async fn drained(timeout: std::time::Duration) -> bool {
    matches!(tokio::time::timeout(timeout, WORK.acquire()).await, Ok(Ok(_)))
}
