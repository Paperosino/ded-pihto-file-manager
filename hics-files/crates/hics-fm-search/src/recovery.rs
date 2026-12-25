//! Coalesce events per catalog generation, not per pathname. The record's root
//! is the scope of the rescan. A new event never acknowledges an older claim.
use super::*;
use rustix::fs::{Mode, OFlags, openat};
use std::io;

const PENDING: &str = "pending";
const REPLAY: &str = ".replaying";

/// # Errors: returns an error when the operation fails.
pub(super) fn enqueue(slot: &fs::File, name: &str) -> io::Result<()> {
    match openat(
        slot,
        name,
        OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::NOFOLLOW,
        Mode::RUSR | Mode::WUSR,
    ) {
        Ok(fd) => {
            fs::File::from(fd).sync_all()?;
            slot.sync_all()
        },
        Err(rustix::io::Errno::EXIST) => Ok(()),
        Err(e) => Err(e.into()),
    }
}

/// # Errors: returns an error when the operation fails.
pub(super) fn pending(slot: &fs::File) -> io::Result<()> {
    enqueue(slot, PENDING)
}

/// # Errors: returns an error when the operation fails.
pub(super) fn claim(dir: &Path) -> io::Result<bool> {
    let replay = dir.join(REPLAY);
    match fs::rename(dir.join(PENDING), &replay) {
        Ok(()) => {
            fs::File::open(dir)?.sync_all()?;
            Ok(true)
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => replay.try_exists(),
        Err(e) => Err(e),
    }
}

/// # Errors: returns an error when the operation fails.
pub(super) fn acknowledge(dir: &Path) -> io::Result<()> {
    fs::remove_file(dir.join(REPLAY))?;
    fs::File::open(dir)?.sync_all()
}

pub(super) fn is_io_fault(error: &SearchError) -> bool {
    match error {
        SearchError::Io(e) => e.raw_os_error() == Some(libc::EIO),
        SearchError::System(e) => *e == rustix::io::Errno::IO,
        _ => false,
    }
}

/// # Errors: returns an error when the operation fails.
pub(super) fn check(error: &io::Error) -> Result<()> {
    if error.raw_os_error() == Some(libc::EIO) {
        return Err(io::Error::from_raw_os_error(libc::EIO).into());
    }
    Ok(())
}

#[derive(serde::Serialize, serde::Deserialize)]
struct State {
    #[serde(default)]
    selected: bool,
    root: Vec<u8>,
    mount: u64,
    identity: scope::Identity,
    status: String,
}
fn state_file(base: &Path, full: bool) -> PathBuf {
    base.join(if full { ".text-v3.recovery" } else { ".catalog-v3.recovery" })
}
/// # Errors: returns an error when the operation fails.
pub(super) fn save(base: &Path, full: bool, scope: &Scope, status: &str) -> Result<()> {
    let file = tempfile::NamedTempFile::new_in(base)?;
    serde_json::to_writer(
        file.as_file(),
        &State {
            selected: true,
            root: scope.path.as_os_str().as_bytes().to_vec(),
            mount: scope.mount,
            identity: scope.id,
            status: status.to_owned(),
        },
    )?;
    file.as_file().sync_all()?;
    file.persist(state_file(base, full))?;
    fs::File::open(base)?.sync_all()?;
    Ok(())
}
/// # Errors: returns an error when the operation fails.
pub(super) fn clear(base: &Path, full: bool) -> Result<()> {
    match fs::remove_file(state_file(base, full)) {
        Ok(()) => fs::File::open(base)?.sync_all()?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {},
        Err(e) => return Err(e.into()),
    }
    Ok(())
}
/// # Errors: returns an error when the operation fails.
pub(super) fn retry(base: &Path, full: bool) -> Result<Option<PathBuf>> {
    use io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let file = match fs::File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(state_file(base, full))
    {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    if !file.metadata()?.is_file() {
        return Err("invalid recovery state".into());
    }
    let state: State = serde_json::from_reader(file.take(32768))?;
    if !state.selected {
        return Err("unconfirmed recovery root".into());
    }
    let scope = Scope::exact(Path::new(std::ffi::OsStr::from_bytes(&state.root)))?;
    if scope.id != state.identity || scope.mount != state.mount {
        return Err("recovery root replaced".into());
    }
    Ok(Some(scope.path))
}

#[cfg(test)]
thread_local! {
    static FAULT:std::cell::RefCell<Option<PathBuf>>=const{std::cell::RefCell::new(None)};
}
#[cfg(test)]
pub(super) fn fault(p: &Path) -> bool {
    FAULT.with(|v| v.borrow().as_deref() == Some(p))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{os::unix::process::ExitStatusExt, process::Command};

    #[test]
    fn restart_after_pending_event() -> Result<()> {
        const CHILD: &str = "HICS_FM_SEARCH_PENDING_TEST_DIR";
        if let Some(dir) = env::var_os(CHILD) {
            let base = PathBuf::from(dir);
            let root = base.join("root");
            let cache = base.join("cache");
            let watcher = durable::Changes::attach(&cache, false, &|| false)?;
            fs::write(root.join("new.txt"), b"after")?;
            let until = Instant::now() + Duration::from_secs(5);
            while !watcher.pending() {
                if Instant::now() >= until {
                    return Err("no watcher notification".into());
                }
                std::thread::park_timeout(Duration::from_millis(10));
            }
            assert!(
                cache.join("catalog-v3/pending").is_file(),
                "notification preceded persistent intent"
            );
            // Crash before a consumer can start a refresh. No shutdown hooks.
            rustix::process::kill_process(
                rustix::process::getpid(),
                rustix::process::Signal::KILL,
            )?;
            return Err("SIGKILL did not terminate child".into());
        }
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("root");
        let cache = tmp.path().join("cache");
        fs::create_dir(&root)?;
        fs::create_dir(&cache)?;
        let query = || -> Result<Json> {
            Ok(serde_json::from_str(&run(&root, "new", Some(&cache), false, || false)?)?)
        };
        assert_eq!(query()?["rows"], json!([]), "fixture contained a result before mutation");
        let status = Command::new(env::current_exe()?)
            .args(["--exact", "recovery::tests::restart_after_pending_event"])
            .env(CHILD, tmp.path())
            // The killed child cannot emit a complete libtest summary.
            .stdout(std::process::Stdio::null())
            .status()?;
        assert_eq!(status.signal(), Some(libc::SIGKILL), "writer did not die in pending window");
        let slot = cache.join("catalog-v3");
        assert!(slot.join(PENDING).is_file(), "pending work did not survive process loss");
        assert_eq!(durable::previous_root(&cache, false)?, root, "replay selected the wrong root");
        assert_eq!(
            query()?["rows"].as_array().map(Vec::len),
            Some(1),
            "missed update after restart"
        );
        assert!(
            [PENDING, REPLAY].iter().all(|name| slot
                .join(name)
                .symlink_metadata()
                .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)),
            "successful refresh not acknowledged"
        );
        Ok(())
    }

    #[test]
    fn interrupted_claim_keeps_later_notification() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let fd = fs::File::open(tmp.path())?;
        pending(&fd)?;
        assert!(claim(tmp.path())?, "event was not claimed");
        assert!(claim(tmp.path())?, "interrupted claim disappeared");
        pending(&fd)?;
        acknowledge(tmp.path())?;
        assert!(claim(tmp.path())?, "acknowledging a prior batch erased a new notification");
        Ok(())
    }

    #[test]
    fn disk_fault_stops_root_and_recovers() -> Result<()> {
        let tree = tempfile::tempdir()?;
        let root = Scope::select(tree.path())?.path;
        let cache = tempfile::tempdir()?;
        let bad = root.join("a");
        fs::write(&bad, b"first")?;
        fs::write(root.join("z"), b"last")?;
        FAULT.with(|v| *v.borrow_mut() = Some(bad));
        let mut visited = Vec::new();
        let scan = walk(
            Some(&WalkCache::new(cache.path())),
            &root,
            false,
            &|| false,
            None,
            32,
            |path, _, _| {
                visited.push(path.to_owned());
                Ok(true)
            },
        );
        assert!(scan.as_ref().is_err_and(is_io_fault), "injected EIO was not fatal");
        assert!(!visited.contains(&root.join("z")), "scan continued after EIO");
        let query = || with_fallback(&root, "z", Ok(cache.path().to_owned()), false, || false);
        assert!(
            query().as_ref().is_err_and(is_io_fault),
            "disk error retried as an unindexed walk"
        );
        let state = state_file(cache.path(), false);
        let report: Json = serde_json::from_slice(&fs::read(&state)?)?;
        assert_eq!(report["status"], "error", "lost root failure state");
        FAULT.with(|v| *v.borrow_mut() = None);
        assert_eq!(
            durable::previous_root(cache.path(), false)?,
            root,
            "reconnect lost retry scope"
        );
        let result: Json = serde_json::from_str(&query()?)?;
        assert_eq!(result["rows"].as_array().map(Vec::len), Some(1), "retry missed healthy file");
        assert!(
            state.symlink_metadata().is_err_and(|e| e.kind() == io::ErrorKind::NotFound),
            "error remained after successful recovery"
        );
        Ok(())
    }
}
