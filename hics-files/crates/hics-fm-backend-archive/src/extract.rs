//! Preflight archive members before writing to a private, descriptor-pinned staging directory.
use super::{Archive, Error, Legacy, Result, address::sanitize, invalid, names};
use crate::namespace::{confined, link_anonymous};
use hics_fm_core::EntryName;
use hics_fm_vfs::OpContext;
use rustix::fs::{self, Mode, OFlags, ResolveFlags};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::Write,
    os::unix::fs::MetadataExt,
};

mod deflate_window;

const RESOLVE: ResolveFlags = ResolveFlags::NO_XDEV;

/// Extraction limits are independent of the ability to list large ZIP64 directories.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub struct ExtractionOptions {
    /// Maximum total uncompressed file bytes.
    pub max_total_bytes: u64,
    /// Use bytes from the ZIP header instead of transcoded display names.
    pub raw_names: bool,
    /// Override archive-wide legacy encoding detection.
    pub encoding: Legacy,
    /// Caller has confirmed the compression warning.
    pub confirm_ratio: bool,
    /// Preserve Unix SUID/SGID bits from the archive (off by default).
    pub preserve_suid: bool,
}

/// One relative creation in parent-before-child order.
pub struct Step {
    path: Vec<u8>,
    member: Option<usize>,
    renamed: bool,
}

/// A single-use extraction with an immutable plan.
pub struct Extraction {
    archive: Archive,
    steps: Vec<Step>,
    total: u64,
    warning: bool,
    preserve_suid: bool,
}

#[derive(Default)]
struct Planner {
    used: HashSet<Vec<u8>>,
    directories: HashMap<Vec<u8>, Vec<u8>>,
    next: HashMap<Vec<u8>, u32>,
    steps: Vec<Step>,
    memory: usize,
}
impl Default for ExtractionOptions {
    fn default() -> Self {
        Self {
            max_total_bytes: 4 << 30,
            raw_names: false,
            encoding: Legacy::Auto,
            confirm_ratio: false,
            preserve_suid: false,
        }
    }
}
impl Step {
    /// Exact relative output name, with normalized slash separators.
    pub fn path(&self) -> &[u8] {
        &self.path
    }
    /// True if the entry is a directory.
    pub fn directory(&self) -> bool {
        self.member.is_none()
    }
    /// A name collision was resolved using an explicit suffix.
    pub fn renamed(&self) -> bool {
        self.renamed
    }
}
impl Planner {
    fn add(&mut self, raw: &[u8], decoded: &[u8], member: Option<usize>) -> Result<()> {
        let mut original = Vec::new();
        let mut parent = Vec::new();
        let mut segments = decoded.split(|b| *b == b'/');
        for (level, part) in raw.split(|b| *b == b'/').enumerate() {
            if level >= 64 {
                return invalid("ZIP depth exceeds 64");
            }
            let label = segments.next().ok_or(Error::Invalid("inconsistent name depth"))?;
            original = join(&original, part);
            let directory = original.len() != raw.len() || member.is_none();
            if directory && let Some(resolved) = self.directories.get(&original) {
                parent.clone_from(resolved);
                continue;
            }
            let mut path = join(&parent, label);
            let renamed = self.used.contains(&path);
            if renamed {
                let suffix = self.next.entry(path.clone()).or_insert(2);
                let name =
                    EntryName::new(label.to_vec()).map_err(|_| Error::Invalid("invalid name"))?;
                while self.used.contains(&path) {
                    let candidate =
                        name.numbered(*suffix, 255).ok_or(Error::Invalid("no room for suffix"))?;
                    *suffix = suffix.checked_add(1).ok_or(Error::Invalid("suffix overflow"))?;
                    path = join(&parent, candidate.as_bytes());
                    if *suffix > 100_002 {
                        return invalid("too many name collisions");
                    }
                }
            }
            self.memory += path.len() + original.len();
            if self.steps.len() >= 100_000 || self.memory > 64 << 20 || path.len() > 4096 {
                return invalid("extraction plan exceeds path or count limits");
            }
            self.used.insert(path.clone());
            if directory {
                self.directories.insert(original.clone(), path.clone());
            }
            parent.clone_from(&path);
            self.steps.push(Step { path, member: if directory { None } else { member }, renamed });
        }
        Ok(())
    }
}

