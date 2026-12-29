//! Run the archive decoders outside the GUI. Legacy imports use a private duplex socket
//! in place of the usual output pipe, plus the same pinned container. No filesystem paths from the container are opened.
use super::namespace::read_pin;
use super::{Result, invalid};
use std::fs::File;
use std::io::{self, Read, Seek, Write};
use std::os::unix::fs::FileTypeExt;
use std::os::{fd::AsFd, unix::fs::FileExt};
use std::process::{Command, Stdio};

const FLAG: &str = "--internal-hics-archive-snapshot";
const MAX: u64 = 64 << 30;
const RESERVE: u64 = 512 << 20;

// Only executables with the private entry point can re-exec themselves.
// Both shipped entry points register before accepting any archive request.
static REGISTERED: std::sync::OnceLock<()> = std::sync::OnceLock::new();

// Send the credential only over a private preloaded socket. The stdin
// descriptor remains the pinned archive. Bound the pre-spawn write, and
// half-close it so the child sees EOF before reading any archive bytes.
const MAX_SECRET: usize = 64 * 1024;

pub(super) struct Disk {
    pub(super) file: File,
    until_check: u64,
}

struct Member<'a> {
    out: &'a mut dyn Write,
    left: u64,
    crc: crc32fast::Hasher,
}

// Pull-only cursor. Spawn on the first read, never at the declaration stage.
// A paused copy retains at most a pipe of unread output and no staging file.
pub(super) struct MemberPipe {
    input: Option<File>,
    compressed: u64,
    child: Option<std::process::Child>,
}

impl Write for Disk {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.until_check == 0 {
            self.until_check = available(&self.file)?.min(16 << 20);
            if self.until_check == 0 {
                return Err(io::ErrorKind::StorageFull.into());
            }
        }
        let count = self.file.write(
            buf.get(..buf.len().min(usize::try_from(self.until_check).unwrap_or(usize::MAX)))
                .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?,
        )?;
        self.until_check -= count as u64;
        Ok(count)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

impl Write for Member<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.len() as u64 > self.left {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let n = self.out.write(buf)?;
        self.crc.update(buf.get(..n).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?);
        self.left -= n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

impl MemberPipe {
    pub(super) fn new(input: File, compressed: u64) -> Result<Self> {
        use rustix::fs::{OFlags, fcntl_getfl};
        if fcntl_getfl(&input)?.intersects(OFlags::RWMODE | OFlags::PATH)
            || !input.metadata()?.is_file()
        {
            return invalid("archive worker requires read-only file");
        }
        Ok(Self { input: Some(input), compressed, child: None })
    }

    fn ensure(&mut self, start: u64, size: u64) -> Result<&mut std::process::Child> {
        if self.child.is_none() {
            let input =
                self.input.take().ok_or(super::Error::Invalid("archive worker already started"))?;
            self.child = Some(start_member(input, start, self.compressed, size)?);
        }
        self.child.as_mut().ok_or(super::Error::Invalid("missing archive worker"))
    }

    pub(super) fn read(
        &mut self,
        start: u64,
        size: u64,
        want: usize,
        cx: &super::OpContext,
    ) -> Result<Vec<u8>> {
        use rustix::event::{PollFd, PollFlags, Timespec, poll};
        let child = self.ensure(start, size)?;
        let pipe = child.stdout.as_mut().ok_or(super::Error::Invalid("missing archive pipe"))?;
        let mut bytes = vec![0; want];
        let began = std::time::Instant::now();
        let tick = Timespec { tv_sec: 0, tv_nsec: 40_000_000 };
        let mut filled = 0;
        while filled < want {
            cx.check()?;
            if began.elapsed() >= std::time::Duration::from_secs(120) {
                return invalid("archive worker timeout");
            }
            match poll(&mut [PollFd::new(&*pipe, PollFlags::IN)], Some(&tick)) {
                Ok(0) | Err(rustix::io::Errno::INTR) => continue,
                Err(error) => return Err(error.into()),
                Ok(_) => {},
            }
            let n = pipe.read(
                bytes.get_mut(filled..).ok_or(super::Error::Invalid("invalid stream range"))?,
            )?;
            if n == 0 {
                return invalid("incomplete archive stream");
            }
            filled += n;
        }
        Ok(bytes)
    }

