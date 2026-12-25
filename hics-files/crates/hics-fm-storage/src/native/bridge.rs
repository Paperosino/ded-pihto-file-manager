//! A single explicitly selected SFTP handle is exported, never the credentials.
use super::*;
use rustix::fs::{FlockOperation, flock};
#[cfg(feature = "native-sftp")]
use std::process::Stdio;
use std::{
    fs::{self, File, OpenOptions},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};
#[cfg(feature = "native-sftp")]
use tokio::{
    io::{AsyncSeekExt, AsyncWriteExt},
    process::Command,
};
use tokio_util::sync::CancellationToken;

fn private(dir: &Path) -> std::io::Result<()> {
    let meta = dir.symlink_metadata()?;
    if !meta.is_dir()
        || meta.uid() != rustix::process::geteuid().as_raw()
        || meta.mode() & 0o077 != 0
    {
        return Err(std::io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}
fn root() -> std::io::Result<PathBuf> {
    let base = crate::profile::paths()
        .map_err(std::io::Error::other)?
        .runtime
        .clone()
        .ok_or(std::io::ErrorKind::NotFound)?;
    if !base.is_absolute() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    private(&base)?;
    let dir = base.join("hics-fm");
    if let Err(e) = fs::DirBuilder::new().mode(0o700).create(&dir) {
        if e.kind() != std::io::ErrorKind::AlreadyExists {
            return Err(e);
        }
    }
    private(&dir)?;
    Ok(dir)
}
struct Mount {
    path: PathBuf,
    marker: PathBuf,
    _lock: File,
}
impl Drop for Mount {
    fn drop(&mut self) {
        // Never traverse, force-unmount, or remove contents. A live mount is EBUSY.
        match fs::remove_dir(&self.path) {
            Ok(()) => {},
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {},
            Err(_) => return,
        }
        let _ = fs::remove_file(&self.marker);
    }
}
fn reap(dir: &Path) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)?.take(1024).flatten() {
        let marker = entry.path();
        let Some(id) =
            marker.file_name().and_then(|s| s.to_str()).and_then(|s| s.strip_suffix(".bridge"))
        else {
            continue;
        };
        if id.len() != 36
            || !id.bytes().enumerate().all(|(i, b)| {
                if matches!(i, 8 | 13 | 18 | 23) { b == b'-' } else { b.is_ascii_hexdigit() }
            })
        {
            continue;
        }
        if !entry.file_type()?.is_file() {
            continue;
        }
        let Ok(lock) = OpenOptions::new()
            .read(true)
            .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
            .open(&marker)
        else {
            continue;
        };
        if flock(&lock, FlockOperation::NonBlockingLockExclusive).is_ok() {
            let path = dir.join(id);
            drop(Mount { path, marker, _lock: lock });
        }
    }
    Ok(())
}
/// Reap empty directories left after libfuse released a dead bridge.
pub fn cleanup() {
    if let Ok(dir) = root() {
        let _ = reap(&dir);
    }
}
#[cfg(feature = "native-sftp")]
fn allocate() -> std::io::Result<Mount> {
    let dir = root()?;
    let mut bytes = getrandom::u64().map_err(|_| std::io::ErrorKind::Other)?.to_be_bytes().to_vec();
    bytes.extend(getrandom::u64().map_err(|_| std::io::ErrorKind::Other)?.to_be_bytes());
    bytes[6] = (bytes[6] & 15) | 64;
    bytes[8] = (bytes[8] & 63) | 128;
    let mut id = String::new();
    for (i, b) in bytes.iter().enumerate() {
        use std::fmt::Write;
        if matches!(i, 4 | 6 | 8 | 10) {
            id.push('-');
        }
        write!(id, "{b:02x}").map_err(std::io::Error::other)?;
    }
    let path = dir.join(&id);
    let marker = dir.join(format!("{id}.bridge"));
    let lock = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&marker)?;
    flock(&lock, FlockOperation::NonBlockingLockExclusive)?;
    if !marker.exists() {
        return Err(std::io::ErrorKind::Interrupted.into());
    }
    fs::DirBuilder::new().mode(0o700).create(&path)?;
    Ok(Mount { path, marker, _lock: lock })
}

