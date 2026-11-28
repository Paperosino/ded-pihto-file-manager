//! Linux/POSIX-only, disposable staging experiment; not a production operation engine.
use std::{env, io::{self, Write}, os::unix::{ffi::OsStrExt, fs::{MetadataExt, PermissionsExt}}, path::{Path, PathBuf}, time::Duration};
use serde_json::{json, Value};
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
use yazi_fs::engine::{Attrs, DirReader, FileHolder};
use yazi_shared::{strand::StrandLike, url::UrlBuf};

fn emit(value: Value) -> io::Result<()> {
    let stdout = io::stdout();
    let mut out = stdout.lock();
    serde_json::to_writer(&mut out, &value)?;
    writeln!(out)?;
    out.flush()
}
fn required(args: &mut impl Iterator<Item=std::ffi::OsString>) -> io::Result<PathBuf> {
    args.next().map(PathBuf::from).ok_or_else(|| io::Error::other("missing path argument"))
}
fn record(stat: yazi_fs::stat::Stat) -> Value {
    json!({"size": stat.len, "mode": stat.mode.bits(), "device": stat.dev, "symlink":stat.is_link()})
}
struct CancelInput {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl CancelInput {
    fn start() -> (Self, tokio::sync::oneshot::Receiver<()>) {
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = stop.clone();
        let (tx, rx) = tokio::sync::oneshot::channel();
        // Consume already queued cancellation before starting a fast/reflink copy.
        let mut initial = libc::pollfd { fd: libc::STDIN_FILENO, events: libc::POLLIN, revents: 0 };
        let mut byte = 0u8;
        if unsafe { libc::poll(&mut initial, 1, 0) } > 0
            && initial.revents & libc::POLLIN != 0
            && unsafe { libc::read(initial.fd, (&mut byte as *mut u8).cast(), 1) } == 1 {
            let _ = tx.send(());
            return (Self { stop, thread: None }, rx);
        }
        let thread = std::thread::spawn(move || {
            let mut fd = libc::pollfd { fd: libc::STDIN_FILENO, events: libc::POLLIN, revents: 0 };
            while !worker_stop.load(Ordering::Acquire) {
                // Bounded readiness wait lets the owning request join without an uninterruptible stdin read.
                let ready = unsafe { libc::poll(&mut fd, 1, 100) };
                if ready < 0 { break; }
                if ready == 0 { continue; }
                let mut byte = 0u8;
                if fd.revents & libc::POLLIN != 0
                    && unsafe { libc::read(fd.fd, (&mut byte as *mut u8).cast(), 1) } == 1 {
                    let _ = tx.send(());
                    return;
                }
                break; // EOF/hangup is not cancellation.
            }

        });
        (Self { stop, thread: Some(thread) }, rx)
    }
}
impl Drop for CancelInput {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}
fn reserve_destination(to: &Path) -> io::Result<()> {
    if !to.is_absolute() { return Err(io::Error::other("staging destination must be absolute")); }
    let parent = to.parent().ok_or_else(|| io::Error::other("missing staging parent"))?;
    let meta = std::fs::symlink_metadata(parent)?;
    if !meta.is_dir() || meta.permissions().mode() & 0o777 != 0o700
        || meta.uid() != unsafe { libc::geteuid() }
        || std::fs::canonicalize(parent)? != parent {
        return Err(io::Error::other("staging parent must be canonical, owned by current uid, mode 0700"));
    }
    // Never let Yazi truncate a pre-existing target. The parent is private to this experiment.
    std::fs::OpenOptions::new().write(true).create_new(true).open(to)?;
    Ok(())
}
async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let command = args.next().ok_or("expected list|stat|copy")?;
    let path = required(&mut args)?;
    if !path.is_absolute() { return Err("source/list/stat path must be absolute".into()); }
    // Retain receivers. No terminal, boot defaults, user config, DDS or plugin setup.
    let _events = yazi_headless::init_common()?;
    let url = UrlBuf::from(path);
    match command.to_str() {
        Some("stat") => { emit(json!({"event":"stat", "stat":record(yazi_vfs::lstat(&url).await?)}))?; }
        Some("list") => {
            let mut entries = yazi_vfs::read_dir(&url).await?;
            let mut count = 0;
            while let Some(entry) = entries.next().await? {
                if count == 10000 { return Err("listing limit 10000 exceeded; result is partial".into()); }
                let name = entry.name();
                emit(json!({"event":"entry", "name_bytes":name.encoded_bytes(), "stat":record(entry.lstat().await?)}))?;
                count += 1;
            }
            emit(json!({"event":"done", "entries":count}))?;
        }
        Some("copy") => {
            let to = required(&mut args)?;
            let stat = yazi_vfs::lstat(&url).await?;
            if stat.is_link() || stat.mode.bits() & 0o170000 != 0o100000 { return Err("copy accepts only regular local files".into()); }
            reserve_destination(&to)?;
            emit(json!({"event":"started", "destination_bytes":to.as_os_str().as_bytes(), "total":stat.len}))?;
            let (_input, receiver) = CancelInput::start();
            let cancel = async { if receiver.await.is_err() { std::future::pending::<()>().await; } };
            tokio::pin!(cancel);
            let target = UrlBuf::from(to);
            let start = yazi_vfs::copy(&url, &target, Attrs::default());
            let mut transit = tokio::select! {
                biased;
                _ = &mut cancel => { emit(json!({"event":"cancelled", "partial_staging":true}))?; return Ok(()); }
                result = start => result?,
            };
            let mut bytes = 0u64;
            let mut tick = tokio::time::interval(Duration::from_millis(100));
            loop {
                tokio::select! {
                    biased;
                    _ = &mut cancel => { drop(transit); emit(json!({"event":"cancelled", "partial_staging":true}))?; break; }
                    result = transit.recv() => match result {
                        Some(n) => bytes += n?,
                        None => { emit(json!({"event":"done", "bytes":bytes}))?; break; }
                    },
                    _ = tick.tick() => emit(json!({"event":"progress", "bytes":bytes, "total":stat.len}))?,
                }
            }
        }
        _ => return Err("expected list|stat|copy".into()),
    }
    Ok(())
}
#[tokio::main]
async fn main() {
    if let Err(error) = run().await {
        let _ = emit(json!({"event":"error", "message":error.to_string()}));
        std::process::exit(1);
    }
}
