//! Window-local read-only comparison. Only a bounded page crosses the Qt bridge.
mod checksums;
mod plan;
pub(crate) use plan::update::validate as validate_update;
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
        fn checksums(
            self: Pin<&mut FolderComparison>,
            location: &QString,
            selection: &QString,
            input: &QString,
            mode: i32,
        );
        #[qinvokable]
        fn compare(self: Pin<&mut FolderComparison>, left: &QString, right: &QString, bytes: bool);
        #[qinvokable]
        fn duplicates(self: Pin<&mut FolderComparison>, root: &QString);
        #[qinvokable]
        fn usage(self: Pin<&mut FolderComparison>, root: &QString);
        #[qinvokable]
        #[cxx_name = "usagePage"]
        fn usage_page(
            self: &FolderComparison,
            folder: i32,
            sort: i32,
            reverse: bool,
            offset: i32,
        ) -> QString;
        #[qinvokable]
        #[cxx_name = "updateSummary"]
        fn update_summary(self: &FolderComparison, choice: &QString) -> QString;
        #[qinvokable]
        #[cxx_name = "prepareDuplicates"]
        fn prepare_duplicates(self: Pin<&mut FolderComparison>, set: i32, newest: bool);
        #[qinvokable]
        #[cxx_name = "prepareUpdate"]
        fn prepare_update(self: Pin<&mut FolderComparison>, choice: &QString);
        #[qinvokable]
        #[cxx_name = "updateRequests"]
        fn update_requests(self: &FolderComparison) -> QString;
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

enum Mode {
    Pair(bool),
    Duplicates,
    Usage,
}
#[derive(Default)]
pub struct Comparison {
    phase: i32,
    token: Option<tokio_util::sync::CancellationToken>,
    report: plan::Report,
    prepared: String,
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
    fn update_summary(&self, choice: &QString) -> QString {
        QString::from(
            &self
                .rust()
                .report
                .update
                .summary(&choice.to_string())
                .map_or_else(|| "null".to_owned(), |v| v.to_string()),
        )
    }
    fn update_requests(&self) -> QString {
        QString::from(&self.rust().prepared)
    }
    fn prepare_duplicates(self: Pin<&mut Self>, set: i32, newest: bool) {
        let Ok(index) = usize::try_from(set).map(|n| n.wrapping_sub(1)) else { return };
        if index < self.rust().report.duplicates.len() {
            self.prepare(String::new(), Some((index, newest)));
        }
    }
    fn prepare_update(self: Pin<&mut Self>, choice: &QString) {
        self.prepare(choice.to_string(), None);
    }
    fn prepare(mut self: Pin<&mut Self>, choice: String, duplicate: Option<(usize, bool)>) {
        if self.rust().phase != 2 {
            return;
        }
        let Some(runtime) = crate::runtime_handle() else {
            self.update_phase(3);
            return;
        };
        let plan = std::mem::take(&mut self.as_mut().rust_mut().report.update);
        let group = duplicate.map(|(index, newest)| {
            (self.as_mut().rust_mut().report.duplicates.swap_remove(index), newest)
        });
        let cx = OpContext::new(DirGeneration(1));
        let token = cx.cancellation.clone();
        let qt = self.qt_thread();
        self.as_mut().rust_mut().token = Some(token.clone());
        self.update_phase(4);
        runtime.spawn(async move {
            let result = match group {
                Some((set, newest)) => set.prepare(newest, cx).await,
                None => plan.prepare(choice, cx).await,
            };
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if token.is_cancelled() {
                    return;
                }
                model.as_mut().rust_mut().token = None;
                match result {
                    Ok(requests) => {
                        model.as_mut().rust_mut().prepared = requests;
                        model.update_phase(5);
                    },
                    Err(_) => model.update_phase(6),
                }
            }));
        });
    }
    fn cancel(mut self: Pin<&mut Self>) {
        if let Some(token) = self.as_mut().rust_mut().token.take() {
            token.cancel();
        }
        self.as_mut().rust_mut().prepared.clear();
        self.as_mut().rust_mut().report = plan::Report::default();
        self.update_phase(0);
    }
    fn checksums(
        mut self: Pin<&mut Self>,
        location: &QString,
        selection: &QString,
        input: &QString,
        mode: i32,
    ) {
        self.as_mut().cancel();
        let Some(runtime) = crate::runtime_handle() else {
            self.update_phase(3);
            return;
        };
        let cx = OpContext::new(DirGeneration(1));
        let token = cx.cancellation.clone();
        let qt = self.qt_thread();
        let work = checksums::run(
            location.to_string(),
            selection.to_string(),
            input.to_string(),
            mode,
            cx,
        );
        self.as_mut().rust_mut().token = Some(token.clone());
        self.update_phase(1);
        runtime.spawn(async move {
            let result =
                work.await.unwrap_or_else(|reason| serde_json::json!({"error":reason}).to_string());
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if token.is_cancelled() {
                    return;
                }
                model.as_mut().rust_mut().token = None;
                model.as_mut().rust_mut().prepared = result;
                model.update_phase(2);
            }));
        });
    }
    fn compare(self: Pin<&mut Self>, left: &QString, right: &QString, bytes: bool) {
        self.launch(left, right, Mode::Pair(bytes));
    }
    fn duplicates(self: Pin<&mut Self>, root: &QString) {
        self.launch(root, root, Mode::Duplicates);
    }
    fn usage(self: Pin<&mut Self>, root: &QString) {
        self.launch(root, root, Mode::Usage);
    }
    fn usage_page(&self, folder: i32, sort: i32, reverse: bool, offset: i32) -> QString {
        QString::from(&self.rust().report.usage.page(folder, sort, reverse, offset))
    }
    fn launch(mut self: Pin<&mut Self>, left: &QString, right: &QString, mode: Mode) {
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
            let result = match mode {
                Mode::Pair(bytes) => plan::compare(a, b, bytes, cx).await,
                Mode::Usage => plan::usage::scan(a, cx).await,
                Mode::Duplicates => plan::duplicates::scan(a, cx).await,
            };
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
        let report = &self.rust().report;
        let Some(group) = (if filter < 0 {
            report
                .duplicates
                .get(filter.unsigned_abs() as usize - 1)
                .and_then(|set| report.groups[0].get(set.start..set.start + set.count))
        } else {
            report.groups.get(filter as usize).map(Vec::as_slice)
        }) else {
            return QString::default();
        };
        let start = usize::try_from(offset).unwrap_or_default().min(group.len());
        let items = group[start..group.len().min(start + 100)].join(",");
        QString::from(&format!(
            r#"{{"total":{},"rows":[{}],"sets":{},"savings":"{}","skipped":{}}}"#,
            group.len(),
            items,
            report.sets,
            report.savings,
            report.skipped
        ))
    }
}
