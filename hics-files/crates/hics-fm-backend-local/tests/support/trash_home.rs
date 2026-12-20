//! Run each home-trash scenario with an isolated, immutable process environment.
//! The parent owns cleanup, including when a child panics.
use std::{env, fs, path::PathBuf, process::Command};

pub fn isolated(test: &str) -> Result<Option<PathBuf>, Box<dyn std::error::Error>> {
    const KEY: &str = "HICS_FM_TRASH_CHILD_ROOT";
    if let Some(root) = env::var_os(KEY) {
        let root = PathBuf::from(root);
        let data = root.join("data");
        if root.parent() != Some(env::temp_dir().as_path())
            || !root
                .file_name()
                .is_some_and(|s| s.as_encoded_bytes().starts_with(b"hics-trash-child-"))
            || !root.symlink_metadata()?.is_dir()
            || env::var_os("XDG_DATA_HOME").as_deref() != Some(data.as_os_str())
            || env::var_os("HOME").as_deref() != Some(data.as_os_str())
        {
            return Err("invalid isolated trash fixture".into());
        }
        // Never reuse a pre-existing trash tree, including a symlink.
        fs::create_dir(&data)?;
        hics_fm_backend_local::trash::install_data_home(data)?;
        return Ok(Some(root));
    }
    let root = tempfile::Builder::new().prefix("hics-trash-child-").tempdir()?;
    let data = root.path().join("data");
    let child = Command::new(env::current_exe()?)
        .args(["--exact", test, "--nocapture"])
        .env(KEY, root.path())
        .env("HOME", &data)
        .env("XDG_DATA_HOME", &data)
        .output()?;
    let out = String::from_utf8_lossy(&child.stdout);
    let err = String::from_utf8_lossy(&child.stderr);
    if !child.status.success() || !out.contains("test result: ok. 1 passed;") {
        return Err(format!("isolated {test}: {}\n{out}\n{err}", child.status).into());
    }
    hics_fm_core::test_support::record_child_skips(&err);
    Ok(None)
}
