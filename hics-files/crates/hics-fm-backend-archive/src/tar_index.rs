//! Seek-only uncompressed TAR. Use tar for header validation, never unpack paths.
//! Raw iteration keeps extension payloads out of memory. Unsupported extensions
//! fail closed instead of applying only part of their path or size metadata.
use super::{
    Error, MAX_TAR_ENTRIES, MAX_TAR_NAME_BYTES, Result,
    address::sanitize,
    index::{Input, Record, read_at},
    invalid,
};
use hics_fm_vfs::OpContext;
use std::{collections::BTreeMap, io::SeekFrom};

fn parse_local(
    input: &mut dyn Input,
    len: u64,
    ctx: Option<&OpContext>,
) -> Result<(Vec<Record>, u64)> {
    if let Some(ctx) = ctx {
        ctx.check()?;
    }
    input.seek(SeekFrom::Start(0))?;
    let mut records = Vec::new();
    let mut regular = BTreeMap::new();
    let mut end = 0;
    let mut names = 0usize;
    {
        let mut archive = tar::Archive::new(&mut *input);
        for (index, entry) in archive.entries_with_seek()?.raw(true).enumerate() {
            if let Some(ctx) = ctx {
                ctx.check()?;
            }
            if index >= MAX_TAR_ENTRIES {
                return invalid("TAR entry count exceeds 100000");
            }
            let entry = entry?;
            let ty = entry.header().entry_type();
            let bad = |message| Error::Member {
                index: index + 1,
                source: Box::new(Error::Invalid(message)),
            };
            if !ty.is_file() && !ty.is_dir() && !ty.is_hard_link() {
                return Err(bad("TAR symlink, special entry or unsupported extension"));
            }
            let raw = entry.path_bytes().into_owned();

            names += raw.len();
            if names > MAX_TAR_NAME_BYTES {
                return invalid("TAR index exceeds name budget");
            }
            let body = entry.raw_file_position();
            let length = entry.size();
            if !ty.is_file() && length != 0 {
                return Err(bad("non-file TAR entry carries data"));
            }
            let padded = length.checked_add(511).ok_or_else(|| bad("invalid TAR size"))? & !511;
            end = body
                .checked_add(padded)
                .filter(|n| *n <= len)
                .ok_or_else(|| bad("truncated TAR member"))?;
            if ty.is_dir() && (raw == b"./" || raw == b".") {
                continue;
            }
            let path = sanitize(raw.strip_prefix(b"./").unwrap_or(&raw))
                .map_err(|source| Error::Member { index: index + 1, source: Box::new(source) })?;
            let (offset, size) = if ty.is_hard_link() {
                let name = entry.link_name_bytes().ok_or_else(|| bad("missing TAR link target"))?;
                let key = sanitize(name.strip_prefix(b"./").unwrap_or(&name))
                    .map_err(|_| bad("unsafe TAR link target"))?;
                *regular.get(&key).ok_or_else(|| bad("TAR link requires earlier regular member"))?
            } else {
                if ty.is_file() && regular.insert(path.clone(), (body, length)).is_some() {
                    return Err(bad("ambiguous TAR file name"));
                }
                (body, length)
            };
            let modified = entry.header().mtime().ok().and_then(|n| i64::try_from(n).ok());
            let mode = entry.header().mode().ok().map(|mode| mode & 0o7777);
            records.push(Record {
                path,
                raw,
                unicode: None,
                dir: ty.is_dir(),
                method: 0,
                flags: 0,
                size,
                compressed: size,
                offset,
                crc: None,
                special: false,
                opaque_metadata: false,
                modified,
                mode,
            });
        }
    }
    if end.checked_add(1024).is_none_or(|n| n > len)
        || read_at(input, end, 1024)?.iter().any(|b| *b != 0)
    {
        return invalid("TAR requires two zero end blocks");
    }
    Ok((records, end))
}

// Resolve hard links in the worker. Never trust extraction paths from the wire.
pub(super) fn encode(input: &mut dyn Input, len: u64, out: &mut impl std::io::Write) -> Result<()> {
    // A valid TAR end is block-aligned. Use an impossible offset to return
    // a bounded member number without accepting arbitrary worker text.
    let (rows, end) = match parse_local(input, len, None) {
        Err(Error::Member { index, .. }) => {
            out.write_all(&u64::MAX.to_le_bytes())?;
            out.write_all(&u32::try_from(index)?.to_le_bytes())?;
            return Ok(());
        },
        other => other?,
    };
    out.write_all(&end.to_le_bytes())?;
    out.write_all(&u32::try_from(rows.len())?.to_le_bytes())?;
    for row in rows {
        out.write_all(&[u8::from(row.dir)])?;
        out.write_all(&row.offset.to_le_bytes())?;
        out.write_all(&row.size.to_le_bytes())?;
        out.write_all(&row.modified.unwrap_or(-1).to_le_bytes())?;
        out.write_all(&row.mode.unwrap_or(u32::MAX).to_le_bytes())?;
        out.write_all(&u32::try_from(row.raw.len())?.to_le_bytes())?;
        out.write_all(&row.raw)?;
    }
    Ok(())
}

