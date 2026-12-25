//! Exercise the real CLI with an unwritable destination, without filling a filesystem.
use std::{fs::OpenOptions, io, process::Command};

#[test]
fn diagnostic_requires_written_report() -> io::Result<()> {
    let output = Command::new(env!("CARGO_BIN_EXE_hics-fm-cli"))
        .arg("--diagnose")
        .stdout(OpenOptions::new().write(true).open("/dev/full")?)
        .output()?;
    assert_eq!(output.status.code(), Some(3), "unwritten report must fail");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("stdout"),
        "missing destination diagnostic"
    );
    Ok(())
}

#[test]
fn failed_json_preserves_usage_status_without_leaking_arguments() -> io::Result<()> {
    for args in [
        vec!["--op", "private-invalid-command"],
        vec!["--op", "extract", "private-invalid-command"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_hics-fm-cli"))
            .args(&args)
            .stdout(OpenOptions::new().write(true).open("/dev/full")?)
            .output()?;
        assert_eq!(output.status.code(), Some(2), "usage code changed for {args:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("stdout") && !stderr.contains("private-invalid-command"),
            "unsafe or missing diagnostic for {args:?}: {stderr}"
        );
    }
    Ok(())
}
