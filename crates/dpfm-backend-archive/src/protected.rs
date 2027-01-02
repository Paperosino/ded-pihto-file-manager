//! Verified, read-only encrypted ZIP import. The decoder receives the secret
//! on an anonymous socket only. No path, argv, environment or disk copy.
mod aes;
use super::{Archive, Error, OpContext, Result, invalid};
use aes::Aes;
use std::io::{Read, Seek, Write};

pub(super) const FAILED: &str = "password or integrity check failed";

struct Payloads<I> {
    rows: I,
    current: Option<(u64, Option<u32>)>,
    crc: crc32fast::Hasher,
}

impl Archive {
    /// Only traditional ZIP encryption with store/deflate is eligible for
    /// the legacy warning. Strong encryption and AES use different formats.
    pub fn legacy_password_required(&self) -> bool {
        self.records.iter().any(|r| r.flags & 0x2041 == 1 && matches!(r.method, 0 | 8))
    }

    /// WinZip AES needs a password but does not warrant the ZipCrypto warning.
    pub fn aes_password_required(&self) -> bool {
        self.records.iter().any(|r| r.flags & 0x2041 == 1 && r.method == 99)
    }

    pub(super) fn verify_protected(&mut self, password: &[u8], ctx: &OpContext) -> Result<()> {
        if self.truncated
            || !self.address.chain.is_empty()
            || self.snapshot
            || password.is_empty()
            || !(self.legacy_password_required() || self.aes_password_required())
        {
            return invalid("unsupported encrypted archive");
        }
        let mut rows = Vec::new();
        let mut budget = 0u64;
        for r in &self.records {
            ctx.check()?;
            if !r.dir {
                let start = super::local_payload(&mut *self.input, r, self.boundary)?;
                if r.flags & 1 != 0 {
                    let aes = Aes::local(&mut *self.input, r, start)?;
                    rows.push((
                        r.size,
                        if aes.is_some_and(|a| a.version == 2) {
                            None
                        } else {
                            Some(r.crc.ok_or(Error::Invalid(FAILED))?)
                        },
                    ));
                    budget =
                        budget.checked_add(r.size).ok_or(Error::Invalid("snapshot overflow"))?;
                }
            }
        }
        let mut disk = super::archive_worker::private_disk()?;
        // Never trust the worker to select paths, offsets, or boundaries.
        // Consume only the concatenation of encrypted files in directory order.
        let mut verify = Payloads::new(rows.into_iter());
        super::archive_worker::legacy(&self.file, password, budget, ctx, |bytes| {
            ctx.check()?;
            verify.consume(bytes)?;
            disk.write_all(bytes)?;
            Ok(())
        })?;
        verify.finish()?;
        let mut protected = 0u64;
        let mut plain = budget;
        for r in &mut self.records {
            ctx.check()?;
            if r.dir {
                continue;
            }
            let cursor = if r.flags & 1 != 0 {
                &mut protected
            } else {
                // Plain data never goes through the password-aware inflater.
                Self::stream(&mut *self.input, r, self.boundary, self.chunk, Some(ctx), &mut disk)?;
                &mut plain
            };
            r.offset = *cursor;
            *cursor = cursor.checked_add(r.size).ok_or(Error::Invalid("snapshot overflow"))?;
            r.compressed = r.size;
            r.method = 0;
            r.flags = 0;
            r.crc = None;
        }
        self.check()?;
        disk.file.rewind()?;
        self.input = Box::new(disk.file);
        self.boundary = plain;
        self.snapshot = true;
        Ok(())
    }
}

impl<I: Iterator<Item = (u64, Option<u32>)>> Payloads<I> {
    fn new(mut rows: I) -> Self {
        Self { current: rows.next(), rows, crc: crc32fast::Hasher::new() }
    }

    fn consume(&mut self, mut bytes: &[u8]) -> Result<()> {
        while let Some((left, expected)) = self.current {
            if left == 0 {
                let actual = std::mem::take(&mut self.crc).finalize();
                if expected.is_some_and(|crc| crc != actual) {
                    return invalid(FAILED);
                }
                self.current = self.rows.next();
                continue;
            }
            if bytes.is_empty() {
                return Ok(());
            }
            let count = left.min(bytes.len() as u64);
            let (part, rest) =
                bytes.split_at_checked(usize::try_from(count)?).ok_or(Error::Invalid(FAILED))?;
            self.crc.update(part);
            self.current = Some((left - count, expected));
            bytes = rest;
        }
        if !bytes.is_empty() {
            return invalid(FAILED);
        }
        Ok(())
    }

