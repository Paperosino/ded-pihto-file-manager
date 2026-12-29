//! Directory checks have no name-publication step. Never report success after
//! losing the final path check, even if the pinned directory was flushed.
use super::{CHILDREN, launch, mkdir, mutation_wire, open, stat_wire};
use crate::{ancestry, namespace};
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{LocalIdentity, OpContext, VfsError};
use std::{
    collections::HashSet,
    fs::File,
    io::{self, Write},
    os::unix::net::UnixDatagram,
};

pub(super) const SYNC: &str = "--hics-mounted-sync-directory";
pub(super) const TREE: &str = "--hics-mounted-check-tree";
const LIMIT: usize = 1_000_000;
const ROWS: usize = 1024;
type Key = (u32, u32, u64);

fn local(uri: &Uri) -> Result<Option<File>, VfsError> {
    let file = namespace::local_entry(uri.local_bytes(), libc::O_PATH | libc::O_DIRECTORY)
        .map_err(|e| VfsError::from_io(e, uri))?;
    Ok(file.filter(|f| !super::remote(f)))
}

fn perform(
    uri: &Uri,
    expected: LocalIdentity,
    pinned: File,
    keys: Option<HashSet<Key>>,
    cx: &OpContext,
    isolated: bool,
) -> Result<(), VfsError> {
    match keys {
        Some(forbidden) => ancestry::check_pinned(pinned, uri, expected, forbidden, cx)?,
        None => crate::sync_directory::perform(uri, expected, pinned, cx)?,
    }
    cx.check()?;
    let reopened = if isolated {
        namespace::open(uri.local_bytes(), uri)?
    } else {
        local(uri)?.ok_or_else(|| VfsError::DestinationChanged { uri: uri.clone() })?
    };
    ancestry::verify(&reopened, uri, expected)
}

pub(crate) async fn dispatch(
    uri: Uri,
    expected: LocalIdentity,
    sources: Option<Vec<LocalIdentity>>,
    cx: OpContext,
) -> Result<(), VfsError> {
    cx.check()?;
    if sources.as_ref().is_some_and(|s| s.is_empty() || s.len() > LIMIT) {
        return Err(VfsError::InvalidInput("invalid source ancestry budget".into()));
    }
    let tree = sources.is_some();
    let path = uri.clone();
    let work = move |context: &OpContext| {
        if super::isolate(std::slice::from_ref(&path)) {
            return Ok(Some(sources));
        }
        let Some(pinned) = local(&path)? else { return Ok(Some(sources)) };
        let keys = if let Some(items) = sources {
            let mut keys = HashSet::new();
            for batch in items.chunks(ROWS) {
                context.blocking_copy_step()?;
                keys.extend(batch.iter().copied().map(ancestry::key));
            }
            Some(keys)
        } else {
            None
        };
        perform(&path, expected, pinned, keys, context, false)?;
        Ok(None)
    };
    let pending = if tree {
        crate::blocking::run_read(cx.child(), work).await?
    } else {
        crate::blocking::run_mutation(cx.child(), work).await?
    };
    let Some(sources) = pending else { return Ok(()) };
    let bounded = crate::handle::bounded(cx);
    let deadline = bounded
        .deadline
        .ok_or_else(|| VfsError::InvalidInput("missing directory deadline".into()))?;
    tokio::select! {
        biased;
        ()=bounded.cancellation.cancelled()=>Err(VfsError::Cancelled),
        ()=tokio::time::sleep_until(deadline.into())=>Err(VfsError::Timeout),
        result=request(&uri,expected,sources.as_deref(),&bounded)=>{
            bounded.check()?;
            result
        }
    }
}

async fn request(
    uri: &Uri,
    expected: LocalIdentity,
    sources: Option<&[LocalIdentity]>,
    cx: &OpContext,
) -> Result<(), VfsError> {
    let map = |e| VfsError::from_io(e, uri);
    let permit =
        CHILDREN.acquire().await.map_err(|e| VfsError::worker_failure("directory.admit", e))?;
    let (parent, child) = open::channel(uri.local_bytes()).map_err(map)?;
    let id = stat_wire::put_identity(Some(expected)).map_err(map)?;
    if parent.send(&id).map_err(map)? != id.len() {
        return Err(map(invalid()));
    }
    let flag = if sources.is_some() { TREE } else { SYNC };
    let items = sources.unwrap_or_default();
    let peer = tokio::net::UnixDatagram::from_std(parent).map_err(map)?;
    let worker = launch(permit, flag, items.len() as u64, mkdir::MAX_REPLY, move || Ok(child));
    // The full set can reach 16 MB. Feed fixed-size batches concurrently
    // with the child so socket backpressure never blocks the runtime thread.
    let send = async {
        let mut bytes = Vec::with_capacity(ROWS * 16);
        for batch in items.chunks(ROWS) {
            cx.copy_step().await?;
            bytes.clear();
            for id in batch {
                bytes.extend(id.device_major.to_le_bytes());
                bytes.extend(id.device_minor.to_le_bytes());
                bytes.extend(id.inode.to_le_bytes());
            }
            if peer.send(&bytes).await.map_err(map)? != bytes.len() {
                return Err(map(invalid()));
            }
        }
        Ok(())
    };
    let (reply, ()) = tokio::try_join!(async { worker.await.map_err(map) }, send)?;
    match reply.as_slice() {
        [0] => Ok(()),
        [2 | 3] | [7, ..] | [8 | 9, 0, ..] => {
            mutation_wire::decode(&reply, false, uri.clone(), uri.clone())
        },
        _ => Err(map(invalid())),
    }
}

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

fn read_keys(input: &io::Stdin, mut count: usize) -> io::Result<HashSet<Key>> {
    let peer = UnixDatagram::from(rustix::io::dup(input)?);
    peer.set_read_timeout(Some(std::time::Duration::from_secs(10)))?;
    let mut keys = HashSet::new();
    let mut buf = vec![0; ROWS * 16 + 1];
    while count > 0 {
        let rows = count.min(ROWS);
        if peer.recv(&mut buf)? != rows * 16 {
            return Err(invalid());
        }
        for row in buf[..rows * 16].as_chunks::<16>().0 {
            let mut r = row.as_slice();
            use std::io::Read;
            let mut major = [0; 4];
            let mut minor = [0; 4];
            let mut inode = [0; 8];
            r.read_exact(&mut major)?;
            r.read_exact(&mut minor)?;
            r.read_exact(&mut inode)?;
            keys.insert((
                u32::from_le_bytes(major),
                u32::from_le_bytes(minor),
                u64::from_le_bytes(inode),
            ));
        }
        count -= rows;
    }
    Ok(keys)
}

pub(super) fn serve(
    flag: &str,
    count: u64,
    input: &io::Stdin,
    out: &mut impl Write,
) -> io::Result<()> {
    let count = usize::try_from(count).map_err(|_| invalid())?;
    if count > LIMIT || (flag == TREE) != (count != 0) {
        return Err(invalid());
    }
    let uri = Uri::from_absolute_bytes(&open::receive_name(input)?).map_err(|_| invalid())?;
    let mut id = vec![0; mkdir::MAX_REPLY];
    open::receive_packet(input, &mut id)?;
    let expected = stat_wire::get_identity(&id)?.ok_or_else(invalid)?;
    let keys = if count == 0 { None } else { Some(read_keys(input, count)?) };
    let cx = OpContext::new(DirGeneration(0));
    let result = namespace::open(uri.local_bytes(), &uri)
        .and_then(|pin| perform(&uri, expected, pin, keys, &cx, true));
    mutation_wire::encode(out, &uri, result)
}
