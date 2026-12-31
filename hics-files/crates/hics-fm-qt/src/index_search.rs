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
        #[qproperty(bool, saving)]
        #[qproperty(u32, revision)]
        #[qproperty(QString, usage)]
        #[qproperty(QString, snapshot)]
        type SearchModel = super::SearchModelRust;
        #[qinvokable]
        #[cxx_name = "manageDefinitions"]
        fn manage_definitions(self: Pin<&mut SearchModel>, request: QString);
        #[qsignal]
        #[cxx_name = "definitionsReady"]
        fn definitions_ready(self: Pin<&mut SearchModel>, result: QString);
        #[qinvokable]
        #[cxx_name = "saveToPlaces"]
        fn save_to_places(
            self: Pin<&mut SearchModel>,
            root: QString,
            query: QString,
            name: QString,
        );
        #[qinvokable]
        #[cxx_name = "cancelSave"]
        fn cancel_save(self: Pin<&mut SearchModel>);
        #[qsignal]
        #[cxx_name = "saveFinished"]
        fn save_finished(self: Pin<&mut SearchModel>, success: bool);
        #[qinvokable]
        #[cxx_name = "loadPortable"]
        fn load_portable(self: Pin<&mut SearchModel>, uri: QString);
        #[qsignal]
        #[cxx_name = "portableReady"]
        fn portable_ready(
            self: Pin<&mut SearchModel>,
            title: QString,
            root: QString,
            query: QString,
        );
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
        #[cxx_name = "setSystemSleeping"]
        fn set_system_sleeping(self: Pin<&mut SearchModel>, sleeping: bool, idle: bool);
        #[qinvokable]
        fn branch(self: Pin<&mut SearchModel>, root: QString);
        #[qinvokable]
        fn run(self: Pin<&mut SearchModel>, root: QString, text: QString, walk: bool);
        #[qinvokable]
        fn page(self: Pin<&mut SearchModel>, index: i32);
        #[qinvokable]
        fn inspect_usage(self: Pin<&mut SearchModel>);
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
// Readers take one permit. Writers and shutdown take the entire budget.
static WORK: std::sync::LazyLock<tokio::sync::Semaphore> =
    std::sync::LazyLock::new(|| tokio::sync::Semaphore::new(crate::pools::index() as usize));
#[derive(Default)]
pub struct SearchModelRust {
    busy: bool,
    saving: bool,
    revision: u32,
    suspended: bool,
    sleeping: bool,
    usage: QString,
    save_token: CancellationToken,
    usage_token: CancellationToken,
    snapshot: QString,
    pages: Vec<String>,
    token: CancellationToken,
}
impl Drop for SearchModelRust {
    fn drop(&mut self) {
        self.token.cancel();
        self.save_token.cancel();
        self.usage_token.cancel();
    }
}

