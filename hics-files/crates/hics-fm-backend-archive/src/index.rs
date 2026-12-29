//! Bounded central-directory parsing, including sentinel-selected ZIP64 fields.
pub(super) mod wire;

use super::{
    Error, MAX_ARCHIVE_CONFIGURED_ENTRIES, MAX_ARCHIVE_ENTRIES, MAX_ARCHIVE_INDEX_BYTES, Result,
    address::sanitize, invalid,
};
use hics_fm_vfs::OpContext;
use std::io::{Read, Seek, SeekFrom};

pub(super) trait Input: Read + Seek + Send + Sync {
    fn backing_file(&self) -> Option<&std::fs::File>;
}

struct Directory {
    count: u64,
    offset: u64,
    size: u64,
    end: u64,
}

#[derive(Clone)]
pub(super) struct Record {
    pub path: Vec<u8>,
    pub raw: Vec<u8>,
    pub unicode: Option<String>,
    pub dir: bool,
    pub method: u16,
    pub flags: u16,
    pub size: u64,
    pub compressed: u64,
    pub offset: u64,
    /// TAR headers are checksummed, but TAR has no member CRC.
    pub crc: Option<u32>,
    pub special: bool,
    pub opaque_metadata: bool,
    pub modified: Option<i64>,
    pub mode: Option<u32>,
}
impl Input for std::fs::File {
    fn backing_file(&self) -> Option<&std::fs::File> {
        Some(self)
    }
}
impl<T: AsRef<[u8]> + Send + Sync> Input for std::io::Cursor<T> {
    fn backing_file(&self) -> Option<&std::fs::File> {
        None
    }
}

pub(super) fn read_at(source: &mut dyn Input, offset: u64, len: usize) -> Result<Vec<u8>> {
    source.seek(SeekFrom::Start(offset))?;
    let mut bytes = vec![0; len];
    source.read_exact(&mut bytes)?;
    Ok(bytes)
}
fn number<const N: usize>(data: &[u8], offset: usize) -> Result<[u8; N]> {
    data.get(offset..offset + N)
        .and_then(|b| b.try_into().ok())
        .ok_or(Error::Invalid("truncated ZIP field"))
}
pub(super) fn word(b: &[u8], i: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(number(b, i)?))
}
fn dword(b: &[u8], i: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(number(b, i)?))
}
fn wide(b: &[u8], i: usize) -> Result<u64> {
    Ok(u64::from_le_bytes(number(b, i)?))
}
fn locate(source: &mut dyn Input, ctx: Option<&OpContext>) -> Result<Directory> {
    if let Some(ctx) = ctx {
        ctx.check()?;
    }
    let len = source.seek(SeekFrom::End(0))?;
    if len < 22 {
        return invalid("missing ZIP directory");
    }
    let magic = read_at(source, 0, 4)?;
    if !matches!(magic.as_slice(), b"PK\x03\x04" | b"PK\x05\x06" | b"PK\x06\x06") {
        return invalid("not a ZIP archive");
    }
    let start = len.saturating_sub(65557);
    let tail = read_at(source, start, usize::try_from(len - start)?)?;
    let mut excessive = None;
    let mut found = false;
    for pos in (0..=tail.len() - 22).rev() {
        if let Some(ctx) = ctx {
            ctx.check()?;
        }
        let record = tail.get(pos..).ok_or(Error::Invalid("invalid archive range"))?;
        if !record.starts_with(b"PK\x05\x06") {
            continue;
        }
        if 22 + usize::from(word(record, 20)?) != record.len() {
            // A central directory ending exactly here anchors a damaged EOCD.
            // Ignore coincidental signatures within payloads or comments.
            let expected = u64::from(dword(record, 16)?) + u64::from(dword(record, 12)?);
            found |= expected == start + u64::try_from(pos)?;
            continue;
        }
        found = true;
        if word(record, 4)? != 0 || word(record, 6)? != 0 || word(record, 8)? != word(record, 10)? {
            continue;
        }
        let count = word(record, 10)?;
        let size = dword(record, 12)?;
        let offset = dword(record, 16)?;
        let end = start + u64::try_from(pos)?;
        // Exactly 65,535 records can still be a classic ZIP without a locator.
        let classic_end = u64::from(offset) + u64::from(size);
        let directory = if (count == u16::MAX && classic_end != end)
            || size == u32::MAX
            || offset == u32::MAX
        {
            if end < 20 {
                continue;
            }
            let locator = read_at(source, end - 20, 20)?;
            if !locator.starts_with(b"PK\x06\x07")
                || dword(&locator, 4)? != 0
                || dword(&locator, 16)? != 1
            {
                continue;
            }
            let at = wide(&locator, 8)?;
            if at.checked_add(56).is_none_or(|v| v > end - 20) {
                continue;
            }
            let z = read_at(source, at, 56)?;
            if !z.starts_with(b"PK\x06\x06")
                || wide(&z, 4)?.checked_add(at + 12) != Some(end - 20)
                || wide(&z, 24)? != wide(&z, 32)?
                || wide(&z, 16)? != 0
            {
                continue;
            }
            Directory { count: wide(&z, 32)?, size: wide(&z, 40)?, offset: wide(&z, 48)?, end: at }
        } else {
            Directory { count: count.into(), size: size.into(), offset: offset.into(), end }
        };
        if directory.offset.checked_add(directory.size) == Some(directory.end)
            && directory.count <= directory.size / 46
        {
            if directory.count > MAX_ARCHIVE_ENTRIES {
                excessive = Some("ZIP index exceeds hard limit of 1000000 entries");
            } else if directory.count > MAX_ARCHIVE_CONFIGURED_ENTRIES {
                excessive = Some("ZIP index exceeds configured limit of 100000 entries");
            } else if directory.size <= MAX_ARCHIVE_INDEX_BYTES {
                return Ok(directory);
            }
        }
    }
    if !found && magic == b"PK\x03\x04" {
        return invalid("absent EOCD");
    }
    invalid(excessive.unwrap_or("missing, oversized or inconsistent ZIP directory"))
}
// ZIP DOS dates are local wall time. A DST fold or gap is not a unique instant.
fn dos_time(date: u16, time: u16) -> Option<i64> {
    thread_local! {
        static ZONE: std::cell::RefCell<Option<(std::time::Instant, jiff::tz::TimeZone)>> =
            const { std::cell::RefCell::new(None) };
    }
    ZONE.with_borrow_mut(|cache| {
        let zone = local_zone(cache, std::time::Instant::now(), || std::env::var_os("TZ"));
        dos_time_in(date, time, zone)
    })
}

