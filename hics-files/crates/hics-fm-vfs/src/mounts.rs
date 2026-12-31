//! Shared Linux mount classification for watch and listing scheduling.
use crate::resolution::proc_file as mount_file;
pub mod lease;
pub use priority::{Foreground, Maintenance};
use std::{
    ffi::OsStr,
    fs::File,
    io::{BufRead, BufReader, Read},
    os::unix::ffi::OsStrExt,
    path::Path,
    sync::{Arc, Mutex},
};

/// Classify using mountinfo without statting a possibly blocked mount point.
mod priority;
mod volume;
pub use volume::{Volume, VolumeKey, pseudo, share_id, uuid_id};

/// Upper bound for individual observations even when the kernel cannot interrupt a syscall.
pub const STAT_LIMIT: std::time::Duration = std::time::Duration::from_secs(4);
/// Bound the first listing response from a user-space mount.
pub const FIRST_BATCH: std::time::Duration = std::time::Duration::from_secs(5);
/// Foreground attribute revalidation interval for remote volumes.
pub const ACTIVE_TTL: std::time::Duration = std::time::Duration::from_secs(5);
/// Background attribute revalidation interval.
pub const BACKGROUND_TTL: std::time::Duration = std::time::Duration::from_secs(30);
const MAX_MOUNT_TABLE: u64 = 8 * 1024 * 1024;
static ISSUES: std::sync::Mutex<std::collections::BTreeMap<u64, MountIssue>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());
static CACHE: Mutex<Cache> =
    Mutex::new(Cache { current: None, retired: None, next_proc_read: None });
static NATIVE: std::sync::OnceLock<Reader> = std::sync::OnceLock::new();
static MOUNT_WATCH: std::sync::OnceLock<MountWatch> = std::sync::OnceLock::new();
static EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static REMOVALS: std::sync::LazyLock<tokio::sync::broadcast::Sender<VolumeRemoved>> =
    std::sync::LazyLock::new(|| tokio::sync::broadcast::channel(32).0);

/// Mounted paths with blocking remote directory operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum MountedKind {
    /// Kernel SMB client.
    Smb,
    /// Kernel NFS client.
    Nfs,
    /// User-space file system including the GVfs bridge.
    Fuse,
}

/// Observed volume state, keyed by Linux mount ID, never by server address.
#[derive(Clone, Copy, Eq, PartialEq, Debug)]
#[non_exhaustive]
pub enum MountIssue {
    /// The exported object no longer has a valid file handle.
    Stale,
    /// A userspace filesystem stopped serving requests.
    Disconnected,
}

/// One traversal uses one mountinfo snapshot. A nested local mount masks a
/// remote parent. The snapshot is a scheduling hint, never an identity guard.
#[derive(Default, Clone)]
pub struct MountPlan(Arc<Vec<MountEntry>>, Arc<volume::Records>, Arc<Vec<std::path::PathBuf>>);
type MountEntry = (std::path::PathBuf, Option<(MountedKind, u64)>);

struct Snapshot {
    monitor: Monitor,
    plan: MountPlan,
    raw: Arc<[u8]>,
}

// The one-second budget covers procfs reads, including failed attempts.
// Never return a stale plan while waiting for the next permitted read.
struct Cache {
    current: Option<Snapshot>,
    // Retain only the delta baseline across failed reloads, never usable metadata.
    retired: Option<Arc<volume::Records>>,
    next_proc_read: Option<std::time::Instant>,
}

type Reader = fn() -> std::io::Result<Vec<u8>>;
type MountWatch = fn(&File) -> std::io::Result<std::os::fd::OwnedFd>;

#[derive(PartialEq, Eq, Debug)]
enum Change {
    Stable,
    Notification,
    Kernel,
}

struct Monitor {
    file: File,
    watch: Option<std::os::fd::OwnedFd>,
    epoch: u64,
}
/// A previously observed mount disappeared or was replaced.
#[derive(Clone, Debug)]
pub struct VolumeRemoved(pub Volume);

