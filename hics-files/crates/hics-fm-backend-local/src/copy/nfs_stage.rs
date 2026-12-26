//! NFS does not implement O_TMPFILE. Keep the payload in a private directory
//! on the destination mount. Publication still uses the open file descriptor.
use super::*;
use rustix::fs::{AtFlags, unlinkat};

pub(crate) struct Stage<'a> {
    parent: &'a File,
    dir: File,
    label: String,
    payload: Option<(u64, u64)>,
    removed: bool,
}

fn identity(metadata: &Metadata) -> (u64, u64) {
    (metadata.dev(), metadata.ino())
}

impl<'a> Stage<'a> {
    pub(crate) fn create(parent: &'a File) -> io::Result<(Self, File)> {
        let random = crate::namespace::nonce()?;
        let label = format!(".hics-copy-{:032x}", u128::from_le_bytes(random));
        let name = CString::new(label.as_str())?;
        crate::sys::mkdir_at(parent.as_raw_fd(), &name, 0o700)?;
        let dir = opened(parent, &name, libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW, 0)?;
        let meta = dir.metadata()?;
        if meta.dev() != parent.metadata()?.dev() || meta.mode() & 0o077 != 0 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let mut guard = Self { parent, dir, label, payload: None, removed: false };
        let file = opened(
            &guard.dir,
            c"data",
            libc::O_RDWR | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW,
            0o600,
        )?;
        guard.payload = Some(identity(&file.metadata()?));
        Ok((guard, file))
    }

    fn cleanup(&mut self) -> io::Result<()> {
        if let Some(expected) = self.payload {
            let file = opened(&self.dir, c"data", libc::O_PATH | libc::O_NOFOLLOW, 0)?;
            if identity(&file.metadata()?) != expected {
                return Err(io::ErrorKind::InvalidData.into());
            }
            unlinkat(&self.dir, c"data", AtFlags::empty())?;
            self.payload = None;
        }
        let label = CString::new(self.label.as_str())?;
        let folder =
            opened(self.parent, &label, libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW, 0)?;
        if identity(&folder.metadata()?) != identity(&self.dir.metadata()?) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        // Never recursively remove contents created by another owner.
        unlinkat(self.parent, label.as_c_str(), AtFlags::REMOVEDIR).map_err(Into::into)
    }
    pub(crate) fn finish(mut self) -> io::Result<()> {
        self.removed = true;
        self.cleanup()
    }
}
impl Drop for Stage<'_> {
    fn drop(&mut self) {
        if !self.removed {
            let _cleanup = self.cleanup();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn moved_stage_does_not_remove_replacement_directory() -> io::Result<()> {
        let work = tempfile::tempdir()?;
        let parent = File::open(work.path())?;
        let (stage, file) = Stage::create(&parent)?;
        let folder = work.path().join(&stage.label);
        fs::rename(&folder, work.path().join("moved"))?;
        fs::create_dir(&folder)?;
        drop(file);
        assert!(stage.finish().is_err(), "accepted replaced NFS stage: {folder:?}");
        assert!(folder.is_dir(), "removed replacement directory: {folder:?}");
        assert_eq!(fs::read_dir(work.path().join("moved"))?.count(), 0);
        Ok(())
    }

    #[test]
    fn private_payload_and_foreign_name() -> io::Result<()> {
        let work = tempfile::tempdir()?;
        let parent = File::open(work.path())?;
        let (stage, file) = Stage::create(&parent)?;
        let folder = work.path().join(&stage.label);
        let leaf = folder.join("data");
        fs::rename(&leaf, folder.join("old"))?;
        fs::write(&leaf, b"replacement")?;
        drop(file);
        assert!(stage.finish().is_err(), "NFS finish accepted replacement at {leaf:?}");
        assert_eq!(fs::read(&leaf)?, b"replacement");
        let (stage, file) = Stage::create(&parent)?;
        let folder = work.path().join(&stage.label);
        drop(file);
        drop(stage);
        hics_fm_test_fs::assert_absent!(
            folder,
            "NFS staging directory survived cleanup: {folder:?}"
        );
        Ok(())
    }
}