// Keep the previous one-second refresh interval without doing filesystem I/O
// per ZIP member. Supplying TZ explicitly bypasses Jiff's five-minute cache.
fn local_zone(
    cache: &mut Option<(std::time::Instant, jiff::tz::TimeZone)>,
    now: std::time::Instant,
    read_tz: impl FnOnce() -> Option<std::ffi::OsString>,
) -> &jiff::tz::TimeZone {
    use jiff::tz::TimeZone;
    if cache.as_ref().is_some_and(|(at, _)| now.duration_since(*at).as_secs() >= 1) {
        *cache = None;
    }
    &cache
        .get_or_insert_with(|| {
            let tz = read_tz();
            let zone = TimeZone::try_system_with_tz_env(
                tz.as_deref().map(std::ffi::OsStr::as_encoded_bytes),
            )
            .or_else(|_| TimeZone::try_system_with_tz_env(None))
            .unwrap_or(TimeZone::UTC);
            (now, zone)
        })
        .1
}

fn dos_time_in(date: u16, time: u16, zone: &jiff::tz::TimeZone) -> Option<i64> {
    let wall = jiff::civil::DateTime::new(
        1980 + i16::try_from(date >> 9).ok()?,
        i8::try_from((date >> 5) & 15).ok()?,
        i8::try_from(date & 31).ok()?,
        i8::try_from(time >> 11).ok()?,
        i8::try_from((time >> 5) & 63).ok()?,
        i8::try_from((time & 31) * 2).ok()?,
        0,
    )
    .ok()?;
    Some(zone.to_ambiguous_timestamp(wall).unambiguous().ok()?.as_second())
}

fn extend(n: u32, extra: &mut &[u8]) -> Result<u64> {
    if n != u32::MAX {
        return Ok(n.into());
    }
    let value = wide(extra, 0)?;
    *extra = extra.get(8..).ok_or(Error::Invalid("invalid archive range"))?;
    Ok(value)
}
pub(super) fn parse(bytes: &[u8]) -> Result<(Record, usize)> {
    parse_record(bytes, true)
}

