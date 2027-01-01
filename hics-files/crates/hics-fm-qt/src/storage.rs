//! Cancelable device and GVfs requests. No addresses or backend diagnostics enter logs.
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
        #[qproperty(bool, busy)]
        #[qproperty(bool, implicit_tls, cxx_name = "implicitTls")]
        #[qproperty(QString, nfs_plan, cxx_name = "nfsPlan")]
        #[qproperty(QString, routes)]
        #[qproperty(QString, places)]
        #[qproperty(QString, devices)]
        #[qproperty(bool, drive_unavailable, cxx_name = "driveUnavailable")]
        #[qproperty(QString, gvfs_rows, cxx_name = "gvfsRows")]
        #[qproperty(i32, mount_prompt, cxx_name = "mountPrompt")]
        #[qproperty(bool, waiting)]
        #[qproperty(QString, failure)]
        #[qproperty(QString, protocol_reason, cxx_name = "protocolReason")]
        #[qproperty(QString, holders)]
        #[qproperty(QString, holder_state, cxx_name = "holderState")]
        #[qproperty(QString, remote)]
        #[qproperty(QString, preview)]
        #[qproperty(QString, work_path, cxx_name = "workPath")]
        #[qproperty(QString, work_status, cxx_name = "workStatus")]
        #[qproperty(bool, work_checking, cxx_name = "workChecking")]
        #[qproperty(QString, bridge_path, cxx_name = "bridgePath")]
        #[qproperty(QString, transfer_rate, cxx_name = "transferRate")]
        #[qproperty(QString, preliminary)]
        #[qproperty(QString, notice)]
        type StorageModel = super::StorageModelRust;
        #[qinvokable]
        #[cxx_name = "answerMount"]
        fn answer_mount(self: Pin<&mut StorageModel>, user: QString, password: QString);
        #[qinvokable]
        fn request(self: Pin<&mut StorageModel>, action: QString, input: QString);
        #[qinvokable]
        fn cancel(self: Pin<&mut StorageModel>);
        #[qinvokable]
        fn retry(self: Pin<&mut StorageModel>);
        #[qinvokable]
        fn login(
            self: Pin<&mut StorageModel>,
            address: QString,
            user: QString,
            secret: QString,
            agent: bool,
            remember: bool,
            fingerprint: QString,
        );
        #[qinvokable]
        #[cxx_name = "workAction"]
        fn work_action(self: Pin<&mut StorageModel>, command: QString);
        #[qinvokable]
        fn transfer(
            self: Pin<&mut StorageModel>,
            action: QString,
            index: i32,
            source: QString,
            name: QString,
        );
        #[qinvokable]
        fn forget(self: Pin<&mut StorageModel>, address: QString, user: QString);
        #[qinvokable]
        #[cxx_name = "pickerStep"]
        fn picker_step(self: Pin<&mut StorageModel>, start: &QString) -> i32;
        #[qinvokable]
        #[cxx_name = "cameraPickerIndex"]
        fn camera_picker_index(self: &StorageModel, uri: &QString) -> i32;
        #[qinvokable]
        #[cxx_name = "pickerVersion"]
        fn picker_version(self: &StorageModel, index: i32) -> QString;
        #[qinvokable]
        #[cxx_name = "pickerUri"]
        fn picker_uri(self: &StorageModel, index: i32) -> QString;
        #[qinvokable]
        fn visit(self: Pin<&mut StorageModel>, index: i32);
        #[qinvokable]
        #[cxx_name = "validateServer"]
        fn validate_server(self: Pin<&mut StorageModel>, address: &QString) -> bool;
        #[qinvokable]
        #[cxx_name = "agentAvailable"]
        fn agent_available(self: &StorageModel) -> bool;
        #[qinvokable]
        fn leave(self: Pin<&mut StorageModel>);
        #[qsignal]
        fn mounted(self: Pin<&mut StorageModel>, uri: QString);
    }
    impl cxx_qt::Threading for StorageModel {}
}
#[cfg(feature = "gvfs")]
#[path = "gvfs.rs"]
mod gvfs;
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use hics_fm_storage::StorageError;
use std::{pin::Pin, time::Duration};
use tokio_util::sync::CancellationToken;
// A timed-out connection retains its permit until the worker returns.
// Neither discovery nor device control may queue behind that permit.
static DEVICES: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
static DISCOVERY: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
pub(crate) static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
#[derive(Default)]
pub struct StorageModelRust {
    busy: bool,
    implicit_tls: bool,
    routes: QString,
    places: QString,
    devices: QString,
    drive_unavailable: bool,
    gvfs_rows: QString,
    gvfs_current: Option<String>,
    gvfs_page: Option<serde_json::Value>,
    registry: CancellationToken,
    mount_prompt: i32,
    mount_reply: Option<tokio::sync::oneshot::Sender<hics_fm_storage::mount_prompt::Answer>>,
    nfs_plan: QString,
    waiting: bool,
    pending: Option<Task>,
    failure: QString,
    protocol_reason: QString,
    holders: QString,
    holder_state: QString,
    remote: QString,
    preview: QString,
    work_path: QString,
    work_status: QString,
    work_checking: bool,
    working: Option<hics_fm_storage::native::WorkingCopy>,
    bridge_path: QString,
    transfer_rate: QString,
    preliminary: QString,
    notice: QString,
    browser: Option<hics_fm_storage::native::Browser>,
    token: CancellationToken,
}
enum Task {
    Camera(String),
    SendCamera(String),
    Login(String, String, zeroize::Zeroizing<String>, bool, bool, String, bool),
    Visit(i32),
    PickerStep(String),
    Transfer(String, i32, String, String),
    Forget(String, String),
}
impl Drop for StorageModelRust {
    fn drop(&mut self) {
        self.registry.cancel();
        self.token.cancel();
    }
}
impl qobject::StorageModel {
    // Drop the interrupted browser. A transfer may already have published
    // remotely, so never enqueue an automatic retry on this path.
    fn spawn_storage(
        &self,
        runtime: &tokio::runtime::Handle,
        active: CancellationToken,
        work: impl std::future::Future<Output = ()> + Send + 'static,
    ) {
        let qt = self.qt_thread();
        runtime.spawn(async move {
            if crate::worker::recover_worker("storage", work).await.is_err() {
                crate::delivery(qt.queue(move |mut model| {
                    crate::require_gui_thread();
                    if active.is_cancelled() {
                        return;
                    }
                    model.as_mut().rust_mut().mount_reply = None;
                    model.as_mut().set_mount_prompt(0);
                    model.as_mut().set_transfer_rate(QString::default());
                    model.as_mut().set_failure(QString::from("backendUnavailable"));
                    model.set_busy(false);
                }));
            }
        });
    }
    fn retry(mut self: Pin<&mut Self>) {
        if self.rust().busy {
            return;
        }
        if let Some(task) = self.as_mut().rust_mut().pending.take() {
            self.as_mut().set_waiting(false);
            self.remote_task(task);
        }
    }
    fn answer_mount(mut self: Pin<&mut Self>, user: QString, password: QString) {
        let Some(reply) = self.as_mut().rust_mut().mount_reply.take() else { return };
        self.as_mut().set_mount_prompt(0);
        if reply
            .send(hics_fm_storage::mount_prompt::Answer {
                user: user.to_string(),
                password: zeroize::Zeroizing::new(password.to_string()),
            })
            .is_err()
        {
            tracing::debug!(target:"hics_files", "Mount request expired before reply");
        }
    }
    fn cancel(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().mount_reply = None;
        self.as_mut().set_mount_prompt(0);
        self.as_mut().rust_mut().pending = None;
        self.as_mut().set_waiting(false);
        self.rust().token.cancel();
        self.as_mut().set_preliminary(QString::default());
        self.as_mut().set_notice(QString::default());
        self.as_mut().set_holders(QString::default());
        self.as_mut().set_holder_state(QString::default());
        self.as_mut().set_transfer_rate(QString::default());
        self.as_mut().set_protocol_reason(QString::default());
        self.as_mut().set_failure(QString::default());
        self.set_busy(false);
    }
    fn leave(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().gvfs_current = None;
        self.as_mut().rust_mut().gvfs_page = None;
        self.rust().registry.cancel();
        self.as_mut().set_gvfs_rows(QString::default());
        if self.rust().busy {
            hics_fm_storage::metrics::leaving();
        }
        self.as_mut().set_bridge_path(QString::default());
        self.as_mut().cancel();
        self.as_mut().set_nfs_plan(QString::default());
        self.as_mut().rust_mut().browser = None;
        self.as_mut().set_preview(QString::default());
        self.set_remote(QString::default());
    }
    fn login(
        self: Pin<&mut Self>,
        address: QString,
        user: QString,
        secret: QString,
        agent: bool,
        remember: bool,
        fingerprint: QString,
    ) {
        let implicit = self.rust().implicit_tls;
        self.remote_task(Task::Login(
            address.to_string(),
            user.to_string(),
            zeroize::Zeroizing::new(secret.to_string()),
            agent,
            remember,
            fingerprint.to_string(),
            implicit,
        ));
    }
    fn forget(self: Pin<&mut Self>, address: QString, user: QString) {
        self.remote_task(Task::Forget(address.to_string(), user.to_string()));
    }
    fn validate_server(mut self: Pin<&mut Self>, address: &QString) -> bool {
        if hics_fm_storage::valid_server_address(&address.to_string()) {
            return true;
        }
        self.as_mut().set_failure(QString::from("invalid"));
        false
    }
    fn agent_available(&self) -> bool {
        std::env::var_os("SSH_AUTH_SOCK").is_some_and(|v| !v.is_empty())
    }
    // 0 reached, 1 awaiting the next committed list, -1 refused.
    fn picker_step(self: Pin<&mut Self>, start: &QString) -> i32 {
        if self.picker_uri(-1).is_empty() {
            return -1;
        }
        if self.picker_uri(-1) == *start {
            return 0;
        }
        let text = start.to_string();
        #[cfg(feature = "gvfs")]
        if self.rust().browser.is_none() {
            let Some(row) =
                self.rust().gvfs_page.as_ref().and_then(|page| gvfs::picker_child(page, &text))
            else {
                return -1;
            };
            self.visit(row);
            return 1;
        }
        let Some(browser) = self.rust().browser.as_ref() else { return -1 };
        match browser.picker_at(&text) {
            Ok(true) => 0,
            Ok(false) => {
                self.remote_task(Task::PickerStep(text));
                1
            },
            Err(_) => -1,
        }
    }

