//! Rewrite a validated ZIP index without handing the original central directory
//! to another parser. Retained payloads are copied verbatim, including deflate.
//! Only values approved by the parent are used to construct the new directory.
use super::{
    BTreeSet, Edit, File, OpContext, Read, Result, Seek, Write, index, io, reserve, valid,
};
use index::Record;
use std::io::SeekFrom;

struct Member<'a> {
    name: &'a str,
    record: &'a Record,
    date_time: [u8; 4],
}

impl Member<'_> {
    fn header(&self, out: &mut impl Write, offset: Option<u64>) -> Result<()> {
        let r = self.record;
        let mut extra = Vec::new();
        let size = narrow(r.size, &mut extra);
        let compressed = narrow(r.compressed, &mut extra);
        let position = offset.map(|n| narrow(n, &mut extra));
        if position.is_some() {
            out.write_all(b"PK\x01\x02")?;
            out.write_all(&[45, 3])?;
        } else {
            out.write_all(b"PK\x03\x04")?;
        }
        let version = if extra.is_empty() { 20u16 } else { 45 };
        out.write_all(&version.to_le_bytes())?;
        // Explicit UTF-8. Sizes and CRC are known, no data descriptor.
        let flags = if self.name.is_ascii() { 0u16 } else { 0x800 };
        out.write_all(&flags.to_le_bytes())?;
        out.write_all(&r.method.to_le_bytes())?;
        out.write_all(&self.date_time)?;
        out.write_all(&r.crc.ok_or("missing ZIP CRC")?.to_le_bytes())?;
        out.write_all(&compressed.to_le_bytes())?;
        out.write_all(&size.to_le_bytes())?;
        out.write_all(&u16::try_from(self.name.len())?.to_le_bytes())?;
        let n = if extra.is_empty() { 0 } else { 4 + extra.len() };
        out.write_all(&u16::try_from(n)?.to_le_bytes())?;
        if let Some(position) = position {
            out.write_all(&[0; 6])?;
            let attrs = if r.dir { 0x4000_0010 } else { 0x8000_0000 };
            let mode = r.mode.unwrap_or(if r.dir { 0o755 } else { 0o644 }) & 0o777;
            out.write_all(&(attrs | (mode << 16)).to_le_bytes())?;
            out.write_all(&position.to_le_bytes())?;
        }
        out.write_all(self.name.as_bytes())?;
        if !extra.is_empty() {
            out.write_all(&1u16.to_le_bytes())?;
            out.write_all(&u16::try_from(extra.len())?.to_le_bytes())?;
            out.write_all(&extra)?;
        }
        Ok(())
    }
}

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

// Classic ZIP sentinel fields consume values from extra 0x0001 in the
// order size, compressed size, offset. A local header never has an offset.
fn narrow(value: u64, extra: &mut Vec<u8>) -> u32 {
    if value >= u64::from(u32::MAX) {
        extra.extend_from_slice(&value.to_le_bytes());
        u32::MAX
    } else {
        u32::try_from(value).unwrap_or(u32::MAX)
    }
}

fn finish(out: &mut File, directory: &[u8], count: u64) -> Result<()> {
    let start = out.stream_position()?;
    let size = u64::try_from(directory.len())?;
    if size > crate::MAX_ARCHIVE_INDEX_BYTES || count > crate::MAX_ARCHIVE_CONFIGURED_ENTRIES {
        return Err("edited ZIP exceeds index limits".into());
    }
    out.write_all(directory)?;
    if count >= u64::from(u16::MAX) || start >= u64::from(u32::MAX) {
        let locator = out.stream_position()?;
        out.write_all(b"PK\x06\x06")?;
        out.write_all(&44u64.to_le_bytes())?;
        out.write_all(&[45, 3, 45, 0])?;
        out.write_all(&[0; 8])?;
        for field in [count, count, size, start] {
            out.write_all(&field.to_le_bytes())?;
        }
        out.write_all(b"PK\x06\x07")?;
        out.write_all(&[0; 4])?;
        out.write_all(&locator.to_le_bytes())?;
        out.write_all(&1u32.to_le_bytes())?;
    }
    out.write_all(b"PK\x05\x06")?;
    out.write_all(&[0; 4])?;
    let count = u16::try_from(count).unwrap_or(u16::MAX).to_le_bytes();
    out.write_all(&count)?;
    out.write_all(&count)?;
    out.write_all(&u32::try_from(size)?.to_le_bytes())?;
    out.write_all(&u32::try_from(start).unwrap_or(u32::MAX).to_le_bytes())?;
    out.write_all(&[0; 2])?;
    Ok(())
}

