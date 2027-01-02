//! Central-directory IPC. Only bounded names and scalar metadata cross the pipe.
//! The parent owns path validation, time-zone conversion and payload bounds.
use super::{
    Error, Input, MAX_ARCHIVE_CONFIGURED_ENTRIES, MAX_ARCHIVE_INDEX_BYTES, OpContext, Record,
    Result, dos_time, invalid, load_local, sanitize, validated,
};
use std::io::{Read, Write};

const HEADER: u64 = 13;
const ROW: u64 = 53;
const LIMIT: u64 = HEADER + MAX_ARCHIVE_INDEX_BYTES + ROW * MAX_ARCHIVE_CONFIGURED_ENTRIES;

// No free-form error text from an untrusted process. Only absent EOCD may
// trigger the separate salvage path.
const ERRORS: &[&str] = &[
    "invalid ZIP directory",
    "absent EOCD",
    "ZIP index exceeds hard limit of 1000000 entries",
    "ZIP index exceeds configured limit of 100000 entries",
    "unsafe archive entry name",
    "ZIP name exceeds component (255 bytes) or path (4096 bytes) limit",
    "missing, oversized or inconsistent ZIP directory",
    "multi-disk ZIP unsupported",
    "invalid central record length",
    "bad central record",
    "directory entry count mismatch",
    "local header outside data area",
    "truncated extra field",
    "truncated ZIP field",
    "missing ZIP directory",
    "not a ZIP archive",
];

pub(in crate::index) fn load(
    source: &mut dyn Input,
    len: u64,
    ctx: Option<&OpContext>,
) -> Result<(Vec<Record>, u64)> {
    let bytes = crate::archive_worker::index_bytes(source, len, ctx, "zip-index", LIMIT)?;
    decode(&bytes, len, ctx)
}

pub(crate) fn encode(source: &mut dyn Input, out: &mut impl Write) -> Result<()> {
    let mut stamps = Vec::new();
    let (rows, boundary) = match load_local(source, None, Some(&mut stamps)) {
        Ok(result) => result,
        Err(error) => {
            let (index, error) = match error {
                Error::Member { index, source } => (index, *source),
                other => (0, other),
            };
            let Error::Invalid(message) = error else { return Err(error) };
            let code = ERRORS.iter().position(|&s| s == message).unwrap_or(0);
            out.write_all(&[u8::try_from(code + 1)?])?;
            out.write_all(&u32::try_from(index)?.to_le_bytes())?;
            return Ok(());
        },
    };
    out.write_all(&[0])?;
    out.write_all(&boundary.to_le_bytes())?;
    out.write_all(&u32::try_from(rows.len())?.to_le_bytes())?;
    for (r, stamp) in rows.into_iter().zip(stamps) {
        let unicode = r.unicode.as_deref().unwrap_or("").as_bytes();
        out.write_all(&r.offset.to_le_bytes())?;
        out.write_all(&r.compressed.to_le_bytes())?;
        out.write_all(&r.size.to_le_bytes())?;
        out.write_all(&r.crc.ok_or(Error::Invalid("missing ZIP CRC"))?.to_le_bytes())?;
        out.write_all(&r.method.to_le_bytes())?;
        out.write_all(&r.flags.to_le_bytes())?;
        out.write_all(&r.modified.unwrap_or(i64::MIN).to_le_bytes())?;
        out.write_all(&stamp.to_le_bytes())?;
        out.write_all(&r.mode.unwrap_or(u32::MAX).to_le_bytes())?;
        out.write_all(&[u8::from(r.special) | (u8::from(r.opaque_metadata) << 1)])?;
        out.write_all(&u16::try_from(r.raw.len())?.to_le_bytes())?;
        out.write_all(&u16::try_from(unicode.len())?.to_le_bytes())?;
        out.write_all(&r.raw)?;
        out.write_all(unicode)?;
    }
    Ok(())
}

fn take<const N: usize>(data: &mut &[u8]) -> Result<[u8; N]> {
    let mut field = [0; N];
    data.read_exact(&mut field)?;
    Ok(field)
}

fn name<'a>(data: &mut &'a [u8], n: u16) -> Result<&'a [u8]> {
    let (bytes, rest) =
        data.split_at_checked(usize::from(n)).ok_or(Error::Invalid("truncated ZIP name"))?;
    *data = rest;
    Ok(bytes)
}

