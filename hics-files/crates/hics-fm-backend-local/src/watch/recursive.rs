//! One watch queue per tree. A fresh enumeration follows topology changes and
//! overflow. Registration precedes enumeration, so changes during that pass
//! are either in the subsequent full rescan or queued on the new descriptors.
use super::*;
use hics_fm_vfs::{PollPolicy, PollState, WatchMechanism};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    os::unix::fs::MetadataExt,
    time::Instant as Clock,
};

pub(super) fn limit(max: usize) -> usize {
    (max / 2).min(65536)
}

pub(super) fn reserve() -> Option<OwnedSemaphorePermit> {
    BUDGET.get()?.marks.clone().try_acquire_owned().ok()
}

#[derive(Clone)]
struct Plan {
    root: Uri,
    slots: Arc<Semaphore>,
    depth: u8,
    budget: usize,
}

#[derive(PartialEq, Eq)]
struct Stamp {
    modified: (i64, i64),
    changed: (i64, i64),
    size: u64,
}
impl From<&fs::Metadata> for Stamp {
    fn from(m: &fs::Metadata) -> Self {
        Self {
            modified: (m.mtime(), m.mtime_nsec()),
            changed: (m.ctime(), m.ctime_nsec()),
            size: m.size(),
        }
    }
}

// Preorder, retaining only fallback nodes and their ancestors. A tick opens
// one component at a time, has O(depth) live descriptors and never calls readdir.
struct Probe {
    depth: u8,
    name: CString,
    key: (u64, u64),
    stamp: Option<Stamp>,
}

fn probe_changes(plan: &Plan, cx: &OpContext, nodes: &[Probe]) -> Result<bool, VfsError> {
    let mut stack: Vec<File> = Vec::new();
    let map = |e| VfsError::from_io(e, &plan.root);
    if nodes.is_empty() {
        // A missing root must resume when its name reappears.
        return match crate::namespace::entry(
            plan.root.local_bytes(),
            libc::O_PATH | libc::O_NOFOLLOW,
        ) {
            Ok(_) => Ok(true),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(map(e)),
        };
    }
    for node in nodes {
        cx.check()?;
        stack.truncate(usize::from(node.depth));
        let parent = stack.last();
        let file = match crate::sys::open_at(
            parent,
            &node.name,
            libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW,
            0,
        ) {
            Ok(fd) => File::from(fd),
            Err(e)
                if matches!(e.raw_os_error(), Some(libc::ENOENT | libc::ENOTDIR | libc::ELOOP)) =>
            {
                return Ok(true);
            },
            Err(e) => return Err(map(e)),
        };
        let m = file.metadata().map_err(map)?;
        if node.key != (m.dev(), m.ino())
            || node.stamp.as_ref().is_some_and(|s| *s != Stamp::from(&m))
        {
            return Ok(true);
        }
        stack.push(file);
    }
    Ok(false)
}

#[derive(Default)]
struct Scan {
    native: Option<Native>,
    seen: BTreeSet<(u64, u64)>,
    probes: Vec<Probe>,
}
impl Scan {
    fn mark(&mut self, plan: &Plan, proc: &ProcDirectory, dir: &File) -> Result<(), VfsError> {
        let Some(native) = &mut self.native else { return Ok(()) };
        if native.marks.len() >= plan.budget {
            return Ok(());
        }
        let Some(permit) = reserve() else { return Ok(()) };
        match add(&native.fd, proc, dir, &plan.root) {
            Ok(_) => native.marks.push(permit),
            Err(error) if fallback_error(&error) => (),
            Err(error) => return Err(error),
        }
        Ok(())
    }

