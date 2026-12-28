//! Open, inspect and transfer a descriptor without reopening the name in the UI process.
use super::{receive_descriptor, send_descriptor, stat_wire::Wire};
use crate::prepare::{self, PreparedFile, PreparedOpen};
use hics_fm_core::Uri;
use hics_fm_vfs::{LocalIdentity, OpContext, VfsError};
use std::{
    fs::File,
    io::{self, Write},
    sync::Arc,
};

pub(super) const OPEN: &str = "--hics-mounted-activate";
pub(super) const EXTERNAL: &str = "--hics-mounted-chooser";
pub(super) const PIN: &str = "--hics-mounted-document";
pub(super) const SIZE: &str = "--hics-mounted-grant-size";
pub(super) const LIMIT: usize = 48;

enum Outcome {
    Prepared(PreparedOpen),
    Pinned(File, LocalIdentity),
}

fn flags(op: &str) -> i32 {
    libc::O_PATH | if op == OPEN { 0 } else { libc::O_NOFOLLOW }
}
fn inspect(op: &str, uri: &Uri, file: File) -> Result<Outcome, VfsError> {
    if op == PIN {
        let (file, id) = prepare::document(uri, file)?;
        Ok(Outcome::Pinned(file, id))
    } else {
        prepare::inspect(uri, op == EXTERNAL, file).map(Outcome::Prepared)
    }
}
fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}
fn unsupported(op: &str) -> VfsError {
    VfsError::Unsupported {
        op: if op == PIN { "non-regular document" } else { "open special file" },
        scheme: "file",
    }
}
pub(super) fn serve(op: &str, input: &io::Stdin, out: &mut impl Write) -> io::Result<()> {
    if op == SIZE {
        let file = File::from(receive_descriptor(input)?);
        match file.metadata() {
            Ok(m) if m.is_file() => {
                out.write_all(&[0; 4])?;
                out.write_all(&m.len().to_le_bytes())?;
            },
            Ok(_) => return Err(invalid()),
            Err(e) => out.write_all(&e.raw_os_error().unwrap_or(libc::EIO).to_le_bytes())?,
        }
        return out.flush();
    }
    let raw = super::open::receive_name(input)?;
    let uri = Uri::from_absolute_bytes(&raw).map_err(|_| invalid())?;
    let result = crate::namespace::entry(&raw, flags(op))
        .map_err(|e| VfsError::from_io(e, &uri))
        .and_then(|pin| inspect(op, &uri, pin));
    let mut bytes = vec![0; 4];
    match result {
        Ok(Outcome::Prepared(PreparedOpen::Directory(file))) => {
            bytes.push(0);
            send_descriptor(input, &file)?;
        },
        Ok(Outcome::Prepared(PreparedOpen::File(f))) => {
            bytes.extend([
                1,
                u8::from(f.writable),
                u8::from(f.chooser_recommended),
                u8::from(f.executable),
            ]);
            f.owner.put(&mut bytes)?;
            send_descriptor(input, &f.file)?;
        },
        Ok(Outcome::Pinned(file, id)) => {
            bytes.push(2);
            id.put(&mut bytes)?;
            send_descriptor(input, &file)?;
        },
        Err(VfsError::Unsupported { .. }) => bytes.push(3),
        Err(VfsError::SourceChanged { .. }) => bytes.push(4),
        Err(e) => {
            let errno = match e {
                VfsError::NotFound { .. } => libc::ENOENT,
                VfsError::PermissionDenied { .. } => libc::EACCES,
                VfsError::NameTooLong { .. } => libc::ENAMETOOLONG,
                VfsError::Io { source, .. } => source.raw_os_error().unwrap_or(libc::EIO),
                _ => libc::EIO,
            };
            bytes = errno.to_le_bytes().to_vec();
        },
    }
    out.write_all(&bytes)?;
    out.flush()
}

