//! Private foreground mounts. Backing files have no directory entry and die
//! with their last descriptor, including after SIGKILL.
use fuser::{
    FileAttr, FileType, Filesystem, MountOption, ReplyAttr, ReplyData, ReplyDirectory, ReplyEmpty,
    ReplyEntry, ReplyOpen, Request,
};
use hics_fm_backend_archive::{Address, Archive};

use std::{
    collections::{BTreeMap, HashMap},
    ffi::{OsStr, OsString},
    fs::File,
    io::{self, Write},
    os::unix::{ffi::OsStrExt, fs::FileExt},
    path::PathBuf,
    time::{Duration, UNIX_EPOCH},
};

const BUDGET: u64 = 512 << 20;

struct Node {
    parent: u64,
    member: Option<usize>,
    size: u64,
    children: BTreeMap<OsString, u64>,
}
impl Node {
    fn new(parent: u64) -> Self {
        Self { parent, member: None, size: 0, children: BTreeMap::new() }
    }
    fn ttl(&self) -> Duration {
        Duration::from_secs(if self.member.is_some() { 1 } else { 5 })
    }
    fn kind(&self) -> FileType {
        if self.member.is_some() { FileType::RegularFile } else { FileType::Directory }
    }
    fn attr(&self, ino: u64) -> FileAttr {
        FileAttr {
            ino,
            size: self.size,
            blocks: self.size.div_ceil(512),
            atime: UNIX_EPOCH,
            mtime: UNIX_EPOCH,
            ctime: UNIX_EPOCH,
            crtime: UNIX_EPOCH,
            kind: self.kind(),
            perm: if self.member.is_some() { 0o400 } else { 0o500 },
            nlink: 1,
            uid: rustix::process::getuid().as_raw(),
            gid: rustix::process::getgid().as_raw(),
            rdev: 0,
            blksize: 4096,
            flags: 0,
        }
    }
}
struct Backing {
    file: File,
    used: u64,
    pins: u64,
}
struct View {
    archive: Archive,
    nodes: HashMap<u64, Node>,
    cache: HashMap<u64, Backing>,
    bytes: u64,
    clock: u64,
    root: PathBuf,
}
impl View {
    fn new(archive: Archive, root: PathBuf) -> io::Result<Self> {
        let mut nodes = HashMap::from([(1, Node::new(1))]);
        let mut next = 2;
        for (index, path, dir, size) in archive.mount_members() {
            let mut parent = 1;
            for part in path.split(|b| *b == b'/') {
                let name = OsStr::from_bytes(part);
                let parent_node =
                    nodes.get(&parent).ok_or_else(|| io::Error::other("missing mount parent"))?;
                if parent_node.member.is_some() {
                    return Err(io::Error::other("non-directory parent"));
                }
                let child = if let Some(id) = parent_node.children.get(name) {
                    *id
                } else {
                    if next > 200_000 {
                        return Err(io::Error::other("mount node limit"));
                    }
                    let id = next;
                    next += 1;
                    nodes
                        .entry(parent)
                        .or_insert_with(|| Node::new(1))
                        .children
                        .insert(name.to_owned(), id);
                    nodes.insert(id, Node::new(parent));
                    id
                };
                parent = child;
            }
            let node = nodes.get_mut(&parent).ok_or(io::ErrorKind::InvalidData)?;
            if node.member.is_some() || (!dir && !node.children.is_empty()) {
                return Err(io::Error::other("ambiguous member"));
            }
            if !dir {
                node.member = Some(index);
                node.size = size;
            }
        }
        Ok(Self { archive, nodes, cache: HashMap::new(), bytes: 0, clock: 0, root })
    }
    fn evict(&mut self, incoming: u64) -> Result<(), i32> {
        while self.bytes + incoming > BUDGET || self.cache.len() >= 256 {
            let Some((&ino, _)) =
                self.cache.iter().filter(|(_, b)| b.pins == 0).min_by_key(|(_, b)| b.used)
            else {
                break;
            };
            let bytes = self.nodes.get(&ino).ok_or(libc::EIO)?.size;
            self.bytes = self.bytes.checked_sub(bytes).ok_or(libc::EIO)?;
            self.cache.remove(&ino);
        }
        Ok(())
    }
    fn pin(&mut self, ino: u64) -> Result<(), i32> {
        self.clock += 1;
        if let Some(b) = self.cache.get_mut(&ino) {
            b.used = self.clock;
            b.pins += 1;
            return Ok(());
        }
        let node = self.nodes.get(&ino).ok_or(libc::ENOENT)?;
        let index = node.member.ok_or(libc::EISDIR)?;
        let size = node.size;
        if size > BUDGET {
            return Err(libc::EFBIG);
        }
        self.evict(size)?;
        if self.bytes + size > BUDGET || self.cache.len() >= 256 {
            return Err(libc::ENOSPC);
        }
        let mut file =
            tempfile::tempfile_in(&self.root).map_err(|e| e.raw_os_error().unwrap_or(libc::EIO))?;
        self.archive.materialize_member(index, &mut file).map_err(|_| libc::EIO)?;
        self.cache.insert(ino, Backing { file, used: self.clock, pins: 1 });
        self.bytes += size;
        Ok(())
    }
}
impl Filesystem for View {
    fn lookup(&mut self, _: &Request<'_>, parent: u64, name: &OsStr, reply: ReplyEntry) {
        if let Some(&ino) = self.nodes.get(&parent).and_then(|n| n.children.get(name)) {
            let Some(child) = self.nodes.get(&ino) else { return reply.error(libc::EIO) };
            reply.entry(&child.ttl(), &child.attr(ino), 0);
        } else {
            reply.error(libc::ENOENT);
        }
    }
    fn getattr(&mut self, _: &Request<'_>, ino: u64, _: Option<u64>, reply: ReplyAttr) {
        if let Some(node) = self.nodes.get(&ino) {
            reply.attr(&node.ttl(), &node.attr(ino));
        } else {
            reply.error(libc::ENOENT);
        }
    }
    fn readdir(
        &mut self,
        _: &Request<'_>,
        ino: u64,
        _: u64,
        offset: i64,
        mut reply: ReplyDirectory,
    ) {
        let Some(node) = self.nodes.get(&ino) else { return reply.error(libc::ENOENT) };
        if node.member.is_some() {
            return reply.error(libc::ENOTDIR);
        }
        let Ok(start) = usize::try_from(offset) else { return reply.error(libc::EINVAL) };
        let entries = [(ino, OsStr::new(".")), (node.parent, OsStr::new(".."))]
            .into_iter()
            .chain(node.children.iter().map(|(name, id)| (*id, name.as_os_str())));
        for (i, (id, name)) in entries.enumerate().skip(start) {
            let Some(child) = self.nodes.get(&id) else { return reply.error(libc::EIO) };
            if reply.add(id, i64::try_from(i + 1).unwrap_or(i64::MAX), child.kind(), name) {
                break;
            }
        }
        reply.ok();
    }
    fn open(&mut self, _: &Request<'_>, ino: u64, flags: i32, reply: ReplyOpen) {
        if flags & (libc::O_ACCMODE | libc::O_TRUNC) != 0 {
            return reply.error(libc::EROFS);
        }
        match self.pin(ino) {
            Ok(()) => reply.opened(ino, 0),
            Err(e) => reply.error(e),
        }
    }
    fn read(
        &mut self,
        _: &Request<'_>,
        ino: u64,
        _: u64,
        offset: i64,
        size: u32,
        _: i32,
        _: Option<u64>,
        reply: ReplyData,
    ) {
        let Some(b) = self.cache.get_mut(&ino) else { return reply.error(libc::EBADF) };
        let Ok(at) = u64::try_from(offset) else { return reply.error(libc::EINVAL) };
        self.clock += 1;
        b.used = self.clock;
        let mut data = vec![0; size.min(1 << 20) as usize];
        match b.file.read_at(&mut data, at) {
            Ok(n) => match data.get(..n) {
                Some(bytes) => reply.data(bytes),
                None => reply.error(libc::EIO),
            },
            Err(_) => reply.error(libc::EIO),
        }
    }
    fn release(
        &mut self,
        _: &Request<'_>,
        ino: u64,
        _: u64,
        _: i32,
        _: Option<u64>,
        _: bool,
        reply: ReplyEmpty,
    ) {
        if let Some(b) = self.cache.get_mut(&ino) {
            b.pins = b.pins.saturating_sub(1);
        }
        reply.ok();
    }
}

