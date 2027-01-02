//! Read-modify-write transformations. No filesystem access or intermediate publication.
use super::{Invalid, Result, edit, fields, key, limit, rating, tags, update_tags};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn target(action: &str) -> &str {
    match action {
        "tag-add" | "tag-remove" | "tags-add" | "tags-remove" | "tag-move" | "tags-set" => "tags",
        "field-create" | "field-update" | "field-remove" | "field-rename" | "fields-merge" => {
            "fields"
        },
        "rating-adjust" => "rating",
        "xdg-rating-adjust" => "xdg-rating",
        "comment-append" => "comment",
        "xdg-comment-append" => "xdg-comment",
        _ => action,
    }
}

fn pair(value: &str) -> Result<[String; 2]> {
    serde_json::from_str(value).map_err(|_| Invalid("expected JSON pair of strings"))
}

fn patch_fields(action: &str, value: &str, old: Option<&str>) -> Result<String> {
    let mut map = old.map(fields).transpose()?.unwrap_or_default();
    match action {
        "field-create" | "field-update" => {
            let [name, text] = pair(value)?;
            if map.contains_key(&name) != (action == "field-update") {
                return Err(Invalid("field already exists or update target is missing"));
            }
            map.insert(name, text);
        },
        "field-remove" => {
            map.remove(value).ok_or(Invalid("field not found"))?;
        },
        "field-rename" => {
            let [from, to] = pair(value)?;
            if map.contains_key(&to) {
                return Err(Invalid("field destination exists"));
            }
            let text = map.remove(&from).ok_or(Invalid("field not found"))?;
            map.insert(to, text);
        },
        "fields-merge" => {
            let additions = fields(value)?;
            if additions.is_empty() || additions.keys().any(|k| map.contains_key(k)) {
                return Err(Invalid("empty merge or field collision"));
            }
            map.extend(additions);
        },
        _ => return Err(Invalid("unknown field action")),
    }
    let encoded = serde_json::to_string(&map).map_err(|_| Invalid("cannot encode fields"))?;
    edit("fields", &encoded, "")
}

fn patch_tags(action: &str, value: &str, old: &str) -> Result<String> {
    if action != "tags-set" && (old.len() > 4096 || tags(old).join(",") != old) {
        return Err(Invalid("noncanonical existing tags require explicit replacement"));
    }
    if action == "tag-move" {
        let [from, to] = pair(value)?;
        update_tags("", &from, true)?;
        update_tags("", &to, true)?;
        let mut list = tags(old);
        let source = key(&from);
        let destination = key(&to);
        if source != destination && list.iter().any(|tag| key(tag) == destination) {
            return Err(Invalid("tag destination exists"));
        }
        let entry =
            list.iter_mut().find(|tag| key(tag) == source).ok_or(Invalid("tag not found"))?;
        *entry = to;
        return super::encode_tags(&list);
    }
    let names: Vec<String> =
        serde_json::from_str(value).map_err(|_| Invalid("expected JSON tag list"))?;
    if names.len() > 64 || (names.is_empty() && action != "tags-set") {
        return Err(Invalid("invalid tag count"));
    }
    let mut text = if action == "tags-set" { String::new() } else { old.to_owned() };
    let mut seen = BTreeSet::new();
    for name in names {
        if !seen.insert(key(&name)) {
            return Err(Invalid("duplicate tag"));
        }
        text = update_tags(&text, &name, action != "tags-remove")?;
    }
    Ok(text)
}

/// # Errors: returns an error when the operation fails.
pub(crate) fn apply(action: &str, value: &str, old: Option<&str>) -> Result<String> {
    if value.len() > 65536 {
        return Err(Invalid("attribute exceeds 64 KiB"));
    }
    let field = target(action);
    if action == field || matches!(action, "tag-add" | "tag-remove") {
        return edit(action, value, old.unwrap_or_default());
    }
    match field {
        "tags" => patch_tags(action, value, old.unwrap_or_default()),
        "fields" => patch_fields(action, value, old),
        "rating" | "xdg-rating" => {
            let (current, bad) = rating(old.unwrap_or("0"), limit(field));
            let delta = value.parse::<i8>().map_err(|_| Invalid("expected signed rating delta"))?;
            if bad || delta == 0 {
                return Err(Invalid("invalid previous rating or zero adjustment"));
            }
            let next = i16::from(current) + i16::from(delta);
            edit(field, &next.to_string(), "")
        },
        "comment" | "xdg-comment" if !value.is_empty() => {
            edit(field, &format!("{}{value}", old.unwrap_or_default()), "")
        },
        _ => Err(Invalid("invalid metadata patch")),
    }
}

// serde_json's default map deserializer silently keeps the last duplicate.
/// # Errors: returns an error when the operation fails.
pub(super) fn unique_map(text: &str) -> Result<BTreeMap<String, String>> {
    use serde::de::{Deserializer, MapAccess, Visitor};
    struct Unique;
    impl<'de> Visitor<'de> for Unique {
        type Value = BTreeMap<String, String>;
        fn expecting(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            out.write_str("object with distinct string fields")
        }
        fn visit_map<A: MapAccess<'de>>(
            self,
            mut entries: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            let mut map = BTreeMap::new();
            while let Some((name, value)) = entries.next_entry::<String, String>()? {
                if map.insert(name, value).is_some() {
                    return Err(serde::de::Error::custom("duplicate field"));
                }
            }
            Ok(map)
        }
    }
    let mut input = serde_json::Deserializer::from_str(text);
    let map =
        input.deserialize_map(Unique).map_err(|_| Invalid("expected unique string fields"))?;
    input.end().map_err(|_| Invalid("trailing data after fields"))?;
    Ok(map)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_edits_enforce_encoded_budget_and_unique_keys() -> Result<()> {
        let exact = format!(r#"{{"a":"{}"}}"#, "x".repeat(8184));
        assert_eq!(apply("fields", &exact, None)?, exact);
        for bad in [
            r#"{"x":"1","\u0078":"2"}"#,
            r#"{"a":42}"#,
            r#"{"bad key":"x"}"#,
            "{}{}",
            "[]",
            &"x".repeat(9216),
        ] {
            assert!(apply("fields", bad, None).is_err(), "invalid field document accepted");
        }
        assert!(apply("field-create", r#"["b","x"]"#, Some(&exact)).is_err(), "overflow accepted");
        assert!(apply("field-rename", r#"["a","B"]"#, Some(&exact)).is_err(), "bad key accepted");
        Ok(())
    }
}
