//! Portable validation of the optional per-tab display settings.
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
