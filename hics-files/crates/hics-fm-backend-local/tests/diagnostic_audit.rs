//! Independent invocation of the project's negative-fixture test-diagnostics audit.
use std::{path::Path, process::Command};

#[test]
fn diagnostic_audit_negative_fixtures_pass() -> Result<(), Box<dyn std::error::Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = Command::new("python3")
        .arg("-B")
        .arg(root.join("scripts/test-check-test-suite.py"))
        .current_dir(&root)
        .output()?;
    assert!(
        output.status.success(),
        "test diagnostics audit failed: exit={:?}; stdout={}; stderr={}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}
