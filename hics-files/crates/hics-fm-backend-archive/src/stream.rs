//! Forward-only, bounded streaming of one top-level ZIP or TAR member.
//!
//! The reader keeps only a bounded compressed-input block, returns at most one MiB per read,
//! and never materializes the whole member, extracts it, or creates a member file. The
//! container descriptor stays open through `finish`, so the same stream that delivers the
//! data also validates size/CRC and revalidates the pinned descriptor and pathname at EOF.
//! Evidence stays empty after the last data read and is published only by a successful
//! `finish`; a failed or cancelled `finish` poisons the stream permanently.
use super::{
    Archive, Error, MAX_STREAM_INPUT_BLOCK, MAX_STREAM_READ, Result, check_stream_limits, invalid,
    payload_cursor,
};
use flate2::{Decompress, FlushDecompress, Status};
use hics_fm_vfs::{OpContext, StreamCrcPolicy, StreamEvidence, VerifiedSourceIdentity, VfsError};
use std::{
    fs::{File, Metadata},
    os::unix::fs::{FileExt, MetadataExt},
};

enum DecodeState {
    Stored,
    Deflate(DeflateState),
    Worker(super::archive_worker::MemberPipe),
}

struct DeflateState {
    decoder: Decompress,
    buffer: Vec<u8>,
    begin: usize,
    end: usize,
    remaining: u64,
    compressed_total: u64,
    declared_size: u64,
    finished: bool,
}

pub(crate) struct MemberStream {
    file: File,
    initial: Metadata,
    path: super::namespace::VolumeEntry,
    member_uri: String,
    declared_size: u64,
    declared_crc: Option<u32>,
    payload_start: u64,
    evidence: StreamEvidence,
    position: u64,
    crc: crc32fast::Hasher,
    verified: Option<VerifiedSourceIdentity>,
    failed: bool,
    state: DecodeState,
}

impl Archive {
    /// Start a forward-only stream of the selected top-level member.
    ///
    /// Declared size/CRC come only from the index. No member payload is decoded here, so
    /// Begin can persist declared metadata without verification.
    pub(crate) fn into_stream(
        mut self,
        member_uri: String,
        evidence: StreamEvidence,
        cx: &OpContext,
    ) -> Result<MemberStream> {
        cx.check()?;
        self.check()?;
        let path = self.stream_entry.ok_or(Error::Invalid("missing archive stream root"))?;
        let selected = self.address.inner.clone();
        let mut matches = self.records.iter().filter(|record| record.path == selected);
        let record = match matches.next() {
            Some(record) => record,
            None => {
                let implied_directory = selected.is_empty()
                    || self.records.iter().any(|candidate| {
                        candidate.path.len() > selected.len()
                            && candidate.path.starts_with(&selected)
                            && candidate.path.get(selected.len()) == Some(&b'/')
                    });
                return if implied_directory {
                    Err(VfsError::Unsupported { op: "open_stream_source", scheme: "archive" }
                        .into())
                } else {
                    invalid("archive entry not found")
                };
            },
        };
        if matches.next().is_some() {
            return invalid("ambiguous archive entry");
        }
        if record.dir || record.special {
            return invalid("only regular archive entries can be read");
        }
        if record.flags & 1 != 0 {
            return invalid("encrypted ZIP entry unsupported");
        }
        check_stream_limits(record)?;
        let declared_size = record.size;
        let declared_compressed = record.compressed;
        let declared_crc = record.crc;
        let method = record.method;
        let payload_start = payload_cursor(&mut *self.input, record, self.boundary)?;
        // The index reader is the last other owner of the input cursor.
        // Transfer the original read-only file to the isolated worker. The
        // parent keeps only an independent O_PATH pin for verification.
        drop(self.input);
        let mut file = self.file;
        let state = match method {
            0 if declared_compressed == declared_size => DecodeState::Stored,
            0 => return invalid("inconsistent stored ZIP size"),
            8 if super::archive_worker::registered() => {
                let pin = verified_name(&path, &self.initial)?;
                let input = std::mem::replace(&mut file, pin);
                DecodeState::Worker(super::archive_worker::MemberPipe::new(
                    input,
                    declared_compressed,
                )?)
            },
            8 => DecodeState::Deflate(DeflateState {
                decoder: Decompress::new(false),
                buffer: vec![0; self.chunk.min(MAX_STREAM_INPUT_BLOCK)],
                begin: 0,
                end: 0,
                remaining: declared_compressed,
                compressed_total: declared_compressed,
                declared_size,
                finished: false,
            }),
            other => return Err(Error::Method(other)),
        };
        let stream = MemberStream {
            file,
            initial: self.initial,
            path,
            member_uri,
            declared_size,
            declared_crc,
            payload_start,
            evidence,
            position: 0,
            crc: crc32fast::Hasher::new(),
            verified: None,
            failed: false,
            state,
        };
        stream.revalidate()?;
        cx.check()?;
        Ok(stream)
    }
}

