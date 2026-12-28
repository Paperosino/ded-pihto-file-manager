//! Read-only trash receipt lookup. Paths travel over the authenticated socket,
//! never in argv. Rebuild paths from the request rather than trusting a reply.
use super::{CHILDREN, launch, open, stat_wire};
use crate::trash;
use hics_fm_core::Uri;
use hics_fm_vfs::{LocalIdentity, OpContext, TrashEntry, VfsError};
use std::ffi::OsStr;
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

pub(super) const FLAG: &str = "--hics-mounted-trash-receipt";
pub(super) const LIMIT: usize = 65536 + 21;

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

pub(super) fn serve(input: &io::Stdin, out: &mut impl Write) -> io::Result<()> {
    let path = || Uri::from_absolute_bytes(&open::receive_name(input)?).map_err(|_| invalid());
    let payload = path()?;
    let original = path()?;
    let mut packet = vec![0; 64];
    open::receive_packet(input, &mut packet)?;
    let expected = stat_wire::get_identity(&packet)?.ok_or_else(invalid)?;
    receive_home(input)?;
    let entry = match trash::resolve_receipt(&payload, &original, expected) {
        Ok(entry) => entry,
        Err(VfsError::SourceChanged { .. }) => return out.write_all(&[0, 0, 0, 0, 1]),
        Err(error) => {
            let code = match error {
                VfsError::Io { source, .. } => source.raw_os_error().unwrap_or(libc::EIO),
                VfsError::NotFound { .. } => libc::ENOENT,
                VfsError::PermissionDenied { .. } => libc::EACCES,
                _ => libc::EIO,
            };
            return out.write_all(&code.to_le_bytes());
        },
    };
    out.write_all(&[0; 4])?;
    encode(out, &entry)
}

pub(super) fn encode(out: &mut impl Write, entry: &TrashEntry) -> io::Result<()> {
    let length = u32::try_from(entry.deletion_date.len()).map_err(|_| invalid())?;
    out.write_all(&[0])?;
    out.write_all(&entry.info_identity.0.to_le_bytes())?;
    out.write_all(&entry.info_identity.1.to_le_bytes())?;
    out.write_all(&length.to_le_bytes())?;
    out.write_all(entry.deletion_date.as_bytes())
}

pub(super) fn decode(data: &[u8], payload: &Uri, original: &Uri) -> Result<TrashEntry, VfsError> {
    let bad = || VfsError::from_io(invalid(), payload);
    if data == [1] {
        return Err(VfsError::SourceChanged { uri: payload.clone() });
    }
    let Some([0, metadata @ ..]) = data.get(..21) else { return Err(bad()) };
    let date = data.get(21..).ok_or_else(bad)?;
    let mut bytes = metadata;
    use std::io::Read;
    let mut word = [0; 8];
    bytes.read_exact(&mut word).map_err(|_| bad())?;
    let dev = u64::from_le_bytes(word);
    bytes.read_exact(&mut word).map_err(|_| bad())?;
    let ino = u64::from_le_bytes(word);
    let len = u32::from_le_bytes(bytes.try_into().map_err(|_| bad())?);
    if date.len() != len as usize || data.len() > LIMIT {
        return Err(bad());
    }
    let object = Path::new(OsStr::from_bytes(payload.local_bytes()));
    let name = object.file_name().ok_or_else(bad)?;
    let root = object.parent().and_then(Path::parent).ok_or_else(bad)?;
    let mut info = name.to_owned();
    info.push(".trashinfo");
    Ok(TrashEntry {
        name: name.to_owned(),
        object_path: object.to_owned(),
        original: Path::new(OsStr::from_bytes(original.local_bytes())).to_owned(),
        info_path: root.join("info").join(info),
        deletion_date: std::str::from_utf8(date).map_err(|_| bad())?.to_owned(),
        info_identity: (dev, ino),
    })
}

async fn request(payload: &Uri, original: &Uri, expected: LocalIdentity) -> io::Result<Vec<u8>> {
    let permit = CHILDREN.acquire().await.map_err(|_| io::ErrorKind::Interrupted)?;
    let (parent, child) = open::channel(payload.local_bytes())?;
    let home = trash::data_home();
    let data = home.as_deref().map_or(&[0][..], |p| p.as_os_str().as_bytes());
    let identity = stat_wire::put_identity(Some(expected))?;
    for bytes in [original.local_bytes(), &identity, data] {
        if bytes.len() >= 4096 {
            return Err(io::Error::from_raw_os_error(libc::ENAMETOOLONG));
        }
        if parent.send(bytes)? != bytes.len() {
            return Err(invalid());
        }
    }
    launch(permit, FLAG, 0, LIMIT, move || Ok(child)).await
}

