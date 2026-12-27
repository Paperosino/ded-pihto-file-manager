//! Actual CLI process review/acknowledgement with private journals only.
use hics_fm_ops::{Event, EventKind, Journal, Limits, MutationKind, OpId, State};
use std::{fs, process::Command};
fn cli(path: &std::path::Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_hics-fm-cli"));
    command.arg("journal").arg(path).arg("--json");
    command
}
#[test]
fn actual_cli_reports_then_records_explicit_review_without_filesystem_mutation()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let target = root.path().join("preserved");
    fs::write(&target, b"user content")?;
    let id = OpId::new()?;
    let mut journal = Journal::open(&path, Limits::default())?;
    journal.append(Event::new(
        id,
        EventKind::Begin {
            symlink: None,
            directory_metadata: None,
            hardlink: None,
            mkdir: None,
            create_file: None,
            copy: None,
            observed: None,
            kind: MutationKind::Mkdir,
            source: None,
            target: hics_fm_core::Uri::from_absolute_bytes(target.as_os_str().as_encoded_bytes())?
                .to_string(),
        },
    )?)?;
    drop(journal);
    let before = fs::read(&path)?;
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o400))?;
    let listed = cli(&path).output()?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    assert!(listed.status.success(), "journal inspection failed with {:?}", listed.status);
    let report: serde_json::Value = serde_json::from_slice(&listed.stdout)?;
    assert_eq!(report["pending"][0]["op"], id.to_string());
    assert!(
        report["reviewed"].is_null(),
        "inspection unexpectedly acknowledged an operation: {report:?}"
    );
    assert_eq!(fs::read(&path)?, before);
    let acknowledged = cli(&path).arg("--ack-reviewed").arg(id.to_string()).output()?;
    assert!(
        acknowledged.status.success(),
        "review acknowledgement failed: {:?}",
        acknowledged.status
    );
    let report: serde_json::Value = serde_json::from_slice(&acknowledged.stdout)?;
    assert_eq!(report["pending"].as_array().map(Vec::len), Some(0));
    assert_eq!(report["reviewed"], id.to_string());
    assert_eq!(fs::read(target)?, b"user content");
    assert!(
        fs::read(&path)?.starts_with(&before),
        "review rewrote the preexisting journal prefix at {path:?}"
    );
    let journal = Journal::open_existing(&path, Limits::default())?;
    assert_eq!(journal.state(id), Some(State::Reviewed));
    Ok(())
}
#[test]
fn cli_does_not_create_missing_or_repair_corrupt_logs() -> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let missing = root.path().join("missing.jsonl");
    assert!(
        !cli(&missing).output()?.status.success(),
        "inspection of missing journal succeeded: {missing:?}"
    );
    hics_fm_test_fs::assert_absent!(missing);
    let path = root.path().join("undo.jsonl");
    drop(Journal::open(&path, Limits::default())?);
    fs::write(&path, b"{broken}\n")?;
    let before = fs::read(&path)?;
    assert!(
        !cli(&path).arg("--ack-reviewed").arg(OpId::new()?.to_string()).output()?.status.success(),
        "corrupt journal accepted review at {path:?}"
    );
    assert_eq!(fs::read(path)?, before);
    Ok(())
}

#[test]
fn cli_exposes_committed_warnings_without_reclassifying_or_rewriting()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let op = OpId::new()?;
    let mut journal = Journal::open(&path, Limits::default())?;
    let mut options = hics_fm_vfs::CopyFileOptions::private_data();
    options.preserve_xattrs = true;
    options.allow_metadata_warnings = true;
    journal.append(Event::new(
        op,
        EventKind::Begin {
            symlink: None,
            directory_metadata: None,
            hardlink: None,
            mkdir: None,
            create_file: None,
            kind: MutationKind::CopyFile,
            copy: Some(options.into()),
            observed: None,
            source: Some("file:///source".into()),
            target: "file:///target".into(),
        },
    )?)?;
    journal.append(Event::new(
        op,
        EventKind::Commit {
            items: 1,
            bytes: 42,
            warnings: Some(hics_fm_ops::MetadataWarnings {
                xattrs_unsupported: true,
                selinux_denied: false,
                capabilities_denied: false,
                owner_denied: false,
                nfs_server_denied: false,
                special_bits_cleared: false,
            }),
        },
    )?)?;
    drop(journal);
    let before = fs::read(&path)?;
    let output = cli(&path).output()?;
    assert!(output.status.success(), "warning inspection failed: {:?}", output.status);
    let report: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(report["pending"], serde_json::json!([]));
    assert_eq!(report["warnings"][0]["bytes"], 42);
    assert_eq!(report["warnings"][0]["warnings"]["xattrs_unsupported"], true);
    assert_eq!(fs::read(path)?, before);
    Ok(())
}

