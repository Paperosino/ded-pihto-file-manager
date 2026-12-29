//! Advisory copy admission. Publication still pins and verifies each source.
use hics_fm_core::Uri;
use hics_fm_vfs::{
    CopyFileOptions, OpContext,
    mounts::{self, MountPlan},
};
use rustix::fs::{AtFlags, FileType, Mode, OFlags, ResolveFlags, StatxFlags, statx};
use std::{
    ffi::OsStr,
    fs::File,
    os::{fd::AsRawFd, unix::ffi::OsStrExt},
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::Semaphore;

// Never fill all eight filesystem slots with abandoned preflights. The worker,
// not the waiter, retains its permit until any outstanding syscall returns.
static PROBES: Semaphore = Semaphore::const_new(2);
const BUDGET: Duration = Duration::from_millis(100);

type Request = (Uri, Uri, CopyFileOptions, u64);

async fn bounded<T: Send + 'static>(
    parent: OpContext,
    slots: &'static Semaphore,
    operation: impl FnOnce(&OpContext) -> Option<T> + Send + 'static,
) -> Option<T> {
    let mut context = parent.child();
    let limit = Instant::now() + BUDGET;
    let end = context.deadline.map_or(limit, |deadline| deadline.min(limit));
    context.deadline = Some(end);
    context.check().ok()?;
    let permit = tokio::select! {
        biased;
        _ = context.cancellation.cancelled() => return None,
        _ = tokio::time::sleep_until(end.into()) => return None,
        acquired = slots.acquire() => acquired.ok()?,
    };
    let _stop = context.cancellation.clone().drop_guard();
    crate::blocking::run(context.child(), move || {
        let _permit = permit;
        Ok(operation(&context))
    })
    .await
    .ok()
    .flatten()
}

// Reject known slow or unavailable mounts before opening the path. This
// snapshot is a scheduling hint only; the actual fd must also pass fstatfs.
fn local_mount(plan: &MountPlan, path: &[u8]) -> Option<()> {
    if path.split(|&b| b == b'/').any(|part| part == b"..") {
        return None;
    }
    let volume = plan.at(Path::new(OsStr::from_bytes(path)))?;
    if !matches!(volume.key.filesystem.as_slice(), b"ext4" | b"btrfs" | b"xfs")
        || mounts::issue(volume.key.mount).is_some()
    {
        return None;
    }
    Some(())
}

fn directory(plan: &MountPlan, root: &File, path: &[u8], flags: OFlags) -> Option<File> {
    local_mount(plan, path)?;
    let relative = path.strip_prefix(b"/")?;
    let name = if relative.is_empty() { b".".as_slice() } else { relative };
    let dir = File::from(
        crate::namespace::confined(
            root,
            name,
            flags | OFlags::DIRECTORY | OFlags::NOFOLLOW,
            Mode::empty(),
            ResolveFlags::NO_SYMLINKS,
        )
        .ok()?,
    );
    crate::sys::batch_filesystem(dir.as_raw_fd()).then_some(dir)
}

pub(crate) async fn destination(target: Uri, context: OpContext) -> Option<Arc<File>> {
    bounded(context, &PROBES, move |_| {
        let path = target.try_local_bytes()?;
        let plan = mounts::cached_plan().ok()?;
        let root = crate::namespace::open(b"/", &target).ok()?;
        directory(&plan, &root, path, OFlags::RDONLY).map(Arc::new)
    })
    .await
}

// Type and effective access must describe the same confined leaf. A
// second pathname walk could cross a replacement mount after NO_XDEV.
fn readable_pin(file: &File) -> Option<()> {
    let flags = AtFlags::EMPTY_PATH | AtFlags::SYMLINK_NOFOLLOW;
    let info = statx(file, c"", flags, StatxFlags::TYPE).ok()?;
    if info.stx_mask & StatxFlags::TYPE.bits() == 0
        || FileType::from_raw_mode(u32::from(info.stx_mode)) != FileType::RegularFile
    {
        return None;
    }
    crate::linux::check_readable(file, false).ok()
}

fn readable<'a>(
    mut sources: impl Iterator<Item = &'a Uri>,
    context: &OpContext,
    plan: &MountPlan,
) -> Option<()> {
    let first = sources.next()?;
    let root = crate::namespace::open(b"/", first).ok()?;
    let mut previous = None;
    for source in std::iter::once(first).chain(sources) {
        context.check().ok()?;
        let (parent, name) = crate::namespace::split_entry(source).ok()?;
        // Never follow a bind-mounted file into a different volume.
        if previous.as_ref().is_none_or(|(path, _)| *path != parent) {
            previous = Some((parent, directory(plan, &root, parent, OFlags::PATH)?));
        }
        let (_, dir) = previous.as_ref()?;
        let fd = crate::namespace::confined(
            dir,
            name,
            OFlags::PATH | OFlags::NOFOLLOW,
            Mode::empty(),
            ResolveFlags::NO_XDEV,
        )
        .ok()?;
        readable_pin(&File::from(fd))?;
    }
    Some(())
}

