//! E10. A private regular file, never the read-only SFTP export.
use super::*;
use crate::StorageError::{Changed, Local, NoHandler, Unsupported};

/// One edit session. Never export its address, account or validator to QML.
#[derive(Clone)]
pub struct WorkingCopy {
    url: Url,
    user: String,
    validator: String,
    name: String,
    path: PathBuf,
    stamp: Stamp,
}

fn uri(path: &Path) -> Result<String> {
    use std::os::unix::ffi::OsStrExt;
    hics_fm_core::Uri::from_absolute_bytes(path.as_os_str().as_bytes())
        .map(|v| v.as_str().to_owned())
        .map_err(|_| Local)
}

fn private_dir() -> Result<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let base = crate::profile::paths().map_err(|_| Local)?.state.join("working-copies");
    let parent = hics_fm_vfs::resolution::state_directory(&base, true).map_err(|_| Local)?;
    let dir = tempfile::Builder::new()
        .prefix("edit-")
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir_in(&base)
        .map_err(|_| Local)?;
    let current = pin(&base, true)?.metadata().map_err(|_| Local)?;
    let original = parent.metadata().map_err(|_| Local)?;
    if current.dev() != original.dev()
        || current.ino() != original.ino()
        || dir.path().to_str().is_none()
    {
        return Err(Local);
    }
    Ok(dir.keep())
}

impl WorkingCopy {
    /// Local recovery path, retained even on transport errors and window close.
    #[must_use]
    pub fn path(&self) -> &str {
        self.path.to_str().unwrap_or_default()
    }

    /// # Errors
    /// Refuses links, hard links and files outside the private workspace.
    async fn stamp(&self) -> Result<Stamp> {
        let path = self.path.clone();
        tokio::task::spawn_blocking(move || {
            let metadata = pin(&path, false)?.metadata().map_err(|_| Local)?;
            if metadata.nlink() != 1 || metadata.uid() != rustix::process::geteuid().as_raw() {
                return Err(Local);
            }
            Ok(identity(&metadata))
        })
        .await
        .map_err(|_| Local)?
    }

    /// # Errors
    /// No implicit upload. Reopening always uses the same local copy.
    pub async fn inspect(&self, launch: bool) -> Result<bool> {
        let stamp = self.stamp().await?;
        if launch {
            let path = self.path.clone();
            tokio::task::spawn_blocking(move || {
                use gio::prelude::*;
                // Only pass data to a registered document handler. Never execute
                // the downloaded file, including launchers and executable scripts.
                let (kind, _) = gio::content_type_guess(Some(&path), None::<&[u8]>);
                let mime = gio::content_type_get_mime_type(&kind).ok_or(NoHandler)?;
                let safe = mime.starts_with("text/")
                    || matches!(
                        mime.as_str(),
                        "application/json" | "application/xml" | "application/pdf"
                    )
                    || mime.starts_with("application/vnd.oasis.opendocument.")
                    || mime.starts_with("application/vnd.openxmlformats-officedocument.");
                if !safe {
                    return Err(NoHandler);
                }
                let app = gio::AppInfo::default_for_type(&mime, false).ok_or(NoHandler)?;
                app.launch(&[gio::File::for_path(path)], None::<&gio::AppLaunchContext>)
                    .map_err(|_| NoHandler)
            })
            .await
            .map_err(|_| NoHandler)??;
        }
        Ok(stamp != self.stamp)
    }
}

impl Browser {
    /// # Errors
    /// DAVS with a strong ETag only. The same tag guards the GET and PUT.
    pub async fn edit_document(&mut self, index: i32) -> Result<WorkingCopy> {
        if !matches!(self.transport, Transport::Dav { .. }) {
            return Err(Unsupported);
        }
        let row = self.file_entry(index)?;
        let validator = row.change_tag().and_then(strong_tag).ok_or(Unsupported)?;
        if !valid_name(&row.label) {
            return Err(Unsupported);
        }
        let url = row.url.clone();
        let name = row.label.clone();
        let folder = tokio::task::spawn_blocking(private_dir).await.map_err(|_| Local)??;
        let path = folder.join(&name);
        if let Err(error) = self.download(index, &uri(&folder)?).await {
            let _ = tokio::fs::remove_dir(folder).await;
            return Err(error);
        }
        let mut copy = WorkingCopy {
            url,
            name,
            user: self.profile.1.clone(),
            validator,
            path,
            stamp: (0, 0, 0, 0, 0),
        };
        copy.stamp = copy.stamp().await?;
        Ok(copy)
    }

    /// # Errors
    /// Never rebase an edit onto a newer listing. No unconditional fallback.
    pub async fn send_document(&mut self, copy: &WorkingCopy) -> Result<Value> {
        if !matches!(self.transport, Transport::Dav { .. }) || self.profile.1 != copy.user {
            return Err(Changed);
        }
        let index = self
            .entries
            .iter()
            .position(|row| {
                row.url == copy.url
                    && row.label == copy.name
                    && row.change_tag() == Some(copy.validator.as_str())
            })
            .ok_or(Changed)?;
        let stamp = copy.stamp().await?;
        if stamp == copy.stamp {
            return Err(Local);
        }
        let expected = hics_fm_vfs::LocalIdentity {
            device_major: rustix::fs::major(stamp.0),
            device_minor: rustix::fs::minor(stamp.0),
            inode: stamp.1,
            mount_id: None,
            birth: None,
        };
        let listing = self
            .create(
                "replace",
                i32::try_from(index).map_err(|_| Changed)?,
                &uri(&copy.path)?,
                &copy.name,
                Some(expected),
            )
            .await?;
        if stamp != copy.stamp().await? {
            return Err(crate::StorageError::Unconfirmed);
        }
        Ok(listing)
    }
}