impl MemberStream {
    pub(crate) fn declared_size(&self) -> u64 {
        self.declared_size
    }

    pub(crate) fn declared_crc(&self) -> Option<u32> {
        self.declared_crc
    }

    /// Permanently mark this one-shot stream as failed. A stream that already completed a
    /// successful `finish` keeps its published evidence readable.
    pub(crate) fn fail(&mut self) {
        if self.verified.is_none() {
            self.failed = true;
            if matches!(self.state, DecodeState::Worker(_)) {
                self.state = DecodeState::Stored;
            }
        }
    }

    /// Pinned descriptor and current path must still name the same container stamp.
    ///
    /// The stream pins the opened inode and never re-resolves the URI to another file. The
    /// pathname is checked only to detect replacement/unlink while the fd remains pinned.
    fn revalidate(&self) -> Result<()> {
        let current = self.file.metadata()?;
        if identity_stamp(&current) != identity_stamp(&self.initial) {
            return invalid("archive changed; reopen it");
        }
        verified_name(&self.path, &self.initial)?;
        Ok(())
    }

    pub(crate) fn read_next_chunk(&mut self, max_length: u32, cx: &OpContext) -> Result<Vec<u8>> {
        if self.failed {
            return invalid("archive stream failed");
        }
        cx.check()?;
        let max_length = usize::try_from(max_length)
            .map_err(|_| Error::Invalid("invalid archive stream read length"))?;
        if max_length == 0 || max_length > MAX_STREAM_READ {
            return invalid("invalid archive stream read length");
        }
        if self.position > self.declared_size {
            return invalid("archive entry size mismatch");
        }
        if self.verified.is_some() {
            // Already verified and published by finish: only EOF is reported here.
            self.revalidate()?;
            return Ok(Vec::new());
        }
        self.revalidate()?;
        if self.position == self.declared_size {
            // Reaching the declared byte count is not verification. Evidence stays empty until
            // finish checks size, CRC policy, deflate end and container revalidation.
            return Ok(Vec::new());
        }
        let remaining = self.declared_size - self.position;
        let want = usize::try_from(remaining.min(u64::try_from(max_length)?))?;
        let data = self.read_data(want, cx)?;
        if data.is_empty() {
            return invalid("incomplete archive stream");
        }
        if self.declared_crc.is_some() {
            self.crc.update(&data);
        }
        let produced = u64::try_from(data.len())?;
        self.position = self
            .position
            .checked_add(produced)
            .ok_or(Error::Invalid("archive stream size overflow"))?;
        if self.position > self.declared_size {
            return invalid("archive entry size mismatch");
        }
        cx.check()?;
        Ok(data)
    }

    pub(crate) fn finish_verification(&mut self, cx: &OpContext) -> Result<VerifiedSourceIdentity> {
        let outcome = self.finish_verification_inner(cx);
        if outcome.is_err() {
            self.fail();
        }
        outcome
    }