pub(super) fn load(
    input: &mut dyn Input,
    len: u64,
    ctx: Option<&OpContext>,
) -> Result<(Vec<Record>, u64)> {
    if !super::archive_worker::registered() {
        return parse_local(input, len, ctx);
    }
    let limit = 12 + MAX_TAR_NAME_BYTES + MAX_TAR_ENTRIES * 33;
    let bytes =
        super::archive_worker::index_bytes(input, len, ctx, "tar-index", u64::try_from(limit)?)?;
    let (rows, end) = decode(&bytes, len, ctx)?;
    if read_at(input, end, 1024)?.iter().any(|b| *b != 0) {
        return invalid("TAR requires two zero end blocks");
    }
    Ok((rows, end))
}

fn decode(mut bytes: &[u8], len: u64, ctx: Option<&OpContext>) -> Result<(Vec<Record>, u64)> {
    fn take<const N: usize>(data: &mut &[u8]) -> Result<[u8; N]> {
        use std::io::Read;
        let mut field = [0; N];
        data.read_exact(&mut field)?;
        Ok(field)
    }
    let end = u64::from_le_bytes(take(&mut bytes)?);
    let count = usize::try_from(u32::from_le_bytes(take(&mut bytes)?))?;
    if end == u64::MAX {
        if !bytes.is_empty()
            || !(1..=MAX_TAR_ENTRIES).contains(&count)
            || u64::try_from(count)? > len / 512
        {
            return invalid("malformed TAR rejection");
        }
        return Err(Error::Member {
            index: count,
            source: Box::new(Error::Invalid("invalid or unsupported TAR entry")),
        });
    }
    if end % 512 != 0
        || end.checked_add(1024).is_none_or(|n| n > len)
        || count > MAX_TAR_ENTRIES
        || count > bytes.len() / 33
    {
        return invalid("invalid TAR index bounds");
    }
    let mut budget = MAX_TAR_NAME_BYTES;
    let mut rows = Vec::with_capacity(count);
    for _ in 0..count {
        if let Some(cx) = ctx {
            cx.check()?;
        }
        let dir = match take(&mut bytes)? {
            [0] => false,
            [1] => true,
            _ => return invalid("invalid TAR index type"),
        };
        let offset = u64::from_le_bytes(take(&mut bytes)?);
        let size = u64::from_le_bytes(take(&mut bytes)?);
        let time = i64::from_le_bytes(take(&mut bytes)?);
        let mode = u32::from_le_bytes(take(&mut bytes)?);
        let n = usize::try_from(u32::from_le_bytes(take(&mut bytes)?))?;
        if offset < 512
            || offset % 512 != 0
            || offset.checked_add(size).is_none_or(|pos| pos > end)
            || (dir && size != 0)
            || time < -1
            || (mode != u32::MAX && mode > 0o7777)
            || n == 0
            || n > budget
            || n > 256
        {
            return invalid("invalid TAR index entry");
        }
        budget -= n;
        let (raw, rest) = bytes.split_at_checked(n).ok_or(Error::Invalid("short TAR name"))?;
        bytes = rest;
        let path = sanitize(raw.strip_prefix(b"./").unwrap_or(raw))?;
        rows.push(Record {
            path,
            raw: raw.to_vec(),
            unicode: None,
            dir,
            method: 0,
            flags: 0,
            size,
            compressed: size,
            offset,
            crc: None,
            special: false,
            opaque_metadata: false,
            modified: (time >= 0).then_some(time),
            mode: (mode != u32::MAX).then_some(mode),
        });
    }
    if !bytes.is_empty() {
        return invalid("trailing TAR index data");
    }
    Ok((rows, end))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tar_rejection_frame_only_carries_a_bounded_member_number() {
        let frame = |index: u32| {
            let mut bytes = u64::MAX.to_le_bytes().to_vec();
            bytes.extend_from_slice(&index.to_le_bytes());
            bytes
        };
        assert!(
            matches!(decode(&frame(2), 1024, None), Err(Error::Member { index: 2, .. })),
            "lost the rejected TAR member"
        );
        let mut trailing = frame(2);
        trailing.push(1);
        for bytes in [frame(0), frame(3), frame(u32::MAX), trailing] {
            assert!(
                matches!(decode(&bytes, 1024, None), Err(Error::Invalid(_))),
                "accepted invalid TAR rejection"
            );
        }
    }

    #[test]
    fn rejects_forged_tar_index() -> Result<()> {
        let mut builder = tar::Builder::new(Vec::new());
        let mut header = tar::Header::new_ustar();
        header.set_size(1);
        builder.append_data(&mut header, "abc", &b"x"[..])?;
        let mut source = std::io::Cursor::new(builder.into_inner()?);
        let len = source.get_ref().len() as u64;
        let mut bytes = Vec::new();
        encode(&mut source, len, &mut bytes)?;
        let (rows, end) = decode(&bytes, len, None)?;
        assert_eq!(end, 1024);
        assert_eq!(rows.first().map(|r| r.path.as_slice()), Some(b"abc".as_slice()));
        for cut in 0..bytes.len() {
            assert!(
                decode(bytes.get(..cut).unwrap_or_default(), len, None).is_err(),
                "accepted truncation at {cut}"
            );
        }
        for (start, patch) in [
            (12, &[2][..]),
            (13, &u64::MAX.to_le_bytes()),
            (21, &u64::MAX.to_le_bytes()),
            (45, b"../"),
        ] {
            let mut bad = bytes.clone();
            bad.get_mut(start..start + patch.len())
                .ok_or(Error::Invalid("fixture"))?
                .copy_from_slice(patch);
            assert!(decode(&bad, len, None).is_err(), "accepted corrupt field at {start}");
        }
        bytes.push(0);
        assert!(decode(&bytes, len, None).is_err(), "accepted trailing byte");
        Ok(())
    }
}
