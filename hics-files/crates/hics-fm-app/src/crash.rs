//! Local Rust panic diagnostics. Never serialize the panic payload, arguments,
//! thread name, backtrace text, runtime paths or environment. No transport.
use rustix::fs::{self, Mode, OFlags};
use std::fs::File;
use std::hash::{Hash, Hasher};
use std::io::{self, Read, Write};

use std::path::{Component, Path, PathBuf};
use std::time::Instant;

const NAME: &str = "last-panic.json";
const READ: OFlags = OFlags::RDONLY.union(OFlags::CLOEXEC).union(OFlags::NOFOLLOW);
const LIMIT: u64 = 512;
const RESOLVE: fs::ResolveFlags = fs::ResolveFlags::BENEATH
    .union(fs::ResolveFlags::NO_MAGICLINKS)
    .union(fs::ResolveFlags::NO_SYMLINKS);

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Report {
    schema: u8,
    version: String,
    site_hash: u64,
    uptime_s: u64,
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct NativeReport {
    schema: u8,
    version: String,
    signal: String,
}

fn path() -> Option<PathBuf> {
    let absolute = |name| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    absolute("XDG_STATE_HOME")
        .or_else(|| absolute("HOME").map(|p| p.join(".local/state")))
        .map(|p| p.join("hics-fm/crashes"))
}

fn directory(path: &Path, create: bool) -> io::Result<File> {
    // endpoint rejects relative paths, parent traversal and symlinks before
    // we consider creation. Keep the walk for paths longer than one syscall.
    let dir = match hics_fm_vfs::resolution::endpoint(path, READ | OFlags::DIRECTORY) {
        Ok(dir) => dir,
        Err(rustix::io::Errno::NOENT) if create => walk_directory(path, true)?,
        Err(rustix::io::Errno::NAMETOOLONG) => walk_directory(path, create)?,
        Err(error) => return Err(error.into()),
    };
    let stat = fs::fstat(&dir)?;
    if stat.st_uid != rustix::process::getuid().as_raw() || stat.st_mode & 0o077 != 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(dir)
}

fn walk_directory(path: &Path, create: bool) -> io::Result<File> {
    let mut dir = fs::open("/", OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC, Mode::empty())?;
    let mut parts = path.components().peekable();
    while let Some(component) = parts.next() {
        let Component::Normal(name) = component else { continue };
        let flags = if parts.peek().is_none() { READ } else { OFlags::PATH | OFlags::CLOEXEC };
        let open = || {
            hics_fm_vfs::resolution::retry(|| {
                fs::openat2(&dir, name, flags | OFlags::DIRECTORY, Mode::empty(), RESOLVE)
            })
        };
        dir = match open() {
            Err(rustix::io::Errno::NOENT) if create => {
                match fs::mkdirat(&dir, name, Mode::RWXU) {
                    Ok(()) | Err(rustix::io::Errno::EXIST) => {},
                    Err(error) => return Err(error.into()),
                }
                open()?
            },
            result => result?,
        };
    }
    Ok(dir.into())
}

fn save(dir: &File, report: &Report) -> io::Result<()> {
    let tmp = format!(".pending-{}", std::process::id());
    let mut file = File::from(hics_fm_vfs::resolution::retry(|| {
        fs::openat2(
            dir,
            tmp.as_str(),
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
            RESOLVE,
        )
    })?);
    let result = (|| -> io::Result<()> {
        serde_json::to_writer(&mut file, report)?;
        file.sync_all()?;
        fs::renameat(dir, tmp.as_str(), dir, NAME)?;
        Ok(())
    })();
    if result.is_err() {
        fs::unlinkat(dir, tmp.as_str(), fs::AtFlags::empty())?;
    }
    result?;
    dir.sync_all()
}

pub(super) fn install() {
    let start = Instant::now();
    // Keep the same directory inode for both handlers, including after a rename.
    let destination = path().and_then(|path| directory(&path, true).ok());
    if let Some(pinned) = destination.as_ref().and_then(|dir| dir.try_clone().ok()) {
        hics_fm_qt::install_native_report(pinned);
    }
    std::panic::set_hook(Box::new(move |info| {
        let mut site = std::collections::hash_map::DefaultHasher::new();
        if let Some(loc) = info.location() {
            loc.file().hash(&mut site);
            loc.line().hash(&mut site);
            loc.column().hash(&mut site);
        }
        let report = Report {
            schema: 1,
            version: env!("CARGO_PKG_VERSION").to_owned(),
            site_hash: site.finish(),
            uptime_s: start.elapsed().as_secs(),
        };
        let saved = destination.as_ref().is_some_and(|p| save(p, &report).is_ok());
        // Last-resort stderr diagnostic. Do not recurse if the sink is closed.
        writeln!(
            io::stderr().lock(),
            "HICS Files Rust panic. Local report saved={saved}. No upload."
        )
        .ok();
    }));
}

fn read_record(path: &Path, name: &str) -> io::Result<Vec<u8>> {
    let dir = directory(path, false)?;
    let fd = hics_fm_vfs::resolution::retry(|| {
        fs::openat2(&dir, name, READ | OFlags::NONBLOCK, Mode::empty(), RESOLVE)
    })?;
    let meta = fs::fstat(&fd)?;
    if fs::FileType::from_raw_mode(meta.st_mode) != fs::FileType::RegularFile
        || meta.st_uid != rustix::process::getuid().as_raw()
        || meta.st_mode & 0o077 != 0
        || meta.st_nlink != 1
        || meta.st_size > 512
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let mut bytes = Vec::new();
    File::from(fd).take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() > 512 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}

fn valid_version(version: &str) -> bool {
    let mut parts = version.split('.');
    (0..3).all(|_| {
        parts
            .next()
            .is_some_and(|s| s.bytes().all(|b| b.is_ascii_digit()) && s.parse::<u32>().is_ok())
    }) && parts.next().is_none()
}

fn load(path: &Path) -> io::Result<Report> {
    let report: Report = serde_json::from_slice(&read_record(path, NAME)?)
        .map_err(|_| io::ErrorKind::InvalidData)?;
    if report.schema != 1 || !valid_version(&report.version) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(report)
}

pub(super) fn show(mut out: impl Write, native: bool) -> io::Result<()> {
    let path = path().ok_or(io::ErrorKind::NotFound)?;
    if native {
        let record: NativeReport = serde_json::from_slice(&read_record(&path, "last-native.json")?)
            .map_err(|_| io::ErrorKind::InvalidData)?;
        if record.schema != 1
            || !valid_version(&record.version)
            || !matches!(
                record.signal.as_str(),
                "SIGABRT" | "SIGBUS" | "SIGFPE" | "SIGILL" | "SIGSEGV"
            )
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        serde_json::to_writer(&mut out, &record)?;
    } else {
        serde_json::to_writer(&mut out, &load(&path)?)?;
    }
    writeln!(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::DirBuilder;
    use std::os::unix::fs::DirBuilderExt;
    use std::os::unix::fs::{MetadataExt, symlink};

    #[test]
    fn existing_report_directory_still_requires_private_permissions() -> io::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir()?;
        let path = root.path().join("state/hics-fm/crashes");
        assert_eq!(directory(&path, false).err().map(|e| e.kind()), Some(io::ErrorKind::NotFound));
        let created = directory(&path, true)?;
        let reopened = directory(&path, true)?;
        assert_eq!(created.metadata()?.ino(), reopened.metadata()?.ino());
        created.set_permissions(std::fs::Permissions::from_mode(0o750))?;
        for create in [false, true] {
            assert_eq!(
                directory(&path, create).err().map(|e| e.kind()),
                Some(io::ErrorKind::PermissionDenied)
            );
        }
        Ok(())
    }

    #[test]
    fn report_stays_in_original_directory_after_swap() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let initial = root.path().join("initial");
        let retired = root.path().join("retired");
        let pinned = directory(&initial, true)?;
        std::fs::rename(&initial, &retired)?;
        DirBuilder::new().mode(0o700).create(&initial)?;
        save(
            &pinned,
            &Report { schema: 1, version: "0.1.0".to_owned(), site_hash: 7, uptime_s: 4 },
        )?;
        assert_eq!(load(&retired)?.site_hash, 7, "the original directory receives the report");
        assert!(
            std::fs::read_dir(initial)?.next().is_none(),
            "replacement directory must stay empty"
        );
        Ok(())
    }

    #[test]
    fn linked_ancestor_cannot_receive_crash_state() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let outside = tempfile::tempdir()?;
        let alias = root.path().join("alias");
        symlink(outside.path(), &alias)?;
        assert!(directory(&alias.join("crashes"), true).is_err(), "linked ancestor must fail");
        assert!(
            directory(&root.path().join("missing/../crashes"), true).is_err(),
            "reject parent traversal before creating components"
        );
        assert_eq!(
            std::fs::read_dir(root.path())?
                .map(|e| e.map(|e| e.path()))
                .collect::<io::Result<Vec<_>>>()?,
            vec![alias],
            "no intermediate components may be created"
        );
        assert!(
            std::fs::read_dir(outside.path())?.next().is_none(),
            "target of ancestor link must stay empty"
        );
        Ok(())
    }

    #[test]
    fn panic_is_recorded_without_payload() -> Result<(), Box<dyn std::error::Error>> {
        const TOKEN: &str = "HICS_TEST_PRIVATE_PANIC_CHILD";
        if let Some(value) = std::env::var_os(TOKEN) {
            install();
            let worker = std::thread::spawn(move || {
                #[expect(
                    clippy::panic,
                    reason = "exercise the panic hook only in the isolated test child"
                )]
                std::panic::panic_any(value);
            });
            assert!(worker.join().is_err(), "worker unexpectedly survived");
            return Ok(());
        }
        let profile = tempfile::tempdir()?;
        let sentinel = "fixture-secret-check";
        let result = std::process::Command::new(std::env::current_exe()?)
            .env_clear()
            .env("XDG_STATE_HOME", profile.path())
            .env(TOKEN, sentinel)
            .args(["--exact", "crash::tests::panic_is_recorded_without_payload", "--nocapture"])
            .output()?;
        assert!(result.status.success(), "worker panic killed the host");
        assert!(
            String::from_utf8_lossy(&result.stderr)
                .contains("HICS Files Rust panic. Local report saved=true"),
            "missing private panic diagnostic"
        );
        let dir = profile.path().join("hics-fm/crashes");
        let file = dir.join(NAME);
        assert_eq!(file.metadata()?.mode() & 0o777, 0o600, "private report");
        let record = load(&dir)?;
        assert_eq!(record.version, env!("CARGO_PKG_VERSION"), "version");
        for bytes in [result.stderr, result.stdout, std::fs::read(file)?] {
            assert!(!String::from_utf8_lossy(&bytes).contains(sentinel), "panic leaked payload");
        }
        Ok(())
    }

    #[test]
    fn report_never_follows_a_link_or_displays_extra_fields() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let dir = root.path().join("crash");
        let other = root.path().join("other");
        std::fs::write(&other, "private")?;
        DirBuilder::new().mode(0o700).create(&dir)?;
        let file = dir.join(NAME);
        symlink(&other, &file)?;
        assert!(load(&dir).is_err(), "must refuse symlink");
        save(
            &directory(&dir, false)?,
            &Report { schema: 1, version: "0.1.0".to_owned(), site_hash: 2, uptime_s: 3 },
        )?;
        assert_eq!(std::fs::read_to_string(other)?, "private", "referent must remain untouched");
        std::fs::write(
            file,
            r#"{"schema":1,"version":"0.1.0","site_hash":2,"uptime_s":3,"path":"private"}"#,
        )?;
        assert!(load(&dir).is_err(), "unknown fields must fail closed");
        Ok(())
    }
}