impl qobject::SearchModel {
    fn manage_definitions(mut self: Pin<&mut Self>, request: QString) {
        if *self.saving() {
            return;
        }
        let (Some(paths), Some(runtime)) =
            (crate::host_runtime::search_paths(), crate::runtime_handle())
        else {
            self.definitions_ready(QString::default());
            return;
        };
        let qt = self.qt_thread();
        let token = CancellationToken::new();
        self.as_mut().rust_mut().save_token = token.clone();
        self.set_saving(true);
        let text = request.to_string();
        runtime.spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                manage(&paths, &text, &token)
            }).await.unwrap_or_else(|_| {
                tracing::error!(target: "hics_files", op_id = "manage_search", "definition worker failed");
                None
            });
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                model.as_mut().set_saving(false);
                model.definitions_ready(QString::from(result.unwrap_or_default().as_str()));
            }));
        });
    }

    fn cancel_save(self: Pin<&mut Self>) {
        self.rust().save_token.cancel();
    }

    fn save_to_places(mut self: Pin<&mut Self>, root: QString, query: QString, name: QString) {
        if *self.saving() {
            return;
        }
        let (Some(paths), Some(runtime)) =
            (crate::host_runtime::search_paths(), crate::runtime_handle())
        else {
            self.save_finished(false);
            return;
        };
        let qt = self.qt_thread();
        let (root, query, name) = (root.to_string(), query.to_string(), name.to_string());
        // Saving may start after a completed or cancelled query.
        let token = CancellationToken::new();
        self.as_mut().rust_mut().save_token = token.clone();
        self.set_saving(true);
        runtime.spawn(async move {
            // Keep terminal delivery alive even if the blocking writer unwinds.
            let success = match tokio::task::spawn_blocking(move || {
                save_definition(&paths, &root, query, name, &token)
            }).await {
                Ok(result) => result.is_some(),
                Err(_) => {
                    tracing::error!(target: "hics_files", op_id = "save_search", "saved search worker failed");
                    false
                },
            };
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                model.as_mut().set_saving(false);
                model.save_finished(success);
            }));
        });
    }

    fn load_portable(mut self: Pin<&mut Self>, uri: QString) {
        self.as_mut().cancel();
        let Some(runtime) = crate::runtime_handle() else { return };
        let token = CancellationToken::new();
        self.as_mut().rust_mut().token = token.clone();
        let qt = self.qt_thread();
        let raw = uri.to_string();
        self.set_busy(true);
        runtime.clone().spawn(async move {
            let permit = tokio::select! {
                _=token.cancelled()=>return,
                Ok(permit)=WORK.acquire()=>permit,
            };
            let result = async {
                use std::os::unix::ffi::OsStrExt;
                let _permit = permit;
                let uri = hics_fm_core::Uri::parse(&raw).ok()?;
                let bytes = crate::model::local_uri_bytes(&uri).ok()?;
                let path = std::path::Path::new(std::ffi::OsStr::from_bytes(bytes));
                let mut cx = hics_fm_vfs::OpContext::new(hics_fm_core::DirGeneration(0));
                cx.cancellation = token.child_token();
                let saved = hics_fm_search::saved::portable_checked(path, cx).await.ok()?;
                let root = saved.location().ok()?.to_string();
                Some((saved.name, root, saved.query))
            }
            .await;
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if token.is_cancelled() {
                    return;
                }
                let (title, root, query) = result.unwrap_or_default();
                model.as_mut().set_busy(false);
                if !token.is_cancelled() {
                    model.portable_ready(
                        QString::from(&title),
                        QString::from(&root),
                        QString::from(&query),
                    );
                }
            }));
        });
    }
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
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if token.is_cancelled() {
                    return;
                }
                model.as_mut().set_snapshot(QString::from(&snapshot));
                if !token.is_cancelled() {
                    model.set_busy(false);
                }
            }));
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
            let request_token=token.child_token();
            let worker=request_token.clone();
            let request=async move{
                let permit=SLOTS.acquire().await.ok()?;
                runtime.spawn_blocking(move||{
                    let _permit=permit;
                    if worker.is_cancelled(){return None}
                    match hics_fm_search::recent_target_until(&address, || worker.is_cancelled()) {
                        Ok(hit) => Some(hit),
                        Err(hics_fm_search::SearchError::Io(error)) => {
                            let issue = match error.kind() {
                                std::io::ErrorKind::NotFound => "missing",
                                std::io::ErrorKind::PermissionDenied => "denied",
                                _ => "unavailable",
                            };
                            Some(serde_json::json!({"issue":issue}).to_string())
                        },
                        Err(_) => None,
                    }
                }).await.ok().flatten()
            };
            let result=tokio::select!{
                _=token.cancelled()=>return,
                value=tokio::time::timeout(std::time::Duration::from_millis(200),request)=>match value {
                    Ok(target) => target,
                    Err(_) => {
                        request_token.cancel();
                        None
                    }
                },
            };
            crate::delivery(qt.queue(move|mut model|{ crate::require_gui_thread();
                if token.is_cancelled(){return}
                model.as_mut().set_busy(false);
                if !token.is_cancelled(){model.recent_resolved(QString::from(&result.unwrap_or_default()));}
            }));
        });
    }

    fn page(mut self: Pin<&mut Self>, index: i32) {
        let Some(data) = usize::try_from(index).ok().and_then(|i| self.rust().pages.get(i)) else {
            return;
        };
        let snapshot = QString::from(data);
        self.as_mut().set_snapshot(snapshot);
    }
    fn cancel(mut self: Pin<&mut Self>) {
        self.rust().token.cancel();
        self.rust().usage_token.cancel();
        self.rust().save_token.cancel();
        if self.usage().to_string() == "pending" {
            self.as_mut().set_usage(QString::default());
        }
        self.as_mut().rust_mut().pages.clear();
        self.as_mut().set_snapshot(QString::default());
        self.set_busy(false);
    }
    fn set_system_sleeping(mut self: Pin<&mut Self>, sleeping: bool, idle: bool) {
        // Keep sleep independent of the user's clear-catalog suspension.
        if self.rust().sleeping == sleeping {
            return;
        }
        self.as_mut().rust_mut().sleeping = sleeping;
        if idle {
            if sleeping {
                self.cancel();
            } else {
                self.idle();
            }
        }
    }
    fn idle(mut self: Pin<&mut Self>) {
        if self.rust().suspended || self.rust().sleeping {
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
                Ok(permit)=WORK.acquire_many(crate::pools::index())=>permit,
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
                tracing::warn!(target: "hics_files", component = "index_search", "hics-fm: background indexing unavailable");
            }
        });
    }
    fn inspect_usage(mut self: Pin<&mut Self>) {
        if self.usage().to_string() == "pending" {
            return;
        }
        let (Some(paths), Some(runtime)) =
            (crate::host_runtime::search_paths(), crate::runtime_handle())
        else {
            self.set_usage(QString::from("error"));
            return;
        };
        let qt = self.qt_thread();
        let token = CancellationToken::new();
        self.as_mut().rust_mut().usage_token = token.clone();
        let worker = token.clone();
        self.as_mut().set_usage(QString::from("pending"));
        runtime.spawn(async move {
            let json = tokio::task::spawn_blocking(move || {
                hics_fm_search::index_usage_until(&paths, || worker.is_cancelled())
            })
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_else(|| "error".into());
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if !token.is_cancelled() {
                    model.as_mut().set_usage(QString::from(&json));
                }
            }));
        });
    }
    fn clear_catalog(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().suspended = true;
        self.start(None)
    }
    fn branch(self: Pin<&mut Self>, root: QString) {
        self.start(Some((root.to_string(), None, true)))
    }
    fn run(mut self: Pin<&mut Self>, root: QString, text: QString, walk: bool) {
        if !walk {
            self.as_mut().rust_mut().suspended = false;
        }
        self.start(Some((root.to_string(), Some(text.to_string()), walk)))
    }
    fn start(mut self: Pin<&mut Self>, request: crate::index_worker::Request) {
        self.as_mut().cancel();
        if request.as_ref().is_some_and(|(_, q, _)| q.as_ref().is_some_and(String::is_empty)) {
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
                Ok(permit) = WORK.acquire_many(crate::pools::index()) => permit,
                _ = token.cancelled() => return,
            };
            if token.is_cancelled() {
                return;
            }
            let _permit = permit;
            let snapshot = if let Some(request) = request {
                let updates = qt.clone();
                let success = crate::worker::recover_worker(
                    "search",
                    crate::index_worker::run(&paths, Some(request), &token, |snapshot| {
                        let current = token.clone();
                        let Some(pages) = paginate(snapshot, || current.is_cancelled()) else {
                            return false;
                        };
                        updates
                            .queue(move |mut model| {
                                crate::require_gui_thread();
                                if current.is_cancelled() {
                                    return;
                                }
                                model.as_mut().rust_mut().pages = pages;
                                model.as_mut().page(0);
                                if !current.is_cancelled() {
                                    model.set_busy(false);
                                }
                            })
                            .is_ok()
                    }),
                )
                .await
                .unwrap_or(false);
                if success || token.is_cancelled() {
                    return;
                }
                r#"{"failed":true,"rows":[]}"#.to_owned()
            } else {
                let worker = token.clone();
                let cleared = tokio::task::spawn_blocking(move || {
                    hics_fm_search::clear_index_until(&paths, || worker.is_cancelled()).is_ok()
                })
                .await;
                if token.is_cancelled() {
                    return;
                }
                if matches!(cleared, Ok(true)) {
                    r#"{"cleared":true}"#.to_owned()
                } else {
                    r#"{"failed":true,"rows":[]}"#.to_owned()
                }
            };
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if token.is_cancelled() {
                    return;
                }
                model.as_mut().set_snapshot(QString::from(&snapshot));
                if !token.is_cancelled() {
                    model.set_busy(false);
                }
            }));
        });
    }
}
fn manage(
    paths: &hics_fm_search::SearchPaths,
    text: &str,
    token: &CancellationToken,
) -> Option<String> {
    use hics_fm_search::saved::{self, SavedSearch};
    if text == "list" {
        return serde_json::to_string(&saved::list(paths).ok()?).ok();
    }
    #[derive(serde::Deserialize)]
    struct Request {
        action: String,
        original: SavedSearch,
        name: String,
        query: String,
        path: String,
        visible: bool,
    }
    let req: Request = serde_json::from_str(text).ok()?;
    let old = &req.original;
    let replacement = match req.action.as_str() {
        "remove" => None,
        "edit" | "duplicate" => Some(SavedSearch {
            id: if req.action == "duplicate" { definition_id()? } else { old.id.clone() },
            name: req.name,
            query: req.query,
            scope: format!("subtree:{}", req.path),
            icon: old.icon.clone(),
            show_in_places: req.visible,
        }),
        _ => return None,
    };
    saved::edit_until(paths, old, replacement.as_ref(), || token.is_cancelled()).ok()?;
    // Report publication independently of any subsequent reload.
    Some("published".into())
}

