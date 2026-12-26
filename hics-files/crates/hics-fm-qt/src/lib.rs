//! Rust/Qt projection bridge. Filesystem work stays on the Rust runtime and blocking pool.
mod activation;
#[cfg(feature = "fuzz")]
pub use activation::{fuzz_desktop_entry, fuzz_exec_string};
mod file_manager;
pub use file_manager::{DesktopOwner, desktop_owner};
mod batch_rename;
mod bookmarks;
mod busy;
#[cfg(test)]
mod catalog;
mod clipboard;
mod copy_job;
mod copy_sources;
mod index_search;
mod pools;
pub use pools::blocking_limit;
mod index_worker;
pub use hics_fm_backend_archive::archive_process;
pub use hics_fm_backend_archive::mount_runtime::sweep as sweep_archive_mounts;
pub use hics_fm_search::document_process;
pub use index_worker::index_process;
mod model;
mod mount_signals;
pub use mount_signals::monitor_mounts;
mod move_tree;
mod operations;
mod paste_job;
pub use places::places_json;
mod places;
mod preferences;
pub use preferences::install_report_reader;
mod preview;
mod properties_registry;
pub use preview::preview_isolation;
mod properties;
mod recovery;
mod relative_time;
mod report_pages;
mod report_store;
mod row;
pub use row::byte_order;
mod host_runtime;
#[cfg(debug_assertions)]
mod network_pressure;
mod network_runtime;
#[cfg(debug_assertions)]
pub use network_pressure::NetworkPressure;
pub use network_runtime::bind_network;
mod qt_profile;
pub mod search_text;
mod storage;
mod transfer_estimate;
mod trash_model;
pub use hics_fm_backend_local::trash::install_data_home as install_trash_data_home;
mod type_ahead;
mod view_store;
pub use hics_fm_search::SearchPaths;
pub use hics_fm_storage::StoragePaths;
pub use hics_fm_storage::native::bridge::cleanup as cleanup_standalone_bridge;
pub use host_runtime::{presentation_signal, with_profile, with_runtime, with_search_profile};
use host_runtime::{require_gui_thread, runtime_handle};
pub use qt_profile::QtProfile;
#[cfg(feature = "fuzz")]
pub use view_store::{fuzz_session, fuzz_views};

/// Load persistent folder preferences on a blocking worker before creating QML.
pub async fn initialize_view_state() -> std::io::Result<()> {
    if qt_profile::current().is_none() {
        return Err(std::io::Error::other("persistent views require an explicit Qt profile"));
    }
    tokio::task::spawn_blocking(hics_fm_backend_local::initialize_watch_budget)
        .await
        .map_err(std::io::Error::other)?;
    view_store::initialize().await
}

/// Install local mount discovery before any desktop worker starts.
pub use hics_fm_backend_local::{install_mount_reader, install_native_report};

/// Bounded startup-only diagnostic; never echoes values from the configuration.
pub fn view_state_startup_diagnostic() -> &'static str {
    view_store::startup_error()
}

/// Persist the final view snapshot after QML producers stop, within the exit budget.
pub async fn flush_view_state(timeout: std::time::Duration) -> std::io::Result<()> {
    view_store::flush(timeout).await
}

/// Application-owned inotify guard; shutdown is awaited before the runtime is dropped.
pub use view_store::ImportantPlacesWatch;

/// Observe XDG user-directory changes without polling or work on the GUI thread.
pub async fn start_important_places_watch() -> std::io::Result<ImportantPlacesWatch> {
    view_store::start_important_places_watch().await
}

/// Whether the synchronous QML root creation succeeded.
#[must_use]
pub fn engine_ready(engine: &cxx_qt_lib::QQmlApplicationEngine) -> bool {
    model::engine_ready(engine)
}

/// Run an isolated diagnostic event loop until directory completion and image capture.
pub fn smoke(
    engine: std::pin::Pin<&mut cxx_qt_lib::QQmlApplicationEngine>,
    output: &cxx_qt_lib::QString,
    expected: i32,
) -> i32 {
    model::smoke(engine, output, expected)
}