pub(super) struct Bridge(CancellationToken);
impl Drop for Bridge {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

impl Browser {
    /// Stop the current export without disconnecting the remote browser.
    pub fn release_export(&mut self) {
        self.bridge = None;
    }

    /// Resolve on idle expiry, disconnect or helper failure.
    pub fn export_ended(
        &self,
    ) -> impl std::future::Future<Output = ()> + Send + Sync + 'static + use<> {
        let end = self.bridge.as_ref().map(|bridge| bridge.0.clone());
        async move {
            if let Some(end) = end {
                end.cancelled().await;
            }
        }
    }

    /// Return the path of a read-only single-file view until disconnect or idle expiry.
    /// # Errors: returns an error when the operation fails.
    #[cfg(feature = "native-sftp")]
    pub async fn export_read_only(&mut self, index: i32) -> Result<PathBuf> {
        let Transport::Sftp { session, .. } = &self.transport else {
            return Err(crate::StorageError::Unsupported);
        };
        let row = self
            .entries
            .get(usize::try_from(index).map_err(|_| crate::StorageError::Invalid)?)
            .filter(|v| !v.directory)
            .ok_or(crate::StorageError::Invalid)?;
        let label = row.label.clone();
        let len = u8::try_from(label.len()).map_err(|_| crate::StorageError::Invalid)?;
        if !valid_name(&label) {
            return Err(crate::StorageError::Invalid);
        }
        let mut file = session
            .open(decode(row.url.path())?)
            .await
            .map_err(|_| crate::StorageError::Connection)?;
        let (mount, exe) = tokio::task::spawn_blocking(|| {
            let exe = std::env::current_exe()?.with_file_name("hics-fm-fuse");
            if !Path::new("/usr/bin/fusermount3").is_file() || !exe.is_file() {
                return Err(std::io::ErrorKind::NotFound.into());
            }
            Ok::<_, std::io::Error>((allocate()?, exe))
        })
        .await
        .map_err(|_| crate::StorageError::BridgeUnavailable)?
        .map_err(|_| crate::StorageError::BridgeUnavailable)?;
        let mut child = Command::new(exe)
            .arg(&mount.path)
            .env_clear()
            .env("PATH", "/usr/bin")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| crate::StorageError::BridgeUnavailable)?;
        let mut tx = child.stdin.take().ok_or(crate::StorageError::BridgeUnavailable)?;
        let mut rx = child.stdout.take().ok_or(crate::StorageError::BridgeUnavailable)?;
        tx.write_u8(len).await.map_err(|_| crate::StorageError::BridgeUnavailable)?;
        tx.write_all(label.as_bytes()).await.map_err(|_| crate::StorageError::BridgeUnavailable)?;
        if !matches!(tokio::time::timeout(Duration::from_secs(5), rx.read_u8()).await, Ok(Ok(b'R')))
        {
            return Err(crate::StorageError::BridgeUnavailable);
        }
        let path = mount.path.join(label);
        let cancel = CancellationToken::new();
        self.bridge = Some(Bridge(cancel.clone()));
        hics_fm_vfs::spawner::track_service(async move {
            let serve = async {
                let mut data = [0u8; 32768];
                loop {
                    let offset = rx.read_u64_le().await?;
                    let n =
                        usize::try_from(rx.read_u64_le().await?).map_err(std::io::Error::other)?;
                    if n > data.len() {
                        break;
                    }
                    let request = async {
                        if n == 0 {
                            let size = file
                                .metadata()
                                .await
                                .map_err(std::io::Error::other)?
                                .size
                                .ok_or(std::io::ErrorKind::InvalidData)?;
                            return i64::try_from(size).map_err(std::io::Error::other);
                        }
                        file.seek(std::io::SeekFrom::Start(offset)).await?;
                        let mut done = 0;
                        while done < n {
                            let got = file.read(&mut data[done..n]).await?;
                            if got == 0 {
                                break;
                            }
                            done += got;
                        }
                        i64::try_from(done).map_err(std::io::Error::other)
                    };
                    let budget = Duration::from_secs(if n == 0 { 4 } else { 19 });
                    let started = std::time::Instant::now();
                    let result = tokio::time::timeout(budget, request)
                        .await
                        .ok()
                        .and_then(std::result::Result::ok)
                        .unwrap_or(-1);
                    crate::metrics::bridge(n > 0, started.elapsed());
                    tx.write_i64_le(result).await?;
                    if result < 0 {
                        break;
                    }
                    if n > 0 {
                        tx.write_all(
                            &data[..usize::try_from(result).map_err(std::io::Error::other)?],
                        )
                        .await?;
                    }
                }
                Ok::<_, std::io::Error>(())
            };
            tokio::select! {_=cancel.cancelled()=>{},_=serve=>{}}
            cancel.cancel();
            drop(tx);
            if tokio::time::timeout(Duration::from_secs(2), child.wait()).await.is_err() {
                let _ = child.kill().await;
            }
            let _ = tokio::task::spawn_blocking(move || drop(mount)).await;
        });
        Ok(path)
    }
}