fn definition_id() -> Option<String> {
    use std::time::{SystemTime, UNIX_EPOCH};
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_nanos();
    Some(format!("query_{}_{stamp}", std::process::id()))
}

// A saved scope is a local UTF-8 path in searches.toml. Never convert a
// provider URI or a non-UTF-8 path into a different search via lossy decoding.
fn save_definition(
    paths: &hics_fm_search::SearchPaths,
    root: &str,
    query: String,
    name: String,
    token: &CancellationToken,
) -> Option<()> {
    use hics_fm_search::saved::SavedSearch;

    let uri = hics_fm_core::Uri::parse(root).ok()?;
    let path = std::str::from_utf8(crate::model::local_uri_bytes(&uri).ok()?).ok()?;

    let row = SavedSearch {
        id: definition_id()?,
        name,
        query,
        scope: format!("subtree:{path}"),
        icon: "search".into(),
        show_in_places: true,
    };
    // update validates the complete record and rejects an existing identifier.
    hics_fm_search::saved::update_until(paths, &row.id, Some(&row), || token.is_cancelled()).ok()
}

pub(crate) async fn drained(timeout: std::time::Duration) -> bool {
    matches!(
        tokio::time::timeout(timeout, WORK.acquire_many(crate::pools::index())).await,
        Ok(Ok(_))
    )
}

