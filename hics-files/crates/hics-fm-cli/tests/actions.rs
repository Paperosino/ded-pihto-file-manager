//! Exercise real discovery and explicit per-call enablement through the installed CLI contract.
use std::{error::Error, fs, process::Command};

#[test]
fn cli_action_discovery_and_dispatch() -> Result<(), Box<dyn Error>> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("hics-fm/plugins");
    let folder = root.join("sample");
    fs::create_dir_all(&folder)?;
    let manifest = r#"
[plugin]
name="Sample path"
id="org.hics.test.paths"
api_version="1.0"
abi=1
permissions=["read:path","spawn:dirname"]
[[action]]
id="parent"
title="Parent"
mime=["text/plain"]
schemes=["file"]
program="dirname"
argv=[{selection="path"}]
"#;
    fs::write(folder.join("plugin.toml"), manifest)?;
    fs::create_dir(root.join("bad"))?;
    fs::write(root.join("bad/plugin.toml"), manifest.replace("abi=1", "abi=99"))?;
    let run = |mode: &str, args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_hics-fm-cli"))
            .env_clear()
            .env("XDG_DATA_HOME", temp.path())
            .env("HOME", temp.path())
            .args(["actions", mode, "file:///a%20b/name", "text/plain"])
            .args(args)
            .output()
    };
    let listed = run("list", &[])?;
    assert!(listed.status.success(), "listing failed: {:?}", listed.stderr);
    let list: serde_json::Value = serde_json::from_slice(&listed.stdout)?;
    assert_eq!(list["enabled"], false);
    assert!(
        list["actions"].as_array().is_some_and(|entries| entries
            .iter()
            .any(|entry| entry["plugin"] == "org.hics.test.paths" && entry["action"] == "parent")),
        "XDG action absent"
    );
    assert!(
        String::from_utf8_lossy(&listed.stderr).contains("unsupported ABI"),
        "missing ABI rejection"
    );
    let args = ["--enable-once", "org.hics.test.paths", "parent", "spawn:dirname", "read:path"];
    for invalid in [&args[1..], &args[..4]] {
        assert!(!run("run", invalid)?.status.success(), "implicit enable or missing grant");
    }
    let output = run("run", &args)?;
    assert!(output.status.success(), "explicit invocation failed: {:?}", output.stderr);
    let row: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(row["text"], "/a b\n");
    assert!(!run("run", &args[1..])?.status.success(), "grant persisted");
    Ok(())
}
