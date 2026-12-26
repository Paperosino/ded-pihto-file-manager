//! Lazy, bounded lookup of portable tags in the current local folder.
use super::{local_path, view_store};
use crate::copy_sources::{self, Source};
use hics_fm_meta::own;
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, io, os::unix::ffi::OsStrExt};
use tokio_util::sync::CancellationToken;

pub(super) async fn scan(uri: String, hidden: bool, token: CancellationToken) -> String {
    static SLOT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
    let permit = tokio::select! {
        _=token.cancelled()=>return String::new(),
        Ok(value)=SLOT.acquire()=>value,
    };
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        collect(&uri, hidden, &token)
    })
    .await
    .ok()
    .and_then(Result::ok)
    .unwrap_or_else(|| r#"{"failed":true}"#.to_owned())
}

fn collect(root: &str, hidden: bool, token: &CancellationToken) -> io::Result<String> {
    use hics_fm_backend_local::linux::observed_identity;
    let Some(path) = local_path(root) else { return Ok(json!({"unsupported":true}).to_string()) };
    let parent = hics_fm_core::Uri::parse(root).map_err(io::Error::other)?;
    let mut groups = BTreeMap::<String, (String, Vec<usize>)>::new();
    let mut files = Vec::new();
    let mut partial = false;
    let mut remaining = 1024_usize * 1024;
    let mut links = 0;
    for (index, entry) in fs::read_dir(path)?.enumerate() {
        if token.is_cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        if index >= 10_000 || files.len() >= 1024 || groups.len() >= 128 || links >= 2048 {
            partial = true;
            break;
        }
        let Ok(entry) = entry else {
            partial = true;
            continue;
        };
        let raw = entry.file_name();
        if !hidden && raw.as_bytes().starts_with(b".") {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            partial = true;
            continue;
        };
        if !kind.is_file() && !kind.is_dir() {
            continue;
        }
        let Ok((file, tags)) = own::portable_tags(&entry.path()) else {
            partial = true;
            continue;
        };
        if tags.is_empty() {
            continue;
        }
        let Some(expected) = observed_identity(&file) else {
            partial = true;
            continue;
        };
        let uri = parent.join(raw.as_bytes()).map_err(io::Error::other)?;
        let name =
            hics_fm_core::EntryName::new(raw.as_bytes().to_vec()).map_err(io::Error::other)?;
        let text = copy_sources::encode(&[Source { uri, expected: Some(expected) }])
            .map_err(io::Error::other)?;
        let Some(left) = remaining.checked_sub(text.len() + name.display_one_line().len()) else {
            partial = true;
            break;
        };
        remaining = left;
        let hits = serde_json::from_str::<Vec<Value>>(&text)?;
        let [Value::Object(mut fields)] = <[Value; 1]>::try_from(hits)
            .map_err(|_| io::Error::other("expected one tag source"))?
        else {
            return Err(io::Error::other("invalid tag source"));
        };
        fields.insert("label".into(), json!(name.display_one_line()));
        fields.insert("directory".into(), json!(kind.is_dir()));
        let hit = Value::Object(fields);
        let id = files.len();
        files.push(hit);
        for tag in tags {
            if tag.len() > 64 || tag.chars().any(char::is_control) {
                partial = true;
                continue;
            }
            if groups.len() >= 128 || links >= 2048 {
                partial = true;
                break;
            }
            groups.entry(own::tag_key(&tag)).or_insert_with(|| (tag, Vec::new())).1.push(id);
            links += 1;
        }
    }
    let names = groups.values().map(|(name, _)| json!(name)).collect::<Vec<_>>();
    let colors = view_store::views_path()
        .and_then(|path| own::tag_colors(&path.with_file_name("tags.toml"), &names).ok())
        .unwrap_or_default();
    let tags=groups.into_iter().enumerate().map(|(index,(key,(name,members)))|
        json!({"key":key,"name":name,"members":members,"color":colors.get(index)})).collect::<Vec<_>>();
    Ok(json!({"root":root,"tags":tags,"files":files,"partial":partial}).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn exact_tag_projection_and_limits() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let root = view_store::path_uri(dir.path().as_os_str().as_bytes()).ok_or("missing URI")?;
        let token = CancellationToken::new();
        let read = |hidden| -> Result<Value, Box<dyn std::error::Error>> {
            Ok(serde_json::from_str(&collect(&root, hidden, &token)?)?)
        };
        assert_eq!(read(false)?["tags"], json!([]));
        for (name, tags) in [("raw", "Пример,пример"), (".hidden", "Пример,Test")]
        {
            let path = dir.path().join(name);
            fs::write(&path, b"contents")?;
            rustix::fs::setxattr(
                &path,
                "user.xdg.tags",
                tags.as_bytes(),
                rustix::fs::XattrFlags::CREATE,
            )?;
        }
        symlink("raw", dir.path().join("link"))?;
        let other: Value =
            serde_json::from_str(&collect("sftp://example.invalid/path", false, &token)?)?;
        assert_eq!(other["unsupported"], true);
        let visible = read(false)?;
        assert_eq!(visible["tags"][0]["members"], json!([0]));
        assert_eq!(visible["files"][0]["label"], "raw");
        assert_eq!(visible["tags"][0]["key"], "пример");
        let all = read(true)?;
        assert_eq!(all.get("files").and_then(|v| v.as_array()).map(Vec::len), Some(2));
        assert_eq!(all["tags"][1]["members"].as_array().map(Vec::len), Some(2));
        let many = (0..135).map(|i| format!("label-{i}")).collect::<Vec<_>>().join(",");
        rustix::fs::setxattr(
            dir.path().join("raw"),
            "user.xdg.tags",
            many.as_bytes(),
            rustix::fs::XattrFlags::REPLACE,
        )?;
        let limited = read(false)?;
        assert_eq!(limited["partial"], true);
        assert_eq!(limited.get("tags").and_then(|v| v.as_array()).map(Vec::len), Some(128));
        token.cancel();
        assert_eq!(
            collect(&root, false, &token).err().map(|e| e.kind()),
            Some(io::ErrorKind::Interrupted)
        );
        Ok(())
    }
}