/// A subscription belongs to a single tab and a single mount generation.
pub struct VolumeWatch {
    key: VolumeKey,
    path: std::path::PathBuf,
    events: tokio::sync::broadcast::Receiver<VolumeRemoved>,
}
impl Monitor {
    fn new(task: &File) -> std::io::Result<Self> {
        let epoch = epoch();
        let file = mount_file(task, c"mounts")?;
        // Arm POLLPRI first. Only the local backend can isolate a thread's cwd
        // for the optional inotify hint without changing the caller's cwd.
        let watch = MOUNT_WATCH.get().and_then(|install| install(task).ok());
        Ok(Self { file, watch, epoch })
    }
    fn changed(&self) -> std::io::Result<Change> {
        use rustix::event::{PollFd, PollFlags, Timespec, poll};
        let watch = match &self.watch {
            Some(fd) => PollFd::new(fd, PollFlags::IN),
            None => PollFd::new(&self.file, PollFlags::empty()),
        };
        let mut events = [PollFd::new(&self.file, PollFlags::PRI), watch];
        poll(&mut events, Some(&Timespec { tv_sec: 0, tv_nsec: 0 }))?;
        // POLLPRI confirms the kernel namespace changed. A D-Bus or
        // inotify hint alone may precede the change and needs coalescing.
        Ok(change(
            events[0].revents().contains(PollFlags::PRI),
            self.epoch != epoch() || events.iter().any(|e| !e.revents().is_empty()),
        ))
    }
}

// F5 tests both endpoints against every mount. Reject disjoint absolute
// prefixes without constructing two component iterators per unrelated row.
// A slash or dot can introduce a skipped component, so defer to Path then.
fn under(path: &Path, point: &Path) -> bool {
    if let ([b'/', a, ..], [b'/', b, ..]) =
        (path.as_os_str().as_bytes(), point.as_os_str().as_bytes())
        && a != b
        && !matches!(a, b'/' | b'.')
        && !matches!(b, b'/' | b'.')
    {
        return false;
    }
    path.starts_with(point)
}

impl MountPlan {
    /// Check the entire mount chain, and optionally nested mounts, without
    /// looking up the path. Stacked records cannot prove a local route.
    #[must_use]
    pub fn permits_path(&self, path: &Path, descendants: bool, allowed: fn(&[u8]) -> bool) -> bool {
        let touches =
            |point: &Path| path.starts_with(point) || (descendants && point.starts_with(path));
        self.at(path).is_some()
            && !self.2.iter().any(|point| touches(point))
            && self.1.values().filter(|v| touches(&v.point)).all(|v| allowed(&v.key.filesystem))
    }

    /// Only resolve a unique visible mount of the given filesystem and root.
    /// This is a discovery hint. Confirm the opened directory's mount before use.
    #[must_use]
    pub fn bookmark_volume(&self, uuid: &str, root: &[u8]) -> Option<&Volume> {
        let mut matches = self
            .1
            .values()
            .filter(|v| v.filesystem_uuid.as_deref() == Some(uuid) && v.key.root == root);
        let only = matches.next()?;
        (matches.next().is_none() && self.at(&only.point)?.key == only.key).then_some(only)
    }

    /// Resolve by kernel row ID, including pseudo mounts for direct paths.
    pub fn volume(&self, id: u64) -> Option<&Volume> {
        self.1.values().find(|row| row.key.mount == id)
    }
    /// Return the deepest unambiguous prefix. A stacked mount cannot be
    /// resolved by record order or mount ID. Do not guess which layer is
    /// visible, even for a descendant that may belong to a hidden layer.
    pub fn at(&self, path: &Path) -> Option<&Volume> {
        if self.2.iter().any(|point| under(path, point)) {
            return None;
        }
        self.1
            .values()
            .filter(|row| under(path, &row.point))
            .max_by_key(|row| row.point.as_os_str().len())
    }

    /// Keep one absolute budget across staging, retries and publication.
    /// Never abandon a mutation future: only its owner can report a late receipt.
    #[must_use]
    pub fn copy_context(
        &self,
        source: &hics_fm_core::Uri,
        target: &hics_fm_core::Uri,
        parent: &crate::OpContext,
    ) -> crate::OpContext {
        let mut child = parent.child();
        if [source, target]
            .iter()
            .any(|uri| matches!(self.lookup(uri), Some((MountedKind::Nfs, _))))
        {
            let limit = std::time::Instant::now() + std::time::Duration::from_secs(30);
            child.deadline = Some(child.deadline.map_or(limit, |end| end.min(limit)));
        }
        child
    }

