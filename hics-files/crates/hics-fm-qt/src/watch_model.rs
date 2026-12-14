//! Navigation-owned shallow observation; bounded queued callbacks, no disk work in Qt.
use super::*;
use hics_fm_vfs::{PollState, RescanReason, WatchEvent, WatchMechanism, WatchMode, Watcher};
impl qobject::FolderModel {
    pub fn stop_watching(mut self: Pin<&mut Self>) {
        self.rust().watch_cancellation.cancel();
        self.as_mut().rust_mut().watch_state_sender = None;
        self.as_mut().set_watch_mechanism(QString::default());
        self.as_mut().set_watching(false);
    }
    pub fn set_watch_activity(mut self: Pin<&mut Self>, state: i32) {
        let state = match state {
            0 => PollState::Active,
            1 => PollState::Visible,
            2 => PollState::Background,
            3 => PollState::Suspended,
            _ => return,
        };
        if self.rust().watch_activity == state {
            return;
        }
        self.as_mut().rust_mut().watch_activity = state;
        if let Some(sender) = &self.rust().watch_state_sender {
            sender.send_replace((state, self.rust().watch_access));
        }
    }
    pub fn touch_watcher(mut self: Pin<&mut Self>) {
        let Some(access) = self.rust().watch_access.checked_add(1) else {
            return;
        };
        self.as_mut().rust_mut().watch_access = access;
        if let Some(sender) = &self.rust().watch_state_sender {
            sender.send_replace((self.rust().watch_activity, access));
        }
    }
    pub(super) fn start_watching(mut self: Pin<&mut Self>, uri: Uri) {
        self.rust().watch_cancellation.cancel();
        let Some(serial) = self.rust().watch_serial.checked_add(1) else {
            self.set_watch_error(QString::from(
                "Исчерпан счётчик наблюдения. Обновляйте каталог вручную.",
            ));
            return;
        };
        let Some(runtime) = crate::RUNTIME.get() else {
            return;
        };
        let context = OpContext::new(DirGeneration(self.rust().generation));
        let token = context.cancellation.clone();
        self.as_mut().rust_mut().watch_serial = serial;
        self.as_mut().rust_mut().watch_cancellation = token.clone();
        self.as_mut().set_watching(false);
        self.as_mut().set_watch_mechanism(QString::default());
        let (sender, mut activity) =
            tokio::sync::watch::channel((self.rust().watch_activity, self.rust().watch_access));
        self.as_mut().rust_mut().watch_state_sender = Some(sender);
        self.as_mut().set_watch_error(QString::default());
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let result=LocalBackend.watch(&uri,WatchMode::DirtyOnly,context).await;
            let mut stream=match result {
                Ok(stream)=>stream,
                Err(error)=>{
                    let message=format!("Автообновление недоступно: {error}. Обновляйте каталог вручную (F5).");
                    let _=qt.queue(move |mut model| {
                        if !token.is_cancelled() && model.rust().watch_serial==serial {
                            model.as_mut().set_watch_error(QString::from(&message));
                        }
                    });return;
                }
            };
            let account=token.child_token();
            let _stop=account.clone().drop_guard();
            if hics_fm_storage::cloud_mount(uri.local_bytes()) {
                use std::os::unix::ffi::OsStringExt;
                let path=std::ffi::OsString::from_vec(uri.local_bytes().to_vec());
                tokio::spawn(hics_fm_storage::goa::watch(path.into(),account));
            }
            let mechanism=stream.mechanism();
            let (mut state,mut access)=*activity.borrow_and_update();
            stream.set_poll_state(state);
            if std::env::var("HICS_FM_LOG").as_deref()==Ok("debug") {
                use std::io::Write;
                let _=writeln!(std::io::stderr().lock(),"watch {serial}: {mechanism:?}");
            }
            // Registration and the initial listing may race; request a post-registration read.
            let started=token.clone();
            let (ack,received)=tokio::sync::oneshot::channel();
            if qt.queue(move |mut model| {
                if !started.is_cancelled() && model.rust().watch_serial==serial {
                    model.as_mut().set_watch_mechanism(QString::from(match mechanism {WatchMechanism::Inotify=>"inotify",WatchMechanism::Polling=>"polling"}));
                    model.as_mut().set_watching(true);
                    if !started.is_cancelled() && model.rust().watch_serial==serial {model.as_mut().refresh();}
                }
                let _=ack.send(());
            }).is_err() {return;}
            tokio::select!{biased;_=token.cancelled()=>return,_=received=>{}}
            let mut reported_mechanism=mechanism;
            loop {
                let next=tokio::select! {
                    biased;
                    _=token.cancelled()=>return,
                    changed=activity.changed()=>{
                        if changed.is_err(){return;}
                        let (new_state,new_access)=*activity.borrow_and_update();
                        if new_state!=state {stream.set_poll_state(new_state);state=new_state;}
                        if new_access!=access {stream.touch();access=new_access;}
                        continue;
                    },
                    event=stream.next_event()=>event,
                };
                let event=match next {
                    Ok(Some(event))=>Ok(event),Ok(None)=>return,Err(VfsError::Cancelled)=>return,Err(error)=>Err(error.to_string()),
                };
                let current_mechanism=stream.mechanism();
                if current_mechanism!=reported_mechanism {
                    if std::env::var("HICS_FM_LOG").as_deref()==Ok("debug") {
                        use std::io::Write;
                        let _=writeln!(std::io::stderr().lock(),"watch {serial}: {current_mechanism:?}");
                    }
                    reported_mechanism=current_mechanism;
                }
                let ended=event.is_err() || (current_mechanism!=WatchMechanism::Polling && matches!(&event,Ok(WatchEvent::Unmounted|WatchEvent::Rescan{reason:RescanReason::Invalidated})));
                let active=token.clone();let (ack,received)=tokio::sync::oneshot::channel();
                if qt.queue(move |mut model| {
                    if !active.is_cancelled() && model.rust().watch_serial==serial {
                        model.as_mut().set_watch_mechanism(QString::from(match current_mechanism {WatchMechanism::Inotify=>"inotify",WatchMechanism::Polling=>"polling"}));
                        model.as_mut().refresh();
                        if ended && !active.is_cancelled() && model.rust().watch_serial==serial {
                            model.as_mut().set_watching(false);
                            model.as_mut().set_watch_mechanism(QString::default());
                            let message=match event {
                                Err(detail)=>format!("Автообновление остановлено: {detail}. Откройте каталог заново."),
                                _=>"Наблюдаемый каталог перемещён, удалён или отключён. Откройте его заново.".into(),
                            };
                            model.as_mut().set_watch_error(QString::from(&message));
                        }
                    }
                    let _=ack.send(());
                }).is_err(){return;}
                tokio::select!{biased;_=token.cancelled()=>return,_=received=>{}}
                if ended{return;}
            }
        });
    }
}
