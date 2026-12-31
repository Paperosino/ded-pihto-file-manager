//! Window-local read-only comparison. Only a bounded page crosses the Qt bridge.
mod plan;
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
        #[qproperty(i32, phase, READ, NOTIFY)]
        type FolderComparison = super::Comparison;
        #[qinvokable]
        fn compare(self: Pin<&mut FolderComparison>, left: &QString, right: &QString, bytes: bool);
        #[qinvokable]
        fn cancel(self: Pin<&mut FolderComparison>);
        #[qinvokable]
        fn page(self: &FolderComparison, filter: i32, offset: i32) -> QString;
    }
    impl cxx_qt::Threading for FolderComparison {}
}
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::OpContext;
use std::pin::Pin;

#[derive(Default)]
pub struct Comparison {
    phase: i32,
    token: Option<tokio_util::sync::CancellationToken>,
    report: plan::Report,
}

impl Drop for Comparison {
    fn drop(&mut self) {
        if let Some(token) = self.token.take() {
            token.cancel();
        }
    }
}

impl qobject::FolderComparison {
    fn update_phase(mut self: Pin<&mut Self>, phase: i32) {
        self.as_mut().rust_mut().phase = phase;
        self.phase_changed();
    }
    fn cancel(mut self: Pin<&mut Self>) {
        if let Some(token) = self.as_mut().rust_mut().token.take() {
            token.cancel();
        }
        self.as_mut().rust_mut().report = plan::Report::default();
        self.update_phase(0);
    }
    fn compare(mut self: Pin<&mut Self>, left: &QString, right: &QString, bytes: bool) {
        self.as_mut().cancel();
        let parse = |value: &QString| {
            Uri::parse(&value.to_string()).ok().filter(|uri| uri.to_local_path().is_ok())
        };
        let (Some(a), Some(b), Some(runtime)) =
            (parse(left), parse(right), crate::runtime_handle())
        else {
            self.update_phase(3);
            return;
        };
        let cx = OpContext::new(DirGeneration(1));
        let token = cx.cancellation.clone();
        let qt = self.qt_thread();
        self.as_mut().rust_mut().token = Some(token.clone());
        self.update_phase(1);
        runtime.spawn(async move {
            let result = plan::compare(a, b, bytes, cx).await;
            if token.is_cancelled() {
                return;
            }
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if token.is_cancelled() {
                    return;
                }
                model.as_mut().rust_mut().token = None;
                match result {
                    Ok(report) => {
                        model.as_mut().rust_mut().report = report;
                        model.update_phase(2);
                    },
                    Err(_) => model.update_phase(3),
                }
            }));
        });
    }
    fn page(&self, filter: i32, offset: i32) -> QString {
        let Some(group) =
            usize::try_from(filter).ok().and_then(|n| self.rust().report.groups.get(n))
        else {
            return QString::default();
        };
        let start = usize::try_from(offset).unwrap_or_default().min(group.len());
        let items = group[start..group.len().min(start + 100)].join(",");
        QString::from(&format!(r#"{{"total":{},"rows":[{}]}}"#, group.len(), items))
    }
}
