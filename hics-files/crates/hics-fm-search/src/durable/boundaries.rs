//! boundaries module for durable.
use super::*;
use std::os::unix::fs::symlink;

fn query(root: &Path, cache: &Path, full: bool, respect: bool) -> Result<Json> {
    let text = if full { "content:scopeword" } else { "scopeword" };
    Ok(serde_json::from_str(&run(root, text, Some(cache), respect, || false)?)?)
}

fn count(value: &Json) -> Option<usize> {
    value["rows"].as_array().map(Vec::len)
}

#[test]
fn newly_inherited_ignore_restricts_both_slots() -> Result<()> {
    let outer = tempfile::tempdir()?;
    let cache = tempfile::tempdir()?;
    let root = outer.path().join("selected");
    fs::create_dir(&root)?;
    fs::write(root.join("scopeword.txt"), b"scopeword")?;
    for full in [false, true] {
        assert_eq!(count(&query(&root, cache.path(), full, true)?), Some(1));
    }
    let rule = outer.path().join(".gitignore");
    fs::write(&rule, b"scopeword.txt\n")?;
    let fresh: Json = serde_json::from_str(&run(&root, "scopeword", None, true, || false)?)?;
    assert_eq!(count(&fresh), Some(0));
    for full in [false, true] {
        assert_eq!(count(&query(&root, cache.path(), full, true)?), Some(0));
    }
    fs::remove_file(rule)?;
    for full in [false, true] {
        assert_eq!(count(&query(&root, cache.path(), full, true)?), Some(1));
    }
    Ok(())
}

#[test]
fn swapped_directory_cannot_receive_watches() -> Result<()> {
    let root = tempfile::tempdir()?;
    let cache = tempfile::tempdir()?;
    let dir = root.path().join("folder");
    fs::create_dir(&dir)?;
    fs::write(dir.join("scopeword.txt"), b"file")?;
    query(root.path(), cache.path(), false, true)?;
    fs::rename(&dir, root.path().join("away"))?;
    fs::create_dir(&dir)?;
    assert!(
        Changes::attach(cache.path(), false, &|| false).is_err(),
        "attached to another directory with the same name"
    );
    Ok(())
}

#[test]
fn intermediate_redirect_cannot_authorize_refresh() -> Result<()> {
    let root = tempfile::tempdir()?;
    let cache = tempfile::tempdir()?;
    let dir = root.path().join("inner");
    fs::create_dir_all(dir.join("leaf"))?;
    fs::write(dir.join("leaf/scopeword"), b"scopeword")?;
    assert_eq!(count(&query(root.path(), cache.path(), false, true)?), Some(1));
    let other = tempfile::tempdir()?;
    fs::rename(&dir, other.path().join("outside"))?;
    symlink(other.path().join("outside"), dir)?;
    assert!(Changes::attach(cache.path(), false, &|| false).is_err(), "followed intermediate link");
    assert_eq!(count(&query(root.path(), cache.path(), false, true)?), Some(0));
    Ok(())
}

#[test]
fn initially_hidden_subtree_returns_when_marker_removed() -> Result<()> {
    let root = tempfile::tempdir()?;
    let cache = tempfile::tempdir()?;
    let child = root.path().join("child");
    fs::create_dir(&child)?;
    fs::write(child.join("scopeword.txt"), b"scopeword")?;
    let marker = child.join(".hics-noindex");
    symlink("dangling", &marker)?;
    for full in [false, true] {
        assert_eq!(count(&query(root.path(), cache.path(), full, false)?), Some(0));
    }
    fs::remove_file(marker)?;
    for full in [false, true] {
        assert_eq!(count(&query(root.path(), cache.path(), full, false)?), Some(1));
    }
    Ok(())
}

#[test]
fn ancestor_policy_wakes_background_without_child_event() -> Result<()> {
    let outer = tempfile::tempdir()?;
    let cache = tempfile::tempdir()?;
    let root = outer.path().join("selected");
    fs::create_dir(&root)?;
    fs::write(root.join("scopeword.txt"), b"scopeword")?;
    query(&root, cache.path(), false, true)?;
    let changes = Changes::attach(cache.path(), false, &|| false)?;
    assert!(!changes.policy_changed(), "unexpected initial invalidation");
    fs::write(outer.path().join(".ignore"), b"scopeword.txt\n")?;
    assert!(changes.policy_changed(), "new inherited ignore not detected");
    assert!(
        Changes::attach(cache.path(), false, &|| false).is_err(),
        "attached despite changed rules"
    );
    assert_eq!(count(&query(&root, cache.path(), false, true)?), Some(0));
    Ok(())
}