fn parse_record(bytes: &[u8], local_time: bool) -> Result<(Record, usize)> {
    if !bytes.starts_with(b"PK\x01\x02") {
        return invalid("bad central record");
    }
    let name_end = 46 + usize::from(word(bytes, 28)?);
    let end = name_end + usize::from(word(bytes, 30)?);
    let next = end + usize::from(word(bytes, 32)?);
    if next > bytes.len() || name_end > 46 + 4096 {
        return invalid("invalid central record length");
    }
    let raw = bytes.get(46..name_end).ok_or(Error::Invalid("invalid archive range"))?;
    let path = sanitize(raw)?;
    let dir = matches!(raw.last(), Some(b'/' | b'\\'));
    let mut extra = bytes.get(name_end..end).ok_or(Error::Invalid("invalid archive range"))?;
    let mut opaque_metadata = next != end;
    let mut zip64 = &[] as &[u8];
    let mut unicode = None;
    let mut modified = None;
    while !extra.is_empty() {
        let tag = word(extra, 0)?;
        let n = usize::from(word(extra, 2)?);
        let value = extra.get(4..4 + n).ok_or(Error::Invalid("truncated extra field"))?;
        opaque_metadata |= tag != 1;
        match tag {
            0x9901 if word(bytes, 10)? != 99 => return invalid("unexpected AES field"),
            1 => zip64 = value,
            0x5455 if value.first().is_some_and(|flags| flags & 1 != 0) => {
                let stamp = i32::from_le_bytes(dword(value, 1)?.to_le_bytes());
                modified = Some(i64::from(stamp));
            },
            0x7075
                if value.len() > 5
                    && value.first() == Some(&1)
                    && dword(value, 1)? == crc32fast::hash(raw) =>
            {
                if let Ok(name) = std::str::from_utf8(
                    value.get(5..).ok_or(Error::Invalid("invalid archive range"))?,
                ) {
                    let clean = sanitize(name.as_bytes())?;
                    if clean.split(|&b| b == b'/').count() == path.split(|&b| b == b'/').count() {
                        unicode = Some(name.trim_end_matches(['/', '\\']).replace('\\', "/"));
                    }
                }
            },
            _ => {},
        }
        extra = extra.get(4 + n..).ok_or(Error::Invalid("invalid archive range"))?;
    }
    if local_time && modified.is_none() {
        modified = dos_time(word(bytes, 14)?, word(bytes, 12)?);
    }
    let size = extend(dword(bytes, 24)?, &mut zip64)?;
    let compressed = extend(dword(bytes, 20)?, &mut zip64)?;
    let offset = extend(dword(bytes, 42)?, &mut zip64)?;
    let disk = word(bytes, 34)?;
    if (disk != 0 && disk != u16::MAX) || (disk == u16::MAX && dword(zip64, 0)? != 0) {
        return invalid("multi-disk ZIP unsupported");
    }
    let kind = dword(bytes, 38)? >> 28;
    let special = !matches!(kind, 0 | 4 | 8);
    Ok((
        Record {
            path,
            raw: raw.to_vec(),
            unicode,
            dir,
            method: word(bytes, 10)?,
            flags: word(bytes, 8)?,
            crc: Some(dword(bytes, 16)?),
            compressed,
            size,
            offset,
            special,
            opaque_metadata,
            modified,
            mode: (word(bytes, 4)? >> 8 == 3).then_some((dword(bytes, 38)? >> 16) & 0o7777),
        },
        next,
    ))
}
pub(super) fn load(source: &mut dyn Input, ctx: Option<&OpContext>) -> Result<(Vec<Record>, u64)> {
    if let Some(ctx) = ctx {
        ctx.check()?;
    }
    let len = source.seek(SeekFrom::End(0))?;
    if len >= 512 {
        let header = read_at(source, 0, 512)?;
        if ![b"PK\x03\x04", b"PK\x05\x06", b"PK\x06\x06"]
            .iter()
            .any(|magic| header.starts_with(*magic))
            && (header.get(257..262) == Some(b"ustar") || header.iter().all(|b| *b == 0))
        {
            let (records, _) = super::tar_index::load(source, len, ctx)?;
            return validated(records, len, ctx);
        }
    }
    if super::archive_worker::registered() {
        return wire::load(source, len, ctx);
    }
    let (records, boundary) = load_local(source, ctx, None)?;
    validated(records, boundary, ctx)
}

pub(super) fn load_local(
    source: &mut dyn Input,
    ctx: Option<&OpContext>,
    mut dos_stamps: Option<&mut Vec<u32>>,
) -> Result<(Vec<Record>, u64)> {
    let directory = locate(source, ctx)?;
    let data = read_at(source, directory.offset, usize::try_from(directory.size)?)?;
    let mut remaining = data.as_slice();
    let mut records = Vec::new();
    for i in 0..directory.count {
        if let Some(ctx) = ctx {
            ctx.check()?;
        }
        let index = usize::try_from(i + 1)?;
        let (entry, n) = parse_record(remaining, dos_stamps.is_none())
            .map_err(|source| Error::Member { index, source: Box::new(source) })?;
        if entry.offset >= directory.offset {
            return invalid("local header outside data area");
        }
        if let Some(stamps) = dos_stamps.as_mut() {
            stamps.push(dword(remaining, 12)?);
        }
        records.push(entry);
        remaining = remaining.get(n..).ok_or(Error::Invalid("invalid archive range"))?;
    }
    if !remaining.is_empty() {
        return invalid("directory entry count mismatch");
    }
    Ok((records, directory.offset))
}

