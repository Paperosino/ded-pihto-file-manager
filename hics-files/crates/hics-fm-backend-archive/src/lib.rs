//! Read-only ZIP and TAR directories, bounded entry decoding and byte-exact archive URIs.
mod address;
mod backend;
mod extract;
pub use extract::{Extraction, ExtractionOptions, Step};
use hics_fm_vfs::OpContext;
mod index;
mod names;
mod tar_index;

pub use address::Address;
pub use backend::ArchiveBackend;
use hics_fm_core::EntryName;
use index::{Input, Record, read_at, word};
pub use names::Legacy;
use std::{
    collections::BTreeMap,
    ffi::OsStr,
    fs::{File, Metadata, OpenOptions},
    io::{self, Cursor, SeekFrom},
    os::unix::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
};

/// Archive errors never include member payloads.
#[derive(Debug, thiserror::Error)]
pub enum Error {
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
fn invalid<T>(message: &'static str) -> Result<T> {
    Err(Error::Invalid(message))
}

/// One immediate child of an archive directory.
pub struct Entry {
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

fn stamp(meta: &Metadata) -> (u64, i64, i64, i64, i64) {
    (meta.len(), meta.mtime(), meta.mtime_nsec(), meta.ctime(), meta.ctime_nsec())
}

/// Default compressed input block size in bytes.
pub const DEFAULT_CHUNK: usize = 256 * 1024;

const OUTPUT_BLOCK: usize = 1024 * 1024;

fn inflate(
    input: &mut dyn Input,
    record: &Record,
    chunk: usize,
    ctx: Option<&OpContext>,
    emit: &mut impl FnMut(&[u8]) -> Result<()>,
) -> Result<()> {
    use flate2::{Decompress, FlushDecompress, Status};
    let mut state = Decompress::new(false);
    let mut block = vec![0; chunk];
    // An extra byte detects excess output even if the claimed CRC matches the prefix.
    let mut output = vec![0; (usize::try_from(record.size)? + 1).min(OUTPUT_BLOCK)];
    let mut left = record.compressed;
    let mut available = &[][..];
    loop {
        if let Some(ctx) = ctx {
            ctx.check()?;
        }
        if available.is_empty() && left > 0 {
            let n = chunk.min(usize::try_from(left)?);
            input.read_exact(&mut block[..n])?;
            available = &block[..n];
            left -= u64::try_from(n)?;
        }
        let consumed = state.total_in();
        let produced = state.total_out();
        let end = output.len().min(usize::try_from(record.size - produced)? + 1);
        let status = state
            .decompress(available, &mut output[..end], FlushDecompress::None)
            .map_err(|_| Error::Invalid("invalid ZIP deflate stream"))?;
        available = &available[usize::try_from(state.total_in() - consumed)?..];
        if state.total_out() > record.size {
            return invalid("deflate output exceeds ZIP size");
        }
        let n = usize::try_from(state.total_out() - produced)?;
        if n > 0 {
            emit(&output[..n])?;
        }
        if status == Status::StreamEnd {
            if state.total_in() != record.compressed || state.total_out() != record.size {
                return invalid("inconsistent deflate lengths");
            }
            return Ok(());
        }
        if state.total_in() == consumed && state.total_out() == produced {
            return invalid("incomplete ZIP deflate stream");
        }
    }
}

/// Descriptor-pinned archive view. Consumers must call it outside the GUI thread.
pub struct Archive {
    file: File,
    initial: Metadata,
    input: Box<dyn Input>,
    records: Vec<Record>,
    boundary: u64,
    address: Address,
    chunk: usize,
}
impl Archive {
    /// Index the selected container without extracting its members to disk.
    pub fn open(address: Address) -> Result<Self> {
        Self::open_with_chunk(address, DEFAULT_CHUNK)
    }
    /// Use a bounded archive.io_chunk_bytes override for the compressed stream.
    pub fn open_with_chunk(address: Address, chunk: usize) -> Result<Self> {
        if !(4096..=1048576).contains(&chunk) {
            return invalid("archive.io_chunk_bytes must be 4096..1048576");
        }
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
            .open(OsStr::from_bytes(address.outer.local_bytes()))?;
        let initial = file.metadata()?;
        if !initial.is_file() {
            return invalid("expected regular archive file");
        }
        let mut input: Box<dyn Input> = Box::new(file.try_clone()?);
        let (records, boundary) = index::load(&mut *input)?;
        let mut view = Self { file, initial, input, records, boundary, address, chunk };
        for i in 0..view.address.chain.len() {
            let bytes = view.read_path(&view.address.chain[i].clone())?;
            view.input = Box::new(bytes);
            (view.records, view.boundary) = index::load(&mut *view.input)?;
        }
        view.check()?;
        Ok(view)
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
        self.check()?;
        let prefix = &self.address.inner;
        let choice = names::detect(&self.records, policy);
        let mut rows = BTreeMap::new();
        let mut found = prefix.is_empty();
        let mut uri_budget = 64_usize << 20;
        for record in &self.records {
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
            let mut full = prefix.clone();
            if !full.is_empty() {
                full.push(b'/');
            }
            full.extend_from_slice(name);
            let (label, encoding) = names::label(record, choice.encoding);
            let depth = prefix.split(|c| *c == b'/').filter(|c| !c.is_empty()).count();
            let label =
                label.split('/').nth(depth).ok_or(Error::Invalid("invalid label"))?.to_owned();
            let uri = self.address.entry_uri(&full, directory);
            if uri.len() > 65536 {
                return invalid("archive address too long");
            }
            uri_budget = uri_budget
                .checked_sub(uri.len())
                .ok_or(Error::Invalid("archive listing exceeds URI budget"))?;
            let entry = Entry {
                name: EntryName::new(name.to_vec())
                    .map_err(|_| Error::Invalid("invalid child name"))?,
                label,
                encoding,
                uncertain: choice.uncertain && encoding == choice.encoding.name(),
                original: if implied { full.clone() } else { record.raw.clone() },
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
        self.read_path(&self.address.inner.clone())
    }
    fn read_path(&mut self, path: &[u8]) -> Result<Cursor<Vec<u8>>> {
        self.check()?;
        let mut matches = self.records.iter().filter(|r| r.path == path);
        let r = matches.next().ok_or(Error::Invalid("archive entry not found"))?;
        if matches.next().is_some() {
            return invalid("ambiguous archive entry");
        }
        Self::decode(&mut *self.input, r, self.boundary, self.chunk, None).and_then(|bytes| {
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
        Self::stream(reader, r, boundary, chunk, ctx, &mut bytes)?;
        Ok(Cursor::new(bytes))
    }

    fn payload_offset(reader: &mut dyn Input, r: &Record, boundary: u64) -> Result<u64> {
        if r.dir || r.special {
            return invalid("only regular archive entries can be read");
        }
        if r.flags & 1 != 0 {
            return invalid("encrypted ZIP entry unsupported");
        }
        if r.size > 64 << 20 || r.compressed > 80 << 20 {
            return invalid("archive member exceeds snapshot limit");
        }
        let start = if r.crc.is_none() {
            r.offset
        } else {
            let header = read_at(reader, r.offset, 30)?;
            if !header.starts_with(b"PK\x03\x04")
                || word(&header, 8)? != r.method
                || word(&header, 6)? != r.flags
            {
                return invalid("local header mismatch");
            }
            let len = usize::from(word(&header, 26)?);
            if len != r.raw.len() || read_at(reader, r.offset + 30, len)? != r.raw {
                return invalid("local name mismatch");
            }
            r.offset + 30 + u64::try_from(len)? + u64::from(word(&header, 28)?)
        };
        if start.checked_add(r.compressed).is_none_or(|end| end > boundary) {
            return invalid("archive data outside payload");
        }
        Ok(start)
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
        let start = Self::payload_offset(reader, r, boundary)?;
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
                    reader.read_exact(&mut bytes[..n])?;
                    emit(&bytes[..n])?;
                    left -= n;
                }
            },
            0 => return invalid("inconsistent stored ZIP size"),
            8 => inflate(reader, r, chunk, ctx, &mut emit)?,
            method => return Err(Error::Method(method)),
        }
        if r.crc.is_some_and(|expected| crc.finalize() != expected) {
            return invalid("ZIP entry size or CRC mismatch");
        }
        Ok(())
    }
}

#[cfg(test)]
mod stream_tests {
    use super::*;
    use std::io::Write;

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
            modified: None,
        };
        let mut observed = Vec::new();
        let mut count = 0;
        inflate(&mut Cursor::new(compressed.clone()), &record, 4096, None, &mut |part| {
            assert!(part.len() <= OUTPUT_BLOCK, "oversized batch: {}", part.len());
            count += 1;
            observed.extend_from_slice(part);
            Ok(())
        })?;
        assert!(count >= 4, "expected four or more writes for three MiB plus tail, got {count}");
        assert_eq!(observed.len(), data.len());
        assert_eq!(Some(crc32fast::hash(&observed)), record.crc);
        record.size -= 1;
        let result = inflate(&mut Cursor::new(compressed), &record, 4096, None, &mut |_| Ok(()));
        assert!(
            matches!(result, Err(Error::Invalid("deflate output exceeds ZIP size"))),
            "truncated claim accepted or wrong rejection: {result:?}"
        );
        Ok(())
    }
}
