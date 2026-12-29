//! Read-only VFS view over a local archive container.
//!
//! `open_read` owns the verified member snapshot bytes only. `open_stream_source` returns a
//! non-clone forward-only cursor and a separate EOF evidence handle; it never keeps a local
//! member path or materializes a whole member. Neither path derives a local path from a member.
use super::{
    Address, Archive, DEFAULT_CHUNK, Entry, Error, MAX_ARCHIVE_CHAIN_DEPTH, stream::MemberStream,
};
use hics_fm_core::{EntryId, Uri, UriScheme};
use hics_fm_vfs::{
    ArchiveSourceIdentity, BackendRegistry, DirEntry, DirStream, DirectoryBatch, EntryKind,
    FileHandle, Follow, ListOptions, OpContext, ReadRequest, ReadSource, SourceIdentity, StatSync,
    StatxLike, StreamCursor, StreamEvidence, StreamRead, StreamSource, StreamSourceRequest,
    Timestamp, VerifiedSourceIdentity, VfsBackend, VfsError,
};
use std::{future::Future, io, os::unix::fs::MetadataExt, pin::Pin, sync::Arc};

pub(super) mod mounted;

const MAX_VFS_READ: usize = 1024 * 1024;

/// Read-only archive backend registered under the `archive` scheme.
///
/// `stat`, `list`, `open_read` and bounded `open_stream_source` are implemented. Every
/// mutating operation is the trait's explicit `Unsupported`, so a local path can never be
/// reached as a fallback.
#[derive(Clone, Debug)]
pub struct ArchiveBackend {
    max_chain_depth: usize,
    chunk: usize,
}

struct ContainerStamp {
    device_major: u32,
    device_minor: u32,
    inode: u64,
    size: u64,
    mtime_sec: i64,
    mtime_nsec: i64,
    ctime_sec: i64,
    ctime_nsec: i64,
}

struct ArchiveFile {
    bytes: Arc<[u8]>,
}

/// Forward-only adapter over the archive-owned member cursor.
///
/// The container descriptor and decoder live in `MemberStream`; this adapter only maps its
/// errors to VFS errors and keeps the same pinned fd alive until every forward read and
/// `finish`. Futures borrow the reader so a test can wrap or gate it without losing the
/// cursor's one-shot ownership.
struct ArchiveStream {
    stream: MemberStream,
    uri: Uri,
}

impl Default for ArchiveBackend {
    fn default() -> Self {
        Self { max_chain_depth: 2, chunk: DEFAULT_CHUNK }
    }
}

impl ArchiveBackend {
    /// Default archive backend: depth 2 and the default compressed-stream chunk.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Construct a backend with explicit archive limits.
    ///
    /// `max_chain_depth` is the configured nested-archive limit (the archive clause caps the
    /// effective value at eight); `chunk` is `archive.io_chunk_bytes`.
    pub fn with_limits(max_chain_depth: usize, chunk: usize) -> Result<Self, VfsError> {
        if !(1..=MAX_ARCHIVE_CHAIN_DEPTH).contains(&max_chain_depth) {
            return Err(VfsError::InvalidInput("archive.max_chain_depth must be 1..8".into()));
        }
        if !(4096..=1048576).contains(&chunk) {
            return Err(VfsError::InvalidInput(
                "archive.io_chunk_bytes must be 4096..1048576".into(),
            ));
        }
        Ok(Self { max_chain_depth, chunk })
    }

    /// Register this backend as the host's provider for the `archive` scheme.
    pub fn register(self, registry: &mut BackendRegistry) -> Result<(), VfsError> {
        registry.register(Self::SCHEME, "archive", 0, Arc::new(self))
    }

    /// Scheme served by this backend.
    pub const SCHEME: &'static str = "archive";

    fn address(&self, uri: &Uri, op: &'static str) -> Result<Address, VfsError> {
        if uri.scheme() != UriScheme::Archive {
            return Err(VfsError::InvalidInput(format!("{op} requires an archive URI")));
        }
        Address::parse(uri.as_str(), self.max_chain_depth)
            .map_err(|error| map_error(error, uri, op))
    }

