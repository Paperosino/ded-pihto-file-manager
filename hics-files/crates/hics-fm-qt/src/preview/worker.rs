//! Worker for preview.
use super::*;

pub(super) struct ChildGuard {
    pub(super) child: Child,
    pub(super) reaped: bool,
}
impl Drop for ChildGuard {
    fn drop(&mut self) {
        if !self.reaped {
            hics_fm_backend_local::linux::stop_child_group(&self.child);
            if let Err(error) = self.child.kill() {
                tracing::warn!(target: "hics_files", reason = ?error.kind(), "Preview child kill failed");
            }
            if let Err(error) = self.child.wait() {
                tracing::warn!(target: "hics_files", reason = ?error.kind(), "Preview child wait failed");
            }
        }
    }
}
#[cfg(test)]
pub(super) fn run_helper(
    file: &File,
    helper: &Path,
    cancellation: &CancellationToken,
    deadline: Instant,
) -> Result<Vec<u8>, &'static str> {
    run_helper_observed(file, helper, cancellation, deadline, false, &[], |_| {})
}
// Called on a blocking worker. A slow decoder must not hold subsequent
// requests past their own deadlines, even if its process stops responding.
pub(super) fn acquire_slot<'a>(
    gate: &'a std::sync::Mutex<()>,
    cancellation: &CancellationToken,
    deadline: Instant,
) -> Result<std::sync::MutexGuard<'a, ()>, &'static str> {
    loop {
        if cancellation.is_cancelled() {
            return Err("cancelled");
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("timeout");
        }
        match gate.try_lock() {
            Ok(slot) => return Ok(slot),
            Err(std::sync::TryLockError::Poisoned(err)) => return Ok(err.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) => {
                let ms = u16::try_from(remaining.as_millis().clamp(1, 10)).unwrap_or(10);
                if let Err(e) = hics_fm_backend_local::linux::wait_readable(None, ms)
                    && e.kind() != io::ErrorKind::Interrupted
                {
                    return Err("helper_failed");
                }
            },
        }
    }
}

