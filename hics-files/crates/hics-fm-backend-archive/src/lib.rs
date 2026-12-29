//! Transactional ZIP and TAR editing, read-only ZIP and TAR directories, bounded entry decoding and byte-exact archive URIs.
mod address;
mod archive_worker;
mod backend;
mod cab;
mod compressed;
pub use archive_worker::archive_process;
pub mod drag;
pub mod edit;
mod extract;
mod protected;
pub use extract::{Extraction, ExtractionOptions, Step};
use hics_fm_vfs::{OpContext, VfsError};
mod index;
#[cfg(any(test, feature = "archive-fuzz"))]
mod memory_contract;
#[cfg(feature = "archive-fuzz")]
pub use memory_contract::{ArchiveFormat, fuzz_extract};
pub mod mount_runtime;
mod names;
mod namespace;
mod recovery;
mod stream;
mod tar_index;

pub use address::Address;
pub use backend::ArchiveBackend;
use hics_fm_core::EntryName;
use index::{Input, Record, read_at, word};
pub use names::{Legacy, select_encoding};
use std::{
    collections::BTreeMap,
    ffi::OsStr,
    fs::{File, Metadata},
    io::{self, Cursor, SeekFrom},
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
};

/// Default compressed input block size in bytes.
pub const DEFAULT_CHUNK: usize = 256 * 1024;

/// Maximum decoded member size accepted by the bounded streaming reader.
///
/// This is the spec default `archive.max_entry_bytes` (16 GiB), independent of the 64 MiB /
/// 80 MiB snapshot limits used by `Archive::open_entry`, so streaming can deliver larger
/// members without materializing them.
pub const MAX_STREAM_MEMBER_BYTES: u64 = 16_u64 << 30;

/// Maximum accepted decoded-to-compressed ratio for a streamed member (`archive.max_ratio_entry`).
pub const MAX_STREAM_COMPRESSION_RATIO: u64 = 1000;

/// Maximum compressed bytes read from the container into the streaming input buffer.
pub const MAX_STREAM_INPUT_BLOCK: usize = 256 * 1024;

/// Maximum decoded bytes returned by one stream read.
pub const MAX_STREAM_READ: usize = 1024 * 1024;

/// Maximum ZIP central-directory bytes the archive index parses into memory.
pub const MAX_ARCHIVE_INDEX_BYTES: u64 = 32 << 20;

/// Hard ZIP entry ceiling accepted by the archive index.
pub const MAX_ARCHIVE_ENTRIES: u64 = 1_000_000;

/// Configured ZIP entry ceiling accepted by the archive index.
pub const MAX_ARCHIVE_CONFIGURED_ENTRIES: u64 = 100_000;

/// Maximum TAR entries accepted by the seek-only index.
pub const MAX_TAR_ENTRIES: usize = 100_000;

/// Maximum TAR name bytes retained by the seek-only index.
pub const MAX_TAR_NAME_BYTES: usize = 32 << 20;

/// Maximum archive chain depth (also the configured ceiling).
pub const MAX_ARCHIVE_CHAIN_DEPTH: usize = 8;

const OUTPUT_BLOCK: usize = 1024 * 1024;