    fn camera_picker_index(&self, uri: &QString) -> i32 {
        if self.picker_uri(-1).is_empty() {
            return -1;
        }
        self.rust()
            .browser
            .as_ref()
            .and_then(|b| b.camera_picker_index(&uri.to_string()).ok())
            .unwrap_or(-1)
    }

    fn picker_version(&self, index: i32) -> QString {
        if index < 0 || self.picker_uri(index).is_empty() {
            return QString::default();
        }
        self.rust()
            .browser
            .as_ref()
            .and_then(|b| b.picker_version(index as usize))
            .map(|tag| QString::from(tag.as_str()))
            .unwrap_or_default()
    }

    fn picker_uri(&self, index: i32) -> QString {
        let state = self.rust();
        if state.busy
            || state.waiting
            || !state.preview.is_empty()
            || state.remote.is_empty()
            || index < -1
        {
            return QString::default();
        }
        if let (Some(key), Some(page)) = (&state.gvfs_current, &state.gvfs_page)
            && state.browser.is_none()
            && page.get("id").and_then(|v| v.as_str()) == Some(key.as_str())
        {
            let Some(dir) = page.get("directory").and_then(|v| v.as_str()) else {
                return QString::default();
            };
            if index == -1 {
                return QString::from(dir);
            }
            let Ok(row) = usize::try_from(index) else { return QString::default() };
            let Some(item) = page.get("items").and_then(|v| v.get(row)) else {
                return QString::default();
            };
            let Some(leaf) = item.get("leaf").and_then(|v| v.as_str()) else {
                return QString::default();
            };
            let suffix =
                if item.get("folder").and_then(|v| v.as_bool()) == Some(true) { "/" } else { "" };
            return QString::from(format!("{dir}{leaf}{suffix}").as_str());
        }
        state
            .browser
            .as_ref()
            .and_then(|browser| browser.picker_uri(usize::try_from(index).ok()))
            .map(|value| QString::from(value.as_str()))
            .unwrap_or_default()
    }

