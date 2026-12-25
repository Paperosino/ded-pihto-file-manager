//! tests module for scope.
use super::*;
use std::os::unix::fs::symlink;

fn tree() -> Result<(tempfile::TempDir, PathBuf)> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("tree");
    fs::create_dir(&root)?;
    fs::write(root.join("original.txt"), b"original")?;
    Ok((dir, root))
}

fn replace(root: &Path) -> Result<()> {
    fs::rename(root, root.with_extension("before"))?;
    fs::create_dir(root)?;
    fs::write(root.join("replacement.txt"), b"replacement")?;
    Ok(())
}

#[test]
fn pinned_rows_never_switch_directory() -> Result<()> {
    let (_dir, root) = tree()?;
    let scope = Scope::exact(&root)?;
    let expected = fs::metadata(root.join("original.txt"))?;
    replace(&root)?;
    assert_eq!(scope.metadata(&root.join("original.txt"))?.ino(), expected.ino());
    assert_eq!(
        scope.metadata(&root.join("replacement.txt")).err().map(|e| e.kind()),
        Some(std::io::ErrorKind::NotFound)
    );
    assert!(scope.finish(Ok(())).is_err(), "returned results after a root swap");
    Ok(())
}

#[test]
fn ancestors_cannot_redirect_metadata() -> Result<()> {
    let (dir, root) = tree()?;
    let scope = Scope::exact(&root)?;
    fs::write(dir.path().join("outside"), b"private")?;
    symlink(dir.path(), root.join("alias"))?;
    assert!(scope.metadata(&root.join("alias"))?.is_symlink(), "lost link metadata");
    for p in ["alias/outside", "../outside"] {
        assert!(scope.metadata(&root.join(p)).is_err(), "read outside scope via {p}");
    }
    Ok(())
}

#[test]
fn explicit_alias_and_saved_root_differ() -> Result<()> {
    let (dir, root) = tree()?;
    let alias = dir.path().join("alias");
    symlink(&root, &alias)?;
    assert_eq!(Scope::select(&alias)?.path, root);
    assert!(Scope::exact(&alias).is_err(), "saved scope followed a redirect");
    Ok(())
}

#[test]
fn magic_and_virtual_roots_are_refused() -> Result<()> {
    let (_dir, root) = tree()?;
    let file = fs::File::open(root)?;
    let link = format!("/proc/self/fd/{}", file.as_raw_fd());
    for p in [link.as_str(), "/", "/sys", "/proc", "/dev", "."] {
        assert!(Scope::select(Path::new(p)).is_err(), "unexpected search root {p}");
    }
    Ok(())
}

#[test]
fn late_marker_invalidates_answer() -> Result<()> {
    let (dir, root) = tree()?;
    let scope = Scope::exact(&root)?;
    symlink("missing", dir.path().join(".hics-noindex"))?;
    assert!(scope.finish(Ok("visible")).is_err(), "ancestor opt-out ignored");
    Ok(())
}

#[test]
fn bounded_retry_preserves_other_errors() {
    use rustix::io::Errno;
    for (error, expected) in [(Errno::AGAIN, 4), (Errno::IO, 1), (Errno::XDEV, 1)] {
        let mut calls = 0;
        let result = resolve::<()>(|| {
            calls += 1;
            Err(error)
        });
        assert_eq!((calls, result), (expected, Err(error)));
    }
}

#[test]
fn saved_catalog_requires_same_directory() -> Result<()> {
    for full in [false, true] {
        let (_dir, root) = tree()?;
        let cache = tempfile::tempdir()?;
        drop(durable::obtain(&root, cache.path(), false, full, false, &|| false)?);
        assert_eq!(durable::previous_root(cache.path(), full)?, root);
        replace(&root)?;
        assert!(
            durable::previous_root(cache.path(), full).is_err(),
            "reused selection on same mount"
        );
        assert!(
            durable::obtain(&root, cache.path(), false, full, true, &|| false).is_err(),
            "background indexed replacement"
        );
        let snap = durable::obtain(&root, cache.path(), false, full, false, &|| false)?;
        assert!(!snap.reused, "explicit request reused stale catalog");
    }
    Ok(())
}

#[test]
fn pending_and_error_require_same_directory() -> Result<()> {
    for status in ["pending", "error"] {
        let (_dir, root) = tree()?;
        let scope = Scope::exact(&root)?;
        let cache = tempfile::tempdir()?;
        recovery::save(cache.path(), true, &scope, status)?;
        assert_eq!(durable::previous_root(cache.path(), true)?, root);
        replace(&root)?;
        assert!(
            durable::previous_root(cache.path(), true).is_err(),
            "resumed {status} on replacement"
        );
    }
    Ok(())
}

#[test]
fn cancellation_precedes_root_io() -> Result<()> {
    let (dir, root) = tree()?;
    let paths = SearchPaths::new(dir.path().join("config"), dir.path().join("cache"))?;
    let uri = Uri::from_absolute_bytes(root.as_os_str().as_bytes())?;
    fs::remove_dir_all(&root)?;
    for mode in [false, true] {
        assert!(
            matches!(
                search(&paths, uri.as_str(), "test", mode, || true),
                Err(SearchError::Cancelled)
            ),
            "cancelled search reported unavailable"
        );
    }
    Ok(())
}

#[test]
fn non_utf8_selection_round_trips() -> Result<()> {
    let (dir, root) = tree()?;
    let raw = dir.path().join(std::ffi::OsStr::from_bytes(b"raw-\xff"));
    fs::rename(root, &raw)?;
    let cache = tempfile::tempdir()?;
    drop(durable::obtain(&raw, cache.path(), false, false, false, &|| false)?);
    assert_eq!(durable::previous_root(cache.path(), false)?, raw);
    Ok(())
}

#[test]
fn stamps_use_pinned_parent_and_reject_redirects() -> Result<()> {
    let (_dir, root) = tree()?;
    let scope = Scope::exact(&root)?;
    let folder = root.join("folder");
    fs::create_dir(&folder)?;
    let p = folder.join("leaf");
    fs::write(&p, b"first")?;
    let mut reader = StampReader::new(&scope);
    let original = stamp(&fs::symlink_metadata(&p)?);
    assert_eq!(reader.read(&p)?, (original, false));
    fs::rename(&folder, root.join("moved"))?;
    symlink("moved", &folder)?;
    assert_eq!(reader.read(&p)?, (original, false));
    assert!(StampReader::new(&scope).read(&p).is_err(), "followed redirected parent");
    assert!(reader.read(&root.join("../sibling")).is_err(), "escaped via parent");
    assert_eq!(reader.read(&folder)?, (stamp(&fs::symlink_metadata(&folder)?), false));
    Ok(())
}
