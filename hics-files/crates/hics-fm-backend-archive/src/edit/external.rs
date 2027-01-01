//! Keep the selected archive generation pinned across an external editing session.
mod work;
use super::{
    BTreeSet, Edit, File, OFlags, OpContext, Path, Result, compact, guarded, key, open, protection,
    stamp,
};
use crate::{Address, Archive};
use std::{ffi::OsStr, fs::Metadata, os::unix::ffi::OsStrExt, path::PathBuf};
pub use work::Work;

/// A verified original member. No archive locks are held while the user edits.
pub struct Original {
    target: PathBuf,
    member: String,
    archive: File,
    initial: Metadata,
}

impl Original {
    /// Stream to a new private sink. Discard the sink on any error.
    pub fn extract(uri: &str, sink: &mut File, ctx: &OpContext) -> Result<Self> {
        let address = Address::parse(uri, 1)?;
        let target = PathBuf::from(OsStr::from_bytes(address.outer.local_bytes()));
        if !address.chain.is_empty()
            || target.extension() != Some(OsStr::new("zip"))
            || sink.metadata()?.len() != 0
        {
            return Err("expected a direct ZIP member and an empty sink".into());
        }
        let member = String::from_utf8(address.inner.clone())
            .map_err(|_| crate::Error::Invalid("expected UTF-8 ZIP name"))?;
        super::valid(&member)?;
        let mut view = Archive::open_container(address, crate::DEFAULT_CHUNK, Some(ctx), false)?;
        if view.truncated {
            return Err("cannot edit damaged archive".into());
        }
        let mut reader = view.file.try_clone()?;
        compact::writable_trailer(&mut reader)?;
        let mut names = BTreeSet::new();
        let mut selected = None;
        for r in &view.records {
            ctx.check()?;
            let (name, _) = compact::writable_member(&mut reader, r, view.boundary, &mut names)?;
            if !r.dir && name == member && r.path == member.as_bytes() {
                selected = Some(r);
            }
        }
        let r = selected.ok_or("missing regular ZIP member")?;
        crate::check_stream_limits(r)?;
        Archive::stream(&mut *view.input, r, view.boundary, view.chunk, Some(ctx), sink)?;
        view.check()?;
        let original = Self { target, member, archive: view.file, initial: view.initial };
        original.verify(&open(&original.target, OFlags::PATH)?)?;
        Ok(original)
    }

    fn verify(&self, current: &File) -> Result<()> {
        if key(current)? != key(&self.archive)?
            || stamp(&current.metadata()?) != stamp(&self.initial)
        {
            return Err("archive changed during editing".into());
        }
        Ok(())
    }

    /// Check the live name for the review screen. Publication repeats this under the write lock.
    #[must_use]
    pub fn unchanged(&self) -> bool {
        open(&self.target, OFlags::PATH).and_then(|current| self.verify(&current)).is_ok()
    }

    /// Commit only the private snapshot approved in the review screen.
    pub fn replace(&self, reviewed: &Path, ctx: &OpContext) -> Result<()> {
        guarded(
            &self.target,
            Edit::Replace(&self.member, reviewed),
            ctx,
            None,
            None,
            |file, uri| {
                self.verify(file)?;
                protection(file, uri)
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_core::DirGeneration;
    use std::fs;

    #[test]
    fn editor_rename_and_concurrent_archive_replacement() -> Result<()> {
        let ctx = OpContext::new(DirGeneration(1));
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("note.txt");
        let target = dir.path().join("sample.zip");
        let uri = format!("archive://{}!/note.txt", target.display());
        fs::write(&source, b"before")?;
        super::super::apply(&target, Edit::Create(std::slice::from_ref(&source)), &ctx)?;
        let edit = dir.path().join("work.txt");
        let original = Original::extract(&uri, &mut File::create_new(&edit)?, &ctx)?;
        assert_eq!(fs::read(&edit)?, b"before");
        let next = dir.path().join("editor-save");
        fs::write(&next, b"edited")?;
        fs::rename(&next, &edit)?;
        original.replace(&edit, &ctx)?;
        let copy = dir.path().join("review.txt");
        let second = Original::extract(&uri, &mut File::create_new(&copy)?, &ctx)?;
        assert_eq!(fs::read(&copy)?, b"edited");
        assert!(second.unchanged(), "fresh archive unexpectedly stale");
        let rival = dir.path().join("rival.zip");
        fs::copy(&target, &rival)?;
        fs::rename(&rival, &target)?;
        let before = fs::read(&target)?;
        fs::write(&copy, b"still recoverable")?;
        assert!(!second.unchanged(), "replacement was not detected");
        assert!(second.replace(&copy, &ctx).is_err(), "replacement overwrote a rival archive");
        assert_eq!(fs::read(&target)?, before);
        assert_eq!(fs::read(&copy)?, b"still recoverable");
        assert_eq!(
            fs::symlink_metadata(target.with_extension("zip.part")).err().map(|e| e.kind()),
            Some(std::io::ErrorKind::NotFound)
        );
        Ok(())
    }
}
