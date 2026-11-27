//! Trash panel semantics against a real home trash.
//!
//! These run in the backend crate because the Qt crate's integration tests need the full
//! Qt runtime to link. They pin the filesystem behaviour the panel relies on: listing,
//! restoring (including the occupied-path refusal) and emptying.
use hics_fm_backend_local::trash;
use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};

type TestResult = Result<(), Box<dyn Error>>;

static ENV_LOCK: Mutex<()> = Mutex::new(());

struct Sandbox {
    _guard: std::sync::MutexGuard<'static, ()>,
    root: tempfile::TempDir,
}

impl Sandbox {
    /// Private XDG_DATA_HOME plus a work directory inside the same temp root.
    fn new() -> Result<Self, Box<dyn Error>> {
        let guard = ENV_LOCK.lock().map_err(|_| "environment lock poisoned")?;
        let root = tempfile::tempdir()?;
        let data = root.path().join("data");
        fs::create_dir_all(&data)?;
        // SAFETY: serialised by ENV_LOCK; no other test mutates the environment.
        unsafe {
            std::env::set_var("XDG_DATA_HOME", &data);
        }
        Ok(Self { _guard: guard, root })
    }

    fn work(&self) -> PathBuf {
        self.root.path().join("work")
    }

    fn location(&self) -> trash::TrashLocation {
        trash::TrashLocation { root: self.root.path().join("data/Trash"), mount_scoped: false }
    }

    fn entries(&self) -> Result<Vec<trash::TrashEntry>, Box<dyn Error>> {
        let (entries, _) = trash::list(&self.location())?;
        Ok(entries)
    }
}

fn write(path: &Path, body: &[u8]) -> Result<(), Box<dyn Error>> {
    fs::write(path, body)?;
    Ok(())
}

#[test]
fn panel_lists_restores_and_empties() -> TestResult {
    let sandbox = Sandbox::new()?;
    let work = sandbox.work();
    fs::create_dir_all(&work)?;
    let first = work.join("file2.txt");
    let second = work.join("file10.txt");
    write(&first, b"one")?;
    write(&second, b"two")?;
    trash::trash(&first)?;
    trash::trash(&second)?;

    let entries = sandbox.entries()?;
    assert_eq!(entries.len(), 2, "both objects must be listed");

    // Restore one entry to its recorded path (the listing order is not specified).
    let restored = entries[0].clone();
    let restored_body = fs::read(&restored.object_path)?;
    trash::restore(&restored, &trash::restore_target(&restored, None))?;
    assert_eq!(fs::read(&restored.original)?, restored_body);
    assert_eq!(sandbox.entries()?.len(), 1);

    // The remaining entry restores under an explicit alternative name.
    let remaining = sandbox.entries()?[0].clone();
    let remaining_body = fs::read(&remaining.object_path)?;
    let alternative = work.join("restored-elsewhere.txt");
    trash::restore(&remaining, &alternative)?;
    assert_eq!(fs::read(&alternative)?, remaining_body);
    assert!(sandbox.entries()?.is_empty(), "the trash must be empty now");
    Ok(())
}

#[test]
fn panel_refuses_silent_rename_on_occupied_original() -> TestResult {
    let sandbox = Sandbox::new()?;
    let work = sandbox.work();
    fs::create_dir_all(&work)?;
    let file = work.join("busy.txt");
    write(&file, b"trashed")?;
    trash::trash(&file)?;
    // Recreate the original path with different content.
    write(&file, b"newcomer")?;

    let entry = &sandbox.entries()?[0];
    let error = trash::restore(entry, &entry.original).err().ok_or("restore must refuse")?;
    assert!(error.to_string().contains("occupied"), "{error}");
    assert_eq!(fs::read(&file)?, b"newcomer");
    assert_eq!(sandbox.entries()?.len(), 1, "the entry must stay in the trash");
    Ok(())
}

#[test]
fn panel_purge_and_empty_remove_everything() -> TestResult {
    let sandbox = Sandbox::new()?;
    let work = sandbox.work();
    fs::create_dir_all(&work)?;
    for name in ["a.txt", "b.txt", "c.txt"] {
        let path = work.join(name);
        write(&path, name.as_bytes())?;
        trash::trash(&path)?;
    }
    let entries = sandbox.entries()?;
    assert_eq!(entries.len(), 3);

    // Purge one entry, then the rest through the emptier's loop.
    trash::purge(&entries[0])?;
    for entry in sandbox.entries()? {
        trash::purge(&entry)?;
    }
    assert!(sandbox.entries()?.is_empty());
    let files = sandbox.root.path().join("data/Trash/files");
    let leftovers = fs::read_dir(files)?.count();
    assert_eq!(leftovers, 0, "purging must remove the objects from files/");
    Ok(())
}
