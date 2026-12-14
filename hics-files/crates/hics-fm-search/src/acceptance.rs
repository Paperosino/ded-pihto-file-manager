//! On-disk search acceptance. Every case owns its corpus and catalog.
use super::*;
use std::os::unix::ffi::OsStringExt;

fn query(root: &Path, cache: Option<&Path>, q: &str) -> Result<Json> {
    Ok(serde_json::from_str(&run(root, q, cache, true, || false)?)?)
}

#[test]
fn unicode_and_bytes_survive_reopen_and_refresh() -> Result<()> {
    let root = tempfile::tempdir()?;
    let cache = tempfile::tempdir()?;
    let (r, c) = (root.path(), cache.path());
    fs::write(r.join("Квартальныи\u{306}-ЁЖ-Straße.txt"), b"")?;
    fs::write(r.join(std::ffi::OsString::from_vec(b"\xff.txt".to_vec())), b"")?;
    fs::write(r.join(std::ffi::OsString::from_vec(b"\xfe.txt".to_vec())), b"")?;
    for (q, count) in [
        ("артал", 1),
        ("КВАРТАЛЬНЫЙ", 1),
        ("ёж", 1),
        ("е\u{308}ж", 1),
        ("STRASSE", 1),
        ("�.txt", 2),
        (r"\xff", 1),
    ] {
        let a = query(r, Some(c), q)?;
        assert_eq!(a["rows"].as_array().map(Vec::len), Some(count), "{q}");
        assert_eq!(a["rows"], query(r, None, q)?["rows"]);
    }
    assert!(
        query(r, Some(c), r"\xff")?["rows"][0]["uri"]
            .as_str()
            .is_some_and(|s| s.ends_with("/%FF.txt"))
    );
    fs::write(r.join("квартальный-2"), b"")?;
    let refreshed = query(r, Some(c), "АРТАЛ")?;
    assert_eq!(refreshed["refreshed"], 1);
    assert_eq!(refreshed["rows"].as_array().map(Vec::len), Some(2));
    Ok(())
}

#[test]
fn old_version_and_corrupt_segment_rebuild_both_catalogs() -> Result<()> {
    let root = tempfile::tempdir()?;
    let cache = tempfile::tempdir()?;
    fs::write(root.path().join("needle.txt"), b"needle")?;
    for (slot, text) in [("catalog-v3", "needle"), ("text-v3", "content:needle")] {
        let dir = cache.path().join(slot);
        let search = || query(root.path(), Some(cache.path()), text);
        let expected = search()?["rows"].clone();
        assert_eq!(expected.as_array().map(Vec::len), Some(1));
        let meta = dir.join("meta.json");
        let mut doc: Json = serde_json::from_slice(&fs::read(&meta)?)?;
        let mut payload: Json =
            serde_json::from_str(doc["payload"].as_str().ok_or("missing payload")?)?;
        payload["version"] = json!(VERSION - 1);
        doc["payload"] = Json::String(payload.to_string());
        fs::write(&meta, doc.to_string())?;
        for damage in [false, true] {
            if damage {
                let segment = fs::read_dir(&dir)?
                    .filter_map(|e| e.ok())
                    .map(|e| e.path())
                    .find(|p| p.extension().is_some_and(|ext| ext == "idx"))
                    .ok_or("missing segment")?;
                let mut bytes = fs::read(&segment)?;
                bytes[0] ^= 1;
                fs::write(segment, bytes)?;
            }
            let result = search()?;
            assert_eq!(result["reused"], false);
            assert_eq!(result["rows"], expected);
            assert_eq!(search()?["reused"], true);
        }
    }
    Ok(())
}

