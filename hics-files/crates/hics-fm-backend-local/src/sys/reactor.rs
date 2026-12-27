//! Stable ownership for reactor registrations. No mutable descriptor access.
use std::{io, os::fd::OwnedFd};
use tokio::io::{
    Interest,
    unix::{AsyncFd, AsyncFdReadyGuard},
};

/// A pollable descriptor whose identity cannot change while registered.
pub struct ReactorFd(AsyncFd<OwnedFd>);

impl ReactorFd {
    /// Register a descriptor for read readiness on the current Tokio reactor.
    ///
    /// # Errors
    /// Returns the OS registration error.
    /// # Panics
    /// Requires a live Tokio I/O reactor.
    pub fn new(fd: OwnedFd) -> io::Result<Self> {
        Self::with_interest(fd, Interest::READABLE)
    }

    fn with_interest(fd: OwnedFd, interest: Interest) -> io::Result<Self> {
        // SAFETY: OwnedFd is moved into the registration. The private field
        // exposes neither get_mut nor a way to replace or close the descriptor.
        let registered = unsafe { AsyncFd::register_with_interest(fd, interest) }?;
        Ok(Self(registered))
    }

    /// Borrow the descriptor without permitting ownership changes.
    #[must_use]
    pub fn get_ref(&self) -> &OwnedFd {
        self.0.get_ref()
    }

    /// Wait for a readable descriptor.
    /// # Errors
    /// Returns a reactor error when the readiness wait fails.
    pub async fn readable(&self) -> io::Result<AsyncFdReadyGuard<'_, OwnedFd>> {
        self.0.readable().await
    }
}

/// # Errors: returns an error when the operation fails.
/// Dedicated kernel wakeup. Reopen after notification to consume the old poll generation.
/// Caller owns the listener future, dropping it closes the fd.
pub async fn monitor_namespace(
    mut ready: Option<tokio::sync::oneshot::Sender<()>>,
) -> std::io::Result<()> {
    use hics_fm_vfs::mounts::{MountPlan, invalidate};
    use std::fs::File;
    loop {
        let file = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            tokio::task::spawn_blocking(|| File::open("/proc/self/mounts")),
        )
        .await
        .map_err(|_| std::io::Error::other("mounts timeout"))???;
        let fd = ReactorFd::with_interest(file.into(), Interest::PRIORITY | Interest::ERROR)?;
        // A failed refresh must not acknowledge readiness or wait indefinitely
        // for the next event before attempting to recover.
        MountPlan::try_load().await?;
        if let Some(tx) = ready.take() {
            let _sent = tx.send(());
        }
        let _ready = fd.0.ready(Interest::PRIORITY | Interest::ERROR).await?;
        invalidate();
    }
}
