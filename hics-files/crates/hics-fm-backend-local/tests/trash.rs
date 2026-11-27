//! freedesktop trash-spec 1.0 behaviour on real temporary directories.
//!
//! Every test points XDG_DATA_HOME at a private directory, so the developer's real trash
//! is never touched. The environment is shared per process, so the tests serialise on a
//! mutex instead of re-initialising the trash between cases.
//!
//! The workspace lint policy denies `expect`/`unwrap`/`panic` even in tests, therefore
//! every helper returns `Result` and failures propagate with `?`.
use hics_fm_backend_local::trash;
use std::{error::Error, fs, os::unix::fs::MetadataExt, path::Path};

type TestResult = Result<(), Box<dyn Error>>;

/// Serialise every test: they share the XDG_DATA_HOME environment variable.
static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct Sandbox {
    _guard: std::sync::MutexGuard<'static, ()>,
    data: tempfile::TempDir,
    work: tempfile::TempDir,
}

impl Sandbox {
    fn new() -> Result<Self, Box<dyn Error>> {
        let guard = ENV_LOCK.lock().map_err(|_| "environment lock poisoned")?;
        let data = tempfile::tempdir()?;
        let work = tempfile::tempdir()?;
        // SAFETY: the mutex serialises access; no other test mutates the environment.
        unsafe {
            std::env::set_var("XDG_DATA_HOME", data.path());
        }
        Ok(Self { _guard: guard, data, work })
    }

    fn location(&self) -> trash::TrashLocation {
        trash::TrashLocation { root: self.data.path().join("Trash"), mount_scoped: false }
    }

    fn work(&self) -> &Path {
        self.work.path()
    }
}

fn write(path: &Path, body: &[u8]) -> Result<(), Box<dyn Error>> {
    fs::write(path, body)?;
    Ok(())
}

fn info_body(entry: &trash::TrashedObject) -> Result<String, Box<dyn Error>> {
    Ok(fs::read_to_string(&entry.info)?)
}

fn field<'a>(body: &'a str, key: &str) -> Option<&'a str> {
    body.lines().find_map(|line| line.strip_prefix(key))
}

#[test]
fn trash_moves_object_and_writes_spec_info() -> TestResult {
    let sandbox = Sandbox::new()?;
    let file = sandbox.work().join("report.txt");
    write(&file, b"report body")?;

    let trashed = trash::trash(&file)?;
    assert!(!file.exists(), "the original must be gone after trashing");
    assert_eq!(fs::read(&trashed.trashed)?, b"report body");

    let body = info_body(&trashed)?;
    assert!(body.starts_with("[Trash Info]\n"), "group header missing: {body}");
    assert_eq!(body.lines().count(), 3, "exactly header, Path and DeletionDate: {body}");
    assert_eq!(field(&body, "Path="), Some(file.display().to_string().as_str()));

    let stamp = field(&body, "DeletionDate=").ok_or("no DeletionDate entry")?;
    assert_eq!(stamp.len(), 19, "YYYY-MM-DDTHH:MM:SS expected, got {stamp}");
    assert_eq!(&stamp[4..5], "-");
    assert_eq!(&stamp[10..11], "T");
    assert_eq!(&stamp[13..14], ":");

    let mode = fs::metadata(&trashed.info)?.mode() & 0o777;
    assert_eq!(mode, 0o600, "trashinfo mode {mode:o}");

    let (entries, problems) = trash::list(&sandbox.location())?;
    assert!(problems.is_empty(), "unexpected problems: {problems:?}");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].original, file);
    assert_eq!(entries[0].deletion_date, stamp);
    Ok(())
}

#[test]
fn trash_percent_encodes_unusual_names_and_round_trips() -> TestResult {
    let sandbox = Sandbox::new()?;
    let file = sandbox.work().join("странное имя #1 & 100%.txt");
    write(&file, b"x")?;
    let trashed = trash::trash(&file)?;

    let body = info_body(&trashed)?;
    assert!(body.contains("%D1%81"), "non-ASCII must be percent-encoded: {body}");
    assert!(body.contains("%23"), "specials must be encoded: {body}");

    let (entries, problems) = trash::list(&sandbox.location())?;
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(entries[0].original, file, "the original path must survive the round trip");
    Ok(())
}

#[test]
fn second_trash_of_same_name_gets_a_unique_entry() -> TestResult {
    let sandbox = Sandbox::new()?;
    let first = sandbox.work().join("alpha.txt");
    write(&first, b"one")?;
    let nested = sandbox.work().join("nested");
    fs::create_dir(&nested)?;
    let second = nested.join("alpha.txt");
    write(&second, b"two")?;

    let a = trash::trash(&first)?;
    let b = trash::trash(&second)?;
    assert_ne!(a.info, b.info, "each object gets its own trashinfo");
    assert_eq!(a.trashed.file_name().and_then(|n| n.to_str()), Some("alpha.txt"));
    assert_ne!(b.trashed.file_name().and_then(|n| n.to_str()), Some("alpha.txt"));
    assert_eq!(fs::read(&b.trashed)?, b"two");

    let (entries, problems) = trash::list(&sandbox.location())?;
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(entries.len(), 2);
    let originals: Vec<_> = entries.iter().map(|entry| entry.original.clone()).collect();
    assert!(originals.contains(&first));
    assert!(originals.contains(&second));
    Ok(())
}

