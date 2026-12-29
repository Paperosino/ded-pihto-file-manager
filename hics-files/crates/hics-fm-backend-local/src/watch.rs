//! Linux shallow inotify, bounded registration and cancellation-aware reactor waits.
mod recursive;
use crate::{LocalBackend, inotify::PrivateCwd};
use hics_fm_core::Uri;
use hics_fm_vfs::{
    OpContext, RescanReason, VfsError, WatchEvent, WatchMode, WatchSubscription, Watcher,
};
use std::{
    ffi::CString,
    future::Future,
    io,
    os::fd::OwnedFd,
    pin::Pin,
    sync::{Arc, OnceLock},
    time::Duration,
};
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore},
    time::Instant,
};
static BUDGET: OnceLock<Budget> = OnceLock::new();
const MASK: u32 = libc::IN_CREATE
    | libc::IN_DELETE
    | libc::IN_MODIFY
    | libc::IN_ATTRIB
    | libc::IN_CLOSE_WRITE
    | libc::IN_MOVED_FROM
    | libc::IN_MOVED_TO
    | libc::IN_DELETE_SELF
    | libc::IN_MOVE_SELF
    | libc::IN_ONLYDIR
    | libc::IN_EXCL_UNLINK;
const WINDOW: Duration = Duration::from_millis(200);