    fn declare(
        &self,
        uri: &Uri,
        worker: &OpContext,
    ) -> Result<(MemberStream, ArchiveSourceIdentity, StreamEvidence), VfsError> {
        worker.check()?;
        let address = self.address(uri, "open_stream_source")?;
        if !address.chain.is_empty() {
            return Err(VfsError::Unsupported {
                op: "open_stream_source",
                scheme: ArchiveBackend::SCHEME,
            });
        }
        let archive = Archive::open_top_level(address, self.chunk, worker)
            .map_err(|error| map_error(error, uri, "open_stream_source"))?;
        let stamp = ContainerStamp {
            device_major: libc::major(archive.initial.dev()),
            device_minor: libc::minor(archive.initial.dev()),
            inode: archive.initial.ino(),
            size: archive.initial.len(),
            mtime_sec: archive.initial.mtime(),
            mtime_nsec: archive.initial.mtime_nsec(),
            ctime_sec: archive.initial.ctime(),
            ctime_nsec: archive.initial.ctime_nsec(),
        };
        let evidence = StreamEvidence::new();
        let stream = archive
            .into_stream(uri.as_str().to_owned(), evidence.clone(), worker)
            .map_err(|error| map_error(error, uri, "open_stream_source"))?;
        let size = stream.declared_size();
        let identity = ArchiveSourceIdentity {
            container_device_major: stamp.device_major,
            container_device_minor: stamp.device_minor,
            container_inode: stamp.inode,
            container_size: stamp.size,
            container_mtime_sec: stamp.mtime_sec,
            container_mtime_nsec: stamp.mtime_nsec,
            container_ctime_sec: stamp.ctime_sec,
            container_ctime_nsec: stamp.ctime_nsec,
            member_uri: uri.as_str().to_owned(),
            member_size: size,
            member_crc32: stream.declared_crc(),
        };
        worker.check()?;
        Ok((stream, identity, evidence))
    }
    fn member_stat(&self, uri: &Uri, worker: &OpContext) -> Result<StatxLike, VfsError> {
        worker.check()?;
        let mut address = self.address(uri, "stat")?;
        let selected = address.select_parent();
        let archive = Archive::open_until(address, self.chunk, Some(worker))
            .map_err(|error| map_error(error, uri, "stat"))?;
        let metadata = if let Some(name) = selected {
            let entries = archive
                .list_until(super::Legacy::Auto, Some(worker))
                .map_err(|error| map_error(error, uri, "stat"))?;
            let entry = entries
                .into_iter()
                .find(|entry| entry.name.as_bytes() == name)
                .ok_or_else(|| VfsError::NotFound { uri: uri.clone() })?;
            selected_stat(&entry)
        } else {
            root_stat()
        };
        worker.check()?;
        Ok(metadata)
    }
    fn list_entries(
        &self,
        uri: &Uri,
        address: &Address,
        worker: &OpContext,
    ) -> Result<(Arc<str>, Vec<Entry>), VfsError> {
        let archive = Archive::open_until(address.clone(), self.chunk, Some(worker))
            .map_err(|error| map_error(error, uri, "list"))?;
        let (len, sec, ns, _, _) = super::stamp(&archive.initial);
        let key = format!("{}|{len}|{sec}|{ns}", archive.address.outer).into();
        let entries = archive
            .list_until(super::Legacy::Auto, Some(worker))
            .map_err(|error| map_error(error, uri, "list"))?;
        Ok((key, entries))
    }
    fn open_bytes(
        &self,
        uri: &Uri,
        worker: &OpContext,
        op: &'static str,
    ) -> Result<(Arc<[u8]>, ContainerStamp), VfsError> {
        worker.check()?;
        let address = self.address(uri, op)?;
        let mut archive = Archive::open_until(address, self.chunk, Some(worker))
            .map_err(|error| map_error(error, uri, op))?;
        let cursor = match archive.read_path(&archive.address.inner.clone(), Some(worker)) {
            Ok(cursor) => cursor,
            Err(error) => {
                if matches!(&error, Error::Invalid("archive entry not found")) {
                    // An implicit directory has no record of its own; list() distinguishes
                    // it from a genuinely missing member without creating a local path.
                    match archive.list_until(super::Legacy::Auto, Some(worker)) {
                        Ok(_) => {
                            return Err(VfsError::Unsupported { op, scheme: Self::SCHEME });
                        },
                        Err(Error::Invalid("archive directory not found")) => {},
                        Err(other) => return Err(map_error(other, uri, op)),
                    }
                }
                return Err(map_error(error, uri, op));
            },
        };
        worker.check()?;
        let stamp = ContainerStamp {
            device_major: libc::major(archive.initial.dev()),
            device_minor: libc::minor(archive.initial.dev()),
            inode: archive.initial.ino(),
            size: archive.initial.len(),
            mtime_sec: archive.initial.mtime(),
            mtime_nsec: archive.initial.mtime_nsec(),
            ctime_sec: archive.initial.ctime(),
            ctime_nsec: archive.initial.ctime_nsec(),
        };
        let bytes: Arc<[u8]> = Arc::from(cursor.into_inner());
        Ok((bytes, stamp))
    }
}

impl ReadSource for ArchiveFile {
    fn read_at(&self, offset: u64, length: usize, cx: OpContext) -> ReadRequest {
        let bytes = Arc::clone(&self.bytes);
        Box::pin(async move {
            cx.check()?;
            let length_u64 = u64::try_from(length)
                .map_err(|_| VfsError::InvalidInput("invalid read range".into()))?;
            if length > MAX_VFS_READ || offset.checked_add(length_u64).is_none() {
                return Err(VfsError::InvalidInput("invalid read range".into()));
            }
            let Ok(start) = usize::try_from(offset) else {
                return Ok(Vec::new());
            };
            if start >= bytes.len() {
                return Ok(Vec::new());
            }
            let end = start.saturating_add(length).min(bytes.len());
            let data = bytes
                .get(start..end)
                .ok_or_else(|| VfsError::InvalidInput("invalid read range".into()))?
                .to_vec();
            cx.check()?;
            Ok(data)
        })
    }
}

