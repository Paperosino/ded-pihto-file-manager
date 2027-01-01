//! Rust/Qt projection bridge. Filesystem work stays on the Rust runtime and blocking pool.
mod activation;
/// Send the inherited file descriptor to OpenURI from a fresh unprivileged process.
pub fn portal_worker(ask: bool, writable: bool, email: bool) -> i32 {
    activation::portal_worker(ask, writable, email)
}
#[cfg(feature = "fuzz")]
pub use activation::{fuzz_desktop_entry, fuzz_exec_string};
mod file_manager;
pub use file_manager::{DesktopOwner, desktop_owner};
mod batch_rename;
mod bookmarks;
mod busy;
mod clipboard;
mod copy_job;
mod copy_sources;
mod index_search;
mod pools;
pub use pools::{blocking_limit, initialize_pools};
mod index_worker;
pub use hics_fm_backend_archive::archive_process;
pub use hics_fm_backend_archive::mount_runtime::sweep as sweep_archive_mounts;
pub use hics_fm_search::document_process;
pub use index_worker::{index_process, index_process_from_environment};
mod model;
mod mount_signals;
pub use mount_signals::monitor_mounts;
mod move_tree;
mod operations;
pub use operations::cleanup_abandoned_extractions;
mod paste_job;
pub use places::places_json;
mod comparison;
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
mod worker;
pub use hics_fm_search::SearchPaths;
pub use hics_fm_storage::native::bridge::cleanup as cleanup_standalone_bridge;
pub use hics_fm_storage::{StoragePaths, mounted_probe_process};
pub use host_runtime::{presentation_signal, with_profile, with_runtime, with_search_profile};
use host_runtime::{require_gui_thread, runtime_handle};
pub use qt_profile::QtProfile;
#[cfg(feature = "fuzz")]
pub use view_store::{fuzz_session, fuzz_views};

/// Install local mount discovery before any desktop worker starts.
pub use hics_fm_backend_local::{install_mount_reader, install_native_report};

/// Application-owned inotify guard; shutdown is awaited before the runtime is dropped.
pub use view_store::ImportantPlacesWatch;

/// Dispatch supervised metadata reads before starting the Qt runtime.
#[must_use]
pub fn mounted_read_process() -> Option<std::process::ExitCode> {
    properties::annotations::process().or_else(|| {
        hics_fm_backend_local::mounted_read_with_fields(Some(properties::read_user_fields))
    })
}

/// Load persistent folder preferences on a blocking worker before creating QML.
pub async fn initialize_view_state() -> std::io::Result<()> {
    if qt_profile::current().is_none() {
        return Err(std::io::Error::other("persistent views require an explicit Qt profile"));
    }
    // The local backend loads inotify limits on a blocking worker before its
    // first watch. Neither startup read needs those limits to construct QML.
    let providers = tokio::task::spawn_blocking(model::view_provider::initialize);
    finish_startup_reads(providers, view_store::initialize()).await
}

// The two reads only share the immutable profile. Always wait for both,
// including on a corrupt view store, before constructing the first model.
async fn finish_startup_reads(
    providers: tokio::task::JoinHandle<()>,
    views: impl std::future::Future<Output = std::io::Result<()>>,
) -> std::io::Result<()> {
    let (ready, loaded) = tokio::join!(providers, views);
    ready.map_err(std::io::Error::other)?;
    loaded
}

/// Bounded startup-only diagnostic; never echoes values from the configuration.
pub fn view_state_startup_diagnostic() -> &'static str {
    view_store::startup_error()
}

/// Persist the final view snapshot after QML producers stop, within the exit budget.
pub async fn flush_view_state(timeout: std::time::Duration) -> std::io::Result<()> {
    view_store::flush(timeout).await
}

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
mod tests {
    //! The strings the accessibility tree publishes, checked against the catalogs that ship
    //! (docs/spec/21-accessibility-i18n.md REQ-A11Y-008/009/011/016, REQ-I18N-006).
    //!
    //! `HICS_FM_SMOKE_A11Y` reads the real tree, but it reads it in *one* catalog per run and
    //! only for the text an entry happens to produce. A string that no catalog carries is
    //! therefore not caught by it: Qt falls back to the English source, the row description
    //! still looks plausible, and the probe passes. That is exactly how the a11y wave shipped:
    //! `Contents of folder %1`, `%1, sorted by %2`, `%n entries` and `Quick view: %1` were
    //! missing from both catalogs while the probe reported both languages green.
    //!
    //! This module reads the `.ts` files that are compiled into the binary and answers Qt's
    //! question — does this context carry this source — for the exact contexts the QML uses.
    //! The QML engine derives an unnamed file's context from the file name (`HicsFileManager`,
    //! `FileView`, ...), which is why `FileView.qml`'s strings are not under `HicsFileManager`.
    //!
    //! What this proves and what it does not: it proves the catalogs **carry** the strings, in
    //! both languages, with a translation that is finished and keeps its placeholders. Whether
    //! Qt *finds* them at runtime is the probe's job, and a typo in a context name would pass
    //! here (the translations exist, under a context nothing asks for). The two checks are
    //! deliberately different so that neither can hide the other's failure.