pub(super) fn validated(
    records: Vec<Record>,
    boundary: u64,
    ctx: Option<&OpContext>,
) -> Result<(Vec<Record>, u64)> {
    // Aliases such as DOS and POSIX spellings must never select different payloads.
    let mut paths = std::collections::BTreeMap::new();
    for record in &records {
        if let Some(ctx) = ctx {
            ctx.check()?;
        }
        if paths
            .insert(record.path.as_slice(), record.raw.as_slice())
            .is_some_and(|prior| prior != record.raw.as_slice())
        {
            return invalid("duplicate normalized ZIP path");
        }
    }
    for record in &records {
        if let Some(ctx) = ctx {
            ctx.check()?;
        }
        if !record.dir {
            let mut prefix = record.path.clone();
            prefix.push(b'/');
            if paths
                .range::<[u8], _>((
                    std::ops::Bound::Included(prefix.as_slice()),
                    std::ops::Bound::Unbounded,
                ))
                .next()
                .is_some_and(|(key, _)| key.starts_with(&prefix))
            {
                return invalid("file shadows archive directory");
            }
        }
    }
    Ok((records, boundary))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zip_zone_refresh_uses_the_current_environment_after_one_second() {
        let mut cache = None;
        let start = std::time::Instant::now();
        for (ms, tz, seconds) in [
            (0, "UTC", 315_532_800),
            (999, "Asia/Tokyo", 315_532_800),
            (1000, "Asia/Tokyo", 315_500_400),
        ] {
            let at = start + std::time::Duration::from_millis(ms);
            let zone = local_zone(&mut cache, at, || Some(tz.into()));
            assert_eq!(dos_time_in(33, 0, zone), Some(seconds));
        }
    }

    #[test]
    fn zip_wall_time_rejects_gaps_folds_and_invalid_fields() -> std::result::Result<(), jiff::Error>
    {
        let east = jiff::tz::TimeZone::posix("EST5EDT,M3.2.0,M11.1.0")?;
        let utc = jiff::tz::TimeZone::UTC;
        let march = (44 << 9) | (3 << 5) | 10;
        let november = (44 << 9) | (11 << 5) | 3;
        let half = 30 << 5;
        assert_eq!(dos_time_in(march, (2 << 11) | half, &east), None);
        assert_eq!(dos_time_in(november, (1 << 11) | half, &east), None);
        assert_eq!(dos_time_in(march, (1 << 11) | half, &east), Some(1_710_052_200));
        assert_eq!(dos_time_in(march, (3 << 11) | half, &east), Some(1_710_055_800));
        assert_eq!(dos_time_in(33, 1, &utc), Some(315_532_802));
        assert_eq!(dos_time_in(0, 0, &utc), None);
        assert_eq!(dos_time_in(33, 30, &utc), None);
        assert_eq!(dos_time_in(33, 24 << 11, &utc), None);
        Ok(())
    }

    #[test]
    fn only_overflowed_fields_consume_zip64_values() -> Result<()> {
        for mask in 1..8 {
            let mut extra = Vec::new();
            let mut header = vec![0; 46];
            header[..4].copy_from_slice(b"PK\x01\x02");
            header[28] = 1;
            let mut expected = Vec::new();
            for (i, position) in [24, 20, 42].into_iter().enumerate() {
                let small = u32::try_from(i + 1)?;
                let wide = (1u64 << 33) + u64::from(small);
                let field = if mask & (1 << i) != 0 {
                    extra.extend_from_slice(&wide.to_le_bytes());
                    expected.push(wide);
                    u32::MAX
                } else {
                    expected.push(u64::from(small));
                    small
                };
                header[position..position + 4].copy_from_slice(&field.to_le_bytes());
            }
            header[30] = u8::try_from(4 + extra.len())?;
            header.extend_from_slice(&[b'x', 1, 0, u8::try_from(extra.len())?, 0]);
            header.extend_from_slice(&extra);
            for end in 0..header.len() {
                assert!(
                    parse(&header[..end]).is_err(),
                    "accepted truncated ZIP64 entry at {end}, mask {mask}"
                );
            }
            let (record, _) = parse(&header)?;
            assert_eq!(
                [record.size, record.compressed, record.offset],
                expected.as_slice(),
                "sentinel mask {mask}"
            );
        }
        Ok(())
    }
}
