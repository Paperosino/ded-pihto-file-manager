//! Independent cancellable metadata controller for a properties dialog.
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
        #[qproperty(QString, display_name, cxx_name = "displayName")]
        #[qproperty(QString, requested_uri, cxx_name = "requestedUri")]
        #[qproperty(QString, name_bytes, cxx_name = "nameBytes")]
        #[qproperty(QString, error)]
        #[qproperty(bool, busy)]
        #[qproperty(QString, size)]
        #[qproperty(QString, permissions)]
        #[qproperty(QString, owner)]
        #[qproperty(QString, modified)]
        #[qproperty(i32, kind)]
        type PropertiesModel = super::PropertiesModelRust;
        #[qinvokable]
        fn inspect(self: Pin<&mut PropertiesModel>, uri: &QString, name: &QString);
        #[qinvokable]
        fn cancel(self: Pin<&mut PropertiesModel>);
    }
    impl cxx_qt::Threading for PropertiesModel {}
}
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{EntryKind, Follow, OpContext, StatSync, VfsBackend};
use std::{
    pin::Pin,
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

#[derive(Default)]
pub struct PropertiesModelRust {
    display_name: QString,
    requested_uri: QString,
    name_bytes: QString,
    error: QString,
    busy: bool,
    size: QString,
    permissions: QString,
    owner: QString,
    modified: QString,
    kind: i32,
    generation: u64,
    cancellation: CancellationToken,
}
impl Drop for PropertiesModelRust {
    fn drop(&mut self) {
        self.cancellation.cancel();
    }
}
impl qobject::PropertiesModel {
    pub fn cancel(mut self: Pin<&mut Self>) {
        self.rust().cancellation.cancel();
        self.as_mut().set_busy(false);
    }

    pub fn inspect(mut self: Pin<&mut Self>, uri: &QString, name: &QString) {
        self.as_mut().cancel();
        self.as_mut().set_display_name(name.clone());
        self.as_mut().set_requested_uri(uri.clone());
        self.as_mut().set_name_bytes(QString::default());
        self.as_mut().set_error(QString::default());
        self.as_mut().set_size(QString::default());
        self.as_mut().set_permissions(QString::default());
        self.as_mut().set_owner(QString::default());
        self.as_mut().set_modified(QString::default());
        self.as_mut().set_kind(0);
        let parsed = match Uri::parse(&uri.to_string()) {
            Ok(uri) => uri,
            Err(error) => {
                self.set_error(QString::from(&error.to_string()));
                return;
            },
        };
        let bytes = parsed.local_bytes().rsplit(|b| *b == b'/').next().unwrap_or_default();
        let hex = bytes.iter().map(|byte| format!("{byte:02X}")).collect::<Vec<_>>().join(" ");
        self.as_mut().set_name_bytes(QString::from(&hex));
        if let Ok(name) = hics_fm_core::EntryName::new(bytes.to_vec()) {
            self.as_mut().set_display_name(QString::from(name.display_one_line().as_ref()));
        }
        let Some(runtime) = crate::RUNTIME.get() else {
            self.set_error(QString::from("Runtime not initialized"));
            return;
        };
        let Some(generation) = self.rust().generation.checked_add(1) else {
            self.set_error(QString::from("Metadata generation exhausted"));
            return;
        };
        let mut context = OpContext::new(DirGeneration(generation));
        context.deadline = Some(Instant::now() + Duration::from_secs(10));
        self.as_mut().rust_mut().generation = generation;
        self.as_mut().rust_mut().cancellation = context.cancellation.clone();
        let cancellation = context.cancellation.clone();
        self.as_mut().set_busy(true);
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let result =
                LocalBackend.stat(&parsed, Follow::NoFollow, StatSync::Refresh, context).await;
            let _ = qt.queue(move |mut model| {
                if cancellation.is_cancelled() || model.rust().generation != generation {
                    return;
                }
                match result {
                    Ok(meta) => {
                        model.as_mut().set_size(QString::from(
                            &meta.size.map(|n| n.to_string()).unwrap_or_default(),
                        ));
                        model.as_mut().set_permissions(QString::from(
                            &meta.mode.map(|n| format!("{:04o}", n & 0o7777)).unwrap_or_default(),
                        ));
                        let owner = match (meta.uid, meta.gid) {
                            (Some(uid), Some(gid)) => format!("UID {uid} · GID {gid}"),
                            _ => String::new(),
                        };
                        model.as_mut().set_owner(QString::from(&owner));
                        model.as_mut().set_modified(QString::from(
                            &meta.mtime.map(|time| time.sec.to_string()).unwrap_or_default(),
                        ));
                        model.as_mut().set_kind(match meta.kind {
                            EntryKind::Directory => 1,
                            EntryKind::File => 2,
                            EntryKind::Symlink => 3,
                            EntryKind::Special => 4,
                            _ => 0,
                        });
                    },
                    Err(error) => model.as_mut().set_error(QString::from(&error.to_string())),
                }
                model.set_busy(false);
            });
        });
    }
}
