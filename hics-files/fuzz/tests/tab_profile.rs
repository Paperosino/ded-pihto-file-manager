//! Deterministic compatibility cases for the same decoder used by the application.
#[path = "../../crates/hics-fm-qt/src/view_store/tab_views.rs"]
mod tab_views;
use serde_json::{Value, json};
use tab_views::validated_views;

#[test]
fn old_profile_and_duplicate_slots() {
    let tabs = Some((1, vec!["file:///A".into(); 2]));
    for mode in ["list", "icons", "tree", "gallery", "columns"] {
        for zoom in 0..=4 {
            let pair = json!([null, [mode, zoom]]);
            assert_eq!(validated_views(&tabs, pair.clone()), pair);
        }
    }
    for raw in [
        "{}",
        r#"{"tab_views":[["icons",0]]}"#,
        r#"{"tab_views":[null,["tree",5]]}"#,
        r#"{"tab_views":[null,["details",0]]}"#,
        r#"{"tab_views":[["icons",0],null,null]}"#,
    ] {
        let doc: Value = serde_json::from_str(raw).expect("profile fixture");
        assert!(validated_views(&tabs, doc["tab_views"].clone()).is_null(), "accepted {raw}");
    }
    assert!(validated_views(&None, json!([["icons", 2]])).is_null(), "missing tabs accepted");
}
