//! Compare one named selection with the refreshed visible projection.
use super::*;
use crate::copy_sources::{Source, decode, encode};
use hics_fm_vfs::LocalIdentity;
use std::collections::{BTreeMap, BTreeSet};

type Receipt = (String, LocalIdentity);

fn plan(
    saved: &[Source],
    visible: impl Iterator<Item = Receipt>,
    current: &[Source],
    operation: i32,
) -> Option<String> {
    let wanted: BTreeSet<_> = saved.iter().map(|s| s.uri.as_str()).collect();
    let mut by_name = BTreeMap::new();
    let mut by_id = BTreeMap::new();
    let mut counts = BTreeMap::new();
    for item in saved {
        *counts.entry(item.expected?).or_insert(0_u32) += 1;
    }
    for (name, id) in visible {
        if counts.contains_key(&id) {
            by_id.entry(id).and_modify(|slot| *slot = None).or_insert(Some(name.clone()));
        }
        if wanted.contains(name.as_str()) {
            by_name.insert(name, id);
        }
    }
    let mut matched = BTreeSet::new();
    let mut changes = Vec::new();
    for item in saved {
        let name = item.uri.as_str();
        let id = item.expected?;
        match by_name.get(name) {
            Some(found) if *found == id => {
                matched.insert((name.to_owned(), id));
            },
            Some(_) => changes.push(("replaced", name, None)),
            None => {
                if counts.get(&id) == Some(&1)
                    && let Some(Some(target)) = by_id.get(&id)
                {
                    matched.insert((target.clone(), id));
                    changes.push(("renamed", name, Some(target)));
                } else {
                    changes.push(("absent", name, None));
                }
            },
        }
    }
    let selected = current
        .iter()
        .map(|s| Some((s.uri.to_string(), s.expected?)))
        .collect::<Option<BTreeSet<_>>>()?;
    let result: Vec<_> = match operation {
        0 => matched.iter().collect(),
        1 => selected.union(&matched).collect(),
        2 => selected.difference(&matched).collect(),
        3 => selected.intersection(&matched).collect(),
        _ => return None,
    };
    let sources = result
        .iter()
        .map(|(uri, id)| Some(Source { uri: Uri::parse(uri).ok()?, expected: Some(*id) }))
        .collect::<Option<Vec<_>>>()?;
    let output = serde_json::json!({
        "receipts": encode(&sources).ok()?,
        "count": sources.len(),
        "changes": changes,
        "current": encode(current).ok()?,
    });
    Some(output.to_string())
}

impl qobject::FolderModel {
    pub fn named_selection_plan(&self, saved: &QString, operation: i32) -> QString {
        let state = self.rust();
        if state.busy || state.projecting || state.refreshing || !state.error.is_empty() {
            return QString::default();
        }
        let Ok(items) = decode(&saved.to_string()) else { return QString::default() };
        let current = self.selected_sources_json().to_string();
        let selected = if current == "[]" {
            Vec::new()
        } else {
            let Ok(entries) = decode(&current) else { return QString::default() };
            entries
        };
        let visible = self.visible_order().into_iter().filter_map(|id| self.entry_receipt(id));
        QString::from(&plan(&items, visible, &selected, operation).unwrap_or_default())
    }
}

#[test]
fn ambiguous_aliases_and_replacements_do_not_inherit_selection()
-> Result<(), Box<dyn std::error::Error>> {
    let identity = |inode| LocalIdentity {
        device_major: 8,
        device_minor: 2,
        inode,
        mount_id: Some(23),
        birth: Some((12, 34)),
    };
    let source = |name, inode| -> Result<Source, hics_fm_core::UriError> {
        Ok(Source { uri: Uri::parse(name)?, expected: Some(identity(inode)) })
    };
    let saved = [source("file:///a", 1)?, source("file:///b", 2)?, source("file:///c", 3)?];
    let visible = [
        ("file:///a".to_owned(), identity(4)),
        ("file:///x".to_owned(), identity(2)),
        ("file:///y".to_owned(), identity(2)),
        ("file:///z".to_owned(), identity(3)),
    ];
    let json: serde_json::Value =
        serde_json::from_str(&plan(&saved, visible.into_iter(), &[], 0).ok_or("missing plan")?)?;
    assert_eq!(json["count"], 1);
    assert_eq!(
        json["changes"],
        serde_json::json!([
            ["replaced", "file:///a", null],
            ["absent", "file:///b", null],
            ["renamed", "file:///c", "file:///z"]
        ])
    );
    Ok(())
}
