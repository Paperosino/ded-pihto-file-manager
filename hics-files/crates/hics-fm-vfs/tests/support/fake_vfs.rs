//! Single-directory fixture. Mutation requires exclusive access, snapshots own their data.
use hics_fm_core::{EntryId, EntryName, Uri};
use hics_fm_vfs::*;
use std::{collections::BTreeMap, future::Future, io, num::NonZeroUsize, pin::Pin};
use tokio::sync::mpsc;

pub struct FakeVfs<C> {
    files: BTreeMap<Vec<u8>, Vec<u8>>,
    quota: usize,
    used: usize,
    sequence: u64,
    clock: C,
    pub events: Vec<(u64, u64, Uri)>,
    pub read_only: bool,
    pub partial: Option<NonZeroUsize>,
}

fn error(kind: i32, path: &Uri) -> VfsError {
    VfsError::from_write(io::Error::from_raw_os_error(kind), path)
}
fn leaf(path: &Uri) -> Result<&[u8], VfsError> {
    path.local_bytes()
        .strip_prefix(b"/")
        .filter(|p| !p.is_empty() && !p.contains(&b'/'))
        .ok_or_else(|| VfsError::NotFound { uri: path.clone() })
}
impl<C: Fn() -> u64> FakeVfs<C> {
    pub fn new(seed: u64, clock: C, quota: usize) -> Self {
        Self {
            files: BTreeMap::new(),
            quota,
            used: 0,
            sequence: seed,
            clock,
            events: vec![],
            read_only: false,
            partial: None,
        }
    }
    pub fn put(&mut self, path: &Uri, data: &[u8], exclusive: bool) -> Result<(), VfsError> {
        let key = leaf(path)?;
        if self.read_only {
            return Err(error(libc::EROFS, path));
        }
        let previous = self.files.get(key);
        if exclusive && previous.is_some() {
            return Err(error(libc::EEXIST, path));
        }
        let other = self.used - previous.map_or(0, Vec::len);
        if data.len() > self.quota - other {
            return Err(error(libc::ENOSPC, path));
        }
        self.files.insert(key.to_vec(), data.to_vec());
        self.used = other + data.len();
        self.sequence = self.sequence.wrapping_add(1);
        self.events.push(((self.clock)(), self.sequence, path.clone()));
        Ok(())
    }
    pub fn read_at(&self, path: &Uri, offset: usize, len: usize) -> Result<&[u8], VfsError> {
        let data =
            self.files.get(leaf(path)?).ok_or_else(|| VfsError::NotFound { uri: path.clone() })?;
        let tail = data.get(offset..).unwrap_or_default();
        Ok(&tail[..tail.len().min(self.limit(len))])
    }
    fn limit(&self, n: usize) -> usize {
        self.partial.map_or(n, |cap| cap.get().min(n))
    }
}
type Reply<T> = Pin<Box<dyn Future<Output = Result<T, VfsError>> + Send + Sync>>;
fn check(cx: &OpContext) -> Result<(), VfsError> {
    if cx.cancellation.is_cancelled() {
        return Err(VfsError::Cancelled);
    }
    if cx.deadline.is_some() {
        return Err(VfsError::Unsupported { op: "wall deadline", scheme: "fake" });
    }
    Ok(())
}
impl<C: Fn() -> u64 + Send + Sync + 'static> VfsBackend for FakeVfs<C> {
    fn filesystem_space(&self, path: &Uri, cx: OpContext) -> Reply<FilesystemSpace> {
        let root = path.local_bytes() == b"/";
        let info = FilesystemSpace {
            available_bytes: (self.quota - self.used) as u128,
            total_bytes: self.quota as u128,
            allocation_unit: 1,
            read_only: self.read_only,
            max_name_bytes: None,
        };
        Box::pin(async move {
            check(&cx)?;
            if !root {
                return Err(VfsError::Unsupported { op: "space outside root", scheme: "fake" });
            }
            Ok(info)
        })
    }
    fn stat(&self, path: &Uri, _: Follow, _: StatSync, cx: OpContext) -> Reply<StatxLike> {
        let path = path.clone();
        let size = leaf(&path).ok().and_then(|k| self.files.get(k)).map(|d| d.len() as u64);
        Box::pin(async move {
            check(&cx)?;
            let kind = if path.local_bytes() == b"/" {
                EntryKind::Directory
            } else if size.is_some() {
                EntryKind::File
            } else {
                return Err(VfsError::NotFound { uri: path });
            };
            Ok(StatxLike {
                kind,
                size,
                mask: 0,
                mode: None,
                nlink: None,
                uid: None,
                gid: None,
                ino: None,
                blocks: None,
                blksize: 1,
                atime: None,
                mtime: None,
                ctime: None,
                btime: None,
                dev: (0, 0),
                rdev: (0, 0),
                mnt_id: None,
                attributes: 0,
                attributes_mask: 0,
                local_identity: None,
            })
        })
    }
    fn list(&self, path: &Uri, opts: ListOptions, cx: OpContext) -> Result<DirStream, VfsError> {
        check(&cx)?;
        if path.local_bytes() != b"/" {
            return Err(VfsError::NotFound { uri: path.clone() });
        }
        if opts.expected_directory.is_some() {
            return Err(VfsError::Unsupported { op: "checked list", scheme: "fake" });
        }
        if !(256..=4096).contains(&opts.batch_max) {
            return Err(VfsError::InvalidInput("batch_max".into()));
        }
        let mut rows = Vec::new();
        for (i, (key, data)) in self.files.iter().enumerate() {
            let name =
                EntryName::new(key.clone()).map_err(|e| VfsError::InvalidInput(e.to_string()))?;
            if !opts.include_hidden && name.is_hidden() {
                continue;
            }
            let mut row = DirEntry::new(EntryId(i as u64 + 1), name, EntryKind::File);
            row.size = Some(data.len() as u64);
            rows.push(row);
        }
        let limit = self.limit(opts.batch_max);
        let (tx, rx) = mpsc::channel(1);
        let epoch = cx.generation;
        let worker = tokio::spawn(async move {
            let mut items = rows.into_iter();
            loop {
                let entries = items.by_ref().take(limit).collect();
                let done = items.len() == 0;
                if tx.send(Ok(DirectoryBatch::new(epoch, entries, done))).await.is_err() || done {
                    break;
                }
            }
        });
        Ok(DirStream::new(rx, cx, worker))
    }
}
