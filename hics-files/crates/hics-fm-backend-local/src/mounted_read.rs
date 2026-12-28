//! Bounded remote file operations. Paths stay out of argv and the environment.
pub(crate) mod access;
pub(crate) mod activation;
pub(crate) mod deposit;
pub(crate) mod directory;
mod entries;
pub(crate) mod links;
pub(crate) mod mkdir;
pub(crate) mod receipt;
pub(crate) mod recycle;
pub(crate) mod remove;
pub(crate) mod rename;
pub(crate) mod transfer;
pub(super) use entries::{observe, width};
mod locality;
mod mutation_wire;
mod open;
pub(crate) mod properties;
pub(crate) mod reclaim;
pub(crate) mod recycled_view;
mod stat;
mod stat_wire;
use hics_fm_core::Uri;
use hics_fm_vfs::{
    OpContext, ReadRequest, VfsError,
    child_guard::{Kill, clean_descriptors},
};
pub(super) use open::{list_relative, list_remote, open_remote, pin_tree};
use rustix::process::{Pid, Signal};
pub(super) use stat::{remote_stat, space_path};
use std::{
    fs::File,
    io::{self, Read, Write},
    process::{Command, ExitCode, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::sync::{Semaphore, SemaphorePermit, oneshot};

const FLAG: &str = "--hics-mounted-pread";
const DIRECTORY: &str = "--hics-mounted-getdents";
const SPACE: &str = "--hics-mounted-space";
const SUCCESS: u8 = 47;
const MAX: usize = 1024 * 1024;
static FIELDS: std::sync::OnceLock<properties::FieldReader> = std::sync::OnceLock::new();
static REGISTERED: AtomicBool = AtomicBool::new(false);
static CHILDREN: Semaphore = Semaphore::const_new(4);

/// Check both the edited object and its metadata cache on a blocking worker.
/// Unknown mounts and redirects require the supervised editor.
#[must_use]
pub fn local_annotation(uri: &Uri, cache: &std::path::Path) -> bool {
    locality::annotation(uri, cache)
}

// O_PATH on fd 0 yields POLLNVAL during Rust startup. The runtime opens
// an extra /dev/null, which must not be whitelisted by clean_descriptors.
// Queue exactly one pinned directory before exec on a fresh socket pair.
fn space_channel(directory: &File) -> io::Result<Stdio> {
    use std::os::{fd::OwnedFd, unix::net::UnixDatagram};
    let (writer, reader) = UnixDatagram::pair()?;
    send_descriptor(&writer, directory)?;
    Ok(Stdio::from(OwnedFd::from(reader)))
}

fn send_descriptor(writer: impl std::os::fd::AsFd, file: &File) -> io::Result<()> {
    use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags, sendmsg};
    use std::{mem::MaybeUninit, os::fd::AsFd};
    let handles = [file.as_fd()];
    let mut buffer = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut control = SendAncillaryBuffer::new(&mut buffer);
    if !control.push(SendAncillaryMessage::ScmRights(&handles))
        || sendmsg(writer, &[io::IoSlice::new(b"S")], &mut control, SendFlags::DONTWAIT)? != 1
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}

fn receive_descriptor(input: impl std::os::fd::AsFd) -> io::Result<std::os::fd::OwnedFd> {
    use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, ReturnFlags, recvmsg};
    let mut buffer = [std::mem::MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut control = RecvAncillaryBuffer::new(&mut buffer);
    let mut tag = [0];
    let packet = recvmsg(
        input,
        &mut [io::IoSliceMut::new(&mut tag)],
        &mut control,
        RecvFlags::DONTWAIT | RecvFlags::CMSG_CLOEXEC,
    )?;
    if packet.bytes != 1
        || tag != *b"S"
        || packet.flags.intersects(ReturnFlags::CTRUNC | ReturnFlags::TRUNC)
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut messages = control.drain();
    let Some(RecvAncillaryMessage::ScmRights(mut rights)) = messages.next() else {
        return Err(io::ErrorKind::InvalidData.into());
    };
    let fd = rights.next().ok_or(io::ErrorKind::InvalidData)?;
    if rights.next().is_some() || messages.next().is_some() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(fd)
}

fn serve(
    operation: &str,
    offset: u64,
    length: usize,
    fields: Option<properties::FieldReader>,
) -> io::Result<()> {
    use rustix::fs::{FileType, fstat};
    let input = io::stdin();
    let mut output = io::stdout().lock();
    if FileType::from_raw_mode(fstat(&output)?.st_mode) != FileType::Fifo {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let kind = FileType::from_raw_mode(fstat(&input)?.st_mode);
    if matches!(operation, recycled_view::LIST | recycled_view::SIZE) {
        if kind != FileType::Socket || offset > 1 || length != 0 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        return recycled_view::serve(operation, offset == 1, &input, &mut output);
    }
    if matches!(operation, recycle::RESTORE | recycle::PURGE) {
        if kind != FileType::Socket || offset != 0 || length != recycle::LIMIT {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        return recycle::serve(operation, &input, &mut output);
    }
    if operation == deposit::FLAG {
        if kind != FileType::Socket || offset != 0 || length != recycle::LIMIT {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        return deposit::serve(&input, &mut output);
    }
    if operation == receipt::FLAG {
        if kind != FileType::Socket || offset != 0 || length != receipt::LIMIT {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        return receipt::serve(&input, &mut output);
    }
    if operation == reclaim::FLAG {
        if kind != FileType::Socket || offset != 0 || length != 0 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        return reclaim::serve(&input);
    }
    if operation == transfer::FLAG {
        if kind != FileType::Socket || offset != 0 || length != transfer::LIMIT {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        return transfer::serve(&input, &mut output);
    }
    if matches!(
        operation,
        activation::OPEN | activation::EXTERNAL | activation::PIN | activation::SIZE
    ) {
        if kind != FileType::Socket || offset != 0 || length != activation::LIMIT {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        return activation::serve(operation, &input, &mut output);
    }
    if matches!(operation, access::MODE | access::ACL) {
        if kind != FileType::Socket || length != access::MAX_REPLY || offset != 0 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut reply = Vec::new();
        access::serve(operation, &input, &mut reply)?;
        output.write_all(&reply)?;
        return output.flush();
    }
    if matches!(operation, directory::SYNC | directory::TREE) {
        if kind != FileType::Socket || length != mkdir::MAX_REPLY {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        return directory::serve(operation, offset, &input, &mut output);
    }
    if matches!(
        operation,
        rename::FLAG | remove::FILE | remove::DIR | links::HARD | links::SOFT | links::META
    ) {
        if kind != FileType::Socket || length != mkdir::MAX_REPLY || offset != 0 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut reply = Vec::with_capacity(length + 4);
        if operation == rename::FLAG {
            rename::serve(&input, &mut reply)?;
        } else if matches!(operation, links::HARD | links::SOFT | links::META) {
            links::serve(operation, &input, &mut reply)?;
        } else {
            remove::serve(operation, &input, &mut reply)?;
        }
        output.write_all(&reply)?;
        return output.flush();
    }
    if matches!(operation, mkdir::FLAG | mkdir::FILE) {
        if kind != FileType::Socket || length != mkdir::MAX_REPLY {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        return mkdir::serve(operation, &input, &mut output, offset);
    }
    if operation == entries::FLAG {
        if kind != FileType::Socket || length != entries::MAX_REPLY {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        return entries::serve(&input, &mut output, offset);
    }
    if operation == properties::ACL {
        if kind != FileType::Socket || offset != 0 || length != properties::LIMIT {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        return properties::serve_acl(&input, &mut output);
    }
    if matches!(operation, properties::FLAG | properties::FIELDS) {
        if kind != FileType::Socket || offset != 0 || length != properties::LIMIT {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let reader = if operation == properties::FIELDS {
            Some(fields.ok_or(io::ErrorKind::Unsupported)?)
        } else {
            None
        };
        return properties::serve(&input, &mut output, reader);
    }
    if operation == stat::PINNED {
        if kind != FileType::Directory || length != stat_wire::MAX_BYTES {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        return stat::pinned(&input, &mut output, offset);
    }
    if operation == stat::FLAG {
        if kind != FileType::Socket || length != stat_wire::MAX_BYTES {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        return stat::serve(&input, &mut output, offset);
    }
    if matches!(
        operation,
        open::OPEN | open::LIST | open::GUARDED | open::TREE_ROOT | open::TREE_CHILD
    ) {
        if kind != FileType::Socket || offset != 0 || length != 0 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        return open::serve_open(operation, &input, &mut output);
    }
    if operation == SPACE || operation == stat::SPACE_PATH {
        if kind != FileType::Socket || offset != 0 || length != crate::space::WIRE_BYTES {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        use std::os::fd::AsRawFd;
        let directory = if operation == SPACE {
            let fd = receive_descriptor(&input)?;
            if FileType::from_raw_mode(fstat(&fd)?.st_mode) != FileType::Directory {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            Ok(File::from(fd))
        } else {
            crate::space::open_directory(&open::receive_name(&input)?)
        };
        match directory.and_then(|dir| crate::space::sample(dir.as_raw_fd(), true)) {
            Ok(values) => {
                output.write_all(&0_i32.to_le_bytes())?;
                for value in values {
                    output.write_all(&value.to_le_bytes())?;
                }
            },
            Err(e) => output.write_all(&e.raw_os_error().unwrap_or(libc::EIO).to_le_bytes())?,
        }
        return output.flush();
    }
    let mut bytes = vec![0; length];
    let result = match operation {
        DIRECTORY
            if kind == FileType::Directory
                && offset == 0
                && (32 * 1024..=256 * 1024).contains(&length) =>
        {
            use std::os::fd::AsRawFd;
            crate::sys::read_directory(input.as_raw_fd(), &mut bytes)
        },
        FLAG if kind == FileType::RegularFile => {
            rustix::io::pread(&input, bytes.as_mut_slice(), offset).map_err(io::Error::from)
        },
        _ => return Err(io::ErrorKind::InvalidInput.into()),
    };
    match result {
        Ok(n) => {
            bytes.truncate(n);
            output.write_all(&0_i32.to_le_bytes())?;
            output.write_all(&bytes)?;
        },
        Err(e) => output.write_all(&e.raw_os_error().unwrap_or(libc::EIO).to_le_bytes())?,
    }
    output.flush()
}

/// Dispatch before starting Qt or Tokio. Embedders must opt in to self-exec.
#[must_use]
pub fn mounted_read_process() -> Option<ExitCode> {
    mounted_read_with_fields(None)
}

/// Register a host metadata reader before Qt startup. It runs only in the
/// authenticated, supervised fields child with an explicit profile.
#[must_use]
pub fn mounted_read_with_fields(fields: Option<properties::FieldReader>) -> Option<ExitCode> {
    let uid = rustix::process::getuid();
    let allowed = !uid.is_root() && uid == rustix::process::geteuid();
    let mut args = std::env::args_os().skip(1);
    let flag = args.next();
    let operation = match flag.as_deref().and_then(std::ffi::OsStr::to_str) {
        Some(
            op @ (FLAG
            | SPACE
            | DIRECTORY
            | open::OPEN
            | open::LIST
            | open::TREE_ROOT
            | open::TREE_CHILD
            | open::GUARDED
            | mkdir::FLAG
            | mkdir::FILE
            | rename::FLAG
            | links::HARD
            | links::SOFT
            | links::META
            | directory::SYNC
            | reclaim::FLAG
            | transfer::FLAG
            | activation::OPEN
            | activation::EXTERNAL
            | activation::PIN
            | activation::SIZE
            | access::MODE
            | access::ACL
            | directory::TREE
            | receipt::FLAG
            | deposit::FLAG
            | recycle::RESTORE
            | recycle::PURGE
            | recycled_view::LIST
            | recycled_view::SIZE
            | remove::FILE
            | remove::DIR
            | entries::FLAG
            | properties::ACL
            | properties::FIELDS
            | properties::FLAG
            | stat::PINNED
            | stat::FLAG
            | stat::SPACE_PATH),
        ) => op,
        _ => {
            if let Some(reader) = fields {
                FIELDS.get_or_init(|| reader);
            }
            REGISTERED.store(allowed, Ordering::Release);
            return None;
        },
    };
    if !allowed {
        return Some(ExitCode::FAILURE);
    }
    let parent = args
        .next()
        .and_then(|v| v.to_str()?.parse::<i32>().ok())
        .filter(|n| *n > 0)
        .and_then(Pid::from_raw);
    let offset = args.next().and_then(|v| v.to_str()?.parse::<u64>().ok());
    let length = args.next().and_then(|v| v.to_str()?.parse::<usize>().ok());
    let (Some(offset), Some(length)) = (offset, length) else { return Some(ExitCode::FAILURE) };
    if args.next().is_some()
        || length > MAX
        || offset.checked_add(length as u64).is_none()
        || rustix::process::set_parent_process_death_signal(Some(Signal::KILL)).is_err()
        || parent.is_none()
        || rustix::process::getppid() != parent
        || !clean_descriptors().unwrap_or(false)
        || serve(operation, offset, length, fields).is_err()
    {
        return Some(ExitCode::FAILURE);
    }
    Some(ExitCode::from(SUCCESS))
}

pub(super) fn registered() -> bool {
    REGISTERED.load(Ordering::Acquire)
}

pub(super) fn remote(file: &File) -> bool {
    // Do not issue fstatfs just to decide whether it is safe to issue fstatfs.
    registered()
        && crate::listing_volume::mounted(file)
            .map_or(true, |key| crate::listing_volume::network(&key.filesystem))
}

fn receive(mut pipe: impl Read, length: usize) -> io::Result<Vec<u8>> {
    let mut header = [0; 4];
    pipe.read_exact(&mut header)?;
    let errno = i32::from_le_bytes(header);
    if errno != 0 {
        return Err(io::Error::from_raw_os_error(errno));
    }
    let mut bytes = Vec::with_capacity(length);
    pipe.take(length as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > length {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}

fn reap<T>(
    _permit: SemaphorePermit<'static>,
    prepare: impl FnOnce() -> io::Result<Command>,
    decode: impl FnOnce(std::process::ChildStdout) -> io::Result<T>,
    started: oneshot::Sender<Kill>,
    recovery: Option<std::os::unix::net::UnixDatagram>,
) -> io::Result<T> {
    if started.is_closed() {
        return Err(io::ErrorKind::Interrupted.into());
    }
    // Command owns a second copy of stdin. Its close may itself wait for
    // FUSE FLUSH. Drop it on this thread before returning the permit.
    let mut cmd = prepare()?;
    if started.is_closed() {
        return Err(io::ErrorKind::Interrupted.into());
    }
    let mut child = cmd.spawn()?;
    let guard = match Kill::arm(&child) {
        Ok(guard) => guard,
        Err(error) => {
            if let Err(e) = child.kill() {
                tracing::warn!(target:"hics_files", component="mounted_read", kind=?e.kind(), "kill failed");
            }
            child.wait()?;
            return Err(error);
        },
    };
    // A disconnected receiver drops the pidfd guard immediately. Keep the
    // permit in this thread until wait(), including uninterruptible I/O.
    drop(started.send(guard));
    let bytes = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::from(io::ErrorKind::BrokenPipe))
        .and_then(decode);
    let status = child.wait()?;
    if status.code() != Some(i32::from(SUCCESS)) {
        if let Some(reader) = recovery {
            if let Err(error) = reclaim::run(reader) {
                tracing::warn!(kind=?error.kind(),"interrupted copy cleanup failed");
            }
        }
        return Err(io::ErrorKind::BrokenPipe.into());
    }
    bytes
}

async fn supervise(
    file: Arc<File>,
    flag: &'static str,
    offset: u64,
    length: usize,
) -> io::Result<Vec<u8>> {
    let permit = CHILDREN.acquire().await.map_err(|_| io::ErrorKind::Interrupted)?;
    // Queueing many reads must not duplicate a descriptor per waiter.
    launch(permit, flag, offset, length, move || {
        if flag == SPACE || flag == activation::SIZE {
            space_channel(&file)
        } else {
            Ok(Stdio::from(file.try_clone()?))
        }
    })
    .await
}

async fn launch(
    permit: SemaphorePermit<'static>,
    flag: &'static str,
    offset: u64,
    length: usize,
    input: impl FnOnce() -> io::Result<Stdio> + Send + 'static,
) -> io::Result<Vec<u8>> {
    launch_with(permit, flag, offset, length, input, move |pipe| receive(pipe, length), None).await
}

async fn launch_with<T: Send + 'static>(
    permit: SemaphorePermit<'static>,
    flag: &'static str,
    offset: u64,
    length: usize,
    input: impl FnOnce() -> io::Result<Stdio> + Send + 'static,
    decode: impl FnOnce(std::process::ChildStdout) -> io::Result<T> + Send + 'static,
    recovery: Option<std::os::unix::net::UnixDatagram>,
) -> io::Result<T> {
    let prepare = move || {
        let mut cmd = Command::new("/proc/self/exe");
        cmd.arg(flag)
            .arg(std::process::id().to_string())
            .arg(offset.to_string())
            .arg(length.to_string())
            .current_dir("/")
            .env_clear()
            .stdin(input()?)
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        Ok(cmd)
    };
    let (started, ready) = oneshot::channel();
    let (done, result) = oneshot::channel();
    std::thread::Builder::new().name("mounted-pread".into()).spawn(move || {
        let _delivered = done.send(reap(permit, prepare, decode, started, recovery));
    })?;
    let _guard = ready.await.ok();
    result.await.map_err(|_| io::ErrorKind::BrokenPipe)?
}

pub(super) fn read(
    file: Arc<File>,
    uri: Uri,
    offset: u64,
    length: usize,
    cx: OpContext,
) -> ReadRequest {
    request(file, uri, FLAG, offset, length, cx)
}

pub(super) fn space(file: Arc<File>, uri: Uri, cx: OpContext) -> ReadRequest {
    request(file, uri, SPACE, 0, crate::space::WIRE_BYTES, cx)
}

/// Observe the same open directory even when the path has been replaced.
pub(super) fn directory_stat(
    file: &Arc<File>,
    uri: &Uri,
    sync: hics_fm_vfs::StatSync,
    cx: &OpContext,
) -> Result<hics_fm_vfs::StatxLike, VfsError> {
    let mode = match sync {
        hics_fm_vfs::StatSync::Cached => 0,
        hics_fm_vfs::StatSync::Refresh => 2,
        _ => return Err(VfsError::Unsupported { op: "stat", scheme: "file" }),
    };
    let runtime = tokio::runtime::Handle::try_current()
        .map_err(|e| VfsError::worker_failure("mounted.directory.stat", e))?;
    let bytes = runtime.block_on(request(
        file.clone(),
        uri.clone(),
        stat::PINNED,
        mode,
        stat_wire::MAX_BYTES,
        crate::handle::bounded(cx.child()),
    ))?;
    stat_wire::decode(&bytes).map_err(|e| VfsError::from_io(e, uri))
}

/// Called exclusively by the blocking listing producer. The descriptor clone
/// shares the directory cursor. Never retry a failed child on that same cursor.
pub(super) fn directory(
    file: &Arc<File>,
    uri: &Uri,
    length: usize,
    cx: &OpContext,
) -> Result<Vec<u8>, VfsError> {
    let runtime = tokio::runtime::Handle::try_current()
        .map_err(|e| VfsError::worker_failure("mounted.directory.runtime", e))?;
    runtime.block_on(request(
        file.clone(),
        uri.clone(),
        DIRECTORY,
        0,
        length,
        crate::handle::bounded(cx.child()),
    ))
}

fn request(
    file: Arc<File>,
    uri: Uri,
    flag: &'static str,
    offset: u64,
    length: usize,
    cx: OpContext,
) -> ReadRequest {
    hics_fm_vfs::boxed_request(async move {
        cx.check()?;
        tokio::runtime::Handle::try_current()
            .map_err(|e| VfsError::worker_failure("mounted.read.runtime", e))?;
        let deadline =
            cx.deadline.ok_or_else(|| VfsError::InvalidInput("missing read deadline".into()))?;
        tokio::select! {
            biased;
            _ = cx.cancellation.cancelled() => Err(VfsError::Cancelled),
            _ = tokio::time::sleep_until(deadline.into()) => Err(VfsError::Timeout),
            result = supervise(file, flag, offset, length) => {
                cx.check()?;
                result.map_err(|e| VfsError::from_io(e,&uri))
            }
        }
    })
}

/// Resolve one mount snapshot per batch, before touching any target.
/// A bind mount can cover one file without covering its siblings.
pub(super) fn isolate(uris: &[Uri]) -> bool {
    use std::os::unix::ffi::OsStrExt;
    if !registered() {
        return false;
    }
    let Ok(plan) = hics_fm_vfs::mounts::cached_plan() else {
        return true;
    };
    uris.iter().any(|uri| {
        let path = std::path::Path::new(std::ffi::OsStr::from_bytes(uri.local_bytes()));
        // Uri preserves a/.. because a may be a symlink. A lexical mount
        // prefix cannot tell which filesystem the kernel will cross here.
        path.components().any(|c| c == std::path::Component::ParentDir)
            || plan.at(path).is_none_or(|v| crate::listing_volume::network(&v.key.filesystem))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        os::{fd::OwnedFd, unix::net::UnixStream},
        time::Duration,
    };

    #[test]
    fn response_rejects_truncation_overrun_and_preserves_errno() -> io::Result<()> {
        assert!(
            receive(&[0_u8; 3][..], 1).is_err(),
            "the reader must reject a truncated response header"
        );
        assert!(
            receive(&[0_u8; 6][..], 1).is_err(),
            "the reader must reject payloads exceeding the requested length"
        );
        assert_eq!(receive(&[0_u8; 4][..], 1)?, Vec::<u8>::new());
        assert_eq!(receive(&[0, 0, 0, 0, 255][..], 1)?, [255]);
        let result = receive(&libc::ESTALE.to_le_bytes()[..], 1);
        assert_eq!(result.err().and_then(|e| e.raw_os_error()), Some(libc::ESTALE));
        Ok(())
    }

    #[tokio::test]
    async fn cancellation_reaps_stalled_reader_before_reuse()
    -> Result<(), Box<dyn std::error::Error>> {
        static SLOT: Semaphore = Semaphore::const_new(1);
        let permit = SLOT.try_acquire()?;
        let (input, mut peer) = UnixStream::pair()?;
        let mut cmd = Command::new("/usr/bin/cat");
        cmd.env_clear().stdin(Stdio::from(OwnedFd::from(input))).stdout(Stdio::piped());
        let (tx, rx) = oneshot::channel();
        let reaper = std::thread::Builder::new()
            .spawn(move || reap(permit, || Ok(cmd), |pipe| receive(pipe, 1), tx, None))?;
        let limit = Duration::from_secs(3);
        let guard = tokio::time::timeout(limit, rx).await??;
        assert_eq!(SLOT.available_permits(), 0);
        drop(guard);
        let _free = tokio::time::timeout(limit, SLOT.acquire()).await??;
        peer.set_read_timeout(Some(limit))?;
        assert_eq!(peer.read(&mut [0u8; 1])?, 0);
        assert!(
            reaper.join().map_err(|_| "reaper panicked")?.is_err(),
            "reaping a cancelled reader must report a failed read"
        );
        Ok(())
    }
}