    fn visit(
        &mut self,
        plan: &Plan,
        cx: &OpContext,
        proc: Option<&ProcDirectory>,
        parent: Option<&File>,
        name: CString,
        depth: u8,
    ) -> Result<(), VfsError> {
        cx.check()?;
        let map = |e| VfsError::from_io(e, &plan.root);
        // Each component is opened relative to the still-live parent descriptor.
        // Neither symlink children nor a replacement at the old pathname can
        // redirect a descendant lookup while an ancestor is being moved.
        let dir = match crate::sys::open_at(
            parent,
            &name,
            libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_NONBLOCK,
            0,
        ) {
            Ok(fd) => File::from(fd),
            Err(e)
                if e.kind() == io::ErrorKind::NotFound
                    || (depth > 0
                        && matches!(e.raw_os_error(), Some(libc::ENOTDIR | libc::ELOOP))) =>
            {
                return Ok(());
            },
            Err(e) => return Err(map(e)),
        };
        let m = dir.metadata().map_err(map)?;
        let key = (m.dev(), m.ino());
        if self.seen.contains(&key) {
            return Ok(());
        }
        if self.seen.len() >= 1_000_000 {
            return Err(VfsError::InvalidInput(
                "recursive watch exceeds one million directories".into(),
            ));
        }
        self.seen.insert(key);
        let before = self.native.as_ref().map_or(0, |n| n.marks.len());
        if let Some(proc) = proc {
            self.mark(plan, proc, &dir)?;
        }
        let marked = self.native.as_ref().is_some_and(|n| n.marks.len() > before);
        self.probes.push(Probe { depth, name, key, stamp: (!marked).then(|| Stamp::from(&m)) });
        let checkpoint = self.probes.len();
        if depth < plan.depth {
            // The clone shares an offset with our private, newly opened directory.
            // Only inotify needs the proc descriptor path, never child lookup.
            use rustix::fs::{Dir, FileType};
            let entries = Dir::new(dir.try_clone().map_err(map)?).map_err(|e| map(e.into()))?;
            for child in entries {
                cx.check()?;
                let child = child.map_err(|e| map(e.into()))?;
                if matches!(child.file_name().to_bytes(), b"." | b"..") {
                    continue;
                }
                if matches!(child.file_type(), FileType::Directory | FileType::Unknown) {
                    self.visit(
                        plan,
                        cx,
                        proc,
                        Some(&dir),
                        child.file_name().to_owned(),
                        depth + 1,
                    )?;
                }
            }
        }
        if marked && self.probes.len() == checkpoint {
            self.probes.pop();
        }
        Ok(())
    }
}
type Job<T> = Pin<Box<dyn Future<Output = Result<T, VfsError>> + Send + Sync>>;
fn scan(plan: Plan, context: &OpContext) -> Job<Scan> {
    let cx = context.child();
    let stop = cx.cancellation.clone().drop_guard();
    let worker = crate::blocking::run(cx.clone(), move || {
        let mut scan = Scan::default();
        if plan.budget > 0 {
            if let Ok(permit) = plan.slots.clone().try_acquire_owned() {
                match instance(&plan.root) {
                    Ok(fd) => {
                        scan.native =
                            Some(Native { fd, wd: -1, _permit: permit, marks: Vec::new() })
                    },
                    Err(e) if fallback_error(&e) => (),
                    Err(e) => return Err(e),
                }
            }
        }
        let root = CString::new(plan.root.local_bytes())
            .map_err(|_| VfsError::InvalidInput("invalid watch root".into()))?;
        // Validate the procfs anchor once per worker walk. Keep it out of
        // Scan, which crosses threads, and avoid it entirely for pure polling.
        let proc = if scan.native.is_some() {
            match ProcDirectory::open().map_err(|e| VfsError::from_io(e, &plan.root)) {
                Ok(dir) => Some(dir),
                Err(e) if fallback_error(&e) => {
                    scan.native = None;
                    None
                },
                Err(e) => return Err(e),
            }
        } else {
            None
        };
        scan.visit(&plan, &cx, proc.as_ref(), None, root, 0)?;
        Ok(scan)
    });
    Box::pin(async move {
        let _stop = stop;
        worker.await
    })
}

