//! Named layouts contain only display settings and canonical locations.
//! Reading a layout must never stat its entries or initiate a connection.
use super::{
    RuntimeStore, canonical_folder_key, invalid, pinned::Document, read_important_places,
    read_store_at, runtime_store, validated_views, views_path,
};
use std::{collections::BTreeMap, io, path::Path};

const BUDGET: usize = 4 * 1024 * 1024;
type Layouts = BTreeMap<String, Layout>;

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Layout {
    active: usize,
    paths: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    policies: Vec<u8>,
    views: serde_json::Value,
    split: String,
    secondary: bool,
    right: serde_json::Value,
    percent: i32,
}

impl Layout {
    fn validate(&mut self) -> io::Result<()> {
        if self.paths.len() > 128
            || !super::tab_views::valid_policies(self.paths.len(), &self.policies)
            || self.active >= self.paths.len()
            || !(20..=80).contains(&self.percent)
            || (self.split.is_empty() && (self.secondary || !self.right.is_null()))
        {
            return Err(invalid("invalid workspace layout"));
        }
        let mut budget = 128_usize * 1024;
        for path in self.paths.iter_mut().chain((!self.split.is_empty()).then_some(&mut self.split))
        {
            *path =
                canonical_folder_key(path).ok_or_else(|| invalid("invalid workspace folder"))?;
            budget =
                budget.checked_sub(path.len()).ok_or_else(|| invalid("workspace too large"))?;
        }
        let tabs = Some((self.active, self.paths.clone()));
        if validated_views(&tabs, self.views.clone()).is_null()
            || self.views.get(self.active).is_none_or(serde_json::Value::is_null)
        {
            return Err(invalid("invalid tab settings"));
        }
        if !self.split.is_empty()
            && (self.right.is_null()
                || validated_views(
                    &Some((0, vec![self.split.clone()])),
                    serde_json::json!([self.right]),
                )
                .is_null())
        {
            return Err(invalid("invalid second pane"));
        }
        Ok(())
    }
}

fn name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.trim() == name
        && name.len() <= 256
        && !name.chars().any(char::is_control)
}

fn read(doc: &Document<'_>) -> io::Result<Layouts> {
    let Some(bytes) = doc.read()? else { return Ok(Layouts::new()) };
    if bytes.len() > BUDGET {
        return Err(invalid("workspace file too large"));
    }
    let mut rows: Layouts = serde_json::from_slice(&bytes).map_err(invalid)?;
    if rows.len() > 128 || !rows.keys().all(|key| name_ok(key)) {
        return Err(invalid("invalid workspace names"));
    }
    for layout in rows.values_mut() {
        layout.validate()?;
    }
    Ok(rows)
}

fn change(path: &Path, name: &str, text: &str) -> io::Result<String> {
    let doc = Document::open(path, true)?;
    let mut rows = read(&doc)?;
    if !name.is_empty() || !text.is_empty() {
        if !name_ok(name) || rows.len() >= 128 || rows.contains_key(name) || text.len() > 256 * 1024
        {
            return Err(invalid("duplicate or invalid workspace"));
        }
        let mut layout: Layout = serde_json::from_str(text).map_err(invalid)?;
        layout.validate()?;
        rows.insert(name.to_owned(), layout);
        let bytes = serde_json::to_vec(&rows).map_err(invalid)?;
        if bytes.len() > BUDGET {
            return Err(invalid("workspace file too large"));
        }
        doc.publish(&bytes)?;
    }
    serde_json::to_string(
        &rows.iter().map(|(name, layout)| (name, layout.paths.len())).collect::<Vec<_>>(),
    )
    .map_err(invalid)
}

pub(crate) fn manage(name: &str, text: &str) -> io::Result<String> {
    let path = super::views_path().ok_or_else(|| invalid("profile unavailable"))?;
    change(&path.with_file_name("workspaces.json"), name, text)
}

pub(crate) fn initial_workspace() -> String {
    runtime_store().lock().unwrap_or_else(std::sync::PoisonError::into_inner).workspace.clone()
}

pub(super) fn read_store() -> io::Result<RuntimeStore> {
    let path = views_path();
    let mut store = read_store_at(path.clone(), read_important_places()?)?;
    if let Some(path) = path.filter(|_| store.missing_at_load) {
        store.workspace = initial(&path)?;
    }
    Ok(store)
}

fn initial(path: &Path) -> io::Result<String> {
    let Some(name) = std::env::var_os("HICS_FM_WORKSPACE_NAME") else { return Ok(String::new()) };
    if path.file_name() != std::env::var_os("HICS_FM_WORKSPACE_WINDOW").as_deref()
        || !path.file_name().is_some_and(|s| s.as_encoded_bytes().starts_with(b"views-"))
    {
        return Ok(String::new());
    }
    let file = path.with_file_name("workspaces.json");
    let rows = read(&Document::open(&file, false)?)?;
    let layout = rows
        .get(name.to_str().ok_or_else(|| invalid("invalid name"))?)
        .ok_or_else(|| invalid("missing workspace"))?;
    serde_json::to_string(layout).map_err(invalid)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layout_roundtrip_without_contacting_missing_mount() -> io::Result<()> {
        let d = tempfile::tempdir()?;
        let path = d.path().join("workspaces.json");
        let mut layout = serde_json::json!({"paths":["/work","/missing/nas","/work"],"active":2,
            "views":[["icons",40],null,["tree",1]],"split":"/right","secondary":true,"right":["list",0],"percent":60});
        assert_eq!(change(&path, "Проект", &layout.to_string())?, r#"[["Проект",3]]"#);
        let original = std::fs::read(&path)?;
        assert!(change(&path, "Проект", &layout.to_string()).is_err(), "name collision");
        let rows = read(&Document::open(&path, false)?)?;
        let row = rows.get("Проект").ok_or_else(|| invalid("missing name"))?;
        assert_eq!(row.paths, ["file:///work", "file:///missing/nas", "file:///work"]);
        assert!(row.secondary && row.active == 2, "wrong focus");
        for (field, bad) in [
            ("active", serde_json::json!(3)),
            ("percent", serde_json::json!(1)),
            ("split", serde_json::json!("sftp://user:secret@nas/")),
            ("right", serde_json::json!(["bad", 1])),
            ("views", serde_json::json!([])),
        ] {
            let previous = layout[field].take();
            layout[field] = bad;
            assert!(change(&path, "broken", &layout.to_string()).is_err(), "accepted {field}");
            layout[field] = previous;
        }
        assert_eq!(original, std::fs::read(&path)?);
        Ok(())
    }
}
