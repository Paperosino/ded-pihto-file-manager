//! Creation never replaces. Explicit changes to existing DAV files require a strong validator. Local files become visible with one no-clobber link.
//! A failed remote publication can leave an identifiable staging file.
use super::*;
#[cfg(feature = "native-sftp")]
use russh_sftp::protocol::OpenFlags;
use rustix::fs::{AtFlags, Mode, OFlags, ResolveFlags, openat2};
use std::{
    fs::{File, Metadata},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};

mod backoff;
mod locking;
#[cfg(feature = "native-sftp")]
mod recovery;
#[cfg(feature = "native-sftp")]
mod rename_sftp;
#[cfg(feature = "native-sftp")]
mod send_sftp;
pub(super) mod suffix;
mod upload;
use suffix::validate_suffix;
pub(super) use upload::Attempts;

const CHUNK: usize = 32768;

/// # Errors: returns an error when the operation fails.
pub(super) fn local_path(uri: &str) -> Result<PathBuf> {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let value = hics_fm_core::Uri::parse(uri).map_err(|_| crate::StorageError::Invalid)?;
    Ok(PathBuf::from(OsStr::from_bytes(value.local_bytes())))
}
fn pin(path: &Path, dir: bool) -> Result<File> {
    let flags = OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::RDONLY;
    let flags = if dir { flags | OFlags::DIRECTORY } else { flags };
    let file =
        hics_fm_vfs::resolution::endpoint(path, flags).map_err(|_| crate::StorageError::Local)?;
    let m = file.metadata().map_err(|_| crate::StorageError::Local)?;
    if !dir && !m.is_file() {
        return Err(crate::StorageError::Local);
    }
    Ok(file)
}
pub(super) fn identity(m: &Metadata) -> (u64, u64, u64, i64, i64) {
    (m.dev(), m.ino(), m.len(), m.ctime(), m.ctime_nsec())
}
mod destination;
use destination::target;

fn stage(base: &Url) -> Result<Url> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| crate::StorageError::Local)?;
    let nonce = u128::from_le_bytes(bytes);
    // Nextcloud exposes virtual .part paths even before creation.
    let suffix = if base.scheme() == "https" { "upload" } else { "part" };
    target(base, &format!(".hics-{nonce:032x}.{suffix}"))
}
/// # Errors: returns an error when the operation fails.
/// Copy a bounded stream using the conservative SFTP packet size.
pub async fn pump(
    mut reader: impl AsyncRead + Unpin,
    mut writer: impl AsyncWrite + Unpin,
) -> Result<u64> {
    let mut buf = vec![0; CHUNK];
    let mut sum = 0;
    loop {
        let len = reader.read(&mut buf).await.map_err(|_| crate::StorageError::Connection)?;
        if len == 0 {
            break;
        }
        writer
            .write_all(buf.get(..len).ok_or(crate::StorageError::Transfer)?)
            .await
            .map_err(|_| crate::StorageError::Transfer)?;
        sum += len as u64;
    }
    writer.flush().await.map_err(|_| crate::StorageError::Transfer)?;
    Ok(sum)
}

fn publish(parent: &File, expected: &Path, file: &File, name: &str) -> Result<()> {
    let a = parent.metadata().map_err(|_| crate::StorageError::Local)?;
    let b = pin(expected, true)?.metadata().map_err(|_| crate::StorageError::Local)?;
    if (a.dev(), a.ino()) != (b.dev(), b.ino()) {
        return Err(crate::StorageError::Changed);
    }
    hics_fm_vfs::resolution::link_anonymous(file, parent, name.as_bytes()).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            crate::StorageError::Exists
        } else {
            crate::StorageError::Local
        }
    })?;
    parent.sync_all().map_err(|_| crate::StorageError::Unconfirmed)
}

impl Browser {
    /// # Errors: returns an error when the operation fails.
    /// Copy a listed file into a local directory without replacing an existing name.
    pub async fn download(&mut self, index: i32, folder: &str) -> Result<()> {
        self.download_reporting(index, folder, || {}).await
    }

