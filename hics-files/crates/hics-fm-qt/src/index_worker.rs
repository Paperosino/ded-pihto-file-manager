//! One bounded worker per active index task. Paths and queries stay off argv.
use std::{
    io::{self, Read, Write},
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio_util::sync::CancellationToken;

const FLAG: &str = "--hics-index-worker";
const REQUEST: usize = 256 * 1024;
const RESPONSE: usize = 64 * 1024 * 1024;
pub(super) type Request = Option<(String, Option<String>, bool)>;

/// Dispatch internal index jobs before starting Qt or the shared runtime.
pub fn index_process(paths: Option<&crate::SearchPaths>) -> Option<bool> {
    dispatch(std::env::args_os().skip(1), || paths.is_some_and(|p| work(p).is_ok()))
}

/// Resolve the standalone search profile only for a valid worker invocation.
pub fn index_process_from_environment() -> Option<bool> {
    dispatch(std::env::args_os().skip(1), || {
        crate::SearchPaths::from_environment().is_ok_and(|paths| work(&paths).is_ok())
    })
}

fn dispatch(
    mut args: impl Iterator<Item = std::ffi::OsString>,
    run: impl FnOnce() -> bool,
) -> Option<bool> {
    if args.next().is_none_or(|a| a != FLAG) {
        return None;
    }
    Some(args.next().is_none() && run())
}

fn work(paths: &crate::SearchPaths) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    hics_fm_search::limit_index_heap()?;
    let request: Request = {
        let mut input = io::stdin().lock();
        let mut size = [0; 4];
        input.read_exact(&mut size)?;
        let len = u32::from_le_bytes(size) as usize;
        if len > REQUEST {
            return Err("index request too large".into());
        }
        let mut data = vec![0; len];
        input.read_exact(&mut data)?;
        serde_json::from_slice(&data)?
    };
    // Parent closes the request pipe to cancel. EOF also covers parent crashes.
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let owner = std::thread::current();
    std::thread::Builder::new().name("index-cancel".into()).stack_size(128 * 1024).spawn(
        move || {
            // Any input, EOF or pipe failure cancels the worker.
            io::stdin().read_exact(&mut [0]).ok();
            flag.store(true, Ordering::Release);
            owner.unpark();
        },
    )?;
    let cancelled = || stop.load(Ordering::Acquire);
    match request {
        Some((uri, None, _)) => send(&hics_fm_search::branch(paths, &uri, cancelled)?)?,
        Some((uri, Some(text), walk)) => {
            let mut delivery = Ok(());
            hics_fm_search::follow(paths, &uri, &text, walk, cancelled, |s| {
                delivery = send(&s);
                delivery.is_ok()
            })?;
            delivery?;
        },
        None => hics_fm_search::maintain(paths, cancelled, || {
            if send("").is_err() {
                stop.store(true, Ordering::Release);
            }
        })?,
    }
    Ok(())
}