struct Tree {
    plan: Plan,
    context: OpContext,
    policy: PollPolicy,
    due: Instant,
    native: Option<Subscription>,
    probes: Arc<Vec<Probe>>,
    polled: usize,
    tick: Option<Job<bool>>,
    rebuild: bool,
    job: Option<Job<Scan>>,
}
#[must_use = "handle the opened resource or propagate the failure"]
pub(super) async fn open(
    root: Uri,
    context: OpContext,
    slots: Arc<Semaphore>,
    depth: u8,
    max_dirs: u32,
    network: bool,
) -> Result<Box<dyn WatchSubscription>, VfsError> {
    let policy =
        if network { PollPolicy::network(Clock::now()) } else { PollPolicy::new(Clock::now()) };
    let budget = if network || std::env::var("HICS_FM_WATCH_MODE").as_deref() == Ok("poll") {
        0
    } else {
        usize::try_from(max_dirs).unwrap_or(usize::MAX).min(65536)
    };
    let plan = Plan { root, slots, depth, budget };
    let initial = scan(plan.clone(), &context).await?;
    let mut tree = Tree {
        plan,
        context,
        policy,
        due: Instant::now(),
        native: None,
        probes: Arc::default(),
        polled: 0,
        tick: None,
        rebuild: false,
        job: None,
    };
    tree.install(initial)?;
    Ok(Box::new(tree))
}
impl Tree {
    fn install(&mut self, scan: Scan) -> Result<(), VfsError> {
        self.polled =
            scan.seen.len().saturating_sub(scan.native.as_ref().map_or(0, |n| n.marks.len()));
        self.probes = Arc::new(scan.probes);
        self.native = match scan.native.filter(|n| !n.marks.is_empty()) {
            Some(n) => Some(Subscription {
                native: n.register()?,
                context: self.context.clone(),
                pending: None,
                terminal: false,
                topology_changed: false,
                after_overflow: None,
                buffer: Box::new([0; 65536]),
            }),
            None => None,
        };
        self.schedule();
        Ok(())
    }
    fn schedule(&mut self) {
        self.due = Instant::now() + self.policy.interval(Clock::now()).unwrap_or_default();
    }
    fn counts(&self) -> (usize, usize) {
        let native = self.native.as_ref().map_or(0, |n| n.native.marks.len());
        (native, self.polled)
    }
    async fn receive(&mut self) -> Result<Option<WatchEvent>, VfsError> {
        let changed = Some(WatchEvent::Rescan { reason: RescanReason::Changed });
        loop {
            self.context.check()?;
            if self.rebuild {
                self.native = None;
                // Keep an in-flight scan across cancelled next_event calls (input,
                // focus changes). Dropping the subscription cancels the walk.
                let job = self.job.get_or_insert_with(|| scan(self.plan.clone(), &self.context));
                let result = job.await;
                self.job = None;
                self.install(result?)?;
                self.rebuild = false;
                return Ok(changed);
            }
            if let Some(tick) = &mut self.tick {
                let result = tick.await;
                self.tick = None;
                self.schedule();
                if result? {
                    self.rebuild = true;
                    self.native = None;
                }
                continue;
            }
            let poll = self.native.is_none() || self.counts().1 > 0;
            let due = self.policy.interval(Clock::now()).filter(|_| poll).map(|_| self.due);
            tokio::select! {
                biased;
                _=self.context.cancellation.cancelled()=>return Err(VfsError::Cancelled),
                _=wait(self.context.deadline.map(Instant::from_std))=>return Err(VfsError::Timeout),
                event=async {
                    match self.native.as_mut() {
                        Some(n)=>n.next_event().await,
                        None=>std::future::pending().await,
                    }
                }=>{
                    let event=event?;
                    if event==changed && !self.native.as_ref().is_some_and(|n|n.topology_changed) {
                        return Ok(changed);
                    }
                    self.rebuild=true;
                    if event==Some(WatchEvent::Overflow) { return Ok(event); }
                    self.native=None;
                },
                _=wait(due)=>{
                    if self.policy.interval(Clock::now()).is_some() {
                        let plan=self.plan.clone();
                        let nodes=self.probes.clone();
                        let cx=self.context.child();
                        let stop=cx.cancellation.clone().drop_guard();
                        let worker=crate::blocking::run(cx.clone(),move|| probe_changes(&plan,&cx,&nodes));
                        self.tick=Some(Box::pin(async move {
                            let _stop=stop;
                            worker.await
                        }));
                    }
                }
            }
        }
    }
}
impl WatchSubscription for Tree {
    fn mechanism(&self) -> WatchMechanism {
        if self.native.is_some() { WatchMechanism::Inotify } else { WatchMechanism::Polling }
    }
    fn tree_coverage(&self) -> Option<(usize, usize)> {
        Some(self.counts())
    }
    fn set_poll_state(&mut self, state: PollState) {
        self.policy.set_state(state, Clock::now());
        self.schedule();
    }
    fn touch(&mut self) {
        let paused = self.policy.interval(Clock::now()).is_none();
        self.policy.touch(Clock::now());
        if paused {
            self.schedule();
        }
    }
    fn next_event(
        &mut self,
    ) -> Pin<Box<dyn Future<Output = Result<Option<WatchEvent>, VfsError>> + Send + Sync + '_>>
    {
        Box::pin(self.receive())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn budget_respects_small_user_limits_and_absolute_ceiling() {
        assert_eq!(limit(1), 0);
        assert_eq!(limit(13), 6);
        assert_eq!(limit(8192), 4096);
        assert_eq!(limit(524288), 65536);
    }
}
