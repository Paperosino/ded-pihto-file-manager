//! Window toolbar layouts. Persist identifiers only, never executable actions.
use super::{request_save, runtime_store};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    version: u8,
    #[serde(default)]
    presets: Vec<Preset>,
    compact: bool,
    small: Layout,
    full: Layout,
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Preset {
    name: String,
    compact: bool,
    small: Layout,
    full: Layout,
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Navigation {
    order: Vec<String>,
    hidden: Vec<String>,
    percent: u8,
    rows: u8,
}

impl Navigation {
    fn valid(&self, actions: &[String]) -> bool {
        let keys: BTreeSet<_> = self.order.iter().map(String::as_str).collect();
        let base = [
            "placesButton",
            "backButton",
            "forwardButton",
            "homeButton",
            "upButton",
            "firstLocationTab",
            "navigationPathBar",
        ];
        self.rows <= 2
            && matches!(self.percent, 35 | 39 | 45 | 50)
            && keys.len() == self.order.len()
            && keys.contains("navigationPathBar")
            && base.iter().all(|key| keys.contains(key) != actions.iter().any(|id| id == key))
            && keys.len() <= 96
            && keys.iter().filter(|key| key.starts_with(['|', ':'])).count() <= 4
            && keys.iter().all(|key| {
                if matches!(key.as_bytes(), [b'|' | b':', b'1'..=b'4']) {
                    return true;
                }
                let code = key.strip_prefix('@').unwrap_or(key);
                !actions.iter().any(|id| id == key)
                    && (1..=96).contains(&code.len())
                    && code
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
            })
            && self
                .hidden
                .iter()
                .all(|key| keys.contains(key.as_str()) && key != "navigationPathBar")
            && self.hidden.iter().collect::<BTreeSet<_>>().len() == self.hidden.len()
    }
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Layout {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    navigation: Option<Navigation>,
    labels: bool,
    order: Vec<String>,
    hidden: Vec<String>,
}

impl Layout {
    fn valid(&self) -> bool {
        let Self { labels: _, order, hidden, navigation } = self;
        if !navigation.as_ref().is_none_or(|nav| nav.valid(order)) {
            return false;
        }
        let keys: BTreeSet<_> = order.iter().collect();
        order.len() <= 96
            && keys.len() == order.len()
            && hidden.len() <= keys.len()
            && hidden.iter().collect::<BTreeSet<_>>().len() == hidden.len()
            && hidden.iter().all(|key| keys.contains(key))
            && order.iter().all(|id| {
                let key = id.strip_prefix(['#', '|', '@']).unwrap_or(id);
                (1..=96).contains(&key.len())
                    && key
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
            })
    }
}

pub(crate) fn valid(value: &Value) -> bool {
    serde_json::from_value::<Profile>(value.clone()).is_ok_and(|p| {
        let mut names = BTreeSet::new();
        p.version == 1
            && p.small.valid()
            && p.full.valid()
            && p.presets.len() <= 16
            && p.presets.iter().all(|preset| {
                let name = &preset.name;
                !name.is_empty()
                    && name.trim() == name
                    && name.chars().count() <= 48
                    && !name.chars().any(char::is_control)
                    && names.insert(name)
                    && preset.small.valid()
                    && preset.full.valid()
            })
    })
}

pub(crate) fn load() -> String {
    let store = runtime_store().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    store.session.toolbar.to_string()
}

pub(crate) fn save(text: &str) -> bool {
    if text.len() > 32 * 1024 {
        return false;
    }
    let Ok(value) = serde_json::from_str::<Value>(text) else { return false };
    if !valid(&value) {
        return false;
    }
    let mut store = runtime_store().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if store.session.toolbar != value {
        store.session.toolbar = value;
        request_save();
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn keeps_two_layouts_and_rejects_bad_keys() -> Result<(), Box<dyn std::error::Error>> {
        let mut profile = json!({"version":1,"compact":false,"small":{"labels":false,"order":[],"hidden":[]},"full":{"labels":true,"order":["#edit","copyFilesButton","|1","@paste"],"hidden":["@paste"]}});
        let mut session = super::super::Session { toolbar: profile.clone(), ..Default::default() };
        session = serde_json::from_slice(&serde_json::to_vec(&session)?)?;
        session.validate();
        assert_eq!(session.toolbar, profile, "both profiles survive session loading");
        for bad in [
            json!(["@paste", "@paste"]),
            json!(["@paste", "../../file"]),
            json!([""]),
            json!(["|"]),
            json!([]),
        ] {
            profile["full"]["order"] = bad;
            assert!(!valid(&profile), "bad toolbar should not be applied");
        }
        Ok(())
    }
}