pub(super) fn run_helper_observed(
    file: &File,
    helper: &Path,
    cancellation: &CancellationToken,
    deadline: Instant,
    sandbox: bool,
    arguments: &[&str],
    spawned: impl FnOnce(u32),
) -> Result<Vec<u8>, &'static str> {
    if cancellation.is_cancelled() {
        return Err("cancelled");
    }
    use std::os::unix::fs::FileExt;
    static MEDIA: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let mut sig = [0; 12];
    let n = file.read_at(&mut sig, 0).map_err(|_| "read_failed")?;
    let data = sig.get(..n).ok_or("read_failed")?;
    // A MIME frame starts with the display basename. A name such as
    // "ID3" is not a request for the media decoder or its serial lock.
    let sniff = arguments == ["--mime"];
    let heavy = !sniff
        // Tag extraction uses the bounded Rust parser, never the media decoder.
        && arguments != ["--rename-facts"]
        && helper.file_name().is_some_and(|x| x == "hics-fm-preview")
        && (arguments.first() == Some(&"--video-position") || data.get(4..8) == Some(b"ftyp")
            || (data.starts_with(b"RIFF") && matches!(data.get(8..12), Some(b"AVI " | b"WAVE")))
            || matches!(data, [255, 224..=251, ..])
            || [
                b"%PDF-".as_slice(),
                b"II*\0",
                b"MM\0*",
                b"ID3",
                b"fLaC",
                b"OggS",
                b"\x1aE\xdf\xa3",
            ]
            .iter()
            .any(|magic| data.starts_with(magic)));
    // Cargo keeps siblings from previous feature sets in the profile directory.
    // A minimal build must never execute a stale full-build decoder.
    if heavy && !cfg!(feature = "media-preview") {
        return Err("unsupported");
    }
    let media = helper.with_file_name("hics-fm-media");
    let _slot = if heavy { Some(acquire_slot(&MEDIA, cancellation, deadline)?) } else { None };
    if cancellation.is_cancelled() {
        return Err("cancelled");
    }
    if Instant::now() >= deadline {
        return Err("timeout");
    }
    let helper = if heavy { media.as_path() } else { helper };
    let result_file = transport::create()?;
    let input = file.try_clone().map_err(|_| "read_failed")?;
    let mut command = if sandbox {
        let mut command = Command::new("/usr/bin/bwrap");
        command.args([
            "--unshare-all",
            "--die-with-parent",
            "--new-session",
            "--ro-bind",
            "/usr",
            "/usr",
            "--ro-bind-try",
            "/lib",
            "/lib",
            "--ro-bind-try",
            "/lib64",
            "/lib64",
            "--ro-bind-try",
            "/etc/ld.so.cache",
            "/etc/ld.so.cache",
            "--proc",
            "/proc",
            "--dev",
            "/dev",
            "--tmpfs",
            "/tmp",
            "--dir",
            "/app",
            "--ro-bind",
        ]);
        command.arg(helper).arg("/app/hics-fm-preview");
        command.args([
            "--chdir",
            "/tmp",
            "--clearenv",
            "--setenv",
            "HICS_FM_PREVIEW_BWRAP",
            "1",
            "--",
            "/app/hics-fm-preview",
        ]);
        command
    } else {
        Command::new(helper)
    };
    let child = command
        .args(arguments)
        .env_clear()
        .stdin(Stdio::from(input))
        .stdout(Stdio::from(result_file.try_clone().map_err(|_| "helper_failed")?))
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .map_err(|_| "helper_unavailable")?;
    let mut guard = ChildGuard { child, reaped: false };
    spawned(guard.child.id());
    let mut diagnostics = guard.child.stderr.take().ok_or("helper_failed")?;
    hics_fm_backend_local::linux::nonblocking(&diagnostics).map_err(|_| "helper_failed")?;
    let mut drained = 0;
    let mut buffer = [0_u8; 16 * 1024];
    let mut eof = false;
    loop {
        if cancellation.is_cancelled() {
            return Err("cancelled");
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("timeout");
        }
        loop {
            match diagnostics.read(&mut buffer) {
                Ok(0) => {
                    eof = true;
                    break;
                },
                Ok(count) => {
                    drained += count;
                    if drained > 65536 {
                        return Err("helper_failed");
                    }
                },
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => return Err("helper_failed"),
            }
            if cancellation.is_cancelled() {
                return Err("cancelled");
            }
            if Instant::now() >= deadline {
                return Err("timeout");
            }
        }
        if eof && let Some(status) = guard.child.try_wait().map_err(|_| "helper_failed")? {
            guard.reaped = true;
            let output = transport::collect(
                result_file,
                if sniff {
                    324
                } else if arguments.first().is_some_and(|arg| arg.starts_with("--thumbnail")) {
                    MAX_THUMB_OUTPUT
                } else {
                    MAX_OUTPUT
                },
            )?;
            let declared_error = output.starts_with(b"E:")
                || isolation_header(&output).is_ok_and(|(_, payload)| payload.starts_with(b"E:"));
            if status.success() || declared_error {
                return Ok(output);
            }
            return Err("helper_failed");
        }
        // Keep the child unreaped until its diagnostics reaches EOF; its PID cannot be reused
        // while the group still needs timeout/cancellation cleanup.
        let timeout = u16::try_from(remaining.as_millis().min(if eof && sniff { 1 } else { 50 }))
            .unwrap_or(50)
            .max(1);
        if let Err(e) =
            hics_fm_backend_local::linux::wait_readable((!eof).then_some(&diagnostics), timeout)
            && e.kind() != io::ErrorKind::Interrupted
        {
            return Err("helper_failed");
        }
    }
}

#[cfg(all(test, not(feature = "media-preview")))]
#[test]
fn minimal_profile_rejects_stale_media_helper() -> Result<(), Box<dyn std::error::Error>> {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir()?;
    let helper = dir.path().join("hics-fm-preview");
    let stale = dir.path().join("hics-fm-media");
    std::fs::write(&stale, b"#!/bin/sh\nexit 1\n")?;
    std::fs::set_permissions(&stale, std::fs::Permissions::from_mode(0o700))?;
    let source = dir.path().join("fixture.pdf");
    std::fs::write(&source, b"%PDF-1.7")?;
    let mut started = false;
    let result = run_helper_observed(
        &File::open(source)?,
        &helper,
        &CancellationToken::new(),
        Instant::now() + Duration::from_secs(5),
        false,
        &[],
        |_| started = true,
    );
    assert!(!started, "minimal application launched the stale decoder");
    assert_eq!(result, Err("unsupported"));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancelled_media_wait_does_not_need_decoder_release() -> Result<(), &'static str> {
        let gate = std::sync::Mutex::new(());
        let held = crate::worker::lock(&gate);
        let token = CancellationToken::new();
        token.cancel();
        assert!(
            matches!(
                acquire_slot(&gate, &token, Instant::now() + Duration::from_secs(1)),
                Err("cancelled")
            ),
            "cancelled decoder admitted"
        );
        let next = CancellationToken::new();
        assert!(
            matches!(acquire_slot(&gate, &next, Instant::now()), Err("timeout")),
            "expired decoder admitted"
        );
        drop(held);
        drop(acquire_slot(&gate, &next, Instant::now() + Duration::from_secs(1))?);
        Ok(())
    }
}