    pub(super) fn finish(&mut self, start: u64, size: u64, cx: &super::OpContext) -> Result<()> {
        // Even empty members must decode and terminate cleanly. No bytes
        // beyond the declared length may be accepted during finish.
        let child = self.ensure(start, size)?;
        run(child, |_| invalid("excess ZIP member output"), 0, Some(cx))?;
        self.child = None;
        Ok(())
    }
}

impl Drop for MemberPipe {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            drop(child.stdout.take());
            if let Err(error) = child.kill() {
                if error.kind() != io::ErrorKind::InvalidInput {
                    tracing::warn!(target: "hics_files", component = "archive_worker", kind = ?error.kind(), errno = error.raw_os_error(), "worker termination failed");
                }
            }
            if let Err(error) = child.wait() {
                tracing::warn!(target: "hics_files", component = "archive_worker", kind = ?error.kind(), errno = error.raw_os_error(), "worker wait failed");
            }
        }
    }
}

fn available(file: &File) -> io::Result<u64> {
    let stat = rustix::fs::fstatvfs(file)?;
    Ok(stat.f_bavail.saturating_mul(stat.f_frsize).saturating_sub(RESERVE))
}

pub(super) fn private_disk() -> io::Result<Disk> {
    let file = tempfile::tempfile_in("/var/tmp")?;
    if rustix::fs::fstatfs(&file)?.f_type == libc::TMPFS_MAGIC || available(&file)? == 0 {
        return Err(io::ErrorKind::StorageFull.into());
    }
    Ok(Disk { file, until_check: 0 })
}

pub(super) fn registered() -> bool {
    REGISTERED.get().is_some()
}

/// Register and handle the private worker before Qt or the async runtime starts.
#[must_use]
pub fn archive_process() -> Option<bool> {
    REGISTERED.get_or_init(|| ());
    if let Some(result) = super::backend::mounted::process() {
        return Some(result);
    }
    (std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new(FLAG)))
        .then(|| decode().is_ok())
}

fn decode() -> std::result::Result<(), Box<dyn std::error::Error>> {
    use rustix::process::{Resource, Rlimit, setrlimit};
    let source = File::from(io::stdin().as_fd().try_clone_to_owned()?);
    let file = File::from(io::stdout().as_fd().try_clone_to_owned()?);
    let legacy = std::env::args_os().nth(2).as_deref() == Some(std::ffi::OsStr::new("zip-legacy"));
    let output = file.metadata()?.file_type();
    let allowed = if legacy { output.is_socket() } else { output.is_fifo() };
    if !allowed || !source.metadata()?.is_file() {
        return Err("invalid snapshot descriptors".into());
    }
    let len = source.metadata()?.len();
    for (resource, n) in [
        (Resource::Core, 0),
        (Resource::Cpu, 10),
        (Resource::As, 512 << 20),
        (Resource::Fsize, 64 << 20),
        (Resource::Nofile, 64),
        (Resource::Nproc, 1),
    ] {
        let n = rustix::process::getrlimit(resource).current.unwrap_or(n).min(n);
        setrlimit(resource, Rlimit { current: Some(n), maximum: Some(n) })?;
    }
    let mut out = io::BufWriter::with_capacity(256 * 1024, file);
    let mut args = std::env::args().skip(2);
    match args.next().as_deref() {
        None => decode_to(source, len, &mut out)?,
        Some("zip-legacy") => {
            let secret = read_secret(out.get_ref())?;
            super::protected::decode_legacy(source, &secret, |bytes| Ok(out.write_all(bytes)?))?;
        },
        Some("zip-index") => super::index::wire::encode(&mut { source }, &mut out)?,
        Some("tar-index") => super::tar_index::encode(&mut { source }, len, &mut out)?,
        Some("recover") => {
            let (rows, _) = super::recovery::scan_local(&mut { source }, None)?;
            for row in rows {
                out.write_all(&row.offset.to_le_bytes())?;
            }
        },
        Some("deflate") => {
            let start = args.next().ok_or("missing offset")?.parse()?;
            let compressed = args.next().ok_or("missing length")?.parse()?;
            let size = args.next().ok_or("missing size")?.parse()?;
            decode_member(source, start, compressed, size, &mut out)?;
        },
        _ => return Err("unsupported archive operation".into()),
    }
    out.flush()?;
    Ok(())
}

