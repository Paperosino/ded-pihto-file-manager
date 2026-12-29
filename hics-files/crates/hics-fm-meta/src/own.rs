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
    matches!(e,Error::Io(err) if matches!(err.raw_os_error(), Some(libc::EOPNOTSUPP | libc::EACCES)))
}
fn stamp(m: &Metadata) -> (i64, i64, u64) {
    (m.ctime(), m.ctime_nsec(), m.size())
}
/// # Errors: returns an error when the operation fails.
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
/// # Errors: returns an error when the operation fails.
/// Read and index known fields. Does not follow a leaf symlink.
pub fn metadata(dir: &Path, path: &Path) -> Result<Value> {
    access(dir, path, None, None, None, |_| Ok(()))
}

/// # Errors: returns an error when the operation fails.
/// Run admission against the pinned file after validation, before publication.
/// The identity and timestamp are checked again after admission.
pub fn edit(
    dir: &Path,
    path: &Path,
    change: (&str, &str),
    admit: impl FnOnce(&Metadata) -> Result<()>,
) -> Result<Value> {
    access(dir, path, Some(change), None, None, admit)
}
/// # Errors: returns an error when the operation fails.
/// Read for an existing selection. Reject a replacement before indexing its metadata.
pub fn inspect(dir: &Path, path: &Path, identity: (u32, u32, u64)) -> Result<Value> {
    match access(dir, path, None, Some(identity), None, |_| Ok(())) {
        Err(Error::Conflict) => access(dir, path, None, Some(identity), None, |_| Ok(())),
        result => result,
    }
}
/// # Errors: returns an error when the operation fails.
/// Apply an edit only to the same selection and attribute snapshot returned by inspect.
pub fn edit_inspected(
    dir: &Path,
    path: &Path,
    change: (&str, &str),
    identity: (u32, u32, u64),
    snapshot: &Value,
    admit: impl FnOnce(&Metadata) -> Result<()>,
) -> Result<Value> {
    access(dir, path, Some(change), Some(identity), Some(snapshot), admit)
}

fn revision(meta: &Metadata) -> Value {
    json!(format!("{}:{}:{}", meta.ctime(), meta.ctime_nsec(), meta.size()))
}

