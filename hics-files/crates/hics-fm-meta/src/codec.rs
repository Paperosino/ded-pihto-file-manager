//! On-disk formats are defined here, including both independent rating scales.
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
fn tags(raw: &str) -> Vec<String> {
    let mut tag = String::new();
    let mut found = BTreeSet::new();
    let mut list = Vec::new();
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            ',' => {
                let name = tag.trim();
                if !name.is_empty() && found.insert(key(name)) {
                    list.push(name.to_owned());
                }
                tag.clear();
            },
            '\\' if matches!(chars.peek(), Some(',' | '\\')) => {
                if let Some(next) = chars.next() {
                    tag.push(next);
                }
            },
            _ => tag.push(c),
        }
    }
    let name = tag.trim();
    if !name.is_empty() && found.insert(key(name)) {
        list.push(name.to_owned());
    }
    list
}
fn update_tags(text: &str, tag: &str, add: bool) -> Result<String> {
    if tag.is_empty()
        || tag.len() > 64
        || tag.trim() != tag
        || tag.chars().any(char::is_control)
        // Existing escaped labels may be removed as one exact label. SRC-069
        // still disallows creating new labels containing commas.
        || (add && tag.contains(','))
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
    let encoded = list
        .iter()
        .map(|t| t.replace('\\', "\\\\").replace(',', "\\,"))
        .collect::<Vec<_>>()
        .join(",");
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
fn fields(text: &str) -> Result<BTreeMap<String, String>> {
    if text.len() > 8192 {
        return Err(Invalid("fields exceed 8 KiB"));
    }
    let map: BTreeMap<String, String> =
        serde_json::from_str(text).map_err(|_| Invalid("expected a JSON object of strings"))?;
    if map.keys().any(|k| {
        k.is_empty()
            || k.len() > 64
            || !k
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_.-".contains(&b))
    }) {
        return Err(Invalid("invalid field key"));
    }
    Ok(map)
}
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
    fn escaped_import_preserves_spelling_and_collapses_normalized_duplicates() -> Result<()> {
        let text = r"One\,Two,three\\four,Ёж";
        let result = update_tags(text, "е\u{308}ж", true)?;
        assert_eq!(result, text, "NFC duplicate should retain the original form");
        assert_eq!(
            tags(text),
            ["One,Two", "three\\four", "Ёж"],
            "decode escaped comma and backslash"
        );
        Ok(())
    }
}
