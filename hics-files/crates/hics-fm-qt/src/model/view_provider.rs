//! REQ-API-121. An optional data-only projection, never a QML source or an executable.
use super::{QString, qobject};
use serde::{Deserialize, Serialize};
use std::{io, path::Path, sync::OnceLock};

const DESCRIPTOR: &str = "hics-files/views/table.json";
const MAX_BYTES: usize = 8192;
static TABLE: OnceLock<String> = OnceLock::new();

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Table {
    api: String,
    title: String,
    columns: Vec<Column>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Column {
    role: String,
    title: String,
}

impl qobject::FolderModel {
    /// An empty string disables the optional view. No filesystem access on this path.
    pub fn view_provider_json(&self) -> QString {
        QString::from(TABLE.get().map_or("", String::as_str))
    }
}

fn label(text: &str) -> bool {
    !text.trim().is_empty()
        && text.chars().count() <= 48
        && !text.chars().any(|c| {
            c.is_control()
                || matches!(c, '<' | '>' | '&' | '\u{061c}' | '\u{200e}' | '\u{200f}'
                    | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}

fn validate(bytes: &[u8]) -> Option<String> {
    let table = serde_json::from_slice::<Table>(bytes).ok()?;
    if table.api != "1.0.0"
        || !label(&table.title)
        || !(2..=6).contains(&table.columns.len())
        || table.columns.first()?.role != "name"
    {
        return None;
    }
    let mut seen = std::collections::BTreeSet::new();
    for column in &table.columns {
        if !matches!(
            column.role.as_str(),
            "name" | "size" | "modified" | "type" | "extension" | "uri"
        ) || !seen.insert(&column.role)
            || !label(&column.title)
        {
            return None;
        }
    }
    serde_json::to_string(&table).ok()
}

fn load(config: &Path) -> io::Result<String> {
    let Some(bytes) = crate::view_store::read_bounded(&config.join(DESCRIPTOR), MAX_BYTES)? else {
        return Ok(String::new());
    };
    validate(&bytes).ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidData, "invalid view provider descriptor")
    })
}

/// Called on the profile startup worker. The Qt host pins one profile per process.
pub(crate) fn initialize() {
    let Some(profile) = crate::qt_profile::current() else { return };
    TABLE.get_or_init(|| {
        load(profile.search.config_root()).unwrap_or_else(|error| {
            tracing::warn!(target: "hics_files", component = "view_provider", kind = ?error.kind(),
                "Ignoring unavailable table view provider");
            String::new()
        })
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const EXAMPLE: &str = r#"{"api":"1.0.0","title":"Таблица","columns":[{"role":"name","title":"Имя"},{"role":"extension","title":"Суффикс"},{"role":"uri","title":"URI"}]}"#;

    #[test]
    fn loads_bounded_table_from_profile() -> io::Result<()> {
        let config = tempfile::tempdir()?;
        let path = config.path().join(DESCRIPTOR);
        assert_eq!(load(config.path())?, "");
        fs::create_dir_all(config.path().join("hics-files/views"))?;
        fs::write(&path, EXAMPLE)?;
        assert_eq!(load(config.path())?, EXAMPLE);
        let oversized = format!("{EXAMPLE:MAX_BYTES$} ");
        fs::write(&path, oversized)?;
        assert!(load(config.path()).is_err(), "oversized valid descriptor must be rejected");
        fs::remove_file(&path)?;
        fs::create_dir(&path)?;
        assert!(load(config.path()).is_err(), "a directory cannot supply a table");
        Ok(())
    }

    #[test]
    fn rejects_incompatible_table_or_code() {
        for input in [
            EXAMPLE.replace("1.0.0", "2.0.0"),
            EXAMPLE.replace("name", "size"),
            EXAMPLE.replace("extension", "uri"),
            EXAMPLE.replace("extension", "expression"),
            EXAMPLE.replace("Таблица", "<img>"),
            EXAMPLE.replace("Таблица", &"a".repeat(49)),
            EXAMPLE.replace("Суффикс", "\u{202e}hidden"),
            EXAMPLE.replace("Имя", " "),
            EXAMPLE.replace(r#""role":"uri""#, r#""role":"uri","qml":"run()""#),
            EXAMPLE.replace(r#""api":"1.0.0""#, r#""api":"2.0.0","api":"1.0.0""#),
            r#"{"api":"1.0.0","title":"Table","columns":[{"role":"name","title":"Name"}]}"#.into(),
        ] {
            assert!(validate(input.as_bytes()).is_none(), "invalid descriptor accepted: {input}");
        }
    }
}
