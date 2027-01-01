//! Single-container transactions. Only plain files and explicit empty directories are accepted.
#[cfg(test)]
mod add_cancel;
mod aes;
mod compact;
pub mod external;
mod parallel;
use crate::Result;
use crate::{index, stamp, tar_index};
pub use aes::{AesPlan, create_aes_zip};
use hics_fm_vfs::OpContext;
use rustix::fs::{self, AtFlags, Mode, OFlags, RenameFlags, ResolveFlags};
use std::{
    collections::BTreeSet,
    ffi::{OsStr, OsString},
    fs::File,
    io::{self, Read, Seek, Write},
    os::unix::fs::MetadataExt,
    path::Path,
};
use zip::{ZipWriter, write::SimpleFileOptions};

/// One edit to a local archive. Creation never replaces an existing path.
#[non_exhaustive]
pub enum Edit<'a> {
    /// Each source contributes its basename.
    Create(&'a [std::path::PathBuf]),
    /// Add one entry to an existing TAR or ZIP.
    Add(&'a Path),
    /// Change the name of a regular ZIP entry.
    Rename(&'a str, &'a str),
    /// Remove one regular ZIP entry.
    Delete(&'a str),
    /// Replace the bytes of a regular ZIP entry.
    Replace(&'a str, &'a Path),
}
struct Part<'a> {
    dir: &'a File,
    name: OsString,
    id: (u64, u64),
    published: bool,
}
struct Checked<'a>(&'a mut File, &'a OpContext);
struct Source<'a> {
    file: io::Take<File>,
    ctx: &'a OpContext,
    initial: std::fs::Metadata,
}
impl Drop for Part<'_> {
    fn drop(&mut self) {
        if !self.published && matches(self.dir, &self.name, self.id) {
            let _cleanup = fs::unlinkat(self.dir, &self.name, AtFlags::empty());
        }
    }
}
impl Write for Checked<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.1.check().map_err(io::Error::other)?;
        let written = self.0.write(buf)?;
        #[cfg(test)]
        add_cancel::after_write(self.0, self.1)?;
        Ok(written)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.1.check().map_err(io::Error::other)?;
        self.0.flush()
    }
}
impl Seek for Checked<'_> {
    fn seek(&mut self, pos: io::SeekFrom) -> io::Result<u64> {
        self.1.check().map_err(io::Error::other)?;
        self.0.seek(pos)
    }
}
impl Read for Source<'_> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        self.ctx.check().map_err(io::Error::other)?;
        self.file.read(b)
    }
}
impl<'a> Source<'a> {
    fn new(path: &Path, ctx: &'a OpContext) -> Result<Self> {
        ctx.check()?;
        let file = open(path, OFlags::RDONLY)?;
        let initial = file.metadata()?;
        if !(initial.is_file()
            || initial.is_dir()
                && fs::Dir::read_from(&file)?
                    .all(|e| e.is_ok_and(|v| matches!(v.file_name().to_bytes(), b"." | b".."))))
        {
            return Err("expected regular file or empty directory".into());
        }
        Ok(Self { file: file.take(initial.len()), ctx, initial })
    }
    fn verify(&self) -> Result<()> {
        self.ctx.check()?;
        if (self.initial.is_file() && self.file.limit() != 0)
            || stamp(&self.initial) != stamp(&self.file.get_ref().metadata()?)
        {
            return Err("source changed".into());
        }
        Ok(())
    }
}

fn valid(name: &str) -> Result<()> {
    if name.is_empty()
        || name.contains(['\\', '\0'])
        || name.split('/').any(|s| matches!(s, "" | "." | "..") || s.len() > 255 || s.contains(':'))
    {
        return Err("invalid member path".into());
    }
    Ok(())
}
#[must_use = "handle the opened resource or propagate the failure"]
fn open(path: &Path, flags: OFlags) -> Result<File> {
    Ok(crate::namespace::entry(path, flags)?)
}

fn beneath(dir: &File, name: &OsStr, flags: OFlags, mode: Mode) -> Result<File> {
    let flags = flags
        | OFlags::CLOEXEC
        | if flags.contains(OFlags::PATH) { OFlags::empty() } else { OFlags::NONBLOCK };
    Ok(crate::namespace::confined(dir, name, flags, mode, ResolveFlags::empty())?)
}