impl StreamRead for ArchiveStream {
    fn read_next<'a>(
        &'a mut self,
        max_length: u32,
        cx: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, VfsError>> + Send + Sync + 'a>> {
        let uri = self.uri.clone();
        Box::pin(async move {
            if let Err(error) = cx.check() {
                self.stream.fail();
                return Err(error);
            }
            match self.stream.read_next_chunk(max_length, &cx) {
                Ok(data) => {
                    if let Err(error) = cx.check() {
                        self.stream.fail();
                        return Err(error);
                    }
                    Ok(data)
                },
                Err(error) => {
                    self.stream.fail();
                    Err(map_error(error, &uri, "open_stream_source"))
                },
            }
        })
    }

    fn finish<'a>(
        &'a mut self,
        cx: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<VerifiedSourceIdentity, VfsError>> + Send + Sync + 'a>>
    {
        let uri = self.uri.clone();
        Box::pin(async move {
            match self.stream.finish_verification(&cx) {
                Ok(verified) => Ok(verified),
                Err(error) => {
                    self.stream.fail();
                    Err(map_error(error, &uri, "open_stream_source"))
                },
            }
        })
    }
}

impl VfsBackend for ArchiveBackend {
    fn capabilities(&self) -> &'static [hics_fm_vfs::Capability] {
        use hics_fm_vfs::Capability as C;
        &[C::Stat, C::List, C::Read, C::Stream]
    }

    fn open_read(&self, uri: &Uri, cx: OpContext) -> hics_fm_vfs::OpenRequest {
        let backend = self.clone();
        let uri = uri.clone();
        let request = hics_fm_vfs::blocking::run(cx, move |worker| {
            let bytes = if mounted::needed(&backend.address(&uri, "open_read")?) {
                mounted::bytes(&backend, &uri, &worker)?
            } else {
                backend.open_bytes(&uri, &worker, "open_read")?.0
            };
            Ok(FileHandle::new(ArchiveFile { bytes }))
        });
        hics_fm_vfs::telemetry::ListingScheme::Archive
            .measure_request(hics_fm_vfs::telemetry::RequestOperation::OpenRead, request)
    }

    fn open_stream_source(&self, uri: &Uri, cx: OpContext) -> StreamSourceRequest {
        let backend = self.clone();
        let uri = uri.clone();
        let request = hics_fm_vfs::blocking::run(cx, move |worker| {
            if mounted::needed(&backend.address(&uri, "open_stream_source")?) {
                return mounted::stream(&backend, &uri, &worker);
            }
            let (stream, identity, evidence) = backend.declare(&uri, &worker)?;
            let size = identity.member_size;
            Ok(StreamSource {
                reader: StreamCursor::new(ArchiveStream { stream, uri }),
                identity: SourceIdentity::Archive(identity),
                logical_bytes: size,
                evidence,
            })
        });
        hics_fm_vfs::telemetry::ListingScheme::Archive
            .measure_request(hics_fm_vfs::telemetry::RequestOperation::OpenStreamSource, request)
    }

    fn stat(
        &self,
        uri: &Uri,
        _follow: Follow,
        _sync: StatSync,
        context: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<StatxLike, VfsError>> + Send + Sync>> {
        let backend = self.clone();
        let uri = uri.clone();
        let request = hics_fm_vfs::blocking::run(context, move |worker| {
            if mounted::needed(&backend.address(&uri, "stat")?) {
                return mounted::stat(&backend, &uri, &worker);
            }
            backend.member_stat(&uri, &worker)
        });
        hics_fm_vfs::telemetry::ListingScheme::Archive
            .measure_request(hics_fm_vfs::telemetry::RequestOperation::Stat, request)
    }

    fn list(
        &self,
        uri: &Uri,
        options: ListOptions,
        context: OpContext,
    ) -> Result<DirStream, VfsError> {
        hics_fm_vfs::telemetry::ListingScheme::Archive.measure(|| {
            context.check()?;
            if options.expected_directory.is_some() {
                return Err(VfsError::Unsupported { op: "list", scheme: Self::SCHEME });
            }
            if !(256..=4096).contains(&options.batch_max) {
                return Err(VfsError::InvalidInput(
                    "batch_max must be between 256 and 4096".into(),
                ));
            }
            let backend = self.clone();
            let uri = uri.clone();
            let address = backend.address(&uri, "list")?;
            hics_fm_vfs::blocking::dir_stream(context, move |worker| {
                worker.check()?;
                let (key, entries) = if mounted::needed(&address) {
                    mounted::listing(&backend, &uri, worker)?
                } else {
                    backend.list_entries(&uri, &address, worker)?
                };
                worker.check()?;
                let mut children = Vec::new();
                let mut next_id = 0u64;
                for entry in entries {
                    worker.check()?;
                    if !options.include_hidden && entry.name.is_hidden() {
                        continue;
                    }
                    next_id = next_id
                        .checked_add(1)
                        .ok_or_else(|| VfsError::InvalidInput("entry identity exhausted".into()))?;
                    let kind = if entry.directory {
                        EntryKind::Directory
                    } else if entry.special {
                        EntryKind::Special
                    } else {
                        EntryKind::File
                    };
                    let target = address
                        .child_uri(&entry.name)
                        .map_err(|error| map_error(error, &uri, "list"))?;
                    let mut child = DirEntry::new(EntryId(next_id), entry.name, kind);
                    child.uri_override = Some(target);
                    child.size = entry.size;
                    child.archive_truncated = entry.truncated;
                    let legacy = matches!(entry.encoding, "IBM866" | "windows-1251");
                    child.archive_names = Some(Box::new(hics_fm_vfs::ArchiveNames {
                        key: key.clone(),
                        automatic: entry.label,
                        legacy,
                        manual: None,
                        uncertain: entry.uncertain,
                        selected: 0,
                    }));
                    child.modified = entry.modified.map(|sec| Timestamp { sec, nsec: 0 });
                    children.push(child);
                }
                if children.is_empty() {
                    return Ok(vec![DirectoryBatch::new(worker.generation, Vec::new(), true)]);
                }
                let mut batches = Vec::new();
                let mut pending = children.into_iter().peekable();
                loop {
                    worker.check()?;
                    let mut batch = Vec::with_capacity(options.batch_max);
                    for _ in 0..options.batch_max {
                        match pending.next() {
                            Some(entry) => batch.push(entry),
                            None => break,
                        }
                    }
                    let complete = pending.peek().is_none();
                    batches.push(DirectoryBatch::new(worker.generation, batch, complete));
                    if complete {
                        return Ok(batches);
                    }
                }
            })
        })
    }
}

