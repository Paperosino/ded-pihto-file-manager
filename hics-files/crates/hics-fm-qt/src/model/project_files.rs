//! D06. A read-only projection of physical rows, never a change to Selection.
use super::*;
use crate::copy_sources::{Source, encode};
use std::collections::BTreeMap;

fn part(name: &[u8]) -> Option<(&[u8], u8)> {
    let dot = name.iter().rposition(|b| *b == b'.')?;
    let (stem, extension) = name.split_at(dot);
    if stem.is_empty() {
        return None;
    }
    let kind = match extension.to_ascii_lowercase().as_slice() {
        b".jpg" | b".jpeg" => 2,
        b".xmp" => 4,
        b".raw" | b".dng" | b".nef" | b".nrw" | b".arw" | b".cr2" | b".cr3" | b".orf" | b".raf"
        | b".rw2" | b".pef" | b".srw" | b".sr2" | b".crw" | b".3fr" | b".iiq" | b".rwl"
        | b".x3f" => 1,
        _ => return None,
    };
    Some((stem, kind))
}

impl qobject::FolderModel {
    pub fn project_files_json(&self) -> QString {
        let state = self.rust();
        let Some(parent) = state.uri.as_ref().filter(|uri| uri.is_local()) else {
            return QString::default();
        };
        if state.busy
            || state.refreshing
            || state.sorting
            || state.projecting
            || state.visible.len() > 10_000
        {
            return QString::default();
        }
        let mut groups = BTreeMap::<&[u8], (u8, Vec<&DirEntry>)>::new();
        for row in &state.visible {
            let Some(entry) = state.entries.get(*row) else { return QString::default() };
            if entry.kind != EntryKind::File {
                continue;
            }
            let Some((stem, kind)) = part(entry.name.as_bytes()) else { continue };
            let group = groups.entry(stem).or_default();
            group.0 |= kind;
            group.1.push(entry);
        }
        let mut result = Vec::new();
        let mut bytes = 0;
        for (stem, (mask, entries)) in groups {
            if mask.count_ones() < 2 {
                continue;
            }
            let mut sources = Vec::new();
            let mut names = Vec::new();
            for entry in entries {
                let (Ok(uri), Some(identity)) = (entry.resolve_uri(parent), entry.local_identity)
                else {
                    return QString::default();
                };
                if child_uri(parent, &entry.name).ok().as_ref() != Some(&uri) {
                    return QString::default();
                }
                sources.push(Source { uri, expected: Some(identity) });
                names.push(entry.name.display_one_line().into_owned());
            }
            let Ok(snapshot) = encode(&sources) else { return QString::default() };
            bytes += snapshot.len();
            if bytes > crate::copy_sources::MAX_BYTES {
                return QString::default();
            }
            let Ok(label) = EntryName::new(stem.to_vec()) else { continue };
            result.push(serde_json::json!({"label":label.display_one_line(),"names":names,"snapshot":snapshot}));
        }
        QString::from(&serde_json::Value::Array(result).to_string())
    }
}
