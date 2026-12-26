//! Persistence for preferences.
use super::*;

pub(super) fn backup(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path.parent().ok_or_else(|| io::Error::other("no configuration parent"))?;
    // Never replace a previous recovery copy. A collision advances to the next name.
    for suffix in 0..1000 {
        let name = if suffix == 0 {
            "config.toml.bak".to_owned()
        } else {
            format!("config.toml.bak.{suffix}")
        };
        let candidate = parent.join(&name);
        // Reopening an unsupported version or repairing it must not create
        // another backup of identical bytes. Never reuse a link as a backup.
        if let Ok(metadata) = candidate.symlink_metadata() {
            if metadata.is_file()
                && metadata.len() == bytes.len() as u64
                && read(&candidate).ok().flatten().as_deref() == Some(bytes)
            {
                return Ok(());
            }
            continue;
        }
        let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
        temporary.write_all(bytes)?;
        temporary.as_file().sync_all()?;
        match temporary.persist_noclobber(parent.join(name)) {
            Ok(_) => {
                fs::File::open(parent)?.sync_all()?;
                return Ok(());
            },
            Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => {},
            Err(error) => return Err(error.error),
        }
    }
    Err(io::Error::other("configuration backup limit reached"))
}

#[cfg(test)]
pub(super) fn save(path: &Path, enabled: bool) -> Result<(), Failure> {
    save_setting(path, Change::SingleClick(enabled)).map(|_| ())
}

// One read-modify-write queue for all config producers, including rename presets.
pub(super) static CONFIG_WRITES: std::sync::Mutex<()> = std::sync::Mutex::new(());
pub(super) fn settings_table<'a>(
    document: &'a mut DocumentMut,
    path: &[&str],
) -> Result<&'a mut dyn toml_edit::TableLike, Failure> {
    let mut table: &mut dyn toml_edit::TableLike = document.as_table_mut();
    for key in path {
        table = table
            .entry(key)
            .or_insert(toml_edit::Item::Table(toml_edit::Table::new()))
            .as_table_like_mut()
            .ok_or_else(|| Failure::new("invalid", "Expected a settings table"))?;
    }
    Ok(table)
}
pub(super) fn preserve_unknown(
    old: &DocumentMut,
    repaired: &mut DocumentMut,
) -> Result<(), Failure> {
    const KNOWN_TOP: &[&str] = &[
        "version",
        "telemetry",
        "ops",
        "search",
        "view",
        "interaction",
        "a11y",
        "kbd",
        "thumbs",
        "org.hics.files.thumbs.cache_limit_mib",
        "org.hics.files.thumbs.fail_ttl_days",
        "org.hics.files.thumbs.write_all_classes",
        "org.hics.files.thumbs.l2_codec",
    ];
    const KNOWN_KEYS: &[(&str, &[&str])] = &[
        ("telemetry", &["enabled", "consent_version"]),
        ("ops", &["copy", "rename_presets"]),
        ("search", &["respect_gitignore", "index"]),
        ("view", &["size_units", "single_click_open", "hover_preview"]),
        (
            "interaction",
            &["autoscroll_max_px_s", "rename_select_basename_only", "drag_open_folder_ms"],
        ),
        ("a11y", &["ui_scale", "reduce_motion", "high_contrast", "compact_rows", "theme_mode"]),
        ("thumbs", &["cache_limit_mib", "l2_codec"]),
        ("kbd", &["disabled", "bindings"]),
    ];
    for (key, item) in old.iter() {
        if KNOWN_TOP.contains(&key) {
            continue;
        }
        repaired.insert(key, item.clone());
    }
    for (section, known) in KNOWN_KEYS {
        let Some(table) = old.get(section).and_then(toml_edit::Item::as_table_like) else {
            continue;
        };
        for (key, item) in table.iter() {
            if known.contains(&key) {
                continue;
            }
            settings_table(repaired, &[section])?.insert(key, item.clone());
        }
    }
    for (section, key, known) in
        [("ops", "copy", ["reflink"].as_slice()), ("search", "index", ["enabled"].as_slice())]
    {
        let Some(table) = old
            .get(section)
            .and_then(|item| item.get(key))
            .and_then(toml_edit::Item::as_table_like)
        else {
            continue;
        };
        for (name, item) in table.iter() {
            if known.contains(&name) {
                continue;
            }
            settings_table(repaired, &[section, key])?.insert(name, item.clone());
        }
    }
    // Rename presets are an array of tables carrying user data; copy the ops
    // table intact so unknown keys inside its entries survive repair.
    if let Some(ops) = old.get("ops") {
        repaired.insert("ops", ops.clone());
        if let Some(copy) = repaired
            .get_mut("ops")
            .and_then(|item| item.get_mut("copy"))
            .and_then(toml_edit::Item::as_table_like_mut)
        {
            // An invalid value would otherwise be copied back on every repair.
            if copy
                .get("batch_durability")
                .is_some_and(|item| !matches!(item.as_str(), Some("normal" | "strict")))
            {
                copy.remove("batch_durability");
            }
            if copy.get("reflink").is_some_and(|item| item.as_bool().is_none()) {
                copy.insert("reflink", toml_edit::value(false));
            }
        }
    }
    // kbd.disabled and kbd.bindings are maps keyed by action names; action keys
    // evolve across releases, so retain every existing entry on repair.
    if let Some(kbd) = old.get("kbd").and_then(toml_edit::Item::as_table_like) {
        for map in ["disabled", "bindings"] {
            let Some(table) = kbd.get(map).and_then(toml_edit::Item::as_table_like) else {
                continue;
            };
            for (name, item) in table.iter() {
                settings_table(repaired, &["kbd", map])?.insert(name, item.clone());
            }
        }
    }
    Ok(())
}