impl Archive {
    /// Open the exact selected file, even if the directory changed after selection.
    pub fn selected_container(
        uri: &hics_fm_core::Uri,
        id: &hics_fm_vfs::LocalIdentity,
        ctx: &OpContext,
    ) -> Result<Self> {
        let root = super::Address::container_root(uri)?;
        ctx.check()?;
        let archive = Self::open_container(
            super::Address::parse(root.as_str(), 2)?,
            super::DEFAULT_CHUNK,
            Some(ctx),
            true,
        )?;
        archive.check()?;
        ctx.check()?;
        super::edit::verify_identity(&archive.file, &archive.initial, id)?;
        Ok(archive)
    }

    /// Validate the complete root selection without creating a destination.
    pub fn plan(self, options: ExtractionOptions, ctx: &OpContext) -> Result<Extraction> {
        self.plan_inner(options, ctx, None)
    }
    /// Verify every encrypted ZIP member before starting extraction.
    pub fn plan_with_password(
        self,
        options: ExtractionOptions,
        ctx: &OpContext,
        password: &[u8],
    ) -> Result<Extraction> {
        self.plan_inner(options, ctx, Some(password))
    }
    fn plan_inner(
        mut self,
        options: ExtractionOptions,
        ctx: &OpContext,
        password: Option<&[u8]>,
    ) -> Result<Extraction> {
        ctx.check()?;
        self.check()?;
        if !self.address.inner.is_empty() {
            return invalid("select the archive root for extraction");
        }
        let codec = names::detect(&self.records, options.encoding, Some(ctx))?;
        let mut plan = Planner::default();
        let mut total = 0u64;
        let mut packed = 0u64;
        let mut warning = false;
        for (i, r) in self.records.iter().enumerate() {
            ctx.check()?;
            let mut prepare = || -> Result<()> {
                if r.special {
                    return invalid("links and special ZIP entries are not extracted");
                }
                if r.flags & 1 != 0 && password.is_none() {
                    return invalid("encrypted ZIP entry unsupported");
                }
                if !(matches!(r.method, 0 | 8)
                    || (r.method == 99 && r.flags & 0x2041 == 1 && !r.dir))
                {
                    return Err(Error::Method(r.method));
                }
                if r.dir && r.size != 0 {
                    return invalid("directory entry carries data");
                }
                if !self.snapshot
                    && password.is_none()
                    && (r.size > 64 << 20 || r.compressed > 80 << 20)
                {
                    return invalid("archive member exceeds snapshot limit");
                }
                total = total.checked_add(r.size).ok_or(Error::Invalid("size overflow"))?;
                packed = packed
                    .checked_add(r.compressed)
                    .ok_or(Error::Invalid("compressed size overflow"))?;
                if total > options.max_total_bytes {
                    return invalid("archive.max_total_bytes exceeded");
                }
                if r.size > 0 && r.size >= r.compressed.saturating_mul(1000) {
                    return invalid("compression ratio reaches 1000:1");
                }
                warning |= r.size > 0 && r.size >= r.compressed.saturating_mul(100);
                let output = if options.raw_names {
                    r.path.clone()
                } else {
                    sanitize(names::label(r, codec.encoding).0.as_bytes())?
                };
                plan.add(&r.path, &output, (!r.dir).then_some(i))
            };
            prepare().map_err(|source| Error::Member { index: i + 1, source: Box::new(source) })?;
        }
        if total > packed.saturating_mul(200) {
            return invalid("archive ratio exceeds 200:1");
        }
        if warning && !options.confirm_ratio {
            return invalid("compression ratio reaches 100:1; review before using --confirm-ratio");
        }
        self.check()?;
        if let Some(password) = password {
            self.verify_protected(password, ctx)?;
            self.check()?;
        }
        Ok(Extraction {
            archive: self,
            steps: plan.steps,
            total,
            warning,
            preserve_suid: options.preserve_suid,
        })
    }
}