    /// # Errors: returns an error when the operation fails.
    /// Bound a read-only preflight request on NFS. Dropping a blocked
    /// syscall's waiter does not unmount a volume or undo a published write.
    pub async fn preflight<T, F: Future<Output = Result<T, crate::VfsError>>>(
        &self,
        uri: &hics_fm_core::Uri,
        parent: &crate::OpContext,
        run: impl FnOnce(crate::OpContext) -> F,
    ) -> Result<T, crate::VfsError> {
        let mut context = parent.child();
        if !matches!(self.lookup(uri), Some((MountedKind::Nfs, _))) {
            return run(context).await;
        }
        let limit = std::time::Instant::now() + std::time::Duration::from_secs(30);
        let end = context.deadline.map_or(limit, |d| d.min(limit));
        context.deadline = Some(end);
        context.check()?;
        let _cancel = context.cancellation.clone().drop_guard();
        tokio::select! {
            biased;
            _=parent.cancellation.cancelled()=>Err(crate::VfsError::Cancelled),
            _=tokio::time::sleep_until(end.into())=>Err(crate::VfsError::Timeout),
            result=run(context)=>result,
        }
    }

    fn read(file: impl Read) -> std::io::Result<Self> {
        let mut mounts = Vec::new();
        let uuid = volume::uuids();
        let mut records = volume::Records::new();
        // Keep the parsed plan bounded independently of raw table size.
        let mut budget = 32_usize * 1024 * 1024;
        for line in BufReader::new(file.take(8 * 1024 * 1024)).split(b'\n') {
            let line = line?;
            budget = budget
                .checked_sub(1536 + 4 * line.len())
                .ok_or_else(|| std::io::Error::other("mount plan memory budget exceeded"))?;
            let Some((path, kind)) = mount_record(&line) else { continue };
            let Some(id) = line
                .split(|c| *c == b' ')
                .next()
                .and_then(|raw| std::str::from_utf8(raw).ok())
                .and_then(|s| s.parse().ok())
            else {
                continue;
            };
            if let Some(record) = volume::record(&line, &uuid) {
                records.insert(record.key.clone(), record);
            }
            mounts.push((path, kind.map(|k| (k, id))));
        }
        // Precompute ambiguous prefixes once per snapshot. Keep the hot
        // lookup allocation-free and retain both records for fd lookups.
        let mut seen = std::collections::BTreeSet::new();
        let mut stacked = Vec::new();
        for (point, _) in &mounts {
            if !seen.insert(point) {
                stacked.push(point.clone());
            }
        }
        Ok(Self(Arc::new(mounts), Arc::new(records), Arc::new(stacked)))
    }
    /// Read mount metadata off the runtime thread.
    pub async fn load() -> Self {
        Self::try_load().await.unwrap_or_default()
    }

    /// Load a mount snapshot without concealing monitor or worker failures.
    ///
    /// # Errors
    /// Returns an error when the worker or the underlying snapshot reader fails.
    pub async fn try_load() -> std::io::Result<Self> {
        // Avoid filling the blocking pool with waiters during a mount storm.
        // Transfer the permit into the worker so cancelling a waiter cannot
        // admit a second worker before the original one has finished.
        static READERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        let permit = READERS.acquire().await.map_err(std::io::Error::other)?;
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            cached_plan()
        })
        .await
        .map_err(std::io::Error::other)?
    }
    /// Automatic thumbnails must not trigger remote or user-space I/O.
    #[must_use]
    pub fn allows_automatic_thumbnail(&self, uri: &hics_fm_core::Uri) -> bool {
        let path = Path::new(OsStr::from_bytes(uri.local_bytes()));
        !self.0.is_empty()
            && !path.components().any(|part| part == std::path::Component::ParentDir)
            && !self.2.iter().any(|point| path.starts_with(point))
            && self.lookup(uri).is_none()
    }

    /// Return the most specific volume and its current Linux mount ID.
    #[must_use]
    pub fn lookup(&self, uri: &hics_fm_core::Uri) -> Option<(MountedKind, u64)> {
        let path = Path::new(OsStr::from_bytes(uri.local_bytes()));
        self.0
            .iter()
            .filter(|(mount, _)| under(path, mount))
            .max_by_key(|(mount, _)| mount.as_os_str().len())
            .and_then(|(_, volume)| *volume)
    }
}
impl VolumeWatch {
    /// Subscribe before reading the plan, avoiding a missed detach during setup.
    pub async fn subscribe(uri: &hics_fm_core::Uri) -> Option<Self> {
        let events = removals();
        let path = std::path::PathBuf::from(OsStr::from_bytes(uri.try_local_bytes()?));
        let key = MountPlan::load().await.at(&path)?.key.clone();
        Some(Self { key, path, events })
    }
    /// Ignore unrelated detachments. On lag compare against the latest snapshot.
    pub async fn detached(&mut self) {
        loop {
            match self.events.recv().await {
                Ok(v) if v.0.key == self.key => return,
                Ok(_) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                    if MountPlan::load().await.at(&self.path).map(|v| &v.key) != Some(&self.key) {
                        return;
                    }
                },
                Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
            }
        }
    }
}
/// Decode kernel mountinfo field escapes, preserving non-UTF8 bytes.
pub fn unescape(mut bytes: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(bytes.len());
    while let Some((&byte, rest)) = bytes.split_first() {
        bytes = rest;
        if byte == b'\\' {
            let (octal, tail) = bytes.split_at_checked(3)?;
            out.push(match octal {
                b"040" => b' ',
                b"011" => b'\t',
                b"012" => b'\n',
                b"134" => b'\\',
                _ => return None,
            });
            bytes = tail;
        } else {
            out.push(byte);
        }
    }
    Some(out)
}

