//! Document for view_store.
use super::*;

const VIEW_SCHEMA: u64 = 1;

const STATE_KEYS: &[&str] = &[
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
    let object = object(text)?;
    let mut state = ViewState::default();
    macro_rules! field {
        ($key:literal, $target:expr) => {
            if let Some(value) = object.get($key) {
                $target = serde_json::from_str(value.get()).map_err(invalid)?;
            }
        };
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
    override_bits(&object)?;
    Ok(state)
}

pub(super) fn override_bits(
    object: &JsonObject,
) -> io::Result<Option<hics_fm_core::ViewOverrides>> {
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

pub(super) fn decode_document(body: &[u8]) -> io::Result<JsonObject> {
    let mut document = object(std::str::from_utf8(body).map_err(invalid)?)?;
    if let Some(version) = document.get("version") {
        let version: u64 = serde_json::from_str(version.get()).map_err(invalid)?;
        if version != VIEW_SCHEMA {
            return Err(invalid("unsupported view state version"));
        }
    }
    if let Some(global) = document.get("global") {
        parse_state(global.get())?;
    }
    let records = canonical_records(&document)?;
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
        "mode": mode_name(state.mode), "zoom": state.zoom,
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
            parse_state(raw.get())?;
            let mut value = object(raw.get())?;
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
