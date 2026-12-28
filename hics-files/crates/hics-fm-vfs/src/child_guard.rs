//! Descriptor checks and cancellation for isolated filesystem workers.
use rustix::io::Errno;
use rustix::process::{Pid, PidfdFlags, Signal, pidfd_open, pidfd_send_signal};
use std::os::fd::OwnedFd;

/// The pidfd never addresses a recycled PID. Dropping a queued guard also
/// covers cancellation while the reaper thread was still inside spawn().
pub struct Kill(OwnedFd);

impl Kill {
    /// Arm before reaping the child. The caller remains responsible for waiting.
    pub fn arm(child: &std::process::Child) -> std::io::Result<Self> {
        Ok(Self(pidfd_open(Pid::from_child(child), PidfdFlags::empty())?))
    }
}

impl Drop for Kill {
    fn drop(&mut self) {
        if let Err(e) = pidfd_send_signal(&self.0, Signal::KILL) {
            if e != Errno::SRCH {
                tracing::warn!(target:"hics_files", component="child_guard", errno=e.raw_os_error(), "worker kill failed");
            }
        }
    }
}

/// Fail closed if an embedder passed a non-CLOEXEC descriptor.
pub fn clean_descriptors() -> std::io::Result<bool> {
    use std::os::fd::AsRawFd;
    let mut dir = crate::resolution::descriptor_entries()?;
    let own = dir.fd()?.as_raw_fd().to_string();
    for entry in &mut dir {
        let entry = entry?;
        let name = entry.file_name().to_bytes();
        if !matches!(name, b"." | b".." | b"0" | b"1" | b"2") && name != own.as_bytes() {
            return Ok(false);
        }
    }
    Ok(true)
}
