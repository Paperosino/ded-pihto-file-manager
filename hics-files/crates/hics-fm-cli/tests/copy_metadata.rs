//! A real unprivileged copy must report metadata loss instead of failing the journal commit.
use std::{fs, os::unix::fs::MetadataExt, path::Path, process::Command};
type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn cli_copy_reports_owner_and_privilege_loss_and_keeps_the_published_file() -> TestResult {
    if rustix::process::geteuid().is_root() {
        hics_fm_core::test_support::skipped(
            "cli_copy_reports_owner_and_privilege_loss_and_keeps_the_published_file",
            "the warning fixture requires an unprivileged caller",
        );
        return Ok(());
    }
    let source = ["/usr/bin/passwd", "/usr/bin/sudo"].into_iter().map(Path::new).find(|path| {
        fs::metadata(path).is_ok_and(|meta| {
            meta.is_file() && meta.uid() == 0 && meta.mode() & 0o7000 != 0 && meta.len() > 0
        })
    });
    let Some(source) = source else {
        hics_fm_core::test_support::skipped(
            "cli_copy_reports_owner_and_privilege_loss_and_keeps_the_published_file",
            "no root-owned SUID file is available",
        );
        return Ok(());
    };
    let root = tempfile::tempdir()?;
    let target = root.path().join("privileged-copy");
    let state = root.path().join("state");
    let cache = root.path().join("cache");
    let home = root.path().join("home");
    for dir in [&state, &cache, &home] {
        fs::create_dir_all(dir)?;
    }
    let output = Command::new(env!("CARGO_BIN_EXE_hics-fm-cli"))
        .env("HOME", &home)
        .env("XDG_STATE_HOME", &state)
        .env("XDG_CACHE_HOME", &cache)
        .args(["--op", "copy"])
        .arg(source)
        .arg(&target)
        .arg("--json")
        .output()?;
    assert!(
        output.status.success(),
        "CLI copy failed: {:?} {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let lines = String::from_utf8(output.stdout)?
        .lines()
        .map(serde_json::from_str::<serde_json::Value>)
        .collect::<Result<Vec<_>, _>>()?;
    let result =
        lines.iter().find(|line| line["event"] == "result").ok_or("missing result event")?;
    assert_eq!(
        (&result["status"], &result["incomplete"]),
        (&serde_json::json!(0), &serde_json::json!(0)),
        "copy result: {result}"
    );
    let committed =
        lines.iter().find(|line| line["event"] == "committed").ok_or("missing committed event")?;
    let op = committed["op"].as_str().ok_or("committed event lacks an operation id")?;
    assert_eq!(op.len(), 26, "operation id must be a ULID: {op}");
    let meta = fs::metadata(&target)?;
    assert_eq!(
        meta.mode() & 0o7777,
        0o755,
        "foreign SUID/SGID/sticky must be cleared, not left behind"
    );
    assert_ne!(meta.uid(), 0, "unprivileged copy unexpectedly became root-owned");
    assert_eq!(fs::read(&target)?, fs::read(source)?, "published bytes must match the source");
    let journal = state.join("hics-fm/undo.jsonl");
    let report = Command::new(env!("CARGO_BIN_EXE_hics-fm-cli"))
        .env("HOME", &home)
        .env("XDG_STATE_HOME", &state)
        .env("XDG_CACHE_HOME", &cache)
        .arg("journal")
        .arg(&journal)
        .arg("--json")
        .output()?;
    assert!(
        report.status.success(),
        "CLI journal failed: {:?} {}",
        report.status,
        String::from_utf8_lossy(&report.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&report.stdout)?;
    let warnings = report["warnings"].as_array().ok_or("missing warning list")?;
    assert_eq!(warnings.len(), 1, "warning list: {report}");
    assert_eq!(warnings[0]["warnings"]["owner_denied"], true, "owner warning: {report}");
    assert_eq!(
        warnings[0]["warnings"]["special_bits_cleared"], true,
        "privilege-bit warning: {report}"
    );
    assert_eq!(
        warnings[0]["op"].as_str(),
        Some(op),
        "journal and committed event must name the same operation: {report}"
    );
    // The target birth time is the copy's creation time; the source mtime is preserved.
    let stat = |path: &Path| -> Result<serde_json::Value, Box<dyn std::error::Error>> {
        let output = Command::new(env!("CARGO_BIN_EXE_hics-fm-cli"))
            .env("HOME", &home)
            .env("XDG_STATE_HOME", &state)
            .env("XDG_CACHE_HOME", &cache)
            .arg("stat")
            .arg(path)
            .arg("--json")
            .output()?;
        assert!(
            output.status.success(),
            "CLI stat failed for {path:?}: {:?} {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(serde_json::from_slice(&output.stdout)?)
    };
    let source_stat = stat(source)?;
    let target_stat = stat(&target)?;
    assert_eq!(
        target_stat["mtime"], source_stat["mtime"],
        "mtime must be restored from the source"
    );
    assert_ne!(
        target_stat["btime"], source_stat["btime"],
        "the copy must not claim the source birth time"
    );
    assert!(
        target_stat["btime"]["sec"].as_i64().ok_or("target btime missing")?
            > source_stat["btime"]["sec"].as_i64().ok_or("source btime missing")?,
        "target btime must be the copy creation time"
    );
    Ok(())
}

#[test]
fn cli_batch_copy_preserves_conflict_and_reports_distinct_commits() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let dst = root.join("out");
    fs::create_dir(&dst)?;
    fs::write(dst.join("b"), b"old")?;
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_hics-fm-cli"));
    cmd.env("HOME", root)
        .env("XDG_STATE_HOME", root.join("state"))
        .env("XDG_CACHE_HOME", root.join("cache"))
        .args(["--op", "copy"]);
    for name in ["a", "b", "c"] {
        fs::write(root.join(name), name)?;
        cmd.arg(root.join(name));
    }
    let output = cmd.arg(&dst).arg("--json").output()?;
    assert!(!output.status.success(), "partial success must be reported");
    let rows = String::from_utf8(output.stdout)?
        .lines()
        .map(serde_json::from_str::<serde_json::Value>)
        .collect::<Result<Vec<_>, _>>()?;
    let commits: Vec<_> = rows.iter().filter(|r| r["event"] == "committed").collect();
    assert_eq!(commits.len(), 2, "{rows:?} {output_err:?}", output_err = output.stderr);
    assert_ne!(commits[0]["op"], commits[1]["op"]);
    assert!(rows.iter().any(|r| r["event"] == "refused" && r["index"] == 2), "missing refusal");
    for (name, data) in [("a", "a"), ("b", "old"), ("c", "c")] {
        assert_eq!(fs::read_to_string(dst.join(name))?, data);
    }
    Ok(())
}
