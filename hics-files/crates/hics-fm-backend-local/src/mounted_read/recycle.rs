//! Checked restore and purge. Only the parent can grant the last mutation step.
use super::{mkdir, mutation_wire, open, receipt, stat_wire};
use crate::trash;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{LocalIdentity, OpContext, TrashEntry, VfsError};
use std::{
    ffi::OsStr,
    io::{self, Write},
    os::unix::ffi::OsStrExt,
    path::Path,
};

pub(super) const RESTORE: &str = "--hics-mounted-restore";
pub(super) const PURGE: &str = "--hics-mounted-purge";
pub(super) const LIMIT: usize = 8192;

fn path(uri: &Uri) -> &Path {
    Path::new(OsStr::from_bytes(uri.local_bytes()))
}
fn uri(p: &Path) -> Result<Uri, VfsError> {
    Uri::from_absolute_bytes(p.as_os_str().as_bytes())
        .map_err(|e| VfsError::InvalidInput(e.to_string()))
}
fn token(flag: &str) -> &'static [u8] {
    if flag == RESTORE { b"back" } else { b"purge" }
}

pub(crate) async fn request(
    entry: TrashEntry,
    target: Option<Uri>,
    expected: LocalIdentity,
    cx: OpContext,
) -> Result<(), VfsError> {
    cx.check()?;
    let from = uri(&entry.object_path)?;
    let to = target.clone().unwrap_or_else(|| from.clone());
    let paths = [from.clone(), to.clone(), uri(&entry.info_path)?];
    let local = !super::registered()
        || crate::blocking::run(cx.child(), move || {
            Ok(!super::isolate(&paths)
                && paths.iter().all(|p| {
                    let Some(parent) = path(p).parent() else { return false };
                    let flags = libc::O_PATH | libc::O_DIRECTORY;
                    matches!(crate::namespace::local_entry(parent.as_os_str().as_bytes(), flags),
                Ok(Some(fd)) if !super::remote(&fd))
                }))
        })
        .await?;
    if local {
        return crate::blocking::run_mutation(cx, move |context| match target {
            Some(dest) => trash::restore_observed(&entry, path(&dest), Some((expected, context))),
            None => trash::purge_checked(&entry, Some(expected), Some(context)),
        })
        .await;
    }
    let flag = if target.is_some() { RESTORE } else { PURGE };
    let guard = if target.is_some() { cx.destination_guard.as_ref() } else { None };
    if guard.is_some_and(|(p, _)| Some(path(p)) != path(&to).parent()) {
        return Err(VfsError::DestinationChanged { uri: to });
    }
    let map = |e| VfsError::from_io(e, &from);
    let original = uri(&entry.original)?;
    let mut record = Vec::new();
    receipt::encode(&mut record, &entry).map_err(map)?;
    if record.len() > receipt::LIMIT || receipt::decode(&record, &from, &original)? != entry {
        return Err(VfsError::SourceChanged { uri: from });
    }
    let home = trash::data_home();
    let mut packets = vec![
        original.local_bytes().to_vec(),
        to.local_bytes().to_vec(),
        home.as_deref().map_or(&[0][..], |p| p.as_os_str().as_bytes()).to_vec(),
    ];
    if packets.iter().any(|p| p.len() >= 4096) {
        return Err(map(io::Error::from_raw_os_error(libc::ENAMETOOLONG)));
    }
    packets.push(stat_wire::put_identity(Some(expected)).map_err(map)?);
    packets.push(stat_wire::put_identity(guard.map(|g| g.1)).map_err(map)?);
    packets.push(record);
    let (data, sent) = mkdir::exchange(&from, 0, flag, token(flag), &packets, cx).await?;
    match data.as_slice() {
        [10, detail @ ..] if sent && !detail.is_empty() => Err(VfsError::Published {
            uri: to,
            source: io::Error::other(String::from_utf8_lossy(detail).into_owned()),
        }),
        // RENAME_NOREPLACE can reject an occupied target after permission.
        [7, detail @ ..] if sent && flag == RESTORE && !detail.is_empty() => {
            let message = std::str::from_utf8(detail).map_err(|_| mkdir::uncertain(&to))?;
            Err(VfsError::InvalidInput(message.into()))
        },
        _ => mutation_wire::decode(&data, sent, from, to),
    }
}

pub(super) fn serve(flag: &str, input: &io::Stdin, out: &mut impl Write) -> io::Result<()> {
    let invalid = || io::Error::from(io::ErrorKind::InvalidData);
    let read = || Uri::from_absolute_bytes(&open::receive_name(input)?).map_err(|_| invalid());
    let from = read()?;
    let original = read()?;
    let to = read()?;
    receipt::receive_home(input)?;
    let identity = || {
        let mut bytes = vec![0; 64];
        open::receive_packet(input, &mut bytes)?;
        stat_wire::get_identity(&bytes)
    };
    let expected = identity()?.ok_or_else(invalid)?;
    let mut cx = OpContext::new(DirGeneration(0));
    if let Some(id) = identity()? {
        cx.destination_guard =
            Some((uri(path(&to).parent().ok_or_else(invalid)?).map_err(|_| invalid())?, id));
    }
    let mut record = vec![0; receipt::LIMIT];
    open::receive_packet(input, &mut record)?;
    let entry = receipt::decode(&record, &from, &original).map_err(|_| invalid())?;
    let authorize = || {
        mkdir::authorize(input, token(flag)).map_err(|source| VfsError::Io { source, uri: None })
    };
    let result = if flag == RESTORE {
        trash::manage::restore_observed_authorized(
            &entry,
            path(&to),
            Some((expected, &cx)),
            authorize,
        )
    } else {
        trash::manage::purge_checked_authorized(&entry, Some(expected), Some(&cx), authorize)
    };
    if let Err(VfsError::Published { source, .. }) = result {
        out.write_all(&[0, 0, 0, 0, 10])?;
        return out.write_all(source.to_string().as_bytes());
    }
    mutation_wire::encode(out, &from, result)
}