pub(crate) async fn resolve(
    payload: Uri,
    original: Uri,
    expected: LocalIdentity,
    context: OpContext,
) -> Result<TrashEntry, VfsError> {
    let target = payload.clone();
    let source = original.clone();
    let local = crate::blocking::run(context.child(), move || {
        let path = Path::new(OsStr::from_bytes(target.local_bytes()));
        let root = path
            .parent()
            .and_then(Path::parent)
            .ok_or_else(|| VfsError::SourceChanged { uri: target.clone() })?;
        let as_uri = |path: &Path| {
            Uri::from_absolute_bytes(path.as_os_str().as_bytes()).map_err(|_| invalid_input())
        };
        let info = root.join("info");
        let files = root.join("files");
        let mut name = path.file_name().ok_or_else(invalid_input)?.to_owned();
        name.push(".trashinfo");
        if super::isolate(&[
            as_uri(root)?,
            as_uri(&files)?,
            target.clone(),
            as_uri(&info)?,
            as_uri(&info.join(name))?,
        ]) {
            return Ok(None);
        }
        // A lexical mount plan cannot rule out a symlink to a remote root.
        if super::registered() {
            for dir in [root, &files, &info] {
                match crate::namespace::local_entry(
                    dir.as_os_str().as_bytes(),
                    libc::O_PATH | libc::O_DIRECTORY,
                ) {
                    Ok(Some(fd)) if !super::remote(&fd) => {},
                    Ok(_) => return Ok(None),
                    Err(_) => return Err(VfsError::SourceChanged { uri: target.clone() }),
                }
            }
        }
        trash::resolve_receipt(&target, &source, expected).map(Some)
    })
    .await?;
    if let Some(entry) = local {
        return Ok(entry);
    }
    let cx = crate::handle::bounded(context);
    cx.check()?;
    let deadline = cx.deadline.ok_or_else(invalid_input)?;
    tokio::select! {
        biased;
        () = cx.cancellation.cancelled() => Err(VfsError::Cancelled),
        () = tokio::time::sleep_until(deadline.into()) => Err(VfsError::Timeout),
        result = request(&payload,&original,expected) => {
            cx.check()?;
            decode(&result.map_err(|e|VfsError::from_io(e,&payload))?, &payload,&original)
        }
    }
}

fn invalid_input() -> VfsError {
    VfsError::InvalidInput("invalid trash receipt".into())
}

pub(super) fn receive_home(input: &io::Stdin) -> io::Result<()> {
    let mut home = vec![0; 4096];
    open::receive_packet(input, &mut home)?;
    if home != [0] {
        if home.len() >= 4096 || home.contains(&0) {
            return Err(invalid());
        }
        trash::install_data_home(OsStr::from_bytes(&home)).map_err(|_| invalid())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_incomplete_and_extra_receipt_bytes() -> Result<(), Box<dyn std::error::Error>> {
        let payload = Uri::from_absolute_bytes(b"/trash/files/name\xff")?;
        let source = Uri::from_absolute_bytes(b"/original/name\xff")?;
        let mut data = vec![0];
        data.extend(42_u64.to_le_bytes());
        data.extend(77_u64.to_le_bytes());
        data.extend(3_u32.to_le_bytes());
        data.extend(b"abc");
        let entry = decode(&data, &payload, &source)?;
        assert_eq!(entry.info_identity, (42, 77));
        assert_eq!(entry.deletion_date, "abc");
        assert_eq!(entry.info_path.as_os_str().as_bytes(), b"/trash/info/name\xff.trashinfo");
        for end in 0..data.len() {
            assert!(
                decode(&data[..end], &payload, &source).is_err(),
                "accepted receipt truncated to {end} bytes"
            );
        }
        data.push(0);
        assert!(
            decode(&data, &payload, &source).is_err(),
            "accepted trailing byte in successful receipt"
        );
        assert!(
            decode(&[1, 0], &payload, &source).is_err(),
            "accepted noncanonical source-changed tag"
        );
        Ok(())
    }
}