#[test]
fn private_catalogs_on_create_and_reopen() -> Result<()> {
    let root = tempfile::tempdir()?;
    let cache = tempfile::tempdir()?;
    fs::write(root.path().join("needle.txt"), b"needle")?;
    for (slot, text) in [("catalog-v3", "needle"), ("text-v3", "content:needle")] {
        let dir = cache.path().join(slot);
        for reused in [false, true] {
            assert_eq!(query(root.path(), Some(cache.path()), text)?["reused"], reused);
            assert_eq!(dir.metadata()?.mode() & 0o777, 0o700);
            for entry in fs::read_dir(&dir)? {
                let entry = entry?;
                assert_eq!(entry.metadata()?.mode() & 0o777, 0o600, "{:?}", entry.file_name());
            }
            if reused {
                continue;
            }
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o755))?;
            fs::set_permissions(dir.join("meta.json"), fs::Permissions::from_mode(0o644))?;
        }
    }
    Ok(())
}

#[test]
fn rescan_without_events_reconciles_burst() -> Result<()> {
    let root = tempfile::tempdir()?;
    let cache = tempfile::tempdir()?;
    let search = || query(root.path(), Some(cache.path()), "content:needle");
    let p = root.path().join("initial.txt");
    fs::write(&p, b"needle")?;
    assert_eq!(search()?["rows"].as_array().map(Vec::len), Some(1));
    // No watcher attached. Rewrite without changing the length.
    fs::write(p, b"absent")?;
    for n in 0..256 {
        let path = root.path().join(format!("entry-{n}.txt"));
        fs::write(&path, b"needle")?;
        if n % 2 == 0 {
            fs::remove_file(path)?;
        }
    }
    let result = search()?;
    assert_eq!(result["refreshed"], 1);
    assert_eq!(result["rows"].as_array().map(Vec::len), Some(128));
    assert_eq!(search()?["rows"], result["rows"]);
    Ok(())
}

#[test]
fn effective_index_worker_priority() -> Result<()> {
    std::thread::spawn(|| -> Result<()> {
        lower_priority();
        let root = tempfile::tempdir()?;
        for i in 0..32 {
            fs::write(root.path().join(i.to_string()), b"")?;
        }
        let mut measured = false;
        let scan = walk(root.path(), true, &|| false, None, 32, |_, _, _| {
            if !measured {
                // SAFETY: both queries address the calling Linux thread and take no pointers.
                let (nice, prio) = unsafe {
                    (
                        libc::getpriority(libc::PRIO_PROCESS, 0),
                        libc::syscall(libc::SYS_ioprio_get, 1, 0),
                    )
                };
                assert!(nice >= 10);
                assert_eq!(prio >> 13, 3);
                eprintln!("index worker nice={nice}, ioprio class={}", prio >> 13);
                measured = true;
            }
            Ok(true)
        })?;
        assert!(measured && !scan.incomplete());
        Ok(())
    })
    .join()
    .map_err(|_| "priority test failed")?
}

#[test]
fn exact_limit_is_not_truncation() -> Result<()> {
    let root = tempfile::tempdir()?;
    for n in 0..10_000 {
        fs::File::create_new(root.path().join(format!("hit-{n}")))?;
    }
    for truncated in [false, true] {
        if truncated {
            fs::File::create_new(root.path().join("hit-extra"))?;
        }
        let report = query(root.path(), None, "hit-")?;
        assert_eq!(report["rows"].as_array().map(Vec::len), Some(10_000));
        assert_eq!(report["limited"], truncated);
    }
    Ok(())
}

