//! Document for view_store.
use super::*;

const VIEW_SCHEMA: u64 = 1;

const STATE_KEYS: &[&str] = &[
    "purpose",
    "mode",
    "zoom",
    "sortField",
    "sortDescending",
    "secondarySort",
    "groupField",
    "collapsedGroups",
    "propertyColumn",
    "detailColumns",
    "savedFilter",
    "showHidden",
    "widths",
    "scroll",
    "used",
    "overrides",
];

/// Missing fields are legacy defaults; present fields must have their exact type.
/// Integer ranges are the core storage types; overrides supports bits 0..=31.
pub(super) fn parse_state(text: &str) -> io::Result<ViewState> {
    Ok(state_fields(&object(text)?)?.0)
}

fn state_fields(
    object: &JsonObject,
) -> io::Result<(ViewState, Option<hics_fm_core::ViewOverrides>)> {
    let mut state = ViewState::default();
    macro_rules! field {
        ($key:literal, $target:expr) => {
            if let Some(value) = object.get($key) {
                $target = serde_json::from_str(value.get()).map_err(invalid)?;
            }
        };
    }
    field!("purpose", state.purpose);
    if state.purpose > 4 {
        return Err(invalid("invalid view purpose"));
    }
    if let Some(value) = object.get("mode") {
        let mode: String = serde_json::from_str(value.get()).map_err(invalid)?;
        state.mode = match mode.as_str() {
            "icons" => ViewMode::Icons,
            "details" => ViewMode::Details,
            "tree" => ViewMode::Tree,
            "gallery" => ViewMode::Gallery,
            "columns" => ViewMode::Columns,
            _ => return Err(invalid("invalid view mode")),
        };
    }
    field!("zoom", state.zoom);
    field!("sortField", state.sort_field);
    field!("sortDescending", state.sort_descending);
    field!("secondarySort", state.secondary_sort);
    field!("groupField", state.group_field);
    field!("collapsedGroups", state.collapsed_groups);
    if !(1..=9).contains(&state.group_field)
        || state.collapsed_groups.len() > 256
        || state.collapsed_groups.iter().any(|k| k.len() > 4096 || k.is_empty())
    {
        state.collapsed_groups.clear();
    }
    if !(0..=9).contains(&state.group_field) {
        state.group_field = 0;
    }
    if !(-4..=4).contains(&state.secondary_sort)
        || state.secondary_sort.abs() - 1 == state.sort_field
    {
        state.secondary_sort = 0;
    }
    field!("showHidden", state.show_hidden);
    field!("widths", state.column_widths);
    field!("propertyColumn", state.property_column);
    if crate::properties::column_class(&state.property_column).is_none() {
        state.property_column.clear();
    }
    field!("detailColumns", state.detail_columns);
    field!("savedFilter", state.saved_filter);
    if state.saved_filter.as_ref().is_some_and(|(text, mode, _)| {
        text.is_empty() || text.len() > 4096 || !(0..=3).contains(mode)
    }) {
        state.saved_filter = None;
    }
    field!("used", state.used);
    let mut scroll: Option<(u64, i32)> = None;
    field!("scroll", scroll);
    state.scroll = scroll.map(|(id, offset)| (EntryId(id), offset));
    Ok((state, override_bits(object)?))
}

fn override_bits(object: &JsonObject) -> io::Result<Option<hics_fm_core::ViewOverrides>> {
    object
        .get("overrides")
        .map(|raw| {
            let bits: u16 = serde_json::from_str(raw.get()).map_err(invalid)?;
            if bits > 31 {
                return Err(invalid("unsupported override bits"));
            }
            Ok(hics_fm_core::ViewOverrides::from_bits(bits))
        })
        .transpose()
}

fn checked_document(body: &[u8]) -> io::Result<(JsonObject, Option<ViewState>, Records)> {
    let document = object(std::str::from_utf8(body).map_err(invalid)?)?;
    if let Some(version) = document.get("version") {
        let version: u64 = serde_json::from_str(version.get()).map_err(invalid)?;
        if version != VIEW_SCHEMA {
            return Err(invalid("unsupported view state version"));
        }
    }
    let global = document.get("global").map(|raw| parse_state(raw.get())).transpose()?;
    let records = canonical_records(&document)?;
    Ok((document, global, records))
}