async fn remote(op: &'static str, uri: &Uri) -> Result<Outcome, VfsError> {
    let fail = |e| VfsError::from_io(e, uri);
    let permit = super::CHILDREN
        .acquire()
        .await
        .map_err(|e| VfsError::worker_failure("mounted.activation", e))?;
    let (parent, child) = super::open::channel(uri.local_bytes()).map_err(fail)?;
    let data = super::launch(permit, op, 0, LIMIT, move || Ok(child)).await.map_err(fail)?;
    let fd = || receive_descriptor(&parent).map(File::from).map_err(fail);
    match data.as_slice() {
        [0] if op == OPEN => Ok(Outcome::Prepared(PreparedOpen::Directory(fd()?))),
        [1, w @ 0..=1, c @ 0..=1, x @ 0..=1, owner @ ..]
            if op != PIN && (op == OPEN || *w == 0) =>
        {
            let owner = u32::from_le_bytes(owner.try_into().map_err(|_| fail(invalid()))?);
            let foreign_owner = owner != rustix::process::geteuid().as_raw();
            Ok(Outcome::Prepared(PreparedOpen::File(PreparedFile {
                file: fd()?,
                writable: *w != 0,
                chooser_recommended: *c != 0 || foreign_owner,
                executable: *x != 0,
                owner,
                foreign_owner,
            })))
        },
        [2, raw @ ..] if op == PIN => {
            let mut raw = raw;
            let id = LocalIdentity::get(&mut raw).map_err(fail)?;
            if !raw.is_empty() {
                return Err(fail(invalid()));
            }
            Ok(Outcome::Pinned(fd()?, id))
        },
        [3] => Err(unsupported(op)),
        [4] => Err(VfsError::SourceChanged { uri: uri.clone() }),
        _ => Err(fail(invalid())),
    }
}

async fn dispatch(uri: Uri, op: &'static str, cx: OpContext) -> Result<Outcome, VfsError> {
    let cx = crate::handle::bounded(cx);
    let path = uri.clone();
    let local = crate::blocking::run_read(cx.child(), move |ctx| {
        if super::isolate(std::slice::from_ref(&path)) {
            return Ok(None);
        }
        let Some(pin) = crate::namespace::local_entry(path.local_bytes(), flags(op))
            .map_err(|e| VfsError::from_io(e, &path))?
            .filter(|f| !super::remote(f))
        else {
            return Ok(None);
        };
        ctx.check()?;
        inspect(op, &path, pin).map(Some)
    })
    .await?;
    if let Some(result) = local {
        return Ok(result);
    }
    let deadline = cx.deadline.ok_or_else(|| VfsError::from_io(invalid(), &uri))?;
    tokio::select! {
        biased;
        ()=cx.cancellation.cancelled()=>Err(VfsError::Cancelled),
        ()=tokio::time::sleep_until(deadline.into())=>Err(VfsError::Timeout),
        result=remote(op,&uri)=>{cx.check()?; result}
    }
}
pub(crate) async fn open(
    uri: Uri,
    external: bool,
    cx: OpContext,
) -> Result<PreparedOpen, VfsError> {
    match dispatch(uri, if external { EXTERNAL } else { OPEN }, cx).await? {
        Outcome::Prepared(p) => Ok(p),
        _ => Err(unsupported(OPEN)),
    }
}
pub(crate) async fn pin(uri: Uri, cx: OpContext) -> Result<(File, LocalIdentity), VfsError> {
    match dispatch(uri, PIN, cx).await? {
        Outcome::Pinned(f, id) => Ok((f, id)),
        _ => Err(unsupported(PIN)),
    }
}
pub(crate) async fn grant_size(file: File, uri: &Uri, cx: OpContext) -> Result<u64, VfsError> {
    let bytes =
        super::request(Arc::new(file), uri.clone(), SIZE, 0, LIMIT, crate::handle::bounded(cx))
            .await?;
    Ok(u64::from_le_bytes(bytes.try_into().map_err(|_| VfsError::from_io(invalid(), uri))?))
}