// One instance per subscription; recursive descendants share that instance.
struct Budget {
    instances: Arc<Semaphore>,
    marks: Arc<Semaphore>,
}
struct Native<F = OwnedFd> {
    fd: F,
    wd: i32,
    _permit: OwnedSemaphorePermit,
    marks: Vec<OwnedSemaphorePermit>,
}
struct Subscription {
    native: Native<crate::ReactorFd>,
    context: OpContext,
    pending: Option<Instant>,
    terminal: bool,
    topology_changed: bool,
    after_overflow: Option<WatchEvent>,
    buffer: Box<[u8; 65536]>,
}
struct AdaptiveSubscription {
    inner: Option<Box<dyn WatchSubscription>>,
    pending_event: Option<WatchEvent>,
    target: Uri,
    context: OpContext,
    policy: hics_fm_vfs::PollPolicy,
}
/// Decode with unaligned byte reads: native records need not align with Rust structs.
struct Decoded {
    topology_changed: bool,
    event: Option<WatchEvent>,
    after_overflow: Option<WatchEvent>,
}
impl Native {
    fn register(self) -> Result<Native<crate::ReactorFd>, VfsError> {
        let fd =
            crate::ReactorFd::new(self.fd).map_err(|source| VfsError::Io { source, uri: None })?;
        Ok(Native { fd, wd: self.wd, _permit: self._permit, marks: self.marks })
    }
}
impl Watcher for LocalBackend {
    fn watch(
        &self,
        target: &Uri,
        mode: WatchMode,
        context: OpContext,
    ) -> hics_fm_vfs::WatchRegistration {
        let target = target.clone();
        Box::pin(async move {
            context.check()?;
            let slots = budget().await?.instances.clone();
            let stream = watch_with_budget(target, mode, context, slots).await?;
            Ok(Box::new(hics_fm_vfs::RegisteredWatch::new(stream)?) as Box<dyn WatchSubscription>)
        })
    }
}
impl WatchSubscription for AdaptiveSubscription {
    fn mechanism(&self) -> hics_fm_vfs::WatchMechanism {
        self.inner.as_ref().map_or(hics_fm_vfs::WatchMechanism::Polling, |inner| inner.mechanism())
    }
    fn set_poll_state(&mut self, state: hics_fm_vfs::PollState) {
        self.policy.set_state(state, std::time::Instant::now());
        if let Some(inner) = &mut self.inner {
            inner.set_poll_state(state);
        }
    }
    fn touch(&mut self) {
        self.policy.touch(std::time::Instant::now());
        if let Some(inner) = &mut self.inner {
            inner.touch();
        }
    }
    fn next_event(
        &mut self,
    ) -> Pin<Box<dyn Future<Output = Result<Option<WatchEvent>, VfsError>> + Send + Sync + '_>>
    {
        Box::pin(async move {
            loop {
                self.context.check()?;
                if self.inner.is_none() {
                    // Persist transition state across cancellation of this receive future.
                    // Activity changes may drop next_event while registration waits for a slot.
                    self.inner = Some(
                        crate::poll::open_with_policy(
                            self.target.clone(),
                            self.context.clone(),
                            self.policy.clone(),
                        )
                        .await?,
                    );
                    return Ok(self.pending_event.take());
                }
                let Some(inner) = &mut self.inner else {
                    continue;
                };
                let native = inner.mechanism() == hics_fm_vfs::WatchMechanism::Inotify;
                let event = inner.next_event().await;
                let lost = native
                    && (matches!(
                        &event,
                        Ok(None
                            | Some(
                                WatchEvent::Unmounted
                                    | WatchEvent::Rescan { reason: RescanReason::Invalidated }
                            ))
                    ) || event.as_ref().is_err_and(fallback_error));
                if !lost {
                    return event;
                }
                // Release the old inode watch before probing the displayed path again.
                self.inner = None;
                self.pending_event = Some(match event {
                    Ok(Some(event)) => event,
                    _ => WatchEvent::Rescan { reason: RescanReason::Changed },
                });
            }
        })
    }
}
impl WatchSubscription for Subscription {
    fn mechanism(&self) -> hics_fm_vfs::WatchMechanism {
        hics_fm_vfs::WatchMechanism::Inotify
    }
    fn next_event(
        &mut self,
    ) -> Pin<Box<dyn Future<Output = Result<Option<WatchEvent>, VfsError>> + Send + Sync + '_>>
    {
        Box::pin(async move {
            loop {
                self.context.check()?;
                if self.terminal {
                    return Ok(None);
                }
                if let Some(event) = self.after_overflow.take() {
                    self.terminal =
                        !matches!(event, WatchEvent::Rescan { reason: RescanReason::Changed });
                    return Ok(Some(event));
                }
                let window = self.pending;
                let deadline = self.context.deadline.map(Instant::from_std);
                tokio::select! {
                    biased;
                    _=self.context.cancellation.cancelled()=>return Err(VfsError::Cancelled),
                    _=wait(deadline)=>return Err(VfsError::Timeout),
                    _=wait(window)=>{self.pending=None;return Ok(Some(WatchEvent::Rescan{reason:RescanReason::Changed}));},
                    ready=self.native.fd.readable()=>{
                        let mut ready=ready.map_err(|source|VfsError::Io{source,uri:None})?;
                        let buffer=&mut *self.buffer;
                        let result=ready.try_io(|native|crate::inotify::read(native.get_ref(),buffer));
                        let size=match result {Err(_)=>continue,Ok(Err(error)) if error.kind()==io::ErrorKind::Interrupted=>continue,Ok(Err(source))=>return Err(VfsError::Io{source,uri:None}),Ok(Ok(size))=>size};
                        if size==0 {return Err(VfsError::InvalidInput("unexpected inotify EOF".into()));}
                        let decoded=decode(self.buffer.get(..size).ok_or_else(||VfsError::InvalidInput("invalid inotify count".into()))?,self.native.wd)?;
                        self.topology_changed |= decoded.topology_changed;
                        self.after_overflow=decoded.after_overflow;
                        match decoded.event {
                            Some(WatchEvent::Rescan{reason:RescanReason::Changed})=>{self.pending.get_or_insert_with(||Instant::now()+WINDOW);},
                            Some(event)=>{
                                self.pending=None;
                                self.terminal=matches!(event,WatchEvent::Unmounted|WatchEvent::Rescan{reason:RescanReason::Invalidated});
                                return Ok(Some(event));
                            },
                            None=>{},
                        }
                    }
                }
            }
        })
    }
}

fn read_limits(mut read: impl FnMut(&str) -> Option<String>) -> Budget {
    let mut value =
        |key| read(key).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or_default();
    let marks = value("max_user_watches");
    let instances = value("max_user_instances");
    let queue = value("max_queued_events");
    // Share user-wide resources with other applications. Missing or unusable
    // limits select the existing polling fallback rather than guessing capacity.
    let slots = if queue == 0 || marks < 2 { 0 } else { (instances / 2).min(64) };
    Budget {
        instances: Arc::new(Semaphore::new(slots)),
        marks: Arc::new(Semaphore::new(recursive::limit(marks))),
    }
}

