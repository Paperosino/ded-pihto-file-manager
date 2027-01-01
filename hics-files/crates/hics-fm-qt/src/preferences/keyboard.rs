//! The preferences writer lock also serializes profile changes and snapshots.
use super::*;
use std::collections::BTreeMap;

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Profile {
    version: u8,
    scheme: String,
    bindings: BTreeMap<String, Vec<String>>,
}
impl qobject::PreferencesModel {
    pub(super) fn keyboard_request(mut self: Pin<&mut Self>, operation: QString, data: QString) {
        if *self.busy() || !*self.ready() {
            return;
        }
        let Some(runtime) = crate::runtime_handle() else { return };
        let qt = self.qt_thread();
        let op = operation.to_string();
        let payload = data.to_string();
        self.as_mut().rust_mut().busy = true;
        self.as_mut().busy_changed();
        runtime.spawn(async move {
            let result = tokio::time::timeout(
                std::time::Duration::from_secs(2),
                tokio::task::spawn_blocking(move || {
                    transact(&config_path().ok_or_else(invalid)?, &op, &payload)
                }),
            )
            .await
            .unwrap_or_else(|_| Ok(Err(invalid())))
            .unwrap_or_else(|_| Err(invalid()));
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                let ok = result.is_ok();
                let text = QString::from(&result.unwrap_or_else(|e| e.details));
                if ok && operation.to_string() == "apply" {
                    model.as_mut().rust_mut().bindings_json = text.clone();
                    model.as_mut().bindings_json_changed();
                }
                model.as_mut().rust_mut().busy = false;
                model.as_mut().busy_changed();
                model.keyboard_finished(operation, ok, text);
            }));
        });
    }
}

fn invalid() -> Failure {
    Failure::new("invalid", "invalid keyboard profile")
}
pub(super) fn validate(p: &Profile) -> Result<(), Failure> {
    if p.version != 1
        || !matches!(
            p.scheme.as_str(),
            "default" | "dolphin" | "nautilus" | "mc" | "orthodox" | "vim"
        )
        || p.bindings.len() > 512
    {
        return Err(invalid());
    }
    let mut keys = std::collections::HashSet::new();
    for (name, list) in &p.bindings {
        if name.is_empty()
            || name.len() > 128
            || name.starts_with('_')
            || name == "constructor"
            || list.len() > 16
        {
            return Err(invalid());
        }
        for key in list {
            if key.is_empty()
                || key.len() > 128
                || key.chars().any(char::is_control)
                || !keys.insert(key)
            {
                return Err(invalid());
            }
        }
    }
    Ok(())
}

pub(super) fn bindings(document: &DocumentMut) -> Result<String, Failure> {
    let mut map = serde_json::Map::new();
    if let Some(kbd) = document.get("kbd") {
        if let Some(s) = kbd.get("scheme").and_then(toml_edit::Item::as_str) {
            map.insert("_scheme".into(), s.into());
        }
        for table in ["bindings", "disabled"] {
            if let Some(entries) = kbd.get(table).and_then(toml_edit::Item::as_table_like) {
                for (id, item) in entries.iter() {
                    if id.starts_with('_') || id == "constructor" {
                        continue;
                    }
                    if table == "disabled" {
                        if item.as_bool() == Some(true) {
                            map.insert(id.into(), serde_json::json!([]));
                        }
                        continue;
                    }
                    let list = item.as_array().filter(|a| a.len() <= 16).ok_or_else(invalid)?;
                    let mut keys = Vec::new();
                    for key in list {
                        keys.push(
                            key.as_str()
                                .filter(|s| !s.is_empty() && s.len() <= 128)
                                .ok_or_else(invalid)?,
                        );
                    }
                    map.insert(id.into(), serde_json::json!(keys));
                }
            }
        }
    }
    Ok(serde_json::Value::Object(map).to_string())
}