// An edit supplies at most one new payload. Let the same ZipWriter used for
// creation encode it at offset zero, then replace its directory with ours.
fn fresh(out: &mut File, edit: &Edit<'_>, ctx: &OpContext) -> Result<Option<Vec<u8>>> {
    let (name, path, replace) = match edit {
        Edit::Add(path) => (super::add_name(path)?, *path, false),
        Edit::Replace(name, path) => (*name, *path, true),
        _ => return Ok(None),
    };
    valid(name)?;
    let checked = super::Checked(out, ctx);
    let mut writer =
        super::ZipWriter::new(io::BufWriter::with_capacity(crate::DEFAULT_CHUNK, checked));
    super::add_zip(&mut writer, name, path, ctx, replace)?;
    writer.finish()?.flush()?;
    let (items, boundary) = index::load(out, Some(ctx))?;
    let [r] = items.as_slice() else { return Err("invalid generated ZIP entry".into()) };
    let raw = std::str::from_utf8(&r.raw)?;
    if raw.strip_suffix('/').unwrap_or(raw) != name
        || r.offset != 0
        || r.special
        || replace && r.dir
        || crate::local_payload(out, r, boundary)?.checked_add(r.compressed) != Some(boundary)
    {
        return Err("generated ZIP member mismatch".into());
    }
    let mut entry = Vec::new();
    Member {
        name: raw,
        record: r,
        date_time: index::read_at(out, 10, 4)?.try_into().map_err(|_| "invalid ZIP timestamp")?,
    }
    .header(&mut entry, Some(0))?;
    out.set_len(boundary)?;
    out.seek(SeekFrom::Start(boundary))?;
    Ok(Some(entry))
}

pub(super) fn writable_trailer(input: &mut File) -> Result<()> {
    let end = input.metadata()?.len().checked_sub(22).ok_or("short ZIP")?;
    let trailer = index::read_at(input, end, 22)?;
    if !trailer.starts_with(b"PK\x05\x06") || index::word(&trailer, 20)? != 0 {
        return Err("ambiguous or extended ZIP".into());
    }
    Ok(())
}

pub(super) fn writable_member<'a>(
    input: &mut File,
    r: &'a Record,
    boundary: u64,
    original: &mut BTreeSet<String>,
) -> Result<(&'a str, u64)> {
    let name = std::str::from_utf8(&r.raw)?;
    let canonical = name.strip_suffix('/').unwrap_or(name);
    reserve(original, canonical)?;
    if r.opaque_metadata
        || r.special
        || r.flags & 1 != 0
        || !matches!(r.method, 0 | 8)
        || (r.flags & 0x800 == 0 && !name.is_ascii())
        || r.unicode.as_deref().is_some_and(|alias| alias != canonical)
        || (r.method == 0 && r.compressed != r.size)
    {
        return Err("unsupported ZIP member".into());
    }
    let start = crate::local_payload(input, r, boundary)?;
    // The writer reconstructs ZIP64 only. Refuse a local-only extra
    // before publication, even if the central directory omitted it.
    let extra_start = r.offset + 30 + u64::try_from(r.raw.len())?;
    if start != extra_start {
        let extra = index::read_at(input, extra_start, usize::try_from(start - extra_start)?)?;
        if index::word(&extra, 0)? != 1 || usize::from(index::word(&extra, 2)?) + 4 != extra.len() {
            return Err("unsupported local ZIP metadata".into());
        }
    }
    Ok((name, start))
}