fn access(
    dir: &Path,
    path: &Path,
    change: Option<(&str, &str)>,
    expected: Option<(u32, u32, u64)>,
    snapshot: Option<&Value>,
    admit: impl FnOnce(&Metadata) -> Result<()>,
) -> Result<Value> {
    let target = file::Target::new(path)?;
    let file = target.pin()?;
    let held = file.metadata()?;
    if expected.is_some_and(|expected| {
        expected != (libc::major(held.dev()), libc::minor(held.dev()), held.ino())
    }) {
        return Err(Error::Conflict);
    }
    let mut db = cache::open(dir)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let before = target.confirm(&file)?;
    let mut written = false;
    let result = (|| -> Result<Value> {
        let mut values = serde_json::Map::new();
        let sqlite_count =
            crate::opened::read(&tx, &before)?.and_then(|raw| raw.parse::<u64>().ok());
        let portable_count = crate::opened::read_portable(&file)?;
        if let Some(count) = portable_count.or(sqlite_count) {
            values.insert("opened".into(), json!(count.to_string()));
        }
        let mut detached = Vec::new();
        let mut warnings = Vec::new();
        let mut unavailable = false;
        let mut rows = Vec::new();
        let mut pending = None;
        for (name, key) in codec::FIELDS {
            let (attr, readable) = match file::read(&file, key) {
                Ok(raw) => (raw, true),
                Err(e) if unsupported(&e) => {
                    unavailable = true;
                    (None, false)
                },
                Err(e) => return Err(e),
            };
            // A cached copy of a previously portable attribute is not authority
            // to disclose its contents when the filesystem denies access.
            let cached =
                cache::get(&tx, &before, key)?.filter(|(_, portable)| readable || !portable);
            let mut raw = attr.clone().or_else(|| cached.as_ref().map(|(s, _)| s.clone()));
            let mut portable = attr.is_some();
            let missing = !portable && cached.as_ref().is_some_and(|(_, was)| *was);
            let edit = change.filter(|(action, _)| codec::patch::target(action) == name);
            if let Some((action, value)) = edit {
                if missing && (name == "tags" || name != action) {
                    return Err(Error::Invalid("detached metadata requires review before editing"));
                }
                if let Some(previous) = snapshot {
                    let displayed = raw.as_deref().map(|text| codec::display(name, text).0);
                    if previous.get("revision") != Some(&revision(&before))
                        || previous.get("values").and_then(|values| values.get(name))
                            != displayed.as_ref()
                    {
                        return Err(Error::Conflict);
                    }
                }
                let next = codec::patch::apply(action, value, raw.as_deref())?;
                pending = Some((key, attr, next.clone(), readable));
                raw = Some(next);
                portable = readable;
            } else if missing {
                detached.push(name);
            }
            if let Some(text) = raw {
                let (shown, bad) = codec::display(name, &text);
                if bad {
                    warnings.push(name);
                }
                values.insert(name.into(), shown);
                if !missing || edit.is_some() {
                    rows.push((name, key, text, portable));
                }
            }
        }
        if change.is_some() && pending.is_none() {
            return Err(Error::Invalid("unknown metadata edit"));
        }
        if pending.is_some() {
            admit(&before)?;
        }
        if stamp(&target.confirm(&file)?) != stamp(&before) {
            return Err(Error::Conflict);
        }
        if let Some((key, old, next, true)) = &pending {
            match file::write(&file, key, old.as_deref(), next) {
                Ok(()) => written = true,
                // A readable native value always wins. A cache-only update in
                // that case would appear to succeed and vanish on the next read.
                Err(e) if old.is_none() && unsupported(&e) => {
                    for (_, field, _, portable) in &mut rows {
                        if field == key {
                            *portable = false;
                        }
                    }
                },
                Err(e) => return Err(e),
            }
        }
        let after = target.confirm(&file)?;
        if !written && after.created().is_err() && after.ctime_nsec() == 0 && change.is_some() {
            return Err(Error::Invalid("no stable identity for cache-only metadata"));
        }
        if written {
            for (_, key, value, portable) in &rows {
                if *portable {
                    file::verify(&file, key, value)?;
                }
            }
        }
        let mut local_fields = Vec::new();
        let mut has_native = false;
        for (name, key, text, portable) in rows {
            if portable {
                has_native = true;
            } else {
                local_fields.push(name);
            }
            cache::put(&tx, &after, key, &text, portable)?;
        }
        if stamp(&target.confirm(&file)?) != stamp(&after) {
            return Err(Error::Conflict);
        }
        tx.commit()?;
        let local = !local_fields.is_empty() || (unavailable && !has_native);
        let storage = match (local, has_native) {
            (true, true) => "mixed",
            (true, false) => "database-only",
            (false, _) => "xattr",
        };
        let mut report = json!({"values":values,"detached":detached,"warnings":warnings,
            "storage":storage,"local_fields":local_fields,"portable":!local&&detached.is_empty()});
        if expected.is_some() {
            report
                .as_object_mut()
                .ok_or(Error::Invalid("invalid metadata report"))?
                .insert("revision".into(), revision(&after));
        }
        Ok(report)
    })();
    result.map_err(|e| if written { Error::Written(Box::new(e)) } else { e })
}

/// # Errors: returns an error when the operation fails.
/// Resolve tag colors from an explicit TOML file without modifying file attributes.
pub fn tag_colors(path: &Path, tags: &[Value]) -> Result<Vec<Value>> {
    use std::io::Read;
    let mut text = String::new();
    file::pin(path)?.take(65537).read_to_string(&mut text)?;
    if text.len() > 65536 {
        return Err(Error::Invalid("tag palette exceeds 64 KiB"));
    }
    let document = text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|_| Error::Invalid("invalid tag palette"))?;
    let mut colors = std::collections::BTreeMap::new();
    if let Some(table) = document.get("tags").and_then(toml_edit::Item::as_table_like) {
        for (name, entry) in table.iter() {
            if let Some(color) = entry.get("color").and_then(toml_edit::Item::as_str)
                && is_tag_color(color)
            {
                colors.insert(codec::key(name), color);
            }
        }
    }
    Ok(tags
        .iter()
        .map(|tag| json!(tag.as_str().and_then(|s| colors.get(&codec::key(s)))))
        .collect())
}

/// # Errors: returns an error when the operation fails.
/// Read only the portable tags. Keep the descriptor so callers can bind a hit
/// to the same object without reopening its pathname or populating the cache.
pub fn portable_tags(path: &Path) -> Result<(File, Vec<String>)> {
    let target = file::Target::new(path)?;
    let file = target.pin()?;
    let tags = file::read(&file, "user.xdg.tags")?;
    target.confirm(&file)?;
    Ok((file, tags.as_deref().map(codec::tags).unwrap_or_default()))
}

/// Portable color names supported by both palette readers and writers.
#[must_use]
pub fn is_tag_color(color: &str) -> bool {
    matches!(color, "red" | "orange" | "yellow" | "green" | "blue" | "purple" | "gray" | "pink")
}

