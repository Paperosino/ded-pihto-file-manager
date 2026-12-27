//! Verified, read-only legacy ZIP import. Never write a password or forward it
//! to another process. All members must verify before the staging job starts.
use super::{Archive, Error, OpContext, Result, invalid};
use std::io::{Read, Seek, Write};

impl Archive {
    /// Only traditional ZIP encryption with store/deflate is eligible for
    /// the legacy warning. Strong encryption and AES use different formats.
    pub fn legacy_password_required(&self) -> bool {
        self.records.iter().any(|r| r.flags & 1 != 0)
            && self
                .records
                .iter()
                .all(|r| r.flags & 1 == 0 || (r.flags & 0x2040 == 0 && matches!(r.method, 0 | 8)))
    }

    pub(super) fn verify_legacy(&mut self, password: &[u8], ctx: &OpContext) -> Result<()> {
        if self.truncated
            || !self.address.chain.is_empty()
            || self.snapshot
            || password.is_empty()
            || !self.legacy_password_required()
        {
            return invalid("unsupported encrypted archive");
        }
        let mut offsets = Vec::with_capacity(self.records.len());
        for r in &self.records {
            ctx.check()?;
            offsets.push(if r.dir {
                None
            } else {
                Some(super::local_payload(&mut *self.input, r, self.boundary)?)
            });
        }
        let reader = std::io::BufReader::new(self.file.try_clone()?);
        let mut zip =
            zip::ZipArchive::new(reader).map_err(|_| Error::Invalid("invalid encrypted ZIP"))?;
        if zip.len() != self.records.len() {
            return invalid("inconsistent encrypted directory");
        }
        let mut disk = super::archive_worker::private_disk()?;
        let mut data = vec![0; self.chunk];
        let mut position = 0u64;
        for (index, (r, start)) in self.records.iter_mut().zip(offsets).enumerate() {
            ctx.check()?;
            let Some(start) = start else { continue };
            let mut input = if r.flags & 1 != 0 {
                zip.by_index_decrypt(index, password)
            } else {
                zip.by_index_raw(index)
            }
            .map_err(|_| Error::Invalid("password or integrity check failed"))?;
            if input.name_raw() != r.raw
                || input.header_start() != r.offset
                || input.data_start() != start
                || input.size() != r.size
                || input.compressed_size() != r.compressed
                || input.encrypted() != (r.flags & 1 != 0)
            {
                return invalid("inconsistent encrypted member");
            }
            let mut crc = crc32fast::Hasher::new();
            let mut left = r.size;
            let mut emit = |chunk: &[u8]| -> Result<()> {
                ctx.check()?;
                left = left
                    .checked_sub(chunk.len() as u64)
                    .ok_or(Error::Invalid("excess decrypted bytes"))?;
                crc.update(chunk);
                disk.write_all(chunk)?;
                Ok(())
            };
            // Mixed ZIPs need no password to inflate the plain members.
            // Never feed those to the local password-aware decoder.
            if r.flags & 1 == 0 && r.method == 8 {
                if input.compression() != zip::CompressionMethod::Deflated {
                    return invalid("inconsistent ZIP compression");
                }
                super::archive_worker::plain_member(&self.file, start, r, Some(ctx), emit)?;
            } else {
                if r.flags & 1 == 0
                    && (r.method != 0 || input.compression() != zip::CompressionMethod::Stored)
                {
                    return invalid("unsupported ZIP compression");
                }
                loop {
                    ctx.check()?;
                    let count = input
                        .read(&mut data)
                        .map_err(|_| Error::Invalid("password or integrity check failed"))?;
                    if count == 0 {
                        break;
                    }
                    emit(data.get(..count).ok_or(Error::Invalid("invalid archive range"))?)?;
                }
            }
            if left != 0 || Some(crc.finalize()) != r.crc {
                return invalid("password or integrity check failed");
            }
            // Only private preflighted Extraction owns these ranges. Retain
            // original metadata for the identity recheck on the pinned file.
            r.offset = position;
            r.compressed = r.size;
            r.method = 0;
            r.flags = 0;
            r.crc = None;
            position = position.checked_add(r.size).ok_or(Error::Invalid("snapshot overflow"))?;
        }
        self.check()?;
        disk.file.rewind()?;
        self.input = Box::new(disk.file);
        self.boundary = position;
        self.snapshot = true;
        Ok(())
    }
}