pub(super) fn rewrite(
    input: &mut File,
    output: &mut File,
    edit: &Edit<'_>,
    ctx: &OpContext,
) -> Result<()> {
    let (records, boundary) = index::load(input, Some(ctx))?;
    writable_trailer(input)?;
    let mut names = BTreeSet::new();
    let mut original = BTreeSet::new();
    let mut directory = Vec::new();
    let mut generated = fresh(output, edit, ctx)?;
    let mut found = false;
    for r in &records {
        ctx.check()?;
        let (name, start) = writable_member(input, r, boundary, &mut original)?;
        let dest = match edit {
            Edit::Delete(n) if *n == name && !r.dir => {
                found = true;
                continue;
            },
            Edit::Rename(n, to) if *n == name && !r.dir => {
                valid(to)?;
                found = true;
                *to
            },
            Edit::Replace(n, _) if *n == name && !r.dir => {
                reserve(&mut names, name)?;
                directory.extend(generated.take().ok_or("missing replacement")?);
                found = true;
                continue;
            },
            _ => name,
        };
        reserve(&mut names, dest.strip_suffix('/').unwrap_or(dest))?;
        let member = Member {
            name: dest,
            record: r,
            date_time: index::read_at(
                input,
                r.offset.checked_add(10).ok_or("ZIP range overflow")?,
                4,
            )?
            .try_into()
            .map_err(|_| "invalid ZIP timestamp")?,
        };
        member.header(&mut directory, Some(output.stream_position()?))?;
        let mut local = Vec::new();
        member.header(&mut local, None)?;
        output.write_all(&local)?;
        input.seek(SeekFrom::Start(start))?;
        transfer(input, output, r.compressed, ctx)?;
    }
    if let Edit::Add(path) = edit {
        reserve(&mut names, super::add_name(path)?)?;
        directory.extend(generated.ok_or("missing addition")?);
    } else if !found {
        return Err("regular member not found".into());
    }
    finish(output, &directory, u64::try_from(names.len())?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::apply;
    use hics_fm_core::DirGeneration;

    #[test]
    fn rewrite_preserves_payload_and_rejects_mismatched_names() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("input");
        let archive = dir.path().join("test.zip");
        let ctx = OpContext::new(DirGeneration(1));
        std::fs::write(&source, b"example payload")?;
        apply(&archive, Edit::Create(std::slice::from_ref(&source)), &ctx)?;
        let payload = || -> Result<Vec<u8>> {
            let mut file = File::open(&archive)?;
            let (records, boundary) = index::load(&mut file, Some(&ctx))?;
            let [record] = records.as_slice() else { return Err("wrong entry count".into()) };
            let start = crate::local_payload(&mut file, record, boundary)?;
            index::read_at(&mut file, start, usize::try_from(record.compressed)?)
        };
        let original = payload()?;
        apply(&archive, Edit::Rename("input", "новое имя"), &ctx)?;
        assert_eq!(payload()?, original, "renaming recompressed the retained member");
        let mut file = File::options().write(true).open(&archive)?;
        file.seek(SeekFrom::Start(30))?;
        file.write_all(b"X")?;
        drop(file);
        let damaged = std::fs::read(&archive)?;
        assert!(
            apply(&archive, Edit::Delete("новое имя"), &ctx).is_err(),
            "removed a member with a conflicting local name"
        );
        assert_eq!(std::fs::read(&archive)?, damaged, "an invalid local header was published");
        let absence = std::fs::symlink_metadata(dir.path().join("test.zip.part"));
        assert!(
            matches!(absence, Err(e) if e.kind()==io::ErrorKind::NotFound),
            "left an unpublished ZIP"
        );
        Ok(())
    }

    #[test]
    fn zip64_fields_and_end_record() -> Result<()> {
        let record = Record {
            path: b"entry".to_vec(),
            raw: b"entry".to_vec(),
            dir: false,
            unicode: None,
            method: 8,
            flags: 0,
            size: 1 << 34,
            compressed: 101,
            offset: 0,
            crc: Some(42),
            special: false,
            opaque_metadata: false,
            modified: None,
            mode: Some(0o644),
        };
        let mut header = Vec::new();
        Member { name: "entry", record: &record, date_time: [0, 0, 33, 0] }
            .header(&mut header, Some(1 << 35))?;
        let (parsed, consumed) = index::parse(&header)?;
        assert_eq!(consumed, header.len());
        assert_eq!((parsed.size, parsed.compressed, parsed.offset), (1 << 34, 101, 1 << 35));
        let mut file = tempfile::tempfile()?;
        finish(&mut file, &[], 65536)?;
        file.rewind()?;
        let mut end = Vec::new();
        file.read_to_end(&mut end)?;
        assert_eq!(end.len(), 98);
        assert_eq!(&end[..4], b"PK\x06\x06");
        assert_eq!(&end[32..40], &65536u64.to_le_bytes());
        assert_eq!(&end[56..60], b"PK\x06\x07");
        assert_eq!(&end[76..80], b"PK\x05\x06");
        assert_eq!(&end[84..88], &[255; 4]);
        Ok(())
    }
}