fn decode_to(
    source: File,
    len: u64,
    out: &mut impl Write,
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let mut magic = [0; 4];
    source.read_exact_at(&mut magic, 0)?;
    #[cfg(feature = "archive-rar")]
    if magic == *b"Rar!" {
        return decode_rar(source, len, out);
    }
    if !magic.starts_with(b"7z") {
        return Ok(super::compressed::expand(source, &magic, out)?);
    }
    decode_7z(source, len, out)
}

// The worker and memory-only archive probes share exactly the same decoder.
pub(super) fn decode_7z(
    source: impl Read + Seek,
    len: u64,
    out: &mut impl Write,
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let mut reader = sevenz_rust2::ArchiveReader::new_with_memory_limit(
        source,
        sevenz_rust2::Password::empty(),
        512 * 1024, // KiB, matching the worker's address space ceiling.
    )?;
    reader.set_thread_count(1);
    // The control reply is shorter than any possible TAR (at least two blocks).
    if oversized_solid_block(reader.archive(), 1 << 30)? {
        out.write_all(b"solid-over-limit")?;
        return Ok(());
    }
    if reader.archive().files.len() > super::MAX_TAR_ENTRIES {
        return Err("entry limit".into());
    }
    let mut remaining = MAX.min(len.saturating_mul(super::MAX_STREAM_COMPRESSION_RATIO));
    reader.for_each_entries(|entry, input| {
        use sevenz_rust2::Error;
        let name = entry.name.as_bytes();
        super::address::sanitize(name).map_err(|_| Error::Other("unsafe name".into()))?;
        let kind = (entry.windows_attributes >> 16) & 0o170000;
        if entry.is_anti_item
            || (entry.has_windows_attributes
                && (entry.windows_attributes & 0x400 != 0
                    || !matches!(kind, 0 | 0o100000 | 0o040000)))
            || (entry.is_directory && entry.size != 0)
            || entry.size > remaining
        {
            return Err(Error::Other("unsupported entry".into()));
        }
        remaining -= entry.size;
        let mut header = tar::Header::new_ustar();
        header.set_path(&entry.name)?;
        if entry.is_directory {
            header.set_entry_type(tar::EntryType::Directory);
        }
        header.set_size(entry.size);
        header.set_mode(0o600);
        header.set_cksum();
        out.write_all(header.as_bytes())?;
        let mut member = Member { out, left: entry.size, crc: crc32fast::Hasher::new() };
        io::copy(input, &mut member)?;
        if member.left != 0 || (entry.has_crc && u64::from(member.crc.finalize()) != entry.crc) {
            return Err(Error::Other("invalid member data".into()));
        }
        pad(out, entry.size)?;
        Ok(true)
    })?;
    out.write_all(&[0; 1024])?;
    Ok(())
}