impl Extraction {
    /// Final sanitized destinations, including implicitly created directories.
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// A single common directory with at least one child. Never drop an empty directory.
    pub fn common_folder(&self) -> Option<&[u8]> {
        let (first, rest) = self.steps.split_first()?;
        if !first.directory() || rest.is_empty() || first.path.contains(&b'/') {
            return None;
        }
        rest.iter()
            .all(|s| {
                s.path
                    .strip_prefix(first.path())
                    .is_some_and(|tail| tail.starts_with(b"/") && tail.len() > 1)
            })
            .then_some(first.path())
    }

    /// The new private publication directory takes the place of the shared parent.
    /// No new paths are decoded or resolved here.
    pub fn omit_common_folder(&mut self) {
        if let Some(prefix) = self.common_folder() {
            let length = prefix.len() + 1;
            self.steps.remove(0);
            for step in &mut self.steps {
                step.path.drain(..length);
            }
        }
    }

    /// Planned output count, including implicit parent directories.
    pub fn count(&self) -> usize {
        self.steps.len()
    }
    /// Advertised logical bytes after checked addition.
    pub fn bytes(&self) -> u64 {
        self.total
    }
    /// Whether one or more entries reached the warning threshold.
    pub fn high_ratio(&self) -> bool {
        self.warning
    }

    /// Materialize only under a new private root. No existing component is reused.
    /// The caller owns publication and must report the private path on interruption.
    pub fn write(
        self,
        root: &File,
        ctx: &OpContext,
        mut progress: impl FnMut(&Step) -> std::io::Result<()>,
    ) -> Result<()> {
        self.materialize(root, ctx, false, |step, _| progress(step))
    }
    /// Report independently damaged members, but never publish a partial tree.
    /// The boolean indicates successful verification and publication within the stage.
    pub fn write_report(
        self,
        root: &File,
        ctx: &OpContext,
        progress: impl FnMut(&Step, bool) -> std::io::Result<()>,
    ) -> Result<()> {
        self.materialize(root, ctx, true, progress)
    }
    fn materialize(
        mut self,
        root: &File,
        ctx: &OpContext,
        aggregate: bool,
        mut progress: impl FnMut(&Step, bool) -> std::io::Result<()>,
    ) -> Result<()> {
        let mut first = None;
        let metadata = root.metadata()?;
        if !metadata.is_dir() || metadata.mode() & 0o077 != 0 {
            return invalid("private directory required");
        }
        let mut directories = HashMap::new();
        let steps = std::mem::take(&mut self.steps);
        // Reserve headroom for callbacks, open directory handles and other jobs.
        let limit = rustix::process::getrlimit(rustix::process::Resource::Nofile).current;
        let window = usize::try_from(limit.unwrap_or(u64::MAX).min(2048) / 8)?;
        let mut staged = std::collections::VecDeque::new();
        // §12.2 counts the calling thread as one of the writers. Query the
        // process CPU allowance at most once, and only for a substantial group.
        let sync_workers = std::cell::LazyCell::new(|| {
            std::thread::available_parallelism().map_or(1, |cpus| (cpus.get() / 2).clamp(1, 4))
        });
        for (i, step) in steps.iter().enumerate() {
            ctx.check()?;
            self.archive.check()?;
            if staged.is_empty() {
                self.stage_small(root, steps.iter().skip(i).take(window), ctx, &mut staged)?;
                let workers = if staged.len() >= 16 { *sync_workers } else { 1 };
                sync_window(staged.make_contiguous(), workers, |entry| {
                    if let Ok(file) = entry {
                        ctx.check()?;
                        file.sync_all()?;
                    }
                    Ok(())
                })?;
                if staged.is_empty() && window >= 2 && steps.len() - i >= 2 && *sync_workers > 1 {
                    self.stage_deflate(
                        root,
                        steps.iter().skip(i).take(window.min(*sync_workers)),
                        ctx,
                        &mut staged,
                    )?;
                }
                ctx.check()?;
                self.archive.check()?;
            }
            let result = if let Some(prepared) = staged.pop_front() {
                let linked = prepared.and_then(|file| link_anonymous(&file, root, &step.path));
                // Progress reports a verified private link, not a durable commit.
                if staged.is_empty() {
                    root.sync_all()?;
                }
                linked
            } else {
                self.write_one(root, step, ctx, &mut directories)
            };
            if let Err(source) = result {
                let isolated = matches!(
                    source,
                    Error::Invalid(
                        "ZIP entry size or CRC mismatch"
                            | "invalid ZIP deflate stream"
                            | "deflate output exceeds ZIP size"
                            | "local header mismatch"
                            | "local name mismatch"
                    )
                );
                let error =
                    Error::Member { index: step.member.unwrap_or(i) + 1, source: Box::new(source) };
                if !aggregate || !isolated {
                    return Err(error);
                }
                progress(step, false)?;
                first.get_or_insert(error);
            } else {
                progress(step, true)?
            }
        }
        if let Some(error) = first {
            return Err(error);
        }
        ctx.check()?;
        self.archive.check()?;
        for (path, expected) in directories {
            ctx.check()?;
            let dir = open_directory(root, &path)?;
            if identity(&dir)? != expected {
                return invalid("created directory changed before publication");
            }
        }
        root.sync_all()?;
        Ok(())
    }