#[test]
fn gitignore_policy_reopens_in_isolated_home() -> Result<()> {
    if env::var_os("HICS_TEST_IGNORE_ROOT").is_none() {
        let dir = tempfile::tempdir()?;
        let output = std::process::Command::new(env::current_exe()?)
            .args([
                "--exact",
                "acceptance::gitignore_policy_reopens_in_isolated_home",
                "--nocapture",
            ])
            .env("HOME", dir.path())
            .env("XDG_CONFIG_HOME", dir.path().join("config"))
            .env("HICS_TEST_IGNORE_ROOT", "1")
            .output()?;
        assert!(
            output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
            "{output:?}"
        );
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let cache = tempfile::tempdir()?;
    // The child has a private home. Use an independent temp config for the test.
    let cfg = PathBuf::from(env::var_os("XDG_CONFIG_HOME").ok_or("config")?);
    fs::create_dir(&cfg)?;
    fs::create_dir_all(cfg.join("git"))?;
    fs::create_dir_all(cfg.join("hics-fm"))?;
    for name in ["visible.txt", "local.txt", "global.txt"] {
        fs::write(root.path().join(name), b"")?;
    }
    fs::write(root.path().join(".gitignore"), b"local.txt\n")?;
    let check = |expected| -> Result<()> {
        let (_, respect) = settings()?;
        for index in [None, Some(cache.path())] {
            let report: Json =
                serde_json::from_str(&run(root.path(), ".txt", index, respect, || false)?)?;
            assert_eq!(report["rows"].as_array().map(Vec::len), Some(expected));
        }
        Ok(())
    };
    check(2)?;
    fs::write(cfg.join("git/ignore"), "global.txt\n")?;
    check(1)?;
    fs::write(cfg.join("hics-fm/config.toml"), "version = 1\n[search]\nrespect_gitignore=false\n")?;
    check(3)?;
    Ok(())
}

#[test]
fn only_known_schema_and_boolean_flags_can_enable_indexing() -> Result<()> {
    assert_eq!(super::search_policy("version=1")?, (true, true));
    assert_eq!(
        super::search_policy(
            "version=1\nsearch.index.enabled=false\nsearch.respect_gitignore=false"
        )?,
        (false, false)
    );
    for bad in [
        "version=2",
        "search.index.enabled=true",
        "version=1\nsearch.index.enabled=1",
        "version=1\nsearch=false",
    ] {
        assert!(super::search_policy(bad).is_err(), "{bad}");
    }
    Ok(())
}

#[test]
fn stable_raw_ties_and_first_twenty_excerpts_on_reopen() -> Result<()> {
    let root = tempfile::tempdir()?;
    let cache = tempfile::tempdir()?;
    let mut expected = Vec::new();
    for dir in ["a", "a-", "b"] {
        let folder = root.path().join(dir);
        fs::create_dir(&folder)?;
        for n in (0..8).rev() {
            let path = folder.join(format!("item-{n}.txt"));
            fs::write(&path, b"needle")?;
            expected.push(path);
        }
    }
    expected.sort_by_key(|p| (p.file_name().map(|n| n.to_owned()), p.as_os_str().to_owned()));
    let expected = expected
        .iter()
        .map(|p| Uri::from_absolute_bytes(p.as_os_str().as_bytes()).map(|u| u.to_string()))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    for term in ["item-", "content:needle"] {
        for _ in 0..10 {
            let response = query(root.path(), Some(cache.path()), term)?;
            let rows = response["rows"].as_array().ok_or("missing results")?;
            assert_eq!(rows.len(), expected.len());
            for (index, row) in rows.iter().enumerate() {
                assert_eq!(row["uri"], expected[index]);
                assert_eq!(row["snippet"] == "needle", term == "content:needle" && index < 20);
            }
        }
    }
    Ok(())
}

#[test]
fn nested_mount_and_symlink_are_excluded() -> Result<()> {
    let fixture = tempfile::tempdir()?;
    let cache = tempfile::tempdir()?;
    let root = if let Some(base) = env::var_os("HICS_TEST_SEARCH_PRIVATE_MOUNT") {
        let root = PathBuf::from(base);
        let mount = root.join("nested");
        assert_ne!(mount_id(&root), mount_id(&mount));
        assert_eq!(fs::metadata(&root)?.dev(), fs::metadata(&mount)?.dev());
        assert!(mount.join("match-hidden.txt").is_file());
        root
    } else {
        let root = fixture.path().join("root");
        let outside = fixture.path().join("outside");
        fs::create_dir(&root)?;
        fs::create_dir(&outside)?;
        fs::write(root.join("match.txt"), b"needle")?;
        fs::write(outside.join("match-hidden.txt"), b"needle")?;
        std::os::unix::fs::symlink(outside, root.join("alias"))?;
        root
    };
    for (base, term) in
        [(None, "match"), (Some(cache.path()), "match"), (Some(cache.path()), "content:needle")]
    {
        let report = query(&root, base, term)?;
        let rows = report["rows"].as_array().ok_or("no rows")?;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["name"], "match.txt");
    }
    Ok(())
}
