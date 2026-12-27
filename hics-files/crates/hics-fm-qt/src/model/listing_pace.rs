//! Avoid missing a 60 Hz render opportunity due to millisecond rounding.
//! One reusable one-shot per active listing. No periodic wakeups or spinning.
use hics_fm_backend_local::ReactorFd;
use rustix::time::{
    Itimerspec, TimerfdClockId, TimerfdFlags, TimerfdTimerFlags, timerfd_create, timerfd_settime,
};
use std::io;
use tokio::time::Instant;

#[derive(Default)]
pub(super) struct Pace(Option<ReactorFd>);

impl Pace {
    pub(super) async fn wait(&mut self, deadline: Instant) {
        if deadline <= Instant::now() {
            return;
        }
        if let Err(error) = self.arm(deadline).await {
            tracing::debug!(target:"hics_files",component="model/listing",%error,"using runtime timer");
            self.0 = None;
        }
        // Keep the lower bound even after an early wake or a denied timerfd.
        if Instant::now() < deadline {
            tokio::time::sleep_until(deadline).await;
        }
    }

    async fn arm(&mut self, deadline: Instant) -> io::Result<()> {
        let timer = match &self.0 {
            Some(timer) => timer,
            None => self.0.insert(ReactorFd::new(timerfd_create(
                TimerfdClockId::Monotonic,
                TimerfdFlags::CLOEXEC | TimerfdFlags::NONBLOCK,
            )?)?),
        };
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Ok(());
        }
        timerfd_settime(
            timer.get_ref(),
            TimerfdTimerFlags::empty(),
            &Itimerspec {
                it_interval: Default::default(),
                it_value: remaining.try_into().map_err(io::Error::other)?,
            },
        )?;
        let mut bytes = [0; 8];
        loop {
            let mut ready = timer.readable().await?;
            match ready
                .try_io(|fd| rustix::io::read(fd.get_ref(), &mut bytes).map_err(io::Error::from))
            {
                Ok(result) => return result.map(|_| ()),
                Err(_) => continue,
            }
        }
    }
}

#[tokio::test]
async fn repeated_deadlines_do_not_burst_after_stalls() -> Result<(), Box<dyn std::error::Error>> {
    use std::time::Duration;
    let mut pace = Pace::default();
    let period = Duration::from_millis(16);
    pace.wait(Instant::now() - period).await;
    assert!(pace.0.is_none(), "overdue batch allocated a timer");
    for _ in 0..3 {
        let deadline = Instant::now() + period;
        tokio::time::timeout(Duration::from_secs(2), pace.wait(deadline)).await?;
        assert!(Instant::now() >= deadline, "published a batch early");
        assert!(pace.0.is_some(), "native timer unavailable");
    }
    Ok(())
}
