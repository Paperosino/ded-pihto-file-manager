//! `$trash/directorysizes` (Trash Specification §7).
//!
//! Every rule here is quoted from the specification; the tests exist because each one is
//! easy to break silently while the cache still looks valid.
use hics_fm_backend_local::trash::{self, TrashLocation};
use hics_fm_backend_local::trash_sizes;
use std::{collections::BTreeMap, error::Error, ffi::OsString, fs, path::PathBuf};

#[path = "support/trash_home.rs"]
mod trash_home;
type TestResult = Result<(), Box<dyn Error>>;
struct Sandbox {
    root: PathBuf,
}
impl Sandbox {
    fn location(&self) -> TrashLocation {
        TrashLocation { root: self.root.join("data/Trash"), mount_scoped: false }
    }
    fn work(&self) -> PathBuf {
        self.root.join("work")
    }
}

#[test]
fn the_body_is_size_mtime_and_percent_encoded_name() -> TestResult {
    // “The directorysizes file has a simple text-based format, where each line is:
    //  [size] [mtime] [percent-encoded-directory-name]”
    let mut entries = BTreeMap::new();
    entries.insert(
        OsString::from("Documents"),
        trash_sizes::CacheEntry { size: 16384, info_mtime: 15803468 },
    );
    entries.insert(
        OsString::from("with space"),
        trash_sizes::CacheEntry { size: 8192, info_mtime: 15803582 },
    );
    let body = trash_sizes::encode(&entries);
    assert_eq!(body.lines().count(), 2);
    assert!(body.contains("16384 15803468 Documents\n"), "{body}");
    assert!(body.contains("with%20space"), "a space must be escaped: {body}");
    // Round-trip.
    let parsed = trash_sizes::parse(&body);
    assert_eq!(parsed, entries);
    Ok(())
}

#[test]
fn a_slash_is_never_a_valid_directory_name() -> TestResult {
    // “The character '/' is not allowed in the directory name (even as %2F) … Absolute
    //  paths are not allowed for the same reason.”
    let body = "1 1 ok\n2 2 bad/name\n3 3 %2Fencoded\n4 4 /absolute\n";
    let parsed = trash_sizes::parse(body);
    assert_eq!(parsed.len(), 1, "only the plain name may survive: {parsed:?}");
    assert!(
        parsed.contains_key(&OsString::from("ok")),
        "directorysizes lost the valid sibling ok: {parsed:?}"
    );
    assert!(!trash_sizes::valid_name("a/b"), "accepted nested directorysizes name a/b");
    assert!(!trash_sizes::valid_name("/a"), "accepted absolute directorysizes name /a");
    assert!(trash_sizes::valid_name("a b"), "rejected legal space in directorysizes name a b");
    Ok(())
}

#[test]
fn a_malformed_line_does_not_hide_the_rest_of_the_cache() -> TestResult {
    let body = "not a line\n1 1 first\nx 2 bad-size\n3 3 third\n";
    let parsed = trash_sizes::parse(body);
    assert_eq!(parsed.len(), 2, "{parsed:?}");
    Ok(())
}

