//! Keep the process group pinned until both pipes have closed. EOF alone
//! does not mean the encoder exited, nor that it consumed the whole input.
use super::{CancellationToken, ChildGuard, Instant, MAX_THUMB_OUTPUT};
use std::io::{self, Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};

pub(super) fn exchange(
    mut command: Command,
    input: &[u8],
    cancel: &CancellationToken,
    deadline: Instant,
) -> Option<Vec<u8>> {
    let child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .ok()?;
    let mut guard = ChildGuard { child, reaped: false };
    let mut stdin = guard.child.stdin.take()?;
    let stdout = guard.child.stdout.take()?;
    let input = input.to_vec();
    let reader = std::thread::Builder::new()
        .spawn(move || {
            let mut bytes = Vec::new();
            stdout.take((MAX_THUMB_OUTPUT + 1) as u64).read_to_end(&mut bytes)?;
            Ok::<_, io::Error>(bytes)
        })
        .ok()?;
    let writer = match std::thread::Builder::new().spawn(move || stdin.write_all(&input)) {
        Ok(handle) => handle,
        Err(_) => {
            drop(guard);
            // No writer: discard any partial output after stopping the group.
            reader.join().ok()?.ok()?;
            return None;
        },
    };
    while !cancel.is_cancelled() && Instant::now() < deadline {
        if reader.is_finished() && writer.is_finished() {
            match guard.child.try_wait() {
                Ok(Some(status)) => {
                    guard.reaped = true;
                    let written = writer.join();
                    let read = reader.join();
                    written.ok()?.ok()?;
                    let bytes = read.ok()?.ok()?;
                    return (status.success()
                        && !bytes.is_empty()
                        && bytes.len() <= MAX_THUMB_OUTPUT
                        && !cancel.is_cancelled()
                        && Instant::now() < deadline)
                        .then_some(bytes);
                },
                Ok(None) => (),
                Err(_) => break,
            }
        }
        if let Err(error) = hics_fm_backend_local::linux::wait_readable(None, 5) {
            if error.kind() != io::ErrorKind::Interrupted {
                break;
            }
        }
    }
    drop(guard);
    // Broken pipes are expected on cancellation. Always join both workers.
    let written = writer.join();
    let read = reader.join();
    if written.is_err() || read.is_err() {
        tracing::warn!(target: "hics_files", "Thumbnail pipe worker panicked");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn early_eof_does_not_disable_deadline() {
        let mut command = Command::new("/usr/bin/python3");
        command.args([
            "-I",
            "-S",
            "-c",
            "import os, signal; os.close(1); signal.alarm(5); signal.pause()",
        ]);
        let start = Instant::now();
        let reply =
            exchange(command, &[], &CancellationToken::new(), start + Duration::from_millis(150));
        assert!(reply.is_none(), "EOF without completion must fail");
        assert!(start.elapsed() < Duration::from_secs(3), "wait outlived deadline");
    }

    #[test]
    fn successful_exit_cannot_hide_broken_input_pipe() {
        let mut command = Command::new("/usr/bin/printf");
        command.arg("fake");
        let reply = exchange(
            command,
            &vec![0; 4 * 1024 * 1024],
            &CancellationToken::new(),
            Instant::now() + Duration::from_secs(3),
        );
        assert!(reply.is_none(), "accepted output despite a failed write");
    }
}