/// Both nodev and block-backed FUSE mounts depend on a userspace daemon.
#[must_use]
pub fn is_fuse(fs: &[u8]) -> bool {
    matches!(fs, b"fuse" | b"fuseblk") || fs.starts_with(b"fuse.") || fs.starts_with(b"fuseblk.")
}

fn mount_record(line: &[u8]) -> Option<(std::path::PathBuf, Option<MountedKind>)> {
    let mut fields = line.split(|b| *b == b' ');
    let mount = unescape(fields.nth(4)?)?;
    fields.find(|f| *f == b"-")?;
    let kind = match fields.next()? {
        b"cifs" | b"smb3" => Some(MountedKind::Smb),
        b"nfs" | b"nfs4" => Some(MountedKind::Nfs),
        fs if is_fuse(fs) => Some(MountedKind::Fuse),
        _ => None,
    };
    Some((Path::new(OsStr::from_bytes(&mount)).to_owned(), kind))
}
/// Mark the failing mount until a successful fresh probe.
pub fn mark(id: u64, issue: Option<MountIssue>) {
    let mut map = ISSUES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(issue) = issue {
        if map.len() >= 256 && !map.contains_key(&id) {
            map.pop_first();
        }
        map.insert(id, issue);
    } else {
        map.remove(&id);
    }
}
/// Get the last unresolved issue of a volume.
pub fn issue(id: u64) -> Option<MountIssue> {
    ISSUES.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&id).copied()
}

/// Resolve on the blocking pool. A mount type is only a scheduling hint.
pub async fn listing_kind(uri: &hics_fm_core::Uri) -> Option<MountedKind> {
    listing_mount(uri).await.map(|(kind, _)| kind)
}

/// Return the classification and mount ID in one mountinfo traversal.
pub async fn listing_mount(uri: &hics_fm_core::Uri) -> Option<(MountedKind, u64)> {
    MountPlan::load().await.lookup(uri)
}

