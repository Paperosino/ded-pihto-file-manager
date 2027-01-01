//! Window settings are committed together with the preceding snapshot.
//! Folder overrides, permissions and privacy settings never enter this format.
use super::*;
use crate::view_store::{context_menus, pinned::Document, toolbar};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

const MAX_PROFILE: u64 = 192 * 1024;
const EXPORT: &str = "window-profile.json";

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Layout {
    toolbar: Value,
    menus: Value,
    // 0 frequent, 1 all, 2 compact.
    places: u8,
    // 0 simple, 1 details shortcut, 2 expand on conflict.
    conflicts: u8,
    split_on_start: bool,
    terminal_shortcut: bool,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    version: u8,
    layout: Layout,
    density: i32,
    keyboard: keyboard::Profile,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Library {
    layout: Option<Layout>,
    named: BTreeMap<String, Profile>,
    previous: Option<Profile>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    before: Profile,
    next: Option<Profile>,
    name: Option<String>,
    #[serde(default)]
    replace_keys: bool,
}

fn invalid() -> Failure {
    Failure::new("invalid", "invalid window profile")
}

fn io_error(error: io::Error) -> Failure {
    Failure::new("io", error)
}

fn encode<T: Serialize>(value: &T) -> Result<String, Failure> {
    serde_json::to_string(value).map_err(|_| invalid())
}

fn check_name(name: &str) -> Result<(), Failure> {
    if name.is_empty()
        || name.trim() != name
        || name.chars().count() > 48
        || name.chars().any(char::is_control)
        || matches!(name, "__proto__" | "constructor" | "prototype")
    {
        return Err(invalid());
    }
    Ok(())
}

impl Profile {
    fn check(&self) -> Result<(), Failure> {
        if self.version != 1 {
            return Err(Failure::new("version", "unsupported window profile"));
        }
        let layout = &self.layout;
        if !(0..=2).contains(&self.density)
            || layout.places > 2
            || layout.conflicts > 2
            || (!layout.toolbar.is_null()
                && (layout.toolbar.to_string().len() > 32768 || !toolbar::valid(&layout.toolbar)))
            || (!layout.menus.is_null() && !context_menus::valid(&layout.menus))
            || encode(self)?.len() as u64 > MAX_PROFILE
        {
            return Err(invalid());
        }
        keyboard::validate(&self.keyboard)
    }
}

fn read_library(doc: &DocumentMut) -> Result<Library, Failure> {
    let Some(item) = doc.get("window_profiles") else { return Ok(Library::default()) };
    let lib: Library =
        serde_json::from_str(item.as_str().ok_or_else(invalid)?).map_err(|_| invalid())?;
    if lib.named.len() > 16 {
        return Err(invalid());
    }
    for (name, profile) in &lib.named {
        check_name(name)?;
        profile.check()?;
    }
    if let Some(old) = &lib.previous {
        old.check()?;
    }
    Ok(lib)
}

fn current(doc: &DocumentMut, library: &Library) -> Result<Profile, Failure> {
    let layout = match &library.layout {
        Some(layout) => layout.clone(),
        None => Layout {
            toolbar: serde_json::from_str(&toolbar::load()).map_err(|_| invalid())?,
            menus: serde_json::from_str(&context_menus::load()).map_err(|_| invalid())?,
            ..Layout::default()
        },
    };
    let profile = Profile {
        version: 1,
        layout,
        density: policies(doc).8,
        keyboard: keyboard::snapshot(doc)?,
    };
    profile.check()?;
    Ok(profile)
}

fn response(profile: &Profile, library: &Library) -> Result<String, Failure> {
    encode(&serde_json::json!({"current":profile,"named":library.named,
        "previous":library.previous,"managed":library.layout.is_some()}))
}

pub(super) fn transact(path: &Path, op: &str, data: &str) -> Result<String, Failure> {
    transact_checked(path, op, data, || Ok(()))
}

fn transact_checked(
    path: &Path,
    op: &str,
    data: &str,
    before_publish: impl FnOnce() -> io::Result<()>,
) -> Result<String, Failure> {
    if data.len() as u64 > MAX_CONFIG_BYTES {
        return Err(invalid());
    }
    let _guard = crate::worker::lock(&CONFIG_WRITES);
    let config = edit(path)?;
    let mut doc =
        decode(&config.read().map_err(io_error)?.unwrap_or_else(|| b"version=1\n".to_vec()))?;
    let mut library = read_library(&doc)?;
    let before = current(&doc, &library)?;
    if op == "windowRead" {
        return response(&before, &library);
    }
    if matches!(op, "windowExport" | "windowImport") {
        let file = Document::at(
            config.directory().try_clone().map_err(io_error)?,
            Path::new(EXPORT),
            MAX_PROFILE,
        )
        .map_err(io_error)?;
        if op == "windowExport" {
            file.publish(encode(&before)?.as_bytes()).map_err(io_error)?;
            return Ok(path.with_file_name(EXPORT).display().to_string());
        }
        let bytes =
            file.read().map_err(io_error)?.ok_or_else(|| Failure::new("missing", EXPORT))?;
        let profile: Profile = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        profile.check()?;
        return encode(&profile);
    }
    let request: Request = serde_json::from_str(data).map_err(|_| invalid())?;
    if request.before != before {
        return Err(Failure::new("stale", "window profile changed after preview"));
    }
    let mut next = before.clone();
    match op {
        "windowSave" => {
            let name = request.name.ok_or_else(invalid)?;
            check_name(&name)?;
            if library.named.contains_key(&name) {
                return Err(Failure::new("duplicate", "profile name already exists"));
            }
            if library.named.len() >= 16 {
                return Err(invalid());
            }
            library.named.insert(name, before.clone());
        },
        "windowRemove" => {
            library.named.remove(&request.name.ok_or_else(invalid)?).ok_or_else(invalid)?;
        },
        "windowApply" | "windowUndo" => {
            next = request.next.ok_or_else(invalid)?;
            next.check()?;
            if op == "windowUndo" && library.previous.as_ref() != Some(&next) {
                return Err(Failure::new("stale", "rollback changed after preview"));
            }
            if next.keyboard != before.keyboard {
                if !request.replace_keys {
                    return Err(Failure::new(
                        "keys",
                        "keyboard changes require explicit confirmation",
                    ));
                }
                keyboard::install(&mut doc, next.keyboard.clone())?;
            }
            if next.density != before.density {
                let table = settings_table(&mut doc, &["a11y"])?;
                table.remove("compact_rows");
                table.insert("density", value(i64::from(next.density)));
            }
            if next != before {
                library.previous = Some(before);
                library.layout = Some(next.layout.clone());
            }
        },
        _ => return Err(invalid()),
    }
    doc.insert("window_profiles", value(encode(&library)?));
    let bytes = doc.to_string();
    if bytes.len() as u64 > MAX_CONFIG_BYTES {
        return Err(invalid());
    }
    let verified = decode(bytes.as_bytes())?;
    let stored = read_library(&verified)?;
    if current(&verified, &stored)? != next {
        return Err(invalid());
    }
    let result = response(&next, &stored)?;
    config.publish_checked(bytes.as_bytes(), before_publish).map_err(io_error)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    type ResultTest = Result<(), Box<dyn std::error::Error>>;

    fn run(path: &Path, op: &str, data: Value) -> Result<Value, Box<dyn std::error::Error>> {
        let reply = transact(path, op, &data.to_string()).map_err(|e| e.details)?;
        Ok(serde_json::from_str(&reply)?)
    }

    #[test]
    fn portable_window_roundtrip_with_explicit_keys_and_previous() -> ResultTest {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("config.toml");
        let old = "version=1\n[telemetry]\nenabled=false\n[a11y]\ncompact_rows=true\nhigh_contrast=true\n[private]\nsecret='local-only'\n[kbd.bindings]\nother=['Alt+9']\n";
        fs::write(&path, old)?;
        let original = run(&path, "windowRead", Value::Null)?["current"].clone();
        assert_eq!(original["density"], 1, "read the legacy compact mode");
        let mut next = original.clone();
        next["density"] = json!(0);
        next["layout"]["places"] = json!(2);
        next["layout"]["split_on_start"] = json!(true);
        next["keyboard"] =
            json!({"version":1,"scheme":"orthodox","bindings":{"copy":[],"newTab":["Alt+6"]}});
        let mut change = json!({"before":original,"next":next});
        assert!(
            matches!(transact(&path,"windowApply",&change.to_string()),Err(e) if e.code=="keys"),
            "keys changed without consent"
        );
        assert_eq!(fs::read_to_string(&path)?, old, "failed preview changed settings");
        change["replace_keys"] = json!(true);
        let applied = run(&path, "windowApply", change.clone())?;
        assert_eq!(applied["previous"], original, "missing snapshot");
        assert_eq!(applied["current"], next, "wrong applied state");
        assert!(
            matches!(transact(&path,"windowApply",&change.to_string()),Err(e) if e.code=="stale"),
            "accepted stale baseline"
        );
        let save = json!({"before":next,"name":"Работа"});
        run(&path, "windowSave", save.clone())?;
        assert!(
            matches!(transact(&path,"windowSave",&save.to_string()),Err(e) if e.code=="duplicate"),
            "silent name overwrite"
        );
        let export = transact(&path, "windowExport", "").map_err(|e| e.details)?;
        let text = fs::read_to_string(&export)?;
        assert_eq!(
            serde_json::from_str::<Value>(&text)?,
            next,
            "only active settings are portable"
        );
        assert!(
            !text.contains("local-only")
                && !text.contains("high_contrast")
                && !text.contains("telemetry"),
            "private settings exported"
        );
        let clean = tempfile::tempdir()?;
        let config = clean.path().join("config.toml");
        fs::copy(export, clean.path().join(EXPORT))?;
        let input = run(&config, "windowImport", Value::Null)?;
        hics_fm_test_fs::assert_absent!(&config);
        let init = run(&config, "windowRead", Value::Null)?;
        run(
            &config,
            "windowApply",
            json!({"before":init["current"],"next":input,"replace_keys":true}),
        )?;
        let reopened = run(&config, "windowRead", Value::Null)?;
        assert_eq!(reopened["current"], next, "settings lost after reload");
        let restored =
            run(&path, "windowUndo", json!({"before":next,"next":original,"replace_keys":true}))?;
        assert_eq!(restored["current"], original, "wrong rollback target");
        assert_eq!(restored["named"]["Работа"], next, "rollback lost named version");
        let kept = fs::read_to_string(path)?;
        assert!(
            kept.contains("local-only")
                && kept.contains("high_contrast=true")
                && kept.contains("enabled=false"),
            "private settings changed"
        );
        Ok(())
    }

    #[test]
    fn rejects_incompatible_payloads_and_never_partially_writes() -> ResultTest {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("config.toml");
        let base = run(&path, "windowRead", Value::Null)?["current"].clone();
        for (field, bad) in [
            ("version", json!(2)),
            ("density", json!(3)),
            ("trust", json!(true)),
            (
                "keyboard",
                json!({"version":1,"scheme":"default","bindings":{"a":["F5"],"b":["F5"]}}),
            ),
        ] {
            let mut profile = base.clone();
            profile[field] = bad;
            fs::write(dir.path().join(EXPORT), profile.to_string())?;
            assert!(transact(&path, "windowImport", "").is_err(), "accepted {field}");
        }
        let mut profile = base.clone();
        profile["layout"]["menus"] = json!({"version":1,"command":"not an action identifier"});
        assert!(
            transact(&path, "windowApply", &json!({"before":base,"next":profile}).to_string())
                .is_err(),
            "invalid menu applied"
        );
        hics_fm_test_fs::assert_absent!(&path);
        let original =
            format!("version=1\n#{}", "a".repeat(usize::try_from(MAX_CONFIG_BYTES)? - 14));
        fs::write(&path, &original)?;
        let request = json!({"before":base,"name":"Sample"});
        assert!(
            transact(&path, "windowSave", &request.to_string()).is_err(),
            "oversize write accepted"
        );
        assert_eq!(fs::read_to_string(&path)?, original, "failed write lost original");
        Ok(())
    }

    #[test]
    fn failed_publication_keeps_current_previous_and_named_together() -> ResultTest {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("config.toml");
        let base = run(&path, "windowRead", Value::Null)?["current"].clone();
        let mut first = base.clone();
        first["layout"]["conflicts"] = json!(2);
        run(&path, "windowApply", json!({"before":base,"next":first}))?;
        let snapshot = run(&path, "windowSave", json!({"before":first,"name":"First"}))?;
        let bytes = fs::read(&path)?;
        let change = json!({"before":first,"next":base});
        let mut reached = false;
        let result = transact_checked(&path, "windowUndo", &change.to_string(), || {
            reached = true;
            Err(io::Error::from(io::ErrorKind::StorageFull))
        });
        assert!(
            reached && matches!(result,Err(error) if error.code == "io"),
            "publication error was hidden"
        );
        assert_eq!(fs::read(&path)?, bytes, "changed the original before publication");
        assert_eq!(run(&path, "windowRead", Value::Null)?, snapshot, "lost the previous profile");
        assert_eq!(fs::read_dir(temp.path())?.count(), 1, "leaked temporary file");
        Ok(())
    }
}