fn protection(file: &File, uri: &hics_fm_core::Uri) -> Result<()> {
    let st = fs::statx(
        file,
        "",
        AtFlags::EMPTY_PATH | AtFlags::STATX_FORCE_SYNC,
        fs::StatxFlags::BASIC_STATS,
    )
    .map_err(|e| hics_fm_vfs::VfsError::from_io(e.into(), uri))?;
    Ok(hics_fm_vfs::check_mutation_flags(
        st.stx_attributes.bits(),
        st.stx_attributes_mask.bits(),
        uri,
    )?)
}

fn key(f: &File) -> io::Result<(u64, u64)> {
    let m = f.metadata()?;
    Ok((m.dev(), m.ino()))
}
fn matches(dir: &File, name: &OsStr, id: (u64, u64)) -> bool {
    fs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW).is_ok_and(|s| (s.st_dev, s.st_ino) == id)
}
fn add_name(path: &Path) -> Result<&str> {
    let s = path.file_name().and_then(OsStr::to_str).ok_or("UTF-8 basename required")?;
    valid(s)?;
    Ok(s)
}
fn add_zip(
    out: &mut ZipWriter<io::BufWriter<Checked<'_>>>,
    name: &str,
    path: &Path,
    ctx: &OpContext,
    replace: bool,
) -> Result<()> {
    write_member(out, name, &mut Source::new(path, ctx)?, replace)
}

fn write_member<W: Write + Seek>(
    out: &mut ZipWriter<W>,
    name: &str,
    src: &mut Source<'_>,
    replace: bool,
) -> Result<()> {
    let options = SimpleFileOptions::default().large_file(src.initial.len() >= u64::from(u32::MAX));
    if src.initial.is_dir() {
        if replace {
            return Err("regular file required".into());
        }
        out.add_directory(name, options)?;
    } else {
        out.start_file(name, options)?;
        let n = io::copy(src, out)?;
        if n != src.initial.len() {
            return Err("short input".into());
        }
    }
    src.verify()
}
fn reserve(names: &mut BTreeSet<String>, name: &str) -> Result<()> {
    valid(name)?;
    if !names.insert(name.to_owned()) {
        return Err("duplicate member".into());
    }
    Ok(())
}
fn zip_edit(
    output: Checked<'_>,
    old: Option<&mut File>,
    edit: &Edit<'_>,
    ctx: &OpContext,
) -> Result<()> {
    if let Some(input) = old {
        return compact::rewrite(input, output.0, edit, ctx);
    }
    let mut out = ZipWriter::new(io::BufWriter::with_capacity(crate::DEFAULT_CHUNK, output));
    let Edit::Create(paths) = edit else { return Err("missing original ZIP".into()) };
    parallel::write(&mut out, paths, ctx)?;
    out.finish()?.flush()?;
    Ok(())
}
fn additions<'a>(edit: &'a Edit<'_>) -> Box<dyn Iterator<Item = &'a Path> + 'a> {
    match edit {
        Edit::Create(paths) => Box::new(paths.iter().map(|p| p.as_path())),
        Edit::Add(path) => Box::new(std::iter::once(*path)),
        _ => Box::new(std::iter::empty()),
    }
}
fn tar_edit(
    mut output: Checked<'_>,
    old: Option<&mut File>,
    edit: &Edit<'_>,
    ctx: &OpContext,
    expected: Option<&[hics_fm_vfs::LocalIdentity]>,
    numbered: bool,
) -> Result<()> {
    let mut names = BTreeSet::new();
    if let Some(input) = old {
        if !matches!(edit, Edit::Add(_)) {
            return Err("only append supported for TAR".into());
        }
        let len = input.metadata()?.len();
        let (records, end) = tar_index::load(input, len, Some(ctx))?;
        for r in records {
            ctx.check()?;
            reserve(&mut names, std::str::from_utf8(&r.path)?)?;
        }
        let mut buf = [0; 8192];
        loop {
            ctx.check()?;
            let n = input.read(&mut buf)?;
            if n == 0 {
                break;
            }
            if buf.get(..n).ok_or("invalid TAR read")?.iter().any(|b| *b != 0) {
                return Err("trailing TAR data".into());
            }
        }
        input.rewind()?;
        if io::copy(&mut input.take(end), &mut output)? != end {
            return Err("short TAR".into());
        }
    }
    let mut tar = tar::Builder::new(output);
    for (i, path) in additions(edit).enumerate() {
        ctx.check()?;
        let base = add_name(path)?;
        let member;
        let name = if numbered {
            member = format!("{:04}/{base}", i + 1);
            member.as_str()
        } else {
            base
        };
        reserve(&mut names, name)?;
        let mut src = Source::new(path, ctx)?;
        if let Some(ids) = expected {
            verify_identity(
                src.file.get_ref(),
                &src.initial,
                ids.get(i).ok_or("missing source identity")?,
            )?;
        }
        let mut header = tar::Header::new_ustar();
        if src.initial.is_dir() {
            header.set_entry_type(tar::EntryType::Directory);
            header.set_size(0);
            header.set_mode(0o755);
            tar.append_data(&mut header, name, io::empty())?;
        } else {
            header.set_size(src.initial.len());
            header.set_mode(0o644);
            header.set_entry_type(tar::EntryType::Regular);
            tar.append_data(&mut header, name, &mut src)?;
        }
        src.verify()?;
    }
    tar.finish()?;
    Ok(())
}
/// Write in the destination directory. Never remove an existing part or replace on creation.
pub fn apply(target: &Path, edit: Edit<'_>, ctx: &OpContext) -> Result<()> {
    transaction(target, edit, ctx, None)
}
/// Create a new TAR using only the descriptor identities selected in the folder model.
pub fn create_tar(
    target: &Path,
    sources: &[std::path::PathBuf],
    identities: &[hics_fm_vfs::LocalIdentity],
    ctx: &OpContext,
) -> Result<()> {
    if target.extension() != Some(OsStr::new("tar"))
        || sources.is_empty()
        || sources.len() != identities.len()
    {
        return Err("invalid TAR request".into());
    }
    transaction(target, Edit::Create(sources), ctx, Some(identities))
}
fn transaction(
    target: &Path,
    edit: Edit<'_>,
    ctx: &OpContext,
    expected: Option<&[hics_fm_vfs::LocalIdentity]>,
) -> Result<()> {
    guarded(target, edit, ctx, expected, None, protection)
}

