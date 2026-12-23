//! Navigation-owned shallow observation; bounded queued callbacks, no disk work in Qt.
use super::*;
use hics_fm_vfs::{PollState, RescanReason, WatchEvent, WatchMechanism, WatchMode};
use std::time::{Duration, Instant};

/// The kernel batches incoming records. Also limit *applied* model changes:
/// a slow scan may finish with another complete burst already queued.
#[derive(Default)]
pub(super) struct WatchGate {
    pub(super) pending: bool,
    after: Option<Instant>,
    scheduled: bool,
}
#[derive(Debug, PartialEq)]
enum Admission {
    Start,
    Schedule(Instant),
    Waiting,
}
impl WatchGate {
    pub(super) fn applied(&mut self, now: Instant) {
        self.after = Some(now + Duration::from_millis(200));
    }
    fn admit(&mut self, now: Instant, explicit: bool) -> Admission {
        if !explicit {
            if !self.pending || self.scheduled {
                return Admission::Waiting;
            }
            if let Some(at) = self.after.filter(|at| *at > now) {
                self.scheduled = true;
                return Admission::Schedule(at);
            }
        }
        self.pending = false;
        Admission::Start
    }
}

impl qobject::FolderModel {
    fn watch_hint(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().watch_gate.pending = true;
        self.flush_refresh();
    }

    pub(super) fn admit_refresh(mut self: Pin<&mut Self>) -> bool {
        let explicit = self.rust().refresh_pending;
        let decision = self.as_mut().rust_mut().watch_gate.admit(Instant::now(), explicit);
        let Admission::Schedule(at) = decision else {
            return decision == Admission::Start;
        };
        let token = self.rust().watch_cancellation.clone();
        let serial = self.rust().watch_serial;
        let qt = self.qt_thread();
        let Some(runtime) = crate::runtime_handle() else { return false };
        runtime.spawn(async move {
            tokio::select! {
                biased;
                _ = token.cancelled() => return,
                _ = tokio::time::sleep_until(at.into()) => {}
            }
            let _ = qt.queue(move |mut model| {
                crate::require_gui_thread();
                if !token.is_cancelled() && model.rust().watch_serial == serial {
                    model.as_mut().rust_mut().watch_gate.scheduled = false;
                    model.flush_refresh();
                }
            });
        });
        false
    }
}