    /// # Errors: returns an error when the operation fails.
    /// Notify the caller before each attempt to restore an interrupted download.
    pub async fn download_reporting(
        &mut self,
        index: i32,
        folder: &str,
        retry: impl FnMut() + Send,
    ) -> Result<()> {
        self.download_observing(index, folder, retry, |_, _| {}).await
    }

    /// # Errors: returns an error when the operation fails.
    /// Report bytes accepted by the local stage while importing a camera object.
    pub async fn download_observing(
        &mut self,
        index: i32,
        folder: &str,
        mut retry: impl FnMut() + Send,
        mut report: impl FnMut(u64, u64) + Send,
    ) -> Result<()> {
        let row = self
            .entries
            .get(usize::try_from(index).map_err(|_| crate::StorageError::Invalid)?)
            .filter(|r| !r.directory)
            .ok_or(crate::StorageError::Changed)?;
        let path = local_path(folder)?;
        let (parent, stage) = tokio::time::timeout(
            std::time::Duration::from_secs(10),
            tokio::task::spawn_blocking(move || {
                let parent = pin(&path, true)?;
                let stage = hics_fm_vfs::resolution::retry(|| {
                    openat2(
                        &parent,
                        ".",
                        OFlags::TMPFILE | OFlags::RDWR | OFlags::CLOEXEC,
                        Mode::RUSR | Mode::WUSR,
                        ResolveFlags::BENEATH
                            | ResolveFlags::NO_MAGICLINKS
                            | ResolveFlags::NO_SYMLINKS,
                    )
                })
                .map_err(|_| crate::StorageError::Local)?;
                Ok::<_, crate::StorageError>((parent, File::from(stage)))
            }),
        )
        .await
        .map_err(|_| crate::StorageError::Local)?
        .map_err(|_| crate::StorageError::Local)??;
        let mut out = tokio::fs::File::from_std(stage);
        match &mut self.transport {
            Transport::Camera(session) => session.download(index, &mut out, &mut report).await?,
            Transport::S3(store) => s3::read(store, row, &mut out, false, &self.ranges).await?,
            Transport::Ftp(login) => {
                let file = login.read(row, out.into_std().await, false).await?;
                out = tokio::fs::File::from_std(file);
            },
            Transport::Smb { user, password } => {
                smb::run(&row.url, user, password, "download", &mut out).await?
            },
            Transport::Dav { client, user, password } => {
                download_dav(&self.ranges, client, user, password, row, &mut retry, &mut out)
                    .await?;
            },
            #[cfg(feature = "native-sftp")]
            Transport::Sftp { connection, session, login } => {
                recovery::download(connection, session, login, row, &mut retry, &mut out).await?;
            },
        }
        out.flush().await.map_err(|_| crate::StorageError::Local)?;
        out.sync_all().await.map_err(|_| crate::StorageError::Local)?;
        let file = out.into_std().await;
        let name = row.label.clone();
        let path = local_path(folder)?;
        tokio::time::timeout(
            std::time::Duration::from_secs(10),
            tokio::task::spawn_blocking(move || publish(&parent, &path, &file, &name)),
        )
        .await
        .map_err(|_| crate::StorageError::Unconfirmed)?
        .map_err(|_| crate::StorageError::Unconfirmed)?
    }

    fn file_entry(&self, index: i32) -> Result<&Entry> {
        self.entries
            .get(usize::try_from(index).map_err(|_| crate::StorageError::Invalid)?)
            .filter(|row| !row.directory)
            .ok_or(crate::StorageError::Changed)
    }

    /// # Errors: returns an error when the operation fails.
    /// Capture the selected SMB file version before showing a confirmation.
    pub async fn prepare_smb_change(&mut self, action: &str, index: i32, name: &str) -> Result<()> {
        self.smb_pending = None;
        let Transport::Smb { user, password } = &self.transport else {
            return Err(crate::StorageError::Invalid);
        };
        let row = self.file_entry(index)?;
        if row.label != name || !matches!(action, "replace" | "delete") {
            return Err(crate::StorageError::Changed);
        }
        let mut data = Vec::new();
        smb::run(&row.url, user, password, "inspect", &mut data).await?;
        let version = serde_json::from_slice(&data).map_err(|_| crate::StorageError::Changed)?;
        self.smb_pending = Some((row.url.clone(), action.to_owned(), version));
        Ok(())
    }

