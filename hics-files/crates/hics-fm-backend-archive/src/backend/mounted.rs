//! Remote containers stay in a private process, including the pinned decoder
//! between forward reads. Neither a remote FD nor a member path crosses back.
use super::*;
use rustix::process::{Pid, Signal, kill_process_group};
use std::{
    ffi::OsStr,
    io::{Read, Write},
    os::{
        fd::{AsFd, OwnedFd},
        unix::{ffi::OsStrExt, net::UnixStream},
    },
    path::Path,
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::{Child, Command},
    sync::{Semaphore, SemaphorePermit},
};

const FLAG: &str = "--internal-hics-archive-mounted";
const LIMIT: usize = 1 << 20;
const HEADER: u32 = u32::MAX;
const TIME: Duration = Duration::from_secs(30);
// At most two blocking pool slots may be waiting for a remote index. Never
// queue for a permit inside the pool. The cursor itself uses async I/O.
static SLOTS: Semaphore = Semaphore::const_new(2);

type Response<T> = Result<T, VfsError>;
type Row = (Vec<u8>, String, bool, bool, bool, bool, bool, Option<i64>, Option<u64>);
fn invalid() -> VfsError {
    VfsError::InvalidInput("invalid archive worker reply".into())
}
fn channel(e: io::Error) -> VfsError {
    VfsError::Io { source: e, uri: None }
}
fn local(kind: &[u8]) -> bool {
    matches!(
        kind,
        b"ext2"
            | b"ext3"
            | b"ext4"
            | b"btrfs"
            | b"xfs"
            | b"tmpfs"
            | b"overlay"
            | b"f2fs"
            | b"bcachefs"
            | b"ntfs3"
            | b"vfat"
            | b"exfat"
            | b"zfs"
            | b"ramfs"
            | b"iso9660"
            | b"udf"
            | b"squashfs"
            | b"erofs"
    )
}
pub(super) fn needed(address: &Address) -> bool {
    let path = Path::new(OsStr::from_bytes(address.outer.local_bytes()));
    !hics_fm_vfs::mounts::cached_plan().is_ok_and(|plan| plan.permits_path(path, false, local))
}

struct Session {
    child: Child,
    socket: tokio::net::UnixStream,
    _permit: SemaphorePermit<'static>,
    uri: Uri,
    op: &'static str,
}

impl Drop for Session {
    fn drop(&mut self) {
        // The unreaped leader pins its PID. Include any decoder grandchildren.
        if let Some(pid) =
            self.child.id().and_then(|v| i32::try_from(v).ok()).and_then(Pid::from_raw)
        {
            if let Err(error) = kill_process_group(pid, Signal::KILL) {
                tracing::debug!(?error, "archive worker group already gone");
            }
        }
        // Tokio kill_on_drop also reaps the direct child asynchronously.
    }
}

async fn bounded<T>(cx: &OpContext, work: impl Future<Output = Response<T>>) -> Response<T> {
    cx.check()?;
    tokio::select! {
        biased;
        _=cx.cancellation.cancelled()=>Err(VfsError::Cancelled),
        _=tokio::time::sleep_until(cx.deadline.map_or_else(||tokio::time::Instant::now()+TIME, Into::into).min(tokio::time::Instant::now()+TIME))=>Err(VfsError::Timeout),
        result=work=>{cx.check()?; result}
    }
}
impl Session {
    async fn start(backend: &ArchiveBackend, uri: &Uri, op: &'static str) -> Response<Self> {
        if !crate::archive_worker::registered() {
            return Err(VfsError::BackendUnavailable {
                scheme: "archive".into(),
                reason: "missing_archive_worker",
            });
        }
        let permit = SLOTS.try_acquire().map_err(|_| VfsError::BackendUnavailable {
            scheme: "archive".into(),
            reason: "archive_workers_busy",
        })?;
        let (parent, worker) = UnixStream::pair().map_err(channel)?;
        parent.set_nonblocking(true).map_err(channel)?;
        let mut socket = tokio::net::UnixStream::from_std(parent).map_err(channel)?;
        let request = serde_json::to_vec(&(backend.max_chain_depth, backend.chunk, uri.as_str()))
            .map_err(|_| invalid())?;
        if request.len() > LIMIT {
            return Err(invalid());
        }
        let child = Command::new("/proc/self/exe")
            .args([FLAG, op])
            .process_group(0)
            .kill_on_drop(true)
            .stdin(Stdio::from(OwnedFd::from(worker)))
            .stdout(Stdio::null())
            .spawn()
            .map_err(channel)?;
        socket
            .write_u32(u32::try_from(request.len()).map_err(|_| invalid())?)
            .await
            .map_err(channel)?;
        socket.write_all(&request).await.map_err(channel)?;
        Ok(Self { child, socket, _permit: permit, uri: uri.clone(), op })
    }
    async fn frame(&mut self, max: usize) -> Response<Vec<u8>> {
        let n = self.socket.read_u32().await.map_err(channel)?;
        if n == HEADER {
            let errno = self.socket.read_i32().await.map_err(channel)?;
            return Err(wire_error(errno, self.op, &self.uri));
        }
        let n = usize::try_from(n).map_err(|_| invalid())?;
        if n > max {
            return Err(invalid());
        }
        let mut data = vec![0; n];
        self.socket.read_exact(&mut data).await.map_err(channel)?;
        Ok(data)
    }
}

