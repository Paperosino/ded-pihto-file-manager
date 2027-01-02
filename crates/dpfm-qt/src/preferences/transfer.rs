//! Portable scalar settings only. Never copy TOML decorations, paths or opaque tables.
use super::*;
use crate::view_store::pinned::Document;

const GROUPS: &[(&str, &[&str])] = &[
    (
        "view",
        &[
            "size_units",
            "single_click_open",
            "hover_preview",
            "list_thumbnail_size",
            "row_rules",
            "icon_caption",
            "selection_boxes",
            "qt_appearance",
        ],
    ),
    ("interaction", &["autoscroll_max_px_s", "drag_open_folder_ms", "rename_select_basename_only"]),
    (
        "a11y",
        &["ui_scale", "reduce_motion", "high_contrast", "compact_rows", "density", "theme_mode"],
    ),
];
fn invalid() -> Failure {
    Failure::new("invalid", "invalid portable settings")
}
fn io_error(e: io::Error) -> Failure {
    Failure::new("io", e)
}

fn project(doc: &DocumentMut, mask: i32) -> Result<DocumentMut, Failure> {
    let mut out = DocumentMut::new();
    out.insert("version", value(1));
    for (i, (section, keys)) in GROUPS.iter().enumerate() {
        if mask & (1 << i) == 0 {
            continue;
        }
        let table = settings_table(&mut out, &[section])?;
        for &key in *keys {
            let Some(item) = doc.get(section).and_then(|s| s.get(key)) else { continue };
            let clean = if let Some(b) = item.as_bool() {
                value(b)
            } else if let Some(n) = item.as_integer() {
                value(n)
            } else if let Some(s) = item.as_str() {
                value(s)
            } else {
                return Err(invalid());
            };
            if key == "compact_rows" {
                if doc[section].get("density").is_none() {
                    table.insert("density", value(i64::from(item.as_bool().ok_or_else(invalid)?)));
                }
            } else {
                table.insert(key, clean);
            }
        }
    }
    Ok(out)
}

fn transact(path: &Path, op: &str, mask: i32, expected: &str) -> Result<String, Failure> {
    if mask == 8 {
        return super::window_profiles::transact(path, op, expected);
    }
    if !(1..=7).contains(&mask) {
        return Err(invalid());
    }
    let _guard = crate::worker::lock(&CONFIG_WRITES);
    let config = edit(path)?;
    let mut current =
        decode(&config.read().map_err(io_error)?.unwrap_or_else(|| b"version=1\n".to_vec()))?;
    let sibling = |name: &'static str| {
        Document::at(config.directory().try_clone().map_err(io_error)?, Path::new(name), 16384)
            .map_err(io_error)
    };
    let restore = matches!(op, "rollback" | "previewBackup");
    let file = sibling(if restore { "settings-backup.toml" } else { "settings-export.toml" })?;
    if op == "export" {
        file.publish(project(&current, mask)?.to_string().as_bytes()).map_err(io_error)?;
        return Ok(path.with_file_name("settings-export.toml").display().to_string());
    }
    let input = decode(
        &file
            .read()
            .map_err(io_error)?
            .ok_or_else(|| Failure::new("missing", "missing profile"))?,
    )?;
    let mut selected = 0;
    for (section, table) in input.iter() {
        if section == "version" {
            continue;
        }
        let index = GROUPS.iter().position(|(s, _)| *s == section).ok_or_else(invalid)?;
        if table
            .as_table_like()
            .ok_or_else(invalid)?
            .iter()
            .any(|(k, _)| !GROUPS[index].1.contains(&k))
        {
            return Err(invalid());
        }
        selected |= 1 << index;
    }
    selected &= mask;
    if selected == 0 {
        return Err(Failure::new("empty", "no matching section"));
    }
    let before = project(&current, selected)?;
    let after = project(&input, selected)?;
    let mut changes = Vec::new();
    for (section, keys) in GROUPS {
        let Some(next) = after.get(section) else { continue };
        let dest = settings_table(&mut current, &[section])?;
        // A legacy-only destination needs canonicalization even on an equivalent import.
        if *section == "a11y"
            && dest.remove("compact_rows").is_some()
            && let Some(item) = next.get("density")
        {
            dest.insert("density", item.clone());
        }
        for &key in *keys {
            let old = before.get(section).and_then(|s| s.get(key)).map(ToString::to_string);
            let new = next.get(key).map(ToString::to_string);
            if old == new {
                continue;
            }
            changes.push((format!("{section}.{key}"), old, new));
            if let Some(item) = next.get(key) {
                dest.insert(key, item.clone());
            } else {
                dest.remove(key);
            }
        }
    }
    let diff = serde_json::to_string(&changes).map_err(|_| invalid())?;
    if matches!(op, "preview" | "previewBackup") {
        return Ok(diff);
    }
    if !matches!(op, "apply" | "rollback") || diff != expected || changes.is_empty() {
        return Err(Failure::new("stale", "preview changed"));
    }
    let encoded = current.to_string();
    if encoded.len() as u64 > MAX_CONFIG_BYTES {
        return Err(invalid());
    }
    let checked = decode(encoded.as_bytes())?;
    if project(&checked, selected)?.to_string() != after.to_string() {
        return Err(invalid());
    }
    sibling("settings-backup.toml")?.publish(before.to_string().as_bytes()).map_err(io_error)?;
    config.publish(encoded.as_bytes()).map_err(io_error)?;
    Ok(diff)
}