    /// The UI must explicitly confirm the name and action against this listing.
    async fn change_existing(
        &mut self,
        action: &str,
        index: i32,
        source: &str,
        name: &str,
        expected: Option<hics_fm_vfs::LocalIdentity>,
    ) -> Result<()> {
        let pending = self.smb_pending.take();
        let row = self.file_entry(index)?;
        if let Transport::Smb { user, password } = &self.transport {
            let (url, confirmed, version) = pending.ok_or(crate::StorageError::Changed)?;
            if row.label != name || row.url != url || confirmed != action {
                return Err(crate::StorageError::Changed);
            }
            let mut sink = tokio::io::sink();
            if action == "delete" {
                return smb::request(
                    &url,
                    user,
                    password,
                    json!({"delete":version}),
                    None,
                    &mut sink,
                )
                .await;
            }
            let (mut src, stamp) = open_source(source, expected).await?;
            return smb::request(
                &url,
                user,
                password,
                json!({"replace":version,"length":stamp.2}),
                Some((&mut src, stamp)),
                &mut sink,
            )
            .await;
        }
        let Transport::Dav { client, user, password } = &self.transport else {
            return Err(crate::StorageError::Invalid);
        };
        if row.label != name {
            return Err(crate::StorageError::Changed);
        }
        let tag = row.change_tag().ok_or(crate::StorageError::Changed)?;
        let request = match action {
            "delete" => client.delete(row.url.clone()),
            "replace" => {
                let (mut src, stamp) = open_source(source, expected).await?;
                // Finish reading and validating the entire source before touching the remote file.
                let snapshot = tokio::time::timeout(
                    std::time::Duration::from_secs(10),
                    tokio::task::spawn_blocking(|| {
                        let root = &crate::profile::paths().map_err(std::io::Error::other)?.cache;
                        if !root.is_absolute() {
                            return Err(std::io::Error::other("cache"));
                        }
                        std::fs::create_dir_all(root)?;
                        tempfile::tempfile_in(root)
                    }),
                )
                .await
                .map_err(|_| crate::StorageError::Local)?
                .map_err(|_| crate::StorageError::Local)?
                .map_err(|_| crate::StorageError::Local)?;
                let mut snapshot = tokio::fs::File::from_std(snapshot);
                use tokio::io::AsyncSeekExt;
                if pump((&mut src).take(stamp.2), &mut snapshot).await? != stamp.2
                    || identity(&src.metadata().await.map_err(|_| crate::StorageError::Local)?)
                        != stamp
                {
                    return Err(crate::StorageError::Changed);
                }
                snapshot.rewind().await.map_err(|_| crate::StorageError::Local)?;
                client.put(row.url.clone()).header("Content-Length", stamp.2).body(upload::body(
                    snapshot,
                    stamp.2,
                    self.ranges.link(),
                ))
            },
            _ => return Err(crate::StorageError::Invalid),
        };
        let lease = if action == "replace" {
            locking::acquire(client, &row.url, user, password, tag, &self.host_lease).await?
        } else {
            None
        };
        let request = if let Some(l) = &lease { l.apply(request) } else { request };
        let result = send(request.header("If-Match", tag), user, password).await;
        let released = if let Some(l) = lease { l.release().await } else { Ok(()) };
        let response = result.map_err(|e| match e {
            crate::StorageError::SignIn
            | crate::StorageError::Locked
            | crate::StorageError::NoSpace => e,
            crate::StorageError::MissingFolder => crate::StorageError::Changed,
            _ => crate::StorageError::Unconfirmed,
        })?;
        match response.status().as_u16() {
            200 | 204 => released,
            412 => Err(crate::protocol::status("HTTP", 412, crate::StorageError::Changed)),
            _ => Err(crate::StorageError::Unconfirmed),
        }
    }