fn sharing(requested: bool, config: &str) -> io::Result<bool> {
    if !requested {
        return Ok(false);
    }
    if !config
        .lines()
        .any(|line| line.split('#').next().is_some_and(|s| s.trim() == "user_allow_other"))
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "archive.fuse_allow_other requires user_allow_other in /etc/fuse.conf",
        ));
    }
    Ok(true)
}

pub(super) fn run(args: Vec<OsString>) -> Result<(), Box<dyn std::error::Error>> {
    let (path, requested) = match args.as_slice() {
        [path] => (path, false),
        [path, flag] if flag == "--archive.fuse_allow_other=true" => (path, true),
        [path, flag] if flag == "--archive.fuse_allow_other=false" => (path, false),
        _ => {
            return Err(crate::Usage(
                "archive mount ABSOLUTE_ARCHIVE [--archive.fuse_allow_other=true|false]",
            )
            .into());
        },
    };
    let config = if requested {
        std::fs::read_to_string("/etc/fuse.conf").map_err(|e| {
            io::Error::new(
                e.kind(),
                format!("cannot check user_allow_other in /etc/fuse.conf: {e}"),
            )
        })?
    } else {
        String::new()
    };
    let share = sharing(requested, &config)?;
    let uri = crate::extract::absolute(path).map_err(|e| -> Box<dyn std::error::Error> { e })?;
    let addr = Address::parse(Address::container_root(&uri)?.as_str(), 1)?;
    let lease = hics_fm_backend_archive::mount_runtime::Lease::acquire()?;
    let path = lease.path();
    let view = View::new(Archive::open(addr)?, lease.backing_root().to_owned())?;
    use MountOption as M;
    // fuser 0.16 adds allow_other for M::AutoUnmount. Use the libfuse3
    // spelling directly so both kernel and userspace retain owner-only ACLs.
    let mut opts = vec![
        M::RO,
        M::NoDev,
        M::NoSuid,
        M::NoExec,
        M::DefaultPermissions,
        M::Subtype("hics-archive".into()),
        M::FSName("hics-archive".into()),
        M::CUSTOM("auto_unmount".into()),
    ];
    if share {
        opts.push(M::AllowOther);
    }
    let mut session = fuser::Session::new(view, path, &opts)?;
    writeln!(io::stdout().lock(), "{}", serde_json::to_string(path)?)?;
    session.run()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn sharing_requires_both_explicit_opt_in_and_exact_system_directive() {
        for text in ["", "# user_allow_other", "user_allow_other=1", "user_allow_other extra"] {
            assert!(
                super::sharing(true, text).is_err(),
                "accepted invalid fuse.conf directive {text:?}"
            );
        }
        let enabled = "  user_allow_other # administrator choice";
        assert!(
            matches!(super::sharing(false, enabled), Ok(false)),
            "sharing enabled without explicit request"
        );
        assert!(
            matches!(super::sharing(true, enabled), Ok(true)),
            "sharing rejected despite both permissions"
        );
    }
}
