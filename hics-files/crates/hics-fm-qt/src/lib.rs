//! Rust/Qt projection bridge. Filesystem work stays on the Rust runtime and blocking pool.
mod activation;
mod batch_rename;
mod bookmarks;
mod busy;
#[cfg(test)]
mod catalog;
mod clipboard;
mod copy_job;
mod copy_sources;
mod index_search;
mod index_worker;
pub use hics_fm_search::document_process;
pub use index_worker::index_process;
mod model;
mod move_tree;
mod operations;
mod paste_job;
pub use places::places_json;
mod places;
mod preferences;
mod preview;
mod properties;
mod recovery;
mod relative_time;
mod report_pages;
mod report_store;
mod row;
pub use row::byte_order;
pub mod search_text;
mod storage;
mod transfer_estimate;
mod trash_model;
mod type_ahead;
mod view_store;
use std::sync::OnceLock;
static GUI_THREAD: OnceLock<std::thread::ThreadId> = OnceLock::new();

/// Called at the entry of every queued CXX-Qt callback, including release builds.
fn require_gui_thread() {
    assert_eq!(
        GUI_THREAD.get(),
        Some(&std::thread::current().id()),
        "UI callback outside application thread"
    );
}

static RUNTIME: OnceLock<tokio::runtime::Handle> = OnceLock::new();

/// Register the application's runtime before constructing QML objects.
pub fn install_runtime(handle: tokio::runtime::Handle) -> Result<(), tokio::runtime::Handle> {
    if GUI_THREAD.set(std::thread::current().id()).is_err() {
        return Err(handle);
    }
    RUNTIME.set(handle)
}

/// Load persistent folder preferences on a blocking worker before creating QML.
pub async fn initialize_view_state() -> std::io::Result<()> {
    tokio::task::spawn_blocking(|| {
        hics_fm_backend_local::initialize_watch_budget();
        hics_fm_storage::native::bridge::cleanup()
    })
    .await
    .map_err(std::io::Error::other)?;
    view_store::initialize().await
}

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

/// Drain owned namespace jobs after the Qt event loop has stopped.
/// The caller supplies a finite shutdown budget; incomplete jobs remain journaled.
pub async fn drain_operations(timeout: std::time::Duration) -> bool {
    let start = std::time::Instant::now();
    let drained = operations::drain(timeout).await;
    drained && index_search::drained(timeout.saturating_sub(start.elapsed())).await
}
