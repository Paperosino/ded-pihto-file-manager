//! Read-only list properties. Resolve a descriptor without I/O, then read one pinned cell
//! on a bounded worker. No database creation, indexing or image decoding on scroll.
use crate::{codec, file, opened};
use std::{cmp::Ordering, fs::File, os::unix::fs::FileExt};

/// Provider-defined value type. Comparisons use the raw type, never the displayed label.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Value {
    /// Plain text, with controls sanitized on display.
    Text(String),
    /// Integral value without floating point conversion.
    Number(u64),
    /// Width then height, in pixels.
    Dimensions(u32, u32),
}
impl Value {
    /// Bounded single-line label suitable for a plain-text cell.
    #[must_use]
    pub fn format(&self) -> String {
        match self {
            Self::Number(n) => n.to_string(),
            Self::Dimensions(w, h) => format!("{w} × {h}"),
            Self::Text(text) => {
                let mut chars = text.chars();
                let mut label: String = chars
                    .by_ref()
                    .take(256)
                    .map(|c| {
                        if c.is_control()
                            || matches!(c,'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                        {
                            '�'
                        } else {
                            c
                        }
                    })
                    .collect();
                if chars.next().is_some() {
                    label.push('…');
                }
                label
            },
        }
    }
}

/// A compiled-in provider may extend the registry without owning paths or opening files.
pub trait Provider {
    /// Return the alignment class for recognized identifiers.
    fn numeric(&self, id: &str) -> Option<bool>;
    /// Read one cell from the already pinned file. Missing values are distinct from zero.
    fn read(&self, id: &str, file: &File) -> Option<Value>;
}

/// Validated property with its provider. Identifiers are stable across translations.
pub struct PropertyId<'a> {
    id: &'a str,
    provider: &'a dyn Provider,
    numeric: bool,
}
impl<'a> PropertyId<'a> {
    /// Resolve against built-ins and one application provider. Built-ins take precedence.
    #[must_use]
    pub fn resolve(id: &'a str, extra: &'a dyn Provider) -> Option<Self> {
        if id.is_empty() || id.len() > 255 || id.chars().any(char::is_control) {
            return None;
        }
        let provider: &dyn Provider = if Native.numeric(id).is_some() { &Native } else { extra };
        Some(Self { id, provider, numeric: provider.numeric(id)? })
    }
    /// Right-align numeric properties.
    #[must_use]
    pub fn numeric(&self) -> bool {
        self.numeric
    }
    /// Read the requested value without following a final symbolic link.
    #[must_use]
    pub fn read(&self, path: &std::path::Path) -> Option<Value> {
        let file = file::pin(path).ok()?;
        let value = self.provider.read(self.id, &file)?;
        (self.numeric == matches!(value, Value::Number(_))).then_some(value)
    }
    /// Order known values before missing ones.
    #[must_use]
    pub fn compare(&self, a: Option<&Value>, b: Option<&Value>) -> Ordering {
        match (a, b) {
            (Some(x), Some(y)) => x.cmp(y),
            _ => b.is_some().cmp(&a.is_some()),
        }
    }
}

struct Native;
impl Provider for Native {
    fn numeric(&self, id: &str) -> Option<bool> {
        match id {
            "rating" | "xdg-rating" | "opened" => Some(true),
            "tags" | "color" | "comment" | "xdg-comment" | "resolution" => Some(false),
            _ if id.strip_prefix("field:").is_some_and(codec::valid_key) => Some(false),
            _ if id.starts_with("user.")
                && id.len() > 5
                && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b)) =>
            {
                Some(false)
            },
            _ => None,
        }
    }

    fn read(&self, id: &str, file: &File) -> Option<Value> {
        if id == "resolution" {
            return dimensions(file);
        }
        if id == "opened" {
            return opened::read_portable(file).ok()?.map(Value::Number);
        }
        if let Some(key) = id.strip_prefix("field:") {
            let raw = file::read(file, "user.hics.fields").ok()??;
            return codec::fields(&raw).ok()?.remove(key).map(Value::Text);
        }
        let name = codec::FIELDS.iter().find(|(k, _)| *k == id).map_or(id, |(_, x)| *x);
        let raw = file::read(file, name).ok()??;
        match id {
            "tags" => Some(Value::Text(codec::tags(&raw).join(", "))),
            "rating" | "xdg-rating" => codec::display(id, &raw).0.as_u64().map(Value::Number),
            _ => Some(Value::Text(raw)),
        }
    }
}

fn dimensions(file: &File) -> Option<Value> {
    let mut bytes = [0u8; 24];
    let n = file.read_at(&mut bytes, 0).ok()?;
    let (w, h) = if n == 24 && bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") {
        (
            u32::from_be_bytes(bytes[16..20].try_into().ok()?),
            u32::from_be_bytes(bytes[20..24].try_into().ok()?),
        )
    } else if n >= 10 && (bytes.starts_with(b"GIF89a") || bytes.starts_with(b"GIF87a")) {
        (
            u32::from(u16::from_le_bytes([bytes[6], bytes[7]])),
            u32::from(u16::from_le_bytes([bytes[8], bytes[9]])),
        )
    } else {
        return None;
    };
    (w > 0 && h > 0).then_some(Value::Dimensions(w, h))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};
    struct Custom;
    impl Provider for Custom {
        fn numeric(&self, id: &str) -> Option<bool> {
            matches!(id, "custom.bytes" | "rating").then_some(true)
        }
        fn read(&self, _: &str, file: &File) -> Option<Value> {
            Some(Value::Number(file.metadata().ok()?.len()))
        }
    }

    #[test]
    fn provider_extends_registry_without_overriding_native_properties()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("input");
        fs::write(&path, b"0123456789")?;
        let column = PropertyId::resolve("custom.bytes", &Custom).ok_or("provider ignored")?;
        let value = column.read(&path).ok_or("missing value")?;
        assert_eq!(value.format(), "10");
        assert_eq!(column.compare(Some(&value), Some(&Value::Number(2))), Ordering::Greater);
        assert_eq!(column.compare(Some(&value), None), Ordering::Less);
        assert_eq!(PropertyId::resolve("rating", &Custom).ok_or("no rating")?.read(&path), None);
        for id in [
            "security.capability",
            "trusted.secret",
            "user.",
            "user.x\n",
            "field:Bad",
            "field:",
            "unknown",
        ] {
            assert!(PropertyId::resolve(id, &Custom).is_none(), "unexpected property {id}");
        }
        let link = root.path().join("link");
        symlink(&path, &link)?;
        assert_eq!(column.read(&link), None);
        Ok(())
    }

    #[test]
    fn dimensions_require_a_bounded_recognized_header() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("image");
        let column = PropertyId::resolve("resolution", &Custom).ok_or("missing resolution")?;
        for bytes in [b"GIF89a".as_slice(), b"GIF89a\0\0\x01\0", b"unrecognized"] {
            fs::write(&path, bytes)?;
            assert_eq!(column.read(&path), None);
        }
        fs::write(&path, b"GIF87a\x01\x01\x20\0")?;
        assert_eq!(column.read(&path), Some(Value::Dimensions(257, 32)));
        assert_eq!(Value::Text("x".repeat(900)).format().chars().count(), 257);
        Ok(())
    }
}