// Blocks are contiguous. Only entries with data count as substreams, even
// when the stream map associates an intervening empty entry with the block.
fn oversized_solid_block(archive: &sevenz_rust2::Archive, limit: u64) -> io::Result<bool> {
    let mut oversized = None;
    for (i, entry) in archive.files.iter().enumerate() {
        if !entry.has_stream {
            continue;
        }
        let Some(&Some(index)) = archive.stream_map.file_block_index.get(i) else {
            return Err(io::ErrorKind::InvalidData.into());
        };
        if oversized == Some(index) {
            return Ok(true);
        }
        let block = archive.blocks.get(index).ok_or(io::ErrorKind::InvalidData)?;
        oversized = (block.get_unpack_size() > limit).then_some(index);
    }
    Ok(false)
}

fn pad(out: &mut impl Write, size: u64) -> io::Result<()> {
    out.write_all(
        [0; 512]
            .get(..usize::try_from((512 - size % 512) % 512).unwrap_or_default())
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?,
    )
}

// Keep the output descriptor in the parent. RLIMIT_FSIZE applies to files,
// not the pipe, so it cannot truncate a valid snapshot above 64 MiB.
fn collect(
    mut pipe: impl Read + AsFd,
    failure: &'static str,
    child: &mut std::process::Child,
    mut emit: impl FnMut(&[u8]) -> Result<()>,
    mut remaining: u64,
    cx: Option<&super::OpContext>,
) -> Result<()> {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    let mut buffer = vec![0; super::DEFAULT_CHUNK];
    // A pipe can return a few pages at a time. Keep polling and charging each
    // read, but pass contiguous batches to the sink and CRC calculation.
    let mut used = 0;
    let tick = Timespec { tv_sec: 0, tv_nsec: 40_000_000 };
    let start = std::time::Instant::now();
    loop {
        if let Some(context) = cx {
            context.check()?;
        }
        if start.elapsed() >= std::time::Duration::from_secs(120) {
            return invalid("archive worker timeout");
        }
        match poll(&mut [PollFd::new(&pipe, PollFlags::IN)], Some(&tick)) {
            Ok(0) | Err(rustix::io::Errno::INTR) => continue,
            Err(error) => return Err(error.into()),
            Ok(_) => {},
        }
        let tail =
            buffer.get_mut(used..).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?;
        let count = pipe.read(tail)?;
        remaining = remaining
            .checked_sub(count as u64)
            .ok_or_else(|| io::Error::from(io::ErrorKind::FileTooLarge))?;
        used += count;
        if used == buffer.len() || (count == 0 && used != 0) {
            let bytes =
                buffer.get(..used).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?;
            emit(bytes)?;
            used = 0;
        }
        if count == 0 {
            break;
        }
    }
    wait_for_decoder(child, failure, cx, start)
}

fn wait_for_decoder(
    child: &mut std::process::Child,
    failure: &'static str,
    cx: Option<&super::OpContext>,
    start: std::time::Instant,
) -> Result<()> {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    use rustix::process::{Pid, PidfdFlags, pidfd_open};
    let tick = Timespec { tv_sec: 0, tv_nsec: 5_000_000 };
    let exit = pidfd_open(Pid::from_child(child), PidfdFlags::empty()).ok();
    loop {
        if let Some(status) = child.try_wait()? {
            return if status.success() { Ok(()) } else { invalid(failure) };
        }
        if let Some(context) = cx {
            context.check()?;
        }
        if start.elapsed() >= std::time::Duration::from_secs(120) {
            return invalid("archive worker timeout");
        }
        // EOF can precede bwrap exit. Wake immediately on exit instead of
        // paying a full sleep per ZIP member. Only try_wait decides success.
        if let Some(fd) = &exit {
            match poll(&mut [PollFd::new(fd, PollFlags::IN)], Some(&tick)) {
                Ok(_) | Err(rustix::io::Errno::INTR) => {},
                Err(error) => return Err(error.into()),
            }
        } else {
            std::thread::park_timeout(std::time::Duration::from_millis(5));
        }
    }
}