/// Create a collection TAR. Keep duplicate basenames in distinct relative directories.
/// The ordinary archive writer continues to reject duplicate names.
pub fn create_collection_tar(
    target: &Path,
    sources: &[std::path::PathBuf],
    identities: &[hics_fm_vfs::LocalIdentity],
    ctx: &OpContext,
) -> Result<()> {
    if target.extension() != Some(OsStr::new("tar"))
        || sources.is_empty()
        || sources.len() != identities.len()
    {
        return Err("invalid collection TAR request".into());
    }
    let mut names = BTreeSet::new();
    let mut numbered = false;
    for path in sources {
        ctx.check()?;
        numbered |= !names.insert(add_name(path)?);
    }
    publish_archive(
        target,
        Edit::Create(sources),
        ctx,
        Some(identities),
        None,
        protection,
        numbered,
    )
}

fn guarded(
    target: &Path,
    edit: Edit<'_>,
    ctx: &OpContext,
    expected: Option<&[hics_fm_vfs::LocalIdentity]>,
    password: Option<(&str, &AesPlan, u8)>,
    check: impl FnMut(&File, &hics_fm_core::Uri) -> Result<()>,
) -> Result<()> {
    publish_archive(target, edit, ctx, expected, password, check, false)
}

fn publish_archive(
    target: &Path,
    edit: Edit<'_>,
    ctx: &OpContext,
    expected: Option<&[hics_fm_vfs::LocalIdentity]>,
    password: Option<(&str, &AesPlan, u8)>,
    mut check: impl FnMut(&File, &hics_fm_core::Uri) -> Result<()>,
    numbered: bool,
) -> Result<()> {
    let uri = hics_fm_core::Uri::from_absolute_bytes(target.as_os_str().as_encoded_bytes())?;
    ctx.check()?;
    let name = target.file_name().ok_or("missing archive name")?;
    let parent = target.parent().ok_or("missing parent")?;
    let dir = open(parent, OFlags::DIRECTORY | OFlags::RDONLY)?;
    if target.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("rar")) {
        return Err(
            hics_fm_vfs::VfsError::Unsupported { op: "write_rar", scheme: "archive" }.into()
        );
    }
    let zip = match target.extension().and_then(OsStr::to_str) {
        Some("zip") => true,
        Some("tar") => false,
        _ => return Err("expected .zip or .tar".into()),
    };
    fs::flock(&dir, fs::FlockOperation::NonBlockingLockExclusive)?;
    let mut old = if matches!(edit, Edit::Create(_)) {
        None
    } else {
        let pin = beneath(&dir, name, OFlags::PATH, Mode::empty())?;
        if !pin.metadata()?.is_file() {
            return Err("expected regular archive".into());
        }
        check(&pin, &uri)?;
        let file = match beneath(&dir, name, OFlags::RDWR, Mode::empty()) {
            Ok(file) => file,
            Err(e) => {
                check(&pin, &uri)?;
                return Err(e);
            },
        };
        if key(&pin)? != key(&file)? {
            return Err("archive changed".into());
        }
        let m = file.metadata()?;
        if !m.is_file() || m.nlink() != 1 || m.uid() != dir.metadata()?.uid() {
            return Err("expected single-link archive owned by directory owner".into());
        }
        Some((file, m))
    };
    let mut part_name = name.to_owned();
    part_name.push(".part");
    let mut file = beneath(
        &dir,
        &part_name,
        OFlags::RDWR | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC | OFlags::NOFOLLOW,
        Mode::from_raw_mode(0o600),
    )?;
    let mut part = Part { dir: &dir, name: part_name, id: key(&file)?, published: false };
    let owner = file.metadata()?.uid();
    if old.as_ref().is_some_and(|(_, m)| m.uid() != owner) {
        return Err("cannot replace another owner's archive".into());
    }
    let replacement = match edit {
        Edit::Replace(_, path) => Some(path),
        _ => None,
    };
    for path in additions(&edit).chain(replacement) {
        ctx.check()?;
        if key(&open(path, OFlags::PATH)?)? == part.id {
            return Err("archive cannot contain its staging file".into());
        }
    }
    let previous = old.as_mut().map(|(f, _)| f);
    if let Some((password, tree, level)) = password {
        aes::write(&mut file, tree, password, level, ctx)?;
    } else if zip {
        zip_edit(Checked(&mut file, ctx), previous, &edit, ctx)?;
    } else {
        tar_edit(Checked(&mut file, ctx), previous, &edit, ctx, expected, numbered)?;
    }
    ctx.check()?;
    file.rewind()?;
    index::load(&mut file, Some(ctx))?;
    ctx.check()?;
    file.sync_all()?;
    let flags = if let Some((source, m)) = &old {
        check(source, &uri)?;
        if stamp(&source.metadata()?) != stamp(m) || !matches(&dir, name, key(source)?) {
            return Err("archive changed".into());
        }
        RenameFlags::empty()
    } else {
        RenameFlags::NOREPLACE
    };
    if key(&open(parent, OFlags::DIRECTORY | OFlags::RDONLY)?)? != key(&dir)?
        || !matches(&dir, &part.name, part.id)
    {
        return Err("destination changed".into());
    }
    ctx.check()?;
    if let Err(e) = fs::renameat_with(&dir, &part.name, &dir, name, flags) {
        if let (rustix::io::Errno::PERM, Some((source, _))) = (e, &old) {
            check(source, &uri)?;
        }
        return Err(hics_fm_vfs::VfsError::from_io(e.into(), &uri).into());
    }
    part.published = true;
    dir.sync_all().map_err(|_| "published, directory sync failed")?;
    Ok(())
}

