//! Runtime ownership stays with the host. Qt owns only a scoped GUI-thread binding.
use hics_fm_ops::UndoState;
use hics_fm_search::SearchPaths;
use std::{cell::RefCell, sync::OnceLock, thread};
use tokio::runtime::{Handle, Runtime};

static GUI_THREAD: OnceLock<thread::ThreadId> = OnceLock::new();
pub(crate) type InitialUndo = tokio::sync::watch::Receiver<Option<UndoState>>;
thread_local! {
    static INITIAL_UNDO: RefCell<Option<InitialUndo>> = const { RefCell::new(None) };
    static PRESENTED: RefCell<Option<tokio::sync::watch::Sender<bool>>> = const { RefCell::new(None) };
    static ACTIVE: RefCell<Option<(Handle, Option<SearchPaths>)>> = const { RefCell::new(None) };
}

struct Binding;

impl Drop for Binding {
    fn drop(&mut self) {
        INITIAL_UNDO.set(None);
        PRESENTED.set(None);
        ACTIVE.set(None);
    }
}

/// Bind the host runtime for the synchronous lifetime of a Qt session.
///
/// Returns None without invoking the callback on a different thread or nested
/// registration. The first caller fixes the process's Qt thread. Only this
/// thread may bind another runtime after the prior callback returns. Destroy
/// QML objects and drain operations before returning from the callback.
pub fn with_runtime<T>(runtime: &Runtime, session: impl FnOnce(&Runtime) -> T) -> Option<T> {
    with_search_profile(runtime, None, session)
}

/// Bind persistent search to host-selected paths. Without a profile the GUI
/// refuses persistent searches, background maintenance and index cleanup.
pub fn with_search_profile<T>(
    runtime: &Runtime,
    paths: Option<SearchPaths>,
    session: impl FnOnce(&Runtime) -> T,
) -> Option<T> {
    let _binding = install_runtime(runtime.handle(), paths, None)?;
    Some(session(runtime))
}

/// Register the process-wide Qt profile and bind this GUI runtime.
/// Returns None on a nested/wrong-thread call or if an earlier session chose
/// different persistence (including a session without a Qt profile).
pub fn with_profile<T>(
    runtime: &Runtime,
    profile: &crate::QtProfile,
    session: impl FnOnce(&Runtime) -> T,
) -> Option<T> {
    let _binding = install_runtime(runtime.handle(), Some(profile.search.clone()), Some(profile))?;
    Some(session(runtime))
}

fn install_runtime(
    handle: &Handle,
    paths: Option<SearchPaths>,
    profile: Option<&crate::QtProfile>,
) -> Option<Binding> {
    let current = thread::current().id();
    if GUI_THREAD.get_or_init(|| current) != &current {
        return None;
    }
    ACTIVE.with_borrow_mut(|active| {
        if active.is_some() || !crate::qt_profile::bind(profile) {
            return None;
        }
        PRESENTED.set(Some(tokio::sync::watch::channel(false).0));
        *active = Some((handle.clone(), paths));
        Some(Binding)
    })
}

/// Subscribe on the bound GUI thread before loading QML. A failed session
/// closes its own channel and cannot release a subsequent session's observers.
#[must_use]
pub fn presentation_signal() -> Option<tokio::sync::watch::Receiver<bool>> {
    PRESENTED.with_borrow(|slot| slot.as_ref().map(tokio::sync::watch::Sender::subscribe))
}

// Register before QML loads. The model takes the receiver once and
// shares it only with lookups that overlap the pending startup pass.
pub(crate) fn prepare_initial_undo() -> tokio::sync::watch::Sender<Option<UndoState>> {
    let (sender, receiver) = tokio::sync::watch::channel(None);
    if ACTIVE.with_borrow(Option::is_some) {
        INITIAL_UNDO.set(Some(receiver));
    }
    sender
}

pub(crate) fn take_initial_undo() -> Option<InitialUndo> {
    INITIAL_UNDO.take()
}

pub(crate) fn window_presented() {
    PRESENTED.with_borrow(|slot| {
        if let Some(tx) = slot {
            tx.send_if_modified(|presented| !std::mem::replace(presented, true));
        }
    });
}

pub(crate) fn runtime_handle() -> Option<Handle> {
    ACTIVE.with_borrow(|slot| slot.as_ref().map(|(handle, _)| handle.clone()))
}

pub(crate) fn search_paths() -> Option<SearchPaths> {
    ACTIVE.with_borrow(|slot| slot.as_ref().and_then(|(_, paths)| paths.clone()))
}