// The startup worker is joined before QML construction. Consume the checked
// map directly, without rebuilding a migrated JSON document just to read it.
pub(super) fn import_document(runtime: &mut RuntimeStore, body: &[u8]) -> io::Result<()> {
    let (document, global, records) = checked_document(body)?;
    if let Some(raw) = document.get("paneSession") {
        runtime.session = serde_json::from_str(raw.get()).map_err(invalid)?;
        runtime.session.validate();
    }
    drop(document);
    if let Some(global) = global {
        runtime.views.set_global(&global);
    }
    for (path, record) in records {
        let (state, bits) = state_fields(&record)?;
        runtime.views.import(&path, state, bits);
    }
    Ok(())
}

pub(super) fn decode_document(body: &[u8]) -> io::Result<JsonObject> {
    let (mut document, _, records) = checked_document(body)?;
    // Before the version marker, folder keys could be native absolute paths.
    // Normalize only in memory. Publication still requires a successful user save.
    if !document.contains_key("version") {
        if document.contains_key("views") {
            let views = records
                .into_iter()
                .map(|(key, fields)| Ok((key, raw_object(&fields)?)))
                .collect::<io::Result<JsonObject>>()?;
            document.insert("views".into(), raw_object(&views)?);
        }
        document.insert("version".into(), Fragment::typed(&VIEW_SCHEMA)?);
    }
    Ok(document)
}

pub(super) fn state_value(state: &ViewState, bits: Option<u16>) -> io::Result<JsonObject> {
    // Only known, bounded typed values pass through Value.
    let mut value = serde_json::json!({
        "purpose": state.purpose, "mode": mode_name(state.mode), "zoom": state.zoom,
        "sortField": state.sort_field, "secondarySort": state.secondary_sort,"groupField": state.group_field, "collapsedGroups": state.collapsed_groups, "sortDescending": state.sort_descending,
        "showHidden": state.show_hidden, "widths": state.column_widths,"propertyColumn":state.property_column,"detailColumns":state.detail_columns,"savedFilter":state.saved_filter,
        "scroll": state.scroll.map(|(id, offset)| (id.0, offset)), "used": state.used
    });
    if let Some(bits) = bits {
        value
            .as_object_mut()
            .ok_or_else(|| io::Error::other("invalid view state"))?
            .insert("overrides".into(), bits.into());
    }
    object(&value.to_string())
}

pub(super) fn merge_state(
    mut old: JsonObject,
    state: &ViewState,
    bits: Option<u16>,
) -> io::Result<JsonObject> {
    old.extend(state_value(state, bits)?);
    parse_state(&opaque::encode(&old)?)?;
    Ok(old)
}

/// Canonical known state wins. Unknown alias values merge only when their raw
/// JSON is identical or disjoint. Even whitespace differences fail closed: no
/// numeric coercion or special-object interpretation may decide equivalence.
pub(super) fn canonical_records(document: &JsonObject) -> io::Result<Records> {
    let mut result: Records = Default::default();
    if let Some(views) = document.get("views") {
        let entries = object(views.get())?;
        let mut records: Vec<_> = entries.into_iter().collect();
        records.sort_by_key(|(key, _)| key.starts_with("file://"));
        for (key, raw) in records {
            let key = canonical_folder_key(&key).ok_or_else(|| invalid("invalid folder key"))?;
            let mut value = object(raw.get())?;
            // Even a shadowed legacy alias must be valid.
            let _ = state_fields(&value)?;
            if let Some(previous) = result.get(&key) {
                for (name, extra) in previous {
                    if STATE_KEYS.contains(&name.as_str()) {
                        continue;
                    }
                    match value.get(name) {
                        Some(current) if current.get() != extra.get() => {
                            return Err(invalid("conflicting unknown fields in folder aliases"));
                        },
                        Some(_) => {},
                        None => {
                            value.insert(name.clone(), extra.clone());
                        },
                    }
                }
            }
            result.insert(key, value);
        }
    }
    Ok(result)
}

