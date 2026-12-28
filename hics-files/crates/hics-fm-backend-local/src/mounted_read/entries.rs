//! Resolve a bounded batch relative to the already opened directory. No
//! child names in argv, no per-entry process and no fallback to host stat.
use super::{CHILDREN, launch, open, receive_descriptor, send_descriptor, stat_wire};
use crate::{DirEntry, EntryKind, EntryName, ListOptions, OpContext, Uri, VfsError, listing, sys};
use hics_fm_vfs::{Follow, StatSync};
use std::{
    fs::File,
    io::{self, Write},
    os::{
        fd::{AsRawFd, OwnedFd},
        unix::net::UnixDatagram,
    },
    process::Stdio,
    sync::Arc,
};

pub(super) const FLAG: &str = "--hics-mounted-entries";
const WIDTH: usize = sys::stat_batch::WIDTH;
const LIMIT: usize = 65536;
pub(super) const MAX_REPLY: usize = LIMIT + WIDTH * (stat_wire::MAX_BYTES + 7);
const STAT: u8 = 1;
const LINK: u8 = 2;

pub(crate) fn width(entries: &[DirEntry]) -> usize {
    let mut total = 0;
    entries
        .iter()
        .take(WIDTH)
        .take_while(|entry| {
            total += 3 + entry.name.as_bytes().len();
            total <= LIMIT
        })
        .count()
        .max(1)
}

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

fn take<'a>(input: &mut &'a [u8], n: usize) -> io::Result<&'a [u8]> {
    let (value, rest) = input.split_at_checked(n).ok_or_else(invalid)?;
    *input = rest;
    Ok(value)
}

fn number(input: &mut &[u8]) -> io::Result<usize> {
    Ok(usize::from(u16::from_le_bytes(take(input, 2)?.try_into().map_err(|_| invalid())?)))
}

fn size(n: usize) -> io::Result<[u8; 2]> {
    Ok(u16::try_from(n).map_err(|_| invalid())?.to_le_bytes())
}

fn row<'a>(packet: &mut &'a [u8]) -> io::Result<(u8, &'a [u8])> {
    let flags = take(packet, 1)?[0];
    if !(1..=3).contains(&flags) {
        return Err(invalid());
    }
    let len = number(packet)?;
    let name = take(packet, len)?;
    EntryName::validate(name).map_err(|_| invalid())?;
    Ok((flags, name))
}

fn answer(dir: &File, mut packet: &[u8], mode: u64) -> io::Result<Vec<u8>> {
    if mode > 7 || packet.is_empty() || packet.len() > LIMIT {
        return Err(invalid());
    }
    let sync = if mode & 1 == 0 { StatSync::Cached } else { StatSync::Refresh };
    let mut rows = Vec::new();
    while !packet.is_empty() {
        if rows.len() == WIDTH {
            return Err(invalid());
        }
        rows.push(row(&mut packet)?);
    }
    let mut out = Vec::new();
    for (flags, name) in rows {
        let mut link = flags & LINK != 0;
        let mut errno = 0;
        let mut bytes = Vec::new();
        if flags & STAT != 0 {
            let result = if mode & 2 != 0 {
                sys::stat_at(dir.as_raw_fd(), name, Follow::NoFollow, sync)
            } else {
                sys::stat_listing_at(dir.as_raw_fd(), name, sync)
            };
            match result {
                Ok(meta) => {
                    if meta.kind != EntryKind::Unknown {
                        link = meta.kind == EntryKind::Symlink;
                    }
                    bytes = stat_wire::encode(&meta)?;
                },
                Err(error) => errno = error.raw_os_error().unwrap_or(libc::EIO),
            }
        }
        let broken = link && errno != libc::ENOENT && listing::broken(dir, name, mode & 4 != 0);
        out.push(flags);
        out.extend(size(name.len())?);
        out.extend(name);
        out.extend(errno.to_le_bytes());
        out.push(u8::from(broken));
        out.extend(size(bytes.len())?);
        out.extend(bytes);
    }
    Ok(out)
}

