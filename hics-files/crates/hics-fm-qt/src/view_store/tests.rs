//! tests module for view_store.
use super::*;

#[tokio::test]
async fn shutdown_joins_a_published_generation_and_retries_only_failures() -> io::Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SAVED_TEST: tokio::sync::Mutex<u64> = tokio::sync::Mutex::const_new(0);
    let pending = AtomicU64::new(1);
    let reject = || Err(io::Error::other("unexpected duplicate publication"));
    static WRITES: AtomicU64 = AtomicU64::new(0);
    let write = || {
        WRITES.fetch_add(1, Ordering::SeqCst);
        Ok(())
    };
    let (writer, flush) = tokio::join!(
        publish_once(&SAVED_TEST, &pending, 1, write),
        publish_once(&SAVED_TEST, &pending, 1, write)
    );
    writer?;
    flush?;
    assert_eq!(
        WRITES.load(Ordering::SeqCst),
        1,
        "two waiters must share one write for generation 1"
    );
    pending.store(3, Ordering::SeqCst);
    publish_once(&SAVED_TEST, &pending, 2, reject).await?;
    let error =
        publish_once(&SAVED_TEST, &pending, 3, || Err(io::ErrorKind::PermissionDenied.into()))
            .await;
    assert_eq!(error.err().map(|e| e.kind()), Some(io::ErrorKind::PermissionDenied));
    assert_eq!(*SAVED_TEST.lock().await, 1, "failed generation 3 marked durable");
    publish_once(&SAVED_TEST, &pending, 3, || Ok(())).await?;
    assert_eq!(*SAVED_TEST.lock().await, 3, "retry did not publish generation 3");
    Ok(())
}

#[test]
fn startup_diagnostic_never_echoes_config_values_and_preserves_safe_causes()
-> Result<(), Box<dyn std::error::Error>> {
    let failure = decode_document(br#"{"global":{"zoom":"private-config-value"}}"#)
        .err()
        .ok_or("wrong typed view state must fail")?;
    let diagnostic = startup_diagnostic(&failure);
    assert!(diagnostic.contains("InvalidData"), "config diagnostic omitted InvalidData");
    assert!(!diagnostic.contains("private-config-value"), "diagnostic leaked private config value");
    assert!(diagnostic.len() < 256, "diagnostic exceeded 255 bytes: {}", diagnostic.len());
    assert!(
        startup_diagnostic(&invalid("unsupported view state version"))
            .contains("unsupported view state version"),
        "startup error lost unsupported version reason"
    );
    assert!(
        startup_diagnostic(&io::Error::from_raw_os_error(libc::EACCES))
            .contains("PermissionDenied"),
        "startup error omitted PermissionDenied"
    );
    assert!(
        startup_diagnostic(&invalid("x".repeat(VIEWS_BUDGET))).len() < 256,
        "budget warning exceeded 255 bytes"
    );
    Ok(())
}

#[test]
fn startup_folder_uri_preserves_non_unicode_and_reserved_path_bytes() {
    use std::os::unix::ffi::OsStringExt;
    let path =
        PathBuf::from(std::ffi::OsString::from_vec(b"/var/config/a \xff#%/views.json".to_vec()));
    assert_eq!(folder_uri(&path).as_deref(), Some("file:///var/config/a%20%FF%23%25"));
}

fn sample() -> Vec<(String, ViewState)> {
    vec![
        ("/home/anna/work".to_owned(), {
            let mut settings = ViewState::default();
            settings.mode = ViewMode::Details;
            settings.zoom = 48;
            settings.sort_field = 2;
            settings.secondary_sort = -2;
            settings.group_field = 2;
            settings.collapsed_groups = Vec::new();
            settings.saved_filter = Some(("*.txt".to_owned(), 1, true));
            settings.property_column = "field:year".into();
            settings.detail_columns = [true, false];
            settings.sort_descending = true;
            settings.show_hidden = true;
            settings.scroll = Some((EntryId(11), -64));
            settings.column_widths = [320, 90, 140, 60];
            settings.used = 0;
            settings
        }),
        ("/srv/data".to_owned(), ViewState::default()),
    ]
}

#[test]
fn atomic_save_does_not_follow_the_old_predictable_temporary_symlink()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("views.json");
    let victim = root.path().join("unrelated");
    fs::write(&victim, b"keep unrelated data")?;
    let predictable = path.with_extension(format!("tmp.{}", std::process::id()));
    std::os::unix::fs::symlink(&victim, &predictable)?;
    fs::write(&path, b"{}")?;
    save_at(&path, &sample(), &ViewState::default(), &[])?;
    assert_eq!(fs::read(&victim)?, b"keep unrelated data");
    let published = fs::read_to_string(&path)?;
    assert_eq!(parse(&published)?.len(), 2);
    assert_eq!(fs::read_link(&predictable)?, victim);
    Ok(())
}