    fn finish_verification_inner(&mut self, cx: &OpContext) -> Result<VerifiedSourceIdentity> {
        if self.failed {
            return invalid("archive stream failed");
        }
        if let Some(verified) = &self.verified {
            self.revalidate()?;
            return Ok(verified.clone());
        }
        cx.check()?;
        if self.position != self.declared_size {
            return invalid("archive entry size mismatch");
        }
        if let DecodeState::Worker(pipe) = &mut self.state {
            pipe.finish(self.payload_start, self.declared_size, cx)?;
        } else if matches!(&self.state, DecodeState::Deflate(_)) {
            self.finish_deflate(cx)?;
        }
        let computed =
            if self.declared_crc.is_some() { Some(self.crc.clone().finalize()) } else { None };
        if self.declared_crc.is_some_and(|declared| computed != Some(declared)) {
            return invalid("ZIP entry size or CRC mismatch");
        }
        self.revalidate()?;
        let policy = if self.declared_crc.is_some() {
            StreamCrcPolicy::Declared
        } else {
            StreamCrcPolicy::NotDeclared
        };
        let evidence = VerifiedSourceIdentity {
            member_uri: self.member_uri.clone(),
            verified_size: self.position,
            declared_crc32: self.declared_crc,
            verified_crc32: computed,
            crc_policy: policy,
            container_device_major: libc::major(self.initial.dev()),
            container_device_minor: libc::minor(self.initial.dev()),
            container_inode: self.initial.ino(),
            container_size: self.initial.len(),
            container_mtime_sec: self.initial.mtime(),
            container_mtime_nsec: self.initial.mtime_nsec(),
            container_ctime_sec: self.initial.ctime(),
            container_ctime_nsec: self.initial.ctime_nsec(),
            container_revalidated: true,
        };
        // Last cancellation check immediately before the single publication. There is no
        // fallible step or cancellation check after publish, so a failed/cancelled finish
        // never leaves evidence published and a later finish cannot retry a poisoned stream.
        cx.check()?;
        if !self.evidence.publish(evidence.clone()) {
            return invalid("archive stream evidence already published");
        }
        self.verified = Some(evidence.clone());
        Ok(evidence)
    }

    fn read_data(&mut self, want: usize, cx: &OpContext) -> Result<Vec<u8>> {
        cx.check()?;
        let Self { file, state, position, declared_size, payload_start, .. } = self;
        match state {
            DecodeState::Stored => {
                read_stored(file, *payload_start, *declared_size, *position, want, cx)
            },
            DecodeState::Worker(pipe) => pipe.read(*payload_start, *declared_size, want, cx),
            DecodeState::Deflate(deflate) => {
                read_deflate(file, *payload_start, *position, deflate, want, cx)
            },
        }
    }

    fn finish_deflate(&mut self, cx: &OpContext) -> Result<()> {
        let Self { file, state, payload_start, .. } = self;
        let DecodeState::Deflate(deflate) = &mut *state else {
            return Ok(());
        };
        if deflate.finished {
            if deflate.decoder.total_in() != deflate.compressed_total
                || deflate.decoder.total_out() != deflate.declared_size
            {
                return invalid("inconsistent deflate lengths");
            }
            return Ok(());
        }
        if deflate.decoder.total_out() != deflate.declared_size {
            return invalid("archive entry size mismatch");
        }
        let mut probe = [0u8; 1];
        while !deflate.finished {
            cx.check()?;
            if deflate.begin == deflate.end {
                if deflate.remaining == 0 {
                    return invalid("incomplete ZIP deflate stream");
                }
                let count =
                    usize::try_from(deflate.remaining.min(u64::try_from(deflate.buffer.len())?))?;
                let consumed = deflate
                    .compressed_total
                    .checked_sub(deflate.remaining)
                    .ok_or(Error::Invalid("archive stream offset overflow"))?;
                let offset = payload_start
                    .checked_add(consumed)
                    .ok_or(Error::Invalid("archive stream offset overflow"))?;
                file.read_exact_at(
                    deflate
                        .buffer
                        .get_mut(..count)
                        .ok_or(Error::Invalid("invalid archive range"))?,
                    offset,
                )?;
                deflate.begin = 0;
                deflate.end = count;
                deflate.remaining -= u64::try_from(count)?;
            }
            let before_in = deflate.decoder.total_in();
            let before_out = deflate.decoder.total_out();
            let status = deflate
                .decoder
                .decompress(
                    deflate
                        .buffer
                        .get(deflate.begin..deflate.end)
                        .ok_or(Error::Invalid("invalid archive range"))?,
                    &mut probe,
                    FlushDecompress::None,
                )
                .map_err(|_| Error::Invalid("invalid ZIP deflate stream"))?;
            let used = usize::try_from(deflate.decoder.total_in() - before_in)?;
            deflate.begin += used;
            let produced = deflate.decoder.total_out() - before_out;
            if produced > 0 || deflate.decoder.total_out() != deflate.declared_size {
                return invalid("deflate output exceeds ZIP size");
            }
            if status == Status::StreamEnd {
                if deflate.decoder.total_in() != deflate.compressed_total
                    || deflate.decoder.total_out() != deflate.declared_size
                {
                    return invalid("inconsistent deflate lengths");
                }
                deflate.finished = true;
                break;
            }
            if used == 0 {
                return invalid("incomplete ZIP deflate stream");
            }
        }
        Ok(())
    }
}

