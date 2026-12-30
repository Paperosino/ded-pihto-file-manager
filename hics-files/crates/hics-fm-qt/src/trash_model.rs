//! Trash panel controller: lists the freedesktop trash, restores and empties it.
//!
//! Filesystem work runs outside the GUI via VFS and snapshot workers. The Qt thread only
//! receives finished JSON snapshots. Restoring never silently renames: when the recorded
//! original path is occupied the entry is reported with `conflict` set and the user has
//! to pick an alternative name (REQ-OPS-065).
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use hics_fm_backend_local::trash;
use std::pin::Pin;
use std::{
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};
use tokio_util::sync::CancellationToken;

#[cxx_qt::bridge(namespace = "hics")]
mod qobject {
    #[namespace = ""]
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }
    extern "RustQt" {
        /// Controller for the trash panel.
        #[qobject]
        #[qml_element]
        /// JSON array of `{key, name, original, date, conflict}` entries.
        #[qproperty(QString, entries)]
        /// JSON array of human-readable problems found while reading the trash.
        #[qproperty(QString, problems)]
        #[qproperty(QString, error)]
        #[qproperty(bool, busy)]
        #[qproperty(bool, restore_active, cxx_name = "restoreActive")]
        #[qproperty(bool, restore_stopping, cxx_name = "restoreStopping")]
        #[qproperty(bool, restore_cancelled, cxx_name = "restoreCancelled")]
        #[qproperty(bool, purge_active, cxx_name = "purgeActive")]
        #[qproperty(bool, purge_cancelled, cxx_name = "purgeCancelled")]
        #[qproperty(i32, purge_done, cxx_name = "purgeDone")]
        #[qproperty(i32, purge_total, cxx_name = "purgeTotal")]
        /// True while at least one entry exists; the empty-trash action stays visible but
        /// must be confirmed by the caller.
        #[qproperty(i32, count)]
        /// Total disk space used by everything in the visible trash, in bytes; 0 when the
        /// trash is empty or its size could not be determined (`hics-fm-backend-local`'s
        /// `directorysizes` cache keeps this cheap).
        #[qproperty(QString, total_size, cxx_name = "totalSize")]
        type TrashModel = super::TrashModelRust;
        /// Encoded parent URI, only after the restore has committed.
        #[qsignal]
        fn restored(self: Pin<&mut TrashModel>, folder: &QString);
        /// Re-read the trash.
        #[qinvokable]
        fn refresh(self: Pin<&mut TrashModel>);
        #[qinvokable]
        #[cxx_name = "cancelListing"]
        fn cancel_listing(self: Pin<&mut TrashModel>);
        /// Restore one entry to its recorded path, or to `alternative` when that is occupied.
        #[qinvokable]
        fn restore(self: Pin<&mut TrashModel>, name: &QString, alternative: &QString);
        /// Request a stop without discarding the eventual receipt.
        #[qinvokable]
        #[cxx_name = "cancelRestore"]
        fn cancel_restore(self: Pin<&mut TrashModel>);
        /// Permanently remove one entry (explicit confirmation lives in the UI).
        #[qinvokable]
        fn purge(self: Pin<&mut TrashModel>, name: &QString);
        /// Permanently remove every entry.
        #[qinvokable]
        #[cxx_name = "emptyAll"]
        fn empty_all(self: Pin<&mut TrashModel>);
        /// Stop before the next purge, never interrupting a journalled deletion.
        #[qinvokable]
        #[cxx_name = "cancelPurge"]
        fn cancel_purge(self: Pin<&mut TrashModel>);
        /// Restore one entry under a fresh alternative name (occupied original).
        #[qinvokable]
        #[cxx_name = "restoreWithAlternative"]
        fn restore_with_alternative(self: Pin<&mut TrashModel>, name: &QString);
        /// Absolute path of the home trash directory.
        #[qinvokable]
        fn location(self: &TrashModel) -> QString;
    }
    impl cxx_qt::Threading for TrashModel {}
}

#[cfg(test)]
pub(crate) static LATE_PROGRESS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Rust state behind the QML object.
#[derive(Default)]
pub struct TrashModelRust {
    displayed: Displayed,
    lifetime: CancellationToken,
    listing: Option<CancellationToken>,
    entries: QString,
    problems: QString,
    error: QString,
    busy: bool,
    restore_active: bool,
    restore_stopping: bool,
    restore_cancelled: bool,
    purge_active: bool,
    purge_cancelled: bool,
    purge_done: i32,
    purge_total: i32,
    job_token: CancellationToken,
    count: i32,
    total_size: QString,
}

// Keep the authoritative records with the displayed snapshot. A key from QML
// can only select a row. It cannot supply a path or a new identity.
type Displayed = std::sync::Arc<std::collections::HashMap<String, trash::TrashEntry>>;

struct Snapshot {
    entries: String,
    problems: String,
    displayed: Displayed,
}