#[test]
fn disabled_patterns_do_not_suppress_marker() -> Result<()> {
    let outer = tempfile::tempdir()?;
    let cache = tempfile::tempdir()?;
    let root = outer.path().join("selected");
    fs::create_dir(&root)?;
    fs::write(root.join("scopeword.txt"), b"scopeword")?;
    query(&root, cache.path(), false, false)?;
    let changes = Changes::attach(cache.path(), false, &|| false)?;
    fs::write(outer.path().join(".gitignore"), b"*")?;
    assert!(!changes.policy_changed(), "disabled optional rules woke the worker");
    symlink("missing", outer.path().join(".hics-noindex"))?;
    assert!(changes.policy_changed(), "mandatory marker did not wake worker");
    assert_eq!(count(&query(&root, cache.path(), false, false)?), Some(0));
    Ok(())
}

#[test]
fn replacement_is_a_rebuild_even_with_same_children() -> Result<()> {
    let root = tempfile::tempdir()?;
    let cache = tempfile::tempdir()?;
    let old = tempfile::tempdir()?;
    let dir = root.path().join("child");
    fs::create_dir(&dir)?;
    fs::write(dir.join("scopeword.txt"), b"scopeword")?;
    query(root.path(), cache.path(), false, true)?;
    fs::rename(&dir, old.path().join("old"))?;
    fs::create_dir(&dir)?;
    fs::write(dir.join("scopeword.txt"), b"other")?;
    let report = query(root.path(), cache.path(), false, true)?;
    assert_eq!(report["reused"], false);
    assert_eq!(count(&report), Some(1));
    Ok(())
}

#[test]
fn removed_marker_wakes_worker_without_watching_private_tree() -> Result<()> {
    let root = tempfile::tempdir()?;
    let cache = tempfile::tempdir()?;
    let child = root.path().join("private");
    fs::create_dir(&child)?;
    let marker = child.join(".hics-noindex");
    fs::write(&marker, b"")?;
    fs::write(child.join("scopeword.txt"), b"scopeword")?;
    assert_eq!(count(&query(root.path(), cache.path(), false, true)?), Some(0));
    let record = root_record(cache.path(), false)?;
    assert!(!record.dirs.contains(child.as_os_str().as_bytes()), "private folder enrolled");
    assert_eq!(record.markers.len(), 1);
    assert_eq!(record.entries, 1);
    let changes = Changes::attach(cache.path(), false, &|| false)?;
    assert!(!changes.policy_changed(), "intact marker invalidated");
    fs::remove_file(marker)?;
    assert!(changes.policy_changed(), "marker removal did not wake worker");
    Ok(())
}

#[test]
fn renamed_subtree_keeps_only_new_paths() -> Result<()> {
    let root = tempfile::tempdir()?;
    let cache = tempfile::tempdir()?;
    let from = root.path().join("from");
    let to = root.path().join("to");
    fs::create_dir_all(from.join("deep"))?;
    fs::write(from.join("deep/scopeword.txt"), b"scopeword")?;
    for full in [false, true] {
        assert_eq!(count(&query(root.path(), cache.path(), full, true)?), Some(1));
    }
    fs::rename(from, &to)?;
    for full in [false, true] {
        let result = query(root.path(), cache.path(), full, true)?;
        assert_eq!(count(&result), Some(1));
        let rows = result["rows"].to_string();
        assert!(
            rows.contains("/to/deep/") && !rows.contains("/from/"),
            "stale row after rename: {rows}"
        );
    }
    Ok(())
}

#[test]
fn missing_policy_history_cannot_resume() -> Result<()> {
    let root = tempfile::tempdir()?;
    let cache = tempfile::tempdir()?;
    fs::write(root.path().join("scopeword"), b"file")?;
    query(root.path(), cache.path(), false, true)?;
    let current = root_record(cache.path(), false)?;
    let mut payload = serde_json::to_value(&current)?;
    payload.as_object_mut().ok_or("missing object")?.remove("inherited");
    let old: Record = serde_json::from_value(payload)?;
    assert!(!old.valid(&current), "legacy checkpoint accepted despite unknown ancestor rules");
    assert!(current.valid(&current), "positive control cannot reuse current checkpoint");
    Ok(())
}
