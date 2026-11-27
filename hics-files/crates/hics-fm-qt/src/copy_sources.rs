//! Bounded, lossless transport for the selection captured when opening Copy To.
use hics_fm_core::{ClipboardEffect, FileClipboard, Uri};
use hics_fm_vfs::LocalIdentity;
use serde_json::{Value, json};
use std::collections::BTreeMap;
pub(crate) const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_ITEMS: usize = 10_000;
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Source {
    pub(crate) uri: Uri,
    pub(crate) expected: Option<LocalIdentity>,
}
pub(crate) fn encode(sources: &[Source]) -> Result<String, String> {
    if sources.len() > MAX_ITEMS {
        return Err("Слишком много источников.".into());
    }
    let mut output = String::from("[");
    for (index, source) in sources.iter().enumerate() {
        let identity=source.expected.map(|id|json!({"deviceMajor":id.device_major,"deviceMinor":id.device_minor,"inode":id.inode.to_string(),"mount":id.mount_id.map(|value|value.to_string()),"birth":id.birth.map(|(sec,nsec)|json!({"sec":sec.to_string(),"nsec":nsec}))}));
        let record =
            serde_json::to_string(&json!({"uri":source.uri.to_string(),"identity":identity}))
                .map_err(|_| "Не удалось сохранить выделение.")?;
        if output.len() + record.len() + usize::from(index > 0) + 1 > MAX_BYTES {
            return Err("Снимок выделения слишком велик.".into());
        }
        if index > 0 {
            output.push(',');
        }
        output.push_str(&record);
    }
    output.push(']');
    Ok(output)
}
fn schema(object: &serde_json::Map<String, Value>, fields: &[&str]) -> Result<(), String> {
    if object.len() != fields.len() || fields.iter().any(|field| !object.contains_key(*field)) {
        return Err("Некорректные поля снимка источника.".into());
    }
    Ok(())
}
fn unsigned(value: &Value) -> Result<u64, String> {
    let text = value.as_str().ok_or("Идентификатор должен быть десятичной строкой.")?;
    if text.is_empty() || text.len() > 20 || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("Некорректный идентификатор.".into());
    }
    text.parse().map_err(|_| "Идентификатор вне диапазона.".into())
}
fn identity(value: &Value) -> Result<Option<LocalIdentity>, String> {
    if value.is_null() {
        return Ok(None);
    }
    let object = value.as_object().ok_or("Некорректная идентичность источника.")?;
    schema(object, &["deviceMajor", "deviceMinor", "inode", "mount", "birth"])?;
    let device = |field| {
        object[field]
            .as_u64()
            .and_then(|value| u32::try_from(value).ok())
            .ok_or_else(|| "Некорректное устройство источника.".to_string())
    };
    let mount_id = if object["mount"].is_null() { None } else { Some(unsigned(&object["mount"])?) };
    let birth = if object["birth"].is_null() {
        None
    } else {
        let birth = object["birth"].as_object().ok_or("Некорректное время создания.")?;
        schema(birth, &["sec", "nsec"])?;
        let sec = birth["sec"]
            .as_str()
            .filter(|text| !text.is_empty() && text.len() <= 20)
            .ok_or("Некорректные секунды создания.")?
            .parse::<i64>()
            .map_err(|_| "Секунды создания вне диапазона.")?;
        let nsec = birth["nsec"]
            .as_u64()
            .filter(|nsec| *nsec < 1_000_000_000)
            .and_then(|nsec| u32::try_from(nsec).ok())
            .ok_or("Наносекунды создания вне диапазона.")?;
        Some((sec, nsec))
    };
    Ok(Some(LocalIdentity {
        device_major: device("deviceMajor")?,
        device_minor: device("deviceMinor")?,
        inode: unsigned(&object["inode"])?,
        mount_id,
        birth,
    }))
}
pub(crate) fn decode(text: &str) -> Result<Vec<Source>, String> {
    if text.len() > MAX_BYTES {
        return Err("Снимок выделения слишком велик.".into());
    }
    let value: Value = serde_json::from_str(text).map_err(|_| "Некорректный снимок выделения.")?;
    let values = value
        .as_array()
        .filter(|values| !values.is_empty() && values.len() <= MAX_ITEMS)
        .ok_or("Недопустимое число источников.")?;
    let mut expected = BTreeMap::new();
    let mut uris = Vec::with_capacity(values.len());
    for value in values {
        let record = value.as_object().ok_or("Нужен снимок источника, а не только его путь.")?;
        schema(record, &["uri", "identity"])?;
        let uri = Uri::parse(record["uri"].as_str().ok_or("Некорректный URI источника.")?)
            .map_err(|_| "Некорректный URI источника.")?;
        let captured = identity(&record["identity"])?;
        if let Some(previous) = expected.insert(uri.to_string(), captured) {
            if previous != captured {
                return Err("Противоречивые снимки одного источника.".into());
            }
        }
        uris.push(uri);
    }
    let uris = FileClipboard::from_uris(uris, ClipboardEffect::Copy)
        .map_err(|error| error.to_string())?
        .uris;
    Ok(uris.into_iter().map(|uri| Source { expected: expected[uri.as_str()], uri }).collect())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn raw_uris_large_integer_identity_and_missing_observations_roundtrip() -> Result<(), String> {
        let source = Source {
            uri: Uri::from_absolute_bytes(b"/raw-\xff\n").map_err(|error| error.to_string())?,
            expected: Some(LocalIdentity {
                device_major: u32::MAX,
                device_minor: 0,
                inode: u64::MAX,
                mount_id: Some(u64::MAX),
                birth: Some((i64::MIN, 999_999_999)),
            }),
        };
        let encoded = encode(&[source.clone(), source.clone()])?;
        let parsed = decode(&encoded)?;
        assert_eq!(parsed, vec![source]);
        assert!(encoded.contains(&format!("\"{}\"", u64::MAX)));
        let missing = Source {
            uri: Uri::parse("file:///missing").map_err(|error| error.to_string())?,
            expected: None,
        };
        assert_eq!(decode(&encode(&[missing.clone()])?)?, vec![missing]);
        Ok(())
    }
    #[test]
    fn malformed_or_conflicting_records_do_not_downgrade_to_unguarded_paths() -> Result<(), String>
    {
        let source = Source {
            uri: Uri::parse("file:///a").map_err(|error| error.to_string())?,
            expected: Some(LocalIdentity {
                device_major: 1,
                device_minor: 2,
                inode: 3,
                mount_id: None,
                birth: None,
            }),
        };
        let base: Value =
            serde_json::from_str(&encode(&[source])?).map_err(|error| error.to_string())?;
        for (field, value) in [
            ("inode", json!(3)),
            ("inode", json!("18446744073709551616")),
            ("mount", json!(false)),
            ("deviceMajor", json!(u64::MAX)),
            ("birth", json!({"sec":"0","nsec":1_000_000_000})),
        ] {
            let mut invalid = base.clone();
            invalid[0]["identity"][field] = value;
            assert!(decode(&invalid.to_string()).is_err());
        }
        let mut conflict = base.clone();
        let mut other = base[0].clone();
        other["identity"] = Value::Null;
        conflict.as_array_mut().ok_or("array")?.push(other);
        assert!(decode(&conflict.to_string()).is_err());
        for text in [
            "[]",
            "{}",
            "[\"file:///a\"]",
            "[{\"uri\":\"file:///a\"}]",
            "[{\"uri\":\"file:///../a\",\"identity\":null}]",
        ] {
            assert!(decode(text).is_err());
        }
        assert!(decode(&"x".repeat(MAX_BYTES + 1)).is_err());
        let large = Source {
            uri: Uri::parse(&format!("file:///{}", "a".repeat(500)))
                .map_err(|error| error.to_string())?,
            expected: None,
        };
        assert!(encode(&vec![large; MAX_ITEMS]).is_err());
        let too_many = serde_json::to_string(&vec![base[0].clone(); MAX_ITEMS + 1])
            .map_err(|error| error.to_string())?;
        assert!(decode(&too_many).is_err());
        Ok(())
    }
}
