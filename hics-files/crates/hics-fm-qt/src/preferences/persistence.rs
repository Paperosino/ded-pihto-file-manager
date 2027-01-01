//! Persistence for preferences.
use super::*;
use crate::view_store::pinned::Document;
use hics_fm_vfs::resolution::state_directory;

// One read-modify-write queue for all config producers, including rename presets.
pub(super) static CONFIG_WRITES: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub(super) fn edit(path: &Path) -> Result<Document<'_>, Failure> {
    let dir = path.parent().ok_or_else(|| Failure::new("write", "no configuration parent"))?;
    let parent = state_directory(dir, true).map_err(|e| Failure::new("write", e))?;
    Document::at(parent, path, MAX_CONFIG_BYTES).map_err(|e| Failure::new("read", e))
}

pub(super) fn backup_in(parent: &fs::File, bytes: &[u8]) -> io::Result<()> {
    // Never replace a previous recovery copy. A collision advances to the next name.
    for suffix in 0..1000 {
        let name = if suffix == 0 {
            "config.toml.bak".to_owned()
        } else {
            format!("config.toml.bak.{suffix}")
        };
        let leaf = Path::new(&name);
        match rustix::fs::statat(parent, leaf, rustix::fs::AtFlags::SYMLINK_NOFOLLOW) {
            Ok(meta) => {
                if rustix::fs::FileType::from_raw_mode(meta.st_mode)
                    == rustix::fs::FileType::RegularFile
                    && meta.st_size == bytes.len() as i64
                    && Document::at(parent.try_clone()?, leaf, MAX_CONFIG_BYTES)?.read()?.as_deref()
                        == Some(bytes)
                {
                    return Ok(());
                }
                continue;
            },
            Err(rustix::io::Errno::NOENT) => {},
            Err(e) => return Err(e.into()),
        }
        let result = hics_fm_vfs::publication::publish(parent, &name, bytes, || {
            Ok::<_, io::Error>(rustix::fs::RenameFlags::NOREPLACE)
        });
        match result {
            Ok(()) => return parent.sync_all(),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {},
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("configuration backup limit reached"))
}

#[cfg(test)]
pub(super) fn save(path: &Path, enabled: bool) -> Result<(), Failure> {
    save_setting(path, Change::SingleClick(enabled)).map(|_| ())
}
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
        "storage",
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
        ("storage", &["auto_mount_removable"]),
        ("telemetry", &["enabled", "consent_version"]),
        ("ops", &["copy", "rename_presets"]),
        ("search", &["respect_gitignore", "index"]),
        (
            "view",
            &[
                "size_units",
                "single_click_open",
                "hover_preview",
                "selection_boxes",
                "qt_appearance",
                "list_thumbnail_size",
                "row_rules",
                "icon_caption",
            ],
        ),
        (
            "interaction",
            &["autoscroll_max_px_s", "rename_select_basename_only", "drag_open_folder_ms"],
        ),
        (
            "a11y",
            &[
                "ui_scale",
                "reduce_motion",
                "high_contrast",
                "compact_rows",
                "density",
                "theme_mode",
            ],
        ),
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

#[cfg(test)]
pub(super) fn save_setting(path: &Path, change: Change) -> Result<Policies, Failure> {
    save_setting_until(path, change, &|| false)
}

// A cancellation during stage sync still precedes publication. Never turn a
// successful rename or a directory sync error into a reported cancellation.
fn publish_config(
    transaction: Document<'_>,
    data: &[u8],
    cancelled: &dyn Fn() -> bool,
) -> Result<(), Failure> {
    checkpoint(cancelled)?;
    let mut stopped = None;
    let result = transaction.publish_checked(data, || {
        stopped = checkpoint(cancelled).err();
        if stopped.is_some() {
            return Err(std::io::ErrorKind::Interrupted.into());
        }
        Ok(())
    });
    result.map_err(|error| match stopped {
        Some(reason) if error.kind() == std::io::ErrorKind::Interrupted => reason,
        _ => Failure::new("write", error),
    })
}

fn checkpoint(cancelled: &dyn Fn() -> bool) -> Result<(), Failure> {
    if cancelled() {
        return Err(Failure::new("cancelled", "preferences write cancelled"));
    }
    Ok(())
}

pub(super) fn save_setting_until(
    path: &Path,
    change: Change,
    cancelled: &dyn Fn() -> bool,
) -> Result<Policies, Failure> {
    checkpoint(cancelled)?;
    let _guard = crate::worker::lock(&CONFIG_WRITES);
    checkpoint(cancelled)?;
    let (section, key, mut setting) = change.setting();
    let transaction = edit(path)?;
    checkpoint(cancelled)?;
    let bytes = transaction.read().map_err(|e| Failure::new("read", e))?;
    checkpoint(cancelled)?;
    let mut document = match bytes {
        None => DocumentMut::new(),
        Some(bytes) => match decode(&bytes) {
            Ok(document) => document,
            Err(_) => {
                // Only an explicit user change repairs a bad config. Preserve its exact bytes first,
                // and keep unknown top-level keys/tables for forward compatibility while known
                // settings are recreated from the user's explicit change.
                checkpoint(cancelled)?;
                backup_in(transaction.directory(), &bytes)
                    .map_err(|error| Failure::new("write", error))?;
                let mut repaired = DocumentMut::new();
                if let Ok(text) = std::str::from_utf8(&bytes)
                    && let Ok(old) = text.parse::<DocumentMut>()
                {
                    preserve_unknown(&old, &mut repaired)?;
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
        && let Some(next) = setting.as_value_mut()
    {
        *next.decor_mut() = previous.decor().clone();
    }
    let table = settings_table(&mut document, &[section])?;
    if section == "a11y" && key == "density" {
        table.remove("compact_rows");
    }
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
    publish_config(transaction, encoded.as_bytes(), cancelled)?;
    Ok(policies(&document))
}

pub(super) enum PresetEdit {
    Write(String, Option<String>),
    Restore(usize, toml_edit::Value),
}

pub(super) struct PresetResult {
    pub json: String,
    pub deleted: Option<(usize, toml_edit::Value)>,
}

pub(super) fn rename_presets(
    change: Option<PresetEdit>,
    expected: &str,
    cancelled: &dyn Fn() -> bool,
) -> Result<PresetResult, Failure> {
    let path =
        config_path().ok_or_else(|| Failure::new("read", "configuration directory unavailable"))?;
    edit_presets(&path, change, Some(expected), cancelled)
}

#[cfg(test)]
pub(super) fn rename_presets_at(
    path: &Path,
    change: Option<(String, Option<String>)>,
) -> Result<String, Failure> {
    rename_presets_until(path, change, &|| false)
}

#[cfg(test)]
pub(super) fn rename_presets_until(
    path: &Path,
    change: Option<(String, Option<String>)>,
    cancelled: &dyn Fn() -> bool,
) -> Result<String, Failure> {
    edit_presets(path, change.map(|(name, spec)| PresetEdit::Write(name, spec)), None, cancelled)
        .map(|result| result.json)
}

pub(super) fn edit_presets(
    path: &Path,
    change: Option<PresetEdit>,
    expected: Option<&str>,
    cancelled: &dyn Fn() -> bool,
) -> Result<PresetResult, Failure> {
    checkpoint(cancelled)?;
    let _guard = crate::worker::lock(&CONFIG_WRITES);
    checkpoint(cancelled)?;
    let transaction = change.as_ref().map(|_| edit(path)).transpose()?;
    checkpoint(cancelled)?;
    let input = match &transaction {
        Some(doc) => doc.read().map_err(|e| Failure::new("read", e))?,
        None => read(path)?,
    };
    checkpoint(cancelled)?;
    let mut document = match input {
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
    let mut deleted = None;
    if let Some(change) = change {
        let current = preset_json(&presets)?;
        if expected.is_some_and(|snapshot| snapshot != current) || presets.len() > 64 {
            return Err(Failure::new("preset_changed", "Rename presets changed on disk"));
        }
        match change {
            PresetEdit::Restore(index, entry) => {
                let name = entry
                    .as_inline_table()
                    .and_then(|t| t.get("name"))
                    .and_then(toml_edit::Value::as_str);
                if name.is_none()
                    || presets.len() >= 64
                    || presets.iter().any(|row| {
                        row.as_inline_table()
                            .and_then(|t| t.get("name"))
                            .and_then(toml_edit::Value::as_str)
                            == name
                    })
                {
                    return Err(Failure::new("preset_changed", "Preset name is already in use"));
                }
                presets.insert(index.min(presets.len()), entry);
            },
            PresetEdit::Write(name, spec) => {
                let name = name.trim();
                if name.is_empty() || name.len() > 256 {
                    return Err(Failure::new("invalid", "Preset name must contain 1 to 256 bytes"));
                }
                let mut index = None;
                for (i, row) in presets.iter().enumerate() {
                    if row
                        .as_inline_table()
                        .and_then(|t| t.get("name"))
                        .and_then(toml_edit::Value::as_str)
                        == Some(name)
                        && index.replace(i).is_some()
                    {
                        return Err(Failure::new("preset_changed", "Ambiguous preset"));
                    }
                }
                let previous = match index {
                    Some(i) => {
                        let entry = presets.remove(i);
                        if spec.is_none() {
                            deleted = Some((i, entry));
                            None
                        } else {
                            entry.as_inline_table().cloned()
                        }
                    },
                    None if spec.is_none() => {
                        return Err(Failure::new("preset_changed", "Missing preset"));
                    },
                    None => None,
                };
                if let Some(spec) = spec {
                    if spec.len() > 65536 || presets.len() >= 64 {
                        return Err(Failure::new("invalid", "Preset limit exceeded"));
                    }
                    let fields: serde_json::Map<String, serde_json::Value> =
                        serde_json::from_str(&spec)
                            .map_err(|error| Failure::new("invalid", error))?;
                    let mut settings = toml_edit::InlineTable::new();
                    for (key, field) in fields {
                        let value = match field {
                            serde_json::Value::String(text) => toml_edit::Value::from(text),
                            serde_json::Value::Bool(enabled) => toml_edit::Value::from(enabled),
                            serde_json::Value::Number(number) => {
                                toml_edit::Value::from(number.as_i64().ok_or_else(|| {
                                    Failure::new("invalid", "Preset number out of range")
                                })?)
                            },
                            _ => return Err(Failure::new("invalid", "Invalid preset field")),
                        };
                        settings.insert(&key, value);
                    }
                    let mut entry = previous.unwrap_or_default();
                    entry.insert("name", name.into());
                    entry.insert("spec", settings.into());
                    presets.push(entry);
                }
            },
        }
        settings_table(&mut document, &["ops"])?.insert("rename_presets", value(presets.clone()));
        let encoded = document.to_string();
        if encoded.len() as u64 > MAX_CONFIG_BYTES {
            return Err(Failure::new("write", "updated configuration exceeds 1 MiB"));
        }
        let transaction =
            transaction.ok_or_else(|| Failure::new("write", "missing preset transaction"))?;
        publish_config(transaction, encoded.as_bytes(), cancelled)?;
    }
    Ok(PresetResult { json: preset_json(&presets)?, deleted })
}

fn preset_json(presets: &toml_edit::Array) -> Result<String, Failure> {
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
    let dir = state_directory(parent, false)?;
    let leaf = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| io::Error::other("invalid configuration name"))?;
    hics_fm_vfs::publication::publish(&dir, leaf, bytes, || {
        Ok::<_, io::Error>(rustix::fs::RenameFlags::empty())
    })?;
    dir.sync_all()
}

#[test]
fn config_and_backup_follow_pinned_parent() -> Result<(), Box<dyn std::error::Error>> {
    use std::os::unix::fs::symlink;
    let temp = tempfile::tempdir()?;
    let live = temp.path().join("live");
    let moved = temp.path().join("old");
    fs::create_dir(&live)?;
    let path = live.join("config.toml");
    fs::write(&path, b"broken")?;
    symlink("config.toml", live.join("config.toml.bak"))?;
    let doc = edit(&path).map_err(|e| e.details)?;
    let input = doc.read()?.ok_or("missing input")?;
    fs::rename(&live, &moved)?;
    fs::create_dir(&live)?;
    fs::write(&path, b"foreign")?;
    backup_in(doc.directory(), &input)?;
    backup_in(doc.directory(), &input)?;
    doc.publish(b"version=1")?;
    assert_eq!(fs::read(moved.join("config.toml"))?, b"version=1");
    assert_eq!(fs::read(moved.join("config.toml.bak.1"))?, b"broken");
    assert_eq!(fs::read_dir(&moved)?.count(), 3);
    assert_eq!(fs::read_dir(&live)?.count(), 1);
    assert_eq!(fs::read(&path)?, b"foreign");
    Ok(())
}

#[test]
fn config_edit_rejects_replaced_file_and_magic_link() -> Result<(), Box<dyn std::error::Error>> {
    use std::os::{fd::AsRawFd, unix::fs::symlink};
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("config.toml");
    fs::write(&path, b"old")?;
    let doc = edit(&path).map_err(|e| e.details)?;
    let held = fs::File::open(&path)?;
    fs::remove_file(&path)?;
    fs::write(&path, b"new")?;
    assert!(doc.publish(b"overwrite").is_err(), "replaced leaf accepted");
    assert_eq!(fs::read(&path)?, b"new");
    fs::remove_file(&path)?;
    symlink(format!("/proc/thread-self/fd/{}", held.as_raw_fd()), &path)?;
    assert!(read(&path).is_err(), "magic link read");
    assert!(edit(&path).is_err(), "magic link edited");
    Ok(())
}
