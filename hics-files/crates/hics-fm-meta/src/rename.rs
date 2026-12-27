//! Two-phase rename of portable tags below a user-selected local directory.
//! Only individual inode changes are atomic. Callers journal each admission.
use crate::{Error, Result, cache, codec, file};
use rustix::fs::{self, Mode, OFlags, ResolveFlags};
use std::{
    collections::HashSet,
    ffi::OsStr,
    fs::{File, Metadata},
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
};

const FIELD: &str = "user.xdg.tags";
const LIMIT: usize = 100_000;
const FLAGS: ResolveFlags = ResolveFlags::NO_MAGICLINKS
    .union(ResolveFlags::NO_SYMLINKS)
    .union(ResolveFlags::NO_XDEV)
    .union(ResolveFlags::BENEATH);
type Stamp = (u64, u64, i64, i64);
fn stamp(m: &Metadata) -> Stamp {
    (m.dev(), m.ino(), m.ctime(), m.ctime_nsec())
}

fn directory(path: &Path) -> Result<File> {
    if !path.is_absolute() || path.components().any(|c| c == std::path::Component::ParentDir) {
        return Err(Error::Invalid("absolute directory without parent traversal required"));
    }
    Ok(hics_fm_vfs::resolution::endpoint(path, OFlags::DIRECTORY | OFlags::RDONLY)?)
}
fn child(dir: &File, relative: &Path) -> Result<File> {
    Ok(File::from(hics_fm_vfs::resolution::retry(|| {
        fs::openat2(
            dir,
            relative,
            OFlags::PATH | OFlags::CLOEXEC | OFlags::NOFOLLOW,
            Mode::empty(),
            FLAGS,
        )
    })?))
}