/// Check a list of independent regular files without opening file contents.
pub async fn batch_readable(sources: Vec<Uri>, context: OpContext) -> bool {
    bounded(context, &PROBES, move |context| {
        readable(sources.iter(), context, &mounts::cached_plan().ok()?)
    })
    .await
    .is_some()
}

/// Return the original request allocation after worker admission. A decline
/// leaves the caller's captured selection intact for conflict handling.
pub async fn readable_copy_window(
    requests: Vec<Request>,
    context: OpContext,
) -> Option<Vec<Request>> {
    if !(2..=64).contains(&requests.len()) {
        return None;
    }
    bounded(context, &PROBES, move |context| {
        let plan = mounts::cached_plan().ok()?;
        let target = &requests.first()?.1;
        let (parent, _) = crate::namespace::split_entry(target).ok()?;
        let dir = if let Some((uri, file)) = &context.batch_directory {
            local_mount(&plan, parent)?;
            if uri.try_local_bytes()? != parent || !crate::sys::batch_filesystem(file.as_raw_fd()) {
                return None;
            }
            Arc::clone(file)
        } else {
            let root = crate::namespace::open(b"/", target).ok()?;
            Arc::new(directory(&plan, &root, parent, OFlags::RDONLY)?)
        };
        let mut targets = std::collections::HashSet::with_capacity(requests.len());
        for (_, to, _, _) in &requests {
            context.check().ok()?;
            let (path, name) = crate::namespace::split_entry(to).ok()?;
            if path != parent
                || !targets.insert(name)
                || !matches!(
                    crate::namespace::confined(
                        &*dir,
                        name,
                        OFlags::PATH | OFlags::NOFOLLOW,
                        Mode::empty(),
                        ResolveFlags::NO_XDEV,
                    ),
                    Err(rustix::io::Errno::NOENT)
                )
            {
                return None;
            }
        }
        readable(requests.iter().map(|request| &request.0), context, &plan)?;
        Some(requests)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_core::DirGeneration;

    #[test]
    fn admission_checks_the_pinned_leaf_after_name_replacement() -> std::io::Result<()> {
        use std::{fs, os::unix::fs::symlink};
        let root = tempfile::tempdir()?;
        let dir = File::open(root.path())?;
        let leaf = root.path().join("input");
        let pin = || {
            crate::namespace::confined(
                &dir,
                c"input",
                OFlags::PATH | OFlags::NOFOLLOW,
                Mode::empty(),
                ResolveFlags::NO_XDEV,
            )
            .map(File::from)
        };
        fs::write(&leaf, b"selected")?;
        let original = pin()?;
        fs::remove_file(&leaf)?;
        assert_eq!(readable_pin(&original), Some(()), "lost readable detached inode");
        symlink("missing", &leaf)?;
        let link = pin()?;
        fs::remove_file(&leaf)?;
        fs::write(&leaf, b"replacement")?;
        assert_eq!(readable_pin(&link), None, "replacement authorized a pinned symlink");
        assert_eq!(readable_pin(&dir), None, "directory admitted as regular file");
        assert_eq!(readable_pin(&pin()?), Some(()), "fresh regular file was refused");
        assert_eq!(fs::read(&leaf)?, b"replacement");
        Ok(())
    }

    #[tokio::test]
    async fn stalled_admission_retains_its_slot_and_leaves_the_copy_alive()
    -> Result<(), Box<dyn std::error::Error>> {
        static TEST_SLOT: Semaphore = Semaphore::const_new(1);
        let parent = OpContext::new(DirGeneration(1));
        let (entered, started) = tokio::sync::oneshot::channel();
        let (release, latch) = std::sync::mpsc::channel();
        let (finished, observed) = tokio::sync::oneshot::channel();
        let request = bounded(parent.child(), &TEST_SLOT, move |context| {
            entered.send(()).ok()?;
            latch.recv_timeout(Duration::from_secs(5)).ok()?;
            finished.send(context.cancellation.is_cancelled()).ok()?;
            Some(())
        });
        tokio::pin!(request);
        tokio::select! {
            result = &mut request => return Err(format!("worker finished before probe started: {result:?}").into()),
            signal = started => signal?,
        }
        let result = tokio::time::timeout(Duration::from_secs(2), request).await?;
        assert!(result.is_none(), "late admission permitted a batch");
        assert!(parent.check().is_ok(), "advisory timeout cancelled ordinary copy");
        assert_eq!(TEST_SLOT.available_permits(), 0, "blocked syscall lost its permit");
        let later = bounded(parent.child(), &TEST_SLOT, |_| Some(())).await;
        assert!(later.is_none(), "queued preflight bypassed stalled worker");
        release.send(())?;
        assert!(observed.await?, "abandoned worker continued to accept new work");
        let _available =
            tokio::time::timeout(Duration::from_secs(2), TEST_SLOT.acquire()).await??;
        Ok(())
    }
}
