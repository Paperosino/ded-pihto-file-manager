//! Two pinned parents, three optional identity guards, one no-replace syscall.
use super::{mkdir, open, stat_wire};
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{LocalIdentity, OpContext, RenameFlags, VfsError};
use std::io::{self, Write};

pub(super) const FLAG: &str = "--hics-mounted-rename";
const TOKEN: &[u8] = b"move";

fn parent(uri: &Uri) -> Result<Uri, VfsError> {
    Uri::from_absolute_bytes(crate::namespace::split_entry(uri)?.0)
        .map_err(|e| VfsError::InvalidInput(e.to_string()))
}

pub(crate) async fn request(
    from: Uri,
    to: Uri,
    flags: RenameFlags,
    cx: OpContext,
) -> Result<(), VfsError> {
    let expected = match flags {
        RenameFlags::NoReplace => None,
        RenameFlags::NoReplaceChecked { expected_source } => Some(expected_source),
        _ => return Err(VfsError::Unsupported { op: "rename policy", scheme: "file" }),
    };
    if let Some((path, _)) = &cx.rename_source_guard {
        if path != &parent(&from)? {
            return Err(VfsError::SourceChanged { uri: from });
        }
    }
    if let Some((path, _)) = &cx.destination_guard {
        if path != &parent(&to)? {
            return Err(VfsError::DestinationChanged { uri: to });
        }
    }
    if to.local_bytes().len() >= 4096 {
        return Err(VfsError::from_io(io::Error::from_raw_os_error(libc::ENAMETOOLONG), &to));
    }
    let mut packets = vec![to.local_bytes().to_vec()];
    for id in [
        expected,
        cx.rename_source_guard.as_ref().map(|g| g.1),
        cx.destination_guard.as_ref().map(|g| g.1),
    ] {
        packets.push(stat_wire::put_identity(id).map_err(|e| VfsError::from_io(e, &from))?);
    }
    let (data, sent) = mkdir::exchange(&from, 0, FLAG, TOKEN, &packets, cx).await?;
    decode(&data, sent, from, to)
}

fn decode(data: &[u8], sent: bool, from: Uri, to: Uri) -> Result<(), VfsError> {
    Err(match data {
        [0] if sent => return Ok(()),
        [1] => VfsError::SourceChanged { uri: from },
        [2] if !sent => VfsError::DestinationChanged { uri: to },
        [3] if !sent => VfsError::DestinationInsideSource { uri: to },
        [4] if !sent => VfsError::Immutable { uri: from },
        [5] if !sent => VfsError::AppendOnly { uri: from },
        [6] => VfsError::Unsupported { op: "atomic rename without replacement", scheme: "file" },
        [7, bytes @ ..] if !sent => VfsError::InvalidInput(
            std::str::from_utf8(bytes).map_err(|_| mkdir::uncertain(&to))?.into(),
        ),
        [8, side @ 0..=1, bytes @ ..] => {
            let max = u64::from_le_bytes(bytes.try_into().map_err(|_| mkdir::uncertain(&to))?);
            VfsError::NameTooLong {
                uri: if *side == 0 { from } else { to },
                max: (max != 0).then_some(max),
                source: io::Error::from_raw_os_error(libc::ENAMETOOLONG),
            }
        },
        [9, side @ 0..=1, bytes @ ..] => {
            let errno = i32::from_le_bytes(bytes.try_into().map_err(|_| mkdir::uncertain(&to))?);
            if errno <= 0 {
                return Err(mkdir::uncertain(&to));
            }
            let e = io::Error::from_raw_os_error(errno);
            if *side == 0 { VfsError::from_io(e, &from) } else { VfsError::from_write(e, &to) }
        },
        _ => mkdir::uncertain(&to),
    })
}

pub(super) fn serve(input: &io::Stdin, out: &mut impl Write) -> io::Result<()> {
    let invalid = || io::Error::from(io::ErrorKind::InvalidData);
    let read_uri = || Uri::from_absolute_bytes(&open::receive_name(input)?).map_err(|_| invalid());
    let from = read_uri()?;
    let to = read_uri()?;
    let identity = || -> io::Result<Option<LocalIdentity>> {
        let mut packet = vec![0; mkdir::MAX_REPLY];
        open::receive_packet(input, &mut packet)?;
        stat_wire::get_identity(&packet)
    };
    let flags = identity()?.map_or(RenameFlags::NoReplace, |expected_source| {
        RenameFlags::NoReplaceChecked { expected_source }
    });
    let mut cx = OpContext::new(DirGeneration(0));
    if let Some(id) = identity()? {
        cx.rename_source_guard = Some((parent(&from).map_err(|_| invalid())?, id));
    }
    if let Some(id) = identity()? {
        cx.destination_guard = Some((parent(&to).map_err(|_| invalid())?, id));
    }
    let result = crate::rename::perform(
        from.clone(),
        to,
        flags,
        &cx,
        |_| {},
        false,
        || mkdir::authorize(input, TOKEN).map_err(|source| VfsError::Io { source, uri: None }),
    );
    out.write_all(&0_i32.to_le_bytes())?;
    let side = |uri: &Uri| u8::from(uri != &from);
    match result {
        Ok(true) => out.write_all(&[0])?,
        Err(VfsError::SourceChanged { .. }) => out.write_all(&[1])?,
        Err(VfsError::DestinationChanged { .. }) => out.write_all(&[2])?,
        Err(VfsError::DestinationInsideSource { .. }) => out.write_all(&[3])?,
        Err(VfsError::Immutable { .. }) => out.write_all(&[4])?,
        Err(VfsError::AppendOnly { .. }) => out.write_all(&[5])?,
        Err(VfsError::Unsupported { .. }) => out.write_all(&[6])?,
        Err(VfsError::InvalidInput(key)) => {
            out.write_all(&[7])?;
            out.write_all(key.as_bytes())?;
        },
        Err(VfsError::NameTooLong { uri, max, .. }) => {
            out.write_all(&[8, side(&uri)])?;
            out.write_all(&max.unwrap_or(0).to_le_bytes())?;
        },
        Err(error) => {
            let (uri, code) = match error {
                VfsError::NotFound { uri } => (uri, libc::ENOENT),
                VfsError::PermissionDenied { uri } => (uri, libc::EACCES),
                VfsError::Io { uri: Some(uri), source }
                | VfsError::ReadOnly { uri, source }
                | VfsError::NoSpace { uri, source, .. } => {
                    (uri, source.raw_os_error().ok_or_else(invalid)?)
                },
                _ => return Err(invalid()),
            };
            out.write_all(&[9, side(&uri)])?;
            out.write_all(&code.to_le_bytes())?;
        },
        Ok(false) => return Err(invalid()),
    }
    out.flush()
}