fn wait_for_read(deadline: std::time::Instant) -> std::io::Result<()> {
    // Only the elected blocking reader waits. Use a monotonic deadline so
    // signals cannot shorten the interval or restart the entire timeout.
    use rustix::event::{Timespec, poll};
    while let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) {
        let timeout = Timespec::try_from(left).map_err(std::io::Error::other)?;
        match poll(&mut [], Some(&timeout)) {
            Ok(_) | Err(rustix::io::Errno::INTR) => {},
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}
/// Register the mountinfo observer before the first snapshot. The observer
/// receives the verified proc task directory, never a path to resolve again.
pub fn install_mount_watch(install: MountWatch) {
    if MOUNT_WATCH.set(install).is_ok() {
        // A snapshot taken before backend startup must acquire the observer too.
        EPOCH.fetch_add(1, std::sync::atomic::Ordering::Release);
    }
}

/// Wire the local backend before workers start. Only the first registration is used.
pub fn install_reader(reader: Reader) {
    NATIVE.get_or_init(|| reader);
}
static CHANGES: std::sync::LazyLock<tokio::sync::watch::Sender<()>> =
    std::sync::LazyLock::new(|| tokio::sync::watch::channel(()).0);

/// Coalesced namespace and device notifications. Subscribe before taking a snapshot.
pub fn changes() -> tokio::sync::watch::Receiver<()> {
    CHANGES.subscribe()
}

/// Invalidate without blocking the D-Bus dispatcher on filesystem access.
pub fn invalidate() {
    discard_observations();
    EPOCH.fetch_add(1, std::sync::atomic::Ordering::Release);
    CHANGES.send_replace(());
}
// These IDs are reusable. A failed reload must not keep an old mount's
// failure attached to its successor until the next successful snapshot.
fn discard_observations() {
    ISSUES.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
    crate::view_cache::invalidate();
}

fn epoch() -> u64 {
    EPOCH.load(std::sync::atomic::Ordering::Acquire)
}

fn change(kernel: bool, notified: bool) -> Change {
    if kernel {
        Change::Kernel
    } else if notified {
        Change::Notification
    } else {
        Change::Stable
    }
}
fn table(
    cache: &mut Cache,
    native: Option<Reader>,
    procfs: impl FnOnce() -> std::io::Result<Vec<u8>>,
) -> std::io::Result<Vec<u8>> {
    if let Some(reader) = native
        && let Ok(bytes) = reader()
    {
        return Ok(bytes);
    }
    if let Some(deadline) = cache.next_proc_read {
        wait_for_read(deadline)?;
    }
    let bytes = procfs();
    cache.next_proc_read = Some(std::time::Instant::now() + std::time::Duration::from_secs(1));
    bytes
}

/// Fresh poll generation for the namespace listener or a single trash lookup.
/// # Errors
/// Returns the lookup error if the proc task or its table cannot be pinned.
pub fn open_mounts() -> std::io::Result<File> {
    mount_file(&crate::resolution::proc_directory(c"self")?, c"mounts")
}

/// Read a complete mounts table without following the global procfs alias.
/// # Errors
/// Rejects an incomplete or oversized table before any mount is selected.
pub fn read_mounts() -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    open_mounts()?.take(MAX_MOUNT_TABLE + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_MOUNT_TABLE || !bytes.ends_with(b"\n") {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}

fn read_procfs(task: &File) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    mount_file(task, c"mountinfo")?.take(MAX_MOUNT_TABLE + 1).read_to_end(&mut bytes)?;
    Ok(bytes)
}
/// Observe losses from completed mount snapshots. A lagged consumer must reload.
pub fn removals() -> tokio::sync::broadcast::Receiver<VolumeRemoved> {
    REMOVALS.subscribe()
}

fn snapshot<T>(select: impl FnOnce(&Snapshot) -> T) -> std::io::Result<T> {
    let mut cache = CACHE.lock().unwrap_or_else(|error| {
        // Poll may already have consumed the generation change. Force a fresh
        // snapshot while preserving the rate limit and removal baseline.
        let mut cache = error.into_inner();
        if let Some(previous) = cache.current.take() {
            cache.retired = Some(previous.plan.1);
        }
        discard_observations();
        CACHE.clear_poison();
        cache
    });
    if let Some(current) = cache.current.as_ref() {
        match current.monitor.changed() {
            Ok(Change::Stable) => return Ok(select(current)),
            Ok(Change::Kernel) => {},
            Ok(Change::Notification) | Err(_) => {
                wait_for_read(std::time::Instant::now() + std::time::Duration::from_millis(100))?;
            },
        }
    }
    // A poll consumes the event. Never reuse that generation after a failed reload.
    if let Some(previous) = cache.current.take() {
        cache.retired = Some(previous.plan.1);
        discard_observations();
    }
    for _ in 0..3 {
        // Keep a single anchor for this generation. The native reader can
        // satisfy the request without ever opening the fallback table.
        let task = crate::resolution::proc_directory(c"self")?;
        let monitor = Monitor::new(&task)?;
        let bytes = table(&mut cache, NATIVE.get().copied(), || read_procfs(&task))?;
        if bytes.len() as u64 > MAX_MOUNT_TABLE || !bytes.ends_with(b"\n") {
            return Err(std::io::Error::other("incomplete mount table"));
        }
        let plan = MountPlan::read(bytes.as_slice())?;
        if monitor.changed()? == Change::Stable {
            if let Some(old) = cache.retired.take() {
                for (key, v) in old.iter() {
                    if !plan.1.contains_key(key) {
                        let _receivers = REMOVALS.send(VolumeRemoved(v.clone()));
                    }
                }
            }
            ISSUES.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
            return Ok(select(cache.current.insert(Snapshot { monitor, plan, raw: bytes.into() })));
        }
    }
    Err(std::io::Error::other("unstable mount table"))
}

/// # Errors: returns an error when the operation fails.
/// Read the cached generation from a blocking worker.
pub fn cached_plan() -> std::io::Result<MountPlan> {
    snapshot(|s| s.plan.clone())
}

/// # Errors: returns an error when the operation fails.
/// Blocking storage-worker access to the same event-validated generation.
/// Contains private mount options. Never log this buffer or send it to the UI.
pub fn mountinfo_bytes() -> Result<Arc<[u8]>, crate::VfsError> {
    snapshot(|s| s.raw.clone()).map_err(|_| crate::VfsError::BackendUnavailable {
        scheme: "file".into(),
        reason: "mount_table_unavailable",
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn mounted_kind(line: &[u8], path: &Path) -> Option<(usize, Option<MountedKind>)> {
        let (mount, kind) = mount_record(line)?;
        path.starts_with(&mount).then_some((mount.as_os_str().len(), kind))
    }
    #[test]
    fn bookmark_volume_requires_unique_uuid_and_root() -> std::io::Result<()> {
        let mut plan = MountPlan::read(
            b"12 0 8:1 / /old rw - ext4 disk rw\n13 0 8:2 / /new rw - ext4 other rw\n".as_slice(),
        )?;
        for vol in std::sync::Arc::make_mut(&mut plan.1).values_mut() {
            vol.filesystem_uuid =
                Some(if vol.key.mount == 12 { "replacement" } else { "original" }.into());
        }
        assert_eq!(
            plan.bookmark_volume("original", b"/").map(|v| v.point.as_path()),
            Some(Path::new("/new")),
            "must follow UUID"
        );
        assert!(plan.bookmark_volume("original", b"/other").is_none(), "wrong subvolume");
        for vol in std::sync::Arc::make_mut(&mut plan.1).values_mut() {
            vol.filesystem_uuid = Some("original".into());
        }
        assert!(plan.bookmark_volume("original", b"/").is_none(), "ambiguous UUID");
        Ok(())
    }
    #[test]
    fn nfs_copy_deadline_covers_either_endpoint() -> Result<(), Box<dyn std::error::Error>> {
        let plan = MountPlan::read(b"12 0 0:1 / /share rw - nfs4 server:/ rw,hard\n13 0 0:2 / /share/cache rw - ext4 disk rw\n".as_slice())?;
        let remote = hics_fm_core::Uri::parse("file:///share/data")?;
        let local = hics_fm_core::Uri::parse("file:///share/cache/data")?;
        let mut parent = crate::OpContext::new(hics_fm_core::DirGeneration(1));
        assert!(
            plan.copy_context(&local, &local, &parent).deadline.is_none(),
            "local submount {local} inherited an NFS deadline"
        );
        for (src, dst) in [(&local, &remote), (&remote, &local)] {
            let now = std::time::Instant::now();
            let child = plan.copy_context(src, dst, &parent);
            assert!(
                child.deadline.is_some_and(|end| end >= now + std::time::Duration::from_secs(30)
                    && end <= std::time::Instant::now() + std::time::Duration::from_secs(30)),
                "NFS {src} to {dst} must use a 30s budget, got {:?}",
                child.deadline
            );
            assert_eq!(child.child().deadline, child.deadline);
        }
        parent.deadline = Some(std::time::Instant::now());
        let child = plan.copy_context(&remote, &local, &parent);
        assert!(
            matches!(child.blocking_copy_step(), Err(crate::VfsError::Timeout)),
            "expired NFS deadline did not stop the copy"
        );
        parent.cancellation.cancel();
        assert!(
            matches!(child.check(), Err(crate::VfsError::Cancelled)),
            "parent cancellation did not reach the NFS child"
        );
        Ok(())
    }

    #[test]
    fn remote_thumbnail_policy() -> Result<(), Box<dyn std::error::Error>> {
        let uri = |s| hics_fm_core::Uri::from_absolute_bytes(s);
        let remote = uri(b"/share/item")?;
        assert!(
            !MountPlan::default().allows_automatic_thumbnail(&remote),
            "missing mount map admitted a thumbnail"
        );
        for kind in
            ["fuse", "fuseblk", "fuseblk.ntfs", "fuse.sshfs", "nfs4", "cifs", "fuse.gvfsd-fuse"]
        {
            let mount = format!(
                "12 0 0:1 / /share rw - {kind} server rw\n13 0 0:2 / /share/cache rw - ext4 disk rw\n"
            );
            let plan = MountPlan::read(mount.as_bytes())?;
            assert!(!plan.allows_automatic_thumbnail(&remote), "{kind}");
            assert!(
                plan.allows_automatic_thumbnail(&uri(b"/share/cache/item")?),
                "nested local mount masked by {kind}"
            );
        }
        Ok(())
    }

    #[test]
    fn stacked_mount_never_uses_record_order() -> std::io::Result<()> {
        let local = "13 0 0:2 / /share rw - ext4 disk rw\n";
        let remote = "12 0 0:1 / /share rw - nfs server:/ rw\n";
        let child = "14 13 0:3 / /share/cache rw - ext4 disk rw\n";
        for rows in [[local, remote, child], [remote, local, child]] {
            let plan = MountPlan::read(rows.concat().as_bytes())?;
            assert_eq!(plan.1.len(), 3, "all stacked rows must be parsed");
            for path in ["/share", "/share/file", "/share/cache/file"] {
                assert!(plan.at(Path::new(path)).is_none(), "ambiguous prefix for {path}");
                let uri = hics_fm_core::Uri::from_absolute_bytes(path.as_bytes())
                    .map_err(std::io::Error::other)?;
                assert!(
                    !plan.allows_automatic_thumbnail(&uri),
                    "no speculative thumbnail through {path}"
                );
            }
            assert!(plan.volume(12).is_some(), "descriptor lookup remains available");
        }
        Ok(())
    }

    #[test]
    fn local_submount_does_not_join_parent_queue() -> Result<(), Box<dyn std::error::Error>> {
        let data =
            b"12 0 0:1 / /share rw - cifs server rw\n13 0 0:2 / /share/cache rw - ext4 disk rw\n";
        let plan = MountPlan::read(data.as_slice())?;
        let uri = |s| hics_fm_core::Uri::from_absolute_bytes(s);
        assert_eq!(plan.lookup(&uri(b"/share/cache/file")?), None);
        assert!(plan.allows_automatic_thumbnail(&uri(b"/share/cache/file")?), "local child");
        assert!(
            !plan.allows_automatic_thumbnail(&uri(b"/share/cache/../file")?),
            "parent traversal can leave the local child"
        );
        assert_eq!(plan.lookup(&uri(b"/share/cache2/file")?), Some((MountedKind::Smb, 12)));
        Ok(())
    }
    #[test]
    fn mount_tables_use_one_proc_task_and_refuse_redirects() -> std::io::Result<()> {
        let task = crate::resolution::proc_directory(c"self")?;
        let mounts = super::read_mounts()?;
        assert!(mounts.ends_with(b"\n"), "incomplete mounts table");
        let monitor = Monitor::new(&task)?;
        let bytes = read_procfs(&task)?;
        assert!(
            bytes.ends_with(b"\n") && bytes.len() as u64 <= MAX_MOUNT_TABLE,
            "incomplete table"
        );
        assert!(!MountPlan::read(bytes.as_slice())?.0.is_empty(), "empty mount table");
        assert_eq!(rustix::fs::fstatfs(&monitor.file)?.f_type, libc::PROC_SUPER_MAGIC);
        for (name, code) in [(c"cwd", libc::ELOOP), (c"not-a-mount-table", libc::ENOENT)] {
            assert_eq!(mount_file(&task, name).err().and_then(|e| e.raw_os_error()), Some(code));
        }
        let no_watch = Monitor { watch: None, epoch: epoch().wrapping_sub(1), ..monitor };
        assert_ne!(no_watch.changed()?, Change::Stable, "lost invalidation without inotify");
        Ok(())
    }

    #[test]
    fn native_refresh_preserves_procfs_throttle() -> std::io::Result<()> {
        use std::time::{Duration, Instant};
        assert_eq!(change(true, true), Change::Kernel);
        assert_eq!(change(false, true), Change::Notification);
        assert_eq!(change(false, false), Change::Stable);
        let mut cache = Cache { current: None, retired: None, next_proc_read: None };
        let start = Instant::now();
        let failed = || Err(std::io::Error::other("test failure"));
        assert!(table(&mut cache, None, failed).is_err(), "lost procfs read failure");
        let deadline = cache.next_proc_read.ok_or_else(|| std::io::Error::other("no deadline"))?;
        assert!(deadline >= start + Duration::from_secs(1), "failed read did not consume budget");
        assert_eq!(table(&mut cache, Some(|| Ok(vec![1])), failed)?, [1]);
        assert_eq!(cache.next_proc_read, Some(deadline));
        table(&mut cache, Some(failed), || {
            assert!(Instant::now() >= deadline, "fallback ran before the procfs deadline");
            Ok(Vec::new())
        })?;
        Ok(())
    }

    #[test]
    fn mount_prefix_matches_path_components_for_raw_and_redundant_paths() {
        let cases: &[&[u8]] = &[
            b"",
            b"/",
            b"//",
            b"/.",
            b"/./mnt",
            b"//mnt",
            b"/mnt",
            b"/mnt2",
            b"/mnt//a",
            b"/mnt/./a",
            b"/mnt/a",
            b"/mnt/../a",
            b"/dev",
            b"/.hidden",
            b"mnt",
            b"./mnt",
            b"/\xff",
            b"/\xff/x",
            b"/\xfe",
        ];
        for raw in cases {
            for prefix in cases {
                let path = Path::new(OsStr::from_bytes(raw));
                let point = Path::new(OsStr::from_bytes(prefix));
                assert_eq!(
                    under(path, point),
                    path.starts_with(point),
                    "mount classification mismatch for {path:?} under {point:?}"
                );
            }
        }
    }

    #[test]
    fn mounted_path_uses_component_boundaries() {
        let line = br"2 0 0:1 / /mnt/team\040files rw - nfs4 server:/ rw";
        assert_eq!(
            mounted_kind(line, Path::new("/mnt/team files/a")),
            Some((15, Some(MountedKind::Nfs)))
        );
        assert_eq!(mounted_kind(line, Path::new("/mnt/team files2/a")), None);
        assert_eq!(
            mounted_kind(b"3 0 0:1 / /mnt rw - fuse.sshfs peer rw", Path::new("/mnt/a")),
            Some((4, Some(MountedKind::Fuse)))
        );
        assert_eq!(
            mounted_kind(b"3 0 0:1 / /mnt/a rw - ext4 local rw", Path::new("/mnt/a")),
            Some((6, None))
        );
    }
    mod escape {
        #[test]
        fn mount_fields_are_decoded_once_without_text_conversion() {
            for (field, expected) in [
                (&br"dir\040one"[..], &b"dir one"[..]),
                (br"dir\011one", b"dir\tone"),
                (br"dir\012one", b"dir\none"),
                (br"\134040", br"\040"),
                (b"a\xff\\134", b"a\xff\\"),
            ] {
                assert_eq!(
                    super::super::unescape(field).as_deref(),
                    Some(expected),
                    "mountinfo field {field:?}"
                );
            }
            for broken in [&br"x\0"[..], br"x\00", br"x\000", br"x\777"] {
                assert_eq!(
                    super::super::unescape(broken),
                    None,
                    "unrecognized mountinfo escape {broken:?}"
                );
            }
        }
    }

    #[test]
    fn mount_cache_stable_lookup_loop() -> std::io::Result<()> {
        let mut first = cached_plan()?;
        assert!(!first.0.is_empty(), "expected at least the namespace root mount");
        let mut reused = 0;
        for _ in 0..10_000 {
            let next = cached_plan()?;
            if Arc::ptr_eq(&first.0, &next.0) {
                reused += 1;
            }
            first = next;
        }
        // A concurrent mount is legal. Only require some sharing across calls.
        assert!(reused > 0, "none of the 10000 consecutive lookups shared a snapshot");
        Ok(())
    }
}
