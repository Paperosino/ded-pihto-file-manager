//! One application-owned, event-driven XDG policy observer; never refreshes a page.
use hics_fm_backend_local::ReactorFd;
use hics_fm_backend_local::inotify as sys;
use std::os::unix::ffi::OsStrExt;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::{Path, PathBuf},
};
use tokio_util::sync::CancellationToken;

#[derive(Clone)]
pub(super) struct Source {
    home: Option<Vec<u8>>,
    path: Option<PathBuf>,
    #[cfg(test)]
    read_gate: Option<std::sync::Arc<tests::ReadGate>>,
}
impl Source {
    pub(super) fn environment() -> Self {
        let home = super::home_bytes().filter(|bytes| super::path_uri(bytes).is_some());
        let path = super::views_path()
            .and_then(|path| path.parent()?.parent().map(|base| base.join("user-dirs.dirs")));
        Self {
            home,
            path,
            #[cfg(test)]
            read_gate: None,
        }
    }
    pub(super) fn read(&self) -> io::Result<BTreeSet<String>> {
        #[cfg(test)]
        if let Some(gate) = &self.read_gate {
            gate.wait();
        }
        let body = match &self.path {
            Some(path) => super::read_bounded(path, super::USER_DIRS_BUDGET)?.unwrap_or_default(),
            None => Vec::new(),
        };
        Ok(super::important_places(self.home.as_deref(), &body))
    }
}
pub(crate) struct Observation {
    fd: ReactorFd,
    names: BTreeMap<i32, Vec<Vec<u8>>>,
}
impl Observation {
    // Runs on the blocking pool. Every existing ancestor observes the next path
    // component, including the nearest existing parent when .config is absent.
    #[must_use = "handle the opened resource or propagate the failure"]
    pub(crate) fn open(path: &Path) -> io::Result<Self> {
        if !path.is_absolute()
            || path.as_os_str().as_bytes().len() > 4096
            || path.components().count() > 128
        {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid XDG watch path"));
        }
        let fd = sys::open()?;
        let mut names: BTreeMap<i32, Vec<Vec<u8>>> = BTreeMap::new();
        let mut branches = Vec::new();
        let mut child = path;
        while let Some(parent) = child.parent() {
            if let Some(name) = child.file_name() {
                branches.push((parent, name));
            }
            child = parent;
        }
        // Root first: replacement during descendant registration is already queued.
        for (parent, name) in branches.into_iter().rev() {
            match sys::add(&fd, parent) {
                Ok(wd) => names.entry(wd).or_default().push(name.as_bytes().to_vec()),
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::NotFound
                            | io::ErrorKind::NotADirectory
                            | io::ErrorKind::PermissionDenied
                    ) => {},
                Err(error) => return Err(error),
            }
        }
        if names.is_empty() {
            return Err(io::Error::new(io::ErrorKind::NotFound, "no XDG watch ancestor"));
        }
        Ok(Self { fd: ReactorFd::new(fd)?, names })
    }
    fn drain(&self) -> io::Result<bool> {
        let mut dirty = false;
        let mut buffer = [0u8; 65536];
        // Bounded even when another process continuously modifies this directory.
        for _ in 0..16 {
            match sys::read(self.fd.get_ref(), &mut buffer) {
                Ok(0) => return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "inotify EOF")),
                Ok(size) => {
                    dirty |= relevant(
                        buffer
                            .get(..size)
                            .ok_or_else(|| io::Error::other("invalid inotify read"))?,
                        &self.names,
                    )?
                },
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(dirty),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
        }
        Ok(true)
    }
    pub(crate) async fn changed(&self) -> io::Result<()> {
        loop {
            let mut ready = self.fd.readable().await?;
            let dirty = self.drain()?;
            ready.clear_ready();
            if dirty {
                return Ok(());
            }
        }
    }
}
fn relevant(bytes: &[u8], names: &BTreeMap<i32, Vec<Vec<u8>>>) -> io::Result<bool> {
    let mut rest = bytes;
    let mut dirty = false;
    while !rest.is_empty() {
        let (header, tail) =
            rest.split_at_checked(16).ok_or_else(|| io::Error::other("short inotify header"))?;
        let mut words = header.chunks_exact(4);
        let mut word = || -> io::Result<[u8; 4]> {
            words
                .next()
                .and_then(|w| w.try_into().ok())
                .ok_or_else(|| io::Error::other("short inotify word"))
        };
        let wd = i32::from_ne_bytes(word()?);
        let mask = u32::from_ne_bytes(word()?);
        let _cookie = word()?;
        let length = usize::try_from(u32::from_ne_bytes(word()?)).map_err(io::Error::other)?;
        let (record, next) =
            tail.split_at_checked(length).ok_or_else(|| io::Error::other("short inotify name"))?;
        let name = record.split(|byte| *byte == 0).next().unwrap_or_default();
        dirty |= mask & libc::IN_Q_OVERFLOW != 0
            || names.get(&wd).is_some_and(|expected| {
                mask & (libc::IN_IGNORED
                    | libc::IN_DELETE_SELF
                    | libc::IN_MOVE_SELF
                    | libc::IN_UNMOUNT)
                    != 0
                    || expected.iter().any(|expected| expected == name)
            });
        rest = next;
    }
    Ok(dirty)
}