pub(super) fn verify_identity(
    file: &File,
    initial: &std::fs::Metadata,
    id: &hics_fm_vfs::LocalIdentity,
) -> crate::Result<()> {
    use hics_fm_vfs::{LocalIdentity, UNIQUE_MOUNT_MASK};

    let mask = fs::StatxFlags::BTIME
        | fs::StatxFlags::from_bits_retain(if id.mount_id.is_some() {
            UNIQUE_MOUNT_MASK
        } else {
            0
        });
    let stat = fs::statx(file, "", AtFlags::EMPTY_PATH, mask)?;
    let found = LocalIdentity {
        device_major: fs::major(initial.dev()),
        device_minor: fs::minor(initial.dev()),
        inode: initial.ino(),
        mount_id: (stat.stx_mask & UNIQUE_MOUNT_MASK != 0).then_some(stat.stx_mnt_id),
        birth: (stat.stx_mask & fs::StatxFlags::BTIME.bits() != 0)
            .then_some((stat.stx_btime.tv_sec, stat.stx_btime.tv_nsec)),
    };
    if !id.matches_observation(found) {
        return crate::invalid("archive source replaced");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    mod safeguards {
        //! safeguards module for edit.
        use super::super::*;
        use hics_fm_core::DirGeneration;
        use std::fs as disk;

        #[test]
        fn collection_tar_keeps_distinct_reports_and_rejects_replacement() -> Result<()> {
            let d = tempfile::tempdir()?;
            let ctx = OpContext::new(DirGeneration(1));
            let paths = ["a", "b"].map(|dir| d.path().join(dir).join("report.txt"));
            let mut ids = Vec::new();
            for (n, path) in paths.iter().enumerate() {
                disk::create_dir_all(path.parent().ok_or("missing fixture parent")?)?;
                disk::write(path, n.to_string())?;
                let m = disk::metadata(path)?;
                ids.push(hics_fm_vfs::LocalIdentity {
                    device_major: fs::major(m.dev()),
                    device_minor: fs::minor(m.dev()),
                    inode: m.ino(),
                    mount_id: None,
                    birth: None,
                });
            }
            let target = d.path().join("reports.tar");
            assert!(create_tar(&target, &paths, &ids, &ctx).is_err(), "ordinary collision");
            create_collection_tar(&target, &paths, &ids, &ctx)?;
            let mut archive = tar::Archive::new(File::open(&target)?);
            let mut actual = Vec::new();
            for entry in archive.entries()? {
                let mut file = entry?;
                let mut text = String::new();
                file.read_to_string(&mut text)?;
                actual.push((file.path()?.into_owned(), text));
            }
            assert_eq!(
                actual,
                vec![
                    ("0001/report.txt".into(), "0".into()),
                    ("0002/report.txt".into(), "1".into())
                ]
            );
            let first = paths.first().ok_or("missing fixture")?;
            disk::rename(first, d.path().join("old"))?;
            disk::write(first, b"wrong")?;
            let next = d.path().join("other.tar");
            assert!(create_collection_tar(&next, &paths, &ids, &ctx).is_err(), "replaced source");
            assert!(!next.exists() && !d.path().join("other.tar.part").exists(), "partial output");
            Ok(())
        }

        #[test]
        fn archive_creation_cancellation_stops_before_open_and_between_blocks() -> Result<()> {
            let temp = tempfile::tempdir()?;
            let path = temp.path().join("input");
            disk::write(&path, b"payload")?;
            let ctx = OpContext::new(DirGeneration(1));
            let mut input = Source::new(&path, &ctx)?;
            input.read_exact(&mut [0; 1])?;
            ctx.cancellation.cancel();
            assert!(input.read_exact(&mut [0; 1]).is_err(), "read continued after cancellation");
            assert!(
                matches!(
                    Source::new(&temp.path().join("missing"), &ctx),
                    Err(crate::Error::Vfs(hics_fm_vfs::VfsError::Cancelled))
                ),
                "opened a missing source after cancellation"
            );
            for name in ["new.tar", "new.zip"] {
                let target = temp.path().join(name);
                let create = || Edit::Create(std::slice::from_ref(&path));
                let before = disk::read_dir(temp.path())?.count();
                assert!(apply(&target, create(), &ctx).is_err(), "cancelled create succeeded");
                assert_eq!(disk::read_dir(temp.path())?.count(), before, "output leaked");
                apply(&target, create(), &OpContext::new(DirGeneration(2)))?;
                assert!(target.is_file(), "fresh create failed");
            }
            Ok(())
        }

        #[test]
        fn guarded_publication() -> Result<()> {
            for name in ["example.zip", "example.tar"] {
                let temp = tempfile::tempdir()?;
                let root = temp.path();
                let target = root.join(name);
                let input = root.join("input");
                disk::write(&input, b"payload")?;
                let ctx = OpContext::new(DirGeneration(1));
                apply(&target, Edit::Create(std::slice::from_ref(&input)), &ctx)?;
                let added = root.join("extra");
                disk::write(&added, b"new")?;
                let action = || {
                    if name.ends_with(".zip") {
                        Edit::Rename("input", "new")
                    } else {
                        Edit::Add(&added)
                    }
                };
                let original = disk::read(&target)?;
                let inode = disk::metadata(&target)?.ino();
                for (flag, code) in [
                    (libc::STATX_ATTR_IMMUTABLE, "vfs.immutable"),
                    (libc::STATX_ATTR_APPEND, "vfs.append_only"),
                ] {
                    for fail in 1..=2 {
                        let mut count = 0;
                        let err = guarded(&target, action(), &ctx, None, None, |file, uri| {
                            protection(file, uri)?;
                            count += 1;
                            assert_eq!(file.metadata()?.ino(), inode, "wrong protected object");
                            assert_eq!(
                                disk::read_dir(root)?.collect::<io::Result<Vec<_>>>()?.len(),
                                count + 2,
                                "unexpected staging phase"
                            );
                            let flag = u64::try_from(flag)?;
                            hics_fm_vfs::check_mutation_flags(
                                flag,
                                if count == fail { flag } else { 0 },
                                uri,
                            )?;
                            Ok(())
                        })
                        .err()
                        .ok_or("published protected archive")?;
                        assert_eq!(
                            match &err {
                                crate::Error::Vfs(cause) => Some(cause.code()),
                                _ => None,
                            },
                            Some(code),
                            "wrong refusal: {err}"
                        );
                        assert_eq!(count, fail, "wrong phase");
                        assert_eq!(disk::metadata(&target)?.ino(), inode, "changed inode");
                        assert_eq!(disk::read(&target)?, original, "changed bytes");
                        assert_eq!(
                            disk::read_dir(root)?.collect::<io::Result<Vec<_>>>()?.len(),
                            3,
                            "part leaked"
                        );
                    }
                }
                apply(&target, action(), &ctx)?;
                assert_ne!(disk::read(&target)?, original, "unprotected edit ignored");
            }
            Ok(())
        }

        #[test]
        fn resolution_budget() {
            use rustix::io::Errno;
            for (errno, limit) in [(Errno::AGAIN, 4), (Errno::ACCESS, 1)] {
                let mut calls = 0;
                let result = crate::namespace::retry(|| {
                    calls += 1;
                    Err::<(), _>(errno)
                });
                assert_eq!(result, Err(errno), "lost errno");
                assert_eq!(calls, limit, "wrong retry budget");
            }
        }

        #[test]
        fn confined_create() -> Result<()> {
            let temp = tempfile::tempdir()?;
            let root = temp.path();
            let dest = root.join("real");
            disk::create_dir(&dest)?;
            let link = root.join("link");
            std::os::unix::fs::symlink(&dest, &link)?;
            let ctx = OpContext::new(DirGeneration(1));
            let input = root.join("input");
            disk::write(&input, b"source")?;
            let create = |p: &Path| apply(p, Edit::Create(std::slice::from_ref(&input)), &ctx);
            assert!(create(&link.join("x.zip")).is_err(), "followed linked parent");
            let file = dest.join("x.zip");
            disk::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&file)?
                .write_all(b"winner")?;
            assert!(create(&file).is_err(), "overwrote competitor");
            assert_eq!(disk::read(file)?, b"winner", "competitor lost");
            assert_eq!(
                disk::read_dir(dest)?.collect::<io::Result<Vec<_>>>()?.len(),
                1,
                "leaked staging"
            );
            Ok(())
        }
    }
}
