//! Relative Path interoperability; every mutation stays inside a disk TempDir.
use hics_fm_backend_local::trash::{self, TrashLocation};
use std::{error::Error, ffi::OsString, fs, os::unix::ffi::OsStringExt, path::Path};

type TestResult = Result<(), Box<dyn Error>>;

// All tests hold this lock: tempfile and trash discovery may read the environment.
static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn body(path: &str) -> String {
    format!("[Trash Info]\nPath={path}\nDeletionDate=2026-11-29T12:00:00\n")
}

#[test]
fn contextual_parser_keeps_raw_bytes_and_rejects_unsafe_paths() -> TestResult {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let fixture = tempfile::tempdir()?;
    let topdir = fixture.path();
    // Lexical resolution with an explicit verified base; this does not exercise
    // automatic mount-layout detection or a real per-mount restore.
    let parsed = trash::parse_info_with_base(&body("folder/raw%FF%20%25"), topdir)?.0;
    assert_eq!(parsed, topdir.join(OsString::from_vec(b"folder/raw\xff %".to_vec())));
    for path in ["../victim", "dir/%2E%2e/victim", "%00bad", "dir/%00", "", ".", "%GG", "%2"] {
        assert!(trash::parse_info_with_base(&body(path), topdir).is_err(), "{path:?}");
    }
    assert!(trash::parse_info(&body("folder/file")).is_err());
    assert_eq!(trash::parse_info(&body("/absolute/file"))?.0, Path::new("/absolute/file"));
    assert!(trash::parse_info_with_base(&body("file"), Path::new("relative/base")).is_err());
    // Percent escapes decode once: this is a literal filename, not traversal.
    assert_eq!(trash::parse_info_with_base(&body("%252e%252e"), topdir)?.0, topdir.join("%2e%2e"));
    Ok(())
}

#[test]
fn private_home_relative_entry_lists_rereads_and_restores() -> TestResult {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let fixture = tempfile::tempdir()?;
    let data = fixture.path().join("data");
    let root = data.join("Trash");
    for dir in [root.join("files"), root.join("info"), data.join("folder")] {
        fs::create_dir_all(dir)?;
    }
    let previous = std::env::var_os("XDG_DATA_HOME");
    struct RestoreEnv(Option<OsString>);
    impl Drop for RestoreEnv {
        fn drop(&mut self) {
            // SAFETY: ENV_LOCK excludes environment readers in every test in this binary.
            unsafe {
                match &self.0 {
                    Some(value) => std::env::set_var("XDG_DATA_HOME", value),
                    None => std::env::remove_var("XDG_DATA_HOME"),
                }
            }
        }
    }
    let _restore = RestoreEnv(previous);
    // SAFETY: every test in this binary holds ENV_LOCK, including environment readers.
    unsafe { std::env::set_var("XDG_DATA_HOME", &data) };
    let name = OsString::from_vec(b"entry\xff".to_vec());
    let mut info_name = name.clone();
    info_name.push(".trashinfo");
    fs::write(root.join("files").join(&name), b"retained bytes")?;
    fs::write(root.join("info").join(&info_name), body("folder/raw%FF%20%25"))?;
    let (entries, problems) =
        trash::list(&TrashLocation { root: root.clone(), mount_scoped: false })?;
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(entries.len(), 1);
    let entry = entries.first().ok_or("missing relative entry")?;
    let destination = data.join(OsString::from_vec(b"folder/raw\xff %".to_vec()));
    assert_eq!(entry.name, name);
    assert_eq!(entry.original, destination);
    assert_eq!(trash::original_path_of(entry)?, destination);
    assert_eq!(trash::restore_target(entry, None), destination);
    trash::restore(entry, &destination)?;
    assert_eq!(fs::read(&destination)?, b"retained bytes");
    assert!(!entry.info_path.exists());
    assert!(!entry.object_path.exists());
    Ok(())
}

#[test]
fn unknown_and_foreign_mount_layouts_do_not_guess_relative_bases() -> TestResult {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let fixture = tempfile::tempdir()?;
    let uid = trash::current_uid();
    for root in [
        fixture.path().join("unknown"),
        fixture.path().join(format!(".Trash-{uid}")),
        fixture.path().join(".Trash").join(uid.to_string()),
        fixture.path().join(format!(".Trash-{}", u64::from(uid) + 1)),
    ] {
        fs::create_dir_all(root.join("files"))?;
        fs::create_dir_all(root.join("info"))?;
        fs::write(root.join("files/object"), b"untouched")?;
        fs::write(root.join("info/object.trashinfo"), body("relative/object"))?;
        let (entries, problems) =
            trash::list(&TrashLocation { root: root.clone(), mount_scoped: true })?;
        assert!(entries.is_empty(), "{root:?}");
        assert!(problems.iter().any(|problem| problem.contains("no known base")), "{problems:?}");
        assert_eq!(fs::read(root.join("files/object"))?, b"untouched");
        assert!(root.join("info/object.trashinfo").exists());
    }
    Ok(())
}
