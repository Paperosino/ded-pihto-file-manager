//! Local Rust panic diagnostics. Never serialize the panic payload, arguments,
//! thread name, backtrace text, runtime paths or environment. No transport.
use rustix::fs::{self, Mode, OFlags};
use std::fs::{DirBuilder, File};
use std::hash::{Hash, Hasher};
use std::io::{self, Read, Write};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::time::Instant;

const NAME: &str = "last-panic.json";
const READ: OFlags = OFlags::RDONLY.union(OFlags::CLOEXEC).union(OFlags::NOFOLLOW);
const LIMIT: u64 = 512;

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Report {
    schema: u8,
    version: String,
    site_hash: u64,
    uptime_s: u64,
}

fn path() -> Option<PathBuf> {
    let absolute = |name| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    absolute("XDG_STATE_HOME")
        .or_else(|| absolute("HOME").map(|p| p.join(".local/state")))
        .map(|p| p.join("hics-fm/crashes"))
}

fn directory(path: &Path) -> io::Result<File> {
    let dir = fs::open(path, READ | OFlags::DIRECTORY, Mode::empty())?;
    let stat = fs::fstat(&dir)?;
    if stat.st_uid != rustix::process::getuid().as_raw() || stat.st_mode & 0o077 != 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(dir.into())
}

fn save(path: &Path, report: &Report) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(path)?;
    let dir = directory(path)?;
    let tmp = format!(".pending-{}", std::process::id());
    let mut file = File::from(fs::openat(
        &dir,
        tmp.as_str(),
        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::RUSR | Mode::WUSR,
    )?);
    let result = (|| -> io::Result<()> {
        serde_json::to_writer(&mut file, report)?;
        file.sync_all()?;
        fs::renameat(&dir, tmp.as_str(), &dir, NAME)?;
        Ok(())
    })();
    if result.is_err() {
        fs::unlinkat(&dir, tmp.as_str(), fs::AtFlags::empty())?;
    }
    result?;
    dir.sync_all()
}

pub(super) fn install() {
    let start = Instant::now();
    let destination = path();
    if let Some(dir) = destination.as_deref() {
        if let Ok(pinned) =
            DirBuilder::new().recursive(true).mode(0o700).create(dir).and_then(|()| directory(dir))
        {
            hics_fm_qt::install_native_report(pinned);
        }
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
        let _ = writeln!(
            io::stderr().lock(),
            "HICS Files Rust panic. Local report saved={saved}. No upload."
        );
    }));
}

fn load(path: &Path) -> io::Result<Report> {
    let dir = directory(path)?;
    let fd = fs::openat(&dir, NAME, READ | OFlags::NONBLOCK, Mode::empty())?;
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
    let report: Report = serde_json::from_slice(&bytes).map_err(|_| io::ErrorKind::InvalidData)?;
    if bytes.len() > 512
        || report.schema != 1
        || report.version.is_empty()
        || !report.version.bytes().all(|b| b.is_ascii_digit() || b == b'.')
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(report)
}

pub(super) fn show(mut out: impl Write) -> io::Result<()> {
    let report = load(&path().ok_or(io::ErrorKind::NotFound)?)?;
    serde_json::to_writer(&mut out, &report)?;
    writeln!(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{MetadataExt, symlink};

    #[test]
    fn panic_is_recorded_without_payload() -> Result<(), Box<dyn std::error::Error>> {
        const TOKEN: &str = "HICS_TEST_PRIVATE_PANIC_CHILD";
        if let Some(value) = std::env::var_os(TOKEN) {
            install();
            #[expect(
                clippy::panic,
                reason = "exercise the panic hook only in the isolated test child"
            )]
            std::panic::panic_any(value);
        }
        let profile = tempfile::tempdir()?;
        let sentinel = "fixture-secret-check";
        let result = std::process::Command::new(std::env::current_exe()?)
            .env_clear()
            .env("XDG_STATE_HOME", profile.path())
            .env(TOKEN, sentinel)
            .args(["--exact", "crash::tests::panic_is_recorded_without_payload", "--nocapture"])
            .output()?;
        assert!(!result.status.success(), "child must exercise panic");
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
        save(&dir, &Report { schema: 1, version: "0.1.0".to_owned(), site_hash: 2, uptime_s: 3 })?;
        assert_eq!(std::fs::read_to_string(other)?, "private", "referent must remain untouched");
        std::fs::write(
            file,
            r#"{"schema":1,"version":"0.1.0","site_hash":2,"uptime_s":3,"path":"private"}"#,
        )?;
        assert!(load(&dir).is_err(), "unknown fields must fail closed");
        Ok(())
    }
}
