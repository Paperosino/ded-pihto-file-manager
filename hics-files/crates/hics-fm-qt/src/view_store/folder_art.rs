//! Local profile references. Covers are direct children, never arbitrary URLs.
use super::{request_save, runtime_store};
use hics_fm_core::Uri;
use serde_json::Value;

pub(super) fn valid(value: &Value) -> bool {
    let Some(map) = value.as_object() else { return false };
    map.len() <= 256
        && value.to_string().len() <= 65536
        && map.iter().all(|(key, art)| {
            let Some([color, icon, image]) = art.as_array().map(Vec::as_slice) else {
                return false;
            };
            let Some(cover) = image.as_str() else { return false };
            let local = |s: &str| {
                s.starts_with("file:///") && Uri::parse(s).is_ok_and(|uri| uri.as_str() == s)
            };
            local(key)
                && matches!(color.as_u64(), Some(0..=3))
                && matches!(icon.as_u64(), Some(0..=2))
                && (cover.is_empty()
                    || (local(cover)
                        && cover.rsplit_once('/').is_some_and(|(dir, name)| {
                            dir == key.trim_end_matches('/')
                                && !name.is_empty()
                                && name.rsplit_once('.').is_some_and(|(_, ext)| {
                                    matches!(
                                        ext.to_ascii_lowercase().as_str(),
                                        "png" | "jpg" | "jpeg" | "bmp" | "gif" | "webp"
                                    )
                                })
                        })))
        })
}

pub(crate) fn load() -> String {
    let store = runtime_store().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    store.session.folder_art.to_string()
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
    if store.session.folder_art != value {
        store.session.folder_art = value;
        request_save();
    }
    true
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    #[test]
    fn bounded_direct_local_images_only() {
        for path in ["", "file:///a/1%20a.JPG"] {
            assert!(super::valid(&json!({"file:///a":[1,2,path]})), "valid {path}");
        }
        for path in [
            "file:///ab/p.png",
            "file:///a/sub/a.png",
            "file:///a/x.sh",
            "https://a/b.png",
            "file:///a/../a.png",
        ] {
            assert!(!super::valid(&json!({"file:///a":[1,2,path]})), "unsafe {path}");
        }
        assert!(!super::valid(&json!({"file:///a":[1,3,""]})), "unknown icon");
    }
}