fn selected_stat(entry: &Entry) -> StatxLike {
    empty_stat(
        if entry.directory {
            EntryKind::Directory
        } else if entry.special {
            EntryKind::Special
        } else {
            EntryKind::File
        },
        entry.size,
        entry.modified,
    )
}

fn root_stat() -> StatxLike {
    empty_stat(EntryKind::Directory, None, None)
}

fn empty_stat(kind: EntryKind, size: Option<u64>, modified: Option<i64>) -> StatxLike {
    StatxLike {
        mask: 0,
        kind,
        mode: None,
        nlink: None,
        uid: None,
        gid: None,
        ino: None,
        size,
        blocks: None,
        blksize: 0,
        atime: None,
        mtime: modified.map(|sec| Timestamp { sec, nsec: 0 }),
        ctime: None,
        btime: None,
        dev: (0, 0),
        rdev: (0, 0),
        mnt_id: None,
        attributes: 0,
        attributes_mask: 0,
        local_identity: None,
    }
}

fn map_error(error: Error, uri: &Uri, op: &'static str) -> VfsError {
    match error {
        Error::Vfs(error) => error,
        Error::System(errno) => {
            VfsError::from_io(io::Error::from_raw_os_error(errno.raw_os_error()), uri)
        },
        Error::Io(source) => VfsError::from_io(source, uri),
        Error::Zip(zip::result::ZipError::Io(error)) => VfsError::from_io(error, uri),
        Error::Zip(_) | Error::Uri(_) | Error::Prefix(_) | Error::Encoding(_) => {
            VfsError::InvalidInput(error.to_string())
        },
        Error::Size(error) => VfsError::InvalidInput(error.to_string()),
        Error::Method(_) => VfsError::Unsupported { op, scheme: ArchiveBackend::SCHEME },
        Error::Member { source, .. } => map_error(*source, uri, op),
        Error::Invalid(message) => match message {
            "archive entry not found" | "archive directory not found" => {
                VfsError::NotFound { uri: uri.clone() }
            },
            "archive changed; reopen it" => VfsError::Io {
                source: io::Error::from_raw_os_error(libc::ESTALE),
                uri: Some(uri.clone()),
            },
            "only regular archive entries can be read"
            | "encrypted ZIP entry unsupported"
            | "archive member exceeds snapshot limit"
            | "archive member exceeds streaming size limit"
            | "archive member exceeds streaming compression ratio"
            | "archive member compression ratio overflow" => {
                VfsError::Unsupported { op, scheme: ArchiveBackend::SCHEME }
            },
            other => VfsError::InvalidInput(other.into()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_vfs::StreamCrcPolicy;
    use std::fs;
    use std::io::Write;
    use tempfile::TempDir;

    fn octal(field: &mut [u8], value: u64) {
        let digits = field.len() - 1;
        let mut remaining = value;
        for slot in field[..digits].iter_mut().rev() {
            *slot = b'0' + u8::try_from(remaining % 8).unwrap_or(0);
            remaining /= 8;
        }
        field[digits] = 0;
    }

    fn tar_header(name: &str, size: usize) -> [u8; 512] {
        let mut header = [0u8; 512];
        header[..name.len()].copy_from_slice(name.as_bytes());
        octal(&mut header[100..108], 0o644);
        octal(&mut header[108..116], 0);
        octal(&mut header[116..124], 0);
        octal(&mut header[124..136], u64::try_from(size).unwrap_or_default());
        octal(&mut header[136..148], 0);
        header[148..156].fill(b' ');
        header[156] = b'0';
        header[257..263].copy_from_slice(b"ustar\0");
        header[263..265].copy_from_slice(b"00");
        let sum: u32 = header.iter().map(|byte| u32::from(*byte)).sum();
        let checksum = format!("{sum:06o}\0 ");
        header[148..156].copy_from_slice(checksum.as_bytes());
        header
    }

    fn tar(members: &[(&str, &[u8])]) -> Vec<u8> {
        let mut bytes = Vec::new();
        for (name, payload) in members {
            bytes.extend_from_slice(&tar_header(name, payload.len()));
            bytes.extend_from_slice(payload);
            let padding = (512 - payload.len() % 512) % 512;
            bytes.resize(bytes.len() + padding, 0);
        }
        bytes.resize(bytes.len() + 1024, 0);
        bytes
    }

    fn zip_bytes(
        members: &[(&str, &[u8])],
        method: zip::CompressionMethod,
    ) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default().compression_method(method);
        for &(name, payload) in members {
            writer.start_file(name, options)?;
            writer.write_all(payload)?;
        }
        Ok(writer.finish()?.into_inner())
    }

    fn encode(bytes: &[u8]) -> String {
        const HEX: &[u8; 16] = b"0123456789ABCDEF";
        let mut out = String::new();
        for &byte in bytes {
            if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
                out.push(char::from(byte));
            } else {
                out.push('%');
                out.push(char::from(HEX[usize::from(byte >> 4)]));
                out.push(char::from(HEX[usize::from(byte & 15)]));
            }
        }
        out
    }

    #[tokio::test]
    async fn archive_caps_and_refusals_agree() -> Result<(), Box<dyn std::error::Error>> {
        use hics_fm_vfs::{Capability as C, RenameFlags};
        let backend = ArchiveBackend::new();
        assert_eq!(backend.capabilities(), &[C::Stat, C::List, C::Read, C::Stream]);
        use hics_fm_vfs::{
            AclKind, CopyFileOptions, DirectoryMetadataOptions, LocalIdentity, SymlinkCopyOptions,
            TrashEntry, WatchMode,
        };
        let id = LocalIdentity {
            device_major: 0,
            device_minor: 1,
            inode: 1,
            mount_id: None,
            birth: None,
        };
        let copy = CopyFileOptions::private_data();
        let mut stat = super::empty_stat(EntryKind::Directory, None, None);
        stat.local_identity = Some(id);
        let dir = DirectoryMetadataOptions::from_source(&stat, id, copy)?;
        stat.kind = EntryKind::Symlink;
        let link = SymlinkCopyOptions::from_source(&stat, id, copy)?;
        assert!(backend.watcher().is_none(), "archive unexpectedly offers a watcher");
        assert!(
            backend.stat_siblings(&[], StatSync::Refresh, 1, context()).is_none(),
            "archive unexpectedly offers grouped stat"
        );
        for path in [b"/missing".as_slice(), b"/raw-\xff", b"/"] {
            let a = Uri::from_absolute_bytes(path)?;
            let b = Uri::from_absolute_bytes(b"/other")?;
            let entry = TrashEntry {
                name: "item".into(),
                original: "/missing".into(),
                deletion_date: String::new(),
                info_path: "/absent/info".into(),
                object_path: "/absent/files".into(),
                info_identity: (1, 1),
            };
            macro_rules! refused {
                ($request:expr) => {
                    assert!(
                        matches!($request.await, Err(VfsError::Unsupported { .. })),
                        "{}",
                        stringify!($request)
                    );
                };
            }
            refused!(backend.observe(&a, WatchMode::Shallow, context()));
            refused!(backend.rename(&a, &b, RenameFlags::NoReplace, context()));
            refused!(backend.rename(
                &a,
                &b,
                RenameFlags::NoReplaceChecked { expected_source: id },
                context()
            ));
            refused!(backend.set_mode(&a, 0o600, false, context()));
            refused!(backend.set_mode_checked(&a, id, 0o600, 0o400, false, context()));
            refused!(backend.set_acl_checked(&a, id, AclKind::Access, vec![], vec![], context()));
            refused!(backend.sync_directory(&a, id, context()));
            refused!(backend.check_tree_destination(&a, id, vec![id], context()));
            refused!(backend.filesystem_space(&a, context()));
            refused!(backend.copy_file(&a, &b, copy, context()));
            refused!(backend.trash_checked(&a, id, context()));
            refused!(backend.resolve_trashed(&a, &b, id, context()));
            refused!(backend.restore_trash_checked(entry.clone(), &b, id, context()));
            refused!(backend.purge_trash_checked(entry, id, context()));
            refused!(backend.rmdir_checked(&a, id, context()));
            refused!(backend.unlink_checked(&a, id, context()));
            refused!(backend.mkdir(&a, 0o700, context()));
            refused!(backend.mkdir_checked(&a, 0o700, id, context()));
            refused!(backend.create_file_checked(&a, 0o600, id, context()));
            refused!(backend.copy_symlink(&a, &b, link, context()));
            refused!(backend.set_directory_metadata(&a, &b, dir, context()));
            refused!(backend.hard_link(&a, &b, id, id, context()));
        }
        Ok(())
    }

    fn context() -> OpContext {
        OpContext::new(hics_fm_core::DirGeneration(1))
    }

    #[test]
    fn error_mapping_never_turns_archive_errors_into_local_fallbacks()
    -> Result<(), Box<dyn std::error::Error>> {
        let uri = Uri::parse("archive:///a.zip!/x")?;
        assert!(
            matches!(
                map_error(Error::Invalid("archive entry not found"), &uri, "stat"),
                VfsError::NotFound { uri: at } if at == uri
            ),
            "missing archive member must be NotFound with the exact URI"
        );
        let stale = map_error(Error::Invalid("archive changed; reopen it"), &uri, "open_read");
        assert!(
            matches!(&stale, VfsError::Io { source, .. } if source.raw_os_error() == Some(libc::ESTALE)),
            "changed archive must be reported as stale, got {stale:?}"
        );
        assert!(
            matches!(
                map_error(Error::Invalid("encrypted ZIP entry unsupported"), &uri, "open_read"),
                VfsError::Unsupported { scheme: "archive", .. }
            ),
            "encrypted archive member must be Unsupported"
        );
        Ok(())
    }

    #[tokio::test]
    async fn stat_and_open_read_use_the_member_not_local_decoys()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = TempDir::new()?;
        let archive = dir.path().join("fixture #1!.tar");
        fs::write(&archive, tar(&[("dir/hello.txt", b"member bytes")]))?;
        fs::create_dir_all(dir.path().join("dir"))?;
        fs::write(dir.path().join("dir/hello.txt"), b"local decoy")?;
        let encoded = encode(archive.as_os_str().as_encoded_bytes());
        let root = format!("archive://{encoded}!/");
        let file = Uri::parse(&format!("{root}dir/hello.txt"))?;
        let backend = ArchiveBackend::default();
        let metadata = backend.stat(&file, Follow::NoFollow, StatSync::Cached, context()).await?;
        assert_eq!(metadata.kind, EntryKind::File);
        assert_eq!(metadata.size, Some(12));
        let handle = backend.open_read(&file, context()).await?;
        assert_eq!(handle.read_at(0, 1024, context()).await?, b"member bytes");
        handle.close();
        let missing = Uri::parse(&format!("{root}missing.txt"))?;
        let error = backend.stat(&missing, Follow::NoFollow, StatSync::Cached, context()).await;
        let failure = error.err();
        assert!(
            matches!(failure, Some(VfsError::NotFound { ref uri, .. }) if uri == &missing),
            "missing member must be NotFound, got {failure:?}"
        );
        let error = backend.open_read(&missing, context()).await;
        let failure = error.err();
        assert!(
            matches!(failure, Some(VfsError::NotFound { ref uri, .. }) if uri == &missing),
            "missing open must be NotFound, got {failure:?}"
        );
        let error = handle_error(&backend, &file).await?;
        assert_eq!(error.code(), "vfs.invalid_input");
        Ok(())
    }

    async fn handle_error(
        backend: &ArchiveBackend,
        uri: &Uri,
    ) -> Result<VfsError, Box<dyn std::error::Error>> {
        let handle = backend.open_read(uri, context()).await?;
        let error = match handle.read_at(0, 1_048_577, context()).await {
            Ok(bytes) => {
                return Err(
                    format!("over-one-MiB read returned {} bytes for {uri}", bytes.len()).into()
                );
            },
            Err(error) => error,
        };
        handle.close();
        Ok(error)
    }

    #[test]
    fn cancelled_archive_browse_stops_before_open_list_and_decode()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = TempDir::new()?;
        let archive = dir.path().join("a.tar");
        let text = format!("archive://{}!/", encode(archive.as_os_str().as_encoded_bytes()));
        let address = || Address::parse(&text, MAX_ARCHIVE_CHAIN_DEPTH);
        let stopped = context();
        stopped.cancellation.cancel();
        assert!(
            matches!(
                Archive::open_until(address()?, DEFAULT_CHUNK, Some(&stopped)),
                Err(Error::Vfs(VfsError::Cancelled))
            ),
            "cancelled browse opened a missing container"
        );
        fs::write(&archive, tar(&[("a", b"body")]))?;
        let live = context();
        let mut view = Archive::open_until(address()?, DEFAULT_CHUNK, Some(&live))?;
        live.cancellation.cancel();
        assert!(
            matches!(
                view.list_until(crate::Legacy::Auto, Some(&live)),
                Err(Error::Vfs(VfsError::Cancelled))
            ),
            "cancelled archive listing returned entries for {text}"
        );
        assert!(
            matches!(view.read_path(b"a", Some(&live)), Err(Error::Vfs(VfsError::Cancelled))),
            "cancelled archive member was decoded for {text}a"
        );
        let retry = context();
        assert_eq!(view.list_until(crate::Legacy::Auto, Some(&retry))?.len(), 1);
        assert_eq!(view.read_path(b"a", Some(&retry))?.into_inner(), b"body");
        Ok(())
    }

    #[tokio::test]
    async fn list_stream_marks_the_final_batch_complete() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = TempDir::new()?;
        let archive = dir.path().join("a.tar");
        fs::write(&archive, tar(&[("b.txt", b"b"), ("a.txt", b"a"), ("dir/c.txt", b"c")]))?;
        let uri =
            Uri::parse(&format!("archive://{}!/", encode(archive.as_os_str().as_encoded_bytes())))?;
        let backend = ArchiveBackend::default();
        let mut stream = backend.list(&uri, ListOptions::default(), context())?;
        let mut names = Vec::new();
        let mut complete = false;
        while let Some(batch) = stream.next().await {
            let batch = batch?;
            complete = batch.complete;
            for entry in batch.entries {
                let expected = format!("{}{}", uri.as_str(), entry.name.display_one_line());
                assert_eq!(entry.resolve_uri(&uri)?.as_str(), expected);
                names.push(entry.name.as_bytes().to_vec());
            }
        }
        stream.close().await?;
        assert!(complete, "archive stream never reached EOF");
        names.sort();
        assert_eq!(names, vec![b"a.txt".to_vec(), b"b.txt".to_vec(), b"dir".to_vec()]);
        Ok(())
    }

    #[tokio::test]
    async fn streaming_tar_and_zip_publish_evidence_only_at_finish()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = TempDir::new()?;
        let payload = b"bounded streaming payload".to_vec();
        let backend = ArchiveBackend::default();

        let tar_path = dir.path().join("stream.tar");
        fs::write(&tar_path, tar(&[("member.bin", payload.as_slice())]))?;
        let tar_uri = Uri::parse(&format!(
            "archive://{}!/member.bin",
            encode(tar_path.as_os_str().as_encoded_bytes())
        ))?;
        let mut stream = backend.open_stream_source(&tar_uri, context()).await?;
        let declared = match &stream.identity {
            SourceIdentity::Archive(identity) => identity.clone(),
            other => return Err(format!("expected archive identity, got {other:?}").into()),
        };
        assert_eq!(declared.member_crc32, None, "TAR declares no content CRC");
        assert_eq!(declared.member_size, u64::try_from(payload.len())?, "TAR declared member size");
        assert!(stream.evidence.verified().is_none(), "TAR evidence must be empty at open");
        let prefix = stream.reader.read_next(4, context()).await?;
        assert_eq!(prefix.as_slice(), &payload[..4], "TAR prefix bytes");
        let rest = stream.reader.read_next(4096, context()).await?;
        assert_eq!(rest.as_slice(), &payload[4..], "TAR remainder bytes");
        assert!(
            stream.evidence.verified().is_none(),
            "TAR final data read must not publish evidence"
        );
        assert!(
            stream.reader.read_next(1, context()).await?.is_empty(),
            "TAR stream must report EOF after its declared bytes"
        );
        assert!(
            stream.evidence.verified().is_none(),
            "TAR EOF read must not publish evidence before finish"
        );
        let finished = stream.reader.finish(context()).await?;
        assert!(finished.confirms(&declared), "TAR finish evidence must confirm declaration");
        assert_eq!(
            stream.reader.finish(context()).await?,
            finished,
            "successful verification must remain repeatable"
        );
        assert_eq!(finished.crc_policy, StreamCrcPolicy::NotDeclared, "TAR CRC policy");
        assert_eq!(finished.verified_crc32, None, "TAR must not claim a verified content CRC");
        assert!(finished.container_revalidated, "TAR finish must revalidate container");
        assert_eq!(
            stream.evidence.verified().as_ref(),
            Some(&finished),
            "TAR finish must publish evidence once"
        );

        for (label, method) in [
            ("stored", zip::CompressionMethod::Stored),
            ("deflated", zip::CompressionMethod::Deflated),
        ] {
            let zip_path = dir.path().join(format!("stream-{label}.zip"));
            fs::write(&zip_path, zip_bytes(&[("member.bin", payload.as_slice())], method)?)?;
            let zip_uri = Uri::parse(&format!(
                "archive://{}!/member.bin",
                encode(zip_path.as_os_str().as_encoded_bytes())
            ))?;
            let mut stream = backend.open_stream_source(&zip_uri, context()).await?;
            let declared = match &stream.identity {
                SourceIdentity::Archive(identity) => identity.clone(),
                other => return Err(format!("expected archive identity, got {other:?}").into()),
            };
            let declared_crc = declared.member_crc32.ok_or("ZIP must declare a CRC")?;
            let bytes = stream.reader.read_next(4096, context()).await?;
            assert_eq!(bytes.as_slice(), payload.as_slice(), "ZIP {label} bytes");
            assert!(
                stream.evidence.verified().is_none(),
                "ZIP {label} final data read must not publish evidence"
            );
            let finished = stream.reader.finish(context()).await?;
            assert!(
                finished.confirms(&declared),
                "ZIP {label} finish evidence must confirm declaration"
            );
            assert_eq!(finished.crc_policy, StreamCrcPolicy::Declared, "ZIP {label} CRC policy");
            assert_eq!(
                finished.verified_crc32,
                Some(declared_crc),
                "ZIP {label} verified CRC must match declared CRC"
            );
            assert_eq!(
                stream.evidence.verified().as_ref(),
                Some(&finished),
                "ZIP {label} evidence must be published by finish"
            );
            assert!(
                stream.reader.read_next(1, context()).await?.is_empty(),
                "ZIP {label} verified stream must report EOF"
            );
        }
        Ok(())
    }

    #[tokio::test]
    async fn streaming_crc_mismatch_fails_at_finish_and_poisons_evidence()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = TempDir::new()?;
        let path = dir.path().join("bad-crc.zip");
        let payload = b"crc checked bytes";
        let mut bytes = zip_bytes(&[("member.bin", &payload[..])], zip::CompressionMethod::Stored)?;
        let central = bytes
            .windows(4)
            .position(|window| window == b"PK\x01\x02")
            .ok_or("ZIP central directory record missing")?;
        bytes[central + 16] ^= 0xff;
        fs::write(&path, bytes)?;
        let uri = Uri::parse(&format!(
            "archive://{}!/member.bin",
            encode(path.as_os_str().as_encoded_bytes())
        ))?;
        let mut stream = ArchiveBackend::default().open_stream_source(&uri, context()).await?;
        let read = stream.reader.read_next(4096, context()).await?;
        assert_eq!(read.as_slice(), &payload[..], "CRC mismatch must not alter delivered bytes");
        assert!(
            stream.evidence.verified().is_none(),
            "reaching declared bytes must not publish evidence"
        );
        let error = stream.reader.finish(context()).await;
        assert!(
            matches!(&error, Err(VfsError::InvalidInput(message)) if message.contains("CRC mismatch")),
            "wrong declared CRC must fail at finish, got {error:?}"
        );
        assert!(stream.evidence.verified().is_none(), "failed CRC must not publish evidence");
        let retry = stream.reader.finish(context()).await;
        assert!(retry.is_err(), "failed finish must poison later finish, got {retry:?}");
        assert!(stream.evidence.verified().is_none(), "poisoned retry must not publish evidence");
        Ok(())
    }

    #[tokio::test]
    async fn streaming_cancelled_finish_publishes_no_evidence_and_poisons()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = TempDir::new()?;
        let path = dir.path().join("cancel-finish.tar");
        let payload = b"cancel finish payload".to_vec();
        fs::write(&path, tar(&[("member.bin", payload.as_slice())]))?;
        let uri = Uri::parse(&format!(
            "archive://{}!/member.bin",
            encode(path.as_os_str().as_encoded_bytes())
        ))?;
        let mut stream = ArchiveBackend::default().open_stream_source(&uri, context()).await?;
        let bytes = stream.reader.read_next(4096, context()).await?;
        assert_eq!(bytes.as_slice(), payload.as_slice(), "TAR payload before finish");
        let cancelled = context();
        cancelled.cancellation.cancel();
        let error = stream.reader.finish(cancelled).await;
        assert!(
            matches!(error, Err(VfsError::Cancelled)),
            "cancelled finish must be typed Cancelled, got {error:?}"
        );
        assert!(stream.evidence.verified().is_none(), "cancelled finish must not publish evidence");
        assert!(
            stream.reader.read_next(1, context()).await.is_err(),
            "cancelled finish must reject subsequent reads"
        );
        let retry = stream.reader.finish(context()).await;
        assert!(retry.is_err(), "cancelled finish must poison later finish, got {retry:?}");
        assert!(
            stream.evidence.verified().is_none(),
            "poisoned finish must never publish evidence"
        );
        assert_eq!(fs::read(&path)?, tar(&[("member.bin", payload.as_slice())]));
        Ok(())
    }

    #[tokio::test]
    async fn streaming_revalidates_container_and_refuses_path_replacement()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = TempDir::new()?;
        let path = dir.path().join("swapped.tar");
        let payload = vec![7u8; 128 * 1024];
        fs::write(&path, tar(&[("member.bin", payload.as_slice())]))?;
        let uri = Uri::parse(&format!(
            "archive://{}!/member.bin",
            encode(path.as_os_str().as_encoded_bytes())
        ))?;
        let mut stream = ArchiveBackend::default().open_stream_source(&uri, context()).await?;
        let first = stream.reader.read_next(1024, context()).await?;
        assert_eq!(first.len(), 1024, "initial streamed chunk length");
        let replacement = dir.path().join("replacement.tar");
        fs::write(&replacement, tar(&[("member.bin", payload.as_slice())]))?;
        fs::rename(&replacement, &path)?;
        let error = stream.reader.read_next(1024, context()).await;
        assert!(
            matches!(&error, Err(VfsError::Io { source, .. }) if source.raw_os_error() == Some(libc::ESTALE)),
            "path inode switch must fail container revalidation, got {error:?}"
        );
        assert!(
            stream.evidence.verified().is_none(),
            "replaced container must not publish verified evidence"
        );
        Ok(())
    }

    #[tokio::test]
    async fn streaming_refuses_nested_chains_without_snapshot_fallback()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = TempDir::new()?;
        let outer = dir.path().join("outer.zip");
        fs::write(
            &outer,
            zip_bytes(&[("nested.zip", b"not read")], zip::CompressionMethod::Stored)?,
        )?;
        let outer_encoded = encode(outer.as_os_str().as_encoded_bytes()).replace('/', "%2F");
        let uri =
            Uri::parse(&format!("archive://archive%3A%2F%2F{outer_encoded}!/nested.zip!/member"))?;
        let error = ArchiveBackend::default().open_stream_source(&uri, context()).await;
        assert!(
            matches!(
                &error,
                Err(VfsError::Unsupported { op: "open_stream_source", scheme: "archive" })
            ),
            "nested streaming chain must be typed Unsupported, got {:?}",
            error.err()
        );
        Ok(())
    }

    #[tokio::test]
    async fn streaming_open_honors_cancellation() -> Result<(), Box<dyn std::error::Error>> {
        let dir = TempDir::new()?;
        let path = dir.path().join("cancel.tar");
        fs::write(&path, tar(&[("member.bin", b"x")]))?;
        let uri = Uri::parse(&format!(
            "archive://{}!/member.bin",
            encode(path.as_os_str().as_encoded_bytes())
        ))?;
        let cancelled = context();
        cancelled.cancellation.cancel();
        let error = ArchiveBackend::default().open_stream_source(&uri, cancelled).await;
        assert!(
            matches!(&error, Err(VfsError::Cancelled)),
            "cancelled open must be typed Cancelled, got {:?}",
            error.err()
        );
        assert_eq!(fs::read(&path)?, tar(&[("member.bin", b"x")]));
        Ok(())
    }
}
