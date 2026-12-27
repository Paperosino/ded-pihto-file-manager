//! Adaptive sizing for local preflight and destination descriptor reuse.
use super::{Instant, OpContext, UPDATE_PERIOD, Uri};
/// Independent per-job windows for metadata submission and destination reuse.
/// A failed or slow group halves the next window. Byte-capped groups may shrink
/// the window, but only full groups provide evidence for growing it.
pub(super) struct Window(pub(super) usize);
impl Window {
    const MIN: usize = 16;
    const MAX: usize = 1024;
    pub(super) fn new() -> Self {
        Self(64)
    }
    pub(super) fn observe(&mut self, count: usize, elapsed: std::time::Duration, failed: bool) {
        if failed || elapsed >= UPDATE_PERIOD {
            self.0 = (self.0 / 2).max(Self::MIN);
        } else if count == self.0 {
            self.0 = (self.0 + Self::MIN).min(Self::MAX);
        }
    }
}

const GROUP_BYTES: u64 = 256 * 1024 * 1024;
pub(super) struct Group {
    window: Window,
    supported: bool,
    skip: usize,
    bytes: u64,
    count: usize,
    started: Instant,
    failures: usize,
}
impl Group {
    pub(super) fn new(supported: bool) -> Self {
        Self {
            window: Window::new(),
            supported,
            skip: 0,
            bytes: 0,
            count: 0,
            started: Instant::now(),
            failures: 0,
        }
    }

    // A declined window started no transfers. Keep its remaining files
    // on the strict path, then require a fresh directory and preflight.
    pub(super) fn decline(&mut self) {
        *self = Self { skip: 63, ..Self::new(self.supported) };
    }

    /// Return true only at the start of an eligible group. Ineligible items
    /// close the previous group without consuming any of the next budget.
    fn start(&mut self, size: Option<u64>, failures: usize, now: Instant) -> bool {
        if self.skip != 0 {
            self.skip -= 1;
            return false;
        }
        let eligible = size.filter(|&n| n <= GROUP_BYTES && self.supported);
        if self.count > 0
            && (self.count >= self.window.0
                || eligible.is_none_or(|n| self.bytes + n > GROUP_BYTES)
                || failures != self.failures)
        {
            self.window.observe(
                self.count,
                now.saturating_duration_since(self.started),
                failures != self.failures,
            );
            self.count = 0;
            self.bytes = 0;
        }
        let Some(n) = eligible else {
            return false;
        };
        if self.count == 0 {
            self.started = now;
            self.failures = failures;
        }
        self.count += 1;
        self.bytes += n;
        self.count == 1
    }
    pub(super) async fn admit(
        &mut self,
        size: Option<u64>,
        failures: usize,
        target: &Uri,
        ctx: &mut OpContext,
    ) {
        if self.start(size, failures, Instant::now()) {
            ctx.batch_directory = None;
            let file = hics_fm_backend_local::batch_directory(target.clone(), ctx.child()).await;
            if file.is_none() {
                self.decline();
            }
            ctx.batch_directory = file.map(|file| (target.clone(), file));
        } else if self.count == 0 {
            ctx.batch_directory = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decline_is_bounded_and_never_enables_excluded_jobs() {
        let now = Instant::now();
        for allowed in [true, false] {
            let mut group = Group::new(allowed);
            assert_eq!(group.start(Some(1), 0, now), allowed);
            group.decline();
            for _ in 1..64 {
                assert!(!group.start(Some(1), 0, now), "reopened inside the declined window");
                assert_eq!(group.count, 0);
            }
            assert_eq!(group.start(Some(1), 0, now), allowed);
        }
    }

    #[test]
    fn transfer_groups_respect_size_limits_and_reset_after_failure() {
        let now = Instant::now();
        let mut groups = Group::new(true);
        assert!(groups.start(Some(GROUP_BYTES), 0, now), "exactly 256 MiB should fit");
        assert!(groups.start(Some(1), 0, now), "one more byte must reopen the directory");
        assert!(!groups.start(None, 0, now), "ineligible source cannot start a group");
        assert_eq!(groups.count, 0, "ineligible source must end descriptor reuse");
        assert!(
            !groups.start(Some(u64::MAX), 0, now),
            "oversize input must bypass grouping without overflow"
        );
        for i in 0..64 {
            assert_eq!(groups.start(Some(1), 0, now), i == 0, "unexpected reopen for file {i}");
        }
        assert!(
            groups.start(Some(1), 0, now + UPDATE_PERIOD),
            "slow group must rotate at its boundary"
        );
        assert_eq!(groups.window.0, 32, "slow transfer should halve the limit");
        assert!(
            groups.start(Some(1), 1, now + UPDATE_PERIOD),
            "failed group must release the shared descriptor"
        );
        assert_eq!(groups.window.0, 16, "failed transfer should halve the limit");
        assert!(
            !Group::new(false).start(Some(1), 0, now),
            "disabled fast path must not request a descriptor"
        );
    }

    #[test]
    fn copy_window_adapts_at_the_latency_boundary_and_stays_bounded() {
        let fast = std::time::Duration::ZERO;
        let mut window = Window::new();
        window.observe(12, fast, false);
        assert_eq!(window.0, 64, "short sibling range must not increase the next batch");
        window.observe(64, fast, false);
        assert_eq!(window.0, 80, "one additive step after a full successful batch");
        window.observe(80, UPDATE_PERIOD, false);
        assert_eq!(window.0, 40, "a slow batch must halve the next limit");
        window.observe(1, fast, true);
        assert_eq!(window.0, 20, "a single failed transfer must halve the next limit");
        for _ in 0..100 {
            window.observe(1, fast, true);
        }
        assert_eq!(window.0, 16, "repeated errors must saturate at the minimum");
        for _ in 0..100 {
            window.observe(window.0, fast, false);
        }
        assert_eq!(window.0, 1024, "sustained success must respect the VFS upper bound");
    }
}