pub(super) fn merge_document(
    document: &mut JsonObject,
    entries: &[(String, ViewState)],
    global: &ViewState,
    overrides: &[(String, u16)],
) -> io::Result<()> {
    let mut old = canonical_records(document)?;
    let mut views = JsonObject::new();
    for (key, state) in entries {
        let canonical = canonical_folder_key(key).ok_or_else(|| invalid("invalid folder key"))?;
        let bits = overrides.iter().find(|(path, _)| path == key).map(|(_, bits)| *bits);
        let state = merge_state(old.remove(&canonical).unwrap_or_default(), state, bits)?;
        views.insert(key.clone(), raw_object(&state)?);
    }
    let old_global =
        document.get("global").map(|raw| object(raw.get())).transpose()?.unwrap_or_default();
    let global = merge_state(old_global, global, None)?;
    document.insert("global".into(), raw_object(&global)?);
    document.insert("views".into(), raw_object(&views)?);
    document.insert("version".into(), Fragment::typed(&VIEW_SCHEMA)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_publishes_once_and_preserves_a_modified_host_store() -> io::Result<()> {
        let slot = std::sync::OnceLock::new();
        let fresh = || RuntimeStore::with_places(Default::default());
        let mut loaded = fresh();
        loaded.missing_at_load = true;
        loaded.install(&slot)?;
        let installed = slot.get().ok_or_else(|| invalid("initial store missing"))?;
        assert!(installed.lock().map_err(invalid)?.missing_at_load, "lost missing-file state");

        let mut restored = fresh();
        import_document(&mut restored, br#"{"global":{"zoom":64}}"#)?;
        restored.install(&slot)?;
        assert_eq!(installed.lock().map_err(invalid)?.views.global().zoom, 64);
        assert!(fresh().install(&slot).is_err(), "retry discarded a modified global setting");
        assert_eq!(installed.lock().map_err(invalid)?.views.global().zoom, 64);

        let other = std::sync::OnceLock::new();
        let mut with_folder = fresh();
        import_document(&mut with_folder, br#"{"views":{"/sample":{"used":5}}}"#)?;
        with_folder.install(&other)?;
        assert!(fresh().install(&other).is_err(), "retry discarded existing folder settings");
        let kept = other.get().ok_or_else(|| invalid("folder store missing"))?;
        assert_eq!(kept.lock().map_err(invalid)?.views.len(), 1);
        Ok(())
    }

    #[test]
    fn startup_builds_each_profile_object_once() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("views.json");
        for version in ["", r#""version":1,"#] {
            let body = format!(
                r#"{{{version}
                "paneSession":{{"primary":"/home","primary_percent":45}},
                "global":{{"zoom":24}},
                "views":{{
                    "/home":{{"zoom":16,"unknown":1.00}},
                    "file:///home":{{"zoom":48,"overrides":2,"used":37}},
                    "/other":{{"zoom":24,"overrides":0}}
                }}
            }}"#
            );
            std::fs::write(&path, &body)?;
            opaque::OBJECT_READS.set(0);
            let store = read_store_at(Some(path.clone()), Default::default())?;
            // Root, global settings, folder map and three input records.
            assert_eq!(opaque::OBJECT_READS.get(), 6, "duplicate profile decode for {body}");
            assert_eq!(store.session.primary, "file:///home");
            assert_eq!(store.session.primary_percent, Some(45));
            assert_eq!(store.views.global().zoom, 24);
            let entries = store.views.snapshot();
            assert_eq!(entries.len(), 2);
            let home = entries
                .iter()
                .find(|(path, _, _)| path == "file:///home")
                .ok_or_else(|| invalid("canonical home missing"))?;
            assert_eq!((home.1.zoom, home.1.used, home.2.bits()), (48, 37, 2));
            assert_eq!(std::fs::read_to_string(&path)?, body);
        }
        Ok(())
    }

    #[test]
    fn startup_rejects_bad_shadowed_alias_before_installing_session() {
        for body in [
            br#"{"paneSession":{"primary":"/home"},"views":{"/a":{"overrides":32},"file:///a":{}}}"#.as_slice(),
            br#"{"version":1,"paneSession":{"primary":"/home"},"views":{"/a":{"x":1},"file:///a":{"x":1.0}}}"#,
        ] {
            let mut store = RuntimeStore::with_places(Default::default());
            assert!(import_document(&mut store, body).is_err(), "accepted invalid alias {body:?}");
            assert_eq!(store.session, Session::default());
            assert!(store.views.is_empty(), "invalid alias installed a folder from {body:?}");
        }
    }
}
