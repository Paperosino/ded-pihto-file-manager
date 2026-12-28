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
    super::mutation_wire::decode(&data, sent, from, to)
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
    super::mutation_wire::encode(
        out,
        &from,
        result.and_then(|done| if done { Ok(()) } else { Err(mkdir::uncertain(&from)) }),
    )
}
