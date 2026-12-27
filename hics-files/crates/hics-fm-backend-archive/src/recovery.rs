//! Read-only salvage. Never use a reconstructed index to rewrite the original.
use super::{
    Error, MAX_ARCHIVE_CONFIGURED_ENTRIES, MAX_ARCHIVE_INDEX_BYTES, Result,
    index::{Input, Record, parse, read_at, word},
    invalid,
};
use hics_fm_vfs::OpContext;
use std::io::SeekFrom;

fn header(src: &mut dyn Input, pos: u64, len: u64) -> Result<(Record, u64, u64)> {
    let h = read_at(src, pos, 30)?;
    let names = usize::from(word(&h, 26)?);
    let extra = usize::from(word(&h, 28)?);
    if !h.starts_with(b"PK\x03\x04")
        || names == 0
        || names > 1024
        || extra > 4096
        || word(&h, 6)? & !0x806 != 0
        || !matches!(word(&h, 8)?, 0 | 8)
    {
        return invalid("unsupported local header");
    }
    let n = names + extra;
    let start = pos + 30 + u64::try_from(n)?;
    if start > len {
        return invalid("short local header");
    }
    // Reuse path, ZIP64 size, timestamp and Unicode validation from the central parser.
    let mut cd = vec![0; 46];
    cd.get_mut(..4).ok_or(Error::Invalid("invalid archive range"))?.copy_from_slice(b"PK\x01\x02");
    cd.get_mut(6..32)
        .ok_or(Error::Invalid("invalid archive range"))?
        .copy_from_slice(h.get(4..30).ok_or(Error::Invalid("invalid archive range"))?);
    cd.extend_from_slice(&read_at(src, pos + 30, n)?);
    let (mut r, _) = parse(&cd)?;
    r.offset = pos;
    let end = start
        .checked_add(r.compressed)
        .filter(|v| *v <= len)
        .ok_or(Error::Invalid("incomplete member"))?;
    if (r.dir && r.size != 0) || (r.method == 0 && r.compressed != r.size) {
        return invalid("invalid member size");
    }
    Ok((r, start, end))
}

fn candidate(src: &mut dyn Input, pos: u64, len: u64, work: &mut u64) -> Result<(Record, u64)> {
    let (r, start, end) = header(src, pos, len)?;
    let count = usize::try_from(r.size.min(4096))?;
    let mut sample = [0; 4096];
    if r.method == 0 {
        src.read_exact(sample.get_mut(..count).ok_or(Error::Invalid("invalid archive range"))?)?;
    } else {
        let limit = r.compressed.min(65536);
        *work = work.saturating_add(limit);
        let bytes = read_at(src, start, usize::try_from(limit)?)?;
        let mut state = flate2::Decompress::new(false);
        let status = state
            .decompress(&bytes, &mut sample, flate2::FlushDecompress::None)
            .map_err(|_| Error::Invalid("invalid sample"))?;
        if state.total_out() != u64::try_from(count)?
            || (r.size < 4096
                && (status != flate2::Status::StreamEnd || state.total_in() != r.compressed))
        {
            return invalid("short deflate sample");
        }
    }
    if r.size <= 4096
        && r.crc
            != Some(crc32fast::hash(
                sample.get(..count).ok_or(Error::Invalid("invalid archive range"))?,
            ))
    {
        return invalid("bad member CRC");
    }
    Ok((r, end))
}

pub(super) fn scan(src: &mut dyn Input, ctx: Option<&OpContext>) -> Result<(Vec<Record>, u64)> {
    let len = src.seek(SeekFrom::End(0))?;
    if !super::archive_worker::registered() {
        return scan_local(src, ctx);
    }
    let offsets = super::archive_worker::recovery_offsets(src, len, ctx)?;
    from_offsets(src, len, &offsets, ctx)
}

