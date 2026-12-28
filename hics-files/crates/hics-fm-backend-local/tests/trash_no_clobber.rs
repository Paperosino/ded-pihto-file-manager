//! A preoccupied path does not exercise a race inside trash(). The source check
//! additionally enforces renameat2(RENAME_NOREPLACE) at publication because an
//! intervening writer could otherwise lose its object to a plain rename.
//!
//! No-clobber and crash-window guarantees for the freedesktop trash (spec 1.0).
//!
//! Each test is a deterministic simulation of a race — no threads and no timing: the
//! state that an attacker (or a concurrent instance of this program) would produce
//! between two syscalls is installed before the call, so the check-vs-use window is
//! forced open.
//!
//! Every test points `XDG_DATA_HOME` at a private temporary directory and puts its work
//! directory *inside* that tree, so neither the developer's real trash nor `/tmp` is
//! used. The workspace lints deny `expect`/`unwrap`/`panic` in tests, so every helper
//! returns `Result` and failures propagate with `?`.
use hics_fm_backend_local::trash::{self, TrashEntry, TrashLocation};
use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
};

#[path = "support/trash_home.rs"]
mod trash_home;
type TestResult = Result<(), Box<dyn Error>>;

struct Sandbox {
    data: PathBuf,
    work: PathBuf,
    root: std::cell::OnceCell<PathBuf>,
}
impl Sandbox {
    fn new(root: PathBuf) -> Result<Self, Box<dyn Error>> {
        let data = root.join("data");
        let work = data.join("work");
        fs::create_dir(&work)?;
        Ok(Self { data, work, root: std::cell::OnceCell::new() })
    }
    fn work(&self) -> &Path {
        self.work.as_path()
    }

    /// Trash one object and remember which root the backend picked for it.
    ///
    /// The home trash must stay inside this sandbox. A per-mount trash is accepted only
    /// under the process-wide lock the tests already hold, and the caller must clean up
    /// what it created there.
    fn trash(&self, path: &Path) -> Result<trash::TrashedObject, Box<dyn Error>> {
        let trashed = trash::trash(path)?;
        let root = trashed
            .trashed
            .parent()
            .and_then(Path::parent)
            .ok_or("a trashed object must live in <root>/files")?;
        if root.starts_with(self.data.as_path()) {
            let expected = self.data.as_path().join("Trash");
            if root != expected {
                return Err(format!("unexpected root {} inside the sandbox", root.display()).into());
            }
        }
        if let Some(known) = self.root.get() {
            if known != root {
                return Err("trash() switched roots inside one sandbox".into());
            }
        } else {
            let _ = self.root.set(root.to_path_buf());
        }
        Ok(trashed)
    }

    /// Remove an object this sandbox created, whichever root it went to.
    fn cleanup(&self, trashed: &trash::TrashedObject) -> Result<(), Box<dyn Error>> {
        let Some(root) = trashed.info.parent().and_then(Path::parent) else { return Ok(()) };
        for path in [&trashed.trashed, &trashed.info] {
            let _ = fs::remove_dir_all(path).or_else(|error| match error.kind() {
                std::io::ErrorKind::NotFound => Ok(()),
                _ => fs::remove_file(path),
            });
        }
        // Every test asserts this: whichever root the backend chose, a test may only
        // write inside its own temporary tree, per "temp dirs only".
        let inside =
            root.starts_with(self.data.as_path()) || root.starts_with(std::env::temp_dir());
        assert!(inside, "trash() wrote outside the temporary directory: {}", root.display());
        if !root.starts_with(self.data.as_path()) {
            // A per-mount trash shared with every other test of this mount: drop the
            // directories again when they are empty, so no empty root is left behind.
            let _ = fs::remove_dir(root.join("files"));
            let _ = fs::remove_dir(root.join("info"));
            let _ = fs::remove_dir(root);
        }
        Ok(())
    }