fn paginate(snapshot: String, mut cancelled: impl FnMut() -> bool) -> Option<Vec<String>> {
    if cancelled() {
        return None;
    }
    let Ok(mut report) = serde_json::from_str::<serde_json::Value>(&snapshot) else {
        return (!cancelled()).then(|| vec![snapshot]);
    };
    let Some(rows) = report.get_mut("rows").and_then(|v| v.as_array_mut()) else {
        return (!cancelled()).then(|| vec![snapshot]);
    };
    rows.truncate(hics_fm_core::DEFAULT_LIMIT);
    let mut rows = std::mem::take(rows).into_iter();
    let count = rows.len();
    let pages = count.div_ceil(1000).max(1);
    let fields = report.as_object_mut()?;
    fields.insert("totalRows".into(), count.into());
    fields.insert("pages".into(), pages.into());
    let mut result = Vec::with_capacity(pages);
    for page in 0..pages {
        if cancelled() {
            return None;
        }
        fields.insert("page".into(), page.into());
        fields.insert("rows".into(), serde_json::Value::Array(rows.by_ref().take(1000).collect()));
        result.push(serde_json::to_string(fields).unwrap_or_else(|_| snapshot.clone()));
    }
    (!cancelled()).then_some(result)
}
#[cfg(test)]
mod tests {
    #[tokio::test(start_paused = true)]
    async fn index_shutdown_waits_for_every_reader() -> Result<(), tokio::sync::AcquireError> {
        use std::time::Duration;
        let mut readers = Vec::new();
        for _ in 0..crate::pools::index() {
            readers.push(super::WORK.acquire().await?);
        }
        assert!(super::WORK.try_acquire().is_err(), "reader count exceeded the configured limit");
        readers.truncate(1);
        assert!(!super::drained(Duration::from_secs(1)).await, "shutdown ignored the last reader");
        drop(readers);
        assert!(
            super::drained(Duration::from_secs(1)).await,
            "shutdown remained blocked after release"
        );
        Ok(())
    }