    fn visit(self: Pin<&mut Self>, index: i32) {
        if self.rust().busy || self.rust().waiting {
            return;
        }
        if index == -1 && !self.rust().preview.to_string().is_empty() {
            self.set_preview(QString::default());
            return;
        }
        if let (Some(key), Some(page)) = (&self.rust().gvfs_current, &self.rust().gvfs_page)
            && self.rust().browser.is_none()
            && page.get("id").and_then(|v| v.as_str()) == Some(key.as_str())
        {
            let Some(mut parts) = page.get("parts").and_then(|v| v.as_array()).cloned() else {
                return;
            };
            if index == -1 {
                if parts.pop().is_none() {
                    return;
                }
            } else {
                let Ok(row) = usize::try_from(index) else { return };
                let Some(item) = page.get("items").and_then(|v| v.get(row)) else { return };
                if item.get("folder").and_then(|v| v.as_bool()) != Some(true) {
                    return;
                }
                let Some(raw) = item.get("raw") else { return };
                parts.push(raw.clone());
            }
            let input = serde_json::json!({"id":key,"parts":parts}).to_string();
            self.request(QString::from("gvfsOpen"), QString::from(input.as_str()));
            return;
        }
        self.remote_task(Task::Visit(index));
    }
    fn work_action(mut self: Pin<&mut Self>, command: QString) {
        if *self.work_checking() || *self.busy() {
            return;
        }
        let Some(copy) = self.rust().working.clone() else {
            return;
        };
        let action = command.to_string();
        if action == "detach" {
            // Detach never deletes the file or an editor's unsaved changes.
            self.as_mut().rust_mut().working = None;
            self.as_mut().set_work_path(QString::default());
            self.set_work_status(QString::default());
            return;
        }
        let launch = action == "reopen";
        if !launch && action != "check" {
            return;
        }
        let Some(runtime) = crate::runtime_handle() else {
            return;
        };
        self.as_mut().set_work_checking(true);
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let result = tokio::time::timeout(
                Duration::from_secs(10),
                crate::worker::recover_worker("working copy", copy.inspect(launch)),
            )
            .await;
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                let previous = model.rust().work_status.to_string();
                let status = match result {
                    _ if matches!(previous.as_str(), "sent" | "conflict" | "uncertain") => {
                        previous.as_str()
                    },
                    Ok(Ok(Ok(true))) => "dirty",
                    Ok(Ok(Ok(false))) => "clean",
                    Ok(Ok(Err(StorageError::NoHandler))) => "handler",
                    _ => "local",
                };
                model.as_mut().set_work_status(QString::from(status));
                model.set_work_checking(false);
            }));
        });
    }
    fn transfer(self: Pin<&mut Self>, action: QString, index: i32, source: QString, name: QString) {
        match action.to_string().as_str() {
            "editDocument" if self.rust().working.is_some() => return,
            "sendDocument"
                if *self.work_checking() || self.rust().work_status.to_string() != "dirty" =>
            {
                return;
            },
            _ => {},
        }
        self.remote_task(Task::Transfer(
            action.to_string(),
            index,
            source.to_string(),
            name.to_string(),
        ));
    }
    fn remote_task(mut self: Pin<&mut Self>, task: Task) {
        if self.rust().busy || self.rust().waiting {
            return;
        }
        let Some(runtime) = crate::runtime_handle() else { return };
        let runtime = crate::network_runtime::handle().unwrap_or(runtime);
        if matches!(task, Task::Transfer(..) | Task::Visit(_) | Task::PickerStep(_))
            && self.rust().browser.is_none()
        {
            self.set_failure(QString::from("backendUnavailable"));
            return;
        }
        let mut working = self.rust().working.clone();
        let mut browser = self.as_mut().rust_mut().browser.take();
        let token = CancellationToken::new();
        self.rust().token.cancel();
        self.as_mut().rust_mut().token = token.clone();
        self.as_mut().set_transfer_rate(QString::default());
        self.as_mut().set_protocol_reason(QString::default());
        self.as_mut().set_failure(QString::default());
        self.as_mut().set_notice(QString::default());
        let qt = self.qt_thread();
        self.as_mut().set_busy(true);
        self.spawn_storage(&runtime.clone(), token.clone(), async move {
            // Keep the immutable row index with its browser. Never copy a login
            // task, replay a deletion or repeat an uncertain publication.
            let retry=match &task{
                Task::Transfer(action,index,source,name) if matches!(action.as_str(),"download"|"upload")=>
                    Some(Task::Transfer(action.clone(),*index,source.clone(),name.clone())),
                _=>None,
            };
            let editing=matches!(&task,Task::Transfer(action,..) if action=="editDocument");
            let sending=matches!(&task,Task::Transfer(action,..) if action=="sendDocument");
            let download=editing || matches!(&task,Task::Transfer(action,..) if matches!(action.as_str(),"download"|"importJpeg"));
            let writing=matches!(&task,Task::Transfer(..)|Task::SendCamera(_));
            let measured=editing || sending || matches!(&task,Task::Transfer(action,..) if matches!(action.as_str(),"download"|"upload"|"replace"));
            let listing=matches!(&task,Task::Login(..)|Task::Visit(_)|Task::PickerStep(_));
            let metric=hics_fm_storage::metrics::Scope::new(
                match &task{
                    Task::Camera(_)|Task::SendCamera(_)=>"mtp",
                    Task::Login(url,..)|Task::Forget(url,..)=>url.as_str(),
                    _=>browser.as_ref().and_then(|b|b.location().ok()).unwrap_or("other"),
                },
                match &task{
                    Task::SendCamera(_)=>"upload",
                    Task::Transfer(action,..)=>action,
                    Task::Login(..)|Task::Camera(_)=>"list",
                    _=>"open",
                }, browser.as_ref());
            // Preparation, read-only bridges and previews are not mutations.
            // Unknown actions fail closed in begin_storage before polling the protocol.
            let mutation = match &task {
                Task::SendCamera(_) => Some("sendCamera"),
                _ if editing => Some("download"),
                _ if sending => Some("replace"),
                Task::Transfer(action,..) if !action.starts_with("prepare-")
                    && !matches!(action.as_str(),"external"|"bridge"|"releaseBridge") => Some(action.as_str()),
                _ => None,
            };
            let admission = match mutation {
                Some(action) => match crate::operations::engine().await {
                    Ok(engine) => engine.begin_storage(action).await.map(Some),
                    Err(error) => Err(error),
                },
                None => Ok(None),
            };
            let seconds = if writing {300} else {30};
            let limit=Duration::from_secs(browser.as_ref().map_or(seconds, |b| b.operation_seconds(seconds)));
            // Keep a single heap allocation for the large, mutually exclusive
            // protocol futures across progress, tracing and cancellation wrappers.
            let future=Box::pin(async {
                let location=match &task{
                    Task::Camera(_)|Task::SendCamera(_)=>"mtp://usb/",
                    Task::Login(url,..)|Task::Forget(url,..)=>url.as_str(),
                    _=>browser.as_ref().ok_or(StorageError::BackendUnavailable)?.location()?,
                };
                let _admission=hics_fm_storage::Admission::acquire(location)?;
                let _permit=SLOTS.acquire().await.map_err(|_|StorageError::Unavailable)?;
                match task{
                    Task::SendCamera(raw)=>{
                        let (row,captured):(serde_json::Value,String)=serde_json::from_str(&raw).map_err(|_|StorageError::Invalid)?;
                        let selected=crate::copy_sources::decode(&captured).map_err(|_|StorageError::Changed)?;
                        let count=selected.len();
                        let sources=selected.into_iter().map(|entry|{
                            Ok((entry.uri.to_string(),Some(entry.expected.ok_or(StorageError::Changed)?)))
                        }).collect::<Result<Vec<_>,StorageError>>()?;
                        let updates=qt.clone();
                        let cancel=token.clone();
                        let folder=hics_fm_storage::native::export_camera(row,sources,move |done,total|{
                            let current=cancel.clone();
                            crate::delivery(updates.queue(move |mut model|{ crate::require_gui_thread();
                                if !current.is_cancelled() && model.rust().busy {
                                    model.as_mut().set_notice(QString::from(&format!("sending:{done}:{total}")));
                                }
                            }));
                        }).await?;
                        Ok(serde_json::json!({"notice":format!("sent:{count}:{folder}")}))
                    }
                    Task::Camera(raw)=>{
                        let row=serde_json::from_str(&raw).map_err(|_|StorageError::Invalid)?;
                        let (session,listing)=hics_fm_storage::native::Browser::camera(row).await?;
                        browser=Some(session);
                        Ok(listing)
                    }
                    Task::Login(url,user,pass,agent,remember,fingerprint,implicit)=>{
                        let choice=hics_fm_storage::native::CertificateChoice::new(&fingerprint,implicit);
                        let login=hics_fm_storage::native::Browser::login_with_certificate(&url,&user,pass,agent,remember,choice.clone()).await;
                        if let (Err(StorageError::FtpTls|StorageError::HostKey),Some(hash))=(&login,choice.fingerprint()){
                            return Ok(serde_json::json!({"fingerprint":hash}));
                        }
                        let (session,listing)=login?;
                        browser=Some(session);
                        Ok(listing)
                    }
                    Task::Forget(url,user)=>{
                        hics_fm_storage::native::forget(&url,&user).await?;
                        Ok(serde_json::json!({"notice":"forgotten"}))
                    }
                    Task::PickerStep(start)=>browser.as_mut().ok_or(StorageError::Changed)?.picker_step(&start).await,
                    Task::Visit(index)=>browser.as_mut().ok_or(StorageError::Changed)?.select(index).await,
                    Task::Transfer(action,index,source,name)=>{
                        let remote=browser.as_mut().ok_or(StorageError::Changed)?;
                        if editing {
                            working=Some(remote.edit_document(index).await?);
                            return Ok(serde_json::json!({}));
                        }
                        if sending {
                            let copy=working.as_ref().ok_or(StorageError::Changed)?;
                            return remote.send_document(copy).await;
                        }
                        if action=="releaseBridge" {
                            remote.release_export();
                            return Ok(serde_json::json!({"bridgePath":""}));
                        }
                        if action=="external" {
                            let path=remote.open_external(index).await?;
                            return Ok(match path {
                                Some(path)=>serde_json::json!({"bridgePath":path.to_str().ok_or(StorageError::BridgeUnavailable)?}),
                                None=>serde_json::json!({"notice":"launched"}),
                            });
                        }
                        if action=="bridge" {
                            let path=remote.export_read_only(index).await?;
                            return Ok(serde_json::json!({"bridgePath":path.to_str().ok_or(StorageError::BridgeUnavailable)?}));
                        }
                        if let Some(change)=action.strip_prefix("prepare-"){
                            remote.prepare_smb_change(change,index,&name).await?;
                            return Ok(serde_json::json!({"notice":action}));
                        }
                        if action=="importJpeg" {
                            let updates=qt.clone();
                            let cancel=token.clone();
                            let mut last=None;
                            let tag=if name.is_empty(){"photos"}else{"days"};
                            let report=move |done:usize,total:usize|{
                                let now=std::time::Instant::now();
                                if done<total && last.is_some_and(|t|now.duration_since(t)<Duration::from_millis(100)){return;}
                                last=Some(now);
                                let current=cancel.clone();
                                crate::delivery(updates.queue(move |mut model|{ crate::require_gui_thread();
                                    if !current.is_cancelled() && model.rust().busy {
                                        model.as_mut().set_notice(QString::from(&format!("{tag}:{done}:{total}")));
                                    }
                                }));
                            };
                            if !name.is_empty(){
                                let (saved,same,conflicts)=remote.import_by_day(&source,&name,report).await?;
                                return Ok(serde_json::json!({"notice":format!("dated:{saved}:{same}:{conflicts}")}));
                            }
                            let count=remote.import_jpegs(&source,report).await?;
                            return Ok(serde_json::json!({"notice":format!("photos:{count}:{count}")}));
                        }
                        if action=="download"{
                            let updates=qt.clone();
                            let cancel=token.clone();
                            let progress=qt.clone();
                            let live=token.clone();
                            let mut last=None;
                            remote.download_observing(index,&source,move || {
                                hics_fm_storage::metrics::reconnect();
                                let current=cancel.clone();
                                crate::delivery(updates.queue(move |mut model|{ crate::require_gui_thread();
                                    if !current.is_cancelled() && model.rust().busy {
                                        model.as_mut().set_notice(QString::from("recovering"));
                                    }
                                }));
                            },move |done,total|{
                                let now=std::time::Instant::now();
                                if done<total && last.is_some_and(|at| now.duration_since(at)<Duration::from_millis(100)){return;}
                                last=Some(now);
                                let current=live.clone();
                                crate::delivery(progress.queue(move |mut model|{ crate::require_gui_thread();
                                    if !current.is_cancelled() && model.rust().busy {
                                        model.as_mut().set_notice(QString::from(&format!("import:{done}:{total}")));
                                    }
                                }));
                            }).await?;
                            return Ok(serde_json::json!({"notice":"download"}));
                        }
                        let (uri,expected)=if action=="upload" || action=="replace"{
                            let selected=crate::copy_sources::decode(&source).map_err(|_|StorageError::Changed)?;
                            let [entry]=selected.as_slice() else{return Err(StorageError::Changed)};
                            (entry.uri.to_string(),Some(entry.expected.ok_or(StorageError::Changed)?))
                        }else{(String::new(),None)};
                        let updates=qt.clone();
                        let cancel=token.clone();
                        let mut value=remote.create_reporting(&action,index,&uri,&name,expected,move |attempt|{
                            hics_fm_storage::metrics::reconnect();
                            let current=cancel.clone();
                            crate::delivery(updates.queue(move |mut model|{ crate::require_gui_thread();
                                if !current.is_cancelled() && model.rust().busy {
                                    model.as_mut().set_notice(QString::from(&format!("uploadRetry{attempt}")));
                                }
                            }));
                        }).await?;
                        let notice=if let Some(backup)=value.get("backup").and_then(|v|v.as_str()){
                            format!("backup:{backup}")
                        }else{match action.as_str(){"replace"=>"replaced","delete"=>"deleted","rename"|"renameReplace"=>"renamed",_=>"created"}.to_owned()};
                        value.as_object_mut().ok_or(StorageError::Changed)?.insert("notice".into(),serde_json::json!(notice));
                        Ok(value)
                    }
                }
            });
            let observed=async{
                if listing {
                    let updates=qt.clone();
                    let cancel=token.clone();
                    return hics_fm_storage::native::observe_listing(future,move |rows|{
                        let current=cancel.clone();
                        crate::delivery(updates.queue(move |model|{ crate::require_gui_thread();
                            if !current.is_cancelled() && model.rust().busy {
                                model.set_preliminary(QString::from(&rows));
                            }
                        }));
                    }).await;
                }
                if !measured{return future.await;}
                let updates=qt.clone();
                let cancel=token.clone();
                hics_fm_storage::progress::observe(future,move |sample|{
                    let current=cancel.clone();
                    crate::delivery(updates.queue(move |mut model|{ crate::require_gui_thread();
                        if current.is_cancelled() || !model.rust().busy{return;}
                        let rate=if sample.slow{"slow".to_owned()}else{
                            let eta=sample.remaining.map(|t|format!("{:02}:{:02}:{:02}",t/3600,t/60%60,t%60)).unwrap_or_default();
                            format!("{}|{eta}",sample.rate)
                        };
                        model.as_mut().set_transfer_rate(QString::from(&rate));
                    }));
                }).await
            };

            let work = tokio::time::timeout(limit,hics_fm_storage::protocol::diagnosed(metric.observe(observed)));
            let (result,cause) = match admission {
                Err(_) => {
                    drop(work);
                    (Err("storageJournal"),None)
                },
                Ok(attempt) => {
                    use hics_fm_ops::StorageOutcome;
                    let outcome=hics_fm_storage::metrics::until_leave(&token,work).await;
                    let status=match &outcome {
                        None => StorageOutcome::Cancelled,
                        Some(Err(_)) => StorageOutcome::TimedOut,
                        Some(Ok((Err(_),_))) => StorageOutcome::Unconfirmed,
                        Some(Ok((Ok(_),_))) => StorageOutcome::Confirmed,
                    };
                    let recorded = match attempt {
                        Some(intent) => intent.finish(status).await.is_ok(),
                        None => true,
                    };
                    let Some(outcome)=outcome else {return;};
                    if recorded {
                        outcome.map(|(result,cause)|(result.map_err(StorageError::code),cause)).unwrap_or((Err(if writing && !download{"unconfirmed"}else{"timeout"}),None))
                    } else {
                        (Err("unconfirmed"),None)
                    }
                },
            };
            crate::delivery(qt.queue(move |mut model|{ crate::require_gui_thread();
                if token.is_cancelled(){return;}
                model.as_mut().set_preliminary(QString::default());
                model.as_mut().set_transfer_rate(QString::default());
                if let Some(hics_fm_vfs::VfsError::Protocol{scheme,reason})=cause {
                    model.as_mut().set_protocol_reason(QString::from(&format!("{scheme} {reason}")));
                }
                if let Ok(value)=&result
                    && let Some(path)=value.get("bridgePath").and_then(|v| v.as_str()){
                        model.as_mut().set_bridge_path(QString::from(path));
                        if let Some(remote)=browser.as_ref().filter(|_| !path.is_empty()){
                            let end=remote.export_ended();
                            let path=path.to_owned();
                            let thread=model.qt_thread();
                            runtime.spawn(async move{
                                end.await;
                                crate::delivery(thread.queue(move |mut model|{ crate::require_gui_thread();
                                    if model.rust().bridge_path.to_string()==path {
                                        model.as_mut().set_bridge_path(QString::default());
                                    }
                                }));
                            });
                        }
                    }
                if let Some(expiry)=browser.as_ref().and_then(|b|b.camera_expiry()){
                    let current=token.clone();
                    let thread=model.qt_thread();
                    runtime.spawn(async move{
                        tokio::select! {
                            _=current.cancelled()=>{},
                            changed=expiry=>if changed{
                                crate::delivery(thread.queue(move |mut model|{ crate::require_gui_thread();
                                    if !current.is_cancelled() && !model.rust().busy {
                                        model.as_mut().leave();
                                        model.set_failure(QString::from("cameraChanged"));
                                    }
                                }));
                            }
                        }
                    });
                }
                if browser.is_some() {
                    model.as_mut().rust_mut().gvfs_current=None;
                    model.as_mut().rust_mut().gvfs_page=None;
                }
                if editing && let Some(copy)=working {
                    model.as_mut().set_work_path(QString::from(copy.path()));
                    model.as_mut().rust_mut().working=Some(copy);
                    model.as_mut().set_work_status(QString::from("clean"));
                }
                if sending {
                    let status=match &result {
                        Ok(_)=>"sent",
                        Err("changed")=>"conflict",
                        Err("unconfirmed")=>"uncertain",
                        Err(_)=>"dirty",
                    };
                    model.as_mut().set_work_status(QString::from(status));
                }
                model.as_mut().rust_mut().browser=browser;
                match result{
                    Ok(value)=>{
                        if let Some(warning)=value.get("warning").and_then(|v| v.as_str()){model.as_mut().set_failure(QString::from(warning));}
                        if let Some(hash)=value.get("fingerprint").and_then(|v| v.as_str()){model.as_mut().set_failure(QString::from(&format!("certificate:{hash}")));}
                        if let Some(notice)=value.get("notice").and_then(|v| v.as_str()){model.as_mut().set_notice(QString::from(notice));}
                        if value.get("preview").is_some(){model.as_mut().set_preview(QString::from(&value.to_string()));}
                        if value.get("items").is_some(){model.as_mut().set_remote(QString::from(&value.to_string()));}
                    }
                    Err(code)=>{
                        model.as_mut().set_notice(QString::default());
                        if matches!(code,"connection"|"timeout"|"offline"|"refused") &&
                            retry.is_some() && model.rust().browser.is_some() {
                            model.as_mut().rust_mut().pending=retry;
                            model.as_mut().set_waiting(true);
                        }
                        model.as_mut().set_failure(QString::from(code));
                    },
                }
                model.as_mut().set_busy(false);
                if editing && model.rust().working.is_some() {
                    model.work_action(QString::from("reopen"));
                }
            }));
        });
    }
    fn inspect_holders(
        mut self: Pin<&mut Self>,
        target: serde_json::Value,
        token: CancellationToken,
    ) {
        let Some(runtime) = crate::runtime_handle() else { return };
        self.as_mut().set_holder_state(QString::from("checking"));
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let (names, limited) = hics_fm_storage::holders::inspect(target, token.clone()).await;
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if token.is_cancelled() || model.rust().failure.to_string() != "busy" {
                    return;
                }
                model.as_mut().set_holders(QString::from(&names));
                model.set_holder_state(QString::from(if limited { "limited" } else { "done" }));
            }));
        });
    }
    fn request(mut self: Pin<&mut Self>, action: QString, input: QString) {
        if action.to_string() == "sendCamera" {
            self.remote_task(Task::SendCamera(input.to_string()));
            return;
        }
        if action.to_string() == "camera" {
            self.remote_task(Task::Camera(input.to_string()));
            return;
        }
        if self.rust().busy || self.rust().waiting {
            return;
        }
        let Some(runtime) = crate::runtime_handle() else { return };
        self.as_mut().set_nfs_plan(QString::default());
        self.as_mut().set_notice(QString::default());
        let action = action.to_string();
        let input = input.to_string();
        let remote = matches!(action.as_str(), "connect" | "gvfsOpen")
            || (action == "open"
                && serde_json::from_str::<serde_json::Value>(&input).is_ok_and(|r| {
                    r.get("network").and_then(|v| v.as_bool()) == Some(true)
                        || r.get("mtp").and_then(|v| v.as_bool()) == Some(true)
                        || r.get("fuse").and_then(|v| v.as_bool()) == Some(true)
                }));
        let (runtime, slots) = if remote {
            (crate::network_runtime::handle().unwrap_or(runtime), &SLOTS)
        } else if action == "list" {
            (runtime, &DISCOVERY)
        } else {
            (runtime, &DEVICES)
        };
        let token = CancellationToken::new();
        self.rust().token.cancel();
        self.as_mut().rust_mut().token = token.clone();
        self.as_mut().set_holders(QString::default());
        self.as_mut().set_holder_state(QString::default());
        self.as_mut().set_transfer_rate(QString::default());
        self.as_mut().set_protocol_reason(QString::default());
        self.as_mut().set_failure(QString::default());
        if action == "list" {
            #[cfg(feature = "gvfs")]
            gvfs::start(self.as_mut());
            self.as_mut().set_devices(QString::default());
        }
        let qt = self.qt_thread();
        self.as_mut().set_busy(true);
        self.spawn_storage(&runtime, token.clone(), async move {
            #[cfg(test)]
            crate::worker::progress_fault().await;
            let cancel = hics_fm_storage::Cancellable::new();
            let work = cancel.clone();
            let (tx,mut rx)=tokio::sync::mpsc::channel::<hics_fm_storage::mount_prompt::Challenge>(1);
            let operation=async {
                #[cfg(feature="gvfs")]
                if action=="gvfsOpen" {return gvfs::open(&input).await}
                let interactive=(action=="connect").then_some(tx);
                hics_fm_storage::request_interactive(&action,&input,work,slots,interactive).await
            };
            let diagnosed=hics_fm_storage::protocol::diagnosed(operation);
            tokio::pin!(diagnosed);
            let mut channel_open=true;
            let (result,cause)=loop {
                tokio::select! {
                    biased;
                    _=token.cancelled()=>{hics_fm_storage::cancel(&cancel);return;},
                    result=&mut diagnosed=>break result,
                    challenge=rx.recv(),if channel_open=>{
                        let Some(challenge)=challenge else{channel_open=false;continue};
                        let current=token.clone();
                        if qt.queue(move|mut model|{ crate::require_gui_thread();
                            if current.is_cancelled()||!model.rust().busy{return}
                            let flags=i32::from(challenge.username) | (i32::from(challenge.password)<<1) | (i32::from(challenge.domain)<<2);
                            model.as_mut().rust_mut().mount_reply=Some(challenge.reply);
                            model.set_mount_prompt(flags);
                        }).is_err(){hics_fm_storage::cancel(&cancel);return}
                    }
                }
            };
            crate::delivery(qt.queue(move |mut model| { crate::require_gui_thread();
                if token.is_cancelled() {
                    return;
                }
                model.as_mut().rust_mut().mount_reply=None;
                model.as_mut().set_mount_prompt(0);
                match result {
                    Ok(mut value) => {
                        if let Some(routes) = value.get("routes") {
                            model.as_mut().set_routes(QString::from(&routes.to_string()));
                        }
                        if let Some(places) = value.get("places") {
                            model.as_mut().set_places(QString::from(&places.to_string()));
                        }
                        if let Some(folder) = value.get_mut("gvfsListing") {
                            let key=folder.get("id").and_then(|v| v.as_str());
                            let rows=model.rust().gvfs_rows.to_string();
                            let present=serde_json::from_str::<Vec<serde_json::Value>>(&rows)
                                .is_ok_and(|rows|rows.iter().any(|r|r.get("id").and_then(|v| v.as_str())==key));
                            if !present {
                                model.as_mut().set_failure(QString::from("backendUnavailable"));
                                model.set_busy(false);
                                return;
                            }
                            model.as_mut().rust_mut().gvfs_current=key.map(str::to_owned);
                            let display = QString::from(&folder.to_string());
                            model.as_mut().rust_mut().gvfs_page=Some(folder.take());
                            model.as_mut().rust_mut().browser = None;
                            model.as_mut().set_preview(QString::default());
                            model.as_mut().set_remote(display);
                        }
                        if let Some(offline) = value.get("offline") {
                            model.as_mut().rust_mut().gvfs_current=None;
                            model.as_mut().rust_mut().gvfs_page=None;
                            model.as_mut().rust_mut().browser = None;
                            model.as_mut().set_preview(QString::default());
                            model.as_mut().set_remote(QString::from(&offline.to_string()));
                        }
                        if let Some(plan) = value.get("nfs") {
                            model.as_mut().set_nfs_plan(QString::from(&plan.to_string()));
                        }
                        if let Some(target) = value.get_mut("holderTarget") {
                            model.as_mut().inspect_holders(target.take(), token.clone());
                        }
                        // Local device discovery is independent of the remote session.
                        // Preserve mounted shares when the system bus is unavailable.
                        let drives_missing = value.get("rows").is_some()
                            && value.get("failure").and_then(|v| v.as_str()) == Some("unavailable");
                        if let Some(code) = value.get("failure").and_then(|v| v.as_str()).filter(|_| !drives_missing) {
                            model.as_mut().set_failure(QString::from(code));
                        }
                        if let Some(rows) = value.get("rows") {
                            model.as_mut().set_drive_unavailable(drives_missing);
                            model.as_mut().set_devices(QString::from(&rows.to_string()));
                        }
                        model.as_mut().set_busy(false);
                        if let Some(uri) = value.get("open").and_then(|v| v.as_str()) {
                            model.mounted(QString::from(uri));
                        }
                    },
                    Err(error) => {
                        let code = error.code();
                        if let Some(hics_fm_vfs::VfsError::Protocol{scheme,reason})=cause {
                            model.as_mut().set_protocol_reason(QString::from(&format!("{scheme} {reason}")));
                        }
                        model.as_mut().set_failure(QString::from(code));
                        model.set_busy(false);
                    },
                }
            }));
        });
    }
}
