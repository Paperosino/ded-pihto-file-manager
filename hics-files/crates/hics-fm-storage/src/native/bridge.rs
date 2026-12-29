//! A single explicitly selected SFTP handle is exported, never the credentials.
use super::*;
use hics_fm_vfs::mounts::lease::Root;
#[cfg(feature = "native-sftp")]
use std::path::Path;
use std::path::PathBuf;
#[cfg(feature = "native-sftp")]
use std::process::Stdio;
#[cfg(feature = "native-sftp")]
use tokio::{
    io::{AsyncSeekExt, AsyncWriteExt},
    process::Command,
};
use tokio_util::sync::CancellationToken;

pub(super) struct Bridge(CancellationToken);

enum Launch {
    Direct,
    Local { kind: String, id: String },
}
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
            .arg(mount.path())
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
        let path = mount.path().join(label);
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
                            let got = file
                                .read(data.get_mut(done..n).ok_or(std::io::ErrorKind::InvalidData)?)
                                .await?;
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
                            data.get(..usize::try_from(result).map_err(std::io::Error::other)?)
                                .ok_or(std::io::ErrorKind::InvalidData)?,
                        )
                        .await?;
                    }
                }
                Ok::<_, std::io::Error>(())
            };
            tokio::select! {_=cancel.cancelled()=>{},_=serve=>{}}
            cancel.cancel();
            drop(tx);
            match tokio::time::timeout(Duration::from_secs(2), child.wait()).await {
                Ok(Ok(_)) => {},
                Ok(Err(error)) => tracing::warn!(kind = ?error.kind(), "bridge wait failed"),
                Err(_) => {
                    if let Err(error) = child.kill().await {
                        tracing::warn!(kind = ?error.kind(), "bridge termination failed");
                    }
                },
            }
            if let Err(error) = tokio::task::spawn_blocking(move || drop(mount)).await {
                tracing::warn!(panic = error.is_panic(), "bridge cleanup task failed");
            }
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
        let Launch::Local { kind, id } = route else { return Ok(None) };
        let path = self.export_read_only(index).await?;
        let launched = tokio::task::spawn_blocking(move || {
            use gio::prelude::*;
            let app = gio::AppInfo::default_for_type(&kind, false)
                .filter(|a| a.id().as_deref() == Some(id.as_str()))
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

fn root(create: bool) -> std::io::Result<Root> {
    let base = crate::profile::paths()
        .map_err(std::io::Error::other)?
        .runtime
        .clone()
        .ok_or(std::io::ErrorKind::NotFound)?;
    Root::open(&base, rustix::process::geteuid().as_raw(), create)
}

fn marker_id(name: &str) -> Option<&str> {
    let id = name.strip_suffix(".bridge")?;
    (id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) { b == b'-' } else { b.is_ascii_hexdigit() }
        }))
    .then_some(id)
}

fn reap(dir: &Root) -> std::io::Result<()> {
    dir.sweep(1024, marker_id)
}

/// Reap empty directories left after libfuse released a dead bridge.
pub fn cleanup() {
    if let Err(error) = root(true).and_then(|dir| reap(&dir)) {
        if error.kind() != std::io::ErrorKind::NotFound {
            tracing::warn!(kind = ?error.kind(), "bridge cleanup failed");
        }
    }
}

#[cfg(feature = "native-sftp")]
fn allocate() -> std::io::Result<hics_fm_vfs::mounts::lease::PinnedLease> {
    let dir = root(true)?;
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| std::io::ErrorKind::Other)?;
    let [_, _, _, _, _, _, version, _, variant, ..] = &mut bytes;
    *version = (*version & 15) | 64;
    *variant = (*variant & 63) | 128;
    let mut id = String::new();
    for (i, b) in bytes.iter().enumerate() {
        use std::fmt::Write;
        if matches!(i, 4 | 6 | 8 | 10) {
            id.push('-');
        }
        write!(id, "{b:02x}").map_err(std::io::Error::other)?;
    }
    dir.reserve(&id, &format!("{id}.bridge"))
}

fn dispatch(label: &str, uri: &str) -> Result<Launch> {
    use gio::prelude::*;
    let (kind, _) = gio::content_type_guess(Some(label), None);
    let app = gio::AppInfo::default_for_type(&kind, false).ok_or(crate::StorageError::NoHandler)?;
    if app.supports_uris() {
        app.launch_uris(&[uri], None::<&gio::AppLaunchContext>)
            .map_err(|_| crate::StorageError::NoHandler)?;
        Ok(Launch::Direct)
    } else if app.supports_files() {
        Ok(Launch::Local {
            kind: kind.to_string(),
            id: app.id().ok_or(crate::StorageError::NoHandler)?.to_string(),
        })
    } else {
        Err(crate::StorageError::NoHandler)
    }
}