/// Archive errors never include member payloads.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Invalid path relative to the selected root.
    #[error(transparent)]
    Prefix(#[from] std::path::StripPrefixError),
    /// Archive metadata is not valid UTF-8.
    #[error(transparent)]
    Encoding(#[from] std::str::Utf8Error),
    /// Invalid local member or destination URI.
    #[error(transparent)]
    Uri(#[from] hics_fm_core::UriError),
    /// ZIP codec or central directory failure.
    #[error(transparent)]
    Zip(#[from] zip::result::ZipError),
    /// Index of the rejected member, counted from one.
    #[error("archive member {index}: {source}")]
    Member {
        /// Entry in the central directory.
        index: usize,
        /// Underlying validation or decoding error.
        #[source]
        source: Box<Error>,
    },
    /// A descriptor-relative filesystem operation failed.
    #[error(transparent)]
    System(#[from] rustix::io::Errno),
    /// Malformed or out-of-budget archive.
    #[error("{0}")]
    Invalid(&'static str),
    /// Unsupported member compression.
    #[error("unsupported ZIP compression method {0}")]
    Method(u16),
    /// Disk failure.
    #[error(transparent)]
    Io(#[from] io::Error),
    /// Invalid native integer width.
    #[error("archive size exceeds address space")]
    Size(#[from] std::num::TryFromIntError),
    /// Unsupported archive chain.
    #[error(transparent)]
    Vfs(#[from] hics_fm_vfs::VfsError),
}
type Result<T> = std::result::Result<T, Error>;

/// One immediate child of an archive directory.
pub struct Entry {
    /// TRUNCATED: reconstructed without a central directory.
    pub truncated: bool,
    /// Byte-exact segment, independent of the display encoding.
    pub name: EntryName,
    /// Decoded label for presentation.
    pub label: String,
    /// Original member bytes before DOS separator normalization.
    pub original: Vec<u8>,
    /// True when raw names cannot reliably distinguish the two legacy encodings.
    pub uncertain: bool,
    /// Decoder applied to the displayed name.
    pub encoding: &'static str,
    /// Canonical address for subsequent traversal.
    pub uri: String,
    /// Explicit or implied directory.
    pub directory: bool,
    /// Unix seconds, absent for implicit directories or invalid local dates.
    pub modified: Option<i64>,
    /// Uncompressed size for a file.
    pub size: Option<u64>,
    /// ZIP method number.
    pub method: Option<u16>,
    /// Encrypted contents cannot be opened in this reader.
    pub encrypted: bool,
    /// Links, devices, or other non-regular entries; listed but not readable as file bytes.
    pub special: bool,
}

/// Descriptor-pinned archive view. Consumers must call it outside the GUI thread.
pub struct Archive {
    snapshot: bool,
    stream_entry: Option<namespace::VolumeEntry>,
    truncated: bool,
    file: File,
    initial: Metadata,
    input: Box<dyn Input>,
    records: Vec<Record>,
    boundary: u64,
    address: Address,
    chunk: usize,
}
impl From<&'static str> for Error {
    fn from(message: &'static str) -> Self {
        Self::Invalid(message)
    }
}
impl Archive {
    /// True if this archive or its parent was reconstructed from local headers.
    #[must_use]
    pub fn truncated(&self) -> bool {
        self.truncated
    }
    /// Index the selected container without extracting its members to disk.
    #[must_use = "handle the opened resource or propagate the failure"]
    pub fn open(address: Address) -> Result<Self> {
        Self::open_with_chunk(address, DEFAULT_CHUNK)
    }
    /// Use a bounded archive.io_chunk_bytes override for the compressed stream.
    pub fn open_with_chunk(address: Address, chunk: usize) -> Result<Self> {
        Self::open_until(address, chunk, None)
    }
    fn open_until(address: Address, chunk: usize, cx: Option<&OpContext>) -> Result<Self> {
        let mut view = Self::open_container(address, chunk, cx, true)?;
        let chain = std::mem::take(&mut view.address.chain);
        for member in &chain {
            let bytes = view.read_path(member, cx)?;
            view.input = Box::new(bytes);
            let (records, boundary, truncated) = browse_index(&mut *view.input, cx)?;
            view.records = records;
            view.boundary = boundary;
            view.truncated |= truncated;
        }
        if let Some(cx) = cx {
            cx.check()?;
        }
        view.address.chain = chain;
        view.check()?;
        Ok(view)
    }
    /// Index only the outer container for a streaming source. Nested chains are refused before
    /// any payload is accessed and are never materialized as a snapshot.
    pub(crate) fn open_top_level(address: Address, chunk: usize, cx: &OpContext) -> Result<Self> {
        cx.check()?;
        if !address.chain.is_empty() {
            return Err(
                VfsError::Unsupported { op: "open_stream_source", scheme: "archive" }.into()
            );
        }
        let view = Self::open_container(address, chunk, Some(cx), false)?;
        cx.check()?;
        view.check()?;
        Ok(view)
    }
    fn open_container(
        address: Address,
        chunk: usize,
        cx: Option<&OpContext>,
        allow_snapshot: bool,
    ) -> Result<Self> {
        if let Some(cx) = cx {
            cx.check()?;
        }
        if !(4096..=1048576).contains(&chunk) {
            return invalid("archive.io_chunk_bytes must be 4096..1048576");
        }
        let entry = namespace::VolumeEntry::new(std::path::Path::new(OsStr::from_bytes(
            address.outer.local_bytes(),
        )))?;
        let file = entry.open(rustix::fs::OFlags::RDONLY | rustix::fs::OFlags::NOFOLLOW)?;
        let stream_entry = (!allow_snapshot).then_some(entry);
        let initial = file.metadata()?;
        if !initial.is_file() {
            return invalid("expected regular archive file");
        }
        if let Some(cx) = cx {
            cx.check()?;
        }
        let mut input: Box<dyn Input> = Box::new(file.try_clone()?);
        let snapshot = compressed::tar_snapshot(&mut *input, &file, cx, allow_snapshot)?;
        let materialized = snapshot.is_some();
        let (records, boundary, truncated) = if let Some(bytes) = snapshot {
            let len = bytes.metadata()?.len();
            input = Box::new(bytes);
            let (records, _) = tar_index::load(&mut *input, len, cx)?;
            let (records, boundary) = index::validated(records, len, cx)?;
            (records, boundary, false)
        } else {
            browse_index(&mut *input, cx)?
        };
        Ok(Self {
            snapshot: materialized,
            stream_entry,
            truncated,
            file,
            initial,
            input,
            records,
            boundary,
            address,
            chunk,
        })
    }
    fn check(&self) -> Result<()> {
        if stamp(&self.file.metadata()?) != stamp(&self.initial) {
            return invalid("archive changed; reopen it");
        }
        Ok(())
    }
    /// List only direct children. Descendants synthesize their missing parent once.
    pub fn list(&self) -> Result<Vec<Entry>> {
        self.list_with_encoding(Legacy::Auto)
    }
    /// Rebuild labels without reopening the file or changing member identity.
    pub fn list_with_encoding(&self, policy: Legacy) -> Result<Vec<Entry>> {
        self.list_until(policy, None)
    }
    fn list_until(&self, policy: Legacy, cx: Option<&OpContext>) -> Result<Vec<Entry>> {
        if let Some(cx) = cx {
            cx.check()?;
        }
        self.check()?;
        let prefix = &self.address.inner;
        let choice = names::detect(&self.records, policy, cx)?;
        let mut rows = BTreeMap::new();
        let mut found = prefix.is_empty();
        let container = self.address.container_prefix();
        let depth = prefix.split(|c| *c == b'/').filter(|c| !c.is_empty()).count();
        let mut uri_budget = 64_usize << 20;
        for record in &self.records {
            if let Some(cx) = cx {
                cx.check()?;
            }
            let tail = if prefix.is_empty() {
                record.path.as_slice()
            } else if record.path == *prefix {
                if !record.dir {
                    return invalid("expected archive directory");
                }
                found = true;
                continue;
            } else if let Some(path) =
                record.path.strip_prefix(prefix.as_slice()).and_then(|b| b.strip_prefix(b"/"))
            {
                path
            } else {
                continue;
            };
            found = true;
            let name = tail.split(|c| *c == b'/').next().ok_or(Error::Invalid("empty entry"))?;
            let implied = name.len() != tail.len();
            let directory = record.dir || implied;
            if implied && rows.contains_key(name) {
                continue;
            }
            // tail is a suffix of the sanitized path. Borrow the exact child
            // prefix, including for a directory implied by a deeper member.
            let end = record.path.len() - tail.len() + name.len();
            let full = record.path.get(..end).ok_or(Error::Invalid("invalid child name"))?;
            let (label, encoding) = names::label(record, choice.encoding);
            let label = if depth == 0 && !label.contains('/') {
                label
            } else {
                label.split('/').nth(depth).ok_or(Error::Invalid("invalid label"))?.to_owned()
            };
            let mut uri = String::with_capacity(container.len() + full.len() + 1);
            uri.push_str(&container);
            address::append_member(&mut uri, full, directory);
            if uri.len() > 65536 {
                return invalid("archive address too long");
            }
            uri_budget = uri_budget
                .checked_sub(uri.len())
                .ok_or(Error::Invalid("archive listing exceeds URI budget"))?;
            let entry = Entry {
                truncated: self.truncated,
                name: EntryName::new(name.to_vec())
                    .map_err(|_| Error::Invalid("invalid child name"))?,
                label,
                encoding,
                uncertain: choice.uncertain && encoding == choice.encoding.name(),
                original: if implied { full.to_vec() } else { record.raw.clone() },
                uri,
                directory,
                modified: if implied { None } else { record.modified },
                size: (!directory).then_some(record.size),
                method: (!directory && record.crc.is_some()).then_some(record.method),
                encrypted: !directory && record.flags & 1 != 0,
                special: !directory && record.special,
            };
            if let Some(old) = rows.insert(name, entry) {
                if !directory || !old.directory {
                    return invalid("ambiguous archive entry");
                }
                if implied {
                    rows.insert(name, old);
                }
            }
        }
        if !found {
            return invalid("archive directory not found");
        }
        self.check()?;
        Ok(rows.into_values().collect())
    }
    /// Return a verified seekable snapshot. Decoded members are limited to 64 MiB.
    pub fn open_entry(&mut self) -> Result<Cursor<Vec<u8>>> {
        self.read_path(&self.address.inner.clone(), None)
    }
    /// Stream a verified disk snapshot without allocating the whole member.
    pub fn write_entry(&mut self, out: &mut impl std::io::Write) -> Result<()> {
        if !self.snapshot {
            std::io::copy(&mut self.open_entry()?, out)?;
            return Ok(());
        }
        self.check()?;
        let mut records = self.records.iter().filter(|r| r.path == self.address.inner);
        let r = records.next().ok_or(Error::Invalid("archive entry not found"))?;
        if records.next().is_some() || r.crc.is_some() || r.method != 0 || r.compressed != r.size {
            return invalid("ambiguous or invalid disk snapshot entry");
        }
        Self::stream(&mut *self.input, r, self.boundary, self.chunk, None, out)?;
        self.check()
    }
    fn read_path(&mut self, path: &[u8], cx: Option<&OpContext>) -> Result<Cursor<Vec<u8>>> {
        if let Some(cx) = cx {
            cx.check()?;
        }
        self.check()?;
        let mut found = None;
        for record in &self.records {
            if let Some(cx) = cx {
                cx.check()?;
            }
            if record.path == path && found.replace(record).is_some() {
                return invalid("ambiguous archive entry");
            }
        }
        let r = found.ok_or(Error::Invalid("archive entry not found"))?;
        Self::decode(&mut *self.input, r, self.boundary, self.chunk, cx).and_then(|bytes| {
            self.check()?;
            Ok(bytes)
        })
    }
    fn decode(
        reader: &mut dyn Input,
        r: &Record,
        boundary: u64,
        chunk: usize,
        ctx: Option<&OpContext>,
    ) -> Result<Cursor<Vec<u8>>> {
        let mut bytes = Vec::new();
        Self::payload_offset(reader, r, boundary)?;
        Self::stream(reader, r, boundary, chunk, ctx, &mut bytes)?;
        Ok(Cursor::new(bytes))
    }

    fn payload_offset(reader: &mut dyn Input, r: &Record, boundary: u64) -> Result<u64> {
        if r.size > 64 << 20 || r.compressed > 80 << 20 {
            return invalid("archive member exceeds snapshot limit");
        }
        payload_cursor(reader, r, boundary)
    }

    // Only private, unpublished sinks may receive bytes before the final CRC.
    fn stream(
        reader: &mut dyn Input,
        r: &Record,
        boundary: u64,
        chunk: usize,
        ctx: Option<&OpContext>,
        sink: &mut impl io::Write,
    ) -> Result<()> {
        let start = payload_cursor(reader, r, boundary)?;
        reader.seek(SeekFrom::Start(start))?;
        let mut crc = crc32fast::Hasher::new();
        let mut emit = |bytes: &[u8]| -> Result<()> {
            if let Some(ctx) = ctx {
                ctx.check()?;
            }
            sink.write_all(bytes)?;
            crc.update(bytes);
            Ok(())
        };
        match r.method {
            0 if r.compressed == r.size => {
                let mut left = usize::try_from(r.size)?;
                let mut bytes = vec![0; chunk.min(left)];
                while left > 0 {
                    if let Some(ctx) = ctx {
                        ctx.check()?;
                    }
                    let n = bytes.len().min(left);
                    reader.read_exact(
                        bytes.get_mut(..n).ok_or(Error::Invalid("invalid archive range"))?,
                    )?;
                    emit(bytes.get(..n).ok_or(Error::Invalid("invalid archive range"))?)?;
                    left -= n;
                }
            },
            0 => return invalid("inconsistent stored ZIP size"),
            8 if archive_worker::registered() => {
                let mut left = r.size;
                archive_worker::isolated_member(reader, start, r, ctx, |bytes| {
                    left = left
                        .checked_sub(bytes.len() as u64)
                        .ok_or(Error::Invalid("excess ZIP member output"))?;
                    emit(bytes)
                })?;
                if left != 0 {
                    return invalid("short ZIP member output");
                }
            },
            8 => inflate(reader, r.compressed, r.size, chunk, ctx, &mut emit)?,
            method => return Err(Error::Method(method)),
        }
        if r.crc.is_some_and(|expected| crc.finalize() != expected) {
            return invalid("ZIP entry size or CRC mismatch");
        }
        Ok(())
    }
}

impl Archive {
    /// Enumerate canonical member paths and stable record numbers for a read-only mount.
    /// No payload is exposed until the corresponding record passes verification.
    pub fn mount_members(&self) -> impl Iterator<Item = (usize, &[u8], bool, u64)> {
        self.records.iter().enumerate().map(|(i, r)| (i, r.path.as_slice(), r.dir, r.size))
    }

    /// Materialize into a private, unpublished sink. Discard the sink on any error.
    pub fn materialize_member(&mut self, index: usize, sink: &mut File) -> Result<()> {
        self.check()?;
        let r = self.records.get(index).ok_or(Error::Invalid("invalid archive member"))?;
        check_stream_limits(r)?;
        Self::stream(&mut *self.input, r, self.boundary, self.chunk, None, sink)?;
        self.check()
    }
}
fn invalid<T>(message: &'static str) -> Result<T> {
    Err(Error::Invalid(message))
}

fn stamp(meta: &Metadata) -> (u64, i64, i64, i64, i64) {
    (meta.len(), meta.mtime(), meta.mtime_nsec(), meta.ctime(), meta.ctime_nsec())
}

fn inflate(
    input: &mut dyn Input,
    compressed: u64,
    size: u64,
    chunk: usize,
    ctx: Option<&OpContext>,
    emit: &mut impl FnMut(&[u8]) -> Result<()>,
) -> Result<()> {
    use flate2::{Decompress, FlushDecompress, Status};
    let mut state = Decompress::new(false);
    let mut block = vec![0; chunk];
    // An extra byte detects excess output even if the claimed CRC matches the prefix.
    let mut output = vec![0; (usize::try_from(size)? + 1).min(OUTPUT_BLOCK)];
    let mut left = compressed;
    let mut available = &[] as &[u8];
    loop {
        if let Some(ctx) = ctx {
            ctx.check()?;
        }
        if available.is_empty() && left > 0 {
            let n = chunk.min(usize::try_from(left)?);
            input.read_exact(block.get_mut(..n).ok_or(Error::Invalid("invalid archive range"))?)?;
            available = block.get(..n).ok_or(Error::Invalid("invalid archive range"))?;
            left -= u64::try_from(n)?;
        }
        let consumed = state.total_in();
        let produced = state.total_out();
        let end = output.len().min(usize::try_from(size - produced)? + 1);
        let status = state
            .decompress(
                available,
                output.get_mut(..end).ok_or(Error::Invalid("invalid archive range"))?,
                FlushDecompress::None,
            )
            .map_err(|_| Error::Invalid("invalid ZIP deflate stream"))?;
        available = available
            .get(usize::try_from(state.total_in() - consumed)?..)
            .ok_or(Error::Invalid("invalid archive range"))?;
        if state.total_out() > size {
            return invalid("deflate output exceeds ZIP size");
        }
        let n = usize::try_from(state.total_out() - produced)?;
        if n > 0 {
            emit(output.get(..n).ok_or(Error::Invalid("invalid archive range"))?)?;
        }
        if status == Status::StreamEnd {
            if state.total_in() != compressed || state.total_out() != size {
                return invalid("inconsistent deflate lengths");
            }
            return Ok(());
        }
        if state.total_in() == consumed && state.total_out() == produced {
            return invalid("incomplete ZIP deflate stream");
        }
    }
}
fn browse_index(input: &mut dyn Input, cx: Option<&OpContext>) -> Result<(Vec<Record>, u64, bool)> {
    match index::load(input, cx) {
        Ok((r, n)) => Ok((r, n, false)),
        Err(Error::Invalid("absent EOCD")) => recovery::scan(input, cx).map(|(r, n)| (r, n, true)),
        Err(e) => Err(e),
    }
}

/// Locate a regular member's payload without imposing the snapshot size limit.
fn payload_cursor(reader: &mut dyn Input, r: &Record, boundary: u64) -> Result<u64> {
    if r.dir || r.special {
        return invalid("only regular archive entries can be read");
    }
    if r.flags & 1 != 0 {
        return invalid("encrypted ZIP entry unsupported");
    }
    local_payload(reader, r, boundary)
}

fn local_payload(reader: &mut dyn Input, r: &Record, boundary: u64) -> Result<u64> {
    let start = if r.crc.is_none() {
        r.offset
    } else {
        // The central name is bounded by the index parser. Fetch it with
        // the fixed header, then verify both local length and exact bytes.
        let length = 30 + r.raw.len();
        let Some(after_name) =
            r.offset.checked_add(u64::try_from(length)?).filter(|end| *end <= boundary)
        else {
            return invalid("archive data outside payload");
        };
        let header = read_at(reader, r.offset, length)?;
        if !header.starts_with(b"PK\x03\x04")
            || word(&header, 8)? != r.method
            || word(&header, 6)? != r.flags
        {
            return invalid("local header mismatch");
        }
        let len = usize::from(word(&header, 26)?);
        if len != r.raw.len() || header.get(30..) != Some(r.raw.as_slice()) {
            return invalid("local name mismatch");
        }
        after_name
            .checked_add(u64::from(word(&header, 28)?))
            .ok_or(Error::Invalid("archive data outside payload"))?
    };
    if start.checked_add(r.compressed).is_none_or(|end| end > boundary) {
        return invalid("archive data outside payload");
    }
    Ok(start)
}

/// Enforce the explicit streaming member and compression-ratio policy before payload access.
fn check_stream_limits(r: &Record) -> Result<()> {
    if r.size > MAX_STREAM_MEMBER_BYTES {
        return invalid("archive member exceeds streaming size limit");
    }
    if r.size > 0 {
        let Some(limit) = r.compressed.checked_mul(MAX_STREAM_COMPRESSION_RATIO) else {
            return invalid("archive member compression ratio overflow");
        };
        if r.size > limit {
            return invalid("archive member exceeds streaming compression ratio");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    mod stream {
        use super::super::*;
        use std::io::Write;

        #[test]
        fn local_header_and_name_share_one_read() -> Result<()> {
            struct Probe(Cursor<Vec<u8>>, usize);
            impl io::Read for Probe {
                fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                    self.1 += 1;
                    io::Read::read(&mut self.0, buf)
                }
            }
            impl io::Seek for Probe {
                fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
                    io::Seek::seek(&mut self.0, pos)
                }
            }
            impl Input for Probe {
                fn backing_file(&self) -> Option<&File> {
                    None
                }
            }

            let mut central = vec![0; 46];
            central[..4].copy_from_slice(b"PK\x01\x02");
            central[28] = 3;
            central.extend_from_slice(b"abc");
            let (record, _) = index::parse(&central)?;
            let mut local = vec![0; 30];
            local[..4].copy_from_slice(b"PK\x03\x04");
            local[26] = 3;
            local[28] = 2;
            local.extend_from_slice(b"abcXY");
            let mut probe = Probe(Cursor::new(local), 0);
            assert!(
                local_payload(&mut probe, &record, 32).is_err(),
                "ZIP local name extends past the 32-byte limit"
            );
            assert_eq!(probe.1, 0);
            assert_eq!(local_payload(&mut probe, &record, 35)?, 35);
            assert_eq!(probe.1, 1);
            assert_eq!(probe.0.position(), 33);
            assert!(
                local_payload(&mut probe, &record, 34).is_err(),
                "ZIP extra field extends past the 34-byte limit"
            );
            for (at, byte) in [(26, 2), (26, 4), (32, b'd')] {
                let original = probe.0.get_ref()[at];
                probe.0.get_mut()[at] = byte;
                assert!(
                    matches!(
                        local_payload(&mut probe, &record, 35),
                        Err(Error::Invalid("local name mismatch"))
                    ),
                    "expected a local name mismatch after setting byte {at} to {byte}"
                );
                probe.0.get_mut()[at] = original;
            }
            probe.0.get_mut().truncate(32);
            assert!(
                local_payload(&mut probe, &record, 35).is_err(),
                "ZIP reader accepted a truncated local name"
            );
            Ok(())
        }

        #[test]
        fn deflate_batches_bound_output_and_reject_a_valid_prefix() -> Result<()> {
            let data = vec![42; OUTPUT_BLOCK * 3 + 17];
            let mut compressor =
                flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
            compressor.write_all(&data)?;
            let compressed = compressor.finish()?;
            let mut record = Record {
                path: vec![],
                raw: vec![],
                unicode: None,
                dir: false,
                method: 8,
                flags: 0,
                size: u64::try_from(data.len())?,
                compressed: u64::try_from(compressed.len())?,
                offset: 0,
                crc: Some(crc32fast::hash(&data)),
                special: false,
                opaque_metadata: false,
                modified: None,
                mode: None,
            };
            let mut observed = Vec::new();
            let mut count = 0;
            inflate(
                &mut Cursor::new(compressed.clone()),
                record.compressed,
                record.size,
                4096,
                None,
                &mut |part| {
                    assert!(part.len() <= OUTPUT_BLOCK, "oversized batch: {}", part.len());
                    count += 1;
                    observed.extend_from_slice(part);
                    Ok(())
                },
            )?;
            assert!(
                count >= 4,
                "expected four or more writes for three MiB plus tail, got {count}"
            );
            assert_eq!(observed.len(), data.len());
            assert_eq!(Some(crc32fast::hash(&observed)), record.crc);
            record.size -= 1;
            let result = inflate(
                &mut Cursor::new(compressed),
                record.compressed,
                record.size,
                4096,
                None,
                &mut |_| Ok(()),
            );
            assert!(
                matches!(result, Err(Error::Invalid("deflate output exceeds ZIP size"))),
                "truncated claim accepted or wrong rejection: {result:?}"
            );
            Ok(())
        }

        #[test]
        fn stream_limits_are_explicit_and_snapshot_limits_remain() -> Result<()> {
            let base = Record {
                path: vec![],
                raw: vec![],
                unicode: None,
                dir: false,
                method: 8,
                flags: 0,
                size: 1024,
                compressed: 2,
                offset: 0,
                crc: Some(0),
                special: false,
                opaque_metadata: false,
                modified: None,
                mode: None,
            };
            check_stream_limits(&base)?;
            let oversized =
                Record { size: MAX_STREAM_MEMBER_BYTES + 1, compressed: 1, ..base.clone() };
            assert!(
                matches!(
                    check_stream_limits(&oversized),
                    Err(Error::Invalid("archive member exceeds streaming size limit"))
                ),
                "decoded member above the streaming cap must be refused"
            );
            let inflated = Record { size: 1001, compressed: 1, ..base.clone() };
            assert!(
                matches!(
                    check_stream_limits(&inflated),
                    Err(Error::Invalid("archive member exceeds streaming compression ratio"))
                ),
                "ratio above 1000:1 must be refused"
            );
            let ratio_overflow = Record { size: 1, compressed: u64::MAX, ..base.clone() };
            assert!(
                matches!(
                    check_stream_limits(&ratio_overflow),
                    Err(Error::Invalid("archive member compression ratio overflow"))
                ),
                "u64 overflow in the ratio policy must be refused"
            );
            let snapshot =
                Record { size: (64 << 20) + 1, compressed: (64 << 20) + 1, crc: None, ..base };
            let mut empty = Cursor::new(Vec::new());
            assert!(
                matches!(
                    Archive::payload_offset(&mut empty, &snapshot, u64::MAX),
                    Err(Error::Invalid("archive member exceeds snapshot limit"))
                ),
                "the existing 64 MiB snapshot limit must remain for open_read"
            );
            Ok(())
        }
    }
}