#[test]
fn a_round_trip_preserves_every_field() -> io::Result<()> {
    let encoded = encode(&sample())?;
    let parsed = parse(&encoded)?;
    assert_eq!(parsed.len(), 2);
    let (path, state) = parsed.first().cloned().unwrap_or_default();
    assert_eq!(path, "/home/anna/work");
    assert_eq!(state.mode, ViewMode::Details);
    assert_eq!(state.zoom, 48);
    assert_eq!(state.sort_field, 2);
    assert_eq!(state.secondary_sort, -2);
    assert_eq!(state.group_field, 2);
    assert_eq!(state.saved_filter, Some(("*.txt".to_owned(), 1, true)));
    assert_eq!(state.detail_columns, [true, false]);
    assert_eq!(state.property_column, "field:year");
    assert!(state.sort_descending, "decoded view lost descending order");
    assert!(state.show_hidden, "decoded view lost show-hidden flag");
    assert_eq!(state.scroll, Some((EntryId(11), -64)));
    assert_eq!(state.column_widths, [320, 90, 140, 60], "widths survive the file");
    Ok(())
}

#[test]
fn a_path_with_quotes_and_newlines_round_trips() -> io::Result<()> {
    let entries = vec![("/a/\"q\"\nb".to_owned(), ViewState::default())];
    let parsed = parse(&encode(&entries)?)?;
    assert_eq!(parsed.first().map(|(path, _)| path.as_str()), Some("/a/\"q\"\nb"));
    Ok(())
}

#[test]
fn a_malformed_file_yields_no_entries_instead_of_panicking() -> io::Result<()> {
    for body in ["", "not json", "{\"views\":{", "{\"views\":{\"a\":{}"] {
        assert!(parse(body).is_err(), "malformed view document accepted");
    }
    assert!(parse("{\"views\":{}}")?.is_empty(), "empty views document produced rows");
    Ok(())
}

#[test]
fn implicit_environment_cannot_enable_view_persistence() {
    assert_eq!(views_path(), None);
    assert!(crate::operations::journal_path().is_err(), "unexpected ambient journal");
    assert_eq!(crate::preferences::config_path(), None);
}

#[test]
fn history_directory_is_private() -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path().join("hics-fm");
    fs::create_dir(&dir)?;
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755))?;
    secure_history_parent(&dir)?;
    assert_eq!(dir.metadata()?.permissions().mode() & 0o777, 0o700);
    fs::remove_dir(&dir)?;
    std::os::unix::fs::symlink(tmp.path(), &dir)?;
    assert!(secure_history_parent(&dir).is_err(), "followed a replaced history directory");
    Ok(())
}

#[test]
fn restored_tabs_keep_duplicates_and_reject_invalid_sets() {
    let a = "file:///a".to_owned();
    let b = "file:///b".to_owned();
    let tabs = (2, vec![a.clone(), b, a.clone()]);
    assert_eq!(valid_tabs(tabs.clone()), Some(tabs));
    assert_eq!(valid_tabs((2, vec![a.clone(), a.clone()])), None);
    assert_eq!(valid_tabs((0, vec![a.clone(), "relative".to_owned()])), None);
    assert_eq!(valid_tabs((0, vec![a; 129])), None);
}

#[test]
fn metadata_group_criteria_round_trip() -> io::Result<()> {
    for group in [8, 9] {
        let mut rows = sample();
        rows[0].1.group_field = group;
        rows[0].1.collapsed_groups = vec!["tag:work".into(), "mime:image/png".into()];
        assert_eq!(parse(&encode(&rows)?)?[0].1.collapsed_groups, rows[0].1.collapsed_groups);
        rows[0].1.collapsed_groups = vec!["x".into(); 257];
        assert!(
            parse(&encode(&rows)?)?[0].1.collapsed_groups.is_empty(),
            "over-budget group keys must be discarded"
        );
        assert_eq!(parse(&encode(&rows)?)?[0].1.group_field, group);
    }
    Ok(())
}

#[test]
fn legacy_tab_profile_round_trip_preserves_duplicate_slots() -> io::Result<()> {
    use serde_json::json;
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("views.json");
    let tabs = json!([1, ["file:///a", "file:///a"]]);
    let read = || read_store_at(Some(path.clone()), Default::default()).map(|store| store.session);
    fs::write(&path, json!({"version":1,"paneSession":{"tabs":tabs}}).to_string())?;
    let mut legacy = read()?;
    assert_eq!(legacy.tabs, Some((1, vec!["file:///a".into(), "file:///a".into()])));
    assert!(legacy.tab_views.is_null(), "legacy profile acquired extra settings");
    legacy.tab_views = json!([["icons", 4], ["list", 1]]);
    write_at(&path, &[], &ViewState::default(), &[], Some(&legacy))?;
    assert_eq!(read()?, legacy);
    for broken in [
        json!(false),
        json!([null]),
        json!([null, null, null]),
        json!([null, ["invalid", 0]]),
        json!([null, ["icons", 5]]),
        json!([["list", -1], null]),
        json!([["tree", 1, 2], null]),
        json!([["columns", "1"], null]),
        json!([{}, null]),
    ] {
        fs::write(
            &path,
            json!({"version":1,"paneSession":{"tabs":tabs,"tab_views":broken}}).to_string(),
        )?;
        let restored = read()?;
        assert_eq!(restored.tabs, legacy.tabs);
        assert!(restored.tab_views.is_null(), "accepted invalid settings {broken}");
    }
    Ok(())
}
