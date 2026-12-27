//! SSH trust files. Only the application directory may receive a new key.
use crate::{
    Result,
    StorageError::{HostKey, Invalid},
};
use hics_fm_vfs::resolution::{read_pin, retry, state_directory};
use russh::keys::{self, PublicKey};
use rustix::{
    fs::{self, Mode, OFlags, ResolveFlags},
    io::Errno,
};
use std::{
    fs::{File, Metadata},
    io::Write,
    os::{
        fd::AsRawFd,
        unix::fs::{FileExt, MetadataExt},
    },
    path::{Path, PathBuf},
};

const LIMIT: u64 = 16 * 1024 * 1024;
const NAME: &str = "known_hosts";
const RESOLVE: ResolveFlags =
    ResolveFlags::BENEATH.union(ResolveFlags::NO_MAGICLINKS).union(ResolveFlags::NO_SYMLINKS);

fn directory(path: &Path, create: bool) -> Result<Option<File>> {
    match state_directory(path, create) {
        Ok(file) => Ok(Some(file)),
        Err(e) if !create && e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(HostKey),
    }
}

fn open(dir: &File, flags: OFlags, mode: Mode) -> rustix::io::Result<File> {
    retry(|| {
        fs::openat2(
            dir,
            NAME,
            flags | OFlags::CLOEXEC | OFlags::NONBLOCK | OFlags::NOFOLLOW,
            mode,
            RESOLVE,
        )
    })
    .map(File::from)
}

fn stamp(meta: &Metadata) -> (u64, u64, u64, i64, i64) {
    (meta.dev(), meta.ino(), meta.len(), meta.ctime(), meta.ctime_nsec())
}

struct Source {
    file: File,
    before: Metadata,
}
impl Source {
    fn load(dir: &File) -> Result<Option<Self>> {
        let file = match open(dir, OFlags::RDONLY, Mode::empty()) {
            Ok(file) => file,
            Err(Errno::NOENT) => return Ok(None),
            Err(_) => return Err(HostKey),
        };
        let before = file.metadata().map_err(|_| HostKey)?;
        if !before.is_file() || before.len() > LIMIT {
            return Err(HostKey);
        }
        Ok(Some(Self { file, before }))
    }

    fn matches(&self, host: &str, port: u16) -> Result<Vec<PublicKey>> {
        // russh 0.60 accepts only paths and treats an open failure as an empty
        // database. Check the same procfs route on both sides of the call.
        // Never pass the original (replaceable) name to its parser.
        let verify = || {
            let reader = read_pin(&self.file).map_err(|_| HostKey)?;
            let current = reader.metadata().map_err(|_| HostKey)?;
            if stamp(&current) != stamp(&self.before) {
                return Err(HostKey);
            }
            Ok(())
        };
        verify()?;
        let path = format!("/proc/thread-self/fd/{}", self.file.as_raw_fd());
        let keys =
            keys::known_hosts::known_host_keys_path(host, port, path).map_err(|_| HostKey)?;
        verify()?;
        Ok(keys.into_iter().map(|(_, key)| key).collect())
    }
}

fn lookup(local: Option<&Source>, ssh: &Path, host: &str, port: u16) -> Result<Vec<PublicKey>> {
    if let Some(source) = local {
        let keys = source.matches(host, port)?;
        if !keys.is_empty() {
            return Ok(keys);
        }
    }
    let Some(dir) = directory(ssh, false)? else { return Ok(Vec::new()) };
    let Some(source) = Source::load(&dir)? else { return Ok(Vec::new()) };
    source.matches(host, port)
}

fn roots(host: &str) -> Result<(PathBuf, PathBuf)> {
    if host.is_empty()
        || host.contains([',', '|', '*', '?', '%', '#'])
        || host.chars().any(char::is_whitespace)
    {
        return Err(Invalid);
    }
    let home = PathBuf::from(std::env::var_os("HOME").ok_or(HostKey)?);
    if !home.is_absolute() {
        return Err(HostKey);
    }
    Ok((crate::profile::paths()?.data.join("hics-files"), home.join(".ssh")))
}

/// # Errors
/// A failed lookup must not trigger first-use approval.
pub(in crate::native) fn known_keys(host: &str, port: u16) -> Result<Vec<PublicKey>> {
    let (app, ssh) = roots(host)?;
    let dir = directory(&app, false)?;
    let local = dir.as_ref().map(Source::load).transpose()?.flatten();
    lookup(local.as_ref(), &ssh, host, port)
}

/// # Errors
/// Reject mismatches and concurrent database replacement.
pub(in crate::native) fn remember_key(host: &str, port: u16, key: &PublicKey) -> Result<()> {
    let (app, ssh) = roots(host)?;
    remember(&app, &ssh, host, port, key)
}

fn remember(app: &Path, ssh: &Path, host: &str, port: u16, key: &PublicKey) -> Result<()> {
    let dir = directory(app, true)?.ok_or(HostKey)?;
    fs::flock(&dir, fs::FlockOperation::NonBlockingLockExclusive).map_err(|_| HostKey)?;
    let local = Source::load(&dir)?;
    let trusted = lookup(local.as_ref(), ssh, host, port)?;
    if !trusted.is_empty() {
        return if trusted.contains(key) { Ok(()) } else { Err(HostKey) };
    }
    let endpoint = if port == 22 { host.to_owned() } else { format!("[{host}]:{port}") };
    let line = format!("{endpoint} {}\n", key.to_openssh().map_err(|_| HostKey)?);
    append(&dir, local.as_ref(), line.as_bytes())
}

