//! Deciding how an operation may run when the disk is short of space
//! (docs/spec/07-file-operations.md §7.1, REQ-OPS-944…955).
//!
//! The safe path — staging file, flush, atomic publish — needs room for a whole second
//! copy. On a nearly full disk that path cannot start at all, and refusing outright leaves
//! the user with no way to free space either. So the product falls back to writing straight
//! to the destination and **says so**: an unmarked, silent downgrade would hide exactly the
//! risk the user needs to weigh.
//!
//! The rule lives here, away from the filesystem, because it is a decision over numbers and
//! must be testable without a full disk.

/// How an operation will run.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum CopyMode {
    /// Staging, verification, atomic publish, journal. The only mode that cannot leave a
    /// half-written file under its final name.
    Safe,
    /// Write straight to the destination. Faster to start and needs no scratch space, but an
    /// interruption can leave a partial file that looks real.
    Direct,
    /// No measurement is available, so neither mode is admissible.
    Unavailable,
}

/// Why the mode was chosen, so the interface can explain it (REQ-OPS-948).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ModeReason {
    /// The measured need fits in what is free.
    Roomy,
    /// Not enough free space for a second copy.
    NotEnoughSpace,
    /// Free space could not be measured at all.
    SpaceUnknown,
}

/// The decision, with the numbers the message has to quote.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ModeDecision {
    /// The mode to use.
    pub mode: CopyMode,
    /// Why.
    pub reason: ModeReason,
    /// Bytes the operation is predicted to need.
    pub needed_bytes: u128,
    /// Bytes reported free, when the filesystem answered.
    pub available_bytes: Option<u128>,
}

impl ModeDecision {
    /// Whether the interface must warn before starting (REQ-OPS-948).
    #[must_use]
    pub fn requires_warning(self) -> bool {
        self.mode != CopyMode::Safe
    }

    /// The stable name used in operation reports (REQ-OPS-955).
    #[must_use]
    pub fn report_name(self) -> &'static str {
        match self.mode {
            CopyMode::Safe => "safe",
            CopyMode::Direct => "direct",
            CopyMode::Unavailable => "unavailable",
        }
    }
}

/// Reserve kept free beyond the data itself: 1 % of the volume, at least 64 MiB.
///
/// A copy that exactly fills the disk leaves no room for the filesystem's own metadata, so
/// the last few blocks would fail after the data was already written.
#[must_use]
pub fn headroom(total_bytes: u128) -> u128 {
    const MINIMUM: u128 = 64 * 1024 * 1024;
    (total_bytes / 100).max(MINIMUM)
}

/// Bytes needed to copy `logical` bytes with `allocation_unit`-sized blocks (REQ-OPS-945).
///
/// Rounded up per file, because a filesystem charges whole blocks: a thousand one-byte files
/// cost a thousand blocks, not one. A zero unit means the filesystem did not report one, so
/// the raw size is used.
#[must_use]
pub fn needed_bytes(logical: u128, allocation_unit: u64) -> u128 {
    if allocation_unit == 0 {
        return logical;
    }
    let unit = u128::from(allocation_unit);
    logical.div_ceil(unit).saturating_mul(unit)
}

/// Choose the mode for a copy whose need is `needed` and whose filesystem reported `space`
/// (REQ-OPS-944, 946, 947, 953).
///
/// An unmeasured free space is **not** treated as "probably fine": falling back to the safe
/// path without knowing there is room would fail mid-copy instead of up front, which is the
/// worse outcome for the user's data.
///
/// Account for allocation rounding and avoid overwriting a target in direct mode.
///
/// ```
/// use hics_fm_core::{BatchSpace, CopyMode, ModeDecision, ModeReason, batch_space,
///     choose_mode, direct_mode_allows, headroom, needed_bytes};
/// let total = 100 * 1024 * 1024;
/// let need = needed_bytes(4097, 4096);
/// assert_eq!(need, 8192);
/// let free = Some(need + headroom(total) + 1);
/// assert_eq!(choose_mode(need, free, total).mode, CopyMode::Safe);
/// let choice: ModeDecision = choose_mode(need, Some(4096), total);
/// assert_eq!((choice.needed_bytes, choice.available_bytes), (need, Some(4096)));
/// assert_eq!(choice.mode, CopyMode::Direct);
/// assert_eq!(choice.reason, ModeReason::NotEnoughSpace);
/// assert!(choice.requires_warning());
/// assert_eq!(choice.report_name(), "direct");
/// assert!(!direct_mode_allows(choice.mode, true));
/// assert_eq!(batch_space(0, 10, need, choice.available_bytes), BatchSpace::Stop);
/// ```
#[must_use]
pub fn choose_mode(needed: u128, available: Option<u128>, total: u128) -> ModeDecision {
    let Some(free) = available else {
        return ModeDecision {
            mode: CopyMode::Unavailable,
            reason: ModeReason::SpaceUnknown,
            needed_bytes: needed,
            available_bytes: None,
        };
    };
    let reserved = needed.saturating_add(headroom(total));
    if free >= reserved {
        ModeDecision {
            mode: CopyMode::Safe,
            reason: ModeReason::Roomy,
            needed_bytes: needed,
            available_bytes: Some(free),
        }
    } else {
        ModeDecision {
            mode: CopyMode::Direct,
            reason: ModeReason::NotEnoughSpace,
            needed_bytes: needed,
            available_bytes: Some(free),
        }
    }
}