    /// The entry the backend created for `expected`.
    ///
    /// `list()` may be stricter than `trash()` (an object with no info, or an info whose
    /// object is gone, is reported instead of listed), and a per-mount trash is shared
    /// with other tests, so this names the object instead of counting entries.
    fn entry_of(
        &self,
        expected: &trash::TrashedObject,
    ) -> Result<Option<TrashEntry>, Box<dyn Error>> {
        let root = expected.info.parent().and_then(Path::parent).ok_or("bad trashinfo path")?;
        let (entries, _) =
            trash::list(&TrashLocation { root: root.to_path_buf(), mount_scoped: false })?;
        let name = expected.trashed.file_name().ok_or("a trashed object must have a name")?;
        Ok(entries.into_iter().find(|entry| entry.name == name && entry.info_path == expected.info))
    }

    /// The entry the backend created for `expected`, which must be listed.
    fn only_entry(&self, expected: &trash::TrashedObject) -> Result<TrashEntry, Box<dyn Error>> {
        self.entry_of(expected)?.ok_or_else(|| "the object is not listed after trashing it".into())
    }

    /// Plant `info/<object_name>.trashinfo` with no matching object, in the trash that
    /// already holds `trashed`.
    fn plant_orphan_info(
        &self,
        trashed: &trash::TrashedObject,
        object_name: &str,
    ) -> Result<PathBuf, Box<dyn Error>> {
        let info_dir = trashed.info.parent().ok_or("a trashinfo must have a directory")?;
        let path = info_dir.join(format!("{object_name}.trashinfo"));
        fs::write(
            &path,
            b"[Trash Info]\nPath=/tmp/original-that-never-came-back\nDeletionDate=2026-01-01T00:00:00\n",
        )?;
        Ok(path)
    }
}

fn write(path: &Path, body: &[u8]) -> Result<(), Box<dyn Error>> {
    fs::write(path, body)?;
    Ok(())
}

#[test]
fn restore_never_overwrites_an_object_created_after_the_occupied_check() -> TestResult {
    let Some(fixture_root) = trash_home::isolated(
        "restore_never_overwrites_an_object_created_after_the_occupied_check",
    )?
    else {
        return Ok(());
    };
    // Deterministic race simulation (the newcomer exists before `restore` runs): the
    // occupied-path check must not be the only thing standing between the newcomer and
    // its data. A plain `rename` overwrites it — silent data loss.
    let sandbox = Sandbox::new(fixture_root)?;
    let file = sandbox.work().join("race.txt");
    write(&file, b"trashed payload")?;
    let trashed = sandbox.trash(&file)?;
    let entry = sandbox.only_entry(&trashed)?;

    // What the user (or another program) created at the recorded path meanwhile.
    write(&file, b"newcomer must survive")?;
    let error = trash::restore(&entry, &entry.original).err().ok_or("restore must refuse")?;
    assert!(error.to_string().contains("occupied"), "unexpected error: {error}");
    assert_eq!(fs::read(&file)?, b"newcomer must survive", "the newcomer was overwritten");
    assert!(entry.object_path.exists(), "the trashed object must stay in the trash");
    assert!(entry.info_path.exists(), "the trashinfo must stay while the object is trashed");
    assert!(sandbox.entry_of(&trashed)?.is_some(), "the entry must still be listed");
    sandbox.cleanup(&trashed)
}

#[test]
fn restore_reports_a_missing_destination_parent() -> TestResult {
    let Some(fixture_root) = trash_home::isolated("restore_reports_a_missing_destination_parent")?
    else {
        return Ok(());
    };
    let sandbox = Sandbox::new(fixture_root)?;
    let file = sandbox.work().join("orphan-parent.txt");
    write(&file, b"payload")?;
    let trashed = sandbox.trash(&file)?;
    let entry = sandbox.only_entry(&trashed)?;
    let destination = sandbox.work().join("gone").join("orphan-parent.txt");

    let error = trash::restore(&entry, &destination).err().ok_or("restore must refuse")?;
    assert!(error.to_string().contains("parent"), "unexpected error: {error}");
    assert!(entry.object_path.exists(), "a refused restore never moves the object");
    assert!(
        entry.info_path.exists(),
        "missing parent discarded recoverable sidecar {:?}",
        entry.info_path
    );
    sandbox.cleanup(&trashed)
}

#[test]
fn restore_removes_only_its_own_trashinfo_after_a_swap() -> TestResult {
    let Some(fixture_root) =
        trash_home::isolated("restore_removes_only_its_own_trashinfo_after_a_swap")?
    else {
        return Ok(());
    };
    // Deterministic race simulation: another instance re-trashed a fresh object under the
    // same name, so `files/<name>` and `info/<name>.trashinfo` no longer belong together.
    // Unlinking the info by pathname would delete the *new* entry's description and make
    // its object unrecoverable; only the info this entry was read from may be removed.
    let sandbox = Sandbox::new(fixture_root)?;
    let file = sandbox.work().join("swap.txt");
    write(&file, b"first generation")?;
    let trashed = sandbox.trash(&file)?;
    let entry = sandbox.only_entry(&trashed)?;

    // The swap: the listed object is gone; a new generation owns both names. The
    // attacker's (or the other instance's) info is an *older* file moved into place, which
    // is what makes the identity check decisive on every filesystem: rewriting the same
    // path would only catch the case where the inode changes (mount options `noatime`
    // aside, many filesystems and the same writer reuse one).
    fs::remove_file(&entry.object_path)?;
    write(&entry.object_path, b"second generation")?;
    let body =
        b"[Trash Info]\nPath=/somewhere/else/second-generation\nDeletionDate=2027-02-02T02:02:02\n";
    let older = sandbox.work().join("older.trashinfo");
    write(&older, body)?;
    fs::rename(&older, &entry.info_path)?;
    let _replaced = fs::symlink_metadata(&entry.info_path)?;

    let destination = sandbox.work().join("restored.txt");
    let error = trash::restore(&entry, &destination).err().ok_or("restore moved a replacement")?;
    assert!(error.to_string().contains("replaced"), "unexpected restore error: {error}");
    hics_fm_test_fs::assert_absent!(destination, "replacement moved before validation");
    assert_eq!(fs::read(&entry.object_path)?, b"second generation");
    assert!(
        entry.info_path.exists(),
        "restore removed a trashinfo it had not read: the second object is now orphaned"
    );
    assert_eq!(fs::read(&entry.info_path)?, body, "the second entry's info was destroyed");
    sandbox.cleanup(&trashed)
}

#[test]
fn list_reports_an_info_without_an_object_instead_of_dropping_it() -> TestResult {
    let Some(fixture_root) =
        trash_home::isolated("list_reports_an_info_without_an_object_instead_of_dropping_it")?
    else {
        return Ok(());
    };
    // Crash point C2: the object is gone while its info remains (a restored object whose
    // info removal was interrupted, or an interrupted trash). It must be reported so the
    // user learns the entry is broken, and it must be kept: `list` never deletes an info
    // and never guesses.
    let sandbox = Sandbox::new(fixture_root)?;
    let file = sandbox.work().join("crashed.txt");
    write(&file, b"payload")?;
    let trashed = sandbox.trash(&file)?;
    let entry = sandbox.only_entry(&trashed)?;
    fs::remove_file(&entry.object_path)?;

    let listed = sandbox.entry_of(&trashed)?;
    assert!(listed.is_none(), "an info whose object is gone cannot be restored");
    let root = trashed.info.parent().and_then(Path::parent).ok_or("bad path")?;
    let (_, problems) =
        trash::list(&TrashLocation { root: root.to_path_buf(), mount_scoped: false })?;
    let mine: Vec<_> = problems
        .iter()
        .filter(|problem| problem.contains("trash operation was interrupted"))
        .filter(|problem| {
            trashed
                .info
                .file_name()
                .is_some_and(|name| problem.contains(&name.to_string_lossy().to_string()))
        })
        .collect();
    assert_eq!(mine.len(), 1, "the orphaned trashinfo must be reported: {problems:?}");
    assert!(entry.info_path.exists(), "list must never delete an orphaned trashinfo");
    sandbox.cleanup(&trashed)
}

#[test]
fn list_reports_an_object_without_info_and_never_guesses_its_origin() -> TestResult {
    let Some(fixture_root) =
        trash_home::isolated("list_reports_an_object_without_info_and_never_guesses_its_origin")?
    else {
        return Ok(());
    };
    // Crash point C3 (the object moved before its info existed — the order the spec
    // forbids): the object exists but its original path is unknown. It must be reported
    // and kept — never silently ignored, never attributed a guessed path.
    let sandbox = Sandbox::new(fixture_root)?;
    // A trash layout is created by trashing one object, then a second object is placed in
    // files/ by hand, which is exactly the state a crash between the two steps leaves.
    let anchor = sandbox.work().join("anchor.bin");
    write(&anchor, b"a")?;
    let trashed = sandbox.trash(&anchor)?;
    let root = trashed.info.parent().and_then(Path::parent).ok_or("bad path")?;
    let mystery = root.join("files").join("mystery-c3.bin");
    write(&mystery, b"payload")?;

    let (_, problems) =
        trash::list(&TrashLocation { root: root.to_path_buf(), mount_scoped: false })?;
    let reported: Vec<_> =
        problems.iter().filter(|problem| problem.contains("mystery-c3.bin")).collect();
    assert_eq!(reported.len(), 1, "the orphaned object must be reported: {problems:?}");
    assert!(mystery.is_file(), "reporting must not delete it");
    fs::remove_file(&mystery)?;
    sandbox.cleanup(&trashed)
}

#[test]
fn a_stale_orphan_info_is_never_adopted_by_a_new_object() -> TestResult {
    let Some(fixture_root) =
        trash_home::isolated("a_stale_orphan_info_is_never_adopted_by_a_new_object")?
    else {
        return Ok(());
    };
    // A crash leaves `info/note-fresh.txt.trashinfo` behind with no object. Trashing a new
    // `note-fresh.txt` must not reuse that name: the stale info describes a different
    // object, so one of the two entries would restore the wrong file to a path.
    let sandbox = Sandbox::new(fixture_root)?;
    let anchor = sandbox.work().join("anchor-stale.txt");
    write(&anchor, b"a")?;
    let trashed_anchor = sandbox.trash(&anchor)?;
    let _anchor_root = trashed_anchor.info.clone();
    let stale = sandbox.plant_orphan_info(&trashed_anchor, "note-fresh.txt")?;
    let file = sandbox.work().join("note-fresh.txt");
    write(&file, b"fresh")?;
    let trashed = sandbox.trash(&file)?;

    assert_ne!(trashed.info, stale, "the stale trashinfo was adopted by a new object");
    assert!(
        fs::read_to_string(&stale)?.contains("never-came-back"),
        "the stale trashinfo was rewritten by a new object"
    );
    assert_eq!(fs::read(&trashed.trashed)?, b"fresh");
    let entry = sandbox.only_entry(&trashed)?;
    assert_eq!(entry.original, file, "the object must own its own original path");
    sandbox.cleanup(&trashed)?;
    sandbox.cleanup(&trashed_anchor)
}

#[test]
fn restore_moves_a_symlink_object_as_the_link_itself() -> TestResult {
    let Some(fixture_root) =
        trash_home::isolated("restore_moves_a_symlink_object_as_the_link_itself")?
    else {
        return Ok(());
    };
    let sandbox = Sandbox::new(fixture_root)?;
    let target = sandbox.work().join("outside-symlink.txt");
    write(&target, b"outside")?;
    let link = sandbox.work().join("link");
    std::os::unix::fs::symlink(&target, &link)?;
    let trashed = sandbox.trash(&link)?;
    let entry = sandbox.only_entry(&trashed)?;
    let restored = sandbox.work().join("restored-link");
    trash::restore(&entry, &restored)?;
    assert!(fs::symlink_metadata(&restored)?.file_type().is_symlink(), "the link itself moves");
    assert_eq!(fs::read_link(&restored)?, target);
    assert_eq!(fs::read(&target)?, b"outside", "the target must stay where it was");
    assert!(sandbox.entry_of(&trashed)?.is_none(), "the entry must be gone after restoring it");
    sandbox.cleanup(&trashed)
}

#[test]
fn purge_of_a_symlinked_object_removes_only_the_link() -> TestResult {
    let Some(fixture_root) =
        trash_home::isolated("purge_of_a_symlinked_object_removes_only_the_link")?
    else {
        return Ok(());
    };
    // `purge` must never treat a symlink as a directory tree: the link is the object.
    let sandbox = Sandbox::new(fixture_root)?;
    let outside = sandbox.work().join("outside");
    fs::create_dir(&outside)?;
    write(&outside.join("precious.txt"), b"precious")?;
    let link = sandbox.work().join("link-to-dir");
    std::os::unix::fs::symlink(&outside, &link)?;
    let trashed = sandbox.trash(&link)?;
    let entry = sandbox.only_entry(&trashed)?;

    trash::purge(&entry)?;
    assert!(outside.join("precious.txt").is_file(), "the symlink target was deleted");
    assert!(fs::symlink_metadata(&outside)?.is_dir(), "the symlink target directory must stay");
    hics_fm_test_fs::assert_absent!(entry.info_path, "the trashinfo goes with its object");
    assert!(sandbox.entry_of(&trashed)?.is_none(), "purged link is still listed in Trash");
    sandbox.cleanup(&trashed)
}

#[test]
fn trashing_never_overwrites_an_object_that_appeared_under_the_same_name() -> TestResult {
    let Some(fixture_root) = trash_home::isolated(
        "trashing_never_overwrites_an_object_that_appeared_under_the_same_name",
    )?
    else {
        return Ok(());
    };
    // A foreign object already sits at the name the newcomer would take: the newcomer must
    // land under a different name and the existing object must survive byte-for-byte.
    let sandbox = Sandbox::new(fixture_root)?;
    let name = "collide.txt";
    let first_dir = sandbox.work().join("first");
    fs::create_dir_all(&first_dir)?;
    let first = first_dir.join(name);
    fs::write(&first, b"already in the trash")?;
    let existing = sandbox.trash(&first)?;

    let second_dir = sandbox.work().join("second");
    fs::create_dir_all(&second_dir)?;
    let second = second_dir.join(name);
    fs::write(&second, b"newcomer")?;
    let newcomer = sandbox.trash(&second)?;

    assert_eq!(
        fs::read(&existing.trashed)?,
        b"already in the trash",
        "the pre-existing trash object must not be replaced"
    );
    assert_eq!(fs::read(&newcomer.trashed)?, b"newcomer");
    assert_ne!(newcomer.trashed, existing.trashed, "the newcomer needs its own name");
    Ok(())
}

// Rustfmt leaves a top-level function's closing brace unindented; nested blocks
// remain indented. This formatting-dependent supplement is not a Rust parser; the
// runtime no-clobber tests above remain the behavioral oracle. Fail closed if the
// boundary or entry point disappears.
fn trash_function_source(source: &str) -> Option<&str> {
    let (_, tail) = source.split_once("fn trash_impl(")?;
    let (body, _) = tail.split_once("\n}\n")?;
    Some(body)
}

#[test]
fn trash_source_gate_excludes_fixtures_but_keeps_the_entire_move() -> TestResult {
    let source = "fn trash_impl() {\n    if ready {\n        prepare();\n    }\n    rename_noreplace(a, b);\n}\n#[cfg(test)]\nmod tests { fs::rename(a, b); }\n";
    let body = trash_function_source(source).ok_or("fixture trash() must exist")?;
    assert!(
        body.contains("rename_noreplace("),
        "source gate dropped the no-clobber publication call"
    );
    assert!(!body.contains("fs::rename("), "test-only renames are outside trash()");

    // A regression after a nested block must still be rejected, even while a safe
    // call remains present. This is a lexical negative control, not a runtime race.
    let unsafe_source = source.replacen(
        "    rename_noreplace(a, b);",
        "    rename_noreplace(a, b);\n    fs::rename(a, b);",
        1,
    );
    let unsafe_body =
        trash_function_source(&unsafe_source).ok_or("negative fixture trash() must exist")?;
    assert!(unsafe_body.contains("fs::rename("), "the gate must catch a production rename");
    assert!(
        trash_function_source("fn trash_impl() {\n    rename_noreplace(a, b);").is_none(),
        "incomplete function accepted as a full Trash implementation"
    );
    Ok(())
}

#[test]
fn the_move_into_files_uses_rename_noreplace() -> TestResult {
    // See the module contract for why the publication primitive matters.
    let source = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/trash.rs"))?;
    // All three public entry points share the actual mutation body. Keep checking that
    // body after the checked API split, rather than only the delegating wrapper.
    assert!(
        source.contains("trash_impl(original, None, None, || Ok(()))"),
        "ordinary trash bypassed the shared checked implementation"
    );
    assert!(
        source.contains("trash_impl(original, Some(expected), None, || Ok(()))"),
        "checked trash bypassed expected identity"
    );
    assert!(
        source.contains("trash_impl(original, Some(expected), Some(context), || Ok(()))"),
        "cancellable trash bypassed identity or context"
    );
    let worker = include_str!("../src/mounted_read/deposit.rs");
    assert!(
        source.contains("use publish::trash_impl as trash_authorized;")
            && worker
                .contains("trash::trash_authorized(path, Some(expected), Some(cx), authorize)"),
        "mounted trash bypassed identity, context or permission"
    );
    let publication = include_str!("../src/trash/publish.rs");
    let trash_fn = trash_function_source(publication).ok_or("complete trash_impl() must exist")?;
    let permission = trash_fn.find("authorize()?").ok_or("missing authorization")?;
    let reservation = trash_fn.find("claim_name(").ok_or("missing name reservation")?;
    assert!(permission < reservation, "description created before permission");
    assert!(
        trash_fn.contains("rename_noreplace("),
        "trashing must move the object with renameat2(RENAME_NOREPLACE)"
    );
    assert!(
        !trash_fn.contains("fs::rename("),
        "a plain rename would let a name race destroy an existing trash object"
    );
    Ok(())
}

#[test]
fn full_length_byte_names_round_trip_through_independent_claims() -> TestResult {
    use std::os::unix::ffi::OsStrExt;
    let Some(root) =
        trash_home::isolated("full_length_byte_names_round_trip_through_independent_claims")?
    else {
        return Ok(());
    };
    let sandbox = Sandbox::new(root)?;
    let mut raw = vec![b'x'; 255];
    raw[254] = 0xff;
    let source = sandbox.work().join(std::ffi::OsStr::from_bytes(&raw));
    write(&source, b"first")?;
    let first = sandbox.trash(&source)?;
    write(&source, b"second")?;
    let second = sandbox.trash(&source)?;
    assert_ne!(
        first.trashed, second.trashed,
        "same raw name must produce independent records: {source:?}"
    );
    for (object, contents) in [(&second, b"second".as_slice()), (&first, b"first".as_slice())] {
        let entry = sandbox.entry_of(object)?.ok_or("missing long-name record")?;
        assert_eq!(entry.original, source, "original bytes for {:?}", object.trashed);
        trash::restore(&entry, &source)?;
        assert_eq!(fs::read(&source)?, contents, "restored bytes for {:?}", object.trashed);
        fs::remove_file(&source)?;
    }
    Ok(())
}

#[test]
fn dangling_info_and_object_reserve_distinct_names_without_following_links() -> TestResult {
    use std::os::unix::fs::symlink;
    let Some(root) = trash_home::isolated(
        "dangling_info_and_object_reserve_distinct_names_without_following_links",
    )?
    else {
        return Ok(());
    };
    let sandbox = Sandbox::new(root)?;
    let anchor = sandbox.work().join("seed.txt");
    write(&anchor, b"seed")?;
    let seed = sandbox.trash(&anchor)?;
    let sidecar = seed.info.with_file_name("collision.txt.trashinfo");
    let payload = seed.trashed.with_file_name("collision.1.txt");
    symlink("missing-info", &sidecar)?;
    symlink("missing-data", &payload)?;
    let source = sandbox.work().join("collision.txt");
    write(&source, b"fresh")?;
    let object = sandbox.trash(&source)?;
    assert_eq!(
        object.trashed,
        seed.trashed.with_file_name("collision.2.txt"),
        "occupied names in both directories for {source:?}"
    );
    assert_eq!(
        fs::read_link(&sidecar)?,
        Path::new("missing-info"),
        "foreign description {sidecar:?}"
    );
    assert_eq!(fs::read_link(&payload)?, Path::new("missing-data"), "foreign payload {payload:?}");
    assert_eq!(fs::read(&object.trashed)?, b"fresh", "new object {:?}", object.trashed);
    fs::remove_file(sidecar)?;
    fs::remove_file(payload)?;
    sandbox.cleanup(&object)?;
    sandbox.cleanup(&seed)
}