// On Mint /lib64 contains the ELF interpreter symlink into the multiarch
// directory. Mapping it to /usr/lib instead only works on some distributions.
pub(super) const SANDBOX_BASE: &[&str] = &[
    "--unshare-all",
    "--die-with-parent",
    "--new-session",
    "--cap-drop",
    "ALL",
    "--ro-bind",
    "/usr/lib",
    "/usr/lib",
    "--symlink",
    "usr/lib",
    "/lib",
    "--ro-bind-try",
    "/lib64",
    "/lib64",
];

fn decoder(input: File) -> io::Result<Command> {
    // Pin the running binary before exec. FD 2 is read-only and carries
    // no application logs. No path to the archive enters the namespace.
    let mut command = Command::new("/usr/bin/bwrap");
    command
        .env_clear()
        .args(SANDBOX_BASE)
        .args(["--ro-bind", "/proc/self/fd/2", "/decoder", "--remount-ro", "/", "/decoder", FLAG])
        .stdin(input)
        .stdout(Stdio::piped())
        .stderr(File::open("/proc/self/exe")?);
    Ok(command)
}

fn run(
    child: &mut std::process::Child,
    emit: impl FnMut(&[u8]) -> Result<()>,
    budget: u64,
    cx: Option<&super::OpContext>,
) -> Result<()> {
    let result = child
        .stdout
        .take()
        .ok_or_else(|| super::Error::Io(io::ErrorKind::BrokenPipe.into()))
        .and_then(|pipe| {
            collect(
                pipe,
                "invalid, unsupported or oversized compressed archive, or insufficient disk space",
                child,
                emit,
                budget,
                cx,
            )
        });
    finish_worker(child, result)
}

fn finish_worker(child: &mut std::process::Child, result: Result<()>) -> Result<()> {
    if let Err(error) = result {
        if let Err(kill) = child.kill() {
            if kill.kind() != io::ErrorKind::InvalidInput {
                return Err(kill.into());
            }
        }
        child.wait()?;
        return Err(error);
    }
    Ok(())
}

