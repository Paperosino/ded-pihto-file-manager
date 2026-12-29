//! Private, short-lived exports of regular archive members for native drag offers.
use super::{Address, Archive, DEFAULT_CHUNK};
use crate::{Result, namespace::confined};
use hics_fm_core::Uri;
use hics_fm_vfs::{OpContext, StreamEvidence};
use rustix::fs::{self, AtFlags, FlockOperation, Mode, OFlags, ResolveFlags, flock};
use std::{
    fs::File,
    io::Write,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::Path,
    time::Duration,
};
const LIMIT: u64 = 2 << 30;
const TTL: Duration = Duration::from_secs(3600);
const DIRECTORY: OFlags = OFlags::RDONLY.union(OFlags::DIRECTORY);

/// Drop on every outcome, including rejected offers and failed publication.
pub struct Export {
    directory: Offer,
    urls: Vec<String>,
}

struct Offer {
    parent: File,
    name: String,
    dir: File,
    cleanup: bool,
}
impl Export {
    /// Hand off a verified file to an external application until the hourly expiry.
    pub fn retain_until_expiry(mut self) {
        self.directory.cleanup = false;
    }

    /// Fully encoded local URIs, available only while this lease is held.
    pub fn urls(&self) -> &[String] {
        &self.urls
    }
}
impl Offer {
    fn create(root: &Path) -> Result<Self> {
        let parent = private_dir(root)?;
        // Keep the 16-character on-disk format used by the existing sweeper.
        let id = ulid::Ulid::generate().to_string();
        let name = format!("offer-{}", id.get(10..).ok_or("invalid offer id")?);
        fs::mkdirat(&parent, name.as_str(), Mode::RWXU)?;
        // If locking fails we have no verified inode to remove. A later
        // sweep may reclaim the empty, expired directory.
        let dir = lock(&parent, &name)?;
        Ok(Self { parent, name, dir, cleanup: true })
    }
    fn verify_url_root(&self, root: &Path) -> Result<()> {
        let current = crate::namespace::entry(root, DIRECTORY)?;
        if identity(&current)? != identity(&self.parent)? {
            return Err("archive cache replaced".into());
        }
        check(&current, &self.name, &self.dir)
    }
}
impl Drop for Offer {
    fn drop(&mut self) {
        if self.cleanup {
            // A failed cleanup stays eligible for the hourly sweep.
            let _cleanup = remove(&self.parent, &self.name, &self.dir);
        }
    }
}

fn private_dir(root: &Path) -> Result<File> {
    let dir = hics_fm_vfs::resolution::state_directory(root, true)?;
    let meta = dir.metadata()?;
    if meta.mode() & 0o077 != 0 || meta.uid() != rustix::process::geteuid().as_raw() {
        return Err("untrusted archive cache".into());
    }
    Ok(dir)
}

fn lock(parent: &File, name: &str) -> Result<File> {
    let dir = confined(parent, name, DIRECTORY, Mode::empty(), ResolveFlags::NO_XDEV)?;
    flock(&dir, FlockOperation::NonBlockingLockExclusive)?;
    if dir.metadata()?.uid() != rustix::process::geteuid().as_raw() {
        return Err("foreign drag offer".into());
    }
    Ok(dir)
}

fn rows(dir: &File) -> Result<fs::Dir> {
    let scan = confined(dir, c".", DIRECTORY, Mode::empty(), ResolveFlags::NO_XDEV)?;
    Ok(fs::Dir::new(scan)?)
}

fn identity(dir: &File) -> Result<(u64, u64)> {
    let meta = dir.metadata()?;
    Ok((meta.dev(), meta.ino()))
}

fn check(parent: &File, name: &str, dir: &File) -> Result<()> {
    let current = confined(
        parent,
        name,
        OFlags::PATH | OFlags::DIRECTORY,
        Mode::empty(),
        ResolveFlags::NO_XDEV,
    )?;
    if identity(&current)? != identity(dir)? {
        return Err("archive drag directory replaced".into());
    }
    Ok(())
}

// Drag offers are flat. Never recurse into an unexpected directory, follow
// symlinks or resolve an ancestor again during cleanup. The final comparison
// and unlinkat remain separate operations on Linux.
fn remove(parent: &File, name: &str, dir: &File) -> Result<()> {
    check(parent, name, dir)?;
    for item in rows(dir)? {
        let item = item?;
        let leaf = item.file_name();
        if matches!(leaf.to_bytes(), b"." | b"..") {
            continue;
        }
        fs::unlinkat(dir, leaf, AtFlags::empty())?;
    }
    check(parent, name, dir)?;
    fs::unlinkat(parent, name, AtFlags::REMOVEDIR)?;
    Ok(())
}