    // Write at most 4 MiB to anonymous inodes before syncing the group
    // so the filesystem can share a journal transaction. Never link ahead
    // of a callback or cross a directory.
    fn stage_small<'a>(
        &mut self,
        root: &File,
        steps: impl Iterator<Item = &'a Step>,
        ctx: &OpContext,
        staged: &mut std::collections::VecDeque<Result<File>>,
    ) -> Result<()> {
        // STORE verification is sequential. Retain at most one member's
        // scratch space in this window; only files enter the sync queue.
        let mut scratch = Vec::new();
        for step in steps {
            let Some(index) = step.member else { break };
            let record =
                self.archive.records.get(index).ok_or(Error::Invalid("invalid archive range"))?;
            if self.preserve_suid
                || record.crc.is_none()
                || record.size > 16384
                || record.compressed > 16384
                || step.path.contains(&b'/')
            {
                break;
            }
            let modified = record.modified;
            ctx.check()?;
            self.archive.check()?;
            let mut file = match anonymous(root) {
                Ok(file) => file,
                Err(
                    rustix::io::Errno::OPNOTSUPP
                    | rustix::io::Errno::INVAL
                    | rustix::io::Errno::ISDIR
                    | rustix::io::Errno::MFILE
                    | rustix::io::Errno::NFILE,
                ) => break,
                Err(error) => {
                    staged.push_back(Err(error.into()));
                    break;
                },
            };
            let result = self
                .archive
                .write_with_scratch(index, &mut file, ctx, &mut scratch)
                .and_then(|()| set_time(&file, modified))
                .map(|()| file);
            let stop = result.is_err();
            staged.push_back(result);
            if stop {
                break;
            }
        }
        // These files will not be read again by the extractor. On Linux the
        // hint can start writeback before the first blocking sync. Unsupported
        // hints simply end this pass. Every file still needs its own fsync.
        if staged.len() > 1 {
            for item in staged.iter().flatten() {
                ctx.check()?;
                if fs::fadvise(item, 0, None, fs::Advice::DontNeed).is_err() {
                    break;
                }
            }
        }
        Ok(())
    }

    fn write_one(
        &mut self,
        root: &File,
        step: &Step,
        ctx: &OpContext,
        directories: &mut HashMap<Vec<u8>, (u64, u64)>,
    ) -> Result<()> {
        let split = step.path.iter().rposition(|b| *b == b'/');
        let parent = match split {
            Some(pos) => {
                let path = step.path.get(..pos).ok_or(Error::Invalid("invalid archive range"))?;
                let dir = open_directory(root, path)?;
                if directories.get(path) != Some(&identity(&dir)?) {
                    return invalid("parent replaced during extraction");
                }
                dir
            },
            None => root.try_clone()?,
        };
        let leaf = step
            .path
            .get(split.map_or(0, |p| p + 1)..)
            .ok_or(Error::Invalid("invalid archive range"))?;
        if let Some(index) = step.member {
            let r =
                self.archive.records.get(index).ok_or(Error::Invalid("invalid archive range"))?;
            let (modified, mode_bits) = (r.modified, r.mode);
            ctx.check()?;
            // TAR hard links carry the earlier member's data range. Always materialize
            // that range into a fresh inode, even on filesystems supporting linkat.
            let (file, named) = if r.crc.is_none() {
                let (mut file, temporary) = named_member(&parent)?;
                self.archive.write_unpublished(index, &mut file, ctx)?;
                (file, Some(temporary))
            } else {
                match anonymous(&parent) {
                    Ok(mut file) => {
                        self.archive.write_unpublished(index, &mut file, ctx)?;
                        (file, None)
                    },
                    Err(
                        rustix::io::Errno::OPNOTSUPP
                        | rustix::io::Errno::INVAL
                        | rustix::io::Errno::ISDIR,
                    ) => {
                        // A named fallback must never expose unverified bytes.
                        let data = Archive::decode(
                            &mut *self.archive.input,
                            r,
                            self.archive.boundary,
                            self.archive.chunk,
                            Some(ctx),
                        )?;
                        ctx.check()?;
                        let (mut file, temporary) = named_member(&parent)?;
                        for block in data.get_ref().chunks(self.archive.chunk) {
                            ctx.check()?;
                            file.write_all(block)?;
                        }
                        (file, Some(temporary))
                    },
                    Err(error) => return Err(error.into()),
                }
            };
            self.archive.check()?;
            set_time(&file, modified)?;
            if self.preserve_suid
                && let Some(mode) = mode_bits
            {
                fs::fchmod(&file, Mode::from_raw_mode(mode & 0o7777))?;
            }
            file.sync_all()?;
            ctx.check()?;
            if let Some(temporary) = named {
                let actual =
                    fs::statat(&parent, temporary.as_str(), fs::AtFlags::SYMLINK_NOFOLLOW)?;
                if identity(&file)? != (actual.st_dev, actual.st_ino) {
                    return invalid("staged member replaced");
                }
                fs::renameat_with(
                    &parent,
                    temporary.as_str(),
                    &parent,
                    leaf,
                    fs::RenameFlags::NOREPLACE,
                )?;
            } else {
                link_anonymous(&file, &parent, leaf)?;
            }
        } else {
            fs::mkdirat(&parent, leaf, Mode::from_raw_mode(0o755))?;
            let dir = open_directory(&parent, leaf)?;
            directories.insert(step.path.clone(), identity(&dir)?);
            let mode = dir.metadata()?.mode();
            if mode & 0o7000 != 0 {
                fs::fchmod(&dir, Mode::from_raw_mode(mode & 0o755))?;
            }
            dir.sync_all()?;
        }
        parent.sync_all()?;
        Ok(())
    }
}

