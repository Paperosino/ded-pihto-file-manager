//! Single-field edits and read-through metadata indexing for local paths.
use crate::{Error, Result, cache, codec, file};
use rusqlite::TransactionBehavior;
use serde_json::{Value, json};
use std::{
    fs::{File, Metadata},
    os::unix::fs::MetadataExt,
    path::Path,
};

fn unsupported(e: &Error) -> bool {
    matches!(e,Error::Io(err) if err.raw_os_error()==Some(libc::EOPNOTSUPP))
}
fn stamp(m: &Metadata) -> (i64, i64, u64) {
    (m.ctime(), m.ctime_nsec(), m.size())
}
fn confirm(path: &Path, file: &File) -> Result<Metadata> {
    let held = file.metadata()?;
    let named = path.symlink_metadata()?;
    if (held.dev(), held.ino()) != (named.dev(), named.ino()) {
        return Err(Error::Conflict);
    }
    Ok(held)
}
/// Enumerate extended attribute names without disclosing their values.
pub fn names(path: &Path) -> Result<Value> {
    let file = file::pin(path)?;
    let mut keys = file::names(&file)?;
    keys.sort();
    let remaining = keys.len().saturating_sub(200);
    let list = keys
        .into_iter()
        .take(200)
        .map(|key| {
            let display = match std::str::from_utf8(&key) {
                Ok(text) => text.to_owned(),
                Err(_) => key.escape_ascii().to_string(),
            };
            json!({"display":display,"bytes":key})
        })
        .collect::<Vec<_>>();
    Ok(json!({"names":list,"remaining":remaining}))
}
/// Read known fields, or explicitly edit one field. Does not follow a leaf symlink.
/// A post-write failure has a separate error so the caller can request a fresh read.
pub fn metadata(dir: &Path, path: &Path, change: Option<(&str, &str)>) -> Result<Value> {
    access(dir, path, change, None)
}
/// Read for an existing selection. Reject a replacement before indexing its metadata.
pub fn inspect(dir: &Path, path: &Path, identity: (u32, u32, u64)) -> Result<Value> {
    match access(dir, path, None, Some(identity)) {
        Err(Error::Conflict) => access(dir, path, None, Some(identity)),
        result => result,
    }
}
fn access(
    dir: &Path,
    path: &Path,
    change: Option<(&str, &str)>,
    expected: Option<(u32, u32, u64)>,
) -> Result<Value> {
    let file = file::pin(path)?;
    let held = file.metadata()?;
    if expected.is_some_and(|expected| {
        expected != (libc::major(held.dev()), libc::minor(held.dev()), held.ino())
    }) {
        return Err(Error::Conflict);
    }
    let mut db = cache::open(dir)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let before = confirm(path, &file)?;
    let mut written = false;
    let result = (|| -> Result<Value> {
        let mut values = json!({});
        let mut detached = Vec::new();
        let mut warnings = Vec::new();
        let mut local = false;
        let mut rows = Vec::new();
        let mut pending = None;
        for (name, key) in codec::FIELDS {
            let attr = match file::read(&file, key) {
                Ok(raw) => raw,
                Err(e) if unsupported(&e) => {
                    local = true;
                    None
                },
                Err(e) => return Err(e),
            };
            let cached = cache::get(&tx, &before, key)?;
            let mut raw = attr.clone().or_else(|| cached.as_ref().map(|(s, _)| s.clone()));
            let mut portable = attr.is_some();
            let missing = !portable && cached.as_ref().is_some_and(|(_, was)| *was);
            let edit = change.filter(|(action, _)| match *action {
                "tag-add" | "tag-remove" => name == "tags",
                other => name == other,
            });
            if let Some((action, value)) = edit {
                if missing && name == "tags" {
                    return Err(Error::Invalid("detached tags require review before editing"));
                }
                let next = codec::edit(action, value, raw.as_deref().unwrap_or_default())?;
                pending = Some((key, attr, next.clone()));
                raw = Some(next);
                portable = !local;
            } else if missing {
                detached.push(name);
            }
            if let Some(text) = raw {
                let (shown, bad) = codec::display(name, &text);
                if bad {
                    warnings.push(name);
                }
                values[name] = shown;
                if !missing || edit.is_some() {
                    rows.push((key, text, portable));
                }
            }
        }
        if change.is_some() && pending.is_none() {
            return Err(Error::Invalid("unknown metadata edit"));
        }
        if stamp(&confirm(path, &file)?) != stamp(&before) {
            return Err(Error::Conflict);
        }
        if let Some((key, old, next)) = &pending {
            if !local {
                match file::write(&file, key, old.as_deref(), next) {
                    Ok(()) => written = true,
                    Err(e) if unsupported(&e) => local = true,
                    Err(e) => return Err(e),
                }
            }
        }
        let after = confirm(path, &file)?;
        if local && after.created().is_err() && after.ctime_nsec() == 0 && change.is_some() {
            return Err(Error::Invalid("no stable identity for cache-only metadata"));
        }
        if written {
            for (key, value, portable) in &rows {
                if *portable {
                    file::verify(&file, key, value)?;
                }
            }
        }
        for (key, text, portable) in rows {
            cache::put(&tx, &after, key, &text, portable && !local)?;
        }
        if stamp(&confirm(path, &file)?) != stamp(&after) {
            return Err(Error::Conflict);
        }
        tx.commit()?;
        Ok(json!({"values":values,"detached":detached,"warnings":warnings,
            "storage":if local{"database-only"}else{"xattr"},"portable":!local&&detached.is_empty()}))
    })();
    result.map_err(|e| if written { Error::Written(Box::new(e)) } else { e })
}

/// Resolve tag colors from an explicit TOML file without modifying file attributes.
pub fn tag_colors(path: &Path, tags: &[Value]) -> Result<Vec<Value>> {
    use std::{io::Read, os::unix::fs::OpenOptionsExt};
    let mut text = String::new();
    File::options()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(path)?
        .take(65537)
        .read_to_string(&mut text)?;
    if text.len() > 65536 {
        return Err(Error::Invalid("tag palette exceeds 64 KiB"));
    }
    let document = text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|_| Error::Invalid("invalid tag palette"))?;
    let mut colors = std::collections::BTreeMap::new();
    if let Some(table) = document.get("tags").and_then(toml_edit::Item::as_table_like) {
        for (name, entry) in table.iter() {
            if let Some(color) = entry.get("color").and_then(toml_edit::Item::as_str) {
                if matches!(
                    color,
                    "red" | "orange" | "yellow" | "green" | "blue" | "purple" | "gray" | "pink"
                ) {
                    colors.insert(codec::key(name), color);
                }
            }
        }
    }
    Ok(tags
        .iter()
        .map(|tag| json!(tag.as_str().and_then(|s| colors.get(&codec::key(s)))))
        .collect())
}
