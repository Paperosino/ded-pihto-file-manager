//! On-disk formats are defined here, including both independent rating scales.
pub(crate) mod patch;
use crate::{Error::Invalid, Result};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use unicode_normalization::UnicodeNormalization;

pub(crate) const FIELDS: [(&str, &str); 7] = [
    ("tags", "user.xdg.tags"),
    ("rating", "user.hics.rating"),
    ("xdg-rating", "user.xdg.rating"),
    ("comment", "user.hics.comment"),
    ("xdg-comment", "user.xdg.comment"),
    ("color", "user.hics.color"),
    ("fields", "user.hics.fields"),
];
pub(crate) fn key(s: &str) -> String {
    s.nfc().collect::<String>().to_lowercase()
}
pub(crate) fn tags(raw: &str) -> Vec<String> {
    // KFileMetaData 6.32 writes QStringList::join(',') and reads split(',') with
    // no backslash escaping. A backslash is an ordinary tag character, and a
    // comma cannot be part of a tag; this is the real Dolphin on-disk format.
    let mut found = BTreeSet::new();
    raw.split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .filter(|name| found.insert(key(name)))
        .map(str::to_owned)
        .collect()
}
fn update_tags(text: &str, tag: &str, add: bool) -> Result<String> {
    if tag.is_empty()
        || tag.len() > 64
        || tag.trim() != tag
        || tag.chars().any(char::is_control)
        || tag.contains(',')
    {
        return Err(Invalid(
            "expected a nonempty tag up to 64 bytes without commas or surrounding spaces",
        ));
    }
    let mut list = tags(text);
    let id = key(tag);
    if add {
        if !list.iter().any(|t| key(t) == id) {
            list.push(tag.into());
        }
    } else {
        list.retain(|t| key(t) != id);
    }
    encode_tags(&list)
}
fn encode_tags(list: &[String]) -> Result<String> {
    let encoded = list.join(",");
    if list.len() > 64 || encoded.len() > 4096 {
        return Err(Invalid("tag list exceeds 64 tags or 4 KiB"));
    }
    Ok(encoded)
}
fn limit(name: &str) -> u8 {
    if name == "rating" { 5 } else { 10 }
}
fn rating(text: &str, max: u8) -> (u8, bool) {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return (0, true);
    }
    let n = text.parse::<u8>().unwrap_or(u8::MAX);
    (n.min(max), n > max)
}
pub(crate) fn valid_key(k: &str) -> bool {
    !k.is_empty()
        && k.len() <= 64
        && k.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_.-".contains(&b))
}
/// # Errors: returns an error when the operation fails.
pub(crate) fn fields(text: &str) -> Result<BTreeMap<String, String>> {
    if text.len() > 8192 {
        return Err(Invalid("fields exceed 8 KiB"));
    }
    let map = patch::unique_map(text)?;
    if map.keys().any(|k| !valid_key(k)) {
        return Err(Invalid("invalid field key"));
    }
    Ok(map)
}
/// # Errors: returns an error when the operation fails.
pub(crate) fn edit(action: &str, value: &str, old: &str) -> Result<String> {
    if value.len() > 65536 {
        return Err(Invalid("attribute exceeds 64 KiB"));
    }
    match action {
        "tag-add" | "tag-remove" => return update_tags(old, value, action == "tag-add"),
        "rating" | "xdg-rating" => {
            let (n, invalid) = rating(value, limit(action));
            if invalid {
                return Err(Invalid("rating outside allowed range"));
            }
            return Ok(n.to_string());
        },
        "comment" | "xdg-comment" if value.len() <= 4096 && !value.contains(['\n', '\r', '\0']) => {
        },
        "fields" => {
            fields(value)?;
        },
        "color"
            if matches!(
                value,
                "red" | "orange" | "yellow" | "green" | "blue" | "purple" | "grey"
            ) => {},
        _ => return Err(Invalid("invalid metadata field or value")),
    }
    Ok(value.into())
}
pub(crate) fn display(name: &str, raw: &str) -> (Value, bool) {
    match name {
        "tags" => (json!(tags(raw)), false),
        "rating" | "xdg-rating" => {
            let (number, bad) = rating(raw, limit(name));
            (json!(number), bad)
        },
        "fields" => match fields(raw) {
            Ok(map) => (json!(map), false),
            Err(_) => (Value::Null, true),
        },
        _ => (json!(raw), false),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn foreign_ratings_are_bounded_without_wrapping() {
        for n in -65536..=65536 {
            let (actual, bad) = rating(&n.to_string(), 10);
            assert_eq!(i32::from(actual), n.clamp(0, 10), "foreign rating {n} must clamp to 0..10");
            assert_eq!(bad, !(0..=10).contains(&n), "rating warning for {n}");
        }
    }
    #[test]
    fn kde_6_32_tags_keep_backslashes_and_split_commas() -> Result<()> {
        // Raw bytes written by KFileMetaData 6.32 setTags({C\D, C\\D, One, Two}).
        let text = r"C\D,C\\D,One,Two";
        assert_eq!(
            tags(text),
            [r"C\D", r"C\\D", "One", "Two"],
            "KDE backslashes are data, not escapes"
        );
        let result = update_tags(text, "One", false)?;
        assert_eq!(result, r"C\D,C\\D,Two");
        Ok(())
    }
}