impl Archive {
    fn write_unpublished(&mut self, index: usize, file: &mut File, ctx: &OpContext) -> Result<()> {
        self.write_with_scratch(index, file, ctx, &mut Vec::new())
    }

    fn write_with_scratch(
        &mut self,
        index: usize,
        file: &mut File,
        ctx: &OpContext,
        scratch: &mut Vec<u8>,
    ) -> Result<()> {
        let r = self.records.get(index).ok_or(Error::Invalid("invalid archive range"))?;
        // Nested offsets refer to the in-memory container, never the outer fd.
        if !self.snapshot
            && self.address.chain.is_empty()
            && r.method == 0
            && r.size == r.compressed
        {
            let mut offset = Self::payload_offset(&mut *self.input, r, self.boundary)?;
            let mut left = usize::try_from(r.size)?;
            while left > 0 {
                ctx.check()?;
                match fs::sendfile(
                    &*file,
                    &self.file,
                    Some(&mut offset),
                    left.min(super::OUTPUT_BLOCK),
                ) {
                    Ok(0) => return invalid("short stored archive member"),
                    Ok(n) => left -= n,
                    Err(rustix::io::Errno::INTR) => continue,
                    Err(
                        rustix::io::Errno::NOSYS
                        | rustix::io::Errno::OPNOTSUPP
                        | rustix::io::Errno::INVAL
                        | rustix::io::Errno::XDEV,
                    ) if left == usize::try_from(r.size)? => break,
                    Err(error) => return Err(error.into()),
                }
            }
            if left == 0 {
                // Verify the exact destination bytes before linking. No second
                // source read and no userspace write for the transfer.
                if let Some(expected) = r.crc {
                    verify_stored(file, r.size, expected, self.chunk, ctx, scratch)?;
                }
                return Ok(());
            }
        }
        Self::stream(&mut *self.input, r, self.boundary, self.chunk, Some(ctx), file)
    }
}

