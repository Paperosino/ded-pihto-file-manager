//! Terminal responses for descriptor-relative rename and removal.
use super::mkdir;
use hics_fm_core::Uri;
use hics_fm_vfs::VfsError;
use std::io::{self, Write};

pub(super) fn decode(data: &[u8], sent: bool, from: Uri, to: Uri) -> Result<(), VfsError> {
    Err(match data {
        [0] if sent => return Ok(()),
        [1] => VfsError::SourceChanged { uri: from },
        [2] if !sent => VfsError::DestinationChanged { uri: to },
        [3] if !sent => VfsError::DestinationInsideSource { uri: to },
        [4] => VfsError::Immutable { uri: from },
        [5] => VfsError::AppendOnly { uri: from },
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

pub(super) fn encode(
    out: &mut impl Write,
    from: &Uri,
    result: Result<(), VfsError>,
) -> io::Result<()> {
    let invalid = || io::Error::from(io::ErrorKind::InvalidData);
    out.write_all(&0_i32.to_le_bytes())?;
    let side = |uri: &Uri| u8::from(uri != from);
    match result {
        Ok(()) => out.write_all(&[0])?,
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
    }
    out.flush()
}