enum Job {
    Refresh,
    Purge(i32, CancellationToken),
    Restore(CancellationToken),
}

impl Drop for TrashModelRust {
    fn drop(&mut self) {
        self.job_token.cancel();
        self.lifetime.cancel();
    }
}

impl qobject::TrashModel {
    fn start_job<F>(mut self: Pin<&mut Self>, job: F, kind: Job)
    where
        F: std::future::Future<Output = Result<Option<String>, String>> + Send + 'static,
    {
        if *self.busy() {
            return;
        }
        let Some(runtime) = crate::runtime_handle() else {
            return;
        };
        let read = self.rust().lifetime.child_token();
        if matches!(kind, Job::Refresh) {
            self.as_mut().rust_mut().listing = Some(read.clone());
        }
        self.as_mut().set_busy(true);
        self.as_mut().set_error(QString::default());
        self.as_mut().set_purge_cancelled(false);
        self.as_mut().set_purge_done(0);
        self.as_mut().set_restore_cancelled(false);
        self.as_mut().set_restore_stopping(false);
        self.as_mut().set_purge_total(0);
        let restoring = matches!(kind, Job::Restore(_));
        match kind {
            Job::Refresh => {},
            Job::Restore(token) => {
                self.as_mut().rust_mut().job_token = token;
                self.as_mut().set_restore_active(true);
            },
            Job::Purge(total, token) => {
                self.as_mut().rust_mut().job_token = token;
                self.as_mut().set_purge_total(total);
                self.as_mut().set_purge_active(true);
            },
        }
        let qt = self.qt_thread();
        let fallback = self.qt_thread();
        let fallback_read = read.clone();
        let work = async move {
            let outcome = job.await;
            if restoring {
                let cancelled = matches!(outcome, Ok(None));
                crate::delivery(qt.queue(move |mut model| {
                    crate::require_gui_thread();
                    model.as_mut().set_restore_cancelled(cancelled);
                    model.as_mut().set_restore_active(false);
                    model.as_mut().set_restore_stopping(false);
                }));
            }
            let (snapshot, total) = read_panel(&read).await;
            crate::delivery(qt.queue(move |mut model: Pin<&mut qobject::TrashModel>| {
                crate::require_gui_thread();
                if read.is_cancelled() {
                    return;
                }
                model.as_mut().rust_mut().listing = None;
                let restored = outcome.as_ref().ok().and_then(Option::as_ref).map(QString::from);
                if let Err(message) = outcome.as_ref().and(snapshot.as_ref()) {
                    model.as_mut().set_error(QString::from(message));
                }
                if let Ok(snapshot) = snapshot {
                    let count = i32::try_from(snapshot.displayed.len()).unwrap_or(i32::MAX);
                    model.as_mut().rust_mut().displayed = snapshot.displayed;
                    model.as_mut().set_entries(QString::from(&snapshot.entries));
                    model.as_mut().set_problems(QString::from(&snapshot.problems));
                    model.as_mut().set_total_size(QString::from(&total));
                    model.as_mut().set_count(count);
                }
                model.as_mut().set_busy(false);
                if let Some(folder) = restored {
                    model.as_mut().restored(&folder);
                }
            }));
        };
        runtime.spawn(async move {
            // Cover the snapshot and progress bookkeeping outside the mutation guard.
            if crate::worker::recover_worker("trash.job", work).await.is_err() {
                crate::delivery(fallback.queue(move |mut model| {
                    crate::require_gui_thread();
                    if fallback_read.is_cancelled() {
                        return;
                    }
                    model.as_mut().rust_mut().listing = None;
                    model.as_mut().set_error(QString::from("trash_worker_failed"));
                    model.as_mut().set_restore_cancelled(false);
                    model.as_mut().set_restore_stopping(false);
                    model.as_mut().set_restore_active(false);
                    model.as_mut().set_purge_cancelled(false);
                    model.as_mut().set_purge_active(false);
                    model.as_mut().set_busy(false);
                }));
            }
        });
    }

    /// Re-read the trash without changing it.
    pub fn refresh(self: Pin<&mut Self>) {
        self.start_job(async { Ok(None) }, Job::Refresh);
    }

    /// Only a standalone listing is disposable. A restore or purge must
    /// deliver its receipt and reconcile the displayed records.
    pub fn cancel_listing(mut self: Pin<&mut Self>) {
        if let Some(read) = self.as_mut().rust_mut().listing.take() {
            read.cancel();
            self.set_busy(false);
        }
    }

    /// Restore one entry. An empty `alternative` means "use the recorded path".
    pub fn restore(self: Pin<&mut Self>, name: &QString, alternative: &QString) {
        let name = name.to_string();
        let alternative = alternative.to_string();
        self.start_restore(name, Some(alternative));
    }

