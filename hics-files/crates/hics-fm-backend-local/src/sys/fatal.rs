//! Minimal native crash marker. No heap, formatting, Qt or Rust locks in the handler.
use std::fs::File;
use std::os::fd::IntoRawFd;
use std::sync::atomic::{AtomicI32, Ordering};

static DIR: AtomicI32 = AtomicI32::new(-1);
const SIGNALS: &[i32] = &[libc::SIGABRT, libc::SIGBUS, libc::SIGFPE, libc::SIGILL, libc::SIGSEGV];

/// Pin the application's private crash directory and register fatal handlers once.
/// Called by the standalone app after credential and directory validation.
pub fn install_native_report(dir: File) {
    // Keep this CLOEXEC descriptor pinned until process exit, including during shutdown.
    if DIR
        .compare_exchange(
            -1,
            std::os::fd::AsRawFd::as_raw_fd(&dir),
            Ordering::Release,
            Ordering::Relaxed,
        )
        .is_err()
    {
        return;
    }
    let _pinned = dir.into_raw_fd();
    // SAFETY: Linux sigaction(2) takes a fully initialized mask and C ABI handler.
    // Rust panic hooks cannot observe native aborts. SA_RESETHAND preserves signal death.
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        libc::sigemptyset(&mut action.sa_mask);
        action.sa_flags = libc::SA_RESETHAND | libc::SA_ONSTACK;
        action.sa_sigaction = record as *const () as usize;
        for &signal in SIGNALS {
            if libc::sigaction(signal, &action, std::ptr::null_mut()) != 0 {
                return;
            }
        }
    }
}

extern "C" fn record(signal: i32) {
    macro_rules! marker {
        ($name:literal) => {
            concat!(
                "{\"schema\":1,\"version\":\"",
                env!("CARGO_PKG_VERSION"),
                "\",\"signal\":\"",
                $name,
                "\"}\n"
            )
            .as_bytes()
        };
    }
    let bytes = match signal {
        libc::SIGABRT => marker!("SIGABRT"),
        libc::SIGBUS => marker!("SIGBUS"),
        libc::SIGFPE => marker!("SIGFPE"),
        libc::SIGILL => marker!("SIGILL"),
        _ => marker!("SIGSEGV"),
    };
    let dir = DIR.load(Ordering::Acquire);
    // SAFETY: signal-safety(7), openat(2), renameat(2). Only async-signal-safe
    // calls with static buffers and the process-lifetime descriptor. std::fs
    // may allocate. A short write never replaces an earlier complete report.
    unsafe {
        let mut tmp = *b".native-0000000000\0";
        let mut pid = libc::getpid();
        for digit in tmp.iter_mut().skip(8).take(10).rev() {
            let [units, ..] = (pid % 10).to_le_bytes();
            *digit += units;
            pid /= 10;
        }
        let name = tmp.as_ptr().cast();
        let fd = libc::openat(
            dir,
            name,
            libc::O_CREAT | libc::O_EXCL | libc::O_CLOEXEC | libc::O_WRONLY | libc::O_NOFOLLOW,
            0o600_u32,
        );
        if fd >= 0 {
            let count = libc::write(fd, bytes.as_ptr().cast(), bytes.len());
            if usize::try_from(count) == Ok(bytes.len())
                && libc::fsync(fd) == 0
                && libc::renameat(dir, name, dir, c"last-native.json".as_ptr()) == 0
            {
                libc::fsync(dir);
            } else {
                libc::unlinkat(dir, name, 0);
            }
            libc::close(fd);
        }
        libc::raise(signal);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::{fs::MetadataExt, process::ExitStatusExt};

    #[test]
    fn native_failure_retains_signal_and_private_report() -> Result<(), Box<dyn std::error::Error>>
    {
        const KEY: &str = "HICS_FM_FATAL_TEST_CHILD";
        if let Ok(value) = std::env::var(KEY) {
            let signal: i32 = value.parse()?;
            assert!(SIGNALS.contains(&signal), "only test known fatal signals");
            rustix::process::set_dumpable_behavior(rustix::process::DumpableBehavior::NotDumpable)?;
            install_native_report(File::open(
                std::env::var_os("HICS_FM_FATAL_DIR").ok_or("missing child directory")?,
            )?);
            // SAFETY: raise(3) addresses the current test child only. A panic
            // would exercise the wrong crash path.
            unsafe {
                libc::raise(signal);
            }
            return Err("fatal signal returned".into());
        }
        let root = tempfile::tempdir()?;
        let file = root.path().join("last-native.json");
        for (signal, name) in
            SIGNALS.iter().zip(["SIGABRT", "SIGBUS", "SIGFPE", "SIGILL", "SIGSEGV"])
        {
            let result = std::process::Command::new(std::env::current_exe()?)
                .args([
                    "--exact",
                    "sys::fatal::tests::native_failure_retains_signal_and_private_report",
                ])
                .env(KEY, signal.to_string())
                .env("HICS_FM_FATAL_DIR", root.path())
                .output()?;
            assert_eq!(result.status.signal(), Some(*signal));
            assert_eq!(file.metadata()?.mode() & 0o777, 0o600);
            let record = std::fs::read_to_string(&file)?;
            let expected = format!(
                r#"{{"schema":1,"version":"{}","signal":"{name}"}}"#,
                env!("CARGO_PKG_VERSION")
            );
            assert_eq!(record.trim_end(), expected, "native marker schema");
        }
        Ok(())
    }
}