    use std::collections::BTreeMap;

    /// One catalog: context → source text → translation.
    pub type Catalog = BTreeMap<String, BTreeMap<String, String>>;

    /// The English catalog as it ships.
    pub const EN_TS: &str = include_str!("../../../i18n/hics-files_en.ts");

    /// The Russian catalog as it ships.
    pub const RU_TS: &str = include_str!("../../../i18n/hics-files_ru.ts");

    /// A string the accessible tree cannot do without: the context the QML asks it in and the
    /// source text itself.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Required {
        pub context: &'static str,
        pub source: &'static str,
    }

    /// The view container: name and description (REQ-A11Y-008/011).
    ///
    /// FileView owns both the accessible name and its description.
    const VIEW_CONTAINER: &[Required] = &[
        Required { context: "FileView", source: "Contents of folder %1" },
        Required { context: "FileView", source: "Folder contents" },
        Required { context: "FileView", source: "%1, sorted by %2" },
        // The sort field is one of three words inside the description above.
        Required { context: "FileView", source: "name" },
        Required { context: "FileView", source: "size" },
        Required { context: "FileView", source: "modified" },
        // The count is a plural: Russian needs three forms for it to read naturally.
        Required { context: "FileView", source: "%n entries" },
    ];

    /// The row: `Description` is the kind, the size and the date (REQ-A11Y-009/010). The
    /// type word comes from `typeDescription`; the size and the date are formatted by
    /// `Format`, which is the same source the Size and Modified columns read.
    const ROW: &[Required] = &[
        Required { context: "FileDelegate", source: "Folder" },
        Required { context: "FileDelegate", source: "%1 (%2 bytes)" },
    ];

    /// The row date is translated in the delegate alongside the file kind.
    const ROW_DATE: Required = Required { context: "FileDelegate", source: "modified %1" };

    /// The window announces the name constructed inside QuickView.
    const MODAL: &[Required] = &[
        Required { context: "QuickView", source: "Quick view: %1" },
        Required { context: "QuickView", source: "Quick view" },
    ];

    /// Every string this check requires, in the contexts the QML calls them from.
    pub const REQUIRED: &[Required] = &[
        // View container.
        VIEW_CONTAINER[0],
        VIEW_CONTAINER[1],
        VIEW_CONTAINER[2],
        VIEW_CONTAINER[3],
        VIEW_CONTAINER[4],
        VIEW_CONTAINER[5],
        VIEW_CONTAINER[6],
        // Row.
        ROW[0],
        ROW[1],
        ROW_DATE,
        // Modal.
        MODAL[0],
        MODAL[1],
    ];

    /// Decode the five XML entities Qt's `lupdate` writes in a source or translation.
    fn unescape(text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(at) = rest.find('&') {
            out.push_str(&rest[..at]);
            rest = &rest[at..];
            let Some(end) = rest.find(';') else {
                out.push_str(rest);
                return out;
            };
            let entity = &rest[1..end];
            let decoded = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ => None,
            };
            match decoded {
                Some(character) => {
                    out.push(character);
                    rest = &rest[end + 1..];
                },
                // Not an entity this format uses: keep the character as it came.
                None => {
                    out.push('&');
                    rest = &rest[1..];
                },
            }
        }
        out.push_str(rest);
        out
    }

    /// The text content of an element, with `<byte value="x…"/>` turned back into a character.
    ///
    /// `lupdate` writes a character it cannot put in the attribute-free text as a `byte`
    /// element, and the catalogs use that for the byte-name hint's `\xHH`. Dropping such an
    /// element silently shortens the source and would make a mismatch pass.
    fn element_text(xml: &str) -> String {
        let mut out = String::new();
        let mut rest = xml;
        while let Some(at) = rest.find('<') {
            out.push_str(&rest[..at]);
            let tail = &rest[at..];
            let Some(end) = tail.find('>') else { break };
            let tag = &tail[..=end];
            if let Some(value) = tag.strip_prefix("<byte value=\"") {
                let value = value.trim_end_matches("/>").trim_end_matches('"');
                let character = match value {
                    "x0" => Some('\0'),
                    "x9" => Some('\t'),
                    "xa" => Some('\n'),
                    "xd" => Some('\r'),
                    other => u32::from_str_radix(other.trim_start_matches('x'), 16)
                        .ok()
                        .and_then(char::from_u32),
                };
                if let Some(character) = character {
                    out.push(character);
                }
            }
            rest = &tail[end + 1..];
        }
        out.push_str(rest);
        unescape(&out)
    }

    /// Parse a `.ts` catalog into context → source → translation.
    ///
    /// Only what the check needs is read: the context name, each `<source>`, each
    /// `<translation>` and whether it is unfinished. A plural translation's `numerusform`s are
    /// joined so an empty form is visible in the result.
    #[must_use]
    pub fn parse(xml: &str) -> Catalog {
        let mut catalog = Catalog::new();
        for context in xml.split("<context>").skip(1) {
            let context = context.split("</context>").next().unwrap_or_default();
            let name = context
                .split_once("<name>")
                .and_then(|(_, rest)| rest.split_once("</name>"))
                .map_or_else(String::new, |(name, _)| element_text(name));
            if name.is_empty() {
                continue;
            }
            let messages = catalog.entry(name).or_default();
            for message in context.split("<message").skip(1) {
                let message = message.split("</message>").next().unwrap_or_default();
                let source = message
                    .split_once("<source>")
                    .and_then(|(_, rest)| rest.split_once("</source>"))
                    .map_or_else(String::new, |(text, _)| element_text(text));
                let translation = message
                    .split_once("<translation")
                    .and_then(|(_, rest)| rest.split_once('>'))
                    .map_or_else(String::new, |(tag, body)| {
                        let unfinished = tag.contains("type=\"unfinished\"")
                            || tag.contains("type='unfinished'");
                        let forms: Vec<String> = body
                            .split("<numerusform>")
                            .skip(1)
                            .map(|form| {
                                element_text(
                                    form.split("</numerusform>").next().unwrap_or_default(),
                                )
                            })
                            .collect();
                        let text = if forms.is_empty() {
                            element_text(body.split("</translation>").next().unwrap_or_default())
                        } else {
                            forms.join("\u{1f}")
                        };
                        if unfinished { String::new() } else { text }
                    });
                if source.is_empty() {
                    continue;
                }
                messages.entry(source).or_insert(translation);
            }
        }
        catalog
    }

    /// Why a required string is not usable.
    #[derive(Debug, PartialEq, Eq)]
    #[non_exhaustive]
    pub enum Missing {
        /// The context is not in the catalog at all.
        Context,
        /// The context is there but the source text is not under it.
        Source,
        /// The source is there but the translation is unfinished or empty.
        Translation,
    }

    /// How many placeholders `%1…%9` and `%n` a text carries, in order.
    #[must_use]
    pub fn placeholders(text: &str) -> Vec<String> {
        let mut found = Vec::new();
        let bytes: Vec<char> = text.chars().collect();
        let mut at = 0;
        while at < bytes.len() {
            if bytes[at] == '%' && at + 1 < bytes.len() {
                let next = bytes[at + 1];
                if next == 'n' {
                    found.push("%n".to_owned());
                    at += 2;
                    continue;
                }
                if ('1'..='9').contains(&next) {
                    found.push(format!("%{next}"));
                    at += 2;
                    continue;
                }
            }
            at += 1;
        }
        found
    }

    /// Check every required string against one catalog.
    ///
    /// `%n` needs a plural translation with one form per language category; a singular
    /// translation of a `%n` source is not a translation a screen reader can hear correctly.
    ///
    /// # Errors
    /// Returns the first string that is not usable, with the reason.
    pub fn check(catalog: &Catalog, required: &[Required]) -> Result<(), (Required, Missing)> {
        for entry in required {
            let Some(messages) = catalog.get(entry.context) else {
                return Err((*entry, Missing::Context));
            };
            let Some(translation) = messages.get(entry.source) else {
                return Err((*entry, Missing::Source));
            };
            if translation.trim().is_empty() {
                return Err((*entry, Missing::Translation));
            }
            let wanted = placeholders(entry.source);
            if entry.source.contains("%n") {
                // One form per `numerusform`; every form must keep `%n` and the other markers.
                let forms: Vec<&str> = translation.split('\u{1f}').collect();
                if forms.len() < 2 || forms.iter().any(|form| placeholders(form) != wanted) {
                    return Err((*entry, Missing::Translation));
                }
            } else if placeholders(translation) != wanted {
                return Err((*entry, Missing::Translation));
            }
        }
        Ok(())
    }

    #[tokio::test]
    async fn startup_reads_overlap_and_wait_for_provider_on_store_failure() {
        let (release, wait) = tokio::sync::oneshot::channel();
        let (done, mut completed) = tokio::sync::oneshot::channel();
        let providers = tokio::spawn(async move {
            if wait.await.is_ok() {
                let _sent = done.send(());
            }
        });
        let views = async move {
            let _sent = release.send(());
            Err(std::io::ErrorKind::InvalidData.into())
        };
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            super::finish_startup_reads(providers, views),
        )
        .await;
        assert!(
            matches!(result, Ok(Err(e)) if e.kind() == std::io::ErrorKind::InvalidData),
            "Startup must report invalid data before the timeout"
        );
        assert_eq!(completed.try_recv(), Ok(()));
    }

    #[test]
    fn both_catalogs_carry_every_string_the_accessible_tree_needs() {
        for (language, text) in [("en", EN_TS), ("ru", RU_TS)] {
            let catalog = parse(text);
            // A catalog that parsed to (almost) nothing would make every check below pass.
            let messages: usize = catalog.values().map(BTreeMap::len).sum();
            assert!(messages > 400, "{language}: only {messages} messages parsed");
            let verdict = check(&catalog, REQUIRED);
            assert!(
                verdict.is_ok(),
                "{language}: {:?}",
                verdict.err().map(|(entry, reason)| (entry.context, entry.source, reason))
            );
        }
    }

    #[test]
    fn russian_plural_for_the_entry_count_has_three_forms() {
        let catalog = parse(RU_TS);
        let forms = catalog["FileView"]["%n entries"].split('\u{1f}').collect::<Vec<_>>();
        assert_eq!(forms.len(), 3, "{forms:?}");
        assert!(forms.iter().all(|form| form.contains("%n")), "{forms:?}");
    }

    #[test]
    fn a_string_is_judged_by_its_own_context() {
        // The row strings live in `FileDelegate`, not in `HicsFileManager`: Qt derives the
        // context from the file name, and asking the wrong file answers "missing" even
        // though the translation exists. This is the failure the module was written for.
        let catalog = parse(RU_TS);
        let wrong = Required { context: "FileView", source: "Folder" };
        assert!(
            matches!(check(&catalog, &[wrong]), Err((_, Missing::Source))),
            "unexpected lookup result for {} in {}: {:?}",
            wrong.source,
            wrong.context,
            check(&catalog, &[wrong])
        );
        let wrong_context = Required { context: "FolderTree", source: "Folder" };
        assert!(
            matches!(check(&catalog, &[wrong_context]), Err((_, Missing::Source))),
            "unexpected lookup result for {} in {}: {:?}",
            wrong_context.source,
            wrong_context.context,
            check(&catalog, &[wrong_context])
        );
        let right = Required { context: "FileDelegate", source: "Folder" };
        assert!(
            check(&catalog, &[right]).is_ok(),
            "unexpected lookup result for {} in {}: {:?}",
            right.source,
            right.context,
            check(&catalog, &[right])
        );
    }

    #[test]
    fn an_unfinished_or_emptied_translation_is_rejected() {
        let text = r#"<?xml version='1.0' encoding='utf-8'?>
<TS version="2.1"><context><name>FileView</name>
<message><source>Contents of folder %1</source><translation type="unfinished"></translation></message>
</context></TS>"#;
        let catalog = parse(text);
        let entry = Required { context: "FileView", source: "Contents of folder %1" };
        assert_eq!(check(&catalog, &[entry]), Err((entry, Missing::Translation)));
    }

    #[test]
    fn a_translation_that_drops_a_placeholder_is_rejected() {
        let text = r#"<?xml version='1.0' encoding='utf-8'?>
<TS version="2.1"><context><name>QuickView</name>
<message><source>Quick view: %1</source><translation>Быстрый просмотр</translation></message>
</context></TS>"#;
        let catalog = parse(text);
        let entry = Required { context: "QuickView", source: "Quick view: %1" };
        assert_eq!(check(&catalog, &[entry]), Err((entry, Missing::Translation)));
    }

    #[test]
    fn entities_and_byte_elements_survive_parsing() {
        let text = r#"<?xml version='1.0' encoding='utf-8'?>
<TS version="2.1"><context><name>NewFolderEditor</name>
<message><source>Byte name: <byte value="x5c"/>xHH &amp; more</source><translation>Байтовое имя: <byte value="x5c"/>xHH &amp; ещё</translation></message>
</context></TS>"#;
        let catalog = parse(text);
        assert!(
            catalog["NewFolderEditor"].contains_key(r"Byte name: \xHH & more"),
            "{:?}",
            catalog
        );
        assert_eq!(
            catalog["NewFolderEditor"][r"Byte name: \xHH & more"],
            r"Байтовое имя: \xHH & ещё"
        );
    }
    mod delivery {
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
            let subscriber = tracing_subscriber::fmt()
                .without_time()
                .with_writer(move || writer.clone())
                .finish();
            tracing::subscriber::with_default(subscriber, || {
                super::super::delivery(Ok(()));
                super::super::delivery(Err(ObjectDestroyed));
                super::super::delivery(Err(InvokeMethodFailed));
                super::super::delivery(Err(Unknown));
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
}