fn read_stored(
    file: &File,
    payload_start: u64,
    declared_size: u64,
    position: u64,
    want: usize,
    cx: &OpContext,
) -> Result<Vec<u8>> {
    cx.check()?;
    let remaining =
        declared_size.checked_sub(position).ok_or(Error::Invalid("archive entry size mismatch"))?;
    let count = want.min(usize::try_from(remaining)?);
    if count == 0 {
        return invalid("incomplete archive stream");
    }
    let offset = payload_start
        .checked_add(position)
        .ok_or(Error::Invalid("archive stream offset overflow"))?;
    let mut data = vec![0u8; count];
    file.read_exact_at(&mut data, offset)?;
    cx.check()?;
    Ok(data)
}

fn read_deflate(
    file: &File,
    payload_start: u64,
    position: u64,
    state: &mut DeflateState,
    want: usize,
    cx: &OpContext,
) -> Result<Vec<u8>> {
    if state.finished {
        return invalid("incomplete ZIP deflate stream");
    }
    if state.decoder.total_out() != position {
        return invalid("archive entry size mismatch");
    }
    let mut out = vec![0u8; want];
    let mut produced_total = 0usize;
    while produced_total < want {
        cx.check()?;
        if state.begin == state.end {
            if state.remaining == 0 {
                return invalid("incomplete ZIP deflate stream");
            }
            let count = usize::try_from(state.remaining.min(u64::try_from(state.buffer.len())?))?;
            let consumed = state
                .compressed_total
                .checked_sub(state.remaining)
                .ok_or(Error::Invalid("archive stream offset overflow"))?;
            let offset = payload_start
                .checked_add(consumed)
                .ok_or(Error::Invalid("archive stream offset overflow"))?;
            file.read_exact_at(
                state.buffer.get_mut(..count).ok_or(Error::Invalid("invalid archive range"))?,
                offset,
            )?;
            state.begin = 0;
            state.end = count;
            state.remaining -= u64::try_from(count)?;
        }
        let before_in = state.decoder.total_in();
        let before_out = state.decoder.total_out();
        let status = state
            .decoder
            .decompress(
                state
                    .buffer
                    .get(state.begin..state.end)
                    .ok_or(Error::Invalid("invalid archive range"))?,
                out.get_mut(produced_total..).ok_or(Error::Invalid("invalid archive range"))?,
                FlushDecompress::None,
            )
            .map_err(|_| Error::Invalid("invalid ZIP deflate stream"))?;
        let used = usize::try_from(state.decoder.total_in() - before_in)?;
        state.begin += used;
        let produced = usize::try_from(state.decoder.total_out() - before_out)?;
        if state.decoder.total_out() > state.declared_size {
            return invalid("deflate output exceeds ZIP size");
        }
        produced_total += produced;
        if status == Status::StreamEnd {
            // Deflate-end length/CRC verification belongs to finish; read_next only delivers
            // decoded bytes. finish_deflate validates exact compressed/decode lengths.
            state.finished = true;
            break;
        }
        if used == 0 && produced == 0 {
            return invalid("incomplete ZIP deflate stream");
        }
    }
    if produced_total == 0 {
        return invalid("incomplete archive stream");
    }
    out.truncate(produced_total);
    Ok(out)
}

fn verified_name(path: &super::namespace::VolumeEntry, initial: &Metadata) -> Result<File> {
    let pin = match path.open(rustix::fs::OFlags::PATH) {
        Err(err)
            if matches!(
                err.raw_os_error(),
                Some(libc::ENOENT | libc::ENOTDIR | libc::ELOOP | libc::EXDEV)
            ) =>
        {
            return invalid("archive changed; reopen it");
        },
        other => other?,
    };
    let named = pin.metadata()?;
    if !named.is_file() || identity_stamp(&named) != identity_stamp(initial) {
        return invalid("archive changed; reopen it");
    }
    Ok(pin)
}

fn identity_stamp(metadata: &Metadata) -> (u64, u64, u64, i64, i64, i64, i64) {
    (
        metadata.dev(),
        metadata.ino(),
        metadata.len(),
        metadata.mtime(),
        metadata.mtime_nsec(),
        metadata.ctime(),
        metadata.ctime_nsec(),
    )
}
