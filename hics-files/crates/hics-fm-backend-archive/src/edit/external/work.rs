//! An editor may save by renaming a sibling over the working file.
//! Reopen the leaf for every review, keeping the approved snapshot separate.
use super::{File, Metadata, OFlags, OpContext, Original, Path, PathBuf, Result, key, open, stamp};
use rustix::fs::{Mode, ResolveFlags};
use std::{
    io::{Read, Seek, Write},
    os::unix::fs::MetadataExt,
};
use tempfile::{NamedTempFile, TempDir};

/// One active ZIP editing session. All filesystem work runs on a worker.
pub struct Work {
    original: Original,
    before: File,
    directory: TempDir,
    pin: File,
    review: Option<(NamedTempFile, Metadata)>,
}
fn revision(a: &Metadata, b: &Metadata) -> bool {
    a.dev() == b.dev() && a.ino() == b.ino() && stamp(a) == stamp(b)
}

impl Work {
    /// Extract once, retaining a baseline inaccessible through the editor pathname.
    pub fn begin(uri: &str, ctx: &OpContext) -> Result<Self> {
        let directory = tempfile::Builder::new().prefix("dpfm-edit-").tempdir()?;
        let pin = File::open(directory.path())?;
        let mut before = tempfile::tempfile()?;
        let original = Original::extract(uri, &mut before, ctx)?;
        let work = Self { original, before, directory, pin, review: None };
        let mut output = File::create_new(work.path())?;
        let mut source = work.before.try_clone()?;
        source.rewind()?;
        copy(&mut source, &mut output, ctx)?;
        Ok(work)
    }
    /// Address of the editable file, never the baseline or the reviewed data.
    #[must_use]
    pub fn path(&self) -> PathBuf {
        self.directory.path().join(self.leaf())
    }
    fn leaf(&self) -> &str {
        self.original.member.rsplit('/').next().unwrap_or_default()
    }
    fn edited(&self) -> Result<File> {
        if key(&open(self.directory.path(), OFlags::DIRECTORY | OFlags::PATH)?)? != key(&self.pin)?
        {
            return Err("editor directory changed".into());
        }
        let file = super::super::beneath(
            &self.pin,
            self.leaf().as_ref(),
            OFlags::RDONLY | OFlags::NOFOLLOW,
            Mode::empty(),
        )?;
        let meta = file.metadata()?;
        if !meta.is_file() || meta.nlink() != 1 || meta.len() > crate::MAX_STREAM_MEMBER_BYTES {
            return Err("invalid editor output".into());
        }
        Ok(file)
    }
    /// Capture the exact version for confirmation, plus a bounded preview at the first difference.
    pub fn review(&mut self, ctx: &OpContext) -> Result<serde_json::Value> {
        self.review = None;
        let mut file = self.edited()?;
        let meta = file.metadata()?;
        let mut snapshot = NamedTempFile::new()?;
        copy(&mut file, snapshot.as_file_mut(), ctx)?;
        if !revision(&meta, &self.edited()?.metadata()?) {
            return Err("editor saved again".into());
        }
        let old = self.before.metadata()?.len();
        let new = meta.len();
        let after = snapshot.as_file_mut();
        let offset = difference(&mut self.before, after, old.min(new), ctx)?;
        let changed = old != new || offset < old;
        let start = offset.saturating_sub(48);
        let result = serde_json::json!({"state":"review","changed":changed,
            "conflict":!self.original.unchanged(),"offset":offset,"old":old,"new":new,
            "before":preview(&mut self.before,start)?,"after":preview(after,start)?});
        self.review = Some((snapshot, meta));
        Ok(result)
    }
    fn approved(&self) -> Result<&NamedTempFile> {
        let (snapshot, meta) = self.review.as_ref().ok_or("review required")?;
        if !revision(meta, &self.edited()?.metadata()?)
            || key(snapshot.as_file())? != key(&open(snapshot.path(), OFlags::PATH)?)?
        {
            return Err("review expired".into());
        }
        Ok(snapshot)
    }
    /// Commit only after explicit confirmation and a fresh generation check.
    pub fn commit(&self, ctx: &OpContext) -> Result<()> {
        self.original.replace(self.approved()?.path(), ctx)
    }
    /// Export the reviewed bytes without replacing any pre-existing file.
    pub fn save_copy(&self, path: &Path, ctx: &OpContext) -> Result<()> {
        let mut source = self.approved()?.as_file().try_clone()?;
        source.rewind()?;
        let dir = open(path, OFlags::DIRECTORY | OFlags::RDONLY)?;
        let mut stage = File::from(rustix::fs::openat2(
            &dir,
            ".",
            OFlags::TMPFILE | OFlags::WRONLY | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
            ResolveFlags::BENEATH,
        )?);
        copy(&mut source, &mut stage, ctx)?;
        stage.sync_all()?;
        ctx.check()?;
        if key(&dir)? != key(&open(path, OFlags::DIRECTORY | OFlags::RDONLY)?)? {
            return Err("destination changed".into());
        }
        crate::namespace::link_anonymous(&stage, &dir, self.leaf().as_bytes())?;
        dir.sync_all()?;
        Ok(())
    }
}