/// Called at the entry of every queued CXX-Qt callback, including release builds.
pub(crate) fn require_gui_thread() {
    assert_eq!(
        GUI_THREAD.get(),
        Some(&thread::current().id()),
        "UI callback outside application thread"
    );
    assert!(ACTIVE.with_borrow(Option::is_some), "UI callback outside host session");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{error::Error, sync::mpsc::TryRecvError};
    use tokio::runtime::Builder;

    // Keep the process-wide Qt thread invariant in a single test. Two idle
    // current-thread schedulers make queue ownership observable without sleeps.
    #[test]
    fn host_controls_dispatch_and_rebinding() -> Result<(), Box<dyn Error>> {
        let first = Builder::new_current_thread().build()?;
        let second = Builder::new_current_thread().build()?;
        let (tx, rx) = std::sync::mpsc::channel();
        let ambient = second.enter();
        assert!(runtime_handle().is_none(), "ambient runtime leaked before binding");
        let profile = SearchPaths::new("/config", "/cache")?;
        let task = with_search_profile(&first, Some(profile.clone()), |host| {
            assert_eq!(search_paths().as_ref(), Some(&profile));
            require_gui_thread();
            assert!(std::ptr::eq(host, &first), "wrong host runtime");
            assert_eq!(with_runtime(&second, |_| 1), None, "nested registration was accepted");
            thread::scope(|scope| {
                scope.spawn(|| {
                    assert!(runtime_handle().is_none(), "worker inherited the GUI binding");
                    assert_eq!(with_runtime(&second, |_| 1), None, "worker took the Qt thread");
                });
            });
            runtime_handle().map(|handle| handle.spawn(async move { tx.send(42) }))
        })
        .flatten()
        .ok_or("missing host task")?;
        assert!(runtime_handle().is_none(), "handle remained available after the callback");
        drop(ambient);
        second.block_on(tokio::task::yield_now());
        assert_eq!(rx.try_recv(), Err(TryRecvError::Empty), "wrong scheduler ran the task");
        first.block_on(task)??;
        assert_eq!(rx.try_recv()?, 42, "host task did not run");
        drop(first);

        assert_eq!(search_paths(), None);
        let stale = with_runtime(&second, |_| prepare_initial_undo()).ok_or("missing binding")?;
        assert!(stale.is_closed(), "abandoned binding retained its Undo receiver");
        let mut abandoned = with_runtime(&second, |_| presentation_signal())
            .flatten()
            .ok_or("no signal for abandoned session")?;
        assert!(abandoned.has_changed().is_err(), "session retained a sender");
        assert!(!*abandoned.borrow_and_update(), "abandoned session presented");
        with_runtime(&second, |_| -> Result<(), Box<dyn Error>> {
            assert!(take_initial_undo().is_none(), "prior session leaked its Undo lookup");
            let offer = prepare_initial_undo();
            let mut lookup = take_initial_undo().ok_or("missing first Undo lookup")?;
            assert!(take_initial_undo().is_none(), "second lookup reused startup replay");
            offer.send(None).map_err(|_| "first lookup disconnected")?;
            assert!(lookup.has_changed()?, "missing journal did not complete startup");
            assert_eq!(*lookup.borrow_and_update(), None, "missing journal produced an offer");
            let mut gate = presentation_signal().ok_or("missing frame signal")?;
            assert!(!*gate.borrow(), "stale frame from prior session");
            window_presented();
            assert!(gate.has_changed()?, "first frame did not wake observers");
            assert!(*gate.borrow_and_update(), "missing frame state");
            window_presented();
            assert!(!gate.has_changed()?, "duplicate frame retriggered observers");
            assert!(*presentation_signal().ok_or("late subscriber")?.borrow(), "lost frame");
            Ok(())
        })
        .ok_or("binding failed")??;
        let failure = with_runtime(&second, |_| {
            assert_eq!(search_paths(), None);
            Err::<(), _>("startup")
        });
        assert_eq!(failure, Some(Err("startup")), "startup failure was swallowed");
        assert!(runtime_handle().is_none(), "early return leaked the binding");
        let rebound =
            with_runtime(&second, |_| runtime_handle().map(|handle| handle.spawn(async { 17 })))
                .flatten()
                .ok_or("second host could not bind")?;
        assert_eq!(second.block_on(rebound)?, 17, "second host received stale work");
        Ok(())
    }
}