fn transact(path: &Path, op: &str, data: &str) -> Result<String, Failure> {
    let _guard = crate::worker::lock(&CONFIG_WRITES);
    let dir = path.parent().ok_or_else(invalid)?;
    let io = |e| Failure::new("write", e);
    hics_fm_vfs::resolution::state_directory(dir, true).map_err(io)?;
    let export = dir.join("shortcuts.json");
    if op == "print" {
        if !data.starts_with("25504446")
            || data.len() > 4194304
            || !data.len().is_multiple_of(2)
            || !data.is_ascii()
        {
            return Err(invalid());
        }
        let pdf = (0..data.len())
            .step_by(2)
            .map(|i| {
                u8::from_str_radix(data.get(i..i + 2).ok_or_else(invalid)?, 16)
                    .map_err(|_| invalid())
            })
            .collect::<Result<Vec<_>, _>>()?;
        let target = dir.join("shortcuts.pdf");
        write_atomic(&target, &pdf).map_err(io)?;
        return Ok(target.display().to_string());
    }
    let input =
        if op == "import" { read(&export)?.ok_or_else(invalid)? } else { data.as_bytes().to_vec() };
    let profile: Profile = serde_json::from_slice(&input).map_err(|_| invalid())?;
    validate(&profile)?;
    let json = serde_json::to_string_pretty(&profile).map_err(|_| invalid())?;
    match op {
        "import" => return Ok(json),
        "export" => {
            write_atomic(&export, json.as_bytes()).map_err(io)?;
            return Ok(export.display().to_string());
        },
        "apply" => {},
        _ => return Err(invalid()),
    }
    let transaction = edit(path)?;
    let mut doc = match transaction.read().map_err(io)? {
        Some(bytes) => decode(&bytes)?,
        None => DocumentMut::new(),
    };
    doc.insert("version", value(1));
    let result = install(&mut doc, profile)?;
    transaction.publish(doc.to_string().as_bytes()).map_err(io)?;
    Ok(result)
}

pub(super) fn snapshot(doc: &DocumentMut) -> Result<Profile, Failure> {
    let mut keys: serde_json::Value =
        serde_json::from_str(&bindings(doc)?).map_err(|_| invalid())?;
    let scheme = keys
        .as_object_mut()
        .ok_or_else(invalid)?
        .remove("_scheme")
        .unwrap_or_else(|| serde_json::json!("default"));
    let profile = Profile {
        version: 1,
        scheme: serde_json::from_value(scheme).map_err(|_| invalid())?,
        bindings: serde_json::from_value(keys).map_err(|_| invalid())?,
    };
    validate(&profile)?;
    Ok(profile)
}

pub(super) fn install(doc: &mut DocumentMut, profile: Profile) -> Result<String, Failure> {
    validate(&profile)?;
    if doc.get("kbd").is_some_and(|k| k.as_table_like().is_none()) {
        return Err(invalid());
    }
    // Indexing an absent section creates an inline value. Nested Item::Table
    // children of that value would silently disappear during serialization.
    let mut section = doc
        .remove("kbd")
        .map_or_else(toml_edit::Table::new, |item| item.into_table().unwrap_or_default());
    section.insert("scheme", value(&profile.scheme));
    let expected = profile.bindings.clone();
    let mut assignments = toml_edit::Table::new();
    let mut disabled = toml_edit::Table::new();
    for (id, keys) in profile.bindings {
        if keys.is_empty() {
            disabled.insert(&id, value(true));
        } else {
            let array: toml_edit::Array = keys.into_iter().collect();
            assignments.insert(&id, value(array));
        }
    }
    section.insert("bindings", toml_edit::Item::Table(assignments));
    section.insert("disabled", toml_edit::Item::Table(disabled));
    doc.insert("kbd", toml_edit::Item::Table(section));
    let bytes = doc.to_string();
    if bytes.len() as u64 > MAX_CONFIG_BYTES {
        return Err(invalid());
    }
    let result = bindings(&decode(bytes.as_bytes())?)?;
    let mut decoded: BTreeMap<String, serde_json::Value> =
        serde_json::from_str(&result).map_err(|_| invalid())?;
    if decoded.remove("_scheme") != Some(profile.scheme.into())
        || serde_json::to_value(decoded).map_err(|_| invalid())? != serde_json::json!(expected)
    {
        return Err(invalid());
    }
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_roundtrip() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("config.toml");
        fs::write(&file, "version=1\n[view]\nfuture=true\n")?;
        let data =
            r#"{"version":1,"scheme":"mc","bindings":{"view.new_file":["Ctrl+9"],"refresh":[]}}"#;
        for op in ["apply", "export", "import"] {
            let result = transact(&file, op, data).map_err(|e| e.details)?;
            if op == "import" {
                assert_eq!(
                    serde_json::from_str::<serde_json::Value>(&result)?,
                    serde_json::from_str::<serde_json::Value>(data)?
                );
            }
        }
        let before = fs::read(&file)?;
        let map = bindings(&decode(&before).map_err(|e| e.details)?).map_err(|e| e.details)?;
        let json: serde_json::Value = serde_json::from_str(&map)?;
        assert_eq!(json["refresh"], serde_json::json!([]));
        assert_eq!(json["view.new_file"][0], "Ctrl+9");
        assert!(
            transact(&file, "apply", &data.replace("[]", "[\"Ctrl+9\"]")).is_err(),
            "duplicate saved"
        );
        assert_eq!(fs::read(&file)?, before);
        Ok(())
    }
}