/// Application lifetime guard for the shared user-directory observer.
/// Dropping cancels publication; call `shutdown` to also await its owned worker.
pub struct ImportantPlacesWatch {
    cancellation: CancellationToken,
    task: Option<tokio::task::JoinHandle<()>>,
}
impl ImportantPlacesWatch {
    /// Cancel observation and await any already-started bounded configuration read.
    pub async fn shutdown(self) {
        if let Err(error) = self.shutdown_checked().await {
            tracing::warn!(target:"hics_files", cancelled=error.is_cancelled(), "Places observer stopped unexpectedly");
        }
    }

    /// Cancel and join the observer, propagating failure to the session supervisor.
    ///
    /// # Errors
    /// Returns the worker join error if the worker panicked or was aborted.
    pub async fn shutdown_checked(mut self) -> Result<(), tokio::task::JoinError> {
        self.cancellation.cancel();
        if let Some(task) = self.task.as_mut() {
            task.await?;
        }
        Ok(())
    }
}
impl Drop for ImportantPlacesWatch {
    fn drop(&mut self) {
        self.cancellation.cancel();
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}
async fn prepare(source: Source) -> io::Result<(Observation, io::Result<BTreeSet<String>>)> {
    tokio::task::spawn_blocking(move || {
        let path = source
            .path
            .as_deref()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no configuration directory"))?;
        // Register BEFORE reading: a concurrent atomic replacement must leave an
        // event queued on this new descriptor and invalidate the resulting snapshot.
        let observation = Observation::open(path)?;
        Ok((observation, source.read()))
    })
    .await
    .map_err(io::Error::other)?
}
pub(super) async fn start() -> io::Result<ImportantPlacesWatch> {
    start_with(Source::environment(), super::apply_important_places).await
}
async fn start_with(
    source: Source,
    publish: impl Fn(BTreeSet<String>) -> io::Result<()> + Send + 'static,
) -> io::Result<ImportantPlacesWatch> {
    let (mut observation, mut policy) = prepare(source.clone()).await?;
    let cancellation = CancellationToken::new();
    let token = cancellation.clone();
    let task = tokio::spawn(async move {
        loop {
            // Serial ownership is the generation barrier: no older read can finish
            // after a newer read. A queued event is one dirty bit, not another task.
            let dirty = match observation.drain() {
                Ok(dirty) => dirty,
                Err(error) => {
                    tracing::warn!(target: "hics_files", component = "important_places_watch", detail = %error, "hics user-directories observer stopped");
                    return;
                },
            };
            if token.is_cancelled() {
                return;
            }
            if !dirty {
                match policy {
                    Ok(places) => {
                        if let Err(error) = publish(places) {
                            tracing::warn!(target: "hics_files", component = "important_places_watch", detail = %error, "hics user-directories update failed");
                        }
                    },
                    Err(error) => {
                        tracing::warn!(target: "hics_files", component = "important_places_watch", detail = %error, "hics user-directories read failed; retaining last policy")
                    },
                }
                tokio::select! {
                    biased;
                    _ = token.cancelled() => return,
                    changed = observation.changed() => {
                        if let Err(error) = changed { tracing::warn!(target: "hics_files", component = "important_places_watch", detail = %error, "hics user-directories observer stopped"); return; }
                    }
                }
            }
            if token.is_cancelled() {
                return;
            }
            // Await the worker even if cancelled. It owns all data, never a QObject.
            match prepare(source.clone()).await {
                Ok((new_observation, new_policy)) => {
                    observation = new_observation;
                    policy = new_policy;
                },
                Err(error) => {
                    tracing::warn!(target: "hics_files", component = "important_places_watch", detail = %error, "hics user-directories observer stopped");
                    return;
                },
            }
        }
    });
    Ok(ImportantPlacesWatch { cancellation, task: Some(task) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_core::{FolderKey, ViewState, ViewStore};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    #[tokio::test]
    async fn shutdown_reports_lost_worker() {
        let task = tokio::spawn(std::future::pending::<()>());
        task.abort();
        let observer =
            ImportantPlacesWatch { cancellation: CancellationToken::new(), task: Some(task) };
        assert!(
            observer.shutdown_checked().await.is_err_and(|e| e.is_cancelled()),
            "lost observer reported successful shutdown"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn interrupted_shutdown_aborts_pending_observer() -> io::Result<()> {
        let (held, released) = tokio::sync::oneshot::channel::<()>();
        let task = tokio::spawn(async move {
            let _guard = held;
            std::future::pending::<()>().await;
        });
        let cancellation = CancellationToken::new();
        let observer =
            ImportantPlacesWatch { cancellation: cancellation.clone(), task: Some(task) };
        let mut shutdown = Box::pin(observer.shutdown());
        let state = std::future::Future::poll(
            shutdown.as_mut(),
            &mut std::task::Context::from_waker(std::task::Waker::noop()),
        );
        assert!(state.is_pending(), "shutdown did not wait for the pending task");
        drop(shutdown);
        assert!(cancellation.is_cancelled(), "observer did not receive cancellation");
        assert!(
            tokio::time::timeout(Duration::from_secs(2), released).await?.is_err(),
            "unexpected observer output"
        );
        Ok(())
    }

    #[tokio::test]
    async fn unlinked_config_close_does_not_refresh_replacement() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("user-dirs.dirs");
        let old = std::fs::File::create(&path)?;
        let watch = Observation::open(&path)?;
        std::fs::remove_file(&path)?;
        assert!(watch.drain()?, "unlink must invalidate the policy");
        let replacement = std::fs::File::create(&path)?;
        assert!(watch.drain()?, "replacement must be observed");
        drop(old);
        assert!(!watch.drain()?, "closing the unlinked inode must be silent");
        drop(replacement);
        assert!(watch.drain()?, "close-write on the replacement must still refresh");
        Ok(())
    }

    #[derive(Default)]
    pub(super) struct ReadGate {
        armed: std::sync::atomic::AtomicBool,
        entered: tokio::sync::Notify,
        released: Mutex<bool>,
        release: std::sync::Condvar,
    }
    impl ReadGate {
        pub(super) fn wait(&self) {
            if self.armed.swap(false, std::sync::atomic::Ordering::SeqCst) {
                self.entered.notify_one();
                let mut released =
                    self.released.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                while !*released {
                    released = self
                        .release
                        .wait(released)
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                }
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn cancellation_awaits_started_read_and_rejects_its_late_result()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("user-dirs.dirs");
        let gate = Arc::new(ReadGate::default());
        let source = Source {
            home: Some(b"/home/test".to_vec()),
            path: Some(path.clone()),
            read_gate: Some(gate.clone()),
        };
        let (sender, mut receiver) = tokio::sync::watch::channel(BTreeSet::new());
        let guard = start_with(source, move |places| {
            sender.send_replace(places);
            Ok(())
        })
        .await?;
        expect_policy(&mut receiver, "file:///home/test/Documents").await?;
        gate.armed.store(true, std::sync::atomic::Ordering::SeqCst);
        std::fs::write(&path, b"XDG_DOCUMENTS_DIR=\"/late-result\"\n")?;
        let entered = tokio::time::timeout(Duration::from_secs(5), gate.entered.notified()).await;
        guard.cancellation.cancel();
        // Release even on timeout so a failed test cannot strand its blocking worker.
        *gate.released.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = true;
        gate.release.notify_all();
        tokio::time::timeout(Duration::from_secs(5), guard.shutdown_checked()).await??;
        entered?;
        assert!(
            !receiver.borrow().contains("file:///late-result"),
            "cancelled read published late-result"
        );
        assert!(receiver.has_changed().is_err(), "watch channel survived cancellation");
        Ok(())
    }

    async fn expect_policy(
        receiver: &mut tokio::sync::watch::Receiver<BTreeSet<String>>,
        expected: &str,
    ) -> Result<(), Box<dyn std::error::Error>> {
        tokio::time::timeout(
            Duration::from_secs(5),
            receiver.wait_for(|set| set.contains(expected)),
        )
        .await??;
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn real_events_replace_delete_recreate_and_preserve_view_state()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let home = temp.path().join("home");
        std::fs::create_dir(&home)?;
        let config = temp.path().join("missing/config");
        let path = config.join("user-dirs.dirs");
        let source = Source {
            home: Some(home.as_os_str().as_bytes().to_vec()),
            path: Some(path.clone()),
            read_gate: None,
        };
        let old = temp.path().join("external-old");
        let new = temp.path().join("external-new");
        let old_uri = super::super::path_uri(old.as_os_str().as_bytes()).ok_or("old URI")?;
        let new_uri = super::super::path_uri(new.as_os_str().as_bytes()).ok_or("new URI")?;
        let default_uri = super::super::path_uri(home.join("Documents").as_os_str().as_bytes())
            .ok_or("default URI")?;
        let mut views = ViewStore::default();
        views.remember(&FolderKey { path: &old_uri, important: false }, &{
            let mut settings = ViewState::default();
            settings.zoom = 77;
            settings
        });
        let snapshot = views.snapshot();
        // LOCK: Test owner and observer mutate the same live policy snapshot.
        let state = Arc::new(Mutex::new(super::super::RuntimeStore {
            views,
            protected: BTreeSet::new(),
            session: Default::default(),
        }));
        let observed = state.clone();
        let (sender, mut receiver) = tokio::sync::watch::channel(BTreeSet::new());
        let guard = start_with(source, move |places| {
            let mut store = observed.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            assert!(
                store.views.set_important_paths(places.iter().cloned()),
                "changed important paths did not update view store"
            );
            store.protected = places.clone();
            sender.send_replace(places);
            Ok(())
        })
        .await?;
        expect_policy(&mut receiver, &default_uri).await?;
        // Parent did not exist at registration: only the existing ancestor can
        // deliver this event. Documents is outside the separately declared HOME.
        std::fs::create_dir_all(&config)?;
        std::fs::write(&path, format!("XDG_DOCUMENTS_DIR=\"{}\"\n", old.display()))?;
        expect_policy(&mut receiver, &old_uri).await?;
        let replacement = config.join("replacement");
        std::fs::write(&replacement, format!("XDG_DOCUMENTS_DIR=\"{}\"\n", new.display()))?;
        std::fs::rename(replacement, &path)?;
        expect_policy(&mut receiver, &new_uri).await?;
        assert!(!receiver.borrow().contains(&old_uri), "deleted place still present: {old_uri:?}");
        std::fs::remove_file(&path)?;
        expect_policy(&mut receiver, &default_uri).await?;
        std::fs::remove_dir(&config)?;
        std::fs::remove_dir(config.parent().ok_or("parent")?)?;
        std::fs::create_dir_all(&config)?;
        std::fs::write(&path, format!("XDG_DOCUMENTS_DIR=\"{}\"\n", old.display()))?;
        expect_policy(&mut receiver, &old_uri).await?;
        assert_eq!(
            state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).views.snapshot(),
            snapshot,
            "policy changes do not touch view fields, selection/scroll or LRU ages"
        );
        guard.shutdown_checked().await?;
        assert!(
            receiver.has_changed().is_err(),
            "shutdown awaited the task and dropped its publisher"
        );
        std::fs::write(&path, b"XDG_DOCUMENTS_DIR=\"/after-shutdown\"\n")?;
        assert!(
            state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .protected
                .contains(&old_uri),
            "old view protection changed incorrectly for {old_uri:?}"
        );
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn event_read_errors_preserve_policy_and_corrupt_preferences()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("user-dirs.dirs");
        std::fs::write(&path, b"XDG_DOCUMENTS_DIR=\"/external-documents\"\n")?;
        let source = Source {
            home: Some(b"/home/test".to_vec()),
            path: Some(path.clone()),
            read_gate: None,
        };
        let (watch, policy) = prepare(source.clone()).await?;
        let policy = policy?;
        assert!(
            policy.contains("file:///external-documents"),
            "initial external documents policy missing"
        );
        let prefs = temp.path().join("views.json");
        let corrupt = b"{broken preferences";
        std::fs::write(&prefs, corrupt)?;
        std::fs::write(&path, vec![b'x'; super::super::USER_DIRS_BUDGET + 1])?;
        tokio::time::timeout(Duration::from_secs(5), watch.changed()).await??;
        let (_, failed) = prepare(source.clone()).await?;
        assert!(
            failed.is_err(),
            "oversize is rejected before publication of any replacement policy"
        );
        assert!(
            policy.contains("file:///external-documents"),
            "read error discarded external documents policy"
        );
        assert_eq!(std::fs::read(&prefs)?, corrupt);
        std::fs::write(&path, b"XDG_DOCUMENTS_DIR=\"$(never execute)\"\n")?;
        let (_, malformed) = prepare(source).await?;
        assert!(
            malformed?.contains("file:///home/test/Documents"),
            "existing decoder uses safe defaults"
        );
        Ok(())
    }

    #[test]
    fn raw_names_overflow_and_ignored_events_are_decoded_without_alignment() -> io::Result<()> {
        fn record(wd: i32, mask: u32, name: &[u8]) -> Vec<u8> {
            let mut bytes = Vec::new();
            bytes.extend(wd.to_ne_bytes());
            bytes.extend(mask.to_ne_bytes());
            bytes.extend(0u32.to_ne_bytes());
            bytes.extend(u32::try_from(name.len()).unwrap_or(0).to_ne_bytes());
            bytes.extend(name);
            bytes
        }
        let names = [(7, vec![b"raw-\xff".to_vec()])].into();
        assert!(
            relevant(&record(7, libc::IN_MOVED_TO, b"raw-\xff\0"), &names)?,
            "raw non-UTF8 rename ignored"
        );
        assert!(
            !relevant(&record(7, libc::IN_CREATE, b"other\0"), &names)?,
            "unrelated create woke places watch"
        );
        assert!(
            relevant(&record(-1, libc::IN_Q_OVERFLOW, b""), &names)?,
            "queue overflow failed to force rescan"
        );
        assert!(
            relevant(&record(7, libc::IN_IGNORED, b""), &names)?,
            "ignored watch failed to trigger refresh"
        );
        let mut malformed = record(7, libc::IN_CREATE, b"other");
        malformed.pop();
        let mut events = record(-1, libc::IN_Q_OVERFLOW, b"");
        events.extend(malformed);
        assert!(relevant(&events, &names).is_err(), "dirty prefix must not hide a short name");
        assert!(relevant(&[0; 15], &names).is_err(), "15-byte truncated inotify record accepted");
        Ok(())
    }
}