pub(super) fn serve(input: &io::Stdin, output: &mut impl Write, mode: u64) -> io::Result<()> {
    let mut packet = vec![0; LIMIT];
    open::receive_packet(input, &mut packet)?;
    let directory = File::from(receive_descriptor(input)?);
    if !directory.metadata()?.is_dir() {
        return Err(invalid());
    }
    let bytes = answer(&directory, &packet, mode)?;
    output.write_all(&0_i32.to_le_bytes())?;
    output.write_all(&bytes)?;
    output.flush()
}

fn flags(entry: &DirEntry, options: &ListOptions) -> u8 {
    (u8::from(options.stat_all || entry.kind == EntryKind::Unknown) * STAT)
        | (u8::from(entry.kind == EntryKind::Symlink) * LINK)
}

async fn fetch(dir: Arc<File>, packet: Vec<u8>, mode: u64) -> io::Result<Vec<u8>> {
    let permit = CHILDREN.acquire().await.map_err(|_| io::ErrorKind::Interrupted)?;
    launch(permit, FLAG, mode, MAX_REPLY, move || {
        let (writer, reader) = UnixDatagram::pair()?;
        writer.set_nonblocking(true)?;
        if writer.send(&packet)? != packet.len() {
            return Err(io::ErrorKind::WriteZero.into());
        }
        send_descriptor(&writer, &dir)?;
        Ok(Stdio::from(OwnedFd::from(reader)))
    })
    .await
}

fn decode(
    mut data: &[u8],
    entries: &mut [DirEntry],
    uri: &Uri,
    options: &ListOptions,
    maintenance: bool,
) -> Result<[bool; WIDTH], VfsError> {
    let bad = || VfsError::from_io(invalid(), uri);
    let mut keep = [true; WIDTH];
    for (entry, visible) in entries.iter_mut().zip(&mut keep) {
        let expected = flags(entry, options);
        if expected == 0 {
            continue;
        }
        let (tag, name) = row(&mut data).map_err(|_| bad())?;
        if tag != expected || name != entry.name.as_bytes() {
            return Err(bad());
        }
        let errno = i32::from_le_bytes(
            take(&mut data, 4).map_err(|_| bad())?.try_into().map_err(|_| bad())?,
        );
        let broken = take(&mut data, 1).map_err(|_| bad())?[0];
        let len = number(&mut data).map_err(|_| bad())?;
        let bytes = take(&mut data, len).map_err(|_| bad())?;
        if errno < 0
            || broken > 1
            || (tag & STAT == 0 && (errno != 0 || len != 0))
            || (errno != 0 && len != 0)
        {
            return Err(bad());
        }
        if tag & STAT != 0 {
            let reply = if errno == 0 {
                Ok(stat_wire::decode(bytes).map_err(|_| bad())?)
            } else {
                Err(io::Error::from_raw_os_error(errno))
            };
            *visible = listing::apply(entry, reply, uri, options, maintenance)?;
        }
        if broken != 0 && entry.kind != EntryKind::Symlink {
            return Err(bad());
        }
        entry.broken_link = broken != 0;
    }
    if !data.is_empty() {
        return Err(bad());
    }
    Ok(keep)
}

