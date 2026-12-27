//! Bounded, lossless transport for the selection captured when opening Copy To.
use hics_fm_core::{ClipboardEffect, FileClipboard, Uri};
use hics_fm_vfs::LocalIdentity;
use serde_json::value::RawValue;
#[cfg(test)]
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
        return Err(crate::model::message("source_limit", &[]).to_string());
    }
    // Stream directly into one buffer. Decimal strings keep 64-bit values exact in Qt.
    #[derive(serde::Serialize)]
    struct Record<'a> {
        identity: Option<Identity>,
        uri: &'a str,
    }
    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Identity {
        birth: Option<Birth>,
        device_major: u32,
        device_minor: u32,
        inode: String,
        mount: Option<String>,
    }
    #[derive(serde::Serialize)]
    struct Birth {
        nsec: u32,
        sec: String,
    }
    let mut output = Vec::with_capacity(2 + sources.len() * 128);
    output.push(b'[');
    for (index, source) in sources.iter().enumerate() {
        if index > 0 {
            output.push(b',');
        }
        let identity = source.expected.map(|id| Identity {
            birth: id.birth.map(|(sec, nsec)| Birth { sec: sec.to_string(), nsec }),
            device_major: id.device_major,
            device_minor: id.device_minor,
            inode: id.inode.to_string(),
            mount: id.mount_id.map(|mount| mount.to_string()),
        });
        serde_json::to_writer(&mut output, &Record { identity, uri: source.uri.as_str() })
            .map_err(|_| crate::model::message("source_save", &[]).to_string())?;
        if output.len() >= MAX_BYTES {
            return Err(crate::model::message("source_size", &[]).to_string());
        }
    }
    output.push(b']');
    String::from_utf8(output).map_err(|_| crate::model::message("source_save", &[]).to_string())
}
fn schema(object: &BTreeMap<String, Box<RawValue>>, fields: &[&str]) -> Result<(), String> {
    if object.len() != fields.len() || fields.iter().any(|field| !object.contains_key(*field)) {
        return Err(crate::model::message("source_fields", &[]).to_string());
    }
    Ok(())
}
fn field_value<'a>(
    object: &'a BTreeMap<String, Box<RawValue>>,
    key: &str,
) -> Result<&'a RawValue, String> {
    object
        .get(key)
        .map(Box::as_ref)
        .ok_or_else(|| crate::model::message("source_fields", &[]).to_string())
}
fn unsigned(value: &RawValue) -> Result<u64, String> {
    let text: String = serde_json::from_str(value.get())
        .map_err(|_| crate::model::message("source_decimal", &[]).to_string())?;
    if text.is_empty() || text.len() > 20 || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(crate::model::message("source_id", &[]).to_string());
    }
    text.parse().map_err(|_| crate::model::message("source_id_range", &[]).to_string())
}
fn identity(value: &RawValue) -> Result<Option<LocalIdentity>, String> {
    if value.get() == "null" {
        return Ok(None);
    }
    let object: BTreeMap<String, Box<RawValue>> = serde_json::from_str(value.get())
        .map_err(|_| crate::model::message("source_identity_invalid", &[]).to_string())?;
    schema(&object, &["deviceMajor", "deviceMinor", "inode", "mount", "birth"])?;
    let device = |field: &str| {
        serde_json::from_str::<u32>(field_value(&object, field)?.get())
            .map_err(|_| crate::model::message("source_device", &[]).to_string())
    };
    let mount_id = if field_value(&object, "mount")?.get() == "null" {
        None
    } else {
        Some(unsigned(field_value(&object, "mount")?)?)
    };
    let birth = if field_value(&object, "birth")?.get() == "null" {
        None
    } else {
        let birth: BTreeMap<String, Box<RawValue>> =
            serde_json::from_str(field_value(&object, "birth")?.get())
                .map_err(|_| crate::model::message("source_birth", &[]).to_string())?;
        schema(&birth, &["sec", "nsec"])?;
        let text: String = serde_json::from_str(field_value(&birth, "sec")?.get())
            .map_err(|_| crate::model::message("source_seconds", &[]).to_string())?;
        if text.is_empty() || text.len() > 20 {
            return Err(crate::model::message("source_seconds", &[]).to_string());
        }
        let sec = text
            .parse::<i64>()
            .map_err(|_| crate::model::message("source_seconds_range", &[]).to_string())?;
        let nsec = serde_json::from_str::<u32>(field_value(&birth, "nsec")?.get())
            .ok()
            .filter(|nsec| *nsec < 1_000_000_000)
            .ok_or_else(|| crate::model::message("source_nanos", &[]).to_string())?;
        Some((sec, nsec))
    };
    Ok(Some(LocalIdentity {
        device_major: device("deviceMajor")?,
        device_minor: device("deviceMinor")?,
        inode: unsigned(field_value(&object, "inode")?)?,
        mount_id,
        birth,
    }))
}
pub(crate) fn decode(text: &str) -> Result<Vec<Source>, String> {
    decode_selection(text, false)
}
pub(super) fn decode_selection(text: &str, documents: bool) -> Result<Vec<Source>, String> {
    if text.len() > MAX_BYTES {
        return Err(crate::model::message("source_size", &[]).to_string());
    }
    // Raw object fields keep serde_json's private RawValue marker ordinary input.
    let values: Vec<BTreeMap<String, Box<RawValue>>> = serde_json::from_str(text)
        .map_err(|_| crate::model::message("source_snapshot", &[]).to_string())?;
    if values.is_empty() || values.len() > MAX_ITEMS {
        return Err(crate::model::message("source_count", &[]).to_string());
    }
    let mut expected = BTreeMap::new();
    let mut uris = Vec::with_capacity(values.len());
    for record in values {
        schema(&record, &["uri", "identity"])?;
        let uri_text: String = serde_json::from_str(field_value(&record, "uri")?.get())
            .map_err(|_| crate::model::message("source_uri", &[]).to_string())?;
        let uri = hics_fm_vfs::transfer_uri(&uri_text)
            .map_err(|_| crate::model::message("source_uri", &[]).to_string())?;
        let captured = identity(field_value(&record, "identity")?)?;
        if let Some(previous) = expected.insert(uri.to_string(), captured) {
            if previous != captured {
                return Err(crate::model::message("source_conflict", &[]).to_string());
            }
        }
        uris.push(uri);
    }
    // Only the internal Copy To route may accept an observed Documents selection.
    // The worker must pin the whole selection before entering the operation engine.
    if documents && uris.iter().any(hics_fm_core::is_document_portal_uri) {
        if uris.len() > 32
            || expected.len() != uris.len()
            || uris.iter().any(|u| {
                !hics_fm_core::is_document_portal_uri(u)
                    || expected.get(u.as_str()).is_none_or(Option::is_none)
                    || u.local_bytes().split(|b| *b == b'/').any(|p| p == b"..")
            })
        {
            return Err(crate::model::message("document_selection", &[]).to_string());
        }
        return uris
            .into_iter()
            .map(|uri| {
                expected
                    .get(uri.as_str())
                    .copied()
                    .map(|expected| Source { expected, uri })
                    .ok_or_else(|| crate::model::message("source_fields", &[]).to_string())
            })
            .collect();
    }
    let uris = FileClipboard::from_uris(uris, ClipboardEffect::Copy)
        .map_err(|error| error.to_string())?
        .uris;
    uris.into_iter()
        .map(|uri| {
            expected
                .get(uri.as_str())
                .copied()
                .map(|expected| Source { expected, uri })
                .ok_or_else(|| crate::model::message("source_fields", &[]).to_string())
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn large_selection_preserves_wire_identity_and_order() -> Result<(), String> {
        let mut items = Vec::new();
        for index in 0..5000 {
            items.push(Source {
                uri: Uri::parse(&format!("file:///item-{index}")).map_err(|e| e.to_string())?,
                expected: (index != 1).then_some(LocalIdentity {
                    device_major: 1,
                    device_minor: 2,
                    inode: u64::MAX - index,
                    mount_id: Some(u64::MAX),
                    birth: Some((i64::MIN, 999_999_999)),
                }),
            });
        }
        let encoded = encode(&items)?;
        let records: Vec<Value> = serde_json::from_str(&encoded).map_err(|e| e.to_string())?;
        assert_eq!(
            records.first(),
            Some(&json!({"uri":"file:///item-0","identity":{
                "deviceMajor":1,"deviceMinor":2,"inode":"18446744073709551615",
                "mount":"18446744073709551615","birth":{"sec":"-9223372036854775808","nsec":999_999_999}
            }}))
        );
        assert_eq!(records.get(1), Some(&json!({"uri":"file:///item-1","identity":null})));
        assert_eq!(decode(&encoded)?, items);
        Ok(())
    }
    #[test]
    fn documents_require_internal_identity_and_a_bounded_homogeneous_selection()
    -> Result<(), String> {
        let mut items = Vec::new();
        for i in 0..33 {
            items.push(Source {
                uri: Uri::parse(&format!("file:///run/user/1000/doc/grant/{i}"))
                    .map_err(|e| e.to_string())?,
                expected: Some(LocalIdentity {
                    device_major: 1,
                    device_minor: 2,
                    inode: i,
                    mount_id: None,
                    birth: None,
                }),
            });
        }
        let valid = encode(&items[..32])?;
        assert!(decode(&valid).is_err(), "external transfer accepted a document path");
        assert_eq!(decode_selection(&valid, true)?, items[..32]);
        assert!(
            decode_selection(&encode(&items)?, true).is_err(),
            "accepted more than 32 portal documents"
        );
        let mut pair = vec![items[0].clone(), items[0].clone()];
        assert!(
            decode_selection(&encode(&pair)?, true).is_err(),
            "accepted duplicate portal documents"
        );
        pair[1].uri = Uri::parse("file:///ordinary").map_err(|e| e.to_string())?;
        assert!(
            decode_selection(&encode(&pair)?, true).is_err(),
            "mixed local and document sources"
        );
        items[0].expected = None;
        assert!(
            decode_selection(&encode(&items[..1])?, true).is_err(),
            "accepted document without an observed identity"
        );
        Ok(())
    }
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
        assert!(
            encoded.contains(&format!("\"{}\"", u64::MAX)),
            "u64 maximum not encoded as a decimal string"
        );
        let missing = Source {
            uri: Uri::parse("file:///missing").map_err(|error| error.to_string())?,
            expected: None,
        };
        assert_eq!(decode(&encode(&[missing.clone()])?)?, vec![missing]);
        Ok(())
    }
    #[test]
    fn private_raw_value_wrappers_do_not_substitute_wire_objects() -> Result<(), String> {
        let birth = json!({"sec":"0","nsec":1});
        let identity =
            json!({"deviceMajor":1,"deviceMinor":2,"inode":"3","mount":null,"birth":birth});
        let record = json!({"uri":"file:///a","identity":identity});
        let wrap = |value: &Value| json!({"$serde_json::private::RawValue":value.to_string()});
        let valid = json!([record]);
        assert!(decode(&valid.to_string()).is_ok(), "valid copy selection rejected: {valid}");
        let mut wrapped_identity = record.clone();
        wrapped_identity["identity"] = wrap(&identity);
        let mut wrapped_birth = record.clone();
        wrapped_birth["identity"]["birth"] = wrap(&birth);
        for invalid in [
            wrap(&valid),
            json!([wrap(&record)]),
            json!([wrapped_identity]),
            json!([wrapped_birth]),
        ] {
            assert!(decode(&invalid.to_string()).is_err(), "accepted {invalid}");
        }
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
            assert!(
                decode(&invalid.to_string()).is_err(),
                "malformed copy selection accepted: {invalid}"
            );
        }
        for field in ["mount", "birth"] {
            let mut invalid = base.clone();
            invalid[0]["identity"].as_object_mut().ok_or("identity")?.remove(field);
            assert!(decode(&invalid.to_string()).is_err(), "invalid identity accepted: {invalid}");
        }
        let mut conflict = base.clone();
        let mut other = base[0].clone();
        other["identity"] = Value::Null;
        conflict.as_array_mut().ok_or("array")?.push(other);
        assert!(
            decode(&conflict.to_string()).is_err(),
            "conflicting source selection accepted: {conflict}"
        );
        for text in [
            "[]",
            "{}",
            "[\"file:///a\"]",
            "[{\"uri\":\"file:///a\"}]",
            "[{\"uri\":\"file:///../a\",\"identity\":null}]",
        ] {
            assert!(decode(text).is_err(), "invalid source document accepted: {text:?}");
        }
        assert!(
            decode(&"x".repeat(MAX_BYTES + 1)).is_err(),
            "oversized selection decoded beyond {MAX_BYTES} bytes"
        );
        let large = Source {
            uri: Uri::parse(&format!("file:///{}", "a".repeat(500)))
                .map_err(|error| error.to_string())?,
            expected: None,
        };
        assert!(
            encode(&vec![large; MAX_ITEMS]).is_err(),
            "encoder bypassed byte cap for {MAX_ITEMS} large sources"
        );
        let too_many = serde_json::to_string(&vec![base[0].clone(); MAX_ITEMS + 1])
            .map_err(|error| error.to_string())?;
        assert!(decode(&too_many).is_err(), "decoder accepted more than {MAX_ITEMS} sources");
        Ok(())
    }
}