#[cfg(not(feature = "native-sftp"))]
impl Browser {
    /// # Errors: returns an error when the operation fails.
    /// No native handle is available in a GVfs-only SFTP build.
    pub async fn export_read_only(&mut self, _index: i32) -> Result<PathBuf> {
        Err(crate::StorageError::Unsupported)
    }
}

enum Launch {
    Direct,
    Local(String),
}

fn dispatch(label: &str, uri: &str) -> Result<Launch> {
    use gio::prelude::*;
    let (kind, _) = gio::content_type_guess(Some(label), &[]);
    let app = gio::AppInfo::default_for_type(&kind, false).ok_or(crate::StorageError::NoHandler)?;
    if app.supports_uris() {
        app.launch_uris(&[uri], None::<&gio::AppLaunchContext>)
            .map_err(|_| crate::StorageError::NoHandler)?;
        Ok(Launch::Direct)
    } else if app.supports_files() {
        Ok(Launch::Local(app.id().ok_or(crate::StorageError::NoHandler)?.to_string()))
    } else {
        Err(crate::StorageError::NoHandler)
    }
}

impl Browser {
    /// # Errors: returns an error when the operation fails.
    /// Open the selected SFTP file with its MIME handler. Only local-only
    /// handlers need the short-lived read-only export.
    pub async fn open_external(&mut self, index: i32) -> Result<Option<PathBuf>> {
        let entry = self
            .entries
            .get(usize::try_from(index).map_err(|_| crate::StorageError::Invalid)?)
            .filter(|e| !e.directory && e.url.scheme() == "sftp" && valid_name(&e.label))
            .ok_or(crate::StorageError::Invalid)?;
        let uri = entry.url.to_string();
        crate::address(&uri)?;
        let label = entry.label.clone();
        let route = tokio::task::spawn_blocking(move || dispatch(&label, &uri))
            .await
            .map_err(|_| crate::StorageError::NoHandler)??;
        let Launch::Local(id) = route else { return Ok(None) };
        let path = self.export_read_only(index).await?;
        let launched = tokio::task::spawn_blocking(move || {
            use gio::prelude::*;
            let app = gio::DesktopAppInfo::new(&id)
                .filter(|a| a.supports_files() && !a.supports_uris())
                .ok_or(crate::StorageError::NoHandler)?;
            app.launch(&[gio::File::for_path(&path)], None::<&gio::AppLaunchContext>)
                .map_err(|_| crate::StorageError::NoHandler)?;
            Ok(path)
        })
        .await
        .unwrap_or(Err(crate::StorageError::NoHandler));
        if launched.is_err() {
            self.release_export();
        }
        launched.map(Some)
    }
}