    #[test]
    fn cancelled_definition_is_not_published_and_a_fresh_save_works()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let config = temp.path().join("config");
        let paths = hics_fm_search::SearchPaths::new(&config, temp.path().join("cache"))?;
        let save = |token| {
            super::save_definition(&paths, "file:///work", "needle".into(), "Pinned".into(), token)
        };
        let cancelled = super::CancellationToken::new();
        cancelled.cancel();
        assert!(save(&cancelled).is_none(), "cancelled save reported success");
        hics_fm_test_fs::assert_absent!(
            config.join("hics-fm/searches.toml"),
            "cancelled save wrote a file"
        );
        assert!(save(&super::CancellationToken::new()).is_some(), "fresh retry failed");
        let data = std::fs::read_to_string(config.join("hics-fm/searches.toml"))?;
        assert_eq!(data.matches("needle").count(), 1);
        Ok(())
    }

    #[test]
    fn cancellation_discards_partial_pages() {
        let snapshot = serde_json::json!({"rows": vec![0; 3000]}).to_string();
        let mut checks = 0;
        let pages = super::paginate(snapshot, || {
            checks += 1;
            checks == 3 // Before the second page.
        });
        assert!(
            pages.is_none(),
            "Cancellation before the second page must discard partial search results"
        );
        assert_eq!(checks, 3);
    }

    #[test]
    fn bounded_pages() -> Result<(), Box<dyn std::error::Error>> {
        let rows: Vec<_> = (0..100_000).collect();
        let pages = super::paginate(serde_json::json!({"rows":rows}).to_string(), || false)
            .ok_or("unexpected cancellation")?;
        assert_eq!(pages.len(), 10);
        for (i, p) in pages.iter().enumerate() {
            let v: serde_json::Value = serde_json::from_str(p)?;
            assert_eq!(v["page"], i);
            assert_eq!(v["totalRows"], 10000);
            assert_eq!(v["rows"][0], i * 1000);
            assert_eq!(v["rows"][999], i * 1000 + 999);
        }
        Ok(())
    }
}