impl qobject::PreferencesModel {
    pub(super) fn transfer_settings(
        mut self: Pin<&mut Self>,
        operation: QString,
        sections: i32,
        preview: QString,
    ) {
        if *self.busy() || !*self.ready() {
            return;
        }
        let Some(runtime) = crate::runtime_handle() else { return };
        let qt = self.qt_thread();
        let op = operation.to_string();
        let expected = preview.to_string();
        self.as_mut().rust_mut().busy = true;
        self.as_mut().busy_changed();
        runtime.spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                transact(&config_path().ok_or_else(invalid)?, &op, sections, &expected)
            })
            .await
            .unwrap_or_else(|_| Err(invalid()));
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                let ok = result.is_ok();
                let text = QString::from(&result.unwrap_or_else(|e| e.code.to_string()));
                model.as_mut().rust_mut().busy = false;
                model.as_mut().busy_changed();
                let refresh = ok
                    && matches!(
                        operation.to_string().as_str(),
                        "apply" | "rollback" | "windowApply" | "windowUndo"
                    );
                model.as_mut().transfer_finished(operation, ok, text);
                if refresh {
                    model.as_mut().start(None);
                }
            }));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_density_transfer_uses_one_key_and_rolls_back()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("config.toml");
        let run = |op, diff| transact(&path, op, 4, diff).map_err(|e| e.details);
        let legacy = "version=1\n[a11y]\ncompact_rows=true\n";
        fs::write(&path, legacy)?;
        let export = PathBuf::from(run("export", "")?);
        let projected = fs::read_to_string(&export)?;
        assert!(
            projected.contains("density = 1") && !projected.contains("compact_rows"),
            "canonical export"
        );
        fs::write(&export, format!("{legacy}density=2\n"))?;
        let diff = run("preview", "")?;
        assert_eq!(fs::read_to_string(&path)?, legacy, "preview must not migrate on disk");
        run("apply", &diff)?;
        assert_eq!(policies(&decode(&fs::read(&path)?).map_err(|e| e.details)?).8, 2, "touch wins");
        let undo = run("previewBackup", "")?;
        run("rollback", &undo)?;
        let restored = fs::read_to_string(&path)?;
        assert!(
            restored.contains("density = 1") && !restored.contains("compact_rows"),
            "canonical rollback"
        );
        Ok(())
    }

    #[test]
    fn protected_transfer_cycle() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("config.toml");
        let run = |op, mask, diff| transact(&path, op, mask, diff).map_err(|e| e.details);
        fs::write(
            &path,
            "version=1\n[view]\nselection_boxes=true # secret\nhistory='secret'\n[interaction]\ndrag_open_folder_ms=750\n[a11y]\nui_scale=150\n[servers]\nurl='secret'\n[extensions]\ngrants=['secret']\n",
        )?;
        let export = PathBuf::from(run("export", 5, "")?);
        let saved = fs::read_to_string(&export)?;
        assert!(
            !saved.contains("secret") && !saved.contains("interaction"),
            "private data escaped"
        );
        let local = "version=1\n[view]\nselection_boxes=false\nrow_rules=2\nfuture='keep'\n[a11y]\nui_scale=125\n";
        fs::write(&path, local)?;
        for bad in
            ["version=2\n[view]\n", "version=1\n[view]\nurl='bad'", "version=1\n[a11y]\nui_scale=1"]
        {
            fs::write(&export, bad)?;
            assert!(run("preview", 7, "").is_err(), "accepted {bad}");
            assert_eq!(fs::read_to_string(&path)?, local);
        }
        fs::write(&export, &saved)?;
        let diff = run("preview", 1, "")?;
        assert!(diff.contains("row_rules") && !diff.contains("ui_scale"), "bad scope");
        assert_eq!(fs::read_to_string(&path)?, local);
        fs::write(&export, saved.replace("true", "false"))?;
        assert!(run("apply", 1, &diff).is_err(), "accepted stale preview");
        fs::write(&export, saved)?;
        let backup = dir.path().join("settings-backup.toml");
        fs::create_dir(&backup)?;
        assert!(run("apply", 1, &diff).is_err(), "ignored backup failure");
        assert_eq!(fs::read_to_string(&path)?, local);
        fs::remove_dir(&backup)?;
        run("apply", 1, &diff)?;
        let updated = fs::read_to_string(&path)?;
        assert!(
            updated.contains("keep")
                && updated.contains("125")
                && !updated.contains("row_rules")
                && updated.contains("true"),
            "incorrect merge"
        );
        let undo = run("previewBackup", 7, "")?;
        run("rollback", 7, &undo)?;
        assert_eq!(run("preview", 1, "")?, diff);
        Ok(())
    }
}
