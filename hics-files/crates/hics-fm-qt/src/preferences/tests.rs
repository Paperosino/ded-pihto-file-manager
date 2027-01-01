//! tests module for preferences.
use super::*;
type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn cancelled_preferences_and_presets_keep_committed_policy() -> TestResult {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("config.toml");
    let original = b"version=1\n";
    fs::write(&path, original)?;
    let preset = || Some(("P".into(), Some(r#"{"pattern":"y"}"#.into())));
    for editing_preset in [false, true] {
        let staged = || {
            fs::read_dir(temp.path()).is_ok_and(|entries| {
                entries.flatten().any(|entry| {
                    entry.file_name().as_encoded_bytes().starts_with(b".hics-pending-")
                        && fs::read(entry.path()).is_ok_and(|bytes| bytes.len() > original.len())
                })
            })
        };
        let result = if editing_preset {
            rename_presets_until(&path, preset(), &staged).map(|_| ())
        } else {
            save_setting_until(&path, Change::SingleClick(true), &staged).map(|_| ())
        };
        assert!(
            matches!(result, Err(error) if error.code == "cancelled"),
            "staged publication ignored cancellation, preset={editing_preset}"
        );
        assert_eq!(fs::read(&path)?, original, "published despite stop, preset={editing_preset}");
        assert_eq!(fs::read_dir(temp.path())?.count(), 1, "leaked stage, preset={editing_preset}");
        for stop in 1..=5 {
            let count = std::cell::Cell::new(0);
            let cancelled = || {
                count.set(count.get() + 1);
                count.get() == stop
            };
            let result = if editing_preset {
                rename_presets_until(&path, preset(), &cancelled).map(|_| ())
            } else {
                save_setting_until(&path, Change::SingleClick(true), &cancelled).map(|_| ())
            };
            assert!(
                matches!(result, Err(error) if error.code == "cancelled"),
                "write continued at checkpoint {stop}, preset={editing_preset}"
            );
            assert_eq!(fs::read(&path)?, original);
        }
    }
    save_setting(&path, Change::SingleClick(true)).map_err(|e| e.details)?;
    rename_presets_at(&path, preset()).map_err(|e| e.details)?;
    assert!(load(&path).map_err(|e| e.details)?, "retry lost the committed setting");
    Ok(())
}

#[test]
fn thumbnail_budget_validates_both_config_spellings() -> TestResult {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("prefs.toml");
    for key in ["thumbs.cache_limit_mib", r#""org.hics.files.thumbs.cache_limit_mib""#] {
        for n in [32, 64, 768, 8192, 9000] {
            let body = format!("version=1\n{key}={n}\n");
            let valid = (64..=8192).contains(&n);
            assert_eq!(decode(body.as_bytes()).is_ok(), valid, "config {body}");
            std::fs::write(&path, body)?;
            assert_eq!(
                thumbnail_budget(Some(&path)),
                if valid { n << 20 } else { 512 << 20 },
                "budget {key} {n}"
            );
        }
    }
    Ok(())
}
#[test]
fn folder_zoom_preserves_fields_and_respects_inheritance_and_capacity() {
    use hics_fm_core::{FolderKey, ViewState, ViewStore};
    let mut store = ViewStore::new(2);
    let a = FolderKey { path: "file:///a", important: false };
    let b = FolderKey { path: "file:///b", important: false };
    let child = FolderKey { path: "file:///a/%FF", important: false };
    store.remember(&a, &{
        let mut settings = ViewState::default();
        settings.column_widths = [300, 0, 0, 0];
        settings.sort_descending = true;
        settings
    });
    assert!(remember_zoom(&mut store, &a, 48), "zoom 48 not recorded for first folder");
    assert!(!remember_zoom(&mut store, &a, 48), "identical zoom caused redundant write");
    let restored = store.resolve(&a);
    assert_eq!(restored.column_widths[0], 300);
    assert!(restored.sort_descending, "zoom change discarded descending order");
    assert_eq!(store.resolve(&child).zoom, 48);
    assert_eq!(store.resolve(&b).zoom, 0);
    assert!(remember_zoom(&mut store, &child, 32), "child override 32 not recorded");
    assert_eq!(store.resolve(&a).zoom, 48);
    assert_eq!(store.resolve(&child).zoom, 32);
    assert!(remember_zoom(&mut store, &b, 16), "second folder zoom 16 not recorded");
    assert_eq!(store.len(), 2);
    assert_eq!(store.resolve(&child).zoom, 32);
}

#[test]
fn invalid_config_repair_preserves_unknown_keys() -> TestResult {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("config.toml");
    let original = "version=1\n[future]\noption='untouched'\n[view]\nsize_units='invalid'\nfuture_nested=7\n[kbd.bindings]\n\"future.action\"=[\"Ctrl+Shift+F\"]\n[ops.copy]\nfuture_copy=1\n[search.index]\nfuture_index=2\n[[ops.rename_presets]]\nfuture_meta=1\n";
    std::fs::write(&path, original)?;
    save(&path, true).map_err(|error| format!("{error:?}"))?;
    let text = std::fs::read_to_string(&path)?;
    let document = text.parse::<DocumentMut>()?;
    assert_eq!(
        document.get("future").and_then(|v| v.get("option")).and_then(|v| v.as_str()),
        Some("untouched"),
        "repair must preserve unknown top-level keys: {text}"
    );
    assert_eq!(
        document["view"]["future_nested"].as_integer(),
        Some(7),
        "repair must preserve unknown keys inside known tables: {text}"
    );
    assert_eq!(
        document["kbd"]["bindings"]["future.action"][0].as_str(),
        Some("Ctrl+Shift+F"),
        "repair must preserve unknown action bindings: {text}"
    );
    assert_eq!(
        document["ops"]["copy"]["future_copy"].as_integer(),
        Some(1),
        "repair must preserve unknown keys under ops.copy: {text}"
    );
    assert_eq!(
        document["search"]["index"]["future_index"].as_integer(),
        Some(2),
        "repair must preserve unknown keys under search.index: {text}"
    );
    assert!(
        text.contains("future_meta"),
        "repair must preserve unknown keys inside rename presets: {text}"
    );
    assert_eq!(
        document.get("view").and_then(|v| v.get("single_click_open")).and_then(|v| v.as_bool()),
        Some(true),
        "explicit change must be applied: {text}"
    );
    Ok(())
}

#[test]
fn preset_stop_after_staging_preserves_original_and_allows_retry() -> TestResult {
    use std::os::unix::fs::MetadataExt;
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("config.toml");
    let original = br#"version = 1
[ops]
rename_presets = [{ name = "P", spec = { pattern = "old" }, future_meta = 7 }]
"#;
    for spec in [Some(r#"{"pattern":"fresh"}"#), None] {
        fs::write(&path, original)?;
        let inode = path.metadata()?.ino();
        let change = || Some(("P".into(), spec.map(String::from)));
        let staged = || {
            fs::read_dir(temp.path()).is_ok_and(|mut dir| {
                dir.any(|entry| {
                    entry.is_ok_and(|e| {
                        e.file_name().as_encoded_bytes().starts_with(b".hics-pending-")
                            && e.metadata().is_ok_and(|meta| meta.len() > 0)
                    })
                })
            })
        };
        let result = rename_presets_until(&path, change(), &staged);
        assert!(
            matches!(&result, Err(error) if error.code == "cancelled"),
            "preset {spec:?} passed staging without stopping: {result:?}"
        );
        assert_eq!(fs::read(&path)?, original);
        assert_eq!(path.metadata()?.ino(), inode);
        assert_eq!(fs::read_dir(temp.path())?.count(), 1, "staging name leaked for {spec:?}");
        rename_presets_at(&path, change()).map_err(|error| error.details)?;
        let doc = fs::read_to_string(&path)?.parse::<DocumentMut>()?;
        let presets = doc["ops"]["rename_presets"].as_array().ok_or("missing presets")?;
        assert_eq!(presets.len(), usize::from(spec.is_some()));
        if spec.is_some() {
            assert_eq!(doc["ops"]["rename_presets"][0]["spec"]["pattern"].as_str(), Some("fresh"));
            assert_eq!(doc["ops"]["rename_presets"][0]["future_meta"].as_integer(), Some(7));
        }
    }
    Ok(())
}

#[test]
fn rename_preset_update_preserves_unknown_fields() -> TestResult {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("config.toml");
    std::fs::write(
        &path,
        "version=1\n[ops]\nrename_presets = [{ name = \"P\", spec = { pattern = \"x\" }, future_meta = 1 }]\n",
    )?;
    rename_presets_at(&path, Some(("P".into(), Some(r#"{"pattern":"y"}"#.into()))))
        .map_err(|error| format!("{error:?}"))?;
    let text = std::fs::read_to_string(&path)?;
    let document = text.parse::<DocumentMut>()?;
    assert_eq!(
        document["ops"]["rename_presets"][0]["future_meta"].as_integer(),
        Some(1),
        "updated preset must preserve unknown fields: {text}"
    );
    assert_eq!(
        document["ops"]["rename_presets"][0]["spec"]["pattern"].as_str(),
        Some("y"),
        "updated preset must carry the new spec: {text}"
    );
    Ok(())
}

#[test]
fn rename_selection_defaults_and_shared_writes_preserve_other_policy() -> TestResult {
    let root = tempfile::tempdir()?;
    let path = root.path().join("config.toml");
    assert!(
        PreferencesModelRust::default().rename_select_basename_only,
        "basename selection default disabled"
    );
    assert_eq!(
        load_policies(&path).map_err(|failure| failure.details)?,
        (false, false, true, 1200, None, 100, false, false, 0, 0, 700, DesktopPolicy::default())
    );
    fs::write(
        &path,
        "version = 1\n[view]\nsingle_click_open = true\n[interaction]\nrename_select_basename_only = true # selection\nfuture_option = 42\n",
    )?;
    assert_eq!(
        save_setting(&path, Change::RenameSelection(false)).map_err(|failure| failure.details)?,
        (true, false, false, 1200, None, 100, false, false, 0, 0, 700, DesktopPolicy::default())
    );
    assert_eq!(
        load_policies(&path).map_err(|failure| failure.details)?,
        (true, false, false, 1200, None, 100, false, false, 0, 0, 700, DesktopPolicy::default())
    );
    save(&path, false).map_err(|failure| failure.details)?;
    assert_eq!(
        load_policies(&path).map_err(|failure| failure.details)?,
        (false, false, false, 1200, None, 100, false, false, 0, 0, 700, DesktopPolicy::default())
    );
    let text = fs::read_to_string(&path)?;
    assert!(text.contains("# selection"), "rename policy write lost selection comment");
    assert!(text.contains("future_option = 42"), "rename policy write removed future_option");
    for invalid in [
        "version = 1\ninteraction = false\n",
        "version = 1\n[interaction]\nrename_select_basename_only = 'false'\n",
    ] {
        assert!(decode(invalid.as_bytes()).is_err(), "invalid preference accepted: {invalid:?}");
    }
    Ok(())
}

#[test]
fn size_policy_roundtrips_and_survives_other_edits() -> TestResult {
    let root = tempfile::tempdir()?;
    let path = root.path().join("config.toml");
    fs::write(&path, "version=1\n[view]\nsize_units='si' # unit\nkeep=7\n")?;
    for unit in [SizeUnits::Bytes, SizeUnits::Iec, SizeUnits::Si] {
        save_setting(&path, Change::SizeUnits(unit)).map_err(|e| e.details)?;
        save(&path, true).map_err(|e| e.details)?;
        assert_eq!(
            load_policies(&path).map_err(|e| e.details)?,
            (
                true,
                false,
                true,
                1200,
                Some(unit),
                100,
                false,
                false,
                0,
                0,
                700,
                DesktopPolicy::default()
            )
        );
        let text = fs::read_to_string(&path)?;
        assert!(
            text.contains("# unit") && text.contains("keep=7"),
            "unit {unit:?} lost adjacent settings: {text}"
        );
    }
    for bad in ["12", "'unknown'", "false"] {
        let config = format!("version=1\n[view]\nsize_units={bad}");
        assert!(decode(config.as_bytes()).is_err(), "accepted invalid view.size_units={bad}");
    }
    Ok(())
}

#[test]
fn unknown_keys_survive_roundtrip() -> TestResult {
    let root = tempfile::tempdir()?;
    let path = root.path().join("config.toml");
    fs::write(
        &path,
        "# keep this comment\nversion = 1\n[view]\nzoom = 48\nsingle_click_open = false # click policy\n[future]\noption = 'untouched'\n",
    )?;
    save(&path, true).map_err(|failure| failure.details)?;
    assert!(load(&path).map_err(|failure| failure.details)?, "enabled click policy did not reload");
    let text = fs::read_to_string(&path)?;
    assert!(text.contains("# keep this comment"), "saving policy removed unrelated comment");
    assert!(text.contains("# click policy"), "saving policy lost click comment");
    let document = text.parse::<DocumentMut>()?;
    assert_eq!(document["view"]["zoom"].as_integer(), Some(48));
    assert_eq!(
        document.get("future").and_then(|v| v.get("option")).and_then(|v| v.as_str()),
        Some("untouched")
    );
    save(&path, false).map_err(|failure| failure.details)?;
    assert!(
        !load(&path).map_err(|failure| failure.details)?,
        "disabled click policy reloaded as enabled"
    );
    Ok(())
}

#[test]
fn explicit_repair_keeps_exact_bad_bytes_and_existing_backup() -> TestResult {
    for invalid in [
        b"version = 9\n".as_slice(),
        b"invalid\xff",
        b"version = 1\n[view]\nsingle_click_open = 1\n",
    ] {
        let root = tempfile::tempdir()?;
        let path = root.path().join("config.toml");
        fs::write(&path, invalid)?;
        fs::write(root.path().join("config.toml.bak"), b"older backup")?;
        assert!(load(&path).is_err(), "damaged config accepted before repair");
        assert_eq!(fs::read(&path)?, invalid, "reading must not mutate the config");
        if invalid.starts_with(b"version = 9") {
            assert_eq!(fs::read(root.path().join("config.toml.bak.1"))?, invalid);
            assert!(load(&path).is_err(), "damaged config unexpectedly readable during backup");
            hics_fm_test_fs::assert_absent!(root.path().join("config.toml.bak.2"));
        }
        save(&path, true).map_err(|failure| failure.details)?;
        assert_eq!(fs::read(root.path().join("config.toml.bak"))?, b"older backup");
        assert_eq!(fs::read(root.path().join("config.toml.bak.1"))?, invalid);
        assert!(
            load(&path).map_err(|failure| failure.details)?,
            "repaired config did not restore enabled policy"
        );
    }
    Ok(())
}

#[test]
fn non_regular_configs_are_refused_without_waiting_for_a_fifo_writer() -> TestResult {
    use std::{
        ffi::CString,
        os::unix::{ffi::OsStrExt, fs::symlink},
    };
    let root = tempfile::tempdir()?;
    let fifo = root.path().join("fifo.toml");
    let name = CString::new(fifo.as_os_str().as_bytes())?;
    rustix::fs::mkfifoat(
        rustix::fs::CWD,
        name.as_c_str(),
        rustix::fs::Mode::from_bits_retain(0o600),
    )
    .map_err(io::Error::from)?;
    let failure = load(&fifo).err().ok_or("FIFO config was accepted")?;
    assert_eq!(failure.code, "read");
    let failure = load(root.path()).err().ok_or("directory config was accepted")?;
    assert_eq!(failure.code, "read");
    let regular = root.path().join("regular.toml");
    fs::write(&regular, "version = 1\n[view]\nsingle_click_open = true\n")?;
    let link = root.path().join("linked.toml");
    symlink(&regular, &link)?;
    assert!(
        load(&link).map_err(|failure| failure.details)?,
        "valid policy inaccessible via {link:?}"
    );
    Ok(())
}

#[test]
fn display_policy_roundtrip_and_validation() -> TestResult {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("settings.toml");
    for mode in [1, 2, 0] {
        save_setting(&path, Change::ThemeMode(mode)).map_err(|e| e.details)?;
        save_setting(&path, Change::Density(1)).map_err(|e| e.details)?;
        let settings = load_policies(&path).map_err(|e| e.details)?;
        assert_eq!(settings.8, 1, "compact rows lost after saving mode {mode}");
        assert_eq!(settings.9, mode, "theme lost after writing compact rows");
    }
    for bad in ["theme_mode=-1", "theme_mode=3", "theme_mode=true", "compact_rows=1"] {
        std::fs::write(&path, format!("version=1\n[a11y]\n{bad}\n"))?;
        assert!(load_policies(&path).is_err(), "accepted invalid setting {bad}");
    }
    Ok(())
}

#[test]
fn drag_open_interval() -> TestResult {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("settings.toml");
    assert_eq!(load_policies(&path).map_err(|e| e.details)?.10, 700, "default delay");
    for ms in [599, 600, 700, 900, 901] {
        std::fs::write(&path, format!("version=1\n[interaction]\ndrag_open_folder_ms={ms}\n"))?;
        let result = load_policies(&path);
        if (600..=900).contains(&ms) {
            assert_eq!(result.map_err(|e| e.details)?.10, ms, "configured delay");
        } else {
            assert!(result.is_err(), "accepted {ms} ms");
        }
    }
    Ok(())
}
#[test]
fn telemetry_requires_a_boolean_and_survives_restart_and_revocation() -> TestResult {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("config.toml");
    assert_eq!(load_policies(&path).map_err(|e| e.details)?.11.telemetry, None);
    for bad in ["telemetry=true", "telemetry.enabled=1", "telemetry.enabled='true'"] {
        fs::write(&path, format!("version=1\n{bad}"))?;
        assert!(load_policies(&path).is_err(), "accepted {bad}");
    }
    fs::write(&path, "version=1\n[telemetry]\nenabled=true\nother=42\n")?;
    assert_eq!(load_policies(&path).map_err(|e| e.details)?.11.telemetry, None);
    for answer in [false, true, false] {
        save_setting(&path, Change::Telemetry(answer)).map_err(|e| e.details)?;
        save_setting(&path, Change::HoverPreview(true)).map_err(|e| e.details)?;
        assert_eq!(load_policies(&path).map_err(|e| e.details)?.11.telemetry, Some(answer));
        assert!(fs::read_to_string(&path)?.contains("other=42"), "lost unrelated option");
    }
    Ok(())
}

#[test]
fn auto_mount_is_opt_in_and_survives_restart() -> TestResult {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("config.toml");
    let read = || load_policies(&path).map(|p| p.11.auto_mount).map_err(|e| e.details);
    assert!(!read()?, "system must manage mounting by default");
    for bad in
        ["storage=true", "storage.auto_mount_removable=1", "storage.auto_mount_removable='true'"]
    {
        fs::write(&path, format!("version=1\n{bad}"))?;
        assert!(read().is_err(), "accepted {bad}");
    }
    fs::write(&path, "version=1\n[storage]\nother=42\n")?;
    for enabled in [true, false] {
        save_setting(&path, Change::AutoMount(enabled)).map_err(|e| e.details)?;
        save_setting(&path, Change::SingleClick(true)).map_err(|e| e.details)?;
        assert_eq!(read()?, enabled, "lost policy across reload");
        assert!(fs::read_to_string(&path)?.contains("other=42"), "lost unrelated option");
    }
    Ok(())
}

#[test]
fn hover_default_and_persistence() -> TestResult {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("settings.toml");
    assert!(!load_policies(&path).map_err(|e| e.details)?.1, "hover must default off");
    save_setting(&path, Change::HoverPreview(true)).map_err(|e| e.details)?;
    assert!(load_policies(&path).map_err(|e| e.details)?.1, "saved hover policy lost");
    save_setting(&path, Change::HoverPreview(false)).map_err(|e| e.details)?;
    assert!(!load_policies(&path).map_err(|e| e.details)?.1, "hover must turn off");
    Ok(())
}

#[test]
fn setting_growth_cannot_publish_a_config_that_exceeds_the_read_limit() -> TestResult {
    let root = tempfile::tempdir()?;
    let path = root.path().join("config.toml");
    let prefix = "version = 1\n[view]\nsingle_click_open = true\n#";
    let original = format!("{prefix}{}\n", "x".repeat(1024 * 1024 - prefix.len() - 1));
    assert_eq!(original.len() as u64, MAX_CONFIG_BYTES);
    fs::write(&path, &original)?;
    assert!(
        load(&path).map_err(|failure| failure.details)?,
        "initial enabled policy missing near size cap"
    );
    save(&path, true).map_err(|failure| failure.details)?;
    assert_eq!(fs::read(&path)?, original.as_bytes());
    let failure = save(&path, false).err().ok_or("oversized update was accepted")?;
    assert_eq!(failure.code, "write");
    assert_eq!(
        fs::read(&path)?,
        original.as_bytes(),
        "rejected growth must leave the exact original bytes intact"
    );
    assert!(
        load(&path).map_err(|failure| failure.details)?,
        "rejected growth changed saved policy"
    );
    Ok(())
}

#[test]
fn failed_io_does_not_report_a_saved_policy_or_replace_original_bytes() -> TestResult {
    let root = tempfile::tempdir()?;
    let path = root.path().join("config.toml");
    assert!(!load(&path).map_err(|failure| failure.details)?, "failed write enabled preference");
    fs::create_dir(&path)?;
    assert!(
        write_atomic(&path, b"version = 1\n").is_err(),
        "atomic write unexpectedly succeeded on invalid target"
    );
    assert_eq!(
        fs::read_dir(root.path())?.count(),
        1,
        "failed rename cleans only its own temporary file"
    );
    assert!(save(&path, true).is_err(), "saving over directory returned success");
    assert!(path.is_dir(), "save replaced directory {path:?}");
    fs::remove_dir(&path)?;
    let too_large = vec![b'#'; 1024 * 1024 + 1];
    fs::write(&path, &too_large)?;
    assert!(save(&path, true).is_err(), "unwritable config reported success");
    assert_eq!(fs::read(&path)?, too_large);
    Ok(())
}

#[test]
fn quick_view_pixel_limit_cannot_raise_decoder_ceiling() -> TestResult {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("config.toml");
    for key in ["thumbs.preview_max_pixels", r#""org.hics.files.thumbs.preview_max_pixels""#] {
        for value in [-1_i64, 0, 1, 10_000_000, 128_000_000, 128_000_001] {
            std::fs::write(&path, format!("version=1\n{key}={value}\n"))?;
            let expected = if (1..=128_000_000).contains(&value) { value } else { 128_000_000 };
            assert_eq!(preview_max_pixels(Some(&path)), u64::try_from(expected)?);
        }
    }
    Ok(())
}

#[test]
fn exec_double_click_config_wins_over_the_session_answer() -> TestResult {
    for (configured, remembered, expected) in [
        (Some("launch"), 0, "launch"),
        (Some("open"), 2, "open"),
        (Some("ask"), 1, "ask"),
        (None, 0, "ask"),
        (None, 1, "open"),
        (None, 2, "launch"),
        (Some("invalid"), 1, "open"),
        (Some("invalid"), 0, "ask"),
    ] {
        assert_eq!(
            exec_double_click_for_test(configured, remembered),
            expected,
            "mode for config {configured:?} remembered {remembered}"
        );
    }
    Ok(())
}

#[test]
fn remembering_a_double_click_answer_changes_the_default_answer_only() -> TestResult {
    remember_exec_double_click("open");
    assert_eq!(exec_double_click_for_remembered_test(), "open", "open was not remembered");
    remember_exec_double_click("launch");
    assert_eq!(
        exec_double_click_for_remembered_test(),
        "launch",
        "launch did not replace the session answer"
    );
    remember_exec_double_click("invalid");
    assert_eq!(
        exec_double_click_for_remembered_test(),
        "ask",
        "invalid session answer must fall back to asking"
    );
    Ok(())
}

fn exec_double_click_for_test(configured: Option<&str>, remembered: u8) -> &'static str {
    super::resolve_exec_double_click(configured, remembered)
}

fn exec_double_click_for_remembered_test() -> &'static str {
    // Isolate from any real user configuration while keeping the session atom.
    super::resolve_exec_double_click(None, super::remembered_exec_mode())
}

#[test]
fn copy_settings_require_explicit_normal_and_repair_invalid_policy() -> TestResult {
    let absent = copy_settings_from(b"version=1\n");
    assert!(absent.reflink && !absent.normal_batch, "missing policy weakened durability");
    for (mode, normal) in [("strict", false), ("normal", true)] {
        let config = format!("version=1\n[ops.copy]\nbatch_durability='{mode}'\nreflink=false\n");
        let settings = copy_settings_from(config.as_bytes());
        assert_eq!(settings.normal_batch, normal, "unexpected policy for {mode}");
        assert!(!settings.reflink, "independent copy lost for {mode}");
    }
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("config.toml");
    let invalid = b"version=1\n[ops.copy]\nbatch_durability=true\nreflink='unknown'\nfuture=42\n";
    let safe = copy_settings_from(invalid);
    assert!(!safe.reflink && !safe.normal_batch, "invalid config enabled copy optimization");
    std::fs::write(&path, invalid)?;
    save(&path, true).map_err(|error| format!("{error:?}"))?;
    let repaired = std::fs::read(&path)?;
    let document = decode(&repaired).map_err(|error| format!("{error:?}"))?;
    assert_eq!(document["ops"]["copy"]["future"].as_integer(), Some(42), "lost future key");
    let policy = copy_settings_from(&repaired);
    assert!(!policy.reflink && !policy.normal_batch, "repair enabled copy optimization");
    assert_eq!(
        std::fs::read(temp.path().join("config.toml.bak"))?,
        invalid,
        "lost original config"
    );
    Ok(())
}

#[test]
fn checked_table_paths_keep_unknown_inline_keys_and_refuse_scalar() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("config.toml");
    std::fs::write(&path, "version=1\nview={future=42, single_click_open=false}\n")?;
    save_setting(&path, Change::SingleClick(true)).map_err(|e| e.details)?;
    let document = decode(&std::fs::read(&path)?).map_err(|e| e.details)?;
    let section = document.get("view").ok_or("lost view")?;
    assert_eq!(section.get("future").and_then(|v| v.as_integer()), Some(42), "unknown key");
    assert_eq!(
        section.get("single_click_open").and_then(|v| v.as_bool()),
        Some(true),
        "live field"
    );
    let mut invalid = "version=1\nview=7\n".parse::<DocumentMut>()?;
    let before = invalid.to_string();
    assert!(settings_table(&mut invalid, &["view"]).is_err(), "scalar is not a section");
    assert_eq!(invalid.to_string(), before, "rejected path mutated document");
    Ok(())
}

#[test]
fn l2_codec_defaults_to_webp_and_selects_both_spellings() -> Result<(), Box<dyn std::error::Error>>
{
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("config.toml");
    assert_eq!(thumbnail_l2_codec(Some(&path)), "webp", "missing config must use webp");
    assert_eq!(thumbnail_l2_codec(None), "webp", "absent path must use webp");
    for (body, expected) in [
        ("version=1\n[thumbs]\nl2_codec=\"avif\"\n", "avif"),
        ("version=1\n\"org.hics.files.thumbs.l2_codec\"=\"avif\"\n", "avif"),
        ("version=1\n[thumbs]\nl2_codec=\"webp\"\n", "webp"),
    ] {
        std::fs::write(&path, body)?;
        assert_eq!(
            thumbnail_l2_codec(Some(&path)),
            expected,
            "codec selection for config {body:?}"
        );
        assert!(decode(body.as_bytes()).is_ok(), "valid L2 codec config rejected: {body:?}");
    }
    Ok(())
}

#[test]
fn l2_codec_rejects_invalid_values_and_duplicate_spellings()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("config.toml");
    for body in [
        "version=1\n[thumbs]\nl2_codec=\"png\"\n",
        "version=1\n[thumbs]\nl2_codec=1\n",
        "version=1\n\"org.hics.files.thumbs.l2_codec\"=\"avif\"\n[thumbs]\nl2_codec=\"webp\"\n",
    ] {
        assert!(decode(body.as_bytes()).is_err(), "invalid L2 codec config accepted: {body:?}");
        std::fs::write(&path, body)?;
        assert_eq!(
            thumbnail_l2_codec(Some(&path)),
            "webp",
            "invalid L2 codec must fall back to the default for {body:?}"
        );
    }
    assert!(decode(b"version=1\n[thumbs]\nl2_codec=\"webp\"\n").is_ok(), "webp refused");
    assert!(decode(b"version=1\n[thumbs]\nl2_codec=\"avif\"\n").is_ok(), "avif refused");
    Ok(())
}

#[test]
fn preset_restore_preserves_fields_and_rejects_reuse() -> TestResult {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("config.toml");
    let original = "version=1\n[ops]\nrename_presets=[{name='P',future=7,spec={pattern='x'}},{name='Q',spec={pattern='y'}}]\n";
    fs::write(&path, original)?;
    let snapshot = rename_presets_at(&path, None).map_err(|e| e.details)?;
    let remove = || Some(PresetEdit::Write("P".into(), None));
    let removed =
        edit_presets(&path, remove(), Some(&snapshot), &|| false).map_err(|e| e.details)?;
    let (index, entry) = removed.deleted.ok_or("no undo data")?;
    let restore = || Some(PresetEdit::Restore(index, entry.clone()));
    let restored =
        edit_presets(&path, restore(), Some(&removed.json), &|| false).map_err(|e| e.details)?;
    assert_eq!(restored.json, snapshot, "restore settings and order");
    let doc = fs::read_to_string(&path)?.parse::<DocumentMut>()?;
    assert_eq!(doc["ops"]["rename_presets"][0]["future"].as_integer(), Some(7), "future metadata");
    let concurrent = original.replace("pattern='x'", "pattern='new'");
    fs::write(&path, &concurrent)?;
    for (edit, expected) in [
        (restore(), &removed.json),
        (remove(), &snapshot),
        (Some(PresetEdit::Write("P".into(), Some("{}".into()))), &snapshot),
    ] {
        assert!(
            matches!(edit_presets(&path,edit,Some(expected),&||false),Err(e) if e.code=="preset_changed"),
            "reject stale edit"
        );
        assert_eq!(fs::read_to_string(&path)?, concurrent, "do not overwrite new preset");
    }
    Ok(())
}

#[test]
fn list_thumbnail_size_roundtrips_with_density() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("config.toml");
    fs::write(&path, "version=1\n[view]\nselection_boxes=true\n")?;
    for size in [32, 48, 64, 0] {
        save_setting(&path, Change::ListThumbnailSize(size)).map_err(|e| e.details)?;
        save_setting(&path, Change::Density(1)).map_err(|e| e.details)?;
        let policy = load_policies(&path).map_err(|e| e.details)?;
        assert_eq!(policy.11.list_thumbnail_size, size);
        assert!(policy.11.selection_boxes);
        assert_eq!(policy.8, 1);
    }
    for value in ["true", "-1", "63", "128"] {
        fs::write(&path, format!("version=1\n[view]\nlist_thumbnail_size={value}\n"))?;
        assert!(load_policies(&path).is_err());
    }
    Ok(())
}

#[test]
fn row_rule_choices_survive_reload_and_reject_unknown_bits() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("config.toml");
    fs::write(&path, "version=1\n[view]\nselection_boxes=true\n")?;
    for mask in [1, 4, 16, 31, 0] {
        save_setting(&path, Change::RowRules(mask)).map_err(|e| e.details)?;
        let policy = load_policies(&path).map_err(|e| e.details)?;
        assert_eq!(policy.11.row_rules, mask);
        assert!(policy.11.selection_boxes);
    }
    for value in ["true", "-1", "32", "1.5"] {
        fs::write(&path, format!("version=1\n[view]\nrow_rules={value}\n"))?;
        assert!(load_policies(&path).is_err());
    }
    Ok(())
}

#[test]
fn icon_caption_roundtrip_and_bounds() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("config.toml");
    fs::write(&path, "version=1\n[view]\nselection_boxes=true\n")?;
    assert_eq!(load_policies(&path).map_err(|e| e.details)?.11.icon_caption, 5);
    for choice in [1, 2, 3, 4, 5, 0] {
        save_setting(&path, Change::IconCaption(choice)).map_err(|e| e.details)?;
        let policy = load_policies(&path).map_err(|e| e.details)?;
        assert_eq!(policy.11.icon_caption, choice);
        assert!(policy.11.selection_boxes);
    }
    for value in ["true", "-1", "6", "1.5"] {
        fs::write(&path, format!("version=1\n[view]\nicon_caption={value}\n"))?;
        assert!(load_policies(&path).is_err());
    }
    Ok(())
}

#[test]
fn qt_appearance_roundtrip_and_bounds() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("config.toml");
    fs::write(&path, "version=1\n[view]\nselection_boxes=true\n")?;
    for choice in [true, false] {
        save_setting(&path, Change::QtAppearance(choice)).map_err(|e| e.details)?;
        let policy = load_policies(&path).map_err(|e| e.details)?;
        assert_eq!(policy.11.qt_appearance, choice);
        assert!(policy.11.selection_boxes);
    }
    for value in ["0", "-1", "6", "1.5"] {
        fs::write(&path, format!("version=1\n[view]\nqt_appearance={value}\n"))?;
        assert!(load_policies(&path).is_err());
    }
    Ok(())
}

#[test]
fn density_precedence_legacy_and_reset() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("config.toml");
    for (fields, expected) in [
        ("compact_rows=true", 1),
        ("compact_rows=false", 0),
        ("compact_rows=true\ndensity=0", 0),
        ("compact_rows=false\ndensity=2", 2),
    ] {
        fs::write(&path, format!("version=1\n[a11y]\n{fields}\n"))?;
        let read = || load_policies(&path).map(|p| p.8).map_err(|e| e.details);
        assert_eq!(read()?, expected, "migrate {fields}");
        for mode in [2, 1, 0] {
            save_setting(&path, Change::Density(mode)).map_err(|e| e.details)?;
            assert_eq!(read()?, mode, "persist density {mode}");
            assert!(!fs::read_to_string(&path)?.contains("compact_rows"), "obsolete flag");
        }
    }
    for bad in ["-1", "3", "true", "'touch'"] {
        fs::write(&path, format!("version=1\n[a11y]\ndensity={bad}\n"))?;
        assert!(load_policies(&path).is_err(), "accepted invalid density {bad}");
    }
    Ok(())
}