    fn start_restore(self: Pin<&mut Self>, key: String, alternative: Option<String>) {
        let token = CancellationToken::new();
        #[cfg(test)]
        if panic_probe_enabled() && key == "arc024-fault" {
            let stop = token.clone();
            return self.start_job(
                async move {
                    stop.cancelled().await;
                    std::panic::resume_unwind(Box::new("private payload"))
                },
                Job::Restore(token),
            );
        }
        let job = restore_confirmed(self.rust().displayed.clone(), key, alternative, token.clone());
        self.start_job(guarded_job("trash.restore", job), Job::Restore(token));
    }

    /// Ask the worker to stop before the mutation crosses its commit boundary.
    pub fn cancel_restore(mut self: Pin<&mut Self>) {
        if *self.restore_active() && !*self.restore_stopping() {
            self.rust().job_token.cancel();
            self.as_mut().set_restore_stopping(true);
        }
    }

    /// Request cancellation between entries. The progress count only includes
    /// confirmed receipts, including any in flight when the user pressed Stop.
    pub fn cancel_purge(mut self: Pin<&mut Self>) {
        if *self.purge_active() && !*self.purge_cancelled() {
            self.rust().job_token.cancel();
            self.as_mut().set_purge_cancelled(true);
        }
    }

    fn start_purge<F>(self: Pin<&mut Self>, total: i32, keys: F)
    where
        F: std::future::Future<Output = Result<Vec<String>, String>> + Send + 'static,
    {
        if total < 1 || *self.busy() {
            return;
        }
        let token = CancellationToken::new();
        let work = token.clone();
        let displayed = self.rust().displayed.clone();
        let qt = self.qt_thread();
        let task = async move {
            let mut done = 0;
            let mut last = std::time::Instant::now();
            // Keep the committed count outside the unwind boundary.
            let result = guarded_job("trash.purge", async {
                #[cfg(test)]
                if panic_probe_enabled() {
                    work.cancelled().await;
                    std::panic::resume_unwind(Box::new("private payload"))
                }
                match keys.await {
                    Ok(keys) if i32::try_from(keys.len()) == Ok(total) => {
                        purge_confirmed(displayed, keys, &work, || {
                            done += 1;
                            if last.elapsed() >= std::time::Duration::from_millis(100) {
                                last = std::time::Instant::now();
                                let count = done;
                                crate::delivery(qt.queue(move |mut model| {
                                    crate::require_gui_thread();
                                    model.as_mut().set_purge_done(count);
                                }));
                            }
                        })
                        .await
                    },
                    Ok(_) => Err("trash selection changed".to_owned()),
                    Err(error) => Err(error),
                }
            })
            .await;
            let cancelled = result.is_ok() && done < total && work.is_cancelled();
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                model.as_mut().set_purge_done(done);
                model.as_mut().set_purge_cancelled(cancelled);
                model.as_mut().set_purge_active(false);
            }));
            result.map(|()| None)
        };
        self.start_job(task, Job::Purge(total, token));
    }

    /// Permanently delete one entry.
    pub fn purge(self: Pin<&mut Self>, name: &QString) {
        let key = name.to_string();
        self.start_purge(1, async move { Ok(vec![key]) });
    }

    /// Only purge entries displayed at confirmation. Later arrivals are untouched.
    pub fn empty_all(self: Pin<&mut Self>) {
        let snapshot = self.entries().to_string();
        let total = *self.count();
        self.start_purge(total, async move {
            tokio::time::timeout(
                std::time::Duration::from_secs(2),
                tokio::task::spawn_blocking(move || {
                    let rows: Vec<serde_json::Value> =
                        serde_json::from_str(&snapshot).map_err(|e| e.to_string())?;
                    rows.into_iter()
                        .map(|row| {
                            row.get("key")
                                .and_then(|v| v.as_str())
                                .map(str::to_owned)
                                .ok_or_else(|| "invalid trash key".to_owned())
                        })
                        .collect::<Result<Vec<_>, String>>()
                }),
            )
            .await
            .map_err(|_| "blocking timeout".to_string())?
            .map_err(|e| blocking_failure("trash.selection", e))?
        });
    }

    /// Absolute path of the home trash directory (for "open trash folder").
    pub fn location(&self) -> QString {
        trash::home_trash()
            .map(|path| QString::from(&path.to_string_lossy().into_owned()))
            .unwrap_or_default()
    }

    /// Restore one entry under a name that does not collide.
    pub fn restore_with_alternative(self: Pin<&mut Self>, name: &QString) {
        let name = name.to_string();
        self.start_restore(name, None);
    }
}

fn entry_key(entry: &trash::TrashEntry, payload: Option<(u64, u64, i64, i64)>) -> String {
    serde_json::json!([
        entry.info_path.as_os_str().as_bytes(),
        entry.info_identity,
        payload,
        entry.original.as_os_str().as_bytes(),
        entry.deletion_date
    ])
    .to_string()
}

#[cfg(test)]
fn display_key(entry: &trash::TrashEntry) -> String {
    use std::os::unix::fs::MetadataExt;
    let payload = entry
        .object_path
        .symlink_metadata()
        .ok()
        .map(|m| (m.dev(), m.ino(), m.ctime(), m.ctime_nsec()));
    entry_key(entry, payload)
}

