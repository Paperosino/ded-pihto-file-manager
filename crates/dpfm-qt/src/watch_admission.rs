//! Pure admission decisions shared with the bounded Loom models.
use std::time::{Duration, Instant};

/// The kernel batches incoming records. Also limit *applied* model changes:
/// a slow scan may finish with another complete burst already queued.
#[derive(Default)]
pub(crate) struct WatchGate {
    pub(crate) pending: bool,
    registration: Option<Instant>,
    admitted: Option<Instant>,
    covered: Option<Instant>,
    after: Option<Instant>,
    pub(super) scheduled: bool,
}
#[derive(Debug, PartialEq)]
pub(super) enum Admission {
    Start,
    Schedule(Instant),
    Waiting,
}
impl WatchGate {
    // Only the registration barrier can be satisfied by an overlapping read.
    // Real events always keep their own pending bit.
    pub(crate) fn registered(&mut self, at: Instant) {
        self.registration = Some(at).filter(|time| self.covered.is_none_or(|start| start <= *time));
    }
    pub(crate) fn needs_read(&self) -> bool {
        self.pending || self.registration.is_some()
    }
    pub(crate) fn applied(&mut self, now: Instant) {
        self.covered = self.admitted;
        if let Some(at) = self.registration {
            self.registered(at);
        }
        self.after = Some(now + Duration::from_millis(200));
    }
    pub(super) fn admit(&mut self, now: Instant, explicit: bool) -> Admission {
        if !explicit {
            if !self.needs_read() || self.scheduled {
                return Admission::Waiting;
            }
            if let Some(at) = self.after.filter(|at| *at > now) {
                self.scheduled = true;
                return Admission::Schedule(at);
            }
        }
        self.admitted = Some(now);
        self.registration = None;
        self.pending = false;
        Admission::Start
    }
}

/// A stopped or superseded subscription must never mutate the current listing.
pub(super) fn current(cancelled: bool, generation: u64, serial: u64) -> bool {
    !cancelled && generation == serial
}

/// Each worker has a single delivery slot. A discarded callback is not
/// an acknowledgement and must terminate the subscription.
pub(super) fn may_advance<E>(ack: Result<(), E>, terminal: bool) -> bool {
    ack.is_ok() && !terminal
}