fn append(dir: &File, local: Option<&Source>, line: &[u8]) -> Result<()> {
    let (mut output, separator, len) = if let Some(source) = local {
        let file =
            open(dir, OFlags::WRONLY | OFlags::APPEND, Mode::empty()).map_err(|_| HostKey)?;
        let current = file.metadata().map_err(|_| HostKey)?;
        if current.nlink() != 1 || stamp(&current) != stamp(&source.before) {
            return Err(HostKey);
        }
        let mut last = [b'\n'];
        if current.len() != 0 {
            source.file.read_exact_at(&mut last, current.len() - 1).map_err(|_| HostKey)?;
        }
        (file, last[0] != b'\n', current.len())
    } else {
        // If another writer created the file after the trust check, refuse.
        let file =
            open(dir, OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL, Mode::RUSR | Mode::WUSR)
                .map_err(|_| HostKey)?;
        (file, false, 0)
    };
    let mut record = Vec::with_capacity(line.len() + 1);
    if separator {
        record.push(b'\n');
    }
    record.extend_from_slice(line);
    if len + record.len() as u64 > LIMIT {
        return Err(HostKey);
    }
    output.write_all(&record).map_err(|_| HostKey)?;
    output.sync_all().map_err(|_| HostKey)?;
    dir.sync_all().map_err(|_| HostKey)
}

#[cfg(test)]
mod tests {
    use super::*;
    use russh::keys::ssh_key::public::{Ed25519PublicKey, KeyData};
    use std::{fs as disk, os::unix::fs::symlink};
    type Check = std::result::Result<(), Box<dyn std::error::Error>>;
    fn key(byte: u8) -> PublicKey {
        PublicKey::new(KeyData::Ed25519(Ed25519PublicKey([byte; 32])), "")
    }

    #[test]
    fn host_priority_read_only_fallback_and_persistent_nonstandard_port() -> Check {
        let temp = tempfile::tempdir()?;
        let ssh = temp.path().join(".ssh");
        let app = temp.path().join("data/hics-files");
        disk::create_dir(&ssh)?;
        let original = format!("server.test {}\n", key(1).to_openssh()?);
        disk::write(ssh.join(NAME), &original)?;
        assert_eq!(remember(&app, &ssh, "server.test", 22, &key(2)), Err(HostKey));
        hics_fm_test_fs::assert_absent!(app.join(NAME));
        remember(&app, &ssh, "server.test", 2222, &key(2))?;
        let bytes = disk::read(app.join(NAME))?;
        remember(&app, &ssh, "server.test", 2222, &key(2))?;
        assert_eq!(disk::read(app.join(NAME))?, bytes);
        assert_eq!(disk::metadata(app.join(NAME))?.mode() & 0o777, 0o600);
        assert_eq!(disk::read_to_string(ssh.join(NAME))?, original);
        let dir = File::open(&app)?;
        let local = Source::load(&dir)?;
        assert_eq!(lookup(local.as_ref(), &ssh, "server.test", 2222)?, vec![key(2)]);
        assert_eq!(lookup(local.as_ref(), &ssh, "server.test", 22)?, vec![key(1)]);
        disk::write(app.join(NAME), format!("server.test {}", key(2).to_openssh()?))?;
        remember(&app, &ssh, "next.test", 22, &key(3))?;
        let local = Source::load(&dir)?;
        assert_eq!(lookup(local.as_ref(), &ssh, "server.test", 22)?, vec![key(2)]);
        assert_eq!(lookup(local.as_ref(), &ssh, "next.test", 22)?, vec![key(3)]);
        Ok(())
    }

    #[test]
    fn host_file_swaps_and_concurrent_creation_never_receive_an_append() -> Check {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join(NAME);
        let dir = File::open(temp.path())?;
        let checked = Source::load(&dir)?;
        disk::write(&path, b"first")?;
        assert_eq!(append(&dir, checked.as_ref(), b"unexpected"), Err(HostKey));
        let old = Source::load(&dir)?.ok_or(HostKey)?;
        disk::rename(&path, temp.path().join("old"))?;
        disk::write(&path, b"other")?;
        assert_eq!(append(&dir, Some(&old), b"unexpected"), Err(HostKey));
        assert_eq!(disk::read(&path)?, b"other");
        assert_eq!(disk::read(temp.path().join("old"))?, b"first");
        disk::remove_file(&path)?;
        symlink("old", &path)?;
        assert_eq!(Source::load(&dir).err(), Some(HostKey));
        assert_eq!(append(&dir, Some(&old), b"unexpected"), Err(HostKey));
        disk::remove_file(&path)?;
        disk::hard_link(temp.path().join("old"), &path)?;
        let local = Source::load(&dir)?;
        assert_eq!(append(&dir, local.as_ref(), b"unexpected"), Err(HostKey));
        assert_eq!(disk::read(&path)?, b"first");
        Ok(())
    }

    #[test]
    fn host_file_rejects_redirected_ancestors_oversize_and_invalid_reads() -> Check {
        let temp = tempfile::tempdir()?;
        let dir = File::open(temp.path())?;
        let path = temp.path().join(NAME);
        let alias = temp.path().join("alias");
        symlink(temp.path(), &alias)?;
        assert_eq!(directory(&alias.join("private"), true).err(), Some(HostKey));
        hics_fm_test_fs::assert_absent!(temp.path().join("private"));
        File::create(&path)?.set_len(LIMIT + 1)?;
        assert_eq!(Source::load(&dir).err(), Some(HostKey));
        disk::write(&path, [0xff])?;
        assert_eq!(lookup(None, temp.path(), "server.test", 22), Err(HostKey));
        disk::remove_file(&path)?;
        disk::create_dir(&path)?;
        assert_eq!(lookup(None, temp.path(), "server.test", 22), Err(HostKey));
        Ok(())
    }
}