#[cfg(test)]
mod tests {
    mod lease {
        use super::super::*;
        use rustix::fs::{FlockOperation, flock};
        use std::{
            fs::{self, OpenOptions},
            os::unix::fs::{OpenOptionsExt, PermissionsExt, symlink},
        };

        fn runtime(base: &std::path::Path) -> std::io::Result<Root> {
            Root::open(base, rustix::process::geteuid().as_raw(), true)
        }

        #[test]
        fn pinned_cleanup_ignores_replaced_runtime_and_mount() -> std::io::Result<()> {
            let temp = tempfile::Builder::new()
                .permissions(fs::Permissions::from_mode(0o700))
                .tempdir()?;
            let base = temp.path();
            let id = "00000000-0000-4000-8000-000000000001";
            let marker = format!("{id}.bridge");
            let lease = runtime(base)?.reserve(id, &marker)?;
            let dir = base.join("hics-fm");
            let old = base.join("old");
            fs::rename(&dir, &old)?;
            let replacement = runtime(base)?.reserve(id, &marker)?;
            drop(lease);
            hics_fm_test_fs::assert_absent!(old.join(id));
            hics_fm_test_fs::assert_absent!(old.join(&marker));
            assert!(
                replacement.path().is_dir() && dir.join(&marker).is_file(),
                "replacement lease was changed"
            );
            fs::rename(replacement.path(), dir.join("moved"))?;
            fs::create_dir(replacement.path())?;
            drop(replacement);
            reap(&runtime(base)?)?;
            assert!(dir.join(id).is_dir() && dir.join("moved").is_dir(), "substitute was removed");
            Ok(())
        }

        #[test]
        fn sweep_refuses_redirects_and_preserves_creation_collisions() -> std::io::Result<()> {
            let temp = tempfile::Builder::new()
                .permissions(fs::Permissions::from_mode(0o700))
                .tempdir()?;
            let base = temp.path();
            let outside = tempfile::Builder::new()
                .permissions(fs::Permissions::from_mode(0o700))
                .tempdir()?;
            let dir = base.join("hics-fm");
            let id = "00000000-0000-4000-8000-000000000001";
            let marker = format!("{id}.bridge");
            symlink(outside.path(), &dir)?;
            assert!(runtime(base).is_err(), "redirected runtime opened");
            fs::remove_file(&dir)?;
            let pin = runtime(base)?;
            fs::create_dir(dir.join(id))?;
            assert!(pin.reserve(id, &marker).is_err(), "claimed foreign directory");
            hics_fm_test_fs::assert_absent!(dir.join(&marker));
            let original = outside.path().join("marker");
            drop(OpenOptions::new().write(true).create_new(true).mode(0o600).open(&original)?);
            symlink(&original, dir.join(&marker))?;
            reap(&runtime(base)?)?;
            assert!(dir.join(id).is_dir() && original.is_file(), "symlink authorized cleanup");
            assert!(dir.join(marker).is_symlink(), "marker symlink removed");
            Ok(())
        }

        #[test]
        fn sweep_keeps_locked_nonempty_and_substituted_leases() -> std::io::Result<()> {
            let root = tempfile::Builder::new()
                .permissions(fs::Permissions::from_mode(0o700))
                .tempdir()?;
            let id = "00000000-0000-4000-8000-000000000001";
            let pin = runtime(root.path())?;
            let path = root.path().join("hics-fm").join(id);
            let marker = root.path().join("hics-fm").join(format!("{id}.bridge"));
            fs::create_dir(&path)?;
            let lock = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&marker)?;
            flock(&lock, FlockOperation::NonBlockingLockExclusive)?;
            reap(&pin)?;
            assert!(path.is_dir() && marker.is_file(), "locked lease lost");
            drop(lock);
            let data = path.join("data");
            fs::write(&data, b"preserve")?;
            reap(&pin)?;
            assert_eq!(fs::read(&data)?, b"preserve");
            assert!(marker.is_file(), "nonempty mount lost marker");
            fs::remove_file(data)?;
            fs::write(&marker, b"not a marker")?;
            reap(&pin)?;
            assert!(path.is_dir(), "foreign marker allowed cleanup");
            assert_eq!(fs::read(&marker)?, b"not a marker");
            fs::write(&marker, b"")?;
            reap(&pin)?;
            hics_fm_test_fs::assert_absent!(path);
            hics_fm_test_fs::assert_absent!(marker);
            Ok(())
        }
    }
}
