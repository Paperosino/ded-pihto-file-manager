//! Bounded descriptor-relative metadata batches. Never submit data writes here.
use super::native;
use hics_fm_vfs::{OpContext, StatSync, StatxLike};
use io_uring::{IoUring, opcode, types};
use std::{
    cell::UnsafeCell,
    ffi::CString,
    io,
    mem::MaybeUninit,
    os::fd::RawFd,
    sync::atomic::{AtomicUsize, Ordering},
};

const RING_SIZE: u32 = 64;
const SLOTS: usize = RING_SIZE as usize;
pub(crate) const WIDTH: usize = SLOTS - 1; // Reserve one cancellation SQE.
const LIMIT: usize = 256;
static IN_USE: AtomicUsize = AtomicUsize::new(0);

struct Lease(&'static AtomicUsize, usize);
impl Lease {
    fn take(counter: &'static AtomicUsize) -> Option<Self> {
        Self::reserve(counter, SLOTS)
    }
    fn reserve(counter: &'static AtomicUsize, slots: usize) -> Option<Self> {
        if !(1..=LIMIT).contains(&slots) {
            return None;
        }
        counter
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                if n <= LIMIT - slots { Some(n + slots) } else { None }
            })
            .ok()?;
        Some(Self(counter, slots))
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        self.0.fetch_sub(self.1, Ordering::AcqRel);
    }
}
struct Request {
    name: CString,
    output: UnsafeCell<MaybeUninit<libc::statx>>,
}
struct Driver {
    ring: IoUring,
    lease: Option<Lease>,
    pending: Option<Box<[Request]>>,
}
type Retired = (Box<[Request]>, Option<Lease>);
static QUARANTINE: std::sync::Mutex<Vec<Retired>> = std::sync::Mutex::new(Vec::new());

impl Drop for Driver {
    fn drop(&mut self) {
        if let Some(pending) = self.pending.take() {
            // A fatal enter error after submission does not prove that the kernel
            // has stopped touching these allocations. Quarantine at most LIMIT
            // slots for the process lifetime, including their admission budget.
            QUARANTINE
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push((pending, self.lease.take()));
        }
    }
}

