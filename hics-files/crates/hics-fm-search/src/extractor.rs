//! Document parsers may spend seconds inside a single library call.
//! The GUI executable dispatches a short-lived child before Qt or Tokio startup.
use std::{
    io::{Read, Seek, Write},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

static ISOLATE: AtomicBool = AtomicBool::new(false);
const FLAG: &str = "--hics-document-text";
const LIMIT: Duration = Duration::from_secs(2);

/// Invoke once in each search-capable executable, before creating the runtime.
/// Returns the helper exit status only when invoked as a document child.
pub fn document_process() -> Option<bool> {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_none_or(|arg| arg != FLAG) {
        ISOLATE.store(true, Ordering::Release);
        return None;
    }
    if super::limit_index_heap().is_err() {
        return Some(false);
    }
    let Some(ext) = args.next() else { return Some(false) };
    let Some(ext) = ext.to_str() else { return Some(false) };
    let mut input = Vec::new();
    if args.next().is_some()
        || std::io::stdin().take(super::content::INPUT + 1).read_to_end(&mut input).is_err()
        || input.len() as u64 > super::content::INPUT
    {
        return Some(false);
    }
    let start = Instant::now();
    let text = super::documents::extract(ext, &input, &|| start.elapsed() >= LIMIT);
    Some(text.is_some_and(|v| {
        v.len() <= super::content::OUTPUT && std::io::stdout().write_all(v.as_bytes()).is_ok()
    }))
}

fn finish(
    child: &mut Child,
    deadline: Instant,
    cancel: &impl Fn() -> bool,
) -> std::io::Result<bool> {
    loop {
        if cancel() || Instant::now() >= deadline {
            break;
        }
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status.success()),
            Ok(None) => std::thread::park_timeout(
                Duration::from_millis(5).min(deadline.saturating_duration_since(Instant::now())),
            ),
            Err(_) => break,
        }
    }
    let _ = child.kill();
    child.wait()?;
    Ok(false)
}

pub(super) fn extract(
    ext: &str,
    data: &[u8],
    start: Instant,
    cancel: &impl Fn() -> bool,
) -> Option<String> {
    if !ISOLATE.load(Ordering::Acquire) {
        return super::documents::extract(ext, data, &|| cancel() || start.elapsed() >= LIMIT);
    }
    let dir = super::private_cache().ok()?;
    let mut input = tempfile::tempfile_in(&dir).ok()?;
    input.write_all(data).ok()?;
    input.rewind().ok()?;
    let mut output = tempfile::tempfile_in(dir).ok()?;
    if cancel() || start.elapsed() >= LIMIT {
        return None;
    }
    let mut child = Command::new("/proc/self/exe")
        .args([FLAG, ext])
        .env_clear()
        .stdin(Stdio::from(input))
        .stdout(Stdio::from(output.try_clone().ok()?))
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    if !finish(&mut child, start + LIMIT, cancel).ok()? {
        return None;
    }
    output.rewind().ok()?;
    let mut text = String::new();
    output.take(super::content::OUTPUT as u64 + 1).read_to_string(&mut text).ok()?;
    (text.len() <= super::content::OUTPUT).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stalled_child_is_reaped_on_timeout_and_cancellation() -> std::io::Result<()> {
        for cancelled in [false, true] {
            let mut child =
                Command::new("/usr/bin/cat").stdin(Stdio::piped()).stdout(Stdio::null()).spawn()?;
            let start = Instant::now();
            assert!(
                !finish(&mut child, start + Duration::from_millis(60), &|| cancelled)?,
                "stalled extractor reported success, cancellation={cancelled}"
            );
            assert!(
                child.try_wait()?.is_some(),
                "stalled extractor was not reaped, cancellation={cancelled}"
            );
            assert!(
                cancelled || start.elapsed() >= Duration::from_millis(60),
                "extractor timed out before 60 ms without cancellation"
            );
            assert!(
                start.elapsed() < Duration::from_secs(1),
                "extractor shutdown exceeded one second, cancellation={cancelled}"
            );
        }
        Ok(())
    }
}