#[test]
fn cli_does_not_echo_rejected_credentials() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let marker = "fixture-only-marker";
    for args in [
        vec!["list", "/", "--token=fixture-only-marker"],
        vec!["stat", "/", "--password=fixture-only-marker"],
        vec!["journal", "/missing", "--token=fixture-only-marker"],
        vec!["journal", "/missing", "--ack-reviewed", "fixture-only-marker"],
        vec!["list", "file://user:fixture-only-marker@host/path"],
        vec!["stat", "file:///path?token=fixture-only-marker"],
        vec!["watch", "sftp://user:fixture-only-marker@host/"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_hics-fm-cli"))
            .current_dir(dir.path())
            .args(&args)
            .output()?;
        assert!(!output.status.success(), "invalid invocation accepted by {}", args[0]);
        for bytes in [output.stdout, output.stderr] {
            assert!(
                !String::from_utf8_lossy(&bytes).contains(marker),
                "{} exposed rejected input",
                args[0]
            );
        }
    }
    Ok(())
}

fn history(root: &std::path::Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_hics-fm"));
    cmd.env("XDG_STATE_HOME", root).args(["--journal", "--json"]);
    cmd
}

#[test]
fn export_is_read_only_even_with_incomplete_tail() -> Result<(), Box<dyn std::error::Error>> {
    use std::io::Write;
    let root = tempfile::tempdir()?;
    let path = root.path().join("hics-fm/undo.jsonl");
    let missing = history(root.path()).output()?;
    assert!(!missing.status.success(), "inspection succeeded without a journal");
    hics_fm_test_fs::assert_absent!(path);
    let op = OpId::new()?;
    fs::create_dir(root.path().join("hics-fm"))?;
    let mut writer = Journal::open(&path, Limits::default())?;
    writer.append(Event::new(
        op,
        EventKind::Begin {
            symlink: None,
            directory_metadata: None,
            hardlink: None,
            mkdir: None,
            create_file: None,
            copy: None,
            observed: None,
            kind: MutationKind::Mkdir,
            source: None,
            target: "file:///secret-name".into(),
        },
    )?)?;
    let busy = history(root.path()).output()?;
    assert!(!busy.status.success() && busy.stdout.is_empty(), "export ignored writer lock");
    drop(writer);
    let offset = fs::metadata(&path)?.len();
    fs::OpenOptions::new().append(true).open(&path)?.write_all(b"{broken")?;
    let before = fs::read(&path)?;
    let result = history(root.path()).output()?;
    assert!(result.status.success(), "failed to inspect intact prefix: {:?}", result.stderr);
    let data: serde_json::Value = serde_json::from_slice(&result.stdout)?;
    assert_eq!(data["operations"][0]["op_id"], op.to_string());
    assert_eq!(data["operations"][0]["state"], "pending");
    assert_eq!(data["torn_tail_offset"], offset);
    assert!(!data.to_string().contains("secret-name"), "summary leaked target name");
    assert_eq!(fs::read(&path)?, before);
    fs::OpenOptions::new().append(true).open(&path)?.write_all(b"\n")?;
    let invalid = history(root.path()).output()?;
    assert!(
        !invalid.status.success() && invalid.stdout.is_empty(),
        "complete malformed record accepted"
    );
    Ok(())
}

#[test]
fn desktop_rejects_bad_requests_and_missing_bus() -> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    for (flag, value, code) in [
        ("--open", "relative", 2),
        ("--select", "file://host/a", 2),
        ("--open", "/", 3),
        ("--journal", "--ack-reviewed", 2),
    ] {
        let result = Command::new(env!("CARGO_BIN_EXE_hics-fm-cli"))
            .env("DBUS_SESSION_BUS_ADDRESS", format!("unix:path={}/missing", root.path().display()))
            .args([flag, value])
            .output()?;
        assert_eq!(result.status.code(), Some(code), "unexpected outcome for {flag} {value}");
        assert!(result.stdout.is_empty(), "failure returned success payload");
    }
    Ok(())
}
