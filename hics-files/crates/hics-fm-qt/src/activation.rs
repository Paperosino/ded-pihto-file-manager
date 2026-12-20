//! Local descriptor preparation and explicit portal activation; no Exec interpretation.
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
    }
    extern "RustQt" {
        #[qobject]
        #[base = PortalClient]
        #[qml_element]
        #[qproperty(bool, preparing)]
        #[qproperty(bool, needs_choice, cxx_name = "needsChoice")]
        #[qproperty(QString, preparation_error, cxx_name = "preparationError")]
        #[qproperty(QString, display_name, cxx_name = "displayName")]
        type FileActivation = super::FileActivationRust;
        #[qinvokable]
        fn open(self: Pin<&mut FileActivation>, uri: &QString, name: &QString, ask: bool);
        #[qinvokable]
        fn cancel(self: Pin<&mut FileActivation>);
        #[qinvokable]
        #[cxx_name = "confirmChoice"]
        fn confirm_choice(self: Pin<&mut FileActivation>);
    }
    // SAFETY: all inherited Qt operations and signals are used only on the object's Qt thread.
    unsafe extern "RustQt" {
        #[inherit]
        fn start_portal(
            self: Pin<&mut FileActivation>,
            descriptor: i32,
            ask: bool,
            writable: bool,
        ) -> bool;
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
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use hics_fm_backend_local::{LocalBackend, PreparedFile, PreparedOpen};
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::OpContext;
use std::{
    os::fd::AsRawFd,
    pin::Pin,
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

#[derive(Default)]
pub struct FileActivationRust {
    preparing: bool,
    needs_choice: bool,
    preparation_error: QString,
    display_name: QString,
    generation: u64,
    cancellation: CancellationToken,
    pending: Option<PreparedFile>,
}
impl Drop for FileActivationRust {
    fn drop(&mut self) {
        self.cancellation.cancel();
    }
}
impl qobject::FileActivation {
    pub fn cancel(mut self: Pin<&mut Self>) {
        self.rust().cancellation.cancel();
        self.as_mut().cancel_portal();
        self.as_mut().rust_mut().pending = None;
        self.as_mut().set_preparing(false);
        self.as_mut().set_needs_choice(false);
    }
    pub fn confirm_choice(mut self: Pin<&mut Self>) {
        let pending = self.as_mut().rust_mut().pending.take();
        self.as_mut().set_needs_choice(false);
        if let Some(file) = pending {
            self.start_portal(file.file.as_raw_fd(), true, file.writable);
        }
    }
    pub fn open(mut self: Pin<&mut Self>, uri: &QString, name: &QString, ask: bool) {
        self.as_mut().cancel();
        self.as_mut().clear_portal_error();
        self.as_mut().set_preparation_error(QString::default());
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
        runtime.spawn(async move {
            let result = LocalBackend.prepare_open(&uri, context).await;
            if cancellation.is_cancelled() {
                return;
            }
            let _ = qt.queue(move |mut model| {
                crate::require_gui_thread();
                if cancellation.is_cancelled() || model.rust().generation != generation {
                    return;
                }
                model.as_mut().set_preparing(false);
                match result {
                    Ok(PreparedOpen::Directory(directory)) => {
                        if ask {
                            model.start_portal(directory.as_raw_fd(), true, false);
                        } else {
                            model.directory_resolved(&QString::from(uri.as_str()));
                        }
                    },
                    Ok(PreparedOpen::File(file)) => {
                        if file.chooser_recommended && !ask {
                            model.as_mut().rust_mut().pending = Some(file);
                            model.set_needs_choice(true);
                        } else {
                            model.start_portal(file.file.as_raw_fd(), ask, file.writable);
                        }
                    },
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
            });
        });
    }
}
