//! Checked trash publication. The selected trash may be on a different mount
//! from the source. Never infer safety from the source path alone.
use super::{
    mkdir, mutation_wire, open, receipt,
    stat_wire::{self, Wire},
};
use crate::trash;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{LocalIdentity, OpContext, TrashReceipt, VfsError};
use std::{
    ffi::OsStr,
    io::{self, Write},
    os::unix::ffi::OsStrExt,
    path::Path,
};

pub(super) const FLAG: &str = "--hics-mounted-trash-put";
const TOKEN: &[u8] = b"trash";
fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

fn local(
    source: &Uri,
    expected: LocalIdentity,
    cx: &OpContext,
    authorize: impl FnOnce() -> Result<(), VfsError>,
) -> Result<TrashReceipt, VfsError> {
    let path = Path::new(OsStr::from_bytes(source.local_bytes()));
    let result = trash::trash_authorized(path, Some(expected), Some(cx), authorize)?;
    let payload =
        Uri::from_absolute_bytes(result.trashed.as_os_str().as_bytes()).map_err(|error| {
            VfsError::Published { uri: source.clone(), source: io::Error::other(error) }
        })?;
    Ok(TrashReceipt { payload, anchors: result.anchors })
}

fn encode(receipt: TrashReceipt) -> io::Result<Vec<u8>> {
    let mut bytes = vec![0];
    for id in receipt.anchors.ok_or_else(invalid)? {
        id.put(&mut bytes)?;
    }
    let path = receipt.payload.local_bytes();
    u32::try_from(path.len()).map_err(|_| invalid())?.put(&mut bytes)?;
    bytes.extend_from_slice(path);
    Ok(bytes)
}

fn decode(data: &[u8], sent: bool, source: &Uri) -> Result<TrashReceipt, VfsError> {
    let unknown = || mkdir::uncertain(source);
    match data {
        [0, rest @ ..] if sent => {
            let mut input = rest;
            let mut read = || LocalIdentity::get(&mut input).map_err(|_| unknown());
            let anchors = [read()?, read()?, read()?];
            let length = u32::get(&mut input).map_err(|_| unknown())? as usize;
            if length != input.len() {
                return Err(unknown());
            }
            let path = Path::new(OsStr::from_bytes(input));
            if path.parent().and_then(Path::file_name) != Some(OsStr::new("files"))
                || path.file_name().is_none()
            {
                return Err(unknown());
            }
            let payload = Uri::from_absolute_bytes(input).map_err(|_| unknown())?;
            Ok(TrashReceipt { payload, anchors: Some(anchors) })
        },
        [10, bytes @ ..] if sent => {
            let mut input = bytes;
            let len = u32::get(&mut input).map_err(|_| unknown())? as usize;
            let (path, detail) = input.split_at_checked(len).ok_or_else(unknown)?;
            if detail.is_empty() {
                return Err(unknown());
            }
            let uri = Uri::from_absolute_bytes(path).map_err(|_| unknown())?;
            Err(VfsError::Published {
                uri,
                source: io::Error::other(String::from_utf8_lossy(detail).into_owned()),
            })
        },
        [6] => Err(VfsError::Unsupported {
            op: "identity-checked cross-filesystem trash",
            scheme: "file",
        }),
        [7, detail @ ..] if !detail.is_empty() => {
            Err(VfsError::InvalidInput(std::str::from_utf8(detail).map_err(|_| unknown())?.into()))
        },
        _ => Err(mutation_wire::decode(data, sent, source.clone(), source.clone())
            .err()
            .unwrap_or_else(unknown)),
    }
}
pub(crate) async fn request(
    source: Uri,
    expected: LocalIdentity,
    cx: OpContext,
) -> Result<TrashReceipt, VfsError> {
    cx.check()?;
    let candidate = source.clone();
    if !super::registered()
        || crate::blocking::run_read(cx.child(), move |_| Ok(super::locality::deposit(&candidate)))
            .await?
    {
        return crate::blocking::run_mutation(cx, move |context| {
            local(&source, expected, context, || Ok(()))
        })
        .await;
    }
    let identity =
        stat_wire::put_identity(Some(expected)).map_err(|e| VfsError::from_io(e, &source))?;
    let home = trash::data_home();
    let path = home.as_deref().map_or(&[0][..], |p| p.as_os_str().as_bytes());
    if path.len() >= 4096 {
        return Err(VfsError::from_io(io::Error::from_raw_os_error(libc::ENAMETOOLONG), &source));
    }
    let (data, sent) =
        mkdir::exchange(&source, 0, FLAG, TOKEN, &[identity, path.to_vec()], cx).await?;
    decode(&data, sent, &source)
}

pub(super) fn serve(input: &io::Stdin, out: &mut impl Write) -> io::Result<()> {
    let source = Uri::from_absolute_bytes(&open::receive_name(input)?).map_err(|_| invalid())?;
    let mut bytes = vec![0; 64];
    open::receive_packet(input, &mut bytes)?;
    let expected = stat_wire::get_identity(&bytes)?.ok_or_else(invalid)?;
    receipt::receive_home(input)?;
    super::reclaim::install(input)?;
    let cx = OpContext::new(DirGeneration(0));
    let result = local(&source, expected, &cx, || {
        mkdir::authorize(input, TOKEN).map_err(|source| VfsError::Io { source, uri: None })
    });
    match result {
        Ok(value) => {
            let packet = encode(value)?;
            out.write_all(&[0; 4])?;
            out.write_all(&packet)
        },
        Err(VfsError::Published { source, uri }) => {
            out.write_all(&[0, 0, 0, 0, 10])?;
            let bytes = uri.local_bytes();
            out.write_all(&u32::try_from(bytes.len()).map_err(|_| invalid())?.to_le_bytes())?;
            out.write_all(bytes)?;
            out.write_all(source.to_string().as_bytes())
        },
        Err(error) => mutation_wire::encode(out, &source, Err(error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn deposit_requires_permission_and_complete_anchors() -> Result<(), Box<dyn std::error::Error>>
    {
        let source = Uri::from_absolute_bytes(b"/data/name")?;
        let payload = Uri::from_absolute_bytes(b"/Trash/files/name\xff.1")?;
        let anchors = [1, 2, 3].map(|inode| LocalIdentity {
            device_major: 8,
            device_minor: 1,
            inode,
            mount_id: Some(9),
            birth: Some((7, 11)),
        });
        let mut bytes = encode(TrashReceipt { payload: payload.clone(), anchors: Some(anchors) })?;
        let result = decode(&bytes, true, &source)?;
        assert_eq!(result.payload, payload);
        assert_eq!(result.anchors, Some(anchors));
        assert!(decode(&bytes, false, &source).is_err(), "success before permission");
        for end in 0..bytes.len() {
            assert!(
                decode(&bytes[..end], true, &source).is_err(),
                "accepted truncated receipt at {end}"
            );
        }
        bytes.push(0);
        assert!(decode(&bytes, true, &source).is_err(), "accepted trailing receipt bytes");
        assert!(
            encode(TrashReceipt { payload, anchors: None }).is_err(),
            "accepted missing anchors"
        );
        Ok(())
    }
}