fn block<T>(cx: &OpContext, work: impl Future<Output = Response<T>>) -> Response<T> {
    tokio::runtime::Handle::current().block_on(bounded(cx, work))
}
pub(super) fn bytes(b: &ArchiveBackend, u: &Uri, c: &OpContext) -> Response<Arc<[u8]>> {
    block(c, async { Ok(Session::start(b, u, "open_read").await?.frame(64 << 20).await?.into()) })
}
pub(super) fn stat(b: &ArchiveBackend, u: &Uri, c: &OpContext) -> Response<StatxLike> {
    block(c, async {
        let data = Session::start(b, u, "stat").await?.frame(LIMIT).await?;
        let (kind, size, mtime): (u8, Option<u64>, Option<i64>) =
            serde_json::from_slice(&data).map_err(|_| invalid())?;
        let kind = match kind {
            1 => EntryKind::Directory,
            2 => EntryKind::Special,
            3 => EntryKind::File,
            _ => return Err(invalid()),
        };
        Ok(empty_stat(kind, size, mtime))
    })
}
pub(super) fn listing(
    b: &ArchiveBackend,
    u: &Uri,
    c: &OpContext,
) -> Response<(Arc<str>, Vec<Entry>)> {
    block(c, async {
        let mut session = Session::start(b, u, "list").await?;
        let key = String::from_utf8(session.frame(LIMIT).await?).map_err(|_| invalid())?;
        let mut rows = Vec::new();
        let mut budget = 256usize << 20;
        loop {
            let frame = session.frame(LIMIT).await?;
            if frame.is_empty() {
                return Ok((key.into(), rows));
            }
            budget = budget.checked_sub(frame.len()).ok_or_else(invalid)?;
            if rows.len() as u64 >= crate::MAX_ARCHIVE_ENTRIES {
                return Err(invalid());
            }
            let (name,label,truncated,uncertain,legacy,directory,special,modified,size):Row=serde_json::from_slice(&frame).map_err(|_|invalid())?;
            rows.push(Entry {
                name: hics_fm_core::EntryName::new(name).map_err(|_| invalid())?,
                label,
                truncated,
                uncertain,
                directory,
                special,
                modified,
                size,
                encoding: if legacy { "IBM866" } else { "UTF-8" },
                original: vec![],
                uri: String::new(),
                method: None,
                encrypted: false,
            });
        }
    })
}
pub(super) fn stream(b: &ArchiveBackend, u: &Uri, c: &OpContext) -> Response<StreamSource> {
    block(c, async {
        let mut session = Session::start(b, u, "open_stream_source").await?;
        let identity: ArchiveSourceIdentity =
            serde_json::from_slice(&session.frame(LIMIT).await?).map_err(|_| invalid())?;
        if identity.member_uri != u.as_str() {
            return Err(invalid());
        }
        let evidence = StreamEvidence::new();
        Ok(StreamSource {
            logical_bytes: identity.member_size,
            identity: SourceIdentity::Archive(identity.clone()),
            reader: StreamCursor::new(Cursor {
                session: Some(session),
                identity,
                evidence: evidence.clone(),
            }),
            evidence,
        })
    })
}
struct Cursor {
    session: Option<Session>,
    identity: ArchiveSourceIdentity,
    evidence: StreamEvidence,
}
impl StreamRead for Cursor {
    fn read_next<'a>(
        &'a mut self,
        n: u32,
        cx: OpContext,
    ) -> Pin<Box<dyn Future<Output = Response<Vec<u8>>> + Send + Sync + 'a>> {
        hics_fm_vfs::boxed_request(async move {
            let mut session = self.session.take().ok_or_else(invalid)?;
            let bytes = bounded(&cx, async {
                if n == 0 || n > 1 << 20 {
                    return Err(invalid());
                }
                session.socket.write_u32(n).await.map_err(channel)?;
                session.frame(usize::try_from(n).map_err(|_| invalid())?).await
            })
            .await?;
            self.session = Some(session);
            Ok(bytes)
        })
    }
    fn finish<'a>(
        &'a mut self,
        cx: OpContext,
    ) -> Pin<Box<dyn Future<Output = Response<VerifiedSourceIdentity>> + Send + Sync + 'a>> {
        hics_fm_vfs::boxed_request(async move {
            let mut session = self.session.take().ok_or_else(invalid)?;
            let verified: VerifiedSourceIdentity = bounded(&cx, async {
                session.socket.write_u32(0).await.map_err(channel)?;
                serde_json::from_slice(&session.frame(LIMIT).await?).map_err(|_| invalid())
            })
            .await?;
            if !verified.confirms(&self.identity) {
                return Err(invalid());
            }
            cx.check()?;
            if let Some(old) = self.evidence.verified() {
                if old != verified {
                    return Err(invalid());
                }
            } else if !self.evidence.publish(verified.clone()) {
                return Err(invalid());
            }
            self.session = Some(session);
            Ok(verified)
        })
    }
}
mod worker;
pub(crate) use worker::process;