/// Canonical key shared by the tag palette and the folder projection.
pub fn tag_key(tag: &str) -> String {
    codec::key(tag)
}

#[cfg(test)]
mod tests {
    #[test]
    fn portable_tags_are_read_only_and_never_follow_links()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        use std::{fs, os::unix::fs::symlink};
        let tmp = tempfile::tempdir()?;
        let file = tmp.path().join("item");
        let alias = tmp.path().join("alias");
        fs::write(&file, b"one")?;
        assert!(super::portable_tags(&file)?.1.is_empty(), "untagged file acquired a tag");
        let raw = "Work,work,Café,Cafe\u{301},A\\B".as_bytes();
        rustix::fs::setxattr(&file, "user.xdg.tags", raw, rustix::fs::XattrFlags::CREATE)?;
        symlink(&file, &alias)?;
        assert!(super::portable_tags(&alias).is_err(), "followed tag symlink");
        let (held, tags) = super::portable_tags(&file)?;
        assert_eq!(tags, ["Work", "Café", "A\\B"]);
        assert_eq!(super::tag_key("CAFE\u{301}"), super::tag_key("café"));
        fs::rename(&file, tmp.path().join("saved"))?;
        fs::write(&file, b"replacement")?;
        assert_eq!(
            super::file::read(&held, "user.xdg.tags")?.as_deref(),
            Some(std::str::from_utf8(raw)?)
        );
        assert!(super::portable_tags(&file)?.1.is_empty(), "tags leaked into a replacement");
        Ok(())
    }

    use super::*;
    #[test]
    fn inspected_edit_rejects_redirect_to_same_inode() -> Result<()> {
        use std::{fs, os::unix::fs::symlink};
        let tmp = tempfile::tempdir()?;
        let cache_dir = tmp.path().join("cache");
        let parent = tmp.path().join("parent");
        let moved = tmp.path().join("moved");
        fs::create_dir(&parent)?;
        let path = parent.join("selected");
        fs::write(&path, b"unchanged")?;
        let held = file::pin(&path)?;
        let key = "user.hics.comment";
        file::write(&held, key, None, "before")?;
        let m = held.metadata()?;
        let identity = (libc::major(m.dev()), libc::minor(m.dev()), m.ino());
        let snapshot = inspect(&cache_dir, &path, identity)?;
        let mut admitted = false;
        let result =
            edit_inspected(&cache_dir, &path, ("comment", "after"), identity, &snapshot, |_| {
                admitted = true;
                fs::rename(&parent, &moved)?;
                symlink(&moved, &parent)?;
                Ok(())
            });
        assert!(admitted, "the race must occur during admission");
        assert!(matches!(result, Err(Error::Conflict)), "redirect accepted: {result:?}");
        assert_eq!(file::read(&held, key)?.as_deref(), Some("before"));
        let db = cache::open(&cache_dir)?;
        assert_eq!(cache::get(&db, &m, key)?, Some(("before".to_owned(), true)));
        Ok(())
    }

    #[test]
    fn palette_refuses_redirected_ancestor_and_leaf() -> Result<()> {
        use std::{fs, os::unix::fs::symlink};
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path().join("config");
        fs::create_dir(&dir)?;
        let file = dir.join("tags.toml");
        fs::write(&file, "[tags.work]\ncolor = 'blue'\n")?;
        let tags = [json!("work")];
        assert_eq!(tag_colors(&file, &tags)?, [json!("blue")]);
        let alias = tmp.path().join("alias");
        symlink(&dir, &alias)?;
        assert!(
            tag_colors(&alias.join("tags.toml"), &tags).is_err(),
            "palette lookup followed the parent symlink {alias:?}"
        );
        let link = dir.join("link");
        symlink(&file, &link)?;
        assert!(
            tag_colors(&link, &tags).is_err(),
            "palette lookup followed the leaf symlink {link:?}"
        );
        Ok(())
    }

    #[test]
    fn replacement_during_admission_does_not_receive_a_tag() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("selected");
        let saved = root.path().join("original");
        std::fs::write(&path, b"before")?;
        let result = edit(root.path(), &path, ("tag-add", "alpha"), |_| {
            std::fs::rename(&path, &saved)?;
            std::fs::write(&path, b"after")?;
            Ok(())
        });
        assert!(
            matches!(result, Err(Error::Conflict)),
            "name changed during admission at {path:?}: {result:?}"
        );
        for candidate in [&path, &saved] {
            assert_eq!(
                file::read(&file::pin(candidate)?, "user.xdg.tags")?,
                None,
                "unexpected tag on {candidate:?}"
            );
        }
        Ok(())
    }
}