/// Reap abandoned sessions only. A second application cannot expire an active drag.
pub fn sweep(root: &Path) -> Result<()> {
    let parent = private_dir(root)?;
    for item in rows(&parent)? {
        let item = item?;
        let Ok(name) = item.file_name().to_str() else { continue };
        let Some(suffix) = name.strip_prefix("offer-") else { continue };
        if suffix.len() != 16 || !suffix.bytes().all(|c| c.is_ascii_alphanumeric()) {
            continue;
        }
        let Ok(dir) = lock(&parent, name) else { continue };
        if dir.metadata()?.modified()?.elapsed().is_ok_and(|age| age >= TTL) {
            remove(&parent, name, &dir)?;
        }
    }
    Ok(())
}

/// Materialize a selection, publishing no URL until every checksum has passed.
pub fn prepare(root: &Path, entries: Vec<String>, cx: &OpContext) -> Result<Export> {
    if entries.is_empty() || entries.len() > 10000 {
        return Err("invalid selection".into());
    }
    let directory = Offer::create(root)?;
    let base = root.join(&directory.name);
    let mut urls = Vec::with_capacity(entries.len());
    let mut remaining = LIMIT;
    for uri in entries {
        cx.check()?;
        let address = Address::parse(&uri, 1)?;
        let name = address.inner.rsplit(|c| *c == b'/').next().ok_or("missing name")?;
        if matches!(name, b"" | b"." | b"..") {
            return Err("invalid name".into());
        }
        let path = base.join(std::ffi::OsStr::from_bytes(name));
        let archive = Archive::open_top_level(address, DEFAULT_CHUNK, cx)?;
        let mut stream = archive.into_stream(uri, StreamEvidence::new(), cx)?;
        remaining =
            remaining.checked_sub(stream.declared_size()).ok_or("archive drag exceeds 2 GiB")?;
        let mut dst = crate::namespace::confined(
            &directory.dir,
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
    directory.verify_url_root(root)?;
    Ok(Export { directory, urls })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink, time::SystemTime};

    #[test]
    fn drag_drop_stays_with_renamed_parent_and_refuses_substituted_offer() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("drag");
        let saved = temp.path().join("saved");
        let offer = Offer::create(&root)?;
        let leaf = offer.name.clone();
        fs::write(root.join(&leaf).join("item"), b"payload")?;
        fs::rename(&root, &saved)?;
        let other = root.join(&leaf);
        fs::create_dir_all(&other)?;
        fs::write(other.join("item"), b"keep")?;
        assert!(offer.verify_url_root(&root).is_err(), "replaced parent accepted for URI handoff");
        drop(offer);
        assert_eq!(fs::read(other.join("item"))?, b"keep");
        assert_eq!(fs::read_dir(&saved)?.count(), 0);
        let offer = Offer::create(&saved)?;
        let original = saved.join(&offer.name);
        fs::rename(&original, saved.join("old"))?;
        fs::create_dir(&original)?;
        fs::write(original.join("sentinel"), b"keep")?;
        assert!(offer.verify_url_root(&saved).is_err(), "replaced offer accepted for URI handoff");
        drop(offer);
        assert_eq!(fs::read(original.join("sentinel"))?, b"keep");
        Ok(())
    }

    #[test]
    fn retained_drag_expires_without_following_external_links() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("drag");
        let outside = temp.path().join("outside");
        fs::write(&outside, b"keep")?;
        let directory = Offer::create(&root)?;
        let path = root.join(&directory.name);
        symlink(&outside, path.join("link"))?;
        directory.dir.set_modified(SystemTime::now() - TTL - Duration::from_secs(1))?;
        sweep(&root)?;
        assert!(path.is_dir(), "live lease swept");
        Export { directory, urls: Vec::new() }.retain_until_expiry();
        assert!(path.is_dir(), "retained lease removed too early");
        sweep(&root)?;
        assert_eq!(fs::read_dir(root)?.count(), 0);
        assert_eq!(fs::read(outside)?, b"keep");
        Ok(())
    }
}