fn snapshot(view: trash::PanelEntries, stop: &CancellationToken) -> Result<Snapshot, String> {
    if stop.is_cancelled() {
        return Err("cancelled".into());
    }
    if view.rows.is_empty() && view.problems.is_empty() && trash::home_trash().is_none() {
        return Err(crate::model::message("trash_home_missing", &[]).to_string());
    }
    let mut rows = Vec::with_capacity(view.rows.len());
    let mut displayed = std::collections::HashMap::with_capacity(view.rows.len());
    for row in view.rows {
        if stop.is_cancelled() {
            return Err("cancelled".into());
        }
        let entry = row.entry;
        let key = entry_key(&entry, row.payload);
        if displayed.contains_key(&key) {
            continue;
        }
        let scope = entry
            .object_path
            .parent()
            .and_then(Path::parent)
            .filter(|_| row.mounted)
            .map(|p| p.to_string_lossy())
            .unwrap_or_default();
        rows.push(serde_json::json!({
            "name":entry.name.to_string_lossy(),
            "key":key,
            "original":entry.original.to_string_lossy(),
            "conflict":row.conflict,
            "date":entry.deletion_date,
            "scope":scope,
        }));
        displayed.insert(key, entry);
    }
    if stop.is_cancelled() {
        return Err("cancelled".into());
    }
    Ok(Snapshot {
        entries: serde_json::Value::Array(rows).to_string(),
        problems: serde_json::json!(view.problems).to_string(),
        displayed: std::sync::Arc::new(displayed),
    })
}

async fn read_panel(stop: &CancellationToken) -> (Result<Snapshot, String>, String) {
    if stop.is_cancelled() {
        return (Err("cancelled".into()), String::new());
    }
    #[cfg(test)]
    if panic_probe_enabled() {
        return (snapshot(trash::PanelEntries::default(), stop), String::new());
    }
    let home_only = std::env::args_os().any(|arg| arg == "--smoke-test");
    let context = || {
        let mut cx = job_context(stop);
        cx.deadline = Some(std::time::Instant::now() + std::time::Duration::from_secs(2));
        cx
    };
    let view = match trash::panel_entries(home_only, context()).await {
        Ok(view) => view,
        Err(e) => return (Err(e.to_string()), String::new()),
    };
    // Only CPU work is left here. No mount probes on Tokio's blocking pool.
    let token = stop.clone();
    let rows = tokio::task::spawn_blocking(move || snapshot(view, &token))
        .await
        .map_err(|error| blocking_failure("trash.snapshot", error))
        .and_then(|v| v);
    if rows.is_err() || stop.is_cancelled() {
        return (rows, String::new());
    }
    (rows, total_text(trash::panel_size(home_only, context()).await))
}

fn total_text(result: Result<u64, hics_fm_vfs::VfsError>) -> String {
    match result {
        Ok(n) => n.to_string(),
        Err(e) => {
            tracing::warn!(code = e.code(), "trash size unavailable");
            String::new()
        },
    }
}

