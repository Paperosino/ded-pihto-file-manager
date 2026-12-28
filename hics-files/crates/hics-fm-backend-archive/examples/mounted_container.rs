//! Exercise the real child protocol. Only the mount record and the deliberate
//! blocked worker are synthetic. All files, PID lifetimes and result bytes are real.
use hics_fm_backend_archive::{ArchiveBackend, archive_process};
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{Follow, ListOptions, OpContext, StatSync, VfsBackend, VfsError};
use std::{
    io::Write,
    os::unix::net::UnixStream,
    process::Command,
    time::{Duration, Instant},
};
use tokio::{io::AsyncReadExt, net::UnixListener, time::timeout};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const READY: &str = "HICS_TEST_MOUNTED_ARCHIVE_READY";
fn cx() -> OpContext {
    OpContext::new(DirGeneration(1))
}
fn main() -> Result<()> {
    let ready = std::env::var_os(READY);
    if let Some(path) = &ready {
        if std::env::args_os().nth(1).as_deref()
            == Some(std::ffi::OsStr::new("--internal-hics-archive-mounted"))
        {
            let mut socket = UnixStream::connect(path)?;
            socket.write_all(&std::process::id().to_be_bytes())?;
            // No reads and no EOF until the supervisor actually kills us.
            loop {
                std::thread::park();
            }
        }
    }
    if let Some(ok) = archive_process() {
        return if ok { Ok(()) } else { Err("worker failed".into()) };
    }
    hics_fm_vfs::mounts::install_reader(|| Ok(b"1 0 0:42 / / rw - nfs4 host:/test rw\n".to_vec()));
    std::thread::Builder::new()
        .name("archive-probe".into())
        .spawn(move || -> Result<()> {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
            if let Some(path) = ready {
                return rt.block_on(stalled(path));
            }
            rt.block_on(healthy())?;
            let temp = tempfile::tempdir()?;
            if !Command::new(std::env::current_exe()?)
                .env(READY, temp.path().join("ready"))
                .status()?
                .success()
            {
                return Err("blocked archive test failed".into());
            }
            Ok(())
        })?
        .join()
        .map_err(|_| "archive probe failed")?
}
async fn stalled(path: std::ffi::OsString) -> Result<()> {
    let listener = UnixListener::bind(std::path::PathBuf::from(path))?;
    let b = ArchiveBackend::new();
    let uri = Uri::parse("archive:///missing.zip!/member")?;
    for cancel in [true, false] {
        let mut c = cx();
        c.deadline = Some(Instant::now() + Duration::from_secs(2));
        let token = c.cancellation.clone();
        let task = tokio::spawn(b.stat(&uri, Follow::NoFollow, StatSync::Refresh, c));
        let (mut socket, _) = timeout(Duration::from_secs(2), listener.accept()).await??;
        let pid = timeout(Duration::from_secs(1), socket.read_u32()).await??;
        if cancel {
            token.cancel();
        }
        let result = timeout(Duration::from_secs(3), task).await??;
        if cancel {
            assert!(matches!(result, Err(VfsError::Cancelled)));
        } else {
            assert!(matches!(result, Err(VfsError::Timeout)));
        }
        let mut buf = [0; 1];
        assert_eq!(timeout(Duration::from_secs(2), socket.read(&mut buf)).await??, 0);
        println!("PASS mounted archive blocked stat pid={pid} cancel={cancel} peer closed");
    }
    Ok(())
}
async fn healthy() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let file = temp.path().join("outer.zip");
    let mut zip = zip::ZipWriter::new(std::fs::File::create_new(&file)?);
    zip.start_file("member", zip::write::SimpleFileOptions::default())?;
    zip.write_all(b"payload")?;
    drop(zip.finish()?);
    let b = ArchiveBackend::new();
    let root = Uri::parse(&format!("archive://{}!/", file.display()))?;
    let uri = Uri::parse(&format!("{}member", root.as_str()))?;
    #[cfg(not(feature = "archive-rar"))]
    {
        let rar = temp.path().join("disabled.rar");
        std::fs::write(&rar, b"Rar!")?;
        let location = Uri::parse(&format!("archive://{}!/", rar.display()))?;
        assert!(matches!(
            b.stat(&location, Follow::NoFollow, StatSync::Refresh, cx()).await,
            Err(VfsError::Unsupported { op: "read_rar", scheme: "archive" })
        ));
    }
    let long =
        Uri::parse(&format!("archive://{}/{}!/member", temp.path().display(), "a".repeat(4096)))?;
    assert!(
        matches!(b.stat(&long,Follow::NoFollow, StatSync::Refresh,cx()).await,Err(VfsError::NameTooLong{uri,source,..}) if uri==long && source.raw_os_error()==Some(libc::ENAMETOOLONG))
    );
    let mut list = b.list(&root, ListOptions::default(), cx())?;
    let batch = list.next().await.ok_or("no archive rows")??;
    assert!(batch.complete);
    assert_eq!(batch.entries.len(), 1);
    assert_eq!(batch.entries.first().ok_or("no row")?.resolve_uri(&root)?, uri);
    list.close().await?;
    assert_eq!(b.stat(&uri, Follow::NoFollow, StatSync::Refresh, cx()).await?.size, Some(7));
    let handle = b.open_read(&uri, cx()).await?;
    assert_eq!(handle.read_at(0, 8, cx()).await?, b"payload");
    handle.close();
    let mut src = b.open_stream_source(&uri, cx()).await?;
    assert_eq!(src.reader.read_next(3, cx()).await?, b"pay");
    assert_eq!(src.reader.read_next(4, cx()).await?, b"load");
    assert!(src.evidence.verified().is_none());
    let verified = src.reader.finish(cx()).await?;
    assert_eq!(verified.verified_size, 7);
    assert_eq!(src.evidence.verified(), Some(verified));
    std::fs::rename(&file, temp.path().join("replaced"))?;
    std::fs::write(&file, b"replacement")?;
    assert!(
        matches!(src.reader.finish(cx()).await,Err(VfsError::Io{source,..}) if source.raw_os_error()==Some(libc::ESTALE))
    );
    println!("PASS mounted archive list stat read stream and stale finish");
    Ok(())
}