pub(super) fn save_setting(path: &Path, change: Change) -> Result<Policies, Failure> {
    let _guard = CONFIG_WRITES
        .lock()
        .map_err(|_| Failure::new("write", "configuration queue unavailable"))?;
    let (section, key, mut setting) = change.setting();
    let parent = path.parent().ok_or_else(|| Failure::new("write", "no configuration parent"))?;
    fs::create_dir_all(parent).map_err(|error| Failure::new("write", error))?;
    let mut document = match read(path)? {
        None => DocumentMut::new(),
        Some(bytes) => match decode(&bytes) {
            Ok(document) => document,
            Err(_) => {
                // Only an explicit user change repairs a bad config. Preserve its exact bytes first,
                // and keep unknown top-level keys/tables for forward compatibility while known
                // settings are recreated from the user's explicit change.
                backup(path, &bytes).map_err(|error| Failure::new("write", error))?;
                let mut repaired = DocumentMut::new();
                if let Ok(text) = std::str::from_utf8(&bytes) {
                    if let Ok(old) = text.parse::<DocumentMut>() {
                        preserve_unknown(&old, &mut repaired)?;
                    }
                }
                repaired
            },
        },
    };
    if !document.contains_key("version") {
        document.insert("version", value(1));
    }
    if let Some(previous) =
        document.get(section).and_then(|table| table.get(key)).and_then(toml_edit::Item::as_value)
    {
        if let Some(next) = setting.as_value_mut() {
            *next.decor_mut() = previous.decor().clone();
        }
    }
    let table = settings_table(&mut document, &[section])?;
    table.insert(key, setting);
    if let Change::Telemetry(enabled) = change {
        if enabled {
            table.insert("consent_version", value(1));
        } else {
            table.remove("consent_version");
        }
    }
    let encoded = document.to_string();
    if encoded.len() as u64 > MAX_CONFIG_BYTES {
        return Err(Failure::new("write", "updated config.toml would exceed 1 MiB"));
    }
    write_atomic(path, encoded.as_bytes()).map_err(|error| Failure::new("write", error))?;
    Ok(policies(&document))
}

pub(super) fn rename_presets(change: Option<(String, Option<String>)>) -> Result<String, Failure> {
    let path =
        config_path().ok_or_else(|| Failure::new("read", "configuration directory unavailable"))?;
    rename_presets_at(&path, change)
}

