//! Keep the process group pinned until both pipes have closed. EOF alone
//! does not mean the encoder exited, nor that it consumed the whole input.
use super::{CancellationToken, ChildGuard, Instant, MAX_THUMB_OUTPUT};
use std::io::{self, Read, Seek, Write};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};

pub(super) fn exchange(
    mut command: Command,
    input: &[u8],
    cancel: &CancellationToken,
    deadline: Instant,
    seekable: bool,
) -> Option<Vec<u8>> {
    let mut file = if seekable { Some(tempfile::tempfile().ok()?) } else { None };
    let output = match &file {
        Some(file) => Stdio::from(file.try_clone().ok()?),
        None => Stdio::piped(),
    };
    let child = command
        .stdin(Stdio::piped())
        .stdout(output)
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .ok()?;
    let mut guard = ChildGuard { child, reaped: false };
    let mut stdin = guard.child.stdin.take()?;
    let stdout = guard.child.stdout.take();
    let input = input.to_vec();
    let reader = match stdout {
        Some(stdout) => Some(std::thread::Builder::new().spawn(move || read_output(stdout)).ok()?),
        None => None,
    };
    let writer = match std::thread::Builder::new().spawn(move || stdin.write_all(&input)) {
        Ok(handle) => handle,
        Err(_) => {
            drop(guard);
            // No writer: discard any partial output after stopping the group.
            if let Some(reader) = reader {
                reader.join().ok()?.ok()?;
            }
            return None;
        },
    };
    while !cancel.is_cancelled() && Instant::now() < deadline {
        if reader.as_ref().is_none_or(std::thread::JoinHandle::is_finished) && writer.is_finished()
        {
            match guard.child.try_wait() {
                Ok(Some(status)) => {
                    guard.reaped = true;
                    let written = writer.join();
                    let read = reader.map(std::thread::JoinHandle::join);
                    written.ok()?.ok()?;
                    let bytes = match read {
                        Some(result) => result.ok()?.ok()?,
                        None => {
                            let file = file.as_mut()?;
                            file.rewind().ok()?;
                            read_output(file).ok()?
                        },
                    };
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
        if let Err(error) = hics_fm_backend_local::linux::wait_readable(None, 5)
            && error.kind() != io::ErrorKind::Interrupted
        {
            break;
        }
    }
    drop(guard);
    // Broken pipes are expected on cancellation. Always join both workers.
    let written = writer.join();
    let read = reader.map(std::thread::JoinHandle::join).transpose();
    if written.is_err() || read.is_err() {
        tracing::warn!(target: "hics_files", "Thumbnail pipe worker panicked");
    }
    None
}

fn read_output(source: impl Read) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    source.take((MAX_THUMB_OUTPUT + 1) as u64).read_to_end(&mut bytes)?;
    Ok(bytes)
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
        let reply = exchange(
            command,
            &[],
            &CancellationToken::new(),
            start + Duration::from_millis(150),
            false,
        );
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
            false,
        );
        assert!(reply.is_none(), "accepted output despite a failed write");
    }

    #[test]
    fn seekable_output_rewinds_and_rejects_overflow() {
        for size in [MAX_THUMB_OUTPUT, MAX_THUMB_OUTPUT + 1] {
            let mut command = Command::new("/usr/bin/python3");
            command.args([
                "-I", "-S", "-c",
                "import os,sys; os.write(1,b'x'*int(sys.argv[1])); os.lseek(1,0,0); os.write(1,b'header')",
            ]).arg(size.to_string());
            let bytes = exchange(
                command,
                &[],
                &CancellationToken::new(),
                Instant::now() + Duration::from_secs(3),
                true,
            );
            if size > MAX_THUMB_OUTPUT {
                assert!(bytes.is_none(), "oversized seekable output was accepted");
            } else {
                assert!(
                    bytes.is_some_and(|b| b.len() == size && b.starts_with(b"header")),
                    "missing rewritten header or incomplete output"
                );
            }
        }
    }
}