    /// # Errors: returns an error when the operation fails.
    /// Create a file from a local URI, duplicate a listed file or create a directory.
    /// On success return the refreshed listing, never optimistically append a row.
    pub async fn create(
        &mut self,
        action: &str,
        index: i32,
        source: &str,
        name: &str,
        expected: Option<hics_fm_vfs::LocalIdentity>,
    ) -> Result<Value> {
        self.create_reporting(action, index, source, name, expected, |_| {}).await
    }

    /// # Errors: returns an error when the operation fails.
    /// The callback reports one-based reconnection attempts, never a successful write.
    pub async fn create_reporting(
        &mut self,
        action: &str,
        index: i32,
        source: &str,
        name: &str,
        expected: Option<hics_fm_vfs::LocalIdentity>,
        mut report: impl FnMut(usize) + Send,
    ) -> Result<Value> {
        self.ensure_live().await?;
        let base = self.stack.last().ok_or(crate::StorageError::Changed)?.clone();
        if let Transport::S3(store) = &self.transport {
            if !matches!(action, "rename" | "upload") || self.profile.1.is_empty() {
                return Err(crate::StorageError::Unsupported);
            }
            if self.entries.iter().any(|r| r.label == name) {
                return Err(crate::StorageError::Exists);
            }
            let dest = target(&base, name)?;
            if action == "upload" {
                let (file, stamp) = open_source(source, expected).await?;
                let mut attempts = Attempts::new(&mut report);
                attempts.link = self.ranges.link();
                Box::pin(s3::upload(store, &dest, file, stamp, &mut attempts, &self.host_lease))
                    .await?;
            } else {
                s3::rename(store, self.file_entry(index)?, &dest).await?;
            }
            return self.reload(base).await;
        }
        if matches!(self.transport, Transport::Camera(_)) {
            return Err(crate::StorageError::Unsupported);
        }
        let dest = target(&base, name)?;
        #[cfg(feature = "native-sftp")]
        if matches!(action, "rename" | "renameReplace")
            && matches!(self.transport, Transport::Sftp { .. })
        {
            let backup =
                rename_sftp::rename(self, index, &dest, name, action == "renameReplace").await?;
            let mut listing = self.reload(base).await.map_err(|_| {
                if backup.is_some() {
                    crate::StorageError::SftpRecovery
                } else {
                    crate::StorageError::Unconfirmed
                }
            })?;
            if let Some(label) = backup {
                listing
                    .as_object_mut()
                    .ok_or(crate::StorageError::SftpRecovery)?
                    .insert("backup".into(), json!(label));
            }
            return Ok(listing);
        }
        if matches!(action, "replace" | "delete") {
            self.change_existing(action, index, source, name, expected).await?;
            let listing = self.reload(base).await?;
            if matches!(self.transport, Transport::Smb { .. }) {
                let present = self.entries.iter().find(|e| e.label == name);
                if (action == "delete" && present.is_some())
                    || (action == "replace" && present.is_none_or(|e| e.directory))
                {
                    return Err(crate::StorageError::Unconfirmed);
                }
            }
            return Ok(listing);
        }
        self.smb_pending = None;
        let insensitive = matches!(self.transport, Transport::Smb { .. });
        let folded = name.to_lowercase();
        if self
            .entries
            .iter()
            .any(|e| e.label == name || (insensitive && e.label.to_lowercase() == folded))
        {
            return Err(crate::StorageError::Exists);
        }
        match action {
            "folder" => {
                match &self.transport {
                    Transport::Smb { user, password } => {
                        smb::run(&dest, user, password, "folder", &mut tokio::io::sink()).await?
                    },
                    Transport::Camera(_) | Transport::S3(_) | Transport::Ftp(_) => {
                        return Err(crate::StorageError::Unsupported);
                    },
                    Transport::Dav { client, user, password } => {
                        let method = reqwest::Method::from_bytes(b"MKCOL")
                            .map_err(|_| crate::StorageError::Invalid)?;
                        created(
                            send(
                                client.request(method, dest).header("If-None-Match", "*"),
                                user,
                                password,
                            )
                            .await?,
                        )?;
                    },
                    #[cfg(feature = "native-sftp")]
                    Transport::Sftp { session, .. } => session
                        .create_dir(decode(dest.path())?)
                        .await
                        .map_err(|e| crate::protocol::sftp(e, crate::StorageError::Transfer))?,
                }
            },
            "upload" => {
                let (mut src, before) = open_source(source, expected).await?;
                if let Transport::Smb { user, password } = &self.transport {
                    smb::upload(&dest, user, password, &mut src, before).await?;
                    let value = self.reload(base).await?;
                    if !self.entries.iter().any(|e| !e.directory && e.label == name) {
                        return Err(crate::StorageError::Unconfirmed);
                    }
                    return Ok(value);
                }
                if let Transport::Ftp(login) = &self.transport {
                    // STOR has no exclusive-create or compare-and-swap primitive.
                    let mut id = [0; 16];
                    getrandom::fill(&mut id).map_err(|_| crate::StorageError::Local)?;
                    let saved = format!("{:032x}-{name}", u128::from_le_bytes(id));
                    if saved.len() > 255 {
                        return Err(crate::StorageError::Invalid);
                    }
                    login
                        .store(
                            &base,
                            &saved,
                            src.try_clone()
                                .await
                                .map_err(|_| crate::StorageError::Local)?
                                .into_std()
                                .await,
                            before.2,
                        )
                        .await?;
                    if identity(
                        &src.metadata().await.map_err(|_| crate::StorageError::FtpInterrupted)?,
                    ) != before
                    {
                        return Err(crate::StorageError::FtpInterrupted);
                    }
                    let value = self.reload(base).await?;
                    if !self.entries.iter().any(|e| !e.directory && e.label == saved) {
                        return Err(crate::StorageError::Unconfirmed);
                    }
                    return Ok(value);
                }
                let tmp = stage(&base)?;
                let tag;
                let mut cleanup = None;
                let mut retries = upload::Attempts::new(&mut report);
                retries.link = self.ranges.link();
                match &self.transport {
                    Transport::Camera(_)
                    | Transport::S3(_)
                    | Transport::Ftp(_)
                    | Transport::Smb { .. } => {
                        return Err(crate::StorageError::Unsupported);
                    },
                    Transport::Dav { client, user, password } => {
                        tag = upload::stage_file(
                            client,
                            user,
                            password,
                            &tmp,
                            &mut src,
                            before,
                            &mut retries,
                        )
                        .await?;
                        if let Some(version) = tag.as_deref() {
                            cleanup = Some(upload::Cleanup::new(
                                client.delete(tmp.clone()).header("If-Match", version),
                                user,
                                password,
                            ));
                        }
                    },
                    #[cfg(feature = "native-sftp")]
                    Transport::Sftp { .. } => {
                        send_sftp::publish(
                            &mut self.transport,
                            &tmp,
                            &dest,
                            src,
                            before,
                            &mut retries,
                        )
                        .await?;
                        return self.reload(base).await;
                    },
                }
                let result = match src.metadata().await {
                    Ok(stat) if identity(&stat) == before => {
                        self.finalize(&tmp, &dest, tag.as_deref()).await
                    },
                    _ => Err(crate::StorageError::Changed),
                };
                if let Some(guard) = cleanup {
                    guard.finish(result).await?;
                } else {
                    result?;
                }
            },
            "copy" => {
                let row = self.file_entry(index)?;
                match &self.transport {
                    Transport::Camera(_)
                    | Transport::S3(_)
                    | Transport::Ftp(_)
                    | Transport::Smb { .. } => {
                        return Err(crate::StorageError::Unsupported);
                    },
                    Transport::Dav { client, user, password } => {
                        let request = client
                            .request(
                                reqwest::Method::from_bytes(b"COPY")
                                    .map_err(|_| crate::StorageError::Invalid)?,
                                row.url.clone(),
                            )
                            .header("Destination", dest.as_str())
                            .header("Overwrite", "F")
                            .header("Depth", "0");
                        let request = conditional(request, row.etag.as_deref());
                        created(send(request, user, password).await?)?;
                    },
                    #[cfg(feature = "native-sftp")]
                    Transport::Sftp { session, .. } => {
                        let mut file =
                            session.open(decode(row.url.path())?).await.map_err(|e| {
                                crate::protocol::sftp(e, crate::StorageError::Connection)
                            })?;
                        let before =
                            file.metadata().await.map_err(|_| crate::StorageError::Connection)?;
                        let tmp = stage(&base)?;
                        write_sftp(
                            session,
                            &tmp,
                            &mut file,
                            before.size.ok_or(crate::StorageError::Changed)?,
                        )
                        .await?;
                        let after =
                            file.metadata().await.map_err(|_| crate::StorageError::Transfer)?;
                        if before.size != after.size || before.mtime != after.mtime {
                            return Err(crate::StorageError::Transfer);
                        }
                        self.finalize(&tmp, &dest, None).await?;
                    },
                }
            },
            _ => return Err(crate::StorageError::Invalid),
        }
        self.reload(base).await
    }
    async fn reload(&mut self, base: Url) -> Result<Value> {
        let mut value = self.list(base).await.map_err(|_| crate::StorageError::Unconfirmed)?;
        self.stack.pop();
        value
            .as_object_mut()
            .ok_or(crate::StorageError::Unconfirmed)?
            .insert("back".into(), json!(self.stack.len() > 1));
        Ok(value)
    }
    async fn finalize(&self, tmp: &Url, dest: &Url, tag: Option<&str>) -> Result<()> {
        match &self.transport {
            Transport::Camera(_) | Transport::S3(_) | Transport::Ftp(_) | Transport::Smb { .. } => {
                Err(crate::StorageError::Unsupported)
            },
            Transport::Dav { client, user, password } => {
                let request = client
                    .request(
                        reqwest::Method::from_bytes(b"MOVE")
                            .map_err(|_| crate::StorageError::Invalid)?,
                        tmp.clone(),
                    )
                    .header("Destination", dest.as_str())
                    .header("Overwrite", "F");
                let reply =
                    send(conditional(request, tag), user, password).await.map_err(|e| match e {
                        crate::StorageError::Locked
                        | crate::StorageError::NoSpace
                        | crate::StorageError::SignIn => e,
                        _ => crate::StorageError::Unconfirmed,
                    })?;
                if tag.is_some() && reply.status().as_u16() == 412 {
                    return Err(crate::StorageError::Changed);
                }
                created(reply)
            },
            #[cfg(feature = "native-sftp")]
            Transport::Sftp { session, .. } => session
                .rename(decode(tmp.path())?, decode(dest.path())?)
                .await
                .map_err(|e| crate::protocol::sftp(e, crate::StorageError::Unconfirmed)),
        }
    }
}
pub(super) type Stamp = (u64, u64, u64, i64, i64);
/// # Errors: returns an error when the operation fails.
pub(super) async fn open_source(
    source: &str,
    expected: Option<hics_fm_vfs::LocalIdentity>,
) -> Result<(tokio::fs::File, Stamp)> {
    let path = local_path(source)?;
    let (file, before) = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        tokio::task::spawn_blocking(move || {
            let file = pin(&path, false)?;
            if let Some(id) = expected {
                use rustix::fs::{StatxFlags, statx};
                let stat = statx(
                    &file,
                    "",
                    AtFlags::EMPTY_PATH,
                    StatxFlags::INO
                        | StatxFlags::from_bits_retain(hics_fm_vfs::UNIQUE_MOUNT_MASK)
                        | StatxFlags::BTIME,
                )
                .map_err(|_| crate::StorageError::Changed)?;
                if stat.stx_dev_major != id.device_major
                    || stat.stx_dev_minor != id.device_minor
                    || stat.stx_ino != id.inode
                    || id.mount_id.is_some_and(|n| {
                        stat.stx_mask & hics_fm_vfs::UNIQUE_MOUNT_MASK == 0 || n != stat.stx_mnt_id
                    })
                    || id
                        .birth
                        .is_some_and(|b| b != (stat.stx_btime.tv_sec, stat.stx_btime.tv_nsec))
                {
                    return Err(crate::StorageError::Changed);
                }
            }
            let stamp = identity(&file.metadata().map_err(|_| crate::StorageError::Local)?);
            Ok::<_, crate::StorageError>((file, stamp))
        }),
    )
    .await
    .map_err(|_| crate::StorageError::Local)?
    .map_err(|_| crate::StorageError::Local)??;
    let src = tokio::fs::File::from_std(file);

    Ok((src, before))
}
fn created(reply: reqwest::Response) -> Result<()> {
    match reply.status().as_u16() {
        201 => Ok(()),
        412 | 405 => Err(crate::StorageError::Exists),
        _ => Err(crate::StorageError::Unconfirmed),
    }
}
#[cfg(feature = "native-sftp")]
async fn write_sftp(
    session: &SftpSession,
    tmp: &Url,
    source: impl AsyncRead + Unpin,
    size: u64,
) -> Result<()> {
    let mut file = session
        .open_with_flags(
            decode(tmp.path())?,
            OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUDE,
        )
        .await
        .map_err(|e| crate::protocol::sftp(e, crate::StorageError::Transfer))?;
    if pump(source.take(size), &mut file).await.map_err(|_| crate::StorageError::Transfer)? != size
    {
        return Err(crate::StorageError::Transfer);
    }
    file.shutdown().await.map_err(|_| crate::StorageError::Transfer)
}

