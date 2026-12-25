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

pub(super) fn load(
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
