#[test]
fn display_policy_roundtrip_and_validation() -> TestResult {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("settings.toml");
    for mode in [1, 2, 0] {
        save_setting(&path, Change::ThemeMode(mode)).map_err(|e| e.details)?;
        save_setting(&path, Change::CompactRows(true)).map_err(|e| e.details)?;
        let settings = load_policies(&path).map_err(|e| e.details)?;
        assert!(settings.8, "compact rows lost after saving mode {mode}");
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