#[derive(Default)]
pub(crate) struct Batch {
    driver: Option<Driver>,
    disabled: bool,
}
impl Batch {
    /// None selects the ordinary statx path, including when all slots are leased.
    pub(crate) fn observe(
        &mut self,
        fd: RawFd,
        names: &[&[u8]],
        sync: StatSync,
        mask: u32,
        ctx: &OpContext,
    ) -> Option<Vec<io::Result<StatxLike>>> {
        if self.disabled || names.is_empty() || names.len() > WIDTH || ctx.check().is_err() {
            return None;
        }
        if self.driver.is_none() {
            if std::env::var_os("HICS_FM_DISABLE_IO_URING").is_some_and(|s| s == "1") {
                self.disabled = true;
                return None;
            }
            let lease = Lease::take(&IN_USE)?;
            let Ok(ring) = IoUring::new(RING_SIZE) else {
                self.disabled = true;
                return None;
            };
            self.driver = Some(Driver { ring, lease: Some(lease), pending: None });
        }
        let driver = self.driver.as_mut()?;
        match driver.run::<WIDTH>(fd, names, sync, mask, || ctx.check().is_err()) {
            Ok(rows) => Some(rows),
            Err(_) => {
                self.disabled = true;
                self.driver = None;
                None
            },
        }
    }
}
impl Driver {
    fn run<const CAP: usize>(
        &mut self,
        fd: RawFd,
        names: &[&[u8]],
        sync: StatSync,
        mask: u32,
        cancel: impl Fn() -> bool,
    ) -> io::Result<Vec<io::Result<StatxLike>>> {
        if names.len() > CAP {
            return Err(io::Error::other("stat batch exceeds result capacity"));
        }
        let flags = libc::AT_NO_AUTOMOUNT
            | libc::AT_SYMLINK_NOFOLLOW
            | match sync {
                StatSync::Cached => libc::AT_STATX_DONT_SYNC,
                StatSync::Refresh => libc::AT_STATX_FORCE_SYNC,
                _ => libc::AT_STATX_SYNC_AS_STAT,
            };
        let slots = names
            .iter()
            .map(|name| {
                Ok(Request {
                    name: CString::new(*name)?,
                    output: UnsafeCell::new(MaybeUninit::zeroed()),
                })
            })
            .collect::<io::Result<Box<[_]>>>()?;
        let mut results = [None; CAP];
        let mut left = slots.len();
        let mut cancelling = false;
        {
            let mut queue = self.ring.submission();
            for (i, slot) in slots.iter().enumerate() {
                let entry =
                    opcode::Statx::new(types::Fd(fd), slot.name.as_ptr(), slot.output.get().cast())
                        .mask(mask)
                        .flags(flags)
                        .build()
                        .user_data(i as u64);
                // SAFETY: this ring has no SQPOLL. Before enter, the stable boxed
                // names and disjoint output cells move into pending. No output is
                // accessed before completion. Drop retains them on uncertain errors.
                unsafe { queue.push(&entry) }.map_err(io::Error::other)?;
            }
        }
        self.pending = Some(slots);
        let wait = types::Timespec::new().nsec(20_000_000);
        let args = types::SubmitArgs::new().timespec(&wait);
        while left != 0 {
            match self.ring.submitter().submit_with_args(1, &args) {
                Ok(_) => {},
                Err(e) if matches!(e.raw_os_error(), Some(libc::ETIME | libc::EINTR)) => {},
                Err(e) => return Err(e),
            }
            if !cancelling && cancel() {
                let entry = opcode::AsyncCancel2::new(types::CancelBuilder::any())
                    .build()
                    .user_data(u64::MAX);
                // SAFETY: cancellation uses no userspace pointer. The ring is
                // private to this batch and all original CQEs are drained too.
                unsafe { self.ring.submission().push(&entry) }.map_err(io::Error::other)?;
                cancelling = true;
                left += 1;
            }
            for cqe in self.ring.completion() {
                if cqe.user_data() != u64::MAX {
                    let i = usize::try_from(cqe.user_data()).map_err(io::Error::other)?;
                    if i >= names.len()
                        || results
                            .get_mut(i)
                            .is_none_or(|slot| slot.replace(cqe.result()).is_some())
                    {
                        return Err(io::Error::other("invalid stat completion"));
                    }
                }
                left -= 1;
            }
        }
        let slots = self.pending.take().ok_or_else(|| io::Error::other("missing stat batch"))?;
        if cancelling {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let mut rows = Vec::with_capacity(names.len());
        for (slot, status) in slots.iter().zip(results) {
            let rc = status.ok_or_else(|| io::Error::other("missing stat completion"))?;
            if rc == 0 {
                // SAFETY: a successful STATX CQE initializes this zeroed statx,
                // all SQEs have completed and the kernel no longer owns it.
                let value = unsafe { (*slot.output.get()).assume_init_ref() };
                rows.push(Ok(native::decode_metadata(value)));
            } else if matches!(-rc, libc::EPERM | libc::ENOSYS | libc::EOPNOTSUPP | libc::EINVAL) {
                return Err(io::Error::from_raw_os_error(-rc));
            } else {
                rows.push(Err(io::Error::from_raw_os_error(-rc)));
            }
        }
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::fd::AsRawFd};
    #[test]
    fn four_full_reservations_leave_no_room_for_another_ring() {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        assert!(Lease::reserve(&COUNT, 0).is_none(), "a zero-sized ring cannot reserve a lease");
        assert!(
            Lease::reserve(&COUNT, LIMIT + 1).is_none(),
            "requests larger than the global budget must fail"
        );
        let all = Lease::reserve(&COUNT, LIMIT);
        assert!(all.is_some(), "the complete unused budget must be available");
        assert!(Lease::take(&COUNT).is_none(), "a full reservation must block the next ring");
        drop(all);
        let mut leases = (0..4).map(|_| Lease::take(&COUNT)).collect::<Vec<_>>();
        assert_eq!(
            COUNT.load(Ordering::Acquire),
            256,
            "four reservations include cancellation slots"
        );
        assert!(Lease::take(&COUNT).is_none(), "fifth ring must use synchronous metadata");
        leases.pop();
        assert_eq!(COUNT.load(Ordering::Acquire), 192, "dropping a ring returns exactly 64 slots");
        drop(leases);
        assert_eq!(COUNT.load(Ordering::Acquire), 0, "process budget recovered at end of test");
    }

    #[test]
    fn cancel_after_submission_drains_original_and_cancel_completions() -> io::Result<()> {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let ring = match IoUring::new(RING_SIZE) {
            Ok(r) => r,
            Err(e)
                if matches!(e.raw_os_error(), Some(libc::EPERM | libc::ENOSYS | libc::EACCES)) =>
            {
                hics_fm_core::test_support::skipped(
                    "cancel_after_submission_drains_original_and_cancel_completions",
                    "io_uring setup unavailable",
                );
                return Ok(());
            },
            Err(e) => return Err(e),
        };
        let mut driver = Driver { ring, lease: Lease::take(&COUNT), pending: None };
        let temp = tempfile::tempdir()?;
        let dir = fs::File::open(temp.path())?;
        fs::write(temp.path().join("a"), b"abc")?;
        let names = vec![b"a".as_slice(); WIDTH];
        let oversized = driver.run::<1>(
            dir.as_raw_fd(),
            &names,
            StatSync::Cached,
            native::LISTING_MASK,
            || false,
        );
        assert!(oversized.is_err(), "oversized input must fail before submission");
        assert!(driver.pending.is_none(), "oversized input retained a pending batch");
        assert!(driver.ring.submission().is_empty(), "oversized input submitted an SQE");
        let result = driver.run::<WIDTH>(
            dir.as_raw_fd(),
            &names,
            StatSync::Cached,
            native::LISTING_MASK,
            || true,
        );
        assert_eq!(
            result.err().map(|e| e.kind()),
            Some(io::ErrorKind::Interrupted),
            "cancel after first enter, before CQ collection"
        );
        assert_eq!(driver.ring.completion().len(), 0, "cancel must leave the ring empty");
        assert!(driver.pending.is_none(), "all kernel-owned buffers released after cancellation");
        let rows = driver.run::<WIDTH>(
            dir.as_raw_fd(),
            &names,
            StatSync::Refresh,
            native::LAZY_MASK,
            || false,
        )?;
        assert_eq!(rows.len(), WIDTH, "second batch should not see the prior cancel CQE");
        for row in rows {
            assert_eq!(
                row?.size,
                Some(3),
                "same ring must support a fresh 3-byte file observation"
            );
        }
        drop(driver);
        assert_eq!(COUNT.load(Ordering::Acquire), 0, "no slots retained after cancellation");
        Ok(())
    }
}

#[cfg(feature = "vfs-budget")]
pub mod budget;
