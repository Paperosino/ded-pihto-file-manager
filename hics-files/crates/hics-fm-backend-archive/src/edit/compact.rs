//! Fast deletion for contiguous classic ZIPs. Retain all remaining headers and compressed
//! bytes. Extended layouts go to the general writer before we touch the output.
use super::{File, OpContext, Read, Result, Seek, Write, index, io};
use std::io::SeekFrom;

fn transfer(input: &mut File, out: &mut File, mut size: u64, ctx: &OpContext) -> Result<()> {
    while size > 0 {
        ctx.check()?;
        let n = usize::try_from(size.min(4 << 20))?;
        let count = match rustix::fs::copy_file_range(&*input, None, &*out, None, n) {
            Ok(k) => u64::try_from(k)?,
            Err(rustix::io::Errno::INTR) => continue,
            Err(
                rustix::io::Errno::NOSYS
                | rustix::io::Errno::OPNOTSUPP
                | rustix::io::Errno::INVAL
                | rustix::io::Errno::XDEV,
            ) => io::copy(&mut (&mut *input).take(u64::try_from(n)?), &mut *out)?,
            Err(e) => return Err(e.into()),
        };
        if count == 0 {
            return Err("short ZIP input".into());
        }
        size -= count;
    }
    Ok(())
}

pub(super) fn remove(
    input: &mut File,
    output: &mut File,
    name: &str,
    ctx: &OpContext,
) -> Result<bool> {
    let len = input.metadata()?.len();
    if !(22..u64::from(u32::MAX)).contains(&len) {
        return Ok(false);
    }
    let mut end = index::read_at(input, len - 22, 22)?;
    if !end.starts_with(b"PK\x05\x06")
        || end.get(20..).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))? != [0, 0]
    {
        return Ok(false);
    }
    let (records, offset) = index::load(input, Some(ctx))?;
    if records.len() >= usize::from(u16::MAX) || len - offset - 22 > crate::MAX_ARCHIVE_INDEX_BYTES
    {
        return Ok(false);
    }
    let count = u16::try_from(records.len())?;
    if index::word(&end, 10)? != count
        || end.get(16..20).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?
            != u32::try_from(offset)?.to_le_bytes()
    {
        return Ok(false);
    }
    let mut directory = index::read_at(input, offset, usize::try_from(len - offset - 22)?)?;
    let mut start = 0;
    let mut skipped = None;
    let mut local = 0u64;
    let mut removed = 0u64;
    let mut seen = std::collections::BTreeSet::new();
    for r in records {
        ctx.check()?;
        let header = directory.get_mut(start..).ok_or("truncated central directory")?;
        let next = start
            + 46
            + usize::from(index::word(header, 28)?)
            + usize::from(index::word(header, 30)?)
            + usize::from(index::word(header, 32)?);
        if r.offset != local
            || r.flags & 9 != 0
            || r.special
            || header.get(42..46).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?
                != u32::try_from(local)?.to_le_bytes()
        {
            return Ok(false);
        }
        if !seen.insert(r.path) {
            return Err("duplicate ZIP name".into());
        }
        let h = index::read_at(input, local, 30 + r.raw.len())?;
        if !h.starts_with(b"PK\x03\x04")
            || h.get(6..26).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?
                != header.get(8..28).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?
            || h.get(30..).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))? != r.raw
            || usize::from(index::word(&h, 26)?) != r.raw.len()
        {
            return Ok(false);
        }
        let size = u64::try_from(h.len())? + u64::from(index::word(&h, 28)?) + r.compressed;
        if !r.dir && r.raw == name.as_bytes() {
            skipped = Some((start..next, local));
            removed = size;
        } else {
            header
                .get_mut(42..46)
                .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?
                .copy_from_slice(&u32::try_from(local - removed)?.to_le_bytes());
        }
        local = local.checked_add(size).ok_or("ZIP range overflow")?;
        if local > offset {
            return Err("overlapping ZIP data".into());
        }
        start = next;
    }
    if start != directory.len() || local != offset {
        return Ok(false);
    }
    let (range, at) = skipped.ok_or("regular member not found")?;
    directory.drain(range);
    end.get_mut(8..10)
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?
        .copy_from_slice(&(count - 1).to_le_bytes());
    end.get_mut(10..12)
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?
        .copy_from_slice(&(count - 1).to_le_bytes());
    end.get_mut(12..16)
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?
        .copy_from_slice(&u32::try_from(directory.len())?.to_le_bytes());
    end.get_mut(16..20)
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?
        .copy_from_slice(&u32::try_from(offset - removed)?.to_le_bytes());
    input.rewind()?;
    transfer(input, output, at, ctx)?;
    input.seek(SeekFrom::Start(at + removed))?;
    transfer(input, output, offset - at - removed, ctx)?;
    output.write_all(&directory)?;
    output.write_all(&end)?;
    Ok(true)
}
