//! Private, short-lived exports of regular archive members for native drag offers.
use super::{Address, Archive, DEFAULT_CHUNK};
use hics_fm_core::Uri;
use hics_fm_vfs::{OpContext, StreamEvidence};
use rustix::fs::{FlockOperation, Mode, OFlags, ResolveFlags, flock};
use std::{
    fs::{self, File},
    io::Write,
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, MetadataExt},
    },
    path::Path,
    time::Duration,
};

use crate::Result;
const LIMIT: u64 = 2 << 30;
const TTL: Duration = Duration::from_secs(3600);

/// Drop on every outcome, including rejected offers and failed publication.
pub struct Export {
    _directory: tempfile::TempDir,
    _lock: File,
    urls: Vec<String>,
}
impl Export {
    /// Hand off a verified file to an external application until the hourly expiry.
    pub fn retain_until_expiry(self) {
        let _path = self._directory.into_path();
    }

    /// Fully encoded local URIs, available only while this lease is held.
    pub fn urls(&self) -> &[String] {
        &self.urls
    }
}

fn private_dir(root: &Path) -> Result<()> {
    if !root.is_absolute() {
        return Err("relative cache root".into());
    }
    fs::DirBuilder::new().recursive(true).mode(0o700).create(root)?;
    let meta = root.symlink_metadata()?;
    if !meta.is_dir()
        || meta.mode() & 0o077 != 0
        || meta.uid() != rustix::process::geteuid().as_raw()
    {
        return Err("untrusted archive cache".into());
    }
    Ok(())
}
fn lock(dir: &Path) -> Result<File> {
    let file = crate::namespace::entry(dir, OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW)?;
    flock(&file, FlockOperation::NonBlockingLockExclusive)?;
    Ok(file)
}
/// Reap abandoned sessions only. A second application cannot expire an active drag.
pub fn sweep(root: &Path) -> Result<()> {
    private_dir(root)?;
    for item in fs::read_dir(root)? {
        let item = item?;
        let name = item.file_name();
        let Some(suffix) = name.as_bytes().strip_prefix(b"offer-") else { continue };
        if suffix.len() != 16 || !suffix.iter().all(u8::is_ascii_alphanumeric) {
            continue;
        }
        let path = item.path();
        let Ok(guard) = lock(&path) else { continue };
        let m = guard.metadata()?;
        if m.modified()?.elapsed().is_ok_and(|age| age >= TTL)
            && path.symlink_metadata().is_ok_and(|now| now.ino() == m.ino() && now.dev() == m.dev())
        {
            fs::remove_dir_all(path)?;
        }
    }
    Ok(())
}

/// Materialize a selection, publishing no URL until every checksum has passed.
pub fn prepare(root: &Path, entries: Vec<String>, cx: &OpContext) -> Result<Export> {
    if entries.is_empty() || entries.len() > 10000 {
        return Err("invalid selection".into());
    }
    private_dir(root)?;
    let directory = tempfile::Builder::new().prefix("offer-").rand_bytes(16).tempdir_in(root)?;
    let guard = lock(directory.path())?;
    let mut urls = Vec::with_capacity(entries.len());
    let mut remaining = LIMIT;
    for uri in entries {
        cx.check()?;
        let address = Address::parse(&uri, 1)?;
        let name = address.inner.rsplit(|c| *c == b'/').next().ok_or("missing name")?;
        if matches!(name, b"" | b"." | b"..") {
            return Err("invalid name".into());
        }
        let path = directory.path().join(std::ffi::OsStr::from_bytes(name));
        let archive = Archive::open_top_level(address, DEFAULT_CHUNK, cx)?;
        let mut stream = archive.into_stream(uri, StreamEvidence::new(), cx)?;
        remaining =
            remaining.checked_sub(stream.declared_size()).ok_or("archive drag exceeds 2 GiB")?;
        let mut dst = crate::namespace::confined(
            &guard,
            path.file_name().ok_or("missing drag target")?,
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW,
            Mode::from_raw_mode(0o600),
            ResolveFlags::NO_XDEV,
        )?;
        loop {
            let bytes = stream.read_next_chunk(256 * 1024, cx)?;
            if bytes.is_empty() {
                break;
            }
            dst.write_all(&bytes)?;
        }
        stream.finish_verification(cx)?;
        dst.flush()?;
        urls.push(Uri::from_absolute_bytes(path.as_os_str().as_bytes())?.as_str().to_owned());
    }
    let current = crate::namespace::entry(directory.path(), OFlags::PATH | OFlags::DIRECTORY)?;
    let expected = guard.metadata()?;
    let found = current.metadata()?;
    if (expected.dev(), expected.ino()) != (found.dev(), found.ino()) {
        return Err("archive drag directory replaced".into());
    }
    Ok(Export { _directory: directory, _lock: guard, urls })
}
