//! Presets contain references and narrowing filters only. Never persist consent.
use super::{request_save, runtime_store};
use hics_fm_api::unstable::actions::ActionFilter;
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Preset {
    pub(crate) name: String,
    pub(crate) plugin: String,
    pub(crate) action: String,
    pub(crate) filter: ActionFilter,
}
impl Preset {
    pub(crate) fn parse(text: &str) -> Option<Self> {
        if text.len() > 4096 {
            return None;
        }
        serde_json::from_str::<Self>(text).ok().filter(Self::valid)
    }
    fn valid(&self) -> bool {
        let identifier = |s: &str| {
            !s.is_empty()
                && s.len() <= 128
                && s.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        };
        !self.name.trim().is_empty()
            && self.name.len() <= 256
            && !self.name.contains(char::is_control)
            && identifier(&self.plugin)
            && identifier(&self.action)
            && self.filter.valid()
    }
}

pub(super) fn valid(value: &Value) -> bool {
    let Some(rows) = value.as_array() else { return false };
    if rows.len() > 64 || value.to_string().len() > 65536 {
        return false;
    }
    let mut names = BTreeSet::new();
    rows.iter().all(|v| {
        Preset::parse(&v.to_string()).is_some_and(|p| names.insert(p.name.trim().to_owned()))
    })
}

pub(crate) fn load() -> String {
    let store = runtime_store().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    store.session.action_presets.to_string()
}

pub(crate) fn save(text: &str) -> bool {
    if text.len() > 65536 {
        return false;
    }
    let Ok(value) = serde_json::from_str::<Value>(text) else { return false };
    if !valid(&value) {
        return false;
    }
    let mut store = runtime_store().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if store.session.action_presets != value {
        store.session.action_presets = value;
        request_save();
    }
    true
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    #[test]
    fn only_filters_survive_import() {
        let mut item = json!({"name":"Names","plugin":"org.hics.filename","action":"basename","filter":{"mime":"text/*","minimum":1,"maximum":2}});
        assert!(super::valid(&json!([item])), "reference rejected");
        assert!(!super::valid(&json!([item, item])), "duplicate names");
        for key in ["enabled", "permissions", "argv", "program", "signature"] {
            let mut bad = item.clone();
            bad[key] = json!(true);
            assert!(!super::valid(&json!([bad])), "unexpected authority");
        }
        item["filter"]["maximum"] = json!(0);
        assert!(!super::valid(&json!([item])), "empty range");
    }
}
