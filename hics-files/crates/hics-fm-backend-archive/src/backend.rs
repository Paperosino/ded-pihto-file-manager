//! Read-only VFS view over a local archive container.
//!
//! The handle returned by `open_read` owns the verified member snapshot bytes only. It keeps
//! no local file descriptor and never derives a local path from an archive member.
use super::{Address, Archive, DEFAULT_CHUNK, Entry, Error};
use hics_fm_core::{EntryId, Uri, UriScheme};
use hics_fm_vfs::{
    ArchiveSourceIdentity, BackendRegistry, DirEntry, DirStream, DirectoryBatch, EntryKind,
    FileHandle, Follow, ListOptions, OpContext, ReadRequest, ReadSource, SourceIdentity, StatSync,
    StatxLike, StreamSource, StreamSourceRequest, Timestamp, VfsBackend, VfsError,
};
use std::{future::Future, io, os::unix::fs::MetadataExt, pin::Pin, sync::Arc};

const MAX_VFS_READ: usize = 1024 * 1024;

/// Read-only archive backend registered under the `archive` scheme.
///
/// Only `stat`, `list`, and `open_read` are implemented. Every mutating operation is the
/// trait's explicit `Unsupported`, so a local path can never be reached as a fallback.
#[derive(Clone, Debug)]
pub struct ArchiveBackend {
    max_chain_depth: usize,
    chunk: usize,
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
        if !(1..=8).contains(&max_chain_depth) {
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

    fn open_bytes(
        &self,
        uri: &Uri,
        worker: &OpContext,
        op: &'static str,
    ) -> Result<(Arc<[u8]>, ContainerStamp), VfsError> {
        worker.check()?;
        let address = self.address(uri, op)?;
        let mut archive = Archive::open_with_chunk(address, self.chunk)
            .map_err(|error| map_error(error, uri, op))?;
        let cursor = match archive.open_entry() {
            Ok(cursor) => cursor,
            Err(error) => {
                if matches!(&error, Error::Invalid("archive entry not found")) {
                    // An implicit directory has no record of its own; list() distinguishes
                    // it from a genuinely missing member without creating a local path.
                    match archive.list() {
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
            let data = bytes[start..end].to_vec();
            cx.check()?;
            Ok(data)
        })
    }
}

impl VfsBackend for ArchiveBackend {
    fn open_read(&self, uri: &Uri, cx: OpContext) -> hics_fm_vfs::OpenRequest {
        let backend = self.clone();
        let uri = uri.clone();
        hics_fm_vfs::blocking::run(cx, move |worker| {
            let (bytes, _) = backend.open_bytes(&uri, &worker, "open_read")?;
            Ok(FileHandle::new(ArchiveFile { bytes }))
        })
    }

    fn open_stream_source(&self, uri: &Uri, cx: OpContext) -> StreamSourceRequest {
        let backend = self.clone();
        let uri = uri.clone();
        hics_fm_vfs::blocking::run(cx, move |worker| {
            let (bytes, stamp) = backend.open_bytes(&uri, &worker, "open_stream_source")?;
            let size = u64::try_from(bytes.len())
                .map_err(|error| VfsError::InvalidInput(error.to_string()))?;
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
                member_crc32: crc32fast::hash(&bytes),
            };
            Ok(StreamSource {
                handle: FileHandle::new(ArchiveFile { bytes: Arc::clone(&bytes) }),
                identity: SourceIdentity::Archive(identity),
                logical_bytes: size,
            })
        })
    }

    fn stat(
        &self,
        uri: &Uri,
        _follow: Follow,
        _sync: StatSync,
        context: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<StatxLike, VfsError>> + Send>> {
        let backend = self.clone();
        let uri = uri.clone();
        hics_fm_vfs::blocking::run(context, move |worker| {
            worker.check()?;
            let mut address = backend.address(&uri, "stat")?;
            let selected = address.select_parent();
            let archive = Archive::open_with_chunk(address, backend.chunk)
                .map_err(|error| map_error(error, &uri, "stat"))?;
            let metadata = if let Some(name) = selected {
                let entries = archive.list().map_err(|error| map_error(error, &uri, "stat"))?;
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
        })
    }

    fn list(
        &self,
        uri: &Uri,
        options: ListOptions,
        context: OpContext,
    ) -> Result<DirStream, VfsError> {
        context.check()?;
        if options.expected_directory.is_some() {
            return Err(VfsError::Unsupported { op: "list", scheme: Self::SCHEME });
        }
        if !(256..=4096).contains(&options.batch_max) {
            return Err(VfsError::InvalidInput("batch_max must be between 256 and 4096".into()));
        }
        let backend = self.clone();
        let uri = uri.clone();
        let address = backend.address(&uri, "list")?;
        hics_fm_vfs::blocking::dir_stream(context, move |worker| {
            worker.check()?;
            let archive = Archive::open_with_chunk(address, backend.chunk)
                .map_err(|error| map_error(error, &uri, "list"))?;
            let entries = archive.list().map_err(|error| map_error(error, &uri, "list"))?;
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
                let mut child = DirEntry::new(EntryId(next_id), entry.name, kind);
                child.size = entry.size;
                child.modified = entry.modified.map(|sec| Timestamp { sec, nsec: 0 });
                children.push(child);
            }
            if children.is_empty() {
                return Ok(vec![DirectoryBatch::new(worker.generation, Vec::new(), true)]);
            }
            let mut batches = Vec::new();
            let mut pending = children.into_iter().peekable();
            loop {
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
            | "archive member exceeds snapshot limit" => {
                VfsError::Unsupported { op, scheme: ArchiveBackend::SCHEME }
            },
            other => VfsError::InvalidInput(other.into()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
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
                names.push(entry.name.as_bytes().to_vec());
            }
        }
        stream.close().await?;
        assert!(complete, "archive stream never reached EOF");
        names.sort();
        assert_eq!(names, vec![b"a.txt".to_vec(), b"b.txt".to_vec(), b"dir".to_vec()]);
        Ok(())
    }
}