pub(crate) fn observe(
    directory: &Arc<File>,
    entries: &mut [DirEntry],
    uri: &Uri,
    options: &ListOptions,
    anchored: bool,
    maintenance: bool,
    context: &OpContext,
) -> Result<[bool; WIDTH], VfsError> {
    let mut packet = Vec::new();
    for entry in entries.iter() {
        let tag = flags(entry, options);
        if tag == 0 {
            continue;
        }
        let name = entry.name.as_bytes();
        packet.push(tag);
        packet.extend(size(name.len()).map_err(|e| VfsError::from_io(e, uri))?);
        packet.extend(name);
    }
    if packet.is_empty() {
        return Ok([true; WIDTH]);
    }
    if packet.len() > LIMIT || entries.len() > WIDTH {
        return Err(VfsError::from_io(invalid(), uri));
    }
    let mode = match options.stat_sync {
        StatSync::Cached => 0,
        StatSync::Refresh => 1,
        _ => return Err(VfsError::Unsupported { op: "stat", scheme: "file" }),
    } | (u64::from(options.persistent_identity) << 1)
        | (u64::from(anchored) << 2);
    let runtime = tokio::runtime::Handle::try_current()
        .map_err(|e| VfsError::worker_failure("mounted.entries", e))?;
    let cx = crate::handle::bounded(context.child());
    let deadline =
        cx.deadline.ok_or_else(|| VfsError::InvalidInput("missing batch deadline".into()))?;
    let data = runtime.block_on(async {
        tokio::select! {
            biased;
            ()=cx.cancellation.cancelled()=>Err(VfsError::Cancelled),
            ()=tokio::time::sleep_until(deadline.into())=>Err(VfsError::Timeout),
            result=fetch(directory.clone(),packet,mode)=>result.map_err(|e|VfsError::from_io(e,uri))
        }
    })?;
    cx.check()?;
    decode(&data, entries, uri, options, maintenance)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_core::EntryId;
    use std::os::unix::{ffi::OsStrExt, fs::symlink};

    fn entry(name: &[u8]) -> Result<DirEntry, Box<dyn std::error::Error>> {
        Ok(DirEntry::new(EntryId(1), EntryName::new(name.to_vec())?, EntryKind::Unknown))
    }

    #[test]
    fn mixed_batch_keeps_raw_names_missing_slots_and_links()
    -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let uri = Uri::from_absolute_bytes(root.as_os_str().as_bytes())?;
        let dir = File::open(root)?;
        std::fs::write(root.join(std::ffi::OsStr::from_bytes(b"\xff")), b"content")?;
        symlink("absent", root.join("x"))?;
        let mut rows = [entry(b"x")?, entry(b"y")?, entry(b"\xff")?];
        let options = ListOptions::default();
        let packet = b"\x01\x01\0x\x01\x01\0y\x01\x01\0\xff";
        let result = answer(&dir, packet, 3)?;
        let keep = decode(&result, &mut rows, &uri, &options, false)?;
        assert_eq!(&keep[..3], &[true, false, true], "ENOENT must only drop the missing row");
        assert!(rows[0].broken_link, "unknown dirent should resolve to a broken symlink");
        assert_eq!(rows[2].size, Some(7), "missing middle record must not shift metadata");
        assert!(rows[2].local_identity.is_some(), "persistent mode must retain identity");
        Ok(())
    }

    #[test]
    fn rejects_truncated_reordered_or_trailing_rows() -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let dir = File::open(tmp.path())?;
        let options = ListOptions::default();
        let uri = Uri::parse("file:///batch")?;
        let packet = b"\x01\x01\0a\x01\x01\0b";
        let mut result = answer(&dir, packet, 0)?;
        let check = |bytes: &[u8]| -> Result<bool, Box<dyn std::error::Error>> {
            let mut rows = [entry(b"a")?, entry(b"b")?];
            Ok(decode(bytes, &mut rows, &uri, &options, false).is_ok())
        };
        assert!(check(&result)?, "control batch must decode");
        for end in 0..result.len() {
            assert!(!check(&result[..end])?, "truncated reply accepted at {end}");
        }
        result[3] = b'b';
        assert!(!check(&result)?, "wrong name must be rejected");
        result[3] = b'a';
        result.push(0);
        assert!(!check(&result)?, "trailing byte must be rejected");
        for invalid in
            [b"\x01\x02\0..".as_slice(), b"\x01\x03\0a/b", b"\x01\x03\0a\0b", b"\x04\x01\0x"]
        {
            assert!(answer(&dir, invalid, 0).is_err(), "unexpected component or flag accepted");
        }
        assert!(answer(&dir, &packet.repeat(WIDTH), 0).is_err(), "oversized batch accepted");
        Ok(())
    }
}