async fn alternative_path(original: &Path, stop: &CancellationToken) -> std::io::Result<PathBuf> {
    let parent = original.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
    use hics_fm_vfs::{Follow, StatSync, VfsBackend, VfsError};
    let mut cx = job_context(stop);
    cx.deadline = Some(std::time::Instant::now() + std::time::Duration::from_secs(10));
    let stem = original.file_stem().ok_or(std::io::ErrorKind::InvalidInput)?;
    for counter in 1..=100 {
        if stop.is_cancelled() {
            return Err(std::io::ErrorKind::Interrupted.into());
        }
        let mut leaf = stem.to_os_string();
        if counter == 1 {
            leaf.push(" (restored)");
        } else {
            leaf.push(format!(" (restored {counter})"));
        }
        if let Some(extension) = original.extension() {
            leaf.push(".");
            leaf.push(extension);
        }
        let candidate = parent.join(leaf);
        let uri = hics_fm_core::Uri::from_absolute_bytes(candidate.as_os_str().as_bytes())
            .map_err(|_| std::io::ErrorKind::InvalidInput)?;
        let result = hics_fm_backend_local::LocalBackend
            .stat(&uri, Follow::NoFollow, StatSync::Refresh, cx.child())
            .await;
        if stop.is_cancelled() {
            return Err(std::io::ErrorKind::Interrupted.into());
        }
        match result {
            Ok(_) => {},
            Err(VfsError::NotFound { .. }) => return Ok(candidate),
            Err(VfsError::Timeout) => return Err(std::io::ErrorKind::TimedOut.into()),
            Err(e) => return Err(std::io::Error::other(e)),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

async fn verified_pair(
    entry: trash::TrashEntry,
    key: String,
    cx: &hics_fm_vfs::OpContext,
) -> Result<(trash::TrashEntry, hics_fm_vfs::LocalIdentity), hics_fm_vfs::VfsError> {
    use hics_fm_vfs::{Follow, StatSync, VfsBackend, VfsError};
    let uri = hics_fm_core::Uri::from_absolute_bytes(entry.object_path.as_os_str().as_bytes())
        .map_err(|e| VfsError::InvalidInput(e.to_string()))?;
    let changed = || VfsError::SourceChanged { uri: uri.clone() };
    let backend = hics_fm_backend_local::LocalBackend;
    let metadata = backend.stat(&uri, Follow::NoFollow, StatSync::Refresh, cx.child()).await?;
    let expected = metadata.local_identity.ok_or_else(changed)?;
    let timestamp = metadata.ctime.ok_or_else(changed)?;
    let dev = libc::makedev(expected.device_major, expected.device_minor);
    if entry_key(&entry, Some((dev, expected.inode, timestamp.sec, i64::from(timestamp.nsec))))
        != key
    {
        return Err(changed());
    }
    let as_uri = |p: &Path| {
        hics_fm_core::Uri::from_absolute_bytes(p.as_os_str().as_bytes()).map_err(|_| changed())
    };
    let info = backend
        .stat(&as_uri(&entry.info_path)?, Follow::NoFollow, StatSync::Refresh, cx.child())
        .await?
        .local_identity
        .ok_or_else(changed)?;
    let current =
        backend.resolve_trashed(&uri, &as_uri(&entry.original)?, info, cx.child()).await?;
    if current != entry {
        return Err(changed());
    }
    cx.check()?;
    Ok((entry, expected))
}

async fn restore_confirmed(
    displayed: Displayed,
    key: String,
    alternative: Option<String>,
    token: CancellationToken,
) -> Result<Option<String>, String> {
    if token.is_cancelled() {
        return Ok(None);
    }
    let entry = displayed.get(&key).cloned().ok_or("trash selection changed")?;
    let destination = match alternative {
        None => match alternative_path(&entry.original, &token).await {
            Ok(path) => path,
            Err(_) if token.is_cancelled() => return Ok(None),
            Err(error) => return Err(error.to_string()),
        },
        Some(name) if name.is_empty() => entry.original.clone(),
        Some(name) => PathBuf::from(name),
    };
    let target = hics_fm_core::Uri::from_absolute_bytes(destination.as_os_str().as_bytes())
        .map_err(|e| e.to_string())?;
    let parent = destination.parent().ok_or("missing restore parent")?;
    let folder = hics_fm_core::Uri::from_absolute_bytes(parent.as_os_str().as_bytes())
        .map_err(|e| e.to_string())?;
    let cx = job_context(&token);
    let (entry, expected) = match verified_pair(entry, key, &cx).await {
        Ok(pair) => pair,
        Err(hics_fm_vfs::VfsError::Cancelled) if token.is_cancelled() => return Ok(None),
        Err(error) => return Err(crate::model::message(error.code(), &[]).to_string()),
    };
    let engine = crate::operations::engine().await.map_err(|e| e.to_string())?;
    if token.is_cancelled() {
        return Ok(None);
    }
    // Never race this future against cancellation. A rename may already have committed.
    match engine
        .execute(
            hics_fm_ops::Mutation::RestoreTrash { entry: Box::new(entry), target, expected },
            cx,
        )
        .await
    {
        Ok(_) => Ok(Some(folder.as_str().to_owned())),
        Err(hics_fm_ops::OperationError::Backend(hics_fm_vfs::VfsError::Cancelled))
            if token.is_cancelled() =>
        {
            Ok(None)
        },
        Err(hics_fm_ops::OperationError::Backend(error)) => {
            Err(crate::model::message(error.code(), &[]).to_string())
        },
        Err(error) => Err(error.to_string()),
    }
}

fn job_context(token: &CancellationToken) -> hics_fm_vfs::OpContext {
    let mut cx = hics_fm_vfs::OpContext::new(hics_fm_core::DirGeneration(0));
    cx.cancellation = token.child_token();
    cx
}

async fn purge_confirmed(
    displayed: Displayed,
    keys: Vec<String>,
    token: &CancellationToken,
    mut committed: impl FnMut(),
) -> Result<(), String> {
    // Validate the entire selection before deleting the first item. The
    // per-entry check below still catches changes while processing a batch.
    let mut unique = std::collections::HashSet::new();
    let mut entries = Vec::with_capacity(keys.len());
    for key in keys {
        if token.is_cancelled() {
            return Ok(());
        }
        if !unique.insert(key.clone()) {
            return Err("duplicate trash key".into());
        }
        let entry = displayed.get(&key).cloned().ok_or("trash selection changed")?;
        match verified_pair(entry, key.clone(), &job_context(token)).await {
            Ok((checked, _)) => entries.push((key, checked)),
            Err(hics_fm_vfs::VfsError::Cancelled) if token.is_cancelled() => return Ok(()),
            Err(e) => return Err(e.to_string()),
        }
    }
    if token.is_cancelled() {
        return Ok(());
    }
    let engine = crate::operations::engine().await.map_err(|e| e.to_string())?;
    for (key, entry) in entries {
        if token.is_cancelled() {
            break;
        }
        // A stop while waiting for an engine or filesystem slot must reach
        // admission. Keep the parent token independent of per-entry cleanup.
        let cx = job_context(token);
        let (entry, expected) = match verified_pair(entry, key, &cx).await {
            Ok(pair) => pair,
            Err(hics_fm_vfs::VfsError::Cancelled) if token.is_cancelled() => break,
            Err(error) => return Err(error.to_string()),
        };
        if token.is_cancelled() {
            break;
        }
        // Never drop execute on cancellation. Once the syscall starts the
        // worker must finish, and a late Stop must not hide a commit or error.
        match engine
            .execute(hics_fm_ops::Mutation::PurgeTrash { entry: Box::new(entry), expected }, cx)
            .await
        {
            Ok(_) => committed(),
            Err(hics_fm_ops::OperationError::Backend(hics_fm_vfs::VfsError::Cancelled))
                if token.is_cancelled() =>
            {
                break;
            },
            Err(error) => return Err(error.to_string()),
        }
    }
    Ok(())
}

fn blocking_failure(op_id: &'static str, error: tokio::task::JoinError) -> String {
    if error.is_panic() {
        tracing::error!(target: "hics_files", op_id, "background task panicked");
    }
    "trash_worker_failed".to_owned()
}

async fn guarded_job<T>(
    op_id: &'static str,
    job: impl std::future::Future<Output = Result<T, String>>,
) -> Result<T, String> {
    crate::worker::recover_worker(op_id, job)
        .await
        .unwrap_or_else(|()| Err("trash_worker_failed".to_owned()))
}

#[cfg(test)]
pub(crate) fn panic_probe_enabled() -> bool {
    std::env::var_os("HICS_FM_PROGRESS_QT_CHILD").is_some()
}

#[cfg(test)]
mod tests {
    use super::alternative_path;

    #[tokio::test]
    async fn cancelled_trash_listing_skips_io_and_allows_new_snapshot() -> Result<(), String> {
        use super::{CancellationToken, job_context, read_panel, snapshot, trash};

        let lifetime = CancellationToken::new();
        let read = lifetime.child_token();
        let work = job_context(&read);
        let fixture = || trash::PanelEntries { rows: vec![], problems: vec!["fixture".into()] };
        read.cancel();
        assert!(work.cancellation.is_cancelled(), "listing worker kept its live token");
        let (rows, size) = read_panel(&read).await;
        assert_eq!(rows.err().as_deref(), Some("cancelled"));
        assert!(size.is_empty(), "cancelled listing returned a total");
        assert!(snapshot(fixture(), &read).is_err(), "late snapshot survived cancellation");
        let retry = snapshot(fixture(), &lifetime.child_token())?;
        assert_eq!(retry.problems, r#"["fixture"]"#);
        Ok(())
    }

    #[tokio::test]
    async fn confirmed_snapshot_rejects_replaced_pairs() -> Result<(), Box<dyn std::error::Error>> {
        use super::{CancellationToken, display_key, job_context, trash, verified_pair};
        use std::{fs, os::unix::fs::PermissionsExt};
        // The data home is write-once. Never bind the parent test process to a fixture.
        if std::env::var_os("HICS_FM_TRASH_ROW_CHILD").is_none() {
            let out = std::process::Command::new(std::env::current_exe()?)
                .args([
                    "--exact",
                    "trash_model::tests::confirmed_snapshot_rejects_replaced_pairs",
                    "--nocapture",
                ])
                .env("HICS_FM_TRASH_ROW_CHILD", "1")
                .output()?;
            assert!(
                out.status.success()
                    && String::from_utf8_lossy(&out.stdout)
                        .contains("checked selection replacements"),
                "child did not exercise selection: {out:?}"
            );
            return Ok(());
        }
        let base = tempfile::tempdir()?;
        trash::install_data_home(base.path())?;
        let root = base.path().join("Trash");
        for dir in [&root, &root.join("files"), &root.join("info")] {
            fs::create_dir(dir)?;
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
        }
        for name in ["first", "second"] {
            fs::write(root.join("files").join(name), b"original")?;
            fs::write(
                root.join("info").join(format!("{name}.trashinfo")),
                format!("[Trash Info]\nPath=/{name}%FF\nDeletionDate=2026-03-01T04:05:06\n"),
            )?;
        }
        let location = trash::TrashLocation { root, mount_scoped: false };
        let (mut entries, issues) = trash::list(&location)?;
        assert_eq!(entries.len(), 2, "unexpected fixture problems {issues:?}");
        let a = entries.pop().ok_or("missing first")?;
        let b = entries.pop().ok_or("missing second")?;
        let token = CancellationToken::new();
        let cx = job_context(&token);
        let first = display_key(&a);
        let second = display_key(&b);
        let snapshot = std::sync::Arc::new(std::collections::HashMap::from([
            (first.clone(), a.clone()),
            (second.clone(), b.clone()),
        ]));
        verified_pair(a.clone(), first.clone(), &cx).await?;
        verified_pair(b.clone(), second.clone(), &cx).await?;
        fs::rename(&b.object_path, base.path().join("held"))?;
        fs::write(&b.object_path, b"replacement")?;
        let mut done = 0;
        let result =
            super::purge_confirmed(snapshot.clone(), vec![first.clone(), second], &token, || {
                done += 1
            })
            .await;
        assert!(result.is_err(), "accepted a replaced second payload");
        assert_eq!(done, 0);
        assert_eq!(fs::read(&a.object_path)?, b"original");
        assert_eq!(fs::read(&b.object_path)?, b"replacement");
        let body = fs::read(&a.info_path)?;
        fs::rename(&a.info_path, base.path().join("held-info"))?;
        fs::write(&a.info_path, body)?;
        assert!(verified_pair(a, first, &cx).await.is_err(), "accepted a replaced description");
        let unknown =
            super::restore_confirmed(snapshot, "unknown".into(), Some(String::new()), token).await;
        assert_eq!(unknown, Err("trash selection changed".into()));
        println!("checked selection replacements");
        Ok(())
    }

    #[test]
    fn panic_progress_qt() -> Result<(), Box<dyn std::error::Error>> {
        if !super::panic_probe_enabled() {
            let fixture = tempfile::tempdir()?;
            let page = fixture.path().join("Progress.qml");
            let pair = fixture.path().join("pair");
            std::fs::create_dir(fixture.path().join("broken"))?;
            std::fs::create_dir(fixture.path().join("data"))?;
            std::fs::create_dir(&pair)?;
            for name in ["alpha", "beta"] {
                std::fs::write(pair.join(name), name)?;
            }
            std::fs::create_dir_all(fixture.path().join("tree/child"))?;
            let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../qa/restore-progress/panic_progress.qml");
            std::fs::copy(source, &page)?;
            let inputs = fixture.path().join("inputs");
            std::fs::create_dir(&inputs)?;
            std::fs::write(inputs.join("keep.zip"), b"original")?;
            std::fs::create_dir(fixture.path().join("destination"))?;
            let output = std::process::Command::new(std::env::current_exe()?)
                .args(["--exact", "trash_model::tests::panic_progress_qt", "--test-threads=1"])
                .env("HICS_FM_PROGRESS_QT_CHILD", page)
                .env("QT_FORCE_STDERR_LOGGING", "1")
                .env("XDG_DATA_HOME", fixture.path().join("data"))
                .env("XDG_CACHE_HOME", fixture.path().join("cache"))
                .env("XDG_CONFIG_HOME", fixture.path().join("config"))
                .env("XDG_STATE_HOME", fixture.path().join("state"))
                .env("XDG_RUNTIME_DIR", fixture.path())
                .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent")
                .env("HOME", fixture.path())
                .env("QT_QPA_PLATFORM", "offscreen")
                .env("QT_QUICK_BACKEND", "software")
                .env("QML_DISABLE_DISK_CACHE", "1")
                .output()?;
            assert_eq!(std::fs::read(inputs.join("keep.zip"))?, b"original");
            assert_eq!(std::fs::read_dir(fixture.path().join("destination"))?.count(), 0);
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                output.status.success() && stdout.contains("1 passed"),
                "Qt child failed: {stdout} {}",
                String::from_utf8_lossy(&output.stderr)
            );
            let trash = fixture.path().join("data/Trash");
            assert_eq!(std::fs::read_dir(&pair)?.count(), 1);
            assert_eq!(std::fs::read_dir(trash.join("files"))?.count(), 1);
            for name in ["alpha", "beta"] {
                let original = pair.join(name);
                let moved = trash.join("files").join(name);
                assert_ne!(original.exists(), moved.exists());
                if moved.exists() {
                    assert_eq!(std::fs::read(moved)?, name.as_bytes());
                    let info = trash.join("info").join(format!("{name}.trashinfo"));
                    assert!(
                        std::fs::read_to_string(info)?.contains(&format!("/pair/{name}\n")),
                        "trash metadata lost original pair member {name}"
                    );
                } else {
                    assert_eq!(std::fs::read(original)?, name.as_bytes());
                }
            }
            return Ok(());
        }
        let page = std::env::var("HICS_FM_PROGRESS_QT_CHILD")?;
        let url = cxx_qt_lib::QUrl::from_local_file(&super::QString::from(&page));
        let runtime =
            tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
        let profile = crate::QtProfile::from_environment()?;
        crate::install_trash_data_home(std::env::var("XDG_DATA_HOME")?)?;
        let status = crate::with_profile(&runtime, &profile, |_| {
            let mut app = cxx_qt_lib::QGuiApplication::new();
            let mut engine = cxx_qt_lib::QQmlApplicationEngine::new();
            engine.pin_mut().load(&url);
            if !crate::engine_ready(&engine) {
                return 1;
            }
            app.pin_mut().exec()
        })
        .ok_or("failed to bind the Qt runtime")?;
        assert_eq!(status, 0, "Qt progress probe failed");
        assert_eq!(super::LATE_PROGRESS.load(std::sync::atomic::Ordering::Acquire), 4);
        Ok(())
    }

    #[tokio::test]
    async fn panic_after_stop_keeps_committed_count_and_reports_failure() {
        let token = super::CancellationToken::new();
        let mut done = 0;
        let result: Result<(), String> = super::guarded_job("trash.purge", async {
            done += 1;
            token.cancel();
            tokio::task::yield_now().await;
            std::panic::resume_unwind(Box::new("private payload"))
        })
        .await;
        assert_eq!(done, 1);
        assert_eq!(result, Err("trash_worker_failed".to_owned()));
    }

    #[tokio::test]
    async fn restore_cancelled_before_lookup_skips_both_destinations() {
        for alternative in [None, Some(String::new())] {
            let token = super::CancellationToken::new();
            token.cancel();
            let result = super::restore_confirmed(
                super::Displayed::default(),
                String::new(),
                alternative,
                token,
            )
            .await;
            assert_eq!(result, Ok(None));
        }
    }

    #[test]
    fn purge_stop_reaches_waiting_worker_without_cancelling_siblings_on_cleanup() {
        let stop = super::CancellationToken::new();
        let finished = super::job_context(&stop);
        let waiting = super::job_context(&stop).child().child();
        finished.cancellation.cancel();
        assert!(waiting.check().is_ok(), "entry cleanup cancelled a sibling");
        stop.cancel();
        assert!(
            matches!(waiting.check(), Err(hics_fm_vfs::VfsError::Cancelled)),
            "queued purge lost the caller's cancellation token"
        );
    }

    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    #[test]
    fn unavailable_volume_suppresses_partial_trash_total() -> std::io::Result<()> {
        use super::trash::TrashLocation;
        use hics_fm_backend_local::trash_sizes::refresh_all;
        let temp = tempfile::tempdir()?;
        let location =
            |name: &str| TrashLocation { root: temp.path().join(name), mount_scoped: false };
        std::fs::create_dir_all(temp.path().join("one/files"))?;
        std::fs::write(temp.path().join("one/files/data"), vec![1; 8192])?;
        std::fs::create_dir(temp.path().join("two"))?;
        std::fs::write(temp.path().join("two/files"), b"invalid")?;
        assert!(
            super::total_text(refresh_all(&[location("one")])).parse::<u64>().is_ok_and(|n| n > 0),
            "missing valid size"
        );
        assert!(
            super::total_text(refresh_all(&[location("one"), location("two")])).is_empty(),
            "partial sum exposed"
        );
        Ok(())
    }

    #[tokio::test]
    async fn cancelled_alternative_never_returns_a_free_name() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let stop = super::CancellationToken::new();
        stop.cancel();
        let result = alternative_path(&dir.path().join("free.txt"), &stop).await;
        assert!(
            matches!(result, Err(error) if error.kind() == std::io::ErrorKind::Interrupted),
            "cancelled name selection should report Interrupted even when the path is free"
        );
        Ok(())
    }

    #[tokio::test]
    async fn alternative_keeps_extension_and_avoids_taken_names() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let original = dir.path().join("report.txt");
        let first = alternative_path(&original, &super::CancellationToken::new()).await?;
        assert_eq!(first, dir.path().join("report (restored).txt"));
        std::os::unix::fs::symlink("missing", &first)?;
        assert_eq!(
            alternative_path(&original, &super::CancellationToken::new()).await?,
            dir.path().join("report (restored 2).txt")
        );
        for n in 2..=100 {
            std::fs::write(dir.path().join(format!("report (restored {n}).txt")), b"x")?;
        }
        let outcome = alternative_path(&original, &super::CancellationToken::new()).await;
        assert!(
            matches!(outcome, Err(ref e) if e.kind()==std::io::ErrorKind::AlreadyExists),
            "exhausted alternatives for {original:?} should report AlreadyExists, got {outcome:?}"
        );
        Ok(())
    }

    #[tokio::test]
    async fn alternative_for_name_without_extension() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        for (name, expected) in [
            (b"README".as_slice(), b"README (restored)".as_slice()),
            (b"a\xff.\xfe", b"a\xff (restored).\xfe"),
        ] {
            assert_eq!(
                alternative_path(
                    &dir.path().join(OsStr::from_bytes(name)),
                    &super::CancellationToken::new()
                )
                .await?,
                dir.path().join(OsStr::from_bytes(expected))
            );
        }
        Ok(())
    }
}