pub(super) fn rename_presets_at(
    path: &Path,
    change: Option<(String, Option<String>)>,
) -> Result<String, Failure> {
    let _guard = CONFIG_WRITES
        .lock()
        .map_err(|_| Failure::new("write", "configuration queue unavailable"))?;
    let mut document = match read(path)? {
        Some(bytes) => decode(&bytes)?,
        None => {
            let mut document = DocumentMut::new();
            document.insert("version", value(1));
            document
        },
    };
    if document.get("ops").is_some_and(|ops| ops.as_table_like().is_none()) {
        return Err(Failure::new("invalid", "ops must be a TOML table"));
    }
    if document
        .get("ops")
        .and_then(|ops| ops.get("rename_presets"))
        .is_some_and(|presets| presets.as_array().is_none())
    {
        return Err(Failure::new("invalid", "ops.rename_presets must be an array"));
    }
    let mut presets = document
        .get("ops")
        .and_then(|ops| ops.get("rename_presets"))
        .and_then(toml_edit::Item::as_array)
        .cloned()
        .unwrap_or_default();
    if let Some((name, spec)) = change {
        let name = name.trim();
        if name.is_empty() || name.len() > 256 {
            return Err(Failure::new("invalid", "Preset name must contain 1 to 256 bytes"));
        }
        let mut previous = None;
        presets.retain(|entry| {
            if entry
                .as_inline_table()
                .and_then(|table| table.get("name"))
                .and_then(toml_edit::Value::as_str)
                == Some(name)
            {
                previous = entry.as_inline_table().cloned();
                false
            } else {
                true
            }
        });
        if let Some(spec) = spec {
            if spec.len() > 65536 || presets.len() >= 64 {
                return Err(Failure::new("invalid", "Preset limit exceeded"));
            }
            let fields: serde_json::Map<String, serde_json::Value> =
                serde_json::from_str(&spec).map_err(|error| Failure::new("invalid", error))?;
            let mut settings = toml_edit::InlineTable::new();
            for (key, field) in fields {
                let value = match field {
                    serde_json::Value::String(text) => toml_edit::Value::from(text),
                    serde_json::Value::Bool(enabled) => toml_edit::Value::from(enabled),
                    serde_json::Value::Number(number) => toml_edit::Value::from(
                        number
                            .as_i64()
                            .ok_or_else(|| Failure::new("invalid", "Preset number out of range"))?,
                    ),
                    _ => return Err(Failure::new("invalid", "Invalid preset field")),
                };
                settings.insert(&key, value);
            }
            let mut entry = previous.unwrap_or_default();
            entry.insert("name", name.into());
            entry.insert("spec", settings.into());
            presets.push(entry);
        }
        settings_table(&mut document, &["ops"])?.insert("rename_presets", value(presets.clone()));
        let encoded = document.to_string();
        if encoded.len() as u64 > MAX_CONFIG_BYTES {
            return Err(Failure::new("write", "updated configuration exceeds 1 MiB"));
        }
        let parent =
            path.parent().ok_or_else(|| Failure::new("write", "no configuration parent"))?;
        fs::create_dir_all(parent).map_err(|error| Failure::new("write", error))?;
        write_atomic(path, encoded.as_bytes()).map_err(|error| Failure::new("write", error))?;
    }
    let mut output = Vec::new();
    for preset in presets.iter().take(64) {
        let table = preset
            .as_inline_table()
            .ok_or_else(|| Failure::new("invalid", "Invalid rename preset"))?;
        let name = table
            .get("name")
            .and_then(toml_edit::Value::as_str)
            .ok_or_else(|| Failure::new("invalid", "Missing preset name"))?;
        let settings = table
            .get("spec")
            .and_then(toml_edit::Value::as_inline_table)
            .ok_or_else(|| Failure::new("invalid", "Missing preset settings"))?;
        let mut fields = serde_json::Map::new();
        for (key, field) in settings.iter() {
            let field = if let Some(value) = field.as_str() {
                serde_json::json!(value)
            } else if let Some(value) = field.as_bool() {
                serde_json::json!(value)
            } else if let Some(value) = field.as_integer() {
                serde_json::json!(value)
            } else {
                return Err(Failure::new("invalid", "Invalid preset setting"));
            };
            fields.insert(key.into(), field);
        }
        output.push(serde_json::json!({"name":name,"spec":fields}));
    }
    serde_json::to_string(&output).map_err(|error| Failure::new("invalid", error))
}

pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path.parent().ok_or_else(|| io::Error::other("no configuration parent"))?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    temporary.write_all(bytes)?;
    temporary.as_file().sync_all()?;
    temporary.persist(path).map_err(|error| error.error)?;
    Ok(())
}