fn verify_stored(
    file: &File,
    size: u64,
    expected: u32,
    chunk: usize,
    ctx: &OpContext,
    scratch: &mut Vec<u8>,
) -> Result<()> {
    use std::os::unix::fs::FileExt;
    let mut crc = crc32fast::Hasher::new();
    let limit = chunk.min(usize::try_from(size)?);
    if scratch.len() < limit {
        *scratch = vec![0; limit];
    }
    let mut at = 0;
    while at < size {
        ctx.check()?;
        let n = limit.min(usize::try_from(size - at)?);
        let bytes = scratch.get_mut(..n).ok_or(Error::Invalid("invalid archive range"))?;
        file.read_exact_at(bytes, at)?;
        crc.update(bytes);
        at += u64::try_from(n)?;
    }
    if crc.finalize() != expected {
        return invalid("ZIP entry size or CRC mismatch");
    }
    Ok(())
}

// Each anonymous inode needs its own successful fsync. Overlap independent
// waits, but join the entire window before the first link or progress callback.
// No worker can mutate the archive, the staging queue or the output directory.
fn sync_window<T: Sync>(
    entries: &[T],
    workers: usize,
    sync: impl Fn(&T) -> Result<()> + Sync,
) -> Result<()> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    if workers <= 1 {
        return entries.iter().try_for_each(sync);
    }
    let next = AtomicUsize::new(0);
    let drain = || {
        while let Some(entry) = entries.get(next.fetch_add(1, Ordering::Relaxed)) {
            if let Err(error) = sync(entry) {
                // Leave only already claimed calls in flight.
                next.store(entries.len(), Ordering::Relaxed);
                return Err(error);
            }
        }
        Ok(())
    };
    std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(workers - 1);
        for _ in 1..workers {
            // Resource exhaustion reduces concurrency, never durability.
            let Ok(handle) = std::thread::Builder::new().spawn_scoped(scope, drain) else {
                break;
            };
            handles.push(handle);
        }
        let mut result = drain();
        for handle in handles {
            let joined = handle.join().unwrap_or_else(|_| {
                Err(std::io::Error::other("archive sync worker failed").into())
            });
            result = result.and(joined);
        }
        result
    })
}

fn join(parent: &[u8], name: &[u8]) -> Vec<u8> {
    let mut path = parent.to_vec();
    if !path.is_empty() {
        path.push(b'/');
    }
    path.extend_from_slice(name);
    path
}
#[must_use = "check the directory descriptor before accessing its children"]
fn open_directory(root: &File, path: &[u8]) -> Result<File> {
    Ok(confined(
        root,
        path,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
        RESOLVE,
    )?)
}

fn anonymous(parent: &File) -> rustix::io::Result<File> {
    confined(
        parent,
        ".",
        OFlags::TMPFILE | OFlags::RDWR | OFlags::CLOEXEC,
        Mode::from_raw_mode(0o644),
        RESOLVE,
    )
}