#[test]
fn malformed_or_traversing_info_is_reported_not_guessed() -> TestResult {
    assert!(trash::parse_info("[Trash Info]\nPath=relative/path\n").is_err());
    assert!(trash::parse_info("[Trash Info]\nPath=/tmp/../etc/passwd\n").is_err());
    assert!(trash::parse_info("[Trash Info]\nDeletionDate=2026-01-01T00:00:00\n").is_err());
    assert!(trash::parse_info("[Other]\nPath=/tmp/x\n").is_err());
    assert!(trash::parse_info("[Trash Info]\nPath=/tmp/%zz\n").is_err());

    let (path, date) =
        trash::parse_info("[Trash Info]\nPath=/home/user/a%20b.c\nDeletionDate=2026-11-27T21:00:00\n")?;
    assert_eq!(path, Path::new("/home/user/a b.c"));
    assert_eq!(date, "2026-11-27T21:00:00");
    Ok(())
}

#[test]
fn list_reports_unreadable_info_instead_of_skipping() -> TestResult {
    let sandbox = Sandbox::new()?;
    let root = sandbox.location().root;
    fs::create_dir_all(root.join("files"))?;
    fs::create_dir_all(root.join("info"))?;
    fs::write(
        root.join("info/good.trashinfo"),
        "[Trash Info]\nPath=/tmp/good\nDeletionDate=2026-01-01T00:00:00\n",
    )?;
    fs::write(root.join("info/broken.trashinfo"), "not a trashinfo\n")?;

    let (entries, problems) = trash::list(&trash::TrashLocation { root, mount_scoped: false })?;
    assert_eq!(entries.len(), 1);
    assert_eq!(problems.len(), 1, "the broken entry must be surfaced: {problems:?}");
    Ok(())
}

#[test]
fn trashing_missing_path_fails_without_creating_anything() -> TestResult {
    let sandbox = Sandbox::new()?;
    let missing = sandbox.work().join("absent.txt");
    let error = trash::trash(&missing).err().ok_or("trash must fail for a missing path")?;
    assert!(error.to_string().contains("not found"), "unexpected error: {error}");
    let count = fs::read_dir(sandbox.data.path().join("Trash/info")).map_or(0, |read| read.count());
    assert_eq!(count, 0, "a failed trash must not leave a trashinfo");
    Ok(())
}

#[test]
fn trashing_an_object_inside_the_trash_is_refused() -> TestResult {
    let sandbox = Sandbox::new()?;
    let file = sandbox.work().join("loop.txt");
    write(&file, b"x")?;
    let trashed = trash::trash(&file)?;
    let error = trash::trash(&trashed.trashed).err().ok_or("re-trashing must fail")?;
    assert!(error.to_string().contains("already inside the trash"), "{error}");
    Ok(())
}

#[test]
fn restore_returns_the_original_path_and_clears_the_entry() -> TestResult {
    let sandbox = Sandbox::new()?;
    let file = sandbox.work().join("restore-me.txt");
    write(&file, b"payload")?;
    trash::trash(&file)?;

    let (entries, _) = trash::list(&sandbox.location())?;
    assert_eq!(entries.len(), 1);
    trash::restore(&entries[0], &trash::restore_target(&entries[0], None))?;
    assert_eq!(fs::read(&file)?, b"payload");
    assert!(!entries[0].info_path.exists(), "trashinfo must be removed after restore");
    let (after, _) = trash::list(&sandbox.location())?;
    assert!(after.is_empty(), "restore must leave an empty trash");
    Ok(())
}

#[test]
fn restore_refuses_an_occupied_original_path_instead_of_renaming() -> TestResult {
    let sandbox = Sandbox::new()?;
    let file = sandbox.work().join("busy.txt");
    write(&file, b"trashed")?;
    let trashed = trash::trash(&file)?;
    // Something new now occupies the recorded original path.
    write(&file, b"newcomer")?;

    let (entries, _) = trash::list(&sandbox.location())?;
    let error = trash::restore(&entries[0], &entries[0].original).err().ok_or("must refuse")?;
    assert!(error.to_string().contains("occupied"), "{error}");
    assert_eq!(fs::read(&file)?, b"newcomer");
    assert!(trashed.trashed.exists(), "the trashed object must stay in the trash");

    // An explicit alternative destination is accepted and keeps the object.
    let alternative = sandbox.work().join("busy (restored).txt");
    trash::restore(&entries[0], &alternative)?;
    assert_eq!(fs::read(&alternative)?, b"trashed");
    Ok(())
}

#[test]
fn purge_removes_directory_contents_and_info() -> TestResult {
    let sandbox = Sandbox::new()?;
    let dir = sandbox.work().join("folder");
    fs::create_dir(&dir)?;
    write(&dir.join("inner.txt"), b"inner")?;
    trash::trash(&dir)?;

    let (entries, _) = trash::list(&sandbox.location())?;
    assert_eq!(entries.len(), 1);
    trash::purge(&entries[0])?;
    assert!(!entries[0].object_path.exists());
    assert!(!entries[0].info_path.exists());
    let (after, _) = trash::list(&sandbox.location())?;
    assert!(after.is_empty());
    Ok(())
}