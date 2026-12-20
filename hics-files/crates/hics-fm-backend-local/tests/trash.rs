//! freedesktop trash-spec 1.0 behaviour on real temporary directories.
//!
//! Every test points XDG_DATA_HOME at a fresh private TempDir on the objects' filesystem.
//! Only those owned temporary directories are cleaned up. Mount-trash selection is
//! tested with private layouts; cross-filesystem integration runs only when a read-only
//! inspection proves both real mount-trash candidates unavailable, otherwise it prints
//! a skip reason. No test probes availability by creating a real mount trash.
//!
//! The workspace lint policy denies `expect`/`unwrap`/`panic` even in tests, therefore
//! every helper returns `Result` and failures propagate with `?`.
use hics_fm_backend_local::trash;
use hics_fm_core::test_support;
use std::{
    error::Error,
    fs, io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

#[path = "support/trash_home.rs"]
mod trash_home;
type TestResult = Result<(), Box<dyn Error>>;

struct Sandbox {
    data: PathBuf,
    work: PathBuf,
}
impl Sandbox {
    fn new(root: PathBuf) -> Result<Self, Box<dyn Error>> {
        let data = root.join("data");
        let work = root.join("work");
        fs::create_dir(&work)?;
        Ok(Self { data, work })
    }
    fn data(&self) -> &Path {
        &self.data
    }

    fn location(&self) -> trash::TrashLocation {
        trash::TrashLocation { root: self.data.join("Trash"), mount_scoped: false }
    }

    fn work(&self) -> &Path {
        &self.work
    }
}

/// Remove a directory tree that this cleanup expects to create; a missing one is fine.
fn remove_if_present(path: &Path) -> Result<(), Box<dyn Error>> {
    match fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

/// Inspect only: never call `mount_candidates_available` on a real mount, since it
/// creates/chmods trash directories. Existing regular files block both candidates.
/// Alternatively, an unprivileged uid cannot create missing candidates in a foreign
/// non-writable topdir (the group mode includes the POSIX ACL mask). This assumes no
/// concurrent administrator changes the mount root, just as other filesystem fixtures
/// assume their parents remain stable. Unknown/inaccessible metadata means skip.
fn mount_trash_is_blocked(path: &Path, test: &str) -> bool {
    let Some(topdir) = trash::mount_point_of(path) else {
        test_support::skipped(test, &format!("no mount root for {path:?}"));
        return false;
    };
    let candidates =
        [topdir.join(".Trash"), topdir.join(format!(".Trash-{}", trash::current_uid()))];
    let regular_files = candidates.iter().all(|candidate| {
        fs::symlink_metadata(candidate).is_ok_and(|metadata| metadata.file_type().is_file())
    });
    let absent = candidates.iter().all(|candidate| {
        fs::symlink_metadata(candidate).is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
    });
    let unwritable = trash::current_uid() != 0
        && fs::metadata(&topdir).is_ok_and(|metadata| {
            metadata.uid() != trash::current_uid() && metadata.mode() & 0o022 == 0
        });
    if regular_files || (absent && unwritable) {
        true
    } else {
        test_support::skipped(test, &format!("cannot prove mount trash unavailable at {topdir:?}"));
        false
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
    let Some(fixture_root) = trash_home::isolated("trash_moves_object_and_writes_spec_info")?
    else {
        return Ok(());
    };
    let sandbox = Sandbox::new(fixture_root)?;
    let file = sandbox.work().join("report.txt");
    write(&file, b"report body")?;

    let trashed = trash::trash(&file)?;
    hics_fm_test_fs::assert_absent!(file, "the original must be gone after trashing");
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
    let Some(fixture_root) =
        trash_home::isolated("trash_percent_encodes_unusual_names_and_round_trips")?
    else {
        return Ok(());
    };
    let sandbox = Sandbox::new(fixture_root)?;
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
    let Some(fixture_root) = trash_home::isolated("second_trash_of_same_name_gets_a_unique_entry")?
    else {
        return Ok(());
    };
    let sandbox = Sandbox::new(fixture_root)?;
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
    assert!(problems.is_empty(), "two well-formed entries list cleanly: {problems:?}");
    assert_eq!(entries.len(), 2);
    let originals: Vec<_> = entries.iter().map(|entry| entry.original.clone()).collect();
    assert!(originals.contains(&first), "the first original path must be listed: {originals:?}");
    assert!(originals.contains(&second), "the second original path must be listed: {originals:?}");
    Ok(())
}

#[test]
fn malformed_or_traversing_info_is_reported_not_guessed() -> TestResult {
    assert!(
        trash::parse_info("[Trash Info]\nPath=relative/path\n").is_err(),
        "a relative Path= outside the trash directory must be refused"
    );
    assert!(
        trash::parse_info("[Trash Info]\nPath=/tmp/../etc/passwd\n").is_err(),
        "a Path= with a parent component must be refused, not normalised"
    );
    assert!(
        trash::parse_info("[Trash Info]\nDeletionDate=2026-01-01T00:00:00\n").is_err(),
        "a body without Path= must be refused"
    );
    assert!(
        trash::parse_info("[Other]\nPath=/tmp/x\n").is_err(),
        "a body without the [Trash Info] group must be refused"
    );
    assert!(
        trash::parse_info("[Trash Info]\nPath=/tmp/%zz\n").is_err(),
        "an invalid percent escape must be refused instead of guessed"
    );

    let (path, date) = trash::parse_info(
        "[Trash Info]\nPath=/home/user/a%20b.c\nDeletionDate=2026-11-27T21:00:00\n",
    )?;
    assert_eq!(path, Path::new("/home/user/a b.c"));
    assert_eq!(date, "2026-11-27T21:00:00");
    Ok(())
}

#[test]
fn list_reports_unreadable_info_instead_of_skipping() -> TestResult {
    let Some(fixture_root) =
        trash_home::isolated("list_reports_unreadable_info_instead_of_skipping")?
    else {
        return Ok(());
    };
    let sandbox = Sandbox::new(fixture_root)?;
    let root = sandbox.location().root;
    fs::create_dir_all(root.join("files"))?;
    fs::create_dir_all(root.join("info"))?;
    fs::write(
        root.join("info/good.trashinfo"),
        "[Trash Info]\nPath=/tmp/good\nDeletionDate=2026-01-01T00:00:00\n",
    )?;
    fs::write(root.join("files/good"), b"object")?;
    fs::write(root.join("info/broken.trashinfo"), "not a trashinfo\n")?;

    let (entries, problems) = trash::list(&trash::TrashLocation { root, mount_scoped: false })?;
    assert_eq!(entries.len(), 1);
    assert_eq!(problems.len(), 1, "the broken entry must be surfaced: {problems:?}");
    Ok(())
}

#[test]
fn trashing_missing_path_fails_without_creating_anything() -> TestResult {
    let Some(fixture_root) =
        trash_home::isolated("trashing_missing_path_fails_without_creating_anything")?
    else {
        return Ok(());
    };
    let sandbox = Sandbox::new(fixture_root)?;
    let missing = sandbox.work().join("absent.txt");
    let error = trash::trash(&missing).err().ok_or("trash must fail for a missing path")?;
    assert!(matches!(error, hics_fm_vfs::VfsError::NotFound { .. }), "unexpected error: {error}");
    let count = fs::read_dir(sandbox.data().join("Trash/info")).map_or(0, |read| read.count());
    assert_eq!(count, 0, "a failed trash must not leave a trashinfo");
    Ok(())
}

#[test]
fn trashing_an_object_inside_the_trash_is_refused() -> TestResult {
    let Some(fixture_root) =
        trash_home::isolated("trashing_an_object_inside_the_trash_is_refused")?
    else {
        return Ok(());
    };
    let sandbox = Sandbox::new(fixture_root)?;
    let file = sandbox.work().join("loop.txt");
    write(&file, b"x")?;
    let trashed = trash::trash(&file)?;
    let error = trash::trash(&trashed.trashed).err().ok_or("re-trashing must fail")?;
    assert!(error.to_string().contains("already inside the trash"), "{error}");
    Ok(())
}

#[test]
fn restore_returns_the_original_path_and_clears_the_entry() -> TestResult {
    let Some(fixture_root) =
        trash_home::isolated("restore_returns_the_original_path_and_clears_the_entry")?
    else {
        return Ok(());
    };
    let sandbox = Sandbox::new(fixture_root)?;
    let file = sandbox.work().join("restore-me.txt");
    write(&file, b"payload")?;
    trash::trash(&file)?;

    let (entries, _) = trash::list(&sandbox.location())?;
    assert_eq!(entries.len(), 1);
    trash::restore(&entries[0], &trash::restore_target(&entries[0], None))?;
    assert_eq!(fs::read(&file)?, b"payload");
    hics_fm_test_fs::assert_absent!(
        entries[0].info_path,
        "trashinfo must be removed after restore"
    );
    let (after, _) = trash::list(&sandbox.location())?;
    assert!(after.is_empty(), "restore must leave an empty trash");
    Ok(())
}

#[test]
fn restore_refuses_an_occupied_original_path_instead_of_renaming() -> TestResult {
    let Some(fixture_root) =
        trash_home::isolated("restore_refuses_an_occupied_original_path_instead_of_renaming")?
    else {
        return Ok(());
    };
    let sandbox = Sandbox::new(fixture_root)?;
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
    let Some(fixture_root) = trash_home::isolated("purge_removes_directory_contents_and_info")?
    else {
        return Ok(());
    };
    let sandbox = Sandbox::new(fixture_root)?;
    let dir = sandbox.work().join("folder");
    fs::create_dir(&dir)?;
    write(&dir.join("inner.txt"), b"inner")?;
    trash::trash(&dir)?;

    let (entries, _) = trash::list(&sandbox.location())?;
    assert_eq!(entries.len(), 1);
    trash::purge(&entries[0])?;
    hics_fm_test_fs::assert_absent!(entries[0].object_path, "purge must delete the trashed object");
    hics_fm_test_fs::assert_absent!(
        entries[0].info_path,
        "purge must delete the .trashinfo sidecar"
    );
    let (after, _) = trash::list(&sandbox.location())?;
    assert!(after.is_empty(), "a purged trash lists nothing: {after:?}");
    Ok(())
}
// ---------------------------------------------------------------------------------------
// Audit: raw bytes, `Path=` rules, directory selection, volume discovery.
// Every test names the spec sentence it pins, from
// https://specifications.freedesktop.org/trash/1.0/
// ---------------------------------------------------------------------------------------

/// Build a file name from exact bytes, including sequences that are not valid UTF-8.
fn raw_name(bytes: &[u8]) -> std::ffi::OsString {
    use std::os::unix::ffi::OsStringExt;
    std::ffi::OsString::from_vec(bytes.to_vec())
}

#[test]
fn non_utf8_object_name_survives_trash_list_restore_and_purge() -> TestResult {
    let Some(fixture_root) =
        trash_home::isolated("non_utf8_object_name_survives_trash_list_restore_and_purge")?
    else {
        return Ok(());
    };
    // Spec §6: “it SHOULD store the file name as the sequence of bytes produced by the
    // file system, with characters escaped as in URLs”. A name that is not valid UTF-8 is
    // one such byte sequence: it must be trashed, listed with its exact bytes, restored
    // to its exact name and purged by that same identity.
    let sandbox = Sandbox::new(fixture_root)?;
    let original = sandbox.work().join(raw_name(b"bad-\xff\xfe.txt"));
    write(&original, b"payload")?;

    let trashed = trash::trash(&original)?;
    let body = info_body(&trashed)?;
    assert!(body.contains("%FF%FE"), "raw bytes must be percent-encoded: {body}");

    let (entries, problems) = trash::list(&sandbox.location())?;
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(entries.len(), 1, "the non-UTF-8 object must be listed, not dropped");
    use std::os::unix::ffi::OsStrExt;
    let name = entries[0].name.as_bytes();
    assert!(name.starts_with(b"bad-\xff\xfe"), "{name:?}");
    assert_eq!(entries[0].original, original, "the recorded path must round-trip");

    let position = trash::index_of(&entries, &entries[0].name).ok_or("its own name must match")?;
    assert_eq!(position, 0);

    trash::restore(&entries[0], &trash::restore_target(&entries[0], None))?;
    assert_eq!(fs::read(&original)?, b"payload", "restore must recreate the exact name");

    // The same round trip through permanent deletion.
    trash::trash(&original)?;
    let (entries, _) = trash::list(&sandbox.location())?;
    assert_eq!(entries.len(), 1);
    trash::purge(&entries[0])?;
    hics_fm_test_fs::assert_absent!(
        entries[0].object_path,
        "permanent delete must remove the object"
    );
    hics_fm_test_fs::assert_absent!(
        entries[0].info_path,
        "permanent delete must remove the sidecar"
    );
    Ok(())
}

#[test]
fn lossy_utf8_names_are_listed_separately_and_resolved_by_bytes() -> TestResult {
    let Some(fixture_root) =
        trash_home::isolated("lossy_utf8_names_are_listed_separately_and_resolved_by_bytes")?
    else {
        return Ok(());
    };
    // Two names that a lossy `to_string_lossy` renders identically (`\xfe` and `\xff`
    // both become U+FFFD) must stay two distinct entries. A display-string lookup can
    // only ever find one of them, so the identity of an entry is its raw name.
    let sandbox = Sandbox::new(fixture_root)?;
    let first = sandbox.work().join(raw_name(b"same-\xfe"));
    let second = sandbox.work().join(raw_name(b"same-\xff"));
    write(&first, b"one")?;
    write(&second, b"two")?;
    trash::trash(&first)?;
    trash::trash(&second)?;

    let (entries, problems) = trash::list(&sandbox.location())?;
    assert!(problems.is_empty(), "raw-byte names are valid entries: {problems:?}");
    assert_eq!(entries.len(), 2, "both entries must be listed");
    let origins: Vec<_> = entries.iter().map(|entry| entry.original.clone()).collect();
    assert!(
        origins.contains(&first) && origins.contains(&second),
        "each lossy-colliding name keeps its own original path: {origins:?}"
    );

    let first_entry = entries
        .iter()
        .find(|entry| entry.original == first)
        .ok_or("the entry whose name ends in 0xfe must be listed")?;
    let second_entry = entries
        .iter()
        .find(|entry| entry.original == second)
        .ok_or("the entry whose name ends in 0xff must be listed")?;
    assert_eq!(
        format!("{:?}", first_entry.name.to_string_lossy()),
        format!("{:?}", second_entry.name.to_string_lossy()),
        "precondition: the display strings collide"
    );
    assert_ne!(
        trash::index_of(&entries, &first_entry.name),
        trash::index_of(&entries, &second_entry.name),
        "the raw names must select different entries"
    );
    assert_eq!(
        trash::index_of(&entries, second_entry.name.as_os_str()),
        Some(entries.iter().position(|entry| entry.original == second).ok_or("position")?)
    );
    Ok(())
}

#[test]
fn recorded_path_with_parent_component_or_relative_form_is_rejected() -> TestResult {
    let Some(fixture_root) =
        trash_home::isolated("recorded_path_with_parent_component_or_relative_form_is_rejected")?
    else {
        return Ok(());
    };
    // Spec §6: “A relative pathname is to be from the directory in which the trash
    // directory resides … it MUST not include a “..” directory, and for files not
    // “under” that directory, absolute pathnames must be used.” A `Path=` that would
    // escape its trash directory is never accepted, so no restore can be redirected.
    assert!(
        trash::parse_info("[Trash Info]\nPath=relative/x\n").is_err(),
        "a relative Path= that leaves the trash directory must be refused"
    );
    assert!(
        trash::parse_info("[Trash Info]\nPath=/a/../etc/passwd\n").is_err(),
        "a Path= escaping through .. must be refused, not resolved"
    );
    assert!(
        trash::parse_info("[Trash Info]\nPath=/a/..\n").is_err(),
        "a Path= that is entirely .. must be refused"
    );
    assert!(
        trash::parse_info("[Trash Info]\nPath=\n").is_err(),
        "an empty Path= names no file and must be refused"
    );

    // A path containing `..` must be resolved before anything is recorded, so the
    // `Path=` this module writes never contains `..` and a later restore cannot be
    // redirected. The object here really is the file the resolved path names.
    let sandbox = Sandbox::new(fixture_root)?;
    let nested = sandbox.work().join("nested");
    fs::create_dir_all(&nested)?;
    let file = sandbox.work().join("file.txt");
    write(&file, b"x")?;
    // `/work/nested/..` resolves back to `/work`, and `file.txt` lives there.
    let sneaky = nested.join("..").join("file.txt");
    let trashed = trash::trash(&sneaky)?;
    let body = info_body(&trashed)?;
    assert!(!body.contains(".."), "the recorded path must be normalised: {body}");
    assert_eq!(field(&body, "Path="), Some(file.to_str().ok_or("utf8")?));
    hics_fm_test_fs::assert_absent!(file, "the resolved object is the one that moved");
    Ok(())
}

#[test]
fn info_without_the_first_line_is_reported_and_not_restorable() -> TestResult {
    let Some(fixture_root) =
        trash_home::isolated("info_without_the_first_line_is_reported_and_not_restorable")?
    else {
        return Ok(());
    };
    // Spec §6: “Its first line must be [Trash Info].” A body without it is malformed: keys
    // are only read inside the group, so the recorded path is unknown. The entry is
    // therefore reported as a problem and deliberately NOT listed — listing it with an
    // empty or guessed original path would offer a restore that cannot work.
    let sandbox = Sandbox::new(fixture_root)?;
    let root = sandbox.location().root;
    let file = sandbox.work().join("late.txt");
    write(&file, b"x")?;
    let trashed = trash::trash(&file)?;
    let body = info_body(&trashed)?;
    let without_header = format!("\n{}", body.replacen("[Trash Info]\n", "", 1));
    write(&trashed.info, without_header.as_bytes())?;

    let (entries, problems) = trash::list(&trash::TrashLocation { root, mount_scoped: false })?;
    assert!(entries.is_empty(), "a header-less info has no usable Path: {entries:?}");
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].contains("invalid first line"),
        "Path exists but its header is absent: {problems:?}"
    );
    assert_eq!(
        fs::read_to_string(&trashed.info)?,
        without_header,
        "keep invalid metadata for recovery"
    );
    assert!(trashed.trashed.exists(), "invalid header must not discard the object");
    Ok(())
}

#[test]
fn only_the_first_path_key_is_used() -> TestResult {
    // Spec §6: “If a string that starts with “Path=” or “DeletionDate=” occurs several
    // times, the first occurence is to be used.”
    let (path, date) = trash::parse_info(
        "[Trash Info]\nPath=/first\nDeletionDate=2026-01-01T00:00:00\nPath=/second\n\
         DeletionDate=2027-01-01T00:00:00\n",
    )?;
    assert_eq!(path, Path::new("/first"));
    assert_eq!(date, "2026-01-01T00:00:00");
    Ok(())
}

#[test]
fn shared_trash_permission_rule_follows_the_sticky_bit() -> TestResult {
    // Spec §5: “An administrator can create an $topdir/.Trash directory. The permissions
    // on this directories should permit all users who can trash files at all to write in
    // it.; and the “sticky bit” in the permissions must be set” and “the implementation
    // MUST, by default, check for the “sticky bit””.
    let layout = tempfile::tempdir()?;
    let shared = layout.path().join(".Trash");
    fs::create_dir(&shared)?;
    use std::os::unix::fs::PermissionsExt;
    let uid = trash::current_uid();
    for (mode, accepted) in
        [(0o1777, true), (0o755, false), (0o1755, true), (0o777, false), (0o775, false)]
    {
        fs::set_permissions(&shared, fs::Permissions::from_mode(mode))?;
        let root = shared.join(uid.to_string());
        remove_if_present(&root)?;
        let outcome = trash::mount_trash_for_tests(layout.path(), uid)
            .ok_or_else(|| format!("mode {mode:o} must produce a decision"))?;
        let used_shared = outcome == root;
        assert_eq!(used_shared, accepted, "mode {mode:o}: {outcome:?}");
        remove_if_present(&root)?;
        remove_if_present(&layout.path().join(format!(".Trash-{uid}")))?;
    }
    Ok(())
}

#[test]
fn a_symlinked_shared_trash_or_private_trash_is_never_used() -> TestResult {
    // Spec §5: “The implementation also MUST check that this directory is not a symbolic
    // link. If any of these checks fail, the implementation MUST NOT use this directory
    // for either trashing or undeleting files, even if an appropriate $uid directory (see
    // below) already exists in it.”
    use std::os::unix::fs::PermissionsExt;
    let layout = tempfile::tempdir()?;
    let target = layout.path().join("real-shared");
    let shared = layout.path().join(".Trash");
    fs::create_dir(&target)?;
    fs::set_permissions(&target, fs::Permissions::from_mode(0o1777))?;
    let uid = trash::current_uid();
    std::os::unix::fs::symlink(&target, &shared)?;
    // Even with a perfectly valid `$uid` subdirectory behind the link, it must not be used.
    fs::create_dir(target.join(uid.to_string()))?;

    let outcome = trash::mount_trash_for_tests(layout.path(), uid)
        .ok_or_else(|| "a symlinked .Trash must fall back, not fail".to_owned())?;
    assert_eq!(outcome, layout.path().join(format!(".Trash-{uid}")));
    hics_fm_test_fs::assert_absent!(
        target.join(uid.to_string()).join("files"),
        "nothing may be created behind the link"
    );
    Ok(())
}

#[test]
fn a_usable_shared_trash_takes_precedence_over_the_private_one() -> TestResult {
    // Spec §5, method (1): “If the directory exists and passes the checks, a subdirectory
    // of the $topdir/.Trash directory is to be used … ($topdir/.Trash/$uid).”
    use std::os::unix::fs::PermissionsExt;
    let layout = tempfile::tempdir()?;
    let shared = layout.path().join(".Trash");
    fs::create_dir(&shared)?;
    fs::set_permissions(&shared, fs::Permissions::from_mode(0o1777))?;
    let uid = trash::current_uid();
    let chosen = trash::mount_trash_for_tests(layout.path(), uid)
        .ok_or_else(|| "the shared trash must be chosen".to_owned())?;
    assert_eq!(chosen, shared.join(uid.to_string()));
    assert!(
        chosen.join("files").is_dir() && chosen.join("info").is_dir(),
        "the shared trash needs both files/ and info/: {chosen:?}"
    );
    remove_if_present(&shared.join(uid.to_string()))?;
    Ok(())
}

#[test]
fn without_a_shared_trash_the_private_one_is_created() -> TestResult {
    // Spec §5, method (2): “If an $topdir/.Trash directory is absent, an
    // $topdir/.Trash-$uid directory is to be used … the implementation MUST immediately
    // create it, without any warnings or delays for the user.”
    let layout = tempfile::tempdir()?;
    let uid = trash::current_uid();
    let chosen = trash::mount_trash_for_tests(layout.path(), uid)
        .ok_or_else(|| "the private trash must be created".to_owned())?;
    assert_eq!(chosen, layout.path().join(format!(".Trash-{uid}")));
    assert!(
        chosen.join("files").is_dir() && chosen.join("info").is_dir(),
        "the private trash is created immediately with files/ and info/: {chosen:?}"
    );
    Ok(())
}

#[test]
fn mount_discovery_ignores_devices_shared_by_other_mounts() -> TestResult {
    let Some(fixture_root) =
        trash_home::isolated("mount_discovery_ignores_devices_shared_by_other_mounts")?
    else {
        return Ok(());
    };
    // Spec §5, footnote 4: a top-directory trash is for “a partition/device different
    // from the one on which $XDG_DATA_HOME resides”. `st_dev` alone does not identify a
    // filesystem (btrfs subvolumes share it), so `$TMPDIR` is only the top directory here
    // because its statx mount id differs from the home filesystem's.
    let sandbox = Sandbox::new(fixture_root)?;
    let object = sandbox.work().join("obj.txt");
    write(&object, b"x")?;
    let topdir =
        trash::mount_point_of(&object).ok_or_else(|| "a top directory must be found".to_owned())?;
    assert!(object.starts_with(&topdir), "{topdir:?} must contain {object:?}");

    let object_facts = trash::mount_facts(&object).ok_or_else(|| "object facts".to_owned())?;
    let topdir_facts = trash::mount_facts(&topdir).ok_or_else(|| "topdir facts".to_owned())?;
    let home_facts =
        trash::mount_facts(&sandbox.location().root).ok_or_else(|| "home facts".to_owned())?;
    assert!(object_facts.same_filesystem(&topdir_facts), "the object is on its top directory");
    assert!(
        object_facts.same_filesystem(&home_facts),
        "this sandbox puts the home trash on the object's filesystem"
    );

    let other = trash::MountFacts {
        device: object_facts.device,
        mount_id: object_facts.mount_id,
        flags: object_facts.flags,
    };
    let another_mount =
        trash::MountFacts { mount_id: object_facts.mount_id.map(|id| id.wrapping_add(1)), ..other };
    assert!(
        !other.same_filesystem(&another_mount),
        "another mount of one device is another filesystem"
    );
    let read_only_elsewhere = trash::MountFacts { flags: object_facts.flags ^ 1, ..other };
    assert!(
        !other.same_filesystem(&read_only_elsewhere),
        "a different mount flag set is another filesystem"
    );
    Ok(())
}

#[test]
fn an_object_from_another_filesystem_retains_source_in_home_fallback() -> TestResult {
    let Some(fixture_root) =
        trash_home::isolated("an_object_from_another_filesystem_retains_source_in_home_fallback")?
    else {
        return Ok(());
    };
    const TEST: &str = "an_object_from_another_filesystem_retains_source_in_home_fallback";
    let sandbox = Sandbox::new(fixture_root)?;
    let elsewhere = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if !mount_trash_is_blocked(&elsewhere, TEST) {
        return Ok(());
    }
    let work = tempfile::tempdir_in(&elsewhere)?;
    let object = work.path().join("far-away.txt");
    assert_retained_file_fallback(&sandbox, &object, TEST)
}

fn assert_retained_file_fallback(sandbox: &Sandbox, outside: &Path, test: &str) -> TestResult {
    let home_facts = trash::mount_facts(sandbox.data()).ok_or("home mount facts")?;
    let outside_facts =
        trash::mount_facts(outside.parent().ok_or("source parent")?).ok_or("source mount facts")?;
    if home_facts.same_filesystem(&outside_facts) {
        test_support::skipped(test, "source and home share a filesystem");
        return Ok(());
    }
    let body = b"object from another filesystem";
    write(outside, body)?;
    let result = trash::trash(outside);
    assert!(matches!(result, Err(hics_fm_vfs::VfsError::Published { .. })), "{result:?}");
    assert_eq!(fs::read(outside)?, body, "fallback retains the original bytes");
    let (entries, problems) = trash::list(&sandbox.location())?;
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(entries.len(), 1, "fallback must publish exactly one discoverable copy");
    let entry = &entries[0];
    assert_eq!(entry.original, outside);
    assert!(
        entry.object_path.starts_with(sandbox.location().root),
        "listed object escaped the private Trash root: {:?}",
        entry.object_path
    );
    assert_eq!(fs::read(&entry.object_path)?, body);
    test_support::ran();
    Ok(())
}

#[test]
fn discovery_lists_the_home_trash() -> TestResult {
    let Some(fixture_root) = trash_home::isolated("discovery_lists_the_home_trash")? else {
        return Ok(());
    };
    // Spec §5: “For showing trashed files, implementations SHOULD support (1) and (2) at
    // the same time.” The home trash is always one of them.
    let sandbox = Sandbox::new(fixture_root)?;
    let file = sandbox.work().join("discover-me.txt");
    write(&file, b"x")?;
    let trashed = trash::trash(&file)?;

    let found = trash::discover_all();
    let home = trash::home_trash().ok_or("home trash")?;
    assert!(
        found.iter().any(|location| location.root == home && !location.mount_scoped),
        "home trash missing from {found:?}"
    );
    // Listing is read-only: the object is still there and discovery added nothing.
    assert!(trashed.trashed.exists(), "discovery must not move or delete anything");
    Ok(())
}

#[test]
fn a_trash_is_only_usable_when_it_is_a_real_directory_owned_by_this_user() -> TestResult {
    // The rejection rules `discover_all` applies to every candidate. A symlink, a foreign
    // owner or a file instead of a directory must all be refused: following a symlinked
    // `files/` would list objects outside the trash and could restore over them.
    let uid = trash::current_uid();
    let real = tempfile::tempdir()?;
    fs::create_dir(real.path().join("files"))?;
    fs::create_dir(real.path().join("info"))?;
    assert!(trash::usable_existing_trash(real.path(), uid), "a private trash is usable");

    // A symlinked root.
    let link_root = tempfile::tempdir()?;
    let root_link = link_root.path().join("Trash");
    std::os::unix::fs::symlink(real.path(), &root_link)?;
    assert!(
        !trash::usable_existing_trash(&root_link, uid),
        "a symlinked trash root must be refused"
    );

    // A symlinked `files/` inside an otherwise valid root.
    let linked_children = tempfile::tempdir()?;
    fs::create_dir(linked_children.path().join("info"))?;
    std::os::unix::fs::symlink(real.path().join("files"), linked_children.path().join("files"))?;
    assert!(
        !trash::usable_existing_trash(linked_children.path(), uid),
        "a symlinked files/ must be refused"
    );

    // Missing children.
    let empty = tempfile::tempdir()?;
    assert!(
        !trash::usable_existing_trash(empty.path(), uid),
        "a trash without files/ and info/ is not usable"
    );

    // A foreign owner (only testable when the uid differs from ours).
    if uid != 0 {
        assert!(
            !trash::usable_existing_trash(real.path(), uid + 1),
            "a trash owned by another user must be refused"
        );
    }

    // A file instead of a directory.
    let file_root = tempfile::tempdir()?;
    let as_file = file_root.path().join("Trash");
    write(&as_file, b"x")?;
    assert!(!trash::usable_existing_trash(&as_file, uid), "a regular file is not a trash");
    Ok(())
}

#[test]
fn discovery_does_not_create_missing_trash_directories() -> TestResult {
    let Some(fixture_root) =
        trash_home::isolated("discovery_does_not_create_missing_trash_directories")?
    else {
        return Ok(());
    };
    let sandbox = Sandbox::new(fixture_root)?;
    let root = sandbox.location().root.clone();
    // Nothing has been trashed yet, so the sandbox trash does not exist.
    let before = root.exists();
    let _ = trash::discover_all();
    if !before {
        hics_fm_test_fs::assert_absent!(root, "discovery must not create {root:?}");
    }
    Ok(())
}

/// Directory fallback must retain both trees and publish discoverable metadata.
#[test]
fn a_directory_uses_retained_fallback_on_a_trashless_mount() -> TestResult {
    let Some(fixture_root) =
        trash_home::isolated("a_directory_uses_retained_fallback_on_a_trashless_mount")?
    else {
        return Ok(());
    };
    const TEST: &str = "a_directory_uses_retained_fallback_on_a_trashless_mount";
    let sandbox = Sandbox::new(fixture_root)?;
    let elsewhere = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if !mount_trash_is_blocked(&elsewhere, TEST) {
        return Ok(());
    }
    let second = tempfile::Builder::new().prefix("dpfm-xfs2.").tempdir_in(&elsewhere)?;
    let home_facts = trash::mount_facts(sandbox.data()).ok_or("home mount facts")?;
    let source_facts = trash::mount_facts(second.path()).ok_or("source mount facts")?;
    if home_facts.same_filesystem(&source_facts) {
        test_support::skipped(TEST, "source and home share a filesystem");
        return Ok(());
    }
    let tree = second.path().join("tree");
    fs::create_dir(&tree)?;
    write(&tree.join("inner.txt"), b"inner")?;
    let result = trash::trash(&tree);
    assert!(matches!(result, Err(hics_fm_vfs::VfsError::Published { .. })), "{result:?}");
    assert_eq!(fs::read(tree.join("inner.txt"))?, b"inner");
    let (entries, problems) = trash::list(&sandbox.location())?;
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(entries.len(), 1, "fallback publishes exactly one discoverable tree");
    let entry = &entries[0];
    assert_eq!(entry.original, tree);
    assert!(
        entry.object_path.starts_with(sandbox.location().root),
        "restored entry escaped the private Trash root: {:?}",
        entry.object_path
    );
    assert_eq!(fs::read(entry.object_path.join("inner.txt"))?, b"inner");
    test_support::ran();
    Ok(())
}

/// A trashless-mount fallback retains source and a discoverable copy, reporting partial.
///
/// Skipped unless the machine provides such a mount: the test reads
/// `HICS_FM_TEST_TRASHLESS_MOUNT` and returns early when it is unset or usable. The point
/// is the *directory* path of the failsafe. The fixture must be on a different filesystem
/// with both mount-trash candidates provably blocked; this test never creates blockers.
#[test]
fn a_tree_from_a_trashless_mount_is_copied_but_source_retained() -> TestResult {
    let Some(fixture_root) =
        trash_home::isolated("a_tree_from_a_trashless_mount_is_copied_but_source_retained")?
    else {
        return Ok(());
    };
    const TEST: &str = "a_tree_from_a_trashless_mount_is_copied_but_source_retained";
    let Ok(mount) = std::env::var("HICS_FM_TEST_TRASHLESS_MOUNT") else {
        test_support::skipped(TEST, "HICS_FM_TEST_TRASHLESS_MOUNT is unset");
        return Ok(());
    };
    let mount = PathBuf::from(mount);
    if !mount.is_dir() {
        test_support::skipped(TEST, "HICS_FM_TEST_TRASHLESS_MOUNT is not a directory");
        return Ok(());
    }
    if !mount_trash_is_blocked(&mount, TEST) {
        return Ok(());
    }
    let sandbox = Sandbox::new(fixture_root)?;
    let home_facts = trash::mount_facts(sandbox.data()).ok_or("home mount facts")?;
    let tree = mount.join("src");
    assert!(fs::symlink_metadata(&tree)?.file_type().is_dir(), "fixture must be a real directory");
    if !mount_trash_is_blocked(&tree, TEST) {
        return Ok(());
    }
    let mount_facts = trash::mount_facts(&tree).ok_or("source mount facts")?;
    if home_facts.same_filesystem(&mount_facts) {
        test_support::skipped(TEST, "fixture and home share a filesystem");
        return Ok(());
    }
    let result = trash::trash(&tree);
    assert!(
        matches!(result, Err(hics_fm_vfs::VfsError::Published { .. })),
        "cross-volume fallback must report Published: {result:?}"
    );
    assert_eq!(fs::read(tree.join("a.txt"))?, b"alpha\n");
    assert_eq!(fs::read(tree.join("nested/b.txt"))?, b"beta\n");
    let (entries, problems) = trash::list(&sandbox.location())?;
    assert!(problems.is_empty(), "unexpected Trash listing issues: {problems:?}");
    let entry = entries
        .iter()
        .find(|entry| entry.original == tree)
        .ok_or("outer trash must preserve info for the partial copy")?;
    assert_eq!(fs::read(entry.object_path.join("a.txt"))?, b"alpha\n");
    assert_eq!(fs::read(entry.object_path.join("nested/b.txt"))?, b"beta\n");
    assert!(
        fs::symlink_metadata(entry.object_path.join("nested/link"))?.file_type().is_symlink(),
        "nested link was dereferenced in Trash"
    );
    assert!(
        fs::symlink_metadata(tree.join("nested/link"))?.file_type().is_symlink(),
        "nested link was dereferenced after restore at {tree:?}"
    );
    test_support::ran();
    Ok(())
}

#[test]
fn exact_header_and_first_keys_survive_extensions() -> TestResult {
    for prefix in ["# comment\n[Trash Info]", "[trash info]", " [Trash Info]"] {
        assert!(
            trash::parse_info(&format!("{prefix}\nPath=/x")).is_err(),
            "invalid first line {prefix:?}"
        );
    }
    let (path, date) = trash::parse_info(
        "[Trash Info]\r\n[Extension]\nPath=/a%20\nPath=/b\nDeletionDate=first\nDeletionDate=second",
    )?;
    assert_eq!(path, std::path::Path::new("/a "), "first path preserves escaped spaces");
    assert_eq!(date, "first", "first date wins");
    Ok(())
}

#[test]
fn trash_requires_host_data_root() -> TestResult {
    const CHILD: &str = "HICS_TEST_TRASH_PROFILE";
    if std::env::var_os(CHILD).is_none() {
        let decoy = tempfile::tempdir()?;
        let child = std::process::Command::new(std::env::current_exe()?)
            .args(["--exact", "trash_requires_host_data_root"])
            .env(CHILD, "1")
            .env("HOME", decoy.path())
            .env("XDG_DATA_HOME", decoy.path())
            .output()?;
        assert!(
            child.status.success() && String::from_utf8_lossy(&child.stdout).contains("1 passed"),
            "trash subprocess failed or empty: {child:?}"
        );
        assert_eq!(fs::read_dir(decoy.path())?.count(), 0, "wrote into ambient trash");
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let data = tmp.path().join("missing/selected");
    let file = tmp.path().join("source");
    fs::write(&file, b"original")?;
    assert_eq!(trash::home_trash(), None);
    assert!(trash::trash(&file).is_err(), "trash accepted an implicit profile");
    assert_eq!(fs::read(&file)?, b"original");
    assert!(trash::install_data_home("relative".into()).is_err(), "accepted relative root");
    assert!(trash::install_data_home(data.join("..")).is_err(), "accepted parent traversal");
    trash::install_data_home(data.clone())?;
    trash::install_data_home(data.clone())?;
    assert!(
        trash::install_data_home(tmp.path().join("other")).is_err(),
        "allowed profile redirection"
    );
    let redirect = tmp.path().join("redirect");
    fs::create_dir(&redirect)?;
    let parent = tmp.path().join("missing");
    std::os::unix::fs::symlink(&redirect, &parent)?;
    assert!(trash::trash(&file).is_err(), "followed a symlink while creating the data root");
    assert_eq!(fs::read_dir(&redirect)?.count(), 0, "unexpected files under symlink target");
    assert_eq!(fs::read(&file)?, b"original");
    fs::remove_file(parent)?;
    let receipt = trash::trash(&file)?;
    assert!(receipt.trashed.starts_with(data.join("Trash/files")), "wrong trash root");
    let location = trash::TrashLocation { root: data.join("Trash"), mount_scoped: false };
    let (entries, issues) = trash::list(&location)?;
    assert_eq!(issues.len(), 0);
    assert_eq!(entries.len(), 1);
    trash::restore(&entries[0], &file)?;
    assert_eq!(fs::read(file)?, b"original");
    Ok(())
}