const RAR_DISABLED: i32 = -4;
const SOLID_OVER_LIMIT: i32 = -5;
fn wire_error(errno: i32, op: &'static str, uri: &Uri) -> VfsError {
    match errno {
        SOLID_OVER_LIMIT => VfsError::Unsupported { op: "solid_over_limit", scheme: "archive" },
        RAR_DISABLED => VfsError::Unsupported { op: "read_rar", scheme: "archive" },
        -1 => VfsError::Unsupported { op, scheme: "archive" },
        -2 => VfsError::Cancelled,
        -3 => VfsError::Timeout,
        0 => VfsError::InvalidInput("invalid archive entry".into()),
        code => VfsError::from_io(io::Error::from_raw_os_error(code), uri),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_refusals_survive_archive_ipc() -> Result<(), Box<dyn std::error::Error>> {
        let uri = Uri::parse("archive:///a.zip!/member")?;
        for errno in [libc::EROFS, libc::ENAMETOOLONG] {
            let original = VfsError::from_io(io::Error::from_raw_os_error(errno), &uri);
            let code = worker::wire_code(original);
            assert_eq!(code, errno);
            let (at, source) = match wire_error(code, "stat", &uri) {
                VfsError::ReadOnly { uri, source } if errno == libc::EROFS => (uri, source),
                VfsError::NameTooLong { uri, source, max: None } if errno == libc::ENAMETOOLONG => {
                    (uri, source)
                },
                other => return Err(format!("lost errno {errno}: {other}").into()),
            };
            assert_eq!(at, uri);
            assert_eq!(source.raw_os_error(), Some(errno));
        }
        Ok(())
    }
    #[test]
    fn archive_refusal_preserves_original_operation() -> Result<(), Box<dyn std::error::Error>> {
        let uri = Uri::parse("archive:///a.rar!/")?;
        for op in ["read_rar", "solid_over_limit", "list"] {
            let code = worker::wire_code(VfsError::Unsupported { op, scheme: "archive" });
            assert!(
                matches!(wire_error(code,"list",&uri),VfsError::Unsupported{op:actual,scheme:"archive"} if actual==op),
                "lost archive operation {op} for wire code {code:?}"
            );
        }
        Ok(())
    }
}