// A read-only /proc/sys can be a separate mount. Validate the final
// directory itself, then forbid any further mount or symlink crossing.
fn limits_directory() -> io::Result<std::fs::File> {
    use rustix::fs::{Mode, OFlags, ResolveFlags};
    let root = crate::namespace::entry(b"/", libc::O_DIRECTORY | libc::O_PATH)?;
    let dir = std::fs::File::from(crate::namespace::confined(
        &root,
        c"proc/sys/fs/inotify",
        OFlags::PATH | OFlags::DIRECTORY,
        Mode::empty(),
        ResolveFlags::NO_SYMLINKS,
    )?);
    if crate::sys::copy_io::filesystem(&dir)?.f_type != libc::PROC_SUPER_MAGIC {
        return Err(io::Error::from_raw_os_error(libc::EXDEV));
    }
    Ok(dir)
}

fn read_limit(dir: &std::fs::File, key: &str) -> io::Result<String> {
    use rustix::fs::{Mode, OFlags, ResolveFlags};
    use std::io::Read;
    let file = std::fs::File::from(crate::namespace::confined(
        dir,
        key,
        OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW,
        Mode::empty(),
        ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_XDEV,
    )?);
    let mut raw = String::new();
    file.take(33).read_to_string(&mut raw)?;
    if raw.len() > 32 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(raw)
}

/// Load all three kernel limits on a blocking worker before the first watch.
pub fn initialize_watch_budget() {
    BUDGET.get_or_init(|| {
        let dir = limits_directory().ok();
        read_limits(|key| read_limit(dir.as_ref()?, key).ok())
    });
}

async fn budget() -> Result<&'static Budget, VfsError> {
    if BUDGET.get().is_none() {
        tokio::task::spawn_blocking(initialize_watch_budget)
            .await
            .map_err(|e| VfsError::worker_failure("local.watch.budget", e))?;
    }
    BUDGET.get().ok_or_else(|| VfsError::Worker("missing watch budget".into()))
}
fn watch_with_budget(
    target: Uri,
    mode: WatchMode,
    context: OpContext,
    slots: Arc<Semaphore>,
) -> hics_fm_vfs::WatchRegistration {
    Box::pin(async move {
        context.check()?;
        budget().await?;
        let network = hics_fm_vfs::mounts::listing_kind(&target).await.is_some();
        if let WatchMode::Recursive { depth, max_dirs } = mode {
            return recursive::open(target, context, slots, depth, max_dirs, network).await;
        }
        if network {
            return crate::poll::open_with_policy(
                target,
                context,
                hics_fm_vfs::PollPolicy::network(std::time::Instant::now()),
            )
            .await;
        }
        if std::env::var("HICS_FM_WATCH_MODE").as_deref() == Ok("poll") {
            return crate::poll::open(target, context).await;
        }
        let permit = match slots.try_acquire_owned() {
            Ok(permit) => permit,
            Err(_) => return crate::poll::open(target, context).await,
        };
        let observed = target.clone();
        let native = crate::blocking::run(context.clone(), move || {
            let target = observed;
            let dir = pin_root(&target)?;
            let mark = recursive::reserve().ok_or_else(|| {
                VfsError::from_io(io::Error::from_raw_os_error(libc::ENOSPC), &target)
            })?;
            let fd = instance(&target)?;
            let wd = register(&fd, &dir, &target)?;
            Ok(Native { fd, wd, _permit: permit, marks: vec![mark] })
        })
        .await;
        let native = match native {
            Ok(native) => native,
            Err(error) if fallback_error(&error) => {
                return crate::poll::open(target, context).await;
            },
            Err(error) => return Err(error),
        };
        context.check()?;
        let native = native.register()?;
        let subscription = Box::new(Subscription {
            native,
            context: context.clone(),
            pending: None,
            terminal: false,
            topology_changed: false,
            after_overflow: None,
            buffer: Box::new([0; 65536]),
        });
        Ok(Box::new(AdaptiveSubscription {
            inner: Some(subscription),
            pending_event: None,
            target,
            context,
            policy: hics_fm_vfs::PollPolicy::new(std::time::Instant::now()),
        }) as Box<dyn WatchSubscription>)
    })
}
fn instance(target: &Uri) -> Result<OwnedFd, VfsError> {
    crate::inotify::open().map_err(|error| VfsError::from_io(error, target))
}
fn pin_root(target: &Uri) -> Result<std::fs::File, VfsError> {
    // Accept an ordinary user-selected alias, but never a magic link.
    crate::namespace::entry(target.local_bytes(), libc::O_PATH | libc::O_DIRECTORY)
        .map_err(|e| VfsError::from_io(e, target))
}