/// Load the application root, reporting asynchronous creation failure through the event loop.
/// Install the OpenGL surface format/profile before any window exists.
pub fn prepare_blob_probe_graphics() {
    model::prepare_blob_probe_graphics();
}

/// Request normal Qt shutdown on peer close. Keep the stream open until engine destruction.
pub fn watch_shutdown(
    engine: std::pin::Pin<&mut cxx_qt_lib::QQmlApplicationEngine>,
    reader: &std::os::unix::net::UnixStream,
) {
    use std::os::fd::AsRawFd;
    model::watch_shutdown(engine, reader.as_raw_fd());
}

/// Create the QML engine contents, blob types and context properties.
pub fn load_ui(engine: std::pin::Pin<&mut cxx_qt_lib::QQmlApplicationEngine>) {
    model::load(engine);
}

/// Drain owned namespace and background jobs after the Qt event loop has stopped.
/// The caller supplies a finite shutdown budget; incomplete jobs remain journaled.
pub async fn drain_operations(timeout: std::time::Duration) -> bool {
    // No new preview/thumbnail ticket may be admitted during Draining. Active
    // owners were destroyed with the QML engine and cancel through their tokens.
    crate::preview::set_thumbnail_paused(true);
    let (operations, index, previews, services) = tokio::join!(
        operations::drain(timeout),
        index_search::drained(timeout),
        preview::drained(timeout),
        async {
            tokio::time::timeout(timeout, hics_fm_vfs::spawner::drain_services()).await.is_ok()
        }
    );
    operations && index && previews && services
}

/// Fire-and-forget delivery only. Acknowledged streams handle failure locally.
/// A destroyed receiver is a normal cancellation. Never retry a consumed callback.
#[track_caller]
fn delivery(result: Result<(), cxx_qt::ThreadingQueueError>) {
    if let Err(error) = result {
        if matches!(error, cxx_qt::ThreadingQueueError::ObjectDestroyed) {
            return;
        }
        let caller = std::panic::Location::caller();
        tracing::warn!(target: "hics_files", component = "qt_dispatch", reason = ?error,
            line = caller.line(), "Qt callback delivery failed");
    }
}

#[cfg(test)]
mod delivery_tests {
    use cxx_qt::ThreadingQueueError::{InvokeMethodFailed, ObjectDestroyed, Unknown};
    use std::{
        io::Write,
        sync::{Arc, Mutex},
    };

    #[derive(Clone, Default)]
    struct Capture(Arc<Mutex<Vec<u8>>>);

    impl Write for Capture {
        fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
            self.0
                .lock()
                .map_err(|_| std::io::Error::other("capture poisoned"))?
                .extend_from_slice(data);
            Ok(data.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn only_delivery_failures_warn_once() -> Result<(), Box<dyn std::error::Error>> {
        let capture = Capture::default();
        let writer = capture.clone();
        let subscriber =
            tracing_subscriber::fmt().without_time().with_writer(move || writer.clone()).finish();
        tracing::subscriber::with_default(subscriber, || {
            super::delivery(Ok(()));
            super::delivery(Err(ObjectDestroyed));
            super::delivery(Err(InvokeMethodFailed));
            super::delivery(Err(Unknown));
        });
        let bytes = capture.0.lock().map_err(|_| "capture poisoned")?;
        let text = std::str::from_utf8(&bytes)?;
        let mut lines = text.lines();
        for reason in ["InvokeMethodFailed", "Unknown"] {
            let line = lines.next().ok_or("missing warning")?;
            for field in [
                "WARN",
                "hics_files",
                "qt_dispatch",
                "line=",
                reason,
                "Qt callback delivery failed",
            ] {
                assert!(line.contains(field), "missing {field} in {line}");
            }
        }
        assert_eq!(lines.next(), None);
        Ok(())
    }
}