struct Change {
    relative: PathBuf,
    expected: Stamp,
    before: String,
    after: String,
}
/// Frozen candidate set. Never generated from the limited UI projection.
pub struct Plan {
    path: PathBuf,
    root: File,
    changes: Vec<Change>,
    scanned: usize,
    skipped: usize,
}
/// Keep unrelated tokens byte-for-byte, including whitespace and backslashes.
fn replacement(raw: &str, old: &str, new: &str) -> Result<Option<String>> {
    if !raw.split(',').any(|s| codec::key(s.trim()) == old) {
        return Ok(None);
    }
    let dest = codec::key(new);
    let mut inserted = false;
    let mut result = Vec::new();
    for token in raw.split(',') {
        let id = codec::key(token.trim());
        if id == old || id == dest {
            if !inserted {
                result.push(new);
                inserted = true;
            }
        } else {
            result.push(token)
        }
    }
    let text = result.join(",");
    if result.len() > 64 || text.len() > 4096 {
        return Err(Error::Invalid("tag list exceeds 64 tags or 4 KiB"));
    }
    Ok((text != raw).then_some(text))
}
impl Plan {
    /// # Errors: returns an error when the operation fails.
    /// Enumerate descendants without following links or crossing mounts.
    /// Returning false from the progress callback stops before any mutation.
    pub fn prepare(
        path: &Path,
        old: &str,
        new: &str,
        mut progress: impl FnMut(usize, usize) -> bool,
    ) -> Result<Self> {
        codec::edit("tag-add", old, "")?;
        codec::edit("tag-add", new, "")?;
        if old == new {
            return Err(Error::Invalid("identical tag names"));
        }
        let old = codec::key(old);
        let mut plan = Self {
            path: path.to_owned(),
            root: directory(path)?,
            changes: Vec::new(),
            scanned: 0,
            skipped: 0,
        };
        let mut seen = HashSet::new();
        let mut queue = vec![PathBuf::from(".")];
        let mut budget = 32_usize * 1024 * 1024;
        while let Some(folder) = queue.pop() {
            let dir = hics_fm_vfs::resolution::retry(|| {
                fs::openat2(
                    &plan.root,
                    &folder,
                    OFlags::DIRECTORY | OFlags::RDONLY | OFlags::CLOEXEC,
                    Mode::empty(),
                    FLAGS,
                )
            })?;
            for entry in fs::Dir::read_from(&dir)? {
                let entry = entry?;
                let name = entry.file_name().to_bytes();
                if matches!(name, b"." | b"..") {
                    continue;
                }
                if !progress(plan.scanned, plan.changes.len()) {
                    return Err(Error::Io(std::io::ErrorKind::Interrupted.into()));
                }
                plan.scanned += 1;
                if plan.scanned > LIMIT {
                    return Err(Error::Invalid("tag scan exceeds 100000 entries"));
                }
                let name = OsStr::from_bytes(name);
                let relative =
                    if folder == Path::new(".") { PathBuf::from(name) } else { folder.join(name) };
                let held = match child(&plan.root, &relative) {
                    Err(Error::Io(e)) if e.raw_os_error() == Some(libc::EXDEV) => {
                        plan.skipped += 1;
                        continue;
                    },
                    other => other?,
                };
                let meta = held.metadata()?;
                if !meta.is_file() && !meta.is_dir() {
                    plan.skipped += 1;
                    continue;
                }
                if !seen.insert((meta.dev(), meta.ino())) {
                    continue;
                }
                if meta.is_dir() {
                    budget = budget
                        .checked_sub(relative.as_os_str().len())
                        .ok_or(Error::Invalid("tag plan too large"))?;
                    queue.push(relative.clone());
                }
                let pinned = file::reopen(held)?;
                let Some(before) = file::read(&pinned, FIELD)? else { continue };
                let Some(after) = replacement(&before, &old, new)? else { continue };
                budget = budget
                    .checked_sub(relative.as_os_str().len() + before.len() + after.len())
                    .ok_or(Error::Invalid("tag plan too large"))?;
                plan.changes.push(Change { relative, expected: stamp(&meta), before, after });
            }
        }
        plan.changes.sort_unstable_by(|a, b| a.relative.cmp(&b.relative));
        Ok(plan)
    }
    /// Visited directory entries, including aliases and exclusions.
    pub fn scanned(&self) -> usize {
        self.scanned
    }
    /// Symlinks, special files and mount boundaries.
    pub fn skipped(&self) -> usize {
        self.skipped
    }
    /// Absolute paths ordered by raw bytes, one per affected inode.
    pub fn paths(&self) -> impl ExactSizeIterator<Item = PathBuf> + '_ {
        self.changes.iter().map(|item| self.path.join(&item.relative))
    }
    fn verify_root(&self) -> Result<()> {
        let current = directory(&self.path)?.metadata()?;
        let root = self.root.metadata()?;
        if (root.dev(), root.ino()) != (current.dev(), current.ino()) {
            return Err(Error::Conflict);
        }
        Ok(())
    }
    fn check(&self, item: &Change) -> Result<File> {
        self.verify_root()?;
        let pinned = file::reopen(child(&self.root, &item.relative)?)?;
        if stamp(&pinned.metadata()?) != item.expected
            || file::read(&pinned, FIELD)?.as_ref() != Some(&item.before)
        {
            return Err(Error::Conflict);
        }
        Ok(pinned)
    }
    /// # Errors: returns an error when the operation fails.
    /// Validate every candidate before processing the first one.
    pub fn validate(&self, mut keep_going: impl FnMut() -> bool) -> Result<()> {
        for change in &self.changes {
            if !keep_going() {
                return Err(Error::Io(std::io::ErrorKind::Interrupted.into()));
            }
            self.check(change)?;
        }
        Ok(())
    }
    /// # Errors: returns an error when the operation fails.
    /// Apply one step after durable intent. Written means publication occurred
    /// but indexing or post-write validation failed and requires review.
    pub fn apply(
        &self,
        index: usize,
        cache_dir: &Path,
        admit: impl FnOnce(&Metadata) -> Result<()>,
    ) -> Result<()> {
        let item = self.changes.get(index).ok_or(Error::Invalid("unknown tag step"))?;
        let mut db = cache::open(cache_dir)?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let file = self.check(item)?;
        admit(&file.metadata()?)?;
        self.check(item)?;
        file::write(&file, FIELD, Some(&item.before), &item.after)?;
        let verify = || -> Result<()> {
            self.verify_root()?;
            let after = file.metadata()?;
            let named = child(&self.root, &item.relative)?.metadata()?;
            if stamp(&named) != stamp(&after) {
                return Err(Error::Conflict);
            }
            file::verify(&file, FIELD, &item.after)?;
            cache::put(&tx, &after, FIELD, &item.after, true)?;
            file::verify(&file, FIELD, &item.after)?;
            if stamp(&child(&self.root, &item.relative)?.metadata()?) != stamp(&after) {
                return Err(Error::Conflict);
            }
            tx.commit()?;
            Ok(())
        };
        verify().map_err(|e| Error::Written(Box::new(e)))
    }
}
