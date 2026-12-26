//! Monotonic observation policy, independent of any UI or timer runtime.
use std::time::{Duration, Instant};
/// Activity of the consumer of a polling subscription.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum PollState {
    /// Focused and visible: one-second checks.
    #[default]
    Active,
    /// Visible without focus: five-second checks.
    Visible,
    /// Hidden, minimized or inactive tab: thirty-second checks.
    Background,
    /// Paused until consumer access: no checks.
    Suspended,
}
/// Poll timing and idle suspension. Input touches must not postpone the next check.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct PollPolicy {
    state: PollState,
    network: bool,
    last_access: Instant,
}
impl PollPolicy {
    /// Maximum unfocused idle period before polling stops.
    pub const IDLE_LIMIT: Duration = Duration::from_secs(600);
    /// Start an active subscription at the supplied monotonic time.
    #[must_use]
    pub fn new(now: Instant) -> Self {
        Self { state: PollState::Active, last_access: now, network: false }
    }
    /// Remote mounts need a slower directory revalidation cycle.
    #[must_use]
    pub fn network(now: Instant) -> Self {
        Self { network: true, ..Self::new(now) }
    }
    /// Network mount wakeups must respect the observation floor.
    #[must_use]
    pub fn is_network(&self) -> bool {
        self.network
    }
    /// Change visibility/focus. Becoming active also counts as user access.
    pub fn set_state(&mut self, state: PollState, now: Instant) {
        self.state = state;
        if state == PollState::Active {
            self.touch(now);
        }
    }
    /// Record user access and resume a suspended consumer.
    pub fn touch(&mut self, now: Instant) {
        self.last_access = now;
        if self.state == PollState::Suspended {
            self.state = PollState::Active;
        }
    }
    /// Current effective interval, or no polling while paused/idle.
    #[must_use]
    pub fn interval(&self, now: Instant) -> Option<Duration> {
        if self.state != PollState::Active
            && now.saturating_duration_since(self.last_access) >= Self::IDLE_LIMIT
        {
            return None;
        }
        match self.state {
            PollState::Active | PollState::Visible if self.network => {
                Some(crate::mounts::ACTIVE_TTL)
            },
            PollState::Active => Some(Duration::from_secs(1)),
            PollState::Visible => Some(Duration::from_secs(5)),
            PollState::Background => Some(crate::mounts::BACKGROUND_TTL),
            PollState::Suspended => None,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn network_mount_never_uses_local_one_second_ttl() {
        let now = Instant::now();
        let mut policy = PollPolicy::network(now);
        for (state, seconds) in
            [(PollState::Active, 5), (PollState::Visible, 5), (PollState::Background, 30)]
        {
            policy.set_state(state, now);
            assert_eq!(policy.interval(now), Some(Duration::from_secs(seconds)));
        }
        policy.set_state(PollState::Suspended, now);
        assert_eq!(policy.interval(now), None);
    }
    #[test]
    fn intervals_idle_boundary_touch_and_resume_use_monotonic_time() {
        let start = Instant::now();
        let mut policy = PollPolicy::new(start);
        assert_eq!(policy.interval(start), Some(Duration::from_secs(1)));
        policy.set_state(PollState::Visible, start);
        assert_eq!(policy.interval(start), Some(Duration::from_secs(5)));
        policy.set_state(PollState::Background, start);
        assert_eq!(
            policy.interval(start + Duration::from_secs(599)),
            Some(crate::mounts::BACKGROUND_TTL)
        );
        let later = start + Duration::from_secs(600);
        assert_eq!(policy.interval(later), None);
        policy.touch(later);
        assert_eq!(policy.interval(later), Some(crate::mounts::BACKGROUND_TTL));
        policy.set_state(PollState::Suspended, later);
        assert_eq!(policy.interval(later), None);
        policy.touch(later);
        assert_eq!(policy.interval(later), Some(Duration::from_secs(1)));
        policy.set_state(PollState::Active, later);
        assert_eq!(
            policy.interval(later + Duration::from_secs(3600)),
            Some(Duration::from_secs(1))
        );
        policy.set_state(PollState::Visible, later + Duration::from_secs(3600));
        assert_eq!(policy.interval(later + Duration::from_secs(3600)), None);
        policy.set_state(PollState::Active, later + Duration::from_secs(3600));
        assert_eq!(
            policy.interval(later + Duration::from_secs(3600)),
            Some(Duration::from_secs(1))
        );
    }
}
