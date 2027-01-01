//! Menu preferences describe presentation only. Action availability and dispatch
//! remain with the live registry and the original context menu items.
use super::{request_save, runtime_store};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeSet;

const MAX_BYTES: usize = 64 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    version: u8,
    background: Vec<Entry>,
    file: Vec<Entry>,
    folder: Vec<Entry>,
    mixed: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: String,
    group: String,
    #[serde(rename = "hidden")]
    _hidden: bool,
}

fn valid_layout(entries: &[Entry]) -> bool {
    let mut ids = BTreeSet::new();
    entries.len() <= 96
        && entries.iter().all(|entry| {
            let Entry { id, group, .. } = entry;
            // Visibility is independent of grouping. Hidden items still reserve their ID.
            !id.is_empty()
                && id.len() <= 96
                && id.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
                && ids.insert(id)
                && matches!(group.as_str(), "" | "paste" | "transfer" | "selection" | "more")
        })
}

pub(crate) fn valid(value: &Value) -> bool {
    value.to_string().len() <= MAX_BYTES
        && serde_json::from_value::<Profile>(value.clone()).is_ok_and(|p| {
            p.version == 1
                && [&p.background, &p.file, &p.folder, &p.mixed]
                    .into_iter()
                    .all(|rows| valid_layout(rows))
        })
}

pub(crate) fn load() -> String {
    let store = runtime_store().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    store.session.context_menus.to_string()
}

pub(crate) fn save(text: &str) -> bool {
    if text.len() > MAX_BYTES {
        return false;
    }
    let Ok(value) = serde_json::from_str::<Value>(text) else { return false };
    if !valid(&value) {
        return false;
    }
    let mut store = runtime_store().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if store.session.context_menus != value {
        store.session.context_menus = value;
        request_save();
    }
    true
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn separate_contexts_survive_and_malformed_menus_are_isolated()
    -> Result<(), Box<dyn std::error::Error>> {
        let entry = json!({"id":"copy","group":"transfer","hidden":false});
        let mut profile = json!({"version":1,"background":[],"file":[entry],"folder":[{"id":"copy","group":"","hidden":true}],"mixed":[]});
        let session = super::super::Session {
            context_menus: profile.clone(),
            primary_percent: Some(50),
            ..Default::default()
        };
        let mut loaded: super::super::Session =
            serde_json::from_slice(&serde_json::to_vec(&session)?)?;
        loaded.validate();
        assert_eq!(loaded.context_menus, profile, "layouts remain independent");
        for bad in [
            json!([entry, entry]),
            json!([{"id":"copy","group":"bad","hidden":false}]),
            json!([{"id":"copy","group":"","hidden":true,"exec":"cmd"}]),
            json!([{"id":"../foo","group":"","hidden":true}]),
            json!(vec![entry; 97]),
        ] {
            profile["mixed"] = bad;
            loaded.context_menus = profile.clone();
            loaded.validate();
            assert!(loaded.context_menus.is_null(), "invalid presentation must reset");
            assert_eq!(loaded.primary_percent, Some(50), "other preferences survive");
        }
        Ok(())
    }
}