async fn download_dav(
    flow: &flow::Flow,
    client: &Client,
    user: &str,
    password: &str,
    row: &Entry,
    retry: &mut (dyn FnMut() + Send),
    out: &mut tokio::fs::File,
) -> Result<()> {
    use tokio::io::AsyncSeekExt;
    let request = || {
        conditional(client.get(row.url.clone()), row.etag.as_deref())
            .header("Accept-Encoding", "identity")
    };
    let mut probe = send(request().header("Range", "bytes=0-0"), user, password).await?;
    let mut offset = 0_u64;
    let mut total = None;
    let initial = match probe.status().as_u16() {
        200 => Some(probe),
        // Nextcloud 31 can return the entire representation for bytes=0-0.
        206 if probe.content_length().is_some_and(|len| len > 1) => {
            total = probe.content_length();
            validate_suffix(
                probe.headers().get("content-range").and_then(|v| v.to_str().ok()),
                0,
                total.ok_or(crate::StorageError::Changed)?,
            )?;
            Some(probe)
        },
        206 => {
            let size = suffix::prefix(
                probe.headers().get("content-range").and_then(|v| v.to_str().ok()),
                1,
            )?;
            if let Some(tag) = row.etag.as_deref() {
                if probe
                    .headers()
                    .get("etag")
                    .is_some_and(|actual| actual.as_bytes() != tag.as_bytes())
                {
                    return Err(crate::StorageError::Changed);
                }
                let byte = probe
                    .chunk()
                    .await
                    .map_err(|_| crate::StorageError::Connection)?
                    .ok_or(crate::StorageError::Changed)?;
                if byte.len() != 1
                    || probe.chunk().await.map_err(|_| crate::StorageError::Connection)?.is_some()
                {
                    return Err(crate::StorageError::Changed);
                }
                out.write_all(&byte).await.map_err(|_| crate::StorageError::Local)?;
                crate::progress::record(1, Some(size));
                if size == 1 {
                    return Ok(());
                }
                offset = 1;
                total = Some(size);
                if size > 512 * 1024 && !flow.link().slow() {
                    let fetch = |range: std::ops::Range<u64>| async move {
                        let end = range.end - 1;
                        let start = range.start;
                        let get = request().header("Range", format!("bytes={start}-{end}"));
                        let mut response = send(get, user, password).await?;
                        match response.status().as_u16() {
                            206 => (),
                            200 => return Err(crate::StorageError::Unsupported),
                            412 => {
                                return Err(crate::protocol::status(
                                    "HTTP",
                                    412,
                                    crate::StorageError::Changed,
                                ));
                            },
                            _ => return Err(crate::StorageError::Connection),
                        }
                        if response.headers().get("content-range").and_then(|v| v.to_str().ok())
                            != Some(format!("bytes {start}-{end}/{size}").as_str())
                            || response
                                .headers()
                                .get("etag")
                                .is_some_and(|v| v.as_bytes() != tag.as_bytes())
                        {
                            return Err(crate::StorageError::Changed);
                        }
                        let mut data = Vec::new();
                        while let Some(chunk) =
                            response.chunk().await.map_err(|_| crate::StorageError::Connection)?
                        {
                            if data.len() + chunk.len() > 256 * 1024 {
                                return Err(crate::StorageError::Changed);
                            }
                            data.extend_from_slice(&chunk);
                        }
                        Ok(data)
                    };
                    match flow.ranges(&mut offset, size, 256 * 1024, out, fetch).await {
                        Err(crate::StorageError::Unsupported) => (),
                        Err(crate::StorageError::Connection | crate::StorageError::Timeout) => {
                            retry()
                        },
                        result => return result,
                    }
                }
            }
            None
        },
        // A zero-length file has no satisfiable range. Confirm with a normal GET.
        400 | 416 | 501 => None,
        412 => return Err(crate::StorageError::Changed),
        _ => return Err(crate::StorageError::Connection),
    };
    let mut initial = initial;
    for attempt in 0..=1 {
        if attempt != 0 {
            retry();
        }
        let mut response = if let Some(full) = initial.take() {
            full
        } else {
            let mut get = request();
            if offset > 0 {
                get = get.header("Range", format!("bytes={offset}-"));
            }
            send(get, user, password).await?
        };
        if let (Some(tag), Some(actual)) = (&row.etag, response.headers().get("etag")) {
            if actual.as_bytes() != tag.as_bytes() {
                return Err(crate::StorageError::Changed);
            }
        }
        match response.status().as_u16() {
            200 if total.is_none() => total = response.content_length(),
            200 => {
                // Server ignored Range. Never append a full representation.
                out.rewind().await.map_err(|_| crate::StorageError::Local)?;
                out.set_len(0).await.map_err(|_| crate::StorageError::Local)?;
                offset = 0;
            },
            206 if total.is_some() => {
                let range = response.headers().get("content-range").and_then(|v| v.to_str().ok());
                validate_suffix(range, offset, total.ok_or(crate::StorageError::Changed)?)?;
            },
            412 => return Err(crate::StorageError::Changed),
            _ => return Err(crate::StorageError::Connection),
        }
        if let (Some(size), Some(length)) = (total, response.content_length()) {
            if size.checked_sub(offset) != Some(length) {
                return Err(crate::StorageError::Changed);
            }
        }
        loop {
            match response.chunk().await {
                Ok(Some(bytes)) => {
                    offset = offset
                        .checked_add(bytes.len() as u64)
                        .ok_or(crate::StorageError::Changed)?;
                    if total.is_some_and(|size| offset > size) {
                        return Err(crate::StorageError::Changed);
                    }
                    for block in bytes.chunks(flow.link().chunk(256 * 1024)) {
                        out.write_all(block).await.map_err(|_| crate::StorageError::Local)?;
                    }
                    crate::progress::record(offset, total);
                },
                Ok(None) if total.is_none_or(|size| size == offset) => return Ok(()),
                _ => break,
            }
        }
        // Resume only a known, incomplete representation under a strong If-Match.
        if row.etag.is_none() || total.is_none_or(|size| offset >= size) {
            return Err(crate::StorageError::Connection);
        }
    }
    Err(crate::StorageError::Connection)
}

#[cfg(all(test, feature = "network-acceptance"))]
#[path = "../../../../tests/network/dav_denial.rs"]
mod denial;

#[cfg(all(test, feature = "network-acceptance"))]
#[path = "../../../../tests/network/ranges.rs"]
mod ranges;