fn set_time(file: &File, modified: Option<i64>) -> Result<()> {
    if let Some(seconds) = modified {
        use std::time::{Duration, UNIX_EPOCH};
        let delta = Duration::from_secs(seconds.unsigned_abs());
        file.set_modified(if seconds < 0 { UNIX_EPOCH - delta } else { UNIX_EPOCH + delta })?;
    }
    Ok(())
}

fn identity(file: &File) -> std::io::Result<(u64, u64)> {
    let stat = file.metadata()?;
    Ok((stat.dev(), stat.ino()))
}

fn named_member(parent: &File) -> Result<(File, String)> {
    let mut random = [0_u8; 16];
    if rustix::rand::getrandom(&mut random, rustix::rand::GetRandomFlags::empty())? != random.len()
    {
        return invalid("cannot allocate private member name");
    }
    let temporary = format!(".hics-{:032x}.partial", u128::from_le_bytes(random));
    let file = confined(
        parent,
        temporary.as_str(),
        OFlags::RDWR | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::from_raw_mode(0o644),
        RESOLVE,
    )?;
    Ok((file, temporary))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn small_store_reuses_space_without_reusing_bytes_or_crc() -> Result<()> {
        use std::os::unix::fs::FileExt;
        let ctx = OpContext::new(hics_fm_core::DirGeneration(1));
        let file = tempfile::tempfile()?;
        let mut scratch = Vec::new();
        let data = [0x5a; 4096];
        file.write_all_at(&data, 0)?;
        verify_stored(&file, 4096, crc32fast::hash(&data), 4096, &ctx, &mut scratch)?;
        let allocation = scratch.as_ptr();
        for bytes in [b"new tail".as_slice(), b"", b"abcdefg"] {
            file.set_len(0)?;
            file.write_all_at(bytes, 0)?;
            let size = u64::try_from(bytes.len())?;
            verify_stored(&file, size, crc32fast::hash(bytes), 3, &ctx, &mut scratch)?;
            assert_eq!(scratch.as_ptr(), allocation);
            assert_eq!(scratch.len(), 4096);
        }
        let expected = crc32fast::hash(b"abcdefg");
        file.write_all_at(b"x", 6)?;
        assert!(
            matches!(
                verify_stored(&file, 7, expected, 3, &ctx, &mut scratch),
                Err(Error::Invalid("ZIP entry size or CRC mismatch"))
            ),
            "corrupt last byte passed CRC"
        );
        file.set_len(6)?;
        assert!(
            matches!(verify_stored(&file, 7, expected, 3, &ctx, &mut scratch),
                     Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof),
            "short destination reused a byte from the previous member"
        );
        Ok(())
    }

    #[test]
    fn sync_window_visits_each_inode_once_before_returning() -> Result<()> {
        for workers in 1..=4 {
            let entries: Vec<_> = (0..256).map(|_| AtomicUsize::new(0)).collect();
            sync_window(&entries, workers, |count| {
                count.fetch_add(1, Ordering::Relaxed);
                Ok(())
            })?;
            assert!(
                entries.iter().all(|count| count.load(Ordering::Relaxed) == 1),
                "each entry must be synced exactly once"
            );
        }
        Ok(())
    }

    #[test]
    fn sync_failure_stops_admission_and_propagates_io_error() {
        for workers in 1..=4 {
            let attempts = AtomicUsize::new(0);
            let result = sync_window(&[(); 256], workers, |_| {
                attempts.fetch_add(1, Ordering::Relaxed);
                Err(std::io::Error::from_raw_os_error(libc::EIO).into())
            });
            assert!(
                matches!(result, Err(Error::Io(e)) if e.raw_os_error() == Some(libc::EIO)),
                "sync failed without propagating EIO"
            );
            assert!(
                (1..=workers).contains(&attempts.load(Ordering::Relaxed)),
                "sync attempts exceeded the worker limit after EIO"
            );
        }
    }
}