// Only offsets cross the worker boundary. Re-read all names, sizes and
// permissions from the pinned input and reject overlapping or forged ranges.
fn from_offsets(
    src: &mut dyn Input,
    len: u64,
    offsets: &[u8],
    ctx: Option<&OpContext>,
) -> Result<(Vec<Record>, u64)> {
    if offsets.is_empty()
        || offsets.len() % 8 != 0
        || offsets.len() as u64 > MAX_ARCHIVE_CONFIGURED_ENTRIES * 8
    {
        return invalid("invalid recovery offset table");
    }
    let mut rows = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    let mut next = 0;
    let mut index_bytes = 0;
    for bytes in offsets.chunks_exact(8) {
        if let Some(cx) = ctx {
            cx.check()?;
        }
        let at =
            u64::from_le_bytes(bytes.try_into().map_err(|_| Error::Invalid("invalid offset"))?);
        if at < next || len.saturating_sub(at) < 30 {
            return invalid("invalid recovery offset");
        }
        let (record, _, end) = header(src, at, len)?;
        next = end;
        index_bytes += 46 + u64::try_from(record.raw.len())?;
        if index_bytes > MAX_ARCHIVE_INDEX_BYTES || !seen.insert(record.path.clone()) {
            return invalid("duplicate or oversized recovery index");
        }
        rows.push(record);
    }
    super::index::validated(rows, len, ctx)
}

pub(super) fn scan_local(
    src: &mut dyn Input,
    ctx: Option<&OpContext>,
) -> Result<(Vec<Record>, u64)> {
    let len = src.seek(SeekFrom::End(0))?;
    let mut pos = 0;
    let mut rows = Vec::new();
    let mut work = 0u64;
    let mut index_bytes = 0;
    let mut seen = std::collections::BTreeSet::new();
    while len - pos >= 30 {
        if let Some(cx) = ctx {
            cx.check()?;
        }
        let block = read_at(src, pos, usize::try_from((len - pos).min(65536))?)?;
        work += u64::try_from(block.len())?;
        let base = pos;
        let mut next = pos + u64::try_from(block.len() - 3)?;
        for (i, sig) in block.windows(4).enumerate() {
            if sig != b"PK\x03\x04" {
                continue;
            }
            let at = base + u64::try_from(i)?;
            if at < pos || len - at < 30 {
                continue;
            }
            if let Some(cx) = ctx {
                cx.check()?;
            }
            work += 64;
            if work > 128 << 20 {
                return invalid("ZIP recovery scan limit");
            }
            match candidate(src, at, len, &mut work) {
                Ok((record, end)) => {
                    index_bytes += 46 + u64::try_from(record.raw.len())?;
                    if index_bytes > MAX_ARCHIVE_INDEX_BYTES
                        || u64::try_from(rows.len())? >= MAX_ARCHIVE_CONFIGURED_ENTRIES
                        || !seen.insert(record.path.clone())
                    {
                        return invalid("duplicate or oversized recovery index");
                    }
                    rows.push(record);
                    pos = end;
                    next = next.max(end);
                },
                Err(Error::Invalid(_)) => {
                    work += 5200;
                },
                Err(e) => return Err(e),
            }
        }
        if work > 128 << 20 {
            return invalid("ZIP recovery scan limit");
        }
        pos = next;
    }
    if rows.is_empty() {
        return invalid("no recoverable ZIP members");
    }
    super::index::validated(rows, len, ctx)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_forged_salvage_offsets() -> Result<()> {
        let mut bytes = vec![0_u8; 31];
        bytes[..4].copy_from_slice(b"PK\x03\x04");
        bytes[26] = 1;
        bytes[30] = b'x';
        let mut input = std::io::Cursor::new(bytes);
        let zero = 0_u64.to_le_bytes();
        let (rows, _) = from_offsets(&mut input, 31, &zero, None)?;
        assert_eq!(rows.len(), 1);
        for bad in [vec![], vec![0; 7], vec![0; 16], vec![255; 8], 1_u64.to_le_bytes().to_vec()] {
            assert!(
                from_offsets(&mut input, 31, &bad, None).is_err(),
                "accepted invalid offsets {bad:?}"
            );
        }
        input.get_mut()[0] = 0;
        assert!(from_offsets(&mut input, 31, &zero, None).is_err(), "accepted non-ZIP signature");
        Ok(())
    }
}