impl qobject::FolderModel {
    pub fn stop_watching(mut self: Pin<&mut Self>) {
        self.rust().watch_cancellation.cancel();
        self.as_mut().rust_mut().watch_gate = WatchGate::default();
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
        self.as_mut().rust_mut().watch_gate = WatchGate::default();
        let Some(serial) = self.rust().watch_serial.checked_add(1) else {
            self.set_watch_error(crate::model::message("watch_limit", &[]));

            return;
        };
        let Some(runtime) = crate::runtime_handle() else {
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
            let mut volume = hics_fm_vfs::mounts::VolumeWatch::subscribe(&uri).await;
            let result = LocalBackend.observe(&uri, WatchMode::DirtyOnly, context).await;
            let mut stream = match result {
                Ok(stream) => stream,
                Err(error) => {
                    let message = crate::model::message("watch_unavailable", &[&error.to_string()])
                        .to_string();
                    let _ = qt.queue(move |mut model| {
                        crate::require_gui_thread();
                        if !token.is_cancelled() && model.rust().watch_serial == serial {
                            model.as_mut().set_watch_error(QString::from(&message));
                        }
                    });
                    return;
                },
            };
            let account = token.child_token();
            let _stop = account.clone().drop_guard();
            if hics_fm_storage::cloud_mount(uri.local_bytes()) {
                use std::os::unix::ffi::OsStringExt;
                let path = std::ffi::OsString::from_vec(uri.local_bytes().to_vec());
                hics_fm_vfs::spawner::track_service(hics_fm_storage::goa::watch(
                    path.into(),
                    account,
                ));
            }
            let mechanism = stream.mechanism();
            let (mut state, mut access) = *activity.borrow_and_update();
            stream.set_poll_state(state);
            // Registration and the initial listing may race; request a post-registration read.
            let started = token.clone();
            let (ack, received) = tokio::sync::oneshot::channel();
            if qt
                .queue(move |mut model| {
                    crate::require_gui_thread();
                    if !started.is_cancelled() && model.rust().watch_serial == serial {
                        model.as_mut().set_watch_mechanism(QString::from(match mechanism {
                            WatchMechanism::Inotify => "inotify",
                            WatchMechanism::Polling => "polling",
                        }));
                        model.as_mut().set_watching(true);
                        if !started.is_cancelled() && model.rust().watch_serial == serial {
                            model.as_mut().watch_hint();
                        }
                    }
                    let _ = ack.send(());
                })
                .is_err()
            {
                return;
            }
            tokio::select! {biased;_=token.cancelled()=>return,_=received=>{}}
            loop {
                let next = tokio::select! {
                    biased;
                    _=token.cancelled()=>return,
                    changed=activity.changed()=>{
                        if changed.is_err(){return;}
                        let (new_state,new_access)=*activity.borrow_and_update();
                        if new_state!=state {stream.set_poll_state(new_state);state=new_state;}
                        if new_access!=access {stream.touch();access=new_access;}
                        continue;
                    },
                    _=async {match &mut volume{
                        Some(v)=>v.detached().await,
                        None=>std::future::pending::<()>().await,
                    }}=>Ok(Some(WatchEvent::Unmounted)),
                    event=stream.next_event()=>event,
                };
                let event = match next {
                    Ok(Some(event)) => Ok(event),
                    Ok(None) => return,
                    Err(VfsError::Cancelled) => return,
                    Err(error) => Err(error.to_string()),
                };
                // Every overflow has a mandatory follow-up rescan or terminal
                // invalidation. Consume it once, including the new mechanism.
                if matches!(event, Ok(WatchEvent::Overflow)) {
                    continue;
                }
                let current_mechanism = stream.mechanism();
                let ended = matches!(event, Ok(WatchEvent::Unmounted))
                    || event.is_err()
                    || (current_mechanism != WatchMechanism::Polling
                        && matches!(
                            &event,
                            Ok(WatchEvent::Unmounted
                                | WatchEvent::Rescan { reason: RescanReason::Invalidated })
                        ));
                let active = token.clone();
                let (ack, received) = tokio::sync::oneshot::channel();
                if qt
                    .queue(move |mut model| {
                        crate::require_gui_thread();
                        if !active.is_cancelled() && model.rust().watch_serial == serial {
                            model.as_mut().set_watch_mechanism(QString::from(
                                match current_mechanism {
                                    WatchMechanism::Inotify => "inotify",
                                    WatchMechanism::Polling => "polling",
                                },
                            ));
                            if matches!(event, Ok(WatchEvent::Unmounted)) {
                                model.as_mut().set_listing_failure(QString::from("disconnected"));
                                model.as_mut().set_volume_read_only(true);
                                model.as_mut().set_volume_free_bytes(QString::default());
                            } else {
                                model.as_mut().watch_hint();
                            }
                            if ended
                                && !active.is_cancelled()
                                && model.rust().watch_serial == serial
                            {
                                model.as_mut().set_watching(false);
                                model.as_mut().set_watch_mechanism(QString::default());
                                let message = match event {
                                    Err(detail) => crate::model::message(
                                        "watch_stopped",
                                        &[&detail.to_string()],
                                    )
                                    .to_string(),
                                    _ => crate::model::message("watch_gone", &[]).to_string(),
                                };
                                model.as_mut().set_watch_error(QString::from(&message));
                            }
                        }
                        let _ = ack.send(());
                    })
                    .is_err()
                {
                    return;
                }
                tokio::select! {biased;_=token.cancelled()=>return,_=received=>{}}
                if ended {
                    return;
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bursts_during_slow_listing_admit_one_follow_up_per_window() {
        let mut gate = WatchGate::default();
        let start = Instant::now();
        let mut count = 0;
        for window in 0..4 {
            let now = start + Duration::from_millis(200 * window);
            gate.scheduled = false;
            gate.pending = true;
            if gate.admit(now, false) == Admission::Start {
                count += 1;
            }
            gate.applied(now);
            for offset in 0..200 {
                gate.pending = true;
                let decision = gate.admit(now + Duration::from_millis(offset), false);
                if offset == 0 {
                    assert_eq!(decision, Admission::Schedule(now + Duration::from_millis(200)));
                } else {
                    assert_eq!(decision, Admission::Waiting);
                }
            }
        }
        assert_eq!(count, 4);
        let slow = start + Duration::from_secs(2);
        gate.scheduled = false;
        gate.applied(slow);
        assert_eq!(gate.admit(slow, false), Admission::Schedule(slow + Duration::from_millis(200)));
        assert_eq!(gate.admit(slow, true), Admission::Start, "F5 may bypass the observer deadline");
        gate.scheduled = false;
        assert_eq!(gate.admit(slow + Duration::from_secs(1), false), Admission::Waiting);
    }
}