fn read_secret(input: impl Read) -> Result<zeroize::Zeroizing<Vec<u8>>> {
    let mut bytes = zeroize::Zeroizing::new(Vec::with_capacity(MAX_SECRET + 1));
    input.take(MAX_SECRET as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.is_empty() || bytes.len() > MAX_SECRET {
        return invalid("invalid ZIP credential length");
    }
    Ok(bytes)
}

pub(super) fn legacy(
    file: &File,
    password: &[u8],
    budget: u64,
    ctx: &super::OpContext,
    emit: impl FnMut(&[u8]) -> Result<()>,
) -> Result<()> {
    use std::{
        net::Shutdown,
        os::{fd::OwnedFd, unix::net::UnixStream},
    };
    if password.is_empty() || password.len() > MAX_SECRET {
        return invalid("invalid ZIP credential length");
    }
    ctx.check()?;
    let input = read_pin(file)?;
    if !registered() {
        return super::protected::decode_legacy(input, password, emit);
    }
    let (mut parent, worker) = UnixStream::pair()?;
    parent.set_nonblocking(true)?;
    parent.write_all(password)?;
    parent.shutdown(Shutdown::Write)?;
    parent.set_nonblocking(false)?;
    let mut child = decoder(input)?.arg("zip-legacy").stdout(OwnedFd::from(worker)).spawn()?;
    let result = collect(parent, super::protected::FAILED, &mut child, emit, budget, Some(ctx));
    finish_worker(&mut child, result)
}

fn decode_member(
    mut source: File,
    start: u64,
    compressed: u64,
    size: u64,
    out: &mut impl Write,
) -> Result<()> {
    let len = source.metadata()?.len();
    if size > super::MAX_STREAM_MEMBER_BYTES
        || start.checked_add(compressed).is_none_or(|end| end > len)
    {
        return invalid("invalid deflate range");
    }
    source.seek(io::SeekFrom::Start(start))?;
    super::inflate(&mut source, compressed, size, super::DEFAULT_CHUNK, None, &mut |bytes| {
        Ok(out.write_all(bytes)?)
    })
}

// Nested ZIP offsets are relative to the inner snapshot. Never apply
// those offsets to the original archive. Only stage the compressed range.
pub(super) fn isolated_member(
    reader: &mut dyn super::Input,
    start: u64,
    record: &super::Record,
    ctx: Option<&super::OpContext>,
    emit: impl FnMut(&[u8]) -> Result<()>,
) -> Result<()> {
    if let Some(file) = reader.backing_file() {
        return plain_member(file, start, record, ctx, emit);
    }
    let disk = stage_range(reader, record.compressed, ctx)?;
    plain_member(&disk.file, 0, record, ctx, emit)
}

fn stage_range(
    reader: &mut dyn super::Input,
    mut left: u64,
    ctx: Option<&super::OpContext>,
) -> Result<Disk> {
    let mut disk = private_disk()?;
    let mut buf = vec![0; super::DEFAULT_CHUNK];
    while left != 0 {
        if let Some(cx) = ctx {
            cx.check()?;
        }
        let count = usize::try_from(left.min(buf.len() as u64))?;
        let part = buf.get_mut(..count).ok_or(super::Error::Invalid("invalid ZIP range"))?;
        reader.read_exact(part)?;
        disk.write_all(part)?;
        left -= count as u64;
    }
    Ok(disk)
}

pub(super) fn recovery_offsets(
    reader: &mut dyn super::Input,
    len: u64,
    ctx: Option<&super::OpContext>,
) -> Result<Vec<u8>> {
    index_bytes(reader, len, ctx, "recover", 8 * super::MAX_ARCHIVE_CONFIGURED_ENTRIES)
}

pub(super) fn index_bytes(
    reader: &mut dyn super::Input,
    len: u64,
    ctx: Option<&super::OpContext>,
    operation: &str,
    limit: u64,
) -> Result<Vec<u8>> {
    let input = if let Some(file) = reader.backing_file() {
        read_pin(file)?
    } else {
        reader.rewind()?;
        let disk = stage_range(reader, len, ctx)?;
        read_pin(&disk.file)?
    };
    let mut child = decoder(input)?.arg(operation).spawn()?;
    let mut offsets = Vec::new();
    run(
        &mut child,
        |part| {
            offsets.extend_from_slice(part);
            Ok(())
        },
        limit,
        ctx,
    )?;
    Ok(offsets)
}

pub(super) fn plain_member(
    file: &File,
    start: u64,
    record: &super::Record,
    ctx: Option<&super::OpContext>,
    emit: impl FnMut(&[u8]) -> Result<()>,
) -> Result<()> {
    let mut child = start_member(read_pin(file)?, start, record.compressed, record.size)?;
    run(&mut child, emit, record.size, ctx)
}

fn start_member(
    input: File,
    start: u64,
    compressed: u64,
    size: u64,
) -> Result<std::process::Child> {
    Ok(decoder(input)?
        .arg("deflate")
        .arg(start.to_string())
        .arg(compressed.to_string())
        .arg(size.to_string())
        .spawn()?)
}

pub(super) fn snapshot(file: &File, cx: Option<&super::OpContext>) -> Result<File> {
    let mut disk = private_disk()?;
    let len = file.metadata()?.len();
    let budget = MAX
        .min(available(&disk.file)?)
        .min(len.saturating_mul(super::MAX_STREAM_COMPRESSION_RATIO))
        .min(rustix::process::getrlimit(rustix::process::Resource::Fsize).current.unwrap_or(MAX));
    // Reopen the pinned inode read-only with a private offset, even if the
    // caller owns a writable temporary file.
    let input = read_pin(file)?;
    let mut magic = [0; 4];
    input.read_exact_at(&mut magic, 0)?;
    let cab = magic == *b"MSCF";
    let mut child =
        if cab { super::cab::spawn_decoder(input, len)? } else { decoder(input)?.spawn()? };
    run(&mut child, |bytes| Ok(disk.write_all(bytes)?), budget, cx)?;
    let mut target = disk.file;
    if cab && target.metadata()?.len() < 1024 {
        return invalid("short CAB response");
    }
    target.rewind()?;
    let mut reply = [0; 16];
    if target.metadata()?.len() == 16
        && target.read_exact_at(&mut reply, 0).is_ok()
        && reply == *b"solid-over-limit"
    {
        return Err(hics_fm_vfs::VfsError::Unsupported {
            op: "solid_over_limit",
            scheme: "archive",
        }
        .into());
    }
    Ok(target)
}

#[cfg(feature = "archive-rar")]
fn decode_rar(
    source: File,
    len: u64,
    out: &mut impl Write,
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let mut archive = rar_reader::Archive::new(source)?;
    let count = archive.entries().len();
    if count > super::MAX_TAR_ENTRIES {
        return Err("entry limit".into());
    }
    let mut remaining = MAX.min(len.saturating_mul(super::MAX_STREAM_COMPRESSION_RATIO));
    for i in 0..count {
        let entry = archive.entries().get(i).ok_or("missing archive entry")?;
        let size = entry.size;
        if size > remaining || !(entry.is_file() || entry.is_dir() && size == 0) {
            return Err("unsupported RAR entry".into());
        }
        remaining -= size;
        super::address::sanitize(entry.name.as_bytes())?;
        let mut header = tar::Header::new_ustar();
        header.set_path(&entry.name)?;
        let dir = entry.is_dir();
        if dir {
            header.set_entry_type(tar::EntryType::Directory);
        }
        header.set_size(size);
        header.set_mode(0o600);
        header.set_cksum();
        out.write_all(header.as_bytes())?;
        if !dir {
            let mut member = Member { out, left: size, crc: crc32fast::Hasher::new() };
            if archive.extract(i, &mut member)? != size || member.left != 0 {
                return Err("invalid RAR length".into());
            }
        }
        pad(out, size)?;
    }
    out.write_all(&[0; 1024])?;
    Ok(())
}

#[cfg(test)]
mod member_tests {
    use super::*;

    #[test]
    fn seven_zip_limit_applies_only_to_multi_stream_blocks()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        use sevenz_rust2::{ArchiveEntry, ArchiveReader, ArchiveWriter, Password, SourceReader};
        let mut writer = ArchiveWriter::new(io::Cursor::new(Vec::new()))?;
        writer.push_archive_entry(ArchiveEntry::new_file("alone"), Some(b"12345".as_slice()))?;
        writer.push_archive_entries(
            vec![ArchiveEntry::new_file("a"), ArchiveEntry::new_file("b")],
            vec![SourceReader::new(b"ab".as_slice()), SourceReader::new(b"cd".as_slice())],
        )?;
        let mut data = writer.finish()?;
        data.rewind()?;
        let reader = ArchiveReader::new(data, Password::empty())?;
        assert!(!oversized_solid_block(reader.archive(), 4)?, "rejected independent file");
        assert!(oversized_solid_block(reader.archive(), 3)?, "missed oversized solid block");
        Ok(())
    }

    #[test]
    fn sandbox_launches_pinned_elf_with_host_interpreter() -> io::Result<()> {
        let status = Command::new("/usr/bin/bwrap")
            .env_clear()
            .args(SANDBOX_BASE)
            .args(["--ro-bind", "/proc/self/fd/2", "/decoder", "--remount-ro", "/", "/decoder"])
            .stderr(File::open("/usr/bin/true")?)
            .status()?;
        assert!(status.success(), "archive sandbox failed to exec pinned ELF: {status}");
        Ok(())
    }

    #[test]
    fn member_pipe_accepts_only_read_only_owned_input() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("member");
        let mut writer = File::create_new(&path)?;
        writer.write_all(b"archive")?;
        assert!(MemberPipe::new(writer, 7).is_err(), "worker accepted writable input");
        let entry = super::super::namespace::VolumeEntry::new(&path)?;
        assert!(
            MemberPipe::new(entry.open(rustix::fs::OFlags::PATH)?, 7).is_err(),
            "worker accepted metadata-only input"
        );
        let file = entry.open(rustix::fs::OFlags::RDONLY)?;
        let mut pipe = MemberPipe::new(file, 7)?;
        assert!(pipe.child.is_none(), "started decoder before first read");
        std::fs::remove_file(&path)?;
        std::fs::write(&path, b"foreign")?;
        let mut input =
            pipe.input.take().ok_or(super::super::Error::Invalid("missing owned input"))?;
        let mut original = [0; 7];
        input.read_exact(&mut original)?;
        assert_eq!(&original, b"archive");
        assert_eq!(input.write(b"x").err().and_then(|e| e.raw_os_error()), Some(libc::EBADF));
        Ok(())
    }

    #[test]
    fn decoder_batches_pipe_reads_without_losing_tail_or_accepting_overrun() -> Result<()> {
        let size = 2 * super::super::DEFAULT_CHUNK + 17;
        let data: Vec<_> = (0_u8..251).cycle().take(size).collect();
        for budget in [size, size - 1] {
            let mut input = tempfile::tempfile()?;
            input.write_all(&data)?;
            input.rewind()?;
            let mut child =
                Command::new("/usr/bin/cat").stdin(input).stdout(Stdio::piped()).spawn()?;
            let mut lengths = Vec::new();
            let mut received = Vec::new();
            let result = run(
                &mut child,
                |part| {
                    received.extend_from_slice(part);
                    lengths.push(part.len());
                    Ok(())
                },
                budget as u64,
                None,
            );
            if budget == size {
                result?;
                assert_eq!(received, data);
                assert_eq!(lengths, [super::super::DEFAULT_CHUNK, super::super::DEFAULT_CHUNK, 17]);
            } else {
                assert!(result.is_err(), "accepted excess decoder output");
                assert!(
                    lengths.iter().sum::<usize>() <= budget,
                    "decoder delivered more than the output budget"
                );
            }
        }
        Ok(())
    }

    #[test]
    fn decoder_eof_does_not_override_exit_failure() -> Result<()> {
        let mut child = Command::new("/usr/bin/false").stdout(Stdio::piped()).spawn()?;
        assert!(run(&mut child, |_| Ok(()), 0, None).is_err(), "decoder exit failure was ignored");
        Ok(())
    }

    #[test]
    fn bounded_credential_channel() -> Result<()> {
        assert!(read_secret(std::io::empty()).is_err(), "empty credential accepted");
        assert!(read_secret(std::io::repeat(1)).is_err(), "unbounded credential accepted");
        let bytes = vec![1; MAX_SECRET];
        let value = read_secret(bytes.as_slice())?;
        assert!(value.as_slice() == bytes.as_slice(), "maximum credential truncated");
        Ok(())
    }

    #[test]
    fn deflate_worker_limits_reads_to_the_requested_member() -> Result<()> {
        let mut source = tempfile::tempfile()?;
        source.write_all(b"prefix")?;
        let mut encoder =
            flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder.write_all(b"payload")?;
        let compressed = encoder.finish()?;
        let len = u64::try_from(compressed.len())?;
        source.write_all(&compressed)?;
        source.write_all(b"next")?;
        let mut decoded = Vec::new();
        decode_member(source.try_clone()?, 6, len, 7, &mut decoded)?;
        assert_eq!(decoded, b"payload");
        for (start, length, size) in [(6, len + 1, 7), (6, len, 6), (6, len, 8), (u64::MAX, len, 7)]
        {
            assert!(
                decode_member(source.try_clone()?, start, length, size, &mut io::sink()).is_err(),
                "accepted invalid member range or length"
            );
        }
        Ok(())
    }
}
