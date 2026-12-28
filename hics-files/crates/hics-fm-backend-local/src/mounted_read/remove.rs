//! Single-entry deletion. The operation kind is bound to the executable flag and permit.
use super::{mkdir, mutation_wire, open, stat_wire};
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{LocalIdentity, OpContext, VfsError};
use std::io::{self, Write};

pub(super) const FILE: &str = "--hics-mounted-unlink";
pub(super) const DIR: &str = "--hics-mounted-rmdir";

fn command(directory: bool) -> (&'static str, &'static [u8]) {
    if directory { (DIR, b"rmdir") } else { (FILE, b"del") }
}

pub(crate) async fn request(
    uri: Uri,
    expected: LocalIdentity,
    cx: OpContext,
    directory: bool,
) -> Result<(), VfsError> {
    let (flag, token) = command(directory);
    let encode = |id| stat_wire::put_identity(id).map_err(|e| VfsError::from_io(e, &uri));
    let packets = [encode(Some(expected))?, encode(cx.creation_parent)?];
    let (data, sent) = mkdir::exchange(&uri, 0, flag, token, &packets, cx).await?;
    match data.as_slice() {
        [0 | 1 | 4 | 5] | [8 | 9, 0, ..] => mutation_wire::decode(&data, sent, uri.clone(), uri),
        _ => Err(mkdir::uncertain(&uri)),
    }
}

pub(super) fn serve(operation: &str, input: &io::Stdin, out: &mut impl Write) -> io::Result<()> {
    let invalid = || io::Error::from(io::ErrorKind::InvalidData);
    let uri = Uri::from_absolute_bytes(&open::receive_name(input)?).map_err(|_| invalid())?;
    let identity = || {
        let mut packet = vec![0; mkdir::MAX_REPLY];
        open::receive_packet(input, &mut packet)?;
        stat_wire::get_identity(&packet)
    };
    let expected = identity()?.ok_or_else(invalid)?;
    let mut cx = OpContext::new(DirGeneration(0));
    cx.creation_parent = identity()?;
    let directory = operation == DIR;
    let result = (|| {
        let (parent, _) = crate::namespace::split_entry(&uri)?;
        let dir = crate::namespace::open(parent, &uri)?;
        crate::sys::removal::perform(
            &uri,
            expected,
            &cx,
            directory,
            dir,
            |_| {},
            || {
                mkdir::authorize(input, command(directory).1)
                    .map_err(|source| VfsError::Io { source, uri: None })
            },
        )
    })();
    mutation_wire::encode(out, &uri, result)
}