    fn finish(mut self) -> Result<()> {
        self.consume(&[])?;
        if self.current.is_some() {
            return invalid(FAILED);
        }
        Ok(())
    }
}

// In the product this function is reached only inside the legacy worker.
// The standalone library keeps its local path for hosts without registration.
pub(super) fn decode_legacy(
    mut source: std::fs::File,
    password: &[u8],
    mut emit: impl FnMut(&[u8]) -> Result<()>,
) -> Result<()> {
    let (records, boundary) = super::index::load_local(&mut source, None, None)?;
    let (records, _) = super::index::validated(records, boundary, None)?;
    let mut offsets = Vec::with_capacity(records.len());
    for r in &records {
        offsets.push(if r.dir {
            None
        } else {
            let start = super::local_payload(&mut source, r, boundary)?;
            let aes = Aes::local(&mut source, r, start)?;
            if let Some(info) = aes {
                info.authenticate(&mut source, r, start, password)?;
            }
            Some((start, aes))
        });
    }
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(source))
        .map_err(|_| Error::Invalid("invalid encrypted ZIP"))?;
    if zip.len() != records.len() {
        return invalid("inconsistent encrypted directory");
    }
    let mut data = vec![0; super::DEFAULT_CHUNK];
    for (index, (r, start)) in records.iter().zip(offsets).enumerate() {
        let Some((start, aes)) = start else { continue };
        let encrypted = r.flags & 1 != 0;
        if encrypted && r.flags & 0x2040 != 0 {
            return invalid("unsupported encrypted archive");
        }
        if let Some(info) = aes {
            let raw = zip.by_index_raw(index).map_err(|_| Error::Invalid(FAILED))?;
            if Aes::parse(&raw.extra_data().ok_or(Error::Invalid(FAILED))?)? != info {
                return invalid("inconsistent AES headers");
            }
        }
        let mut input =
            if encrypted { zip.by_index_decrypt(index, password) } else { zip.by_index_raw(index) }
                .map_err(|_| Error::Invalid(FAILED))?;
        if input.name_raw() != r.raw
            || input.header_start() != r.offset
            || input.data_start() != Some(start)
            || input.size() != r.size
            || input.compressed_size() != r.compressed
            || input.encrypted() != encrypted
            || !matches!(
                (aes.map_or(r.method, |a| a.method), input.compression()),
                (0, zip::CompressionMethod::Stored) | (8, zip::CompressionMethod::Deflated)
            )
        {
            return invalid("inconsistent encrypted member");
        }
        if !encrypted {
            continue;
        }
        let mut left = r.size;
        loop {
            let count = input.read(&mut data).map_err(|_| Error::Invalid(FAILED))?;
            if count == 0 {
                break;
            }
            left = left.checked_sub(count as u64).ok_or(Error::Invalid(FAILED))?;
            emit(data.get(..count).ok_or(Error::Invalid(FAILED))?)?;
        }
        if left != 0 {
            return invalid(FAILED);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypted_ranges_require_exact_sizes_and_crc() -> Result<()> {
        let rows = [
            (0, Some(0)),
            (3, Some(crc32fast::hash(b"abc"))),
            (0, Some(0)),
            (2, Some(crc32fast::hash(b"de"))),
            (0, Some(0)),
        ];
        for split in 0..=5 {
            let mut verify = Payloads::new(rows.into_iter());
            let (a, b) = b"abcde".split_at_checked(split).ok_or(Error::Invalid("invalid split"))?;
            verify.consume(a)?;
            verify.consume(b)?;
            verify.finish()?;
        }
        for bad in [b"abcd".as_slice(), b"abcdf", b"abcdef", b"bacde"] {
            let mut verify = Payloads::new(rows.into_iter());
            assert!(
                verify.consume(bad).and_then(|()| verify.finish()).is_err(),
                "invalid encrypted stream accepted"
            );
        }
        Ok(())
    }
}