/// Whether a direct-mode operation may touch an object that already exists (REQ-OPS-949).
///
/// Without staging there is no way back from a half-written replacement, so overwriting,
/// merging and rollback are refused in direct mode rather than confirmed: a confirmation
/// cannot make an interrupted write recoverable.
#[must_use]
pub fn direct_mode_allows(mode: CopyMode, target_exists: bool) -> bool {
    match mode {
        CopyMode::Safe => true,
        CopyMode::Direct => !target_exists,
        CopyMode::Unavailable => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u128 = 1024 * 1024;

    /// REQ-OPS-946: plenty of room means the safe path, always.
    #[test]
    fn a_roomy_disk_selects_the_safe_path() {
        let decision = choose_mode(100 * MIB, Some(10_000 * MIB), 100_000 * MIB);
        assert_eq!(decision.mode, CopyMode::Safe);
        assert_eq!(decision.reason, ModeReason::Roomy);
        assert!(
            !decision.requires_warning(),
            "roomy volume incorrectly requested a low-space warning: {decision:?}"
        );
        assert_eq!(decision.report_name(), "safe");
    }

    /// REQ-OPS-947: too little room falls back to the direct path rather than refusing.
    #[test]
    fn a_full_disk_falls_back_to_the_direct_path() {
        let decision = choose_mode(100 * MIB, Some(50 * MIB), 100_000 * MIB);
        assert_eq!(decision.mode, CopyMode::Direct);
        assert_eq!(decision.reason, ModeReason::NotEnoughSpace);
        assert!(decision.requires_warning(), "the interface must mark this mode");
        assert_eq!(decision.report_name(), "direct");
        // The message has to quote both numbers to be useful.
        assert_eq!(decision.needed_bytes, 100 * MIB);
        assert_eq!(decision.available_bytes, Some(50 * MIB));
    }

    /// The headroom is what decides a borderline case: having exactly the data bytes free is
    /// not enough, because the filesystem needs room for its own metadata.
    #[test]
    fn the_headroom_decides_a_borderline_disk() {
        let total = 1_000_000 * MIB;
        let needed = 100 * MIB;
        let reserve = headroom(total);
        // Exactly free enough for the data but not for the reserve.
        let tight = choose_mode(needed, Some(needed + reserve - 1), total);
        assert_eq!(tight.mode, CopyMode::Direct);
        // One byte more of free space and the safe path fits.
        let fits = choose_mode(needed, Some(needed + reserve), total);
        assert_eq!(fits.mode, CopyMode::Safe);
    }

    /// A small volume still keeps at least 64 MiB, so a tiny disk is never considered roomy
    /// on the strength of a one-percent reserve.
    #[test]
    fn the_headroom_has_a_floor() {
        assert_eq!(headroom(100 * MIB), 64 * MIB);
        assert_eq!(headroom(100_000 * MIB), 1_000 * MIB);
    }

    /// REQ-OPS-953: an unmeasured free space is not assumed to be roomy.
    #[test]
    fn an_unmeasured_disk_does_not_claim_safety() {
        let decision = choose_mode(10 * MIB, None, 0);
        assert_eq!(decision.mode, CopyMode::Unavailable);
        assert!(
            !direct_mode_allows(decision.mode, false),
            "unknown space must not publish a target"
        );
        assert_eq!(decision.reason, ModeReason::SpaceUnknown);
        assert_eq!(decision.available_bytes, None);
        assert!(
            decision.requires_warning(),
            "unknown capacity suppressed the direct-mode warning: {decision:?}"
        );
    }

    /// REQ-OPS-945: the need is rounded up to whole blocks, because that is what the
    /// filesystem charges.
    #[test]
    fn the_need_is_rounded_up_to_whole_blocks() {
        assert_eq!(needed_bytes(1, 4096), 4096, "a one-byte file costs a block");
        assert_eq!(needed_bytes(4096, 4096), 4096, "an exact fit is not rounded further");
        assert_eq!(needed_bytes(4097, 4096), 8192);
        assert_eq!(needed_bytes(0, 4096), 0, "an empty file costs nothing");
        // An unreported unit falls back to the raw size rather than rounding to zero.
        assert_eq!(needed_bytes(1234, 0), 1234);
    }

    /// REQ-OPS-949: direct mode never touches an existing object.
    #[test]
    fn direct_mode_refuses_to_replace_an_existing_object() {
        assert!(
            direct_mode_allows(CopyMode::Safe, true),
            "safe mode refused a requested replacement"
        );
        assert!(
            direct_mode_allows(CopyMode::Safe, false),
            "safe mode refused an unoccupied destination"
        );
        assert!(
            direct_mode_allows(CopyMode::Direct, false),
            "direct mode refused an unoccupied destination"
        );
        assert!(
            !direct_mode_allows(CopyMode::Direct, true),
            "without staging there is no way back from a half-written replacement"
        );
    }

    /// A forecast that no longer holds stops the batch before it starts another element.
    #[test]
    fn an_element_that_no_longer_fits_stops_the_batch() {
        assert_eq!(batch_space(5, 10, 8 * MIB, Some(4 * MIB)), BatchSpace::Stop);
        // The same element on a roomy disk proceeds.
        assert_eq!(batch_space(5, 10, 8 * MIB, Some(100 * MIB)), BatchSpace::Room);
    }

    /// The check is not limited to the interval: a large file is measured even in between,
    /// because that is exactly when the up-front forecast is least trustworthy.
    #[test]
    fn a_large_element_is_checked_between_intervals() {
        // Index 3 is not a multiple of 10, but the element cannot fit.
        assert_eq!(batch_space(3, 10, 50 * MIB, Some(10 * MIB)), BatchSpace::Stop);
    }

    /// An exact fit is allowed: the filesystem charges whole blocks, which `needed_bytes`
    /// already accounted for.
    #[test]
    fn an_exact_fit_is_allowed() {
        assert_eq!(batch_space(0, 10, 4 * MIB, Some(4 * MIB)), BatchSpace::Room);
    }

    /// An unmeasured disk is reported as unknown, never as room (REQ-OPS-953).
    #[test]
    fn an_unmeasured_disk_is_unknown_not_room() {
        assert_eq!(batch_space(0, 10, 1, None), BatchSpace::Unknown);
        assert_ne!(batch_space(0, 10, 1, None), BatchSpace::Room);
    }

    #[test]
    fn position_and_interval_never_override_current_free_space() {
        for (index, interval) in [(0, 0), (1, 10), (10, 10), (usize::MAX, usize::MAX)] {
            for (free, expected) in [
                (None, BatchSpace::Unknown),
                (Some(0), BatchSpace::Stop),
                (Some(1), BatchSpace::Room),
            ] {
                assert_eq!(batch_space(index, interval, 1, free), expected);
            }
        }
    }

    /// A zero interval must not panic on a modulo by zero.
    #[test]
    fn a_zero_interval_still_checks_the_element() {
        assert_eq!(batch_space(7, 0, 2 * MIB, Some(MIB)), BatchSpace::Stop);
        assert_eq!(batch_space(7, 0, MIB, Some(2 * MIB)), BatchSpace::Room);
    }
}

/// Whether the batch must stop before starting another element (REQ-OPS-952).
///
/// The initial forecast may already be stale. The caller supplies a fresh measurement
/// before each element, including small files and positions between old checkpoints.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum BatchSpace {
    /// There is room; carry on.
    Room,
    /// Stop before starting this element: it cannot fit.
    Stop,
    /// Space could not be measured; the caller decides, and must not claim safety.
    Unknown,
}

/// Decide whether one more element may start.
///
/// Position and interval remain for API compatibility. Neither can override the
/// current measurement or turn an unknown result into permission to proceed.
#[must_use]
pub fn batch_space(
    _index: usize,
    _interval: usize,
    next_needed: u128,
    available: Option<u128>,
) -> BatchSpace {
    let Some(free) = available else { return BatchSpace::Unknown };
    if next_needed > free {
        return BatchSpace::Stop;
    }
    BatchSpace::Room
}