fn register(fd: &OwnedFd, dir: &std::fs::File, target: &Uri) -> Result<i32, VfsError> {
    crate::inotify::add_directory(fd, dir, MASK).map_err(|error| VfsError::from_io(error, target))
}
fn fallback_error(error: &VfsError) -> bool {
    matches!(error, VfsError::Io { source, .. } if matches!(source.raw_os_error(), Some(libc::ENOSPC | libc::EMFILE | libc::ENFILE | libc::ENOMEM | libc::ENOSYS | libc::EOPNOTSUPP)))
}
fn decode(bytes: &[u8], wd: i32) -> Result<Decoded, VfsError> {
    let mut offset = 0usize;
    let mut topology_changed = false;
    let mut dirty = false;
    let mut overflow = false;
    let mut invalid = false;
    let mut unmounted = false;
    while offset < bytes.len() {
        let header = bytes
            .get(offset..offset + 16)
            .ok_or_else(|| VfsError::InvalidInput("truncated inotify header".into()))?;
        let mut words = header.as_chunks::<4>().0.iter();
        let mut word = || {
            words.next().copied().ok_or_else(|| VfsError::InvalidInput("short inotify word".into()))
        };
        let record_wd = i32::from_ne_bytes(word()?);
        let mask = u32::from_ne_bytes(word()?);
        let _cookie = word()?;
        let size = usize::try_from(u32::from_ne_bytes(word()?))
            .map_err(|_| VfsError::InvalidInput("inotify length overflow".into()))?;
        offset = offset
            .checked_add(16)
            .and_then(|offset| offset.checked_add(size))
            .filter(|end| *end <= bytes.len())
            .ok_or_else(|| VfsError::InvalidInput("truncated inotify name".into()))?;
        if mask & libc::IN_Q_OVERFLOW != 0 {
            overflow = true;
            continue;
        }
        if record_wd < 0 || (wd >= 0 && record_wd != wd) {
            return Err(VfsError::InvalidInput("unknown inotify watch descriptor".into()));
        }
        topology_changed |= mask & libc::IN_ISDIR != 0
            && mask & (libc::IN_CREATE | libc::IN_DELETE | libc::IN_MOVED_FROM | libc::IN_MOVED_TO)
                != 0;
        dirty = true;
        invalid |= mask & (libc::IN_IGNORED | libc::IN_MOVE_SELF | libc::IN_DELETE_SELF) != 0;
        unmounted |= mask & libc::IN_UNMOUNT != 0;
    }
    let terminal = if unmounted {
        Some(WatchEvent::Unmounted)
    } else if invalid {
        Some(WatchEvent::Rescan { reason: RescanReason::Invalidated })
    } else {
        None
    };
    Ok(Decoded {
        topology_changed,
        event: if overflow {
            Some(WatchEvent::Overflow)
        } else {
            terminal
                .or_else(|| dirty.then_some(WatchEvent::Rescan { reason: RescanReason::Changed }))
        },
        after_overflow: overflow
            .then_some(terminal.unwrap_or(WatchEvent::Rescan { reason: RescanReason::Changed })),
    })
}
async fn wait(at: Option<Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending::<()>().await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_core::DirGeneration;
    use std::os::{fd::AsRawFd, unix::ffi::OsStrExt};
    fn cwd_identity() -> io::Result<(u64, u64)> {
        use std::os::unix::fs::MetadataExt;
        // Observe the calling thread’s directory without deriving any user path from it.
        let metadata = std::fs::metadata(".")?;
        Ok((metadata.dev(), metadata.ino()))
    }

    #[test]
    fn registration_rejects_regular_file_without_changing_cwd()
    -> Result<(), Box<dyn std::error::Error>> {
        let cwd = cwd_identity()?;
        let target = Uri::from_absolute_bytes(b"/")?;
        let native = instance(&target)?;
        let file = tempfile::tempfile()?;
        assert!(register(&native, &file, &target).is_err(), "watched a regular file");
        assert_eq!(cwd_identity()?, cwd);
        Ok(())
    }

    #[test]
    fn registration_observes_pinned_directory_after_name_replacement()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let initial = temp.path().join("initial");
        let moved = temp.path().join("moved");
        std::fs::create_dir(&initial)?;
        let target = Uri::from_absolute_bytes(initial.as_os_str().as_bytes())?;
        let dir = pin_root(&target)?;
        std::fs::rename(&initial, &moved)?;
        std::fs::create_dir(&initial)?;
        let native = instance(&target)?;
        let cwd = cwd_identity()?;
        let wd = register(&native, &dir, &target)?;
        assert_eq!(cwd_identity()?, cwd);
        drop(dir);
        std::fs::write(initial.join("replacement"), b"other")?;
        let mut bytes = [0; 4096];
        assert_eq!(
            crate::inotify::read(&native, &mut bytes).err().map(|e| e.kind()),
            Some(io::ErrorKind::WouldBlock),
            "replacement directory received the mark"
        );
        std::fs::write(moved.join("original"), b"watched")?;
        let size = crate::inotify::read(&native, &mut bytes)?;
        assert_eq!(
            decode(&bytes[..size], wd)?.event,
            Some(WatchEvent::Rescan { reason: RescanReason::Changed })
        );
        Ok(())
    }

    #[test]
    fn root_watch_distinguishes_user_alias_from_kernel_magic_link()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let alias = temp.path().join("alias");
        std::os::unix::fs::symlink(temp.path(), &alias)?;
        let root = pin_root(&Uri::from_absolute_bytes(alias.as_os_str().as_bytes())?)?;
        let magic = format!("/proc/thread-self/fd/{}", root.as_raw_fd());
        assert!(
            pin_root(&Uri::from_absolute_bytes(magic.as_bytes())?).is_err(),
            "user-supplied magic link accepted as a watch root"
        );
        Ok(())
    }

    fn record(wd: i32, mask: u32, name: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend(wd.to_ne_bytes());
        bytes.extend(mask.to_ne_bytes());
        bytes.extend(0u32.to_ne_bytes());
        bytes.extend(u32::try_from(name.len()).unwrap_or(0).to_ne_bytes());
        bytes.extend(name);
        bytes
    }
    #[test]
    fn decoder_handles_unaligned_raw_names_overflow_and_terminal_without_loss()
    -> Result<(), VfsError> {
        assert_ne!(MASK & libc::IN_EXCL_UNLINK, 0);
        assert_ne!(MASK & libc::IN_ONLYDIR, 0);
        let mut records = record(4, libc::IN_CREATE, b"a-\xff\0");
        records.extend(record(-1, libc::IN_Q_OVERFLOW, b""));
        records.extend(record(4, libc::IN_IGNORED, b""));
        let decoded = decode(&records, 4)?;
        assert_eq!(decoded.event, Some(WatchEvent::Overflow));
        assert_eq!(
            decoded.after_overflow,
            Some(WatchEvent::Rescan { reason: RescanReason::Invalidated })
        );
        assert!(decode(&records[..15], 4).is_err(), "a record shorter than the header is refused");
        assert!(
            decode(&record(4, libc::IN_CREATE, b"x\0")[..17], 4).is_err(),
            "a record truncated inside the name is refused"
        );
        assert!(
            decode(&record(5, libc::IN_CREATE, b""), 4).is_err(),
            "an unterminated name is refused"
        );
        assert_eq!(decode(&[], 4)?.event, None);
        Ok(())
    }
    #[tokio::test(start_paused = true)]
    async fn exhausted_instance_budget_selects_real_polling_and_errno_policy_is_explicit()
    -> Result<(), Box<dyn std::error::Error>> {
        use hics_fm_vfs::{PollState, WatchMechanism};
        use std::os::unix::ffi::OsStrExt;
        let temp = tempfile::tempdir()?;
        let uri = Uri::from_absolute_bytes(temp.path().as_os_str().as_bytes())?;
        // A fresh ext4 directory may keep the same timestamp on first insertion.
        // This case specifically exercises the changed-stamp fast path.
        std::fs::File::open(temp.path())?.set_modified(std::time::SystemTime::UNIX_EPOCH)?;
        let pool = read_limits(|_| Some("1024".into())).instances;
        let held = pool.clone().try_acquire_many_owned(64)?;
        assert_eq!(pool.available_permits(), 0);
        let mut stream = watch_with_budget(
            uri.clone(),
            WatchMode::Shallow,
            OpContext::new(DirGeneration(1)),
            pool.clone(),
        )
        .await?;
        assert_eq!(stream.mechanism(), WatchMechanism::Polling);
        std::fs::write(temp.path().join("after-budget-exhaustion"), b"data")?;
        stream.set_poll_state(PollState::Active);
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(3), stream.next_event()).await??,
            Some(WatchEvent::Rescan { reason: RescanReason::Changed })
        );
        drop(held);
        assert_eq!(pool.available_permits(), 64);
        for errno in
            [libc::ENOSPC, libc::EMFILE, libc::ENFILE, libc::ENOMEM, libc::ENOSYS, libc::EOPNOTSUPP]
        {
            assert!(
                fallback_error(&VfsError::from_io(io::Error::from_raw_os_error(errno), &uri)),
                "errno {errno} exhausts the instance budget and must select polling"
            );
        }
        assert!(!fallback_error(&VfsError::Cancelled), "cancellation must not select polling");
        assert!(
            !fallback_error(&VfsError::from_io(io::Error::from_raw_os_error(libc::EACCES), &uri)),
            "a permission error must be reported, not silently downgraded to polling"
        );
        Ok(())
    }
    #[tokio::test(start_paused = true)]
    async fn real_burst_coalesces_raw_path_and_drop_has_no_producer_task()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join(std::ffi::OsStr::from_bytes(b"raw-\xff\n"));
        std::fs::create_dir(&path)?;
        let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
        let mut watch =
            LocalBackend.watch(&uri, WatchMode::Shallow, OpContext::new(DirGeneration(1))).await?;
        for index in 0..100 {
            std::fs::write(path.join(format!("file-{index}")), b"data")?;
        }
        let start = Instant::now();
        let event = tokio::time::timeout(Duration::from_secs(3), watch.next_event()).await??;
        assert_eq!(event, Some(WatchEvent::Rescan { reason: RescanReason::Changed }));
        assert!(start.elapsed() >= WINDOW, "the first event must wait for the debounce window");
        assert!(start.elapsed() <= WINDOW + Duration::from_millis(1), "missed debounce deadline");
        assert!(
            tokio::time::timeout(Duration::from_millis(30), watch.next_event()).await.is_err(),
            "idle watcher returned before the 30 ms deadline"
        );
        drop(watch);
        Ok(())
    }
    #[tokio::test(start_paused = true)]
    async fn independent_watch_ids_survive_fallback() -> Result<(), Box<dyn std::error::Error>> {
        use hics_fm_vfs::{VfsBackend, WatchMechanism};
        let dir = tempfile::tempdir()?;
        let child = dir.path().join("private-watch-name");
        std::fs::create_dir(&child)?;
        let target = Uri::from_absolute_bytes(child.as_os_str().as_bytes())?;
        let backend: &dyn VfsBackend = &LocalBackend;
        assert!(backend.watcher().is_some(), "local backend did not expose a watcher");
        let start =
            || backend.observe(&target, WatchMode::DirtyOnly, OpContext::new(DirGeneration(1)));
        let mut first = start().await?;
        let second = start().await?;
        let id = first.watch_id().ok_or("no watch ID")?;
        assert_ne!(id, second.watch_id().ok_or("no second watch ID")?);
        assert_eq!(first.mechanism(), WatchMechanism::Inotify);
        std::fs::remove_dir(&child)?;
        assert_eq!(
            hics_fm_test_fs::disk_guard!(Duration::from_secs(3), first.next_event()).await??,
            Some(WatchEvent::Rescan { reason: RescanReason::Invalidated })
        );
        assert_eq!(first.mechanism(), WatchMechanism::Polling);
        assert_eq!(first.watch_id(), Some(id));
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn deletion_releases_the_only_native_slot_before_polling_is_dropped()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("watched");
        let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
        let slots = Arc::new(Semaphore::new(1));
        let mut survivors = Vec::new();
        for generation in 0..32 {
            std::fs::create_dir(&path)?;
            let mut watch = watch_with_budget(
                uri.clone(),
                WatchMode::Shallow,
                OpContext::new(DirGeneration(generation)),
                slots.clone(),
            )
            .await?;
            assert_eq!(watch.mechanism(), hics_fm_vfs::WatchMechanism::Inotify);
            assert_eq!(slots.available_permits(), 0);
            std::fs::remove_dir(&path)?;
            assert_eq!(
                hics_fm_test_fs::disk_guard!(Duration::from_secs(3), watch.next_event()).await??,
                Some(WatchEvent::Rescan { reason: RescanReason::Invalidated })
            );
            assert_eq!(watch.mechanism(), hics_fm_vfs::WatchMechanism::Polling);
            assert_eq!(slots.available_permits(), 1, "leaked slot on cycle {generation}");
            survivors.push(watch);
        }
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn deletion_cancellation_and_deadline_are_explicit()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("watched");
        std::fs::create_dir(&path)?;
        let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
        let context = OpContext::new(DirGeneration(1));
        let mut watch = LocalBackend.watch(&uri, WatchMode::DirtyOnly, context.clone()).await?;
        context.cancellation.cancel();
        assert!(
            matches!(watch.next_event().await, Err(VfsError::Cancelled)),
            "a cancelled watch must report Cancelled"
        );
        drop(watch);
        let mut expired = OpContext::new(DirGeneration(2));
        expired.deadline = Some(std::time::Instant::now());
        assert!(
            matches!(
                LocalBackend.watch(&uri, WatchMode::Shallow, expired).await,
                Err(VfsError::Timeout)
            ),
            "an expired deadline must report Timeout instead of watching"
        );
        let mut watch =
            LocalBackend.watch(&uri, WatchMode::Shallow, OpContext::new(DirGeneration(3))).await?;
        std::fs::remove_dir(&path)?;
        assert_eq!(
            hics_fm_test_fs::disk_guard!(Duration::from_secs(3), watch.next_event()).await??,
            Some(WatchEvent::Rescan { reason: RescanReason::Invalidated })
        );
        assert_eq!(watch.mechanism(), hics_fm_vfs::WatchMechanism::Polling);
        std::fs::create_dir(&path)?;
        watch.set_poll_state(hics_fm_vfs::PollState::Active);
        assert_eq!(
            watch.next_event().await?,
            Some(WatchEvent::Rescan { reason: RescanReason::Changed })
        );
        Ok(())
    }

    #[test]
    fn budget_uses_one_pinned_directory_and_rejects_redirects() -> io::Result<()> {
        use std::{fs, os::unix::fs::symlink};
        let root = tempfile::tempdir()?;
        let path = root.path().join("limits");
        fs::create_dir(&path)?;
        fs::write(path.join("max_user_watches"), b"128\n")?;
        fs::write(path.join("max_user_instances"), b"8\n")?;
        fs::write(path.join("max_queued_events"), b"64\n")?;
        let dir = fs::File::open(&path)?;
        let saved = root.path().join("initial");
        fs::rename(&path, &saved)?;
        fs::create_dir(&path)?;
        fs::write(path.join("max_user_instances"), b"32\n")?;
        let from_dir = || read_limits(|key| read_limit(&dir, key).ok());
        let pool = from_dir();
        assert_eq!(pool.instances.available_permits(), 4, "replacement supplied capacity");
        assert_eq!(pool.marks.available_permits(), 64);
        fs::remove_file(saved.join("max_queued_events"))?;
        symlink("max_user_watches", saved.join("max_queued_events"))?;
        assert_eq!(from_dir().instances.available_permits(), 0, "followed a redirected limit");
        fs::remove_file(saved.join("max_queued_events"))?;
        fs::write(saved.join("max_queued_events"), format!("1{:32}", ""))?;
        assert_eq!(from_dir().instances.available_permits(), 0, "accepted an oversized limit");
        Ok(())
    }

    #[test]
    fn mocked_proc_limits_bound_both_pools() {
        for (raw, expected) in [
            (["132", "8", "64"], (66, 4)),
            (["1048576", "4096", "16384"], (65536, 64)),
            (["132", "99", "64"], (66, 49)),
            (["132", "100", "64"], (66, 50)),
            (["132", "127", "64"], (66, 63)),
            (["132", "128", "64"], (66, 64)),
            (["132", "1", "64"], (66, 0)),
            (["bad", "4096", "16384"], (0, 0)),
            (["132", "0", "64"], (66, 0)),
            (["132", "8", "0"], (66, 0)),
        ] {
            let mut keys = Vec::new();
            let pools = read_limits(|name| {
                keys.push(name.to_owned());
                Some(format!("{}\n", raw[keys.len() - 1]))
            });
            assert_eq!(keys, ["max_user_watches", "max_user_instances", "max_queued_events"]);
            assert_eq!(
                (pools.marks.available_permits(), pools.instances.available_permits()),
                expected,
                "proc limits {raw:?}"
            );
        }
    }

    struct Invalidated;
    impl WatchSubscription for Invalidated {
        fn mechanism(&self) -> hics_fm_vfs::WatchMechanism {
            hics_fm_vfs::WatchMechanism::Inotify
        }
        fn next_event(
            &mut self,
        ) -> Pin<Box<dyn Future<Output = Result<Option<WatchEvent>, VfsError>> + Send + Sync + '_>>
        {
            Box::pin(async { Ok(Some(WatchEvent::Rescan { reason: RescanReason::Invalidated })) })
        }
    }
    #[tokio::test(start_paused = true)]
    async fn dropping_receive_during_fallback_registration_preserves_pending_transition()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let target = Uri::from_absolute_bytes(temp.path().as_os_str().as_bytes())?;
        let mut stream = AdaptiveSubscription {
            inner: Some(Box::new(Invalidated)),
            pending_event: None,
            target,
            context: OpContext::new(DirGeneration(1)),
            policy: hics_fm_vfs::PollPolicy::new(std::time::Instant::now()),
        };
        let held = crate::blocking::SLOTS.clone().acquire_many_owned(8).await?;
        let mut receive = stream.next_event();
        std::future::poll_fn(|cx| {
            assert!(
                receive.as_mut().poll(cx).is_pending(),
                "without a blocking slot the receive must stay pending"
            );
            std::task::Poll::Ready(())
        })
        .await;
        drop(receive);
        assert!(stream.inner.is_none(), "the inotify stream is taken while the event is pending");
        assert!(
            stream.pending_event.is_some(),
            "the invalidation is held until it can be delivered"
        );
        stream.set_poll_state(hics_fm_vfs::PollState::Visible);
        stream.touch();
        drop(held);
        let event =
            hics_fm_test_fs::disk_guard!(Duration::from_secs(5), stream.next_event()).await??;
        assert_eq!(event, Some(WatchEvent::Rescan { reason: RescanReason::Invalidated }));
        assert_eq!(stream.mechanism(), hics_fm_vfs::WatchMechanism::Polling);
        assert!(stream.pending_event.is_none(), "the held event was delivered exactly once");
        assert!(stream.inner.is_some(), "the inotify stream is restored after delivery");
        Ok(())
    }
}
