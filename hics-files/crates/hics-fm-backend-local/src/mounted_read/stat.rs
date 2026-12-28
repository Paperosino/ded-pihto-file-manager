//! Isolate both path resolution and observation in the supervised child.
use super::{CHILDREN, launch, open, stat_wire};
use hics_fm_core::Uri;
use hics_fm_vfs::{Follow, OpContext, StatSync, StatxLike, VfsError};
use std::io::{self, Write};

pub(super) const SPACE_PATH: &str = "--hics-mounted-space-path";
pub(super) const PINNED: &str = "--hics-mounted-list-stat";
pub(super) const FLAG: &str = "--hics-mounted-stat";

pub(super) fn serve(input: &io::Stdin, output: &mut impl Write, mode: u64) -> io::Result<()> {
    if mode > 3 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let follow = if mode & 1 == 0 { Follow::NoFollow } else { Follow::Follow };
    let sync = if mode & 2 == 0 { StatSync::Cached } else { StatSync::Refresh };
    let name = open::receive_name(input)?;
    let result =
        crate::metadata::EntryPath::new(&name).and_then(|entry| entry.observe(follow, sync));
    reply(result, output)
}

pub(super) fn pinned(input: &io::Stdin, output: &mut impl Write, mode: u64) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    let sync = match mode {
        0 => StatSync::Cached,
        2 => StatSync::Refresh,
        _ => return Err(io::ErrorKind::InvalidInput.into()),
    };
    reply(crate::sys::stat_at(input.as_raw_fd(), b".", Follow::NoFollow, sync), output)
}

fn reply(result: io::Result<StatxLike>, output: &mut impl Write) -> io::Result<()> {
    let result = result.and_then(|value| stat_wire::encode(&value));
    match result {
        Ok(bytes) => {
            output.write_all(&0_i32.to_le_bytes())?;
            output.write_all(&bytes)?;
        },
        Err(e) => output.write_all(&e.raw_os_error().unwrap_or(libc::EIO).to_le_bytes())?,
    }
    output.flush()
}

async fn request(path: &[u8], flag: &'static str, mode: u64, limit: usize) -> io::Result<Vec<u8>> {
    let permit = CHILDREN.acquire().await.map_err(|_| io::ErrorKind::Interrupted)?;
    let (_parent, child) = open::channel(path)?;
    launch(permit, flag, mode, limit, move || Ok(child)).await
}

pub(crate) async fn space_path(uri: &Uri, context: &OpContext) -> Result<Vec<u8>, VfsError> {
    bounded_request(uri, context, SPACE_PATH, 0, crate::space::WIRE_BYTES).await
}

pub(crate) async fn remote_stat(
    uri: &Uri,
    follow: Follow,
    sync: StatSync,
    context: &OpContext,
) -> Result<StatxLike, VfsError> {
    let mode = match (follow, sync) {
        (Follow::NoFollow, StatSync::Cached) => 0,
        (Follow::Follow, StatSync::Cached) => 1,
        (Follow::NoFollow, StatSync::Refresh) => 2,
        (Follow::Follow, StatSync::Refresh) => 3,
        _ => return Err(VfsError::Unsupported { op: "stat", scheme: "file" }),
    };
    let bytes = bounded_request(uri, context, FLAG, mode, stat_wire::MAX_BYTES).await?;
    stat_wire::decode(&bytes).map_err(|e| VfsError::from_io(e, uri))
}

pub(super) async fn bounded_request(
    uri: &Uri,
    context: &OpContext,
    flag: &'static str,
    mode: u64,
    limit: usize,
) -> Result<Vec<u8>, VfsError> {
    context.check()?;
    tokio::runtime::Handle::try_current()
        .map_err(|e| VfsError::worker_failure("mounted.path.runtime", e))?;
    let deadline =
        context.deadline.ok_or_else(|| VfsError::InvalidInput("missing path deadline".into()))?;
    tokio::select! {
        biased;
        () = context.cancellation.cancelled() => Err(VfsError::Cancelled),
        () = tokio::time::sleep_until(deadline.into()) => Err(VfsError::Timeout),
        result = request(uri.local_bytes(), flag, mode, limit) => {
            context.check()?;
            result.map_err(|error| VfsError::from_io(error, uri))
        }
    }
}
