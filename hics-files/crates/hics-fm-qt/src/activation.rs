//! Local descriptor preparation and portal activation or an explicit application selection.
// GLib converts both inputs to C strings. Reject embedded NUL rather than
// panicking in the binding or silently parsing an attacker-controlled prefix.

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use hics_fm_backend_local::{LocalBackend, PreparedFile, PreparedOpen};

mod archive_work;
mod desktop;
pub use qobject::portal_worker;
#[cxx_qt::bridge(namespace = "hics")]
mod qobject {
    #[namespace = ""]
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }
    unsafe extern "C++" {
        include!("portal_client.h");
        type PortalClient;
        fn portal_worker(ask: bool, writable: bool, email: bool) -> i32;
    }
    extern "RustQt" {
        #[qobject]
        #[base = PortalClient]
        #[qml_element]
        #[qproperty(QString, applications)]
        #[qproperty(QString, archive_review, cxx_name = "archiveReview")]
        #[qproperty(bool, association_failed, cxx_name = "associationFailed")]
        #[qproperty(bool, preparing)]
        #[qproperty(bool, needs_choice, cxx_name = "needsChoice")]
        #[qproperty(QString, preparation_error, cxx_name = "preparationError")]
        #[qproperty(QString, display_name, cxx_name = "displayName")]
        #[qproperty(QString, owner_id, cxx_name = "ownerId")]
        #[qproperty(bool, foreign_owner, cxx_name = "foreignOwner")]
        #[qproperty(bool, exec_choice, cxx_name = "execChoice")]
        #[qproperty(bool, launch_only, cxx_name = "launchOnly")]
        type FileActivation = super::FileActivationRust;
        #[qinvokable]
        #[cxx_name = "archiveCommand"]
        fn archive_command(self: Pin<&mut FileActivation>, action: &QString, uri: &QString);
        #[qinvokable]
        fn open(self: Pin<&mut FileActivation>, uri: &QString, name: &QString, ask: bool);
        #[qinvokable]
        #[cxx_name = "openDoubleClick"]
        fn open_double_click(self: Pin<&mut FileActivation>, uri: &QString, name: &QString);
        #[qinvokable]
        #[cxx_name = "openExternal"]
        fn open_external(self: Pin<&mut FileActivation>, uri: &QString, name: &QString);
        #[qinvokable]
        #[cxx_name = "openPreferred"]
        fn open_preferred(self: Pin<&mut FileActivation>, uri: &QString, name: &QString);
        #[qinvokable]
        #[cxx_name = "chooseApplication"]
        fn choose_application(self: Pin<&mut FileActivation>, index: i32, remember: bool);
        #[qinvokable]
        #[cxx_name = "chooseAction"]
        fn choose_action(self: Pin<&mut FileActivation>, index: i32, action: i32);
        #[qinvokable]
        #[cxx_name = "fallbackApplication"]
        fn fallback_application(self: Pin<&mut FileActivation>);
        #[qinvokable]
        fn cancel(self: Pin<&mut FileActivation>);
        #[qinvokable]
        #[cxx_name = "portalAccepted"]
        fn portal_accepted(self: Pin<&mut FileActivation>);
        #[qinvokable]
        #[cxx_name = "confirmChoice"]
        fn confirm_choice(self: Pin<&mut FileActivation>);
        #[qinvokable]
        #[cxx_name = "openDocument"]
        fn open_document(self: Pin<&mut FileActivation>);
    }
    // SAFETY: all inherited Qt operations and signals are used only on the object's Qt thread.
    unsafe extern "RustQt" {
        #[inherit]
        fn compose_mail(
            self: Pin<&mut FileActivation>,
            descriptor: i32,
            recipient: &QString,
        ) -> bool;
        #[qinvokable]
        #[cxx_name = "shareMail"]
        fn share_mail(
            self: Pin<&mut FileActivation>,
            uri: &QString,
            name: &QString,
            recipient: &QString,
        );
        #[inherit]
        fn start_portal(
            self: Pin<&mut FileActivation>,
            descriptor: i32,
            ask: bool,
            writable: bool,
            local_fallback: bool,
        ) -> bool;
        #[qinvokable]
        #[cxx_name = "listenDesktop"]
        fn listen_desktop(self: Pin<&mut FileActivation>);
        #[qinvokable]
        #[cxx_name = "desktopReady"]
        fn desktop_ready(self: Pin<&mut FileActivation>);
        #[qsignal]
        #[cxx_name = "desktopRequested"]
        fn desktop_requested(self: Pin<&mut FileActivation>, payload: &QString);
        #[inherit]
        fn cancel_portal(self: Pin<&mut FileActivation>);
        #[inherit]
        fn clear_portal_error(self: Pin<&mut FileActivation>);
        #[qsignal]
        #[cxx_name = "directoryResolved"]
        fn directory_resolved(self: Pin<&mut FileActivation>, uri: &QString);
    }
    impl cxx_qt::Threading for FileActivation {}
}
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::OpContext;
use std::{
    os::{fd::AsRawFd, unix::ffi::OsStrExt},
    pin::Pin,
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

enum Delivery {
    Normal,
    External,
    Mail(String),
}

#[derive(Default)]
pub struct FileActivationRust {
    archive_review: QString,
    archive_work: Option<hics_fm_backend_archive::edit::external::Work>,
    archive_running: bool,
    desktop_ack: Option<tokio::sync::oneshot::Sender<()>>,
    applications: QString,
    choices: Option<desktop::Choices>,
    association_failed: bool,
    preparing: bool,
    needs_choice: bool,
    preparation_error: QString,
    display_name: QString,
    owner_id: QString,
    foreign_owner: bool,
    exec_choice: bool,
    launch_only: bool,
    generation: u64,
    cancellation: CancellationToken,
    pending: Option<PreparedFile>,
    pending_path: Option<std::path::PathBuf>,
    recent: Option<(Uri, Option<std::fs::File>)>,
}
impl Drop for FileActivationRust {
    fn drop(&mut self) {
        self.cancellation.cancel();
    }
}
impl qobject::FileActivation {
    pub fn desktop_ready(mut self: Pin<&mut Self>) {
        if let Some(tx) = self.as_mut().rust_mut().desktop_ack.take() {
            let _sent = tx.send(());
        }
    }
    pub fn listen_desktop(self: Pin<&mut Self>) {
        let Some(mut rx) = crate::file_manager::receiver() else { return };
        let Some(runtime) = crate::runtime_handle() else { return };
        let qt = self.qt_thread();
        runtime.spawn(async move {
            while let Some(body) = rx.recv().await {
                let (tx, ack) = tokio::sync::oneshot::channel();
                if qt
                    .queue(move |mut model| {
                        crate::require_gui_thread();
                        model.as_mut().rust_mut().desktop_ack = Some(tx);
                        model.as_mut().desktop_requested(&QString::from(&body));
                    })
                    .is_err()
                    || ack.await.is_err()
                {
                    break;
                }
            }
        });
    }
    pub fn portal_accepted(mut self: Pin<&mut Self>) {
        if let (Some((uri, file)), Some(runtime)) =
            (self.as_mut().rust_mut().recent.take(), crate::runtime_handle())
        {
            runtime.spawn_blocking(move || {
                if let (Some(file), Some(profile)) = (file, crate::qt_profile::current())
                    && hics_fm_meta::record_open(
                        &profile.search.cache_root().join("hics-fm"),
                        &file,
                    )
                    .is_err()
                    {
                        tracing::warn!(target: "hics_files", component = "activation", "hics-fm: cannot record local open count");
                    }
                if hics_fm_search::history_enabled(&uri)
                    && hics_fm_search::record_recent(&uri).is_err()
                {
                    tracing::warn!(target: "hics_files", component = "activation", "hics-fm: cannot update desktop history");
                }
            });
        }
    }
    pub fn cancel(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().recent = None;
        self.rust().cancellation.cancel();
        self.as_mut().cancel_portal();
        self.as_mut().rust_mut().pending = None;
        self.as_mut().rust_mut().choices = None;
        self.as_mut().set_applications(QString::default());
        self.as_mut().set_association_failed(false);
        self.as_mut().set_preparing(false);
        self.as_mut().set_needs_choice(false);
        self.as_mut().set_exec_choice(false);
        self.as_mut().set_launch_only(false);
        self.as_mut().rust_mut().pending_path = None;
    }
    pub fn fallback_application(mut self: Pin<&mut Self>) {
        let Some(choices) = self.rust().choices.as_ref() else { return };
        let default = choices.default_index();
        let json = choices.json();
        self.as_mut().clear_portal_error();
        if let Some(index) = default {
            self.choose_application(index, false);
        } else {
            self.set_applications(QString::from(&json));
        }
    }
    pub fn choose_action(self: Pin<&mut Self>, index: i32, action: i32) {
        if let Ok(i) = usize::try_from(action)
            && index >= 0
        {
            self.choose(index, false, Some(i));
        }
    }
    pub fn choose_application(self: Pin<&mut Self>, index: i32, remember: bool) {
        self.choose(index, remember, None);
    }
    fn choose(mut self: Pin<&mut Self>, index: i32, remember: bool, action: Option<usize>) {
        let Some(choices) = self.as_mut().rust_mut().choices.take() else { return };
        let Some(file) = self.as_mut().rust_mut().pending.take() else { return };
        self.as_mut().set_applications(QString::default());
        if index == -1 {
            self.start_portal(file.file.as_raw_fd(), true, file.writable, false);
            return;
        }
        let Some(runtime) = crate::runtime_handle() else {
            self.set_preparation_error(crate::model::message("job_runtime", &[]));
            return;
        };
        let Ok(index) = usize::try_from(index) else { return };
        self.as_mut().set_preparing(true);
        let token = self.rust().cancellation.clone();
        let qt = self.qt_thread();
        runtime.spawn_blocking(move || {
            let result = crate::worker::recover_blocking("activation.choice", || {
                choices.launch(file, index, remember, action, &token)
            });
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if token.is_cancelled() {
                    return;
                }
                model.as_mut().set_preparing(false);
                match result {
                    Ok(saved) => {
                        model.as_mut().portal_accepted();
                        model.set_association_failed(!saved)
                    },
                    Err(e) => model.set_preparation_error(crate::model::message(
                        "action_open",
                        &[&e.to_string()],
                    )),
                }
            }));
        });
    }
    pub fn confirm_choice(mut self: Pin<&mut Self>) {
        let exec = self.rust().exec_choice;
        let launch_only = self.rust().launch_only;
        let pending = self.as_mut().rust_mut().pending.take();
        let path = self.as_mut().rust_mut().pending_path.take();
        self.as_mut().set_needs_choice(false);
        self.as_mut().set_exec_choice(false);
        self.as_mut().set_launch_only(false);
        if exec || launch_only {
            if exec {
                crate::preferences::remember_exec_double_click("launch");
            }
            match (pending, path) {
                (Some(file), Some(path)) => self.launch_file(file, path),
                (Some(_), None) => self.set_preparation_error(crate::model::message(
                    "action_open",
                    &["Missing executable path"],
                )),
                _ => {},
            }
            return;
        }
        if let Some(file) = pending {
            self.start_portal(file.file.as_raw_fd(), true, file.writable, false);
        }
    }
    pub fn open_document(mut self: Pin<&mut Self>) {
        if !self.rust().exec_choice {
            return;
        }
        crate::preferences::remember_exec_double_click("open");
        let pending = self.as_mut().rust_mut().pending.take();
        self.as_mut().rust_mut().pending_path = None;
        self.as_mut().set_needs_choice(false);
        self.as_mut().set_exec_choice(false);
        if let Some(file) = pending {
            self.start_portal(file.file.as_raw_fd(), false, file.writable, false);
        }
    }
    fn launch_file(mut self: Pin<&mut Self>, file: PreparedFile, path: std::path::PathBuf) {
        let Some(runtime) = crate::runtime_handle() else {
            self.set_preparation_error(crate::model::message("job_runtime", &[]));
            return;
        };
        self.as_mut().set_preparing(true);
        let token = self.rust().cancellation.clone();
        let qt = self.qt_thread();
        runtime.spawn_blocking(move || {
            let result = crate::worker::recover_blocking("activation.launch", || {
                desktop::launch_executable(&file, &path)
            });
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if token.is_cancelled() {
                    return;
                }
                model.as_mut().set_preparing(false);
                if let Err(error) = result {
                    model.set_preparation_error(crate::model::message(
                        "action_open",
                        &[&error.to_string()],
                    ));
                }
            }));
        });
    }
    pub fn open(self: Pin<&mut Self>, uri: &QString, name: &QString, ask: bool) {
        self.prepare(uri, name, ask, false, Delivery::Normal, false);
    }
    pub fn open_double_click(self: Pin<&mut Self>, uri: &QString, name: &QString) {
        self.prepare(uri, name, false, false, Delivery::Normal, true);
    }
    pub fn open_external(self: Pin<&mut Self>, uri: &QString, name: &QString) {
        self.prepare(uri, name, true, false, Delivery::External, false);
    }
    pub fn open_preferred(self: Pin<&mut Self>, uri: &QString, name: &QString) {
        self.prepare(uri, name, false, true, Delivery::Normal, false);
    }
    pub fn share_mail(self: Pin<&mut Self>, uri: &QString, name: &QString, recipient: &QString) {
        self.prepare(uri, name, false, false, Delivery::Mail(recipient.to_string()), false);
    }
    fn prepare(
        mut self: Pin<&mut Self>,
        uri: &QString,
        name: &QString,
        ask: bool,
        preferred: bool,
        delivery: Delivery,
        double_click: bool,
    ) {
        self.as_mut().cancel();
        self.as_mut().clear_portal_error();
        self.as_mut().set_preparation_error(QString::default());
        let external = !matches!(delivery, Delivery::Normal);
        self.as_mut().set_display_name(name.clone());
        let uri = match Uri::parse(&uri.to_string()) {
            Ok(uri) => uri,
            Err(error) => {
                self.set_preparation_error(crate::model::message(
                    "action_open",
                    &[&error.to_string()],
                ));
                return;
            },
        };
        if let Err(error) = crate::model::local_uri_bytes(&uri) {
            self.set_preparation_error(crate::model::message("action_open", &[&error.to_string()]));
            return;
        }
        let Some(runtime) = crate::runtime_handle() else {
            self.set_preparation_error(crate::model::message("job_runtime", &[]));
            return;
        };
        let Some(generation) = self.rust().generation.checked_add(1) else {
            self.set_preparation_error(crate::model::message("activation_limit", &[]));
            return;
        };
        let mut context = OpContext::new(DirGeneration(generation));
        context.deadline = Some(Instant::now() + Duration::from_secs(10));
        let cancellation = context.cancellation.clone();
        self.as_mut().rust_mut().generation = generation;
        self.as_mut().rust_mut().cancellation = cancellation.clone();
        self.as_mut().set_preparing(true);
        let qt = self.qt_thread();
        let failed = qt.clone();
        let stopped = cancellation.clone();
        let work = async move {
            #[cfg(test)]
            crate::worker::progress_fault().await;
            let result = if external {
                LocalBackend.prepare_external_file(&uri, context).await
            } else {
                LocalBackend.prepare_open(&uri, context).await
            };
            // Keep the accepted file, not a pathname that could be replaced
            // while the application chooser or portal is waiting.
            let opened = match &result {
                Ok(PreparedOpen::File(f)) if !external => f.file.try_clone().ok(),
                _ => None,
            };
            let choices = if !external
                && matches!(&result,Ok(PreparedOpen::File(f)) if !f.chooser_recommended)
            {
                let path = uri
                    .try_local_bytes()
                    .map(|b| std::path::PathBuf::from(std::ffi::OsStr::from_bytes(b)));
                tokio::task::spawn_blocking(move || path.and_then(desktop::Choices::discover))
                    .await
                    .ok()
                    .flatten()
            } else {
                None
            };
            if cancellation.is_cancelled() {
                return;
            }
            let exec_mode = if double_click {
                tokio::task::spawn_blocking(crate::preferences::exec_double_click)
                    .await
                    .unwrap_or("ask")
            } else {
                ""
            };
            let launch_path = uri
                .try_local_bytes()
                .map(|b| std::path::PathBuf::from(std::ffi::OsStr::from_bytes(b)));
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if cancellation.is_cancelled() || model.rust().generation != generation {
                    return;
                }
                model.as_mut().set_preparing(false);
                match result {
                    Ok(PreparedOpen::File(file)) if matches!(delivery, Delivery::Mail(_)) => {
                        if let Delivery::Mail(address) = delivery {
                            model.compose_mail(file.file.as_raw_fd(), &QString::from(&address));
                        }
                    },
                    Ok(PreparedOpen::Directory(directory)) => {
                        if ask {
                            model.start_portal(directory.as_raw_fd(), true, false, false);
                        } else {
                            model.directory_resolved(&QString::from(uri.as_str()));
                        }
                    },
                    Ok(PreparedOpen::File(file)) => {
                        model.as_mut().set_owner_id(QString::from(&file.owner.to_string()));
                        model.as_mut().set_foreign_owner(file.foreign_owner);
                        if double_click && file.executable {
                            match exec_mode {
                                "open" => {
                                    model.as_mut().set_exec_choice(false);
                                    model.as_mut().set_launch_only(false);
                                    model.start_portal(
                                        file.file.as_raw_fd(),
                                        false,
                                        file.writable,
                                        false,
                                    );
                                    return;
                                },
                                "launch" if !file.foreign_owner => {
                                    let Some(path) = launch_path else {
                                        model.set_preparation_error(crate::model::message(
                                            "action_open",
                                            &["Missing executable path"],
                                        ));
                                        return;
                                    };
                                    model.as_mut().set_exec_choice(false);
                                    model.as_mut().set_launch_only(false);
                                    model.launch_file(file, path);
                                    return;
                                },
                                "launch" => {
                                    model.as_mut().rust_mut().pending = Some(file);
                                    model.as_mut().rust_mut().pending_path = launch_path;
                                    model.as_mut().set_exec_choice(false);
                                    model.as_mut().set_launch_only(true);
                                    model.set_needs_choice(true);
                                    return;
                                },
                                _ => {
                                    model.as_mut().rust_mut().pending = Some(file);
                                    model.as_mut().rust_mut().pending_path = launch_path;
                                    model.as_mut().set_exec_choice(true);
                                    model.as_mut().set_launch_only(false);
                                    model.set_needs_choice(true);
                                    return;
                                },
                            }
                        }
                        // A chooser URI may be a temporary grant. Never persist it
                        // or write our local open-count xattr through that grant.
                        if !external && model.rust().archive_work.is_none() {
                            model.as_mut().rust_mut().recent = Some((uri, opened));
                        }
                        if let Some(choices) = choices {
                            if !ask && !preferred {
                                model.as_mut().start_portal(
                                    file.file.as_raw_fd(),
                                    false,
                                    file.writable,
                                    true,
                                );
                            }
                            let json = choices.json();
                            model.as_mut().rust_mut().pending = Some(file);
                            model.as_mut().rust_mut().choices = Some(choices);
                            if preferred {
                                model.fallback_application();
                                return;
                            }
                            if ask {
                                model.set_applications(QString::from(&json));
                            }
                        } else if file.chooser_recommended && !ask {
                            model.as_mut().rust_mut().pending = Some(file);
                            model.set_needs_choice(true);
                        } else {
                            model.start_portal(file.file.as_raw_fd(), ask, file.writable, false);
                        }
                    },
                    Ok(_) => model.set_preparation_error(crate::model::message(
                        "action_open",
                        &[&std::io::Error::from(std::io::ErrorKind::Unsupported).to_string()],
                    )),
                    Err(hics_fm_vfs::VfsError::Io { source, .. })
                        if source.raw_os_error() == Some(libc::ELOOP) =>
                    {
                        model.set_preparation_error(crate::model::message("activation_loop", &[]))
                    },
                    Err(hics_fm_vfs::VfsError::NotFound { .. }) => model
                        .set_preparation_error(crate::model::message("activation_missing", &[])),
                    Err(hics_fm_vfs::VfsError::PermissionDenied { .. }) => {
                        model.set_preparation_error(crate::model::message("activation_denied", &[]))
                    },
                    Err(error) => model.set_preparation_error(crate::model::message(
                        "action_open",
                        &[&error.to_string()],
                    )),
                }
            }));
        };
        runtime.spawn(async move {
            if crate::worker::recover_worker("activation.prepare", work).await.is_ok() {
                return;
            }
            crate::delivery(failed.queue(move |mut model| {
                crate::require_gui_thread();
                if stopped.is_cancelled() || model.rust().generation != generation {
                    return;
                }
                model.as_mut().set_preparation_error(crate::model::message("vfs.worker", &[]));
                if !stopped.is_cancelled() && model.rust().generation == generation {
                    model.set_preparing(false);
                }
            }));
        });
    }
}
#[cfg(feature = "fuzz")]
fn glib_input(data: &[u8]) -> Option<&str> {
    std::str::from_utf8(data).ok().filter(|s| !s.as_bytes().contains(&0))
}

/// Exercise the GLib desktop-entry parser on untrusted text.
#[cfg(feature = "fuzz")]
pub fn fuzz_desktop_entry(data: &[u8]) {
    if let Some(text) = glib_input(data) {
        let file = gio::glib::KeyFile::new();
        // Malformed fuzz input is expected. Only a panic is a parser failure here.
        drop(file.load_from_data(text, gio::glib::KeyFileFlags::NONE));
    }
}

/// Exercise the real GLib Exec quoting parser on untrusted text.
#[cfg(feature = "fuzz")]
pub fn fuzz_exec_string(data: &[u8]) {
    if let Some(text) = glib_input(data) {
        // Malformed fuzz input is expected. Only a panic is a parser failure here.
        drop(gio::glib::shell_parse_argv(text));
    }
}