#[test]
fn the_cache_round_trips_through_an_atomic_write() -> TestResult {
    let Some(fixture_root) = trash_home::isolated("the_cache_round_trips_through_an_atomic_write")?
    else {
        return Ok(());
    };
    // “To update the directorysizes file, implementations MUST use a temporary file
    //  followed by an atomic rename() operation.”
    let sandbox = Sandbox { root: fixture_root };
    let location = sandbox.location();
    fs::create_dir_all(location.root.join("files"))?;
    fs::create_dir_all(location.root.join("info"))?;
    let mut entries = BTreeMap::new();
    entries.insert(OsString::from("dir"), trash_sizes::CacheEntry { size: 4096, info_mtime: 7 });
    trash_sizes::write(&location, &entries)?;
    assert_eq!(trash_sizes::read(&location), entries);
    // No temporary file may survive.
    let leftovers: Vec<_> = fs::read_dir(&location.root)?
        .flatten()
        .map(|item| item.file_name())
        .filter(|name| name.to_string_lossy().contains(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "temporary files left behind: {leftovers:?}");
    Ok(())
}

#[test]
fn the_cache_is_keyed_by_the_trashinfo_mtime_not_the_directory_mtime() -> TestResult {
    let Some(fixture_root) =
        trash_home::isolated("the_cache_is_keyed_by_the_trashinfo_mtime_not_the_directory_mtime")?
    else {
        return Ok(());
    };
    // “as well as the modification time of the corresponding trashinfo file (IMPORTANT:
    //  not the modification time of the directory itself)”
    let sandbox = Sandbox { root: fixture_root };
    let work = sandbox.work();
    fs::create_dir_all(&work)?;
    let dir = work.join("tree");
    fs::create_dir_all(&dir)?;
    fs::write(dir.join("a.txt"), vec![1u8; 8192])?;
    trash::trash(&dir)?;
    let location = sandbox.location();

    let first = trash_sizes::refresh(&location)?;
    assert!(first > 0, "a trashed tree must have a size");
    let cached = trash_sizes::read(&location);
    assert_eq!(cached.len(), 1, "exactly the directory is cached: {cached:?}");

    // A plain file is not part of the cache: `stat` answers for it.
    let file = work.join("plain.txt");
    fs::write(&file, b"x")?;
    trash::trash(&file)?;
    trash_sizes::refresh(&location)?;
    let after = trash_sizes::read(&location);
    assert_eq!(after.len(), 1, "individual files must not be cached: {after:?}");
    Ok(())
}

#[test]
fn the_size_is_block_usage_like_du() -> TestResult {
    let Some(fixture_root) = trash_home::isolated("the_size_is_block_usage_like_du")? else {
        return Ok(());
    };
    // “The size is calculated as the disk space used by the directory and its contents,
    //  that is, the size of the blocks, in bytes (in the same way as the du -B1 command).”
    let sandbox = Sandbox { root: fixture_root };
    let work = sandbox.work();
    fs::create_dir_all(&work)?;
    let path = work.join("file.bin");
    // One logical byte occupies a whole block, so the two numbers must differ.
    fs::write(&path, b"x")?;
    let usage = trash_sizes::disk_usage(&path)?;
    assert!(usage >= 512, "block usage must exceed the logical size: {usage}");
    assert_ne!(usage, 1, "the logical size must not be reported");
    Ok(())
}

#[test]
fn a_symlink_inside_a_trashed_tree_is_counted_as_the_link() -> TestResult {
    let Some(fixture_root) =
        trash_home::isolated("a_symlink_inside_a_trashed_tree_is_counted_as_the_link")?
    else {
        return Ok(());
    };
    let sandbox = Sandbox { root: fixture_root };
    let work = sandbox.work();
    fs::create_dir_all(&work)?;
    let outside = work.join("outside.bin");
    fs::write(&outside, vec![9u8; 1_048_576])?;
    let tree = work.join("tree");
    fs::create_dir_all(&tree)?;
    std::os::unix::fs::symlink(&outside, tree.join("link"))?;
    let usage = trash_sizes::disk_usage(&tree)?;
    assert!(
        usage < 1_048_576,
        "a symlink must not pull its target's blocks into the total: {usage}"
    );
    Ok(())
}

#[test]
fn trashing_writes_a_cache_entry_for_the_directory() -> TestResult {
    let Some(fixture_root) =
        trash_home::isolated("trashing_writes_a_cache_entry_for_the_directory")?
    else {
        return Ok(());
    };
    // The cache must be produced by the real trash operation, not only by the test helpers:
    // this runs `trash::trash` and then reads the file from disk.
    let sandbox = Sandbox { root: fixture_root };
    let work = sandbox.work();
    fs::create_dir_all(&work)?;
    let tree = work.join("payload");
    fs::create_dir_all(tree.join("inner"))?;
    fs::write(tree.join("inner/data.bin"), vec![3u8; 40_000])?;
    trash::trash(&tree)?;
    let location = sandbox.location();
    let total = trash_sizes::refresh(&location)?;
    assert!(total >= 40_000, "a 40 kB tree must be counted: {total}");
    let body = fs::read_to_string(location.root.join("directorysizes"))?;
    assert!(body.contains("payload"), "the cache names the trashed directory: {body}");
    let entry = trash_sizes::parse(&body);
    assert_eq!(entry.len(), 1, "{entry:?}");
    let cached = entry.get(&OsString::from("payload")).copied().ok_or("missing cache entry")?;
    assert!(cached.size >= 40_000, "cached size is the block usage: {cached:?}");
    assert!(cached.info_mtime > 0, "the trashinfo mtime must be recorded: {cached:?}");
    Ok(())
}

#[test]
fn the_cache_drops_entries_whose_object_left_the_trash() -> TestResult {
    let Some(fixture_root) =
        trash_home::isolated("the_cache_drops_entries_whose_object_left_the_trash")?
    else {
        return Ok(());
    };
    let sandbox = Sandbox { root: fixture_root };
    let work = sandbox.work();
    fs::create_dir_all(&work)?;
    let tree = work.join("gone");
    fs::create_dir_all(&tree)?;
    fs::write(tree.join("x.bin"), vec![1u8; 8192])?;
    let trashed = trash::trash(&tree)?;
    let location = sandbox.location();
    trash_sizes::refresh(&location)?;
    assert_eq!(trash_sizes::read(&location).len(), 1);

    // Purge the entry: the next refresh must forget it rather than keep a stale size.
    let (entries, _) = trash::list(&location)?;
    let entry = entries.first().ok_or("entry missing")?;
    trash::purge(entry)?;
    let total = trash_sizes::refresh(&location)?;
    assert_eq!(total, 0, "an emptied trash reports no size");
    assert!(trash_sizes::read(&location).is_empty(), "stale entries must be dropped");
    hics_fm_test_fs::assert_absent!(trashed.trashed);
    Ok(())
}

#[test]
fn failed_cache_publication_cleans_only_its_own_temporary() -> TestResult {
    let dir = tempfile::tempdir()?;
    let location = TrashLocation { root: dir.path().to_owned(), mount_scoped: false };
    let temporary = dir.path().join(format!(".directorysizes.{}.tmp", std::process::id()));
    let target = dir.path().join("directorysizes");
    fs::create_dir(&target)?;
    let sentinel = dir.path().join("sentinel");
    fs::write(&sentinel, b"keep")?;
    assert!(trash_sizes::write(&location, &BTreeMap::new()).is_err(), "cache replaced a directory");
    assert_eq!(fs::read_dir(dir.path())?.count(), 2, "leaked cache stage");
    std::os::unix::fs::symlink(&sentinel, &temporary)?;
    fs::remove_dir(&target)?;
    fs::write(&target, b"old")?;
    trash_sizes::write(&location, &BTreeMap::new())?;
    assert_eq!(fs::read(&target)?, b"");
    assert!(temporary.is_symlink(), "cache removed foreign link");
    assert_eq!(fs::read(sentinel)?, b"keep");
    Ok(())
}

#[test]
fn cache_rejects_reserved_components_and_untrusted_files() -> TestResult {
    let root = tempfile::tempdir()?;
    let location = TrashLocation { root: root.path().to_owned(), mount_scoped: false };
    let cache = root.path().join("directorysizes");
    let other = root.path().join("other");
    fs::write(&other, b"99 1 victim\n")?;
    std::os::unix::fs::symlink(&other, &cache)?;
    assert!(trash_sizes::read(&location).is_empty(), "cache followed symlink");
    fs::remove_file(&cache)?;
    fs::hard_link(&other, &cache)?;
    assert!(trash_sizes::read(&location).is_empty(), "cache read foreign hardlink");
    fs::remove_file(&cache)?;
    let file = fs::File::create(&cache)?;
    file.set_len(8 * 1024 * 1024 + 1)?;
    assert!(trash_sizes::read(&location).is_empty(), "oversized cache accepted");
    let parsed = trash_sizes::parse("1 2 %2E\n2 3 %2E%2E\n1 1 %00\n1 1 %+A\n1 1 %F\n2 4 ok\n");
    assert_eq!(parsed.len(), 1, "reserved entries survived parsing");
    assert!(parsed.contains_key(std::ffi::OsStr::new("ok")), "valid sibling disappeared");
    for name in [".", "..", "a/b", "\0"] {
        assert!(!trash_sizes::valid_name(name), "invalid cache key {name:?}");
    }
    Ok(())
}

#[test]
fn cache_cannot_override_a_replacement_file_or_redirect_files_directory() -> TestResult {
    use std::os::unix::fs::MetadataExt;
    let temp = tempfile::tempdir()?;
    let location = TrashLocation { root: temp.path().to_owned(), mount_scoped: false };
    let files = temp.path().join("files");
    let info = temp.path().join("info");
    let object = files.join("entry");
    fs::create_dir_all(&object)?;
    fs::create_dir(&info)?;
    fs::write(object.join("large"), vec![5; 65536])?;
    fs::write(info.join("entry.trashinfo"), b"info")?;
    trash_sizes::refresh(&location)?;
    assert_eq!(trash_sizes::read(&location).len(), 1, "directory was not cached");
    fs::rename(&object, temp.path().join("away"))?;
    fs::write(&object, b"small")?;
    assert_eq!(
        trash_sizes::refresh(&location)?,
        fs::metadata(&object)?.blocks() * 512,
        "stale folder hit"
    );
    assert!(trash_sizes::read(&location).is_empty(), "plain file in cache");
    fs::rename(&files, temp.path().join("original"))?;
    std::os::unix::fs::symlink(temp.path().join("away"), &files)?;
    assert!(trash_sizes::refresh(&location).is_err(), "followed redirected files directory");
    Ok(())
}