fn decode(mut data: &[u8], len: u64, ctx: Option<&OpContext>) -> Result<(Vec<Record>, u64)> {
    let [status] = take(&mut data)?;
    if status != 0 {
        let index = u32::from_le_bytes(take(&mut data)?);
        if !data.is_empty() || u64::from(index) > MAX_ARCHIVE_CONFIGURED_ENTRIES {
            return invalid("invalid ZIP error frame");
        }
        let message =
            *ERRORS.get(usize::from(status - 1)).ok_or(Error::Invalid("unknown ZIP error"))?;
        if index == 0 {
            return invalid(message);
        }
        return Err(Error::Member {
            index: usize::try_from(index)?,
            source: Box::new(Error::Invalid(message)),
        });
    }
    let boundary = u64::from_le_bytes(take(&mut data)?);
    let count = u64::from(u32::from_le_bytes(take(&mut data)?));
    if count > MAX_ARCHIVE_CONFIGURED_ENTRIES
        || boundary.checked_add(22 + count * 46).is_none_or(|end| end > len)
        || u64::try_from(data.len())? < count * ROW
        || u64::try_from(data.len())? > count * ROW + MAX_ARCHIVE_INDEX_BYTES
    {
        return invalid("invalid ZIP index bounds");
    }
    let mut rows = Vec::with_capacity(usize::try_from(count)?);
    for _ in 0..count {
        if let Some(ctx) = ctx {
            ctx.check()?;
        }
        let offset = u64::from_le_bytes(take(&mut data)?);
        let compressed = u64::from_le_bytes(take(&mut data)?);
        let size = u64::from_le_bytes(take(&mut data)?);
        let crc = Some(u32::from_le_bytes(take(&mut data)?));
        let method = u16::from_le_bytes(take(&mut data)?);
        let flags = u16::from_le_bytes(take(&mut data)?);
        let modified = i64::from_le_bytes(take(&mut data)?);
        let time = u16::from_le_bytes(take(&mut data)?);
        let date = u16::from_le_bytes(take(&mut data)?);
        let mode = u32::from_le_bytes(take(&mut data)?);
        let [special] = take(&mut data)?;
        let raw_len = u16::from_le_bytes(take(&mut data)?);
        let unicode_len = u16::from_le_bytes(take(&mut data)?);
        if special > 3
            || (mode != u32::MAX && mode > 0o7777)
            || raw_len > 4096
            || unicode_len > 4096
            || offset
                .checked_add(30 + u64::from(raw_len))
                .and_then(|n| n.checked_add(compressed))
                .is_none_or(|end| end > boundary)
        {
            return invalid("invalid ZIP member bounds");
        }
        let raw = name(&mut data, raw_len)?.to_vec();
        let path = sanitize(&raw)?;
        let dir = matches!(raw.last(), Some(b'/' | b'\\'));
        let unicode = if unicode_len == 0 {
            None
        } else {
            let value = name(&mut data, unicode_len)?;
            let depth = |v: &[u8]| v.iter().filter(|&&b| b == b'/').count();
            if sanitize(value)? != value || depth(value) != depth(&path) {
                return invalid("invalid Unicode ZIP name");
            }
            Some(std::str::from_utf8(value)?.to_owned())
        };
        let modified = if modified == i64::MIN {
            dos_time(date, time)
        } else {
            Some(i64::from(i32::try_from(modified)?))
        };
        rows.push(Record {
            path,
            raw,
            unicode,
            dir,
            method,
            flags,
            size,
            compressed,
            offset,
            crc,
            special: special & 1 != 0,
            opaque_metadata: special & 2 != 0,
            modified,
            mode: (mode != u32::MAX).then_some(mode),
        });
    }
    if !data.is_empty() {
        return invalid("trailing ZIP index data");
    }
    validated(rows, boundary, ctx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn rejects_forged_zip_index() -> Result<()> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        writer.start_file("abc", zip::write::SimpleFileOptions::default())?;
        writer.write_all(b"payload")?;
        let mut source = writer.finish()?;
        let len = source.get_ref().len() as u64;
        let mut bytes = Vec::new();
        encode(&mut source, &mut bytes)?;
        assert_eq!(bytes.len() as u64, HEADER + ROW + 3);
        let (rows, boundary) = decode(&bytes, len, None)?;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].path, b"abc");
        assert_eq!(rows[0].size, 7);
        assert!(boundary < len, "directory starts beyond EOF");
        for end in 0..bytes.len() {
            assert!(decode(&bytes[..end], len, None).is_err(), "accepted truncated frame at {end}");
        }
        for at in [1, 9, 13, 21, 61, 62, 64] {
            let mut bad = bytes.clone();
            bad[at] = 255;
            assert!(decode(&bad, len, None).is_err(), "field {at}");
        }
        let mut bad = bytes.clone();
        bad[66..].copy_from_slice(b"../");
        assert!(decode(&bad, len, None).is_err(), "accepted parent escape in raw name");
        bytes.push(0);
        assert!(decode(&bytes, len, None).is_err(), "accepted trailing success data");
        source.get_mut().truncate(usize::try_from(boundary)?);
        bytes.clear();
        encode(&mut source, &mut bytes)?;
        assert!(
            matches!(decode(&bytes, boundary, None), Err(Error::Invalid("absent EOCD"))),
            "missing directory did not signal recovery"
        );
        bytes.push(0);
        assert!(
            matches!(
                decode(&bytes, boundary, None),
                Err(Error::Invalid("invalid ZIP error frame"))
            ),
            "accepted trailing error data"
        );
        Ok(())
    }
}
