//! Preserve each unknown JSON value verbatim, including numeric lexemes and
//! keys resembling serde's internal tags. Only the JSON decoder determines
//! value boundaries. No arbitrary string may enter the output as raw JSON.
use super::invalid;
use serde::de::IgnoredAny;
use std::io;

#[cfg(test)]
thread_local! {
    pub(super) static OBJECT_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(super) type JsonObject = std::collections::BTreeMap<String, Fragment>;

#[derive(Clone)]
pub(super) struct Fragment(String);

impl Fragment {
    pub(super) fn get(&self) -> &str {
        &self.0
    }

    pub(super) fn typed<T: serde::Serialize>(value: &T) -> io::Result<Self> {
        serde_json::to_string(value).map(Self).map_err(invalid)
    }
}

fn trim(text: &str) -> &str {
    text.trim_start_matches([' ', '\n', '\r', '\t'])
}

fn token<'a, T: serde::Deserialize<'a>>(text: &mut &'a str) -> io::Result<(T, &'a str)> {
    let source = trim(text);
    let mut decoder = serde_json::Deserializer::from_str(source).into_iter::<T>();
    let value = decoder.next().ok_or_else(|| invalid("missing JSON token"))?.map_err(invalid)?;
    let (raw, rest) = source.split_at(decoder.byte_offset());
    *text = trim(rest);
    Ok((value, raw))
}

pub(super) fn object(text: &str) -> io::Result<JsonObject> {
    #[cfg(test)]
    OBJECT_READS.set(OBJECT_READS.get() + 1);
    let mut rest = trim(text).strip_prefix('{').ok_or_else(|| invalid("expected object"))?;
    rest = trim(rest);
    let mut result = JsonObject::new();
    if !rest.starts_with('}') {
        loop {
            let (key, _) = token::<String>(&mut rest)?;
            rest = rest.strip_prefix(':').ok_or_else(|| invalid("missing colon"))?;
            let (_, raw) = token::<IgnoredAny>(&mut rest)?;
            if result.insert(key, Fragment(raw.to_owned())).is_some() {
                return Err(invalid("duplicate object key"));
            }
            let Some(next) = rest.strip_prefix(',') else { break };
            rest = next;
        }
    }
    if rest.strip_prefix('}').is_none_or(|tail| !trim(tail).is_empty()) {
        return Err(invalid("invalid end of object"));
    }
    Ok(result)
}

pub(super) fn raw_object(fields: &JsonObject) -> io::Result<Fragment> {
    let mut text = String::from("{");
    for (index, (key, value)) in fields.iter().enumerate() {
        if index != 0 {
            text.push(',');
        }
        text.push_str(&serde_json::to_string(key).map_err(invalid)?);
        text.push(':');
        text.push_str(value.get());
    }
    text.push('}');
    Ok(Fragment(text))
}

pub(super) fn encode(fields: &JsonObject) -> io::Result<String> {
    Ok(raw_object(fields)?.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_boundaries_and_duplicate_decoded_keys() {
        for text in [
            r#"{"a":1,}"#,
            r#"{"a":1 "b":2}"#,
            r#"{"a":1,"\u0061":2}"#,
            r#"{"a":01}"#,
            r#"{"a":1}{}"#,
            r#"{"a" 0}"#,
            r#"{"a":[1,]}"#,
            r#"{"a":truefalse}"#,
            "{}\u{00a0}",
            r#"{"a":}"#,
        ] {
            assert!(object(text).is_err(), "accepted malformed object {text}");
        }
    }

    #[test]
    fn preserves_opaque_lexemes_even_with_internal_tags() -> io::Result<()> {
        let input = r#"{"a\"b":{"$serde_json::private::RawValue":"broken!", "x":[1e9999, -0.00]}}"#;
        assert_eq!(encode(&object(input)?)?, input);
        Ok(())
    }
}
