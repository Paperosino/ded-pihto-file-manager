//! Coalesce events per catalog generation, not per pathname. The record's root
//! is the scope of the rescan. A new event never acknowledges an older claim.
use super::*;
use rustix::fs::{AtFlags, Mode, OFlags, ResolveFlags, openat2};
use std::io;

const PENDING: &str = "pending";
const REPLAY: &str = ".replaying";

/// # Errors: returns an error when the operation fails.
pub(super) fn enqueue(slot: &fs::File, name: &str) -> io::Result<()> {
    if !matches!(name, PENDING | ".rescan") {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    match hics_fm_vfs::resolution::retry(|| {
        openat2(
            slot,
            name,
            OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
            ResolveFlags::BENEATH | ResolveFlags::NO_MAGICLINKS | ResolveFlags::NO_SYMLINKS,
        )
    }) {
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
pub(super) fn claim(dir: &fs::File) -> io::Result<bool> {
    match rustix::fs::renameat(dir, PENDING, dir, REPLAY) {
        Ok(()) => {
            dir.sync_all()?;
            Ok(true)
        },
        Err(rustix::io::Errno::NOENT) => {
            match rustix::fs::statat(dir, REPLAY, AtFlags::SYMLINK_NOFOLLOW) {
                Ok(m)
                    if rustix::fs::FileType::from_raw_mode(m.st_mode)
                        == rustix::fs::FileType::RegularFile =>
                {
                    Ok(true)
                },
                Ok(_) => Err(io::ErrorKind::InvalidData.into()),
                Err(rustix::io::Errno::NOENT) => Ok(false),
                Err(e) => Err(e.into()),
            }
        },
        Err(e) => Err(e.into()),
    }
}
/// # Errors: returns an error when the operation fails.
pub(super) fn acknowledge(dir: &fs::File) -> io::Result<()> {
    rustix::fs::unlinkat(dir, REPLAY, AtFlags::empty())?;
    dir.sync_all()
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
fn state_name(full: bool) -> &'static str {
    if full { ".text-v3.recovery" } else { ".catalog-v3.recovery" }
}
fn state_dir(base: &Path) -> io::Result<fs::File> {
    Ok(hics_fm_vfs::resolution::endpoint(base, OFlags::DIRECTORY | OFlags::RDONLY)?)
}
/// # Errors: returns an error when the operation fails.
pub(super) fn save(base: &Path, full: bool, scope: &Scope, status: &str) -> Result<()> {
    let dir = state_dir(base)?;
    let bytes = serde_json::to_vec(&State {
        selected: true,
        root: scope.path.as_os_str().as_bytes().to_vec(),
        mount: scope.mount,
        identity: scope.id,
        status: status.to_owned(),
    })?;
    crate::publication::publish(&dir, state_name(full), &bytes, || {
        Ok(rustix::fs::RenameFlags::empty())
    })?;
    dir.sync_all()?;
    Ok(())
}
/// # Errors: returns an error when the operation fails.
pub(super) fn clear(base: &Path, full: bool) -> Result<()> {
    let dir = match state_dir(base) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        r => r?,
    };
    clear_at(&dir, full)
}
pub(super) fn clear_at(dir: &fs::File, full: bool) -> Result<()> {
    match rustix::fs::unlinkat(dir, state_name(full), AtFlags::empty()) {
        Ok(()) => dir.sync_all()?,
        Err(rustix::io::Errno::NOENT) => {},
        Err(e) => return Err(e.into()),
    }
    Ok(())
}
/// # Errors: returns an error when the operation fails.
pub(super) fn retry(base: &Path, full: bool) -> Result<Option<PathBuf>> {
    use io::Read;
    let file = match state_dir(base).and_then(|dir| {
        hics_fm_backend_local::linux::open_report(
            &dir,
            std::ffi::CString::new(state_name(full))?.as_c_str(),
        )
    }) {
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

    #[tokio::test(start_paused = true)]
    async fn restart_after_pending_event() -> Result<()> {
        const CHILD: &str = "HICS_FM_SEARCH_PENDING_TEST_DIR";
        if let Some(dir) = env::var_os(CHILD) {
            let base = PathBuf::from(dir);
            let root = base.join("root");
            let cache = base.join("cache");
            let watcher = durable::Changes::attach(&cache, false, &|| false)?;
            fs::write(root.join("new.txt"), b"after")?;
            watcher.wait_for_notification()?;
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
        let status = hics_fm_test_fs::supervisor::bounded_child(
            Command::new(env::current_exe()?)
                .args(["--exact", "recovery::tests::restart_after_pending_event"])
                .env(CHILD, tmp.path())
                // The killed child cannot emit a complete libtest summary.
                .stdout(std::process::Stdio::null()),
            Duration::from_secs(5),
        )?;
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
    fn replay_acknowledgement_stays_with_original_generation() -> Result<()> {
        let d = tempfile::tempdir()?;
        let root = d.path().join("catalog");
        fs::create_dir(&root)?;
        let slot = state_dir(&root)?;
        pending(&slot)?;
        assert!(claim(&slot)?, "missing pending claim");
        let moved = d.path().join("saved");
        fs::rename(&root, &moved)?;
        fs::create_dir(&root)?;
        fs::write(root.join(REPLAY), b"new generation")?;
        acknowledge(&slot)?;
        assert_eq!(fs::read(root.join(REPLAY))?, b"new generation");
        assert_eq!(fs::read_dir(moved)?.count(), 0);
        assert!(enqueue(&slot, "../outside").is_err(), "marker escaped slot");
        Ok(())
    }

    #[test]
    fn interrupted_claim_keeps_later_notification() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let fd = fs::File::open(tmp.path())?;
        pending(&fd)?;
        assert!(claim(&fd)?, "event was not claimed");
        assert!(claim(&fd)?, "interrupted claim disappeared");
        pending(&fd)?;
        acknowledge(&fd)?;
        assert!(claim(&fd)?, "acknowledging a prior batch erased a new notification");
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
        let state = cache.path().join(state_name(false));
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