fn send(value: &str) -> io::Result<()> {
    if value.len() > RESPONSE {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut output = io::stdout().lock();
    output.write_all(
        &u32::try_from(value.len()).map_err(|_| io::ErrorKind::InvalidData)?.to_le_bytes(),
    )?;
    output.write_all(value.as_bytes())?;
    output.flush()
}

pub(super) async fn run(
    paths: &crate::SearchPaths,
    request: Request,
    token: &CancellationToken,
    mut publish: impl FnMut(String) -> bool,
) -> bool {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    if request.as_ref().is_some_and(|(_, q, _)| q.as_ref().is_some_and(|text| text.len() > 4096)) {
        return publish(r#"{"invalidQuery":true,"rows":[]}"#.to_owned());
    }
    let Ok(data) = serde_json::to_vec(&request) else { return false };
    if data.len() > REQUEST || token.is_cancelled() {
        return false;
    }
    let Ok(mut child) = tokio::process::Command::new("/proc/self/exe")
        .arg(FLAG)
        .env("XDG_CONFIG_HOME", paths.config_root())
        .env("XDG_CACHE_HOME", paths.cache_root())
        .env("MALLOC_ARENA_MAX", "1")
        .env("RAYON_NUM_THREADS", "2")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
    else {
        return false;
    };
    let exchange = async {
        let mut input = child.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
        let mut output = child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
        input
            .write_u32_le(u32::try_from(data.len()).map_err(|_| io::ErrorKind::InvalidData)?)
            .await?;
        input.write_all(&data).await?;
        let mut delivered = false;
        loop {
            let mut size = [0; 4];
            let (first, rest) = size.split_at_mut(1);
            if output.read(first).await? == 0 {
                return Ok::<_, io::Error>(delivered);
            }
            output.read_exact(rest).await?;
            let len = u32::from_le_bytes(size) as usize;
            if len > RESPONSE || (len == 0) != request.is_none() {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let mut bytes = vec![0; len];
            output.read_exact(&mut bytes).await?;
            if token.is_cancelled()
                || !publish(String::from_utf8(bytes).map_err(|_| io::ErrorKind::InvalidData)?)
            {
                return Ok(false);
            }
            delivered = true;
        }
    };
    let ok = tokio::select! {
        biased;
        _ = token.cancelled() => false,
        result = exchange => result.unwrap_or(false),
    };
    finish_worker(&mut child, token).await && ok && !token.is_cancelled()
}

async fn finish_worker(child: &mut tokio::process::Child, token: &CancellationToken) -> bool {
    tokio::select! {
        biased;
        () = token.cancelled() => {
            if let Ok(Ok(_)) = tokio::time::timeout(Duration::from_millis(50),child.wait()).await {
                return false;
            }
        }
        result = tokio::time::timeout(Duration::from_secs(1), child.wait()) => {
            if let Ok(Ok(status)) = result {
                return status.success();
            }
        }
    }
    // kill_on_drop remains armed if the OS cannot reap the process promptly.
    if let Err(error) = child.start_kill() {
        tracing::warn!(target:"hics_files", reason=?error.kind(), "Index worker termination failed");
    }
    match tokio::time::timeout(Duration::from_millis(25), child.wait()).await {
        Ok(Ok(_)) => (),
        Ok(Err(error)) => {
            tracing::warn!(target:"hics_files", reason=?error.kind(), "Index worker wait failed")
        },
        Err(_) => tracing::warn!(target:"hics_files", "Index worker exceeded reap budget"),
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_valid_index_worker_resolves_profile() {
        for (args, expected) in [
            (vec![], None),
            (vec!["--smoke-test"], None),
            (vec![FLAG, "extra"], Some(false)),
            (vec![FLAG], Some(true)),
        ] {
            let mut called = false;
            let result = dispatch(args.into_iter().map(std::ffi::OsString::from), || {
                called = true;
                true
            });
            assert_eq!(result, expected);
            assert_eq!(called, expected == Some(true));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn cancellation_interrupts_exit_grace() -> Result<(), Box<dyn std::error::Error>> {
        let mut child =
            tokio::process::Command::new("/usr/bin/sleep").arg("5").kill_on_drop(true).spawn()?;
        let token = CancellationToken::new();
        {
            let wait = finish_worker(&mut child, &token);
            tokio::pin!(wait);
            tokio::select! {
                biased;
                _ = &mut wait => return Err("fixture exited before cancellation".into()),
                () = tokio::task::yield_now()=>{}
            }
            let start = std::time::Instant::now();
            token.cancel();
            let limit = Duration::from_millis(100);
            // Register the cancellation grace, then check both sides of its
            // boundary. Process reaping is real and must not auto-advance.
            let cancelled = hics_fm_test_fs::disk_guard!(limit, async {
                for advance in [49, 1] {
                    tokio::select! {
                        biased;
                        _ = &mut wait => return Err("worker ended before grace"),
                        () = std::future::ready(()) => {}
                    }
                    tokio::time::advance(Duration::from_millis(advance)).await;
                }
                Ok(wait.await)
            })
            .await??;
            assert!(!cancelled, "cancelled search accepted");
            assert!(start.elapsed() <= limit, "cancellation took {:?}", start.elapsed());
        }
        assert!(child.try_wait()?.is_some(), "delayed child still alive");
        Ok(())
    }
}
