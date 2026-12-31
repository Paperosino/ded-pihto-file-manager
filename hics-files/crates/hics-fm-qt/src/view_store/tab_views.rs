//! Portable validation of the optional per-tab display settings.
use super::{canonical_folder_key, request_save, runtime_store, valid_tabs};
type TabSet = (usize, Vec<String>);

// Old profiles have only tabs. A malformed optional extension must never
// discard paths, shift a duplicate's settings or break the rest of the profile.
pub(super) fn validated_views(
    tabs: &Option<TabSet>,
    views: serde_json::Value,
) -> serde_json::Value {
    let (Some((_, paths)), Some(items)) = (tabs, views.as_array()) else {
        return serde_json::Value::Null;
    };
    if items.len() != paths.len()
        || !items.iter().all(|v| {
            v.is_null()
                || (v.as_array().is_some_and(|a| a.len() == 2)
                    && matches!(
                        v.get(0).and_then(|x| x.as_str()),
                        Some("list" | "icons" | "gallery" | "tree" | "columns")
                    )
                    && matches!(v.get(1).and_then(|x| x.as_u64()), Some(0..=4 | 40)))
        })
    {
        return serde_json::Value::Null;
    }
    views
}

#[derive(serde::Deserialize)]
struct Saved(usize, Vec<String>, serde_json::Value, #[serde(default)] Vec<u8>);

// Bit 0 protects against closing. Bit 1 fixes the root independently.
pub(super) fn valid_policies(count: usize, policies: &[u8]) -> bool {
    policies.is_empty() || (policies.len() == count && policies.iter().all(|&value| value <= 3))
}

pub(crate) fn tabs_json() -> String {
    let state = runtime_store().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let session = &state.session;
    serde_json::to_string(
        &session
            .tabs
            .as_ref()
            .map(|(index, paths)| (index, paths, &session.tab_views, &session.tab_policies)),
    )
    .unwrap_or_default()
}

pub(crate) fn remember_tabs(text: &str) {
    if text.len() > 256 * 1024 {
        return;
    }
    let Ok(Saved(active, paths, views, policies)) = serde_json::from_str(text) else {
        return;
    };
    if !valid_policies(paths.len(), &policies) {
        return;
    }
    let tabs = if paths.len() == 1
        && policies.first().copied().unwrap_or_default() == 0
        && active == 0
        && paths.first().is_some_and(|p| canonical_folder_key(p).is_some())
    {
        None
    } else if let Some(set) = valid_tabs((active, paths)) {
        Some(set)
    } else {
        return;
    };
    let policies = if tabs.is_some() { policies } else { Vec::new() };
    let views = validated_views(&tabs, views);
    let mut state = runtime_store().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if state.session.tabs != tabs
        || state.session.tab_views != views
        || state.session.tab_policies != policies
    {
        state.session.tab_policies = policies;
        state.session.tabs = tabs;
        state.session.tab_views = views;
        request_save();
    }
}

#[test]
fn independent_policy_bits_and_legacy_session() {
    let Saved(_, paths, _, policies) = serde_json::from_str::<Saved>(r#"[0,["a"],null]"#).unwrap();
    assert!(valid_policies(paths.len(), &policies));
    assert!(valid_policies(4, &[0, 1, 2, 3]));
    assert!(!valid_policies(2, &[1]));
    assert!(!valid_policies(1, &[4]));
}
