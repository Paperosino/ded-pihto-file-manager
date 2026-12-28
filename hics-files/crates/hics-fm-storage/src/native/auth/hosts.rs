//! SSH trust files. Only the application directory may receive a new key.
use crate::{
    Result,
    StorageError::{HostKey, Invalid},
};
use hics_fm_vfs::resolution::{retry, state_directory};
use ring::hmac;
use russh::keys::{self, PublicKey, ssh_key::known_hosts::HostPatterns};
use rustix::{
    fs::{self, Mode, OFlags, ResolveFlags},
    io::Errno,
};
use std::{
    fs::{File, Metadata},
    io::Write,
    os::unix::fs::{FileExt, MetadataExt},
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

#[must_use = "check the descriptor or reject the trust file"]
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
        // russh 0.60's path lookup treats failed opens as an empty database.
        // Read exactly the bounded snapshot through the open file instead.
        let verify = || {
            let current = self.file.metadata().map_err(|_| HostKey)?;
            if stamp(&current) != stamp(&self.before) {
                return Err(HostKey);
            }
            Ok(())
        };
        verify()?;
        let mut bytes = vec![0; usize::try_from(self.before.len()).map_err(|_| HostKey)?];
        self.file.read_exact_at(&mut bytes, 0).map_err(|_| HostKey)?;
        let text = std::str::from_utf8(&bytes).map_err(|_| HostKey)?;
        let keys = parse_records(text, &endpoint(host, port))?;
        verify()?;
        Ok(keys)
    }
}

fn endpoint(host: &str, port: u16) -> String {
    if port == 22 { host.to_owned() } else { format!("[{host}]:{port}") }
}

fn matches_name(names: &str, target: &str) -> Result<bool> {
    for name in names.split(',') {
        if name.starts_with('|') {
            let HostPatterns::HashedName { salt, hash } =
                name.parse::<HostPatterns>().map_err(|_| HostKey)?
            else {
                return Err(HostKey);
            };
            // OpenSSH |1| stores a 20-byte HMAC-SHA1. The SSH parser
            // decodes into a fixed buffer, so reject truncated encodings.
            if salt.is_empty()
                || name
                    .rsplit('|')
                    .next()
                    .is_none_or(|tag| tag.len() != 28 || !tag.ends_with('=') || tag.ends_with("=="))
            {
                return Err(HostKey);
            }
            let key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, &salt);
            if hmac::verify(&key, target.as_bytes(), &hash).is_ok() {
                return Ok(true);
            }
        } else if name == target {
            return Ok(true);
        }
    }
    Ok(false)
}

fn parse_records(text: &str, target: &str) -> Result<Vec<PublicKey>> {
    let mut keys = Vec::new();
    for line in text.lines() {
        let mut fields = line.split_ascii_whitespace();
        let Some(first) = fields.next() else { continue };
        if first.starts_with('#') {
            continue;
        }
        let marked = first.starts_with('@');
        let names = if marked { fields.next().ok_or(HostKey)? } else { first };
        if !matches_name(names, target)? {
            continue;
        }
        // Never accept a revoked key or a CA as an ordinary server key.
        if marked {
            return Err(HostKey);
        }
        let algorithm = fields.next().ok_or(HostKey)?;
        let raw = fields.next().ok_or(HostKey)?;
        let key = keys::parse_public_key_base64(raw).map_err(|_| HostKey)?;
        if key.algorithm().as_str() != algorithm {
            return Err(HostKey);
        }
        keys.push(key);
    }
    Ok(keys)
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
    let endpoint = endpoint(host, port);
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
        (file, last != [b'\n'], current.len())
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
    fn pinned_lookup_matches_openssh_hashes_aliases_and_multiple_keys() -> Check {
        // Generated with ssh-keygen -H and checked with ssh-keygen -F '[server.test]:2222'.
        let hashed = "|1|U/rzboxR024wn3iQ/k21z7/VLA4=|ihW7hnJZUjUytmbj3W3leLjEzQU=";
        let temp = tempfile::tempdir()?;
        let path = temp.path().join(NAME);
        let text = format!(
            "# ignored\n{hashed} {} comment\r\nother,server.test\t{}\nserver.test {}",
            key(1).to_openssh()?,
            key(2).to_openssh()?,
            key(3).to_openssh()?,
        );
        disk::write(&path, text)?;
        let file = Source::load(&File::open(temp.path())?)?.ok_or(HostKey)?;
        assert_eq!(file.matches("server.test", 2222)?, vec![key(1)]);
        assert_eq!(file.matches("server.test", 22)?, vec![key(2), key(3)]);
        assert_eq!(file.matches("other", 22)?, vec![key(2)]);
        assert!(file.matches("other", 2222)?.is_empty(), "port alias inherited a key");
        disk::write(&path, b"")?;
        assert_eq!(file.matches("server.test", 22), Err(HostKey));
        Ok(())
    }

    #[test]
    fn unreadable_or_invalid_trust_records_never_offer_first_use() -> Check {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join(NAME);
        disk::write(&path, b"server.test ssh-ed25519 invalid")?;
        let file = File::options().write(true).open(&path)?;
        let source = Source { before: file.metadata()?, file };
        assert_eq!(source.matches("server.test", 22), Err(HostKey));
        let valid = key(1).to_openssh()?;
        for entry in [
            format!("@revoked server.test {valid}"),
            format!("@cert-authority server.test {valid}"),
            format!("|1|AAAA|AAAA {valid}"),
            format!("server.test {valid}\nserver.test ssh-ed25519 invalid"),
            format!("server.test {}", valid.replace("ssh-ed25519", "ssh-rsa")),
            "server.test ssh-ed25519".to_owned(),
        ] {
            disk::write(&path, &entry)?;
            assert_eq!(lookup(None, temp.path(), "server.test", 22), Err(HostKey));
            assert_eq!(disk::read_to_string(&path)?, entry);
        }
        Ok(())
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