fn copy(src: &mut File, dst: &mut File, ctx: &OpContext) -> Result<()> {
    let mut remaining = src.metadata()?.len();
    while remaining > 0 {
        ctx.check()?;
        let n = std::io::copy(&mut Read::by_ref(src).take(remaining.min(1 << 20)), dst)?;
        if n == 0 {
            return Err("short editor file".into());
        }
        remaining -= n;
    }
    dst.flush()?;
    Ok(())
}
fn difference(a: &mut File, b: &mut File, limit: u64, ctx: &OpContext) -> Result<u64> {
    a.rewind()?;
    b.rewind()?;
    let mut left = vec![0; 65536];
    let mut right = vec![0; 65536];
    let mut offset = 0;
    while offset < limit {
        ctx.check()?;
        let n = usize::try_from((limit - offset).min(65536))?;
        let l = left.get_mut(..n).ok_or("invalid block")?;
        let r = right.get_mut(..n).ok_or("invalid block")?;
        a.read_exact(l)?;
        b.read_exact(r)?;
        if let Some(i) = l.iter().zip(r.iter()).position(|(x, y)| x != y) {
            return Ok(offset + u64::try_from(i)?);
        }
        offset += u64::try_from(n)?;
    }
    Ok(limit)
}
fn preview(file: &mut File, start: u64) -> Result<String> {
    file.seek(std::io::SeekFrom::Start(start))?;
    let mut buf = Vec::new();
    file.take(2048).read_to_end(&mut buf)?;
    if buf.contains(&0) {
        return Ok(format!("{buf:02x?}"));
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{Edit, apply};
    use hics_fm_core::DirGeneration;
    use std::fs;

    #[test]
    fn review_rename_late_save_conflict_and_export() -> Result<()> {
        let ctx = OpContext::new(DirGeneration(1));
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("note.txt");
        let archive = dir.path().join("a.zip");
        let uri = format!("archive://{}!/note.txt", archive.display());
        fs::write(&source, b"abc")?;
        apply(&archive, Edit::Create(std::slice::from_ref(&source)), &ctx)?;
        let mut work = Work::begin(&uri, &ctx)?;
        assert_eq!(work.review(&ctx)?.get("changed"), Some(&serde_json::json!(false)));
        let temp = work.path().with_extension("new");
        fs::write(&temp, b"abd")?;
        fs::rename(&temp, work.path())?;
        let report = work.review(&ctx)?;
        assert_eq!(report.get("offset"), Some(&serde_json::json!(2)));
        assert_eq!(report.get("after"), Some(&serde_json::json!("abd")));
        fs::write(work.path(), b"newer")?;
        assert!(work.commit(&ctx).is_err(), "late save bypassed review");
        work.review(&ctx)?;
        work.commit(&ctx)?;
        let mut next = Work::begin(&uri, &ctx)?;
        assert_eq!(fs::read(next.path())?, b"newer");
        fs::write(next.path(), b"mine")?;
        let rival = dir.path().join("rival");
        fs::copy(&archive, &rival)?;
        fs::rename(rival, &archive)?;
        assert_eq!(next.review(&ctx)?.get("conflict"), Some(&serde_json::json!(true)));
        assert!(next.commit(&ctx).is_err(), "concurrent replacement succeeded");
        assert!(next.save_copy(dir.path(), &ctx).is_err(), "export overwrote another file");
        assert_eq!(fs::read(&source)?, b"abc");
        let export = tempfile::tempdir()?;
        next.save_copy(export.path(), &ctx)?;
        assert_eq!(fs::read(export.path().join("note.txt"))?, b"mine");
        fs::remove_file(next.path())?;
        std::os::unix::fs::symlink(&source, next.path())?;
        assert!(next.review(&ctx).is_err(), "followed symlink in editor output");
        Ok(())
    }
}
