//! Tag colors belong to the profile, never to the selected inode.
use hics_fm_meta::own::{is_tag_color, tag_key};
use hics_fm_ops::MetadataRefusal;
use hics_fm_vfs::{OpContext, resolution::state_directory};
use rustix::fs::{FlockOperation, flock};
use serde_json::Value;
use std::{io, path::Path};
use toml_edit::{DocumentMut, InlineTable, Item, Table, value};

const LIMIT: u64 = 65536;

pub(super) fn save(
    dir: &Path,
    snapshot: &str,
    request: &str,
    ctx: &OpContext,
) -> Result<(), MetadataRefusal> {
    use MetadataRefusal::{Conflict, Invalid};
    let [name, tone]: [String; 2] = serde_json::from_str(request).map_err(|_| Invalid)?;
    if name.is_empty() || (!tone.is_empty() && !is_tag_color(&tone)) {
        return Err(Invalid);
    }
    let data: Value = serde_json::from_str(snapshot).map_err(|_| Invalid)?;
    let own = &data["own"];
    let index = own["values"]["tags"]
        .as_array()
        .and_then(|tags| tags.iter().position(|v| v.as_str() == Some(&name)))
        .ok_or(Invalid)?;
    let expected = own["tagColors"][index].as_str().unwrap_or_default();
    if expected == tone {
        return Err(Invalid);
    }
    ctx.check().map_err(|_| Conflict)?;
    let parent = state_directory(dir, true).map_err(failure)?;
    flock(&parent, FlockOperation::NonBlockingLockExclusive).map_err(|_| Conflict)?;
    let path = dir.join("tags.toml");
    let file = crate::view_store::pinned::Document::at(parent, &path, LIMIT).map_err(failure)?;
    let bytes = file.read().map_err(failure)?.unwrap_or_default();
    let mut doc = std::str::from_utf8(&bytes)
        .map_err(|_| Invalid)?
        .parse::<DocumentMut>()
        .map_err(|_| Invalid)?;
    if !doc.contains_key("tags") {
        doc.insert("tags", Item::Table(Table::new()));
    }
    let tags = doc["tags"].as_table_like_mut().ok_or(Invalid)?;
    let key = tag_key(&name);
    let label = {
        let mut matches = tags.iter().filter(|(k, _)| tag_key(k) == key);
        let existing = matches.next().map(|(k, _)| k.to_owned());
        if matches.next().is_some() {
            return Err(Conflict);
        }
        existing.unwrap_or(name)
    };
    if !tags.contains_key(&label) {
        tags.insert(&label, value(InlineTable::new()));
    }
    let entry = tags.get_mut(&label).and_then(Item::as_table_like_mut).ok_or(Invalid)?;
    let actual = entry
        .get("color")
        .map(|v| v.as_str().filter(|s| is_tag_color(s)).ok_or(Invalid))
        .transpose()?
        .unwrap_or_default();
    if actual != expected {
        return Err(Conflict);
    }
    if tone.is_empty() {
        entry.remove("color");
    } else if let Some(old) = entry.get_mut("color").and_then(Item::as_value_mut) {
        let decor = old.decor().clone();
        *old = tone.into();
        *old.decor_mut() = decor;
    } else {
        entry.insert("color", value(tone));
    }
    let output = doc.to_string();
    if output.len() as u64 > LIMIT || output.parse::<DocumentMut>().is_err() {
        return Err(Invalid);
    }
    ctx.check().map_err(|_| Conflict)?;
    file.publish(output.as_bytes()).map_err(failure)
}

fn failure(error: io::Error) -> MetadataRefusal {
    MetadataRefusal::Io(error.kind())
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_core::DirGeneration;
    use std::{fs, os::unix::fs::symlink};

    const EMPTY: &str = r#"{"own":{"values":{"tags":["other","orchid"]}}}"#;
    const BLUE: &str =
        r#"{"own":{"values":{"tags":["other","orchid"]},"tagColors":["pink","blue"]}}"#;
    const SET: &str = r#"["orchid","blue"]"#;
    const CLEAR: &str = r#"["orchid",""]"#;

    #[test]
    fn create_and_clear_read_through_the_shared_palette() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("tags.toml");
        let ctx = OpContext::new(DirGeneration(1));
        for (snapshot, request, expected) in
            [(EMPTY, SET, Value::from("blue")), (BLUE, CLEAR, Value::Null)]
        {
            let result = save(root.path(), snapshot, request, &ctx);
            assert!(result.is_ok(), "palette publication for {request} failed: {result:?}");
            let colors = hics_fm_meta::own::tag_colors(&path, &[Value::from("Orchid")])
                .map_err(io::Error::other)?;
            assert_eq!(
                colors,
                [expected],
                "shared reader must see the selected color after {request}"
            );
        }
        Ok(())
    }

    #[test]
    fn preserve_foreign_settings_and_reject_stale_editor() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("tags.toml");
        let ctx = OpContext::new(DirGeneration(2));
        for source in [
            "[tags.Orchid]\ncolor = 'blue' # retain\nrank = 7\n[tags.other]\ncolor = 'pink'\n",
            "tags = { Orchid = { color = 'blue', rank = 7 }, other = { color = 'pink' } } # retain\n",
        ] {
            fs::write(&path, source)?;
            let result = save(root.path(), BLUE, r#"["orchid","red"]"#, &ctx);
            assert!(result.is_ok(), "normalized update failed for {source}: {result:?}");
            let saved = fs::read_to_string(&path)?;
            let doc = saved.parse::<DocumentMut>().map_err(io::Error::other)?;
            assert!(saved.contains("# retain"), "unrelated comment was lost in {saved}");
            assert_eq!(doc["tags"]["Orchid"]["rank"].as_integer(), Some(7), "preserve foreign key");
            assert_eq!(
                doc["tags"]["Orchid"]["color"].as_str(),
                Some("red"),
                "update existing spelling"
            );
            assert_eq!(doc["tags"]["other"]["color"].as_str(), Some("pink"), "preserve other tag");
            assert!(
                matches!(save(root.path(), BLUE, CLEAR, &ctx), Err(MetadataRefusal::Conflict)),
                "stale reset must fail"
            );
            assert_eq!(fs::read_to_string(&path)?, saved, "stale edit changed palette");
        }
        Ok(())
    }

    #[test]
    fn refuse_bad_inputs_and_symlinks_before_publication() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("tags.toml");
        let ctx = OpContext::new(DirGeneration(3));
        for request in [r#"["absent","red"]"#, r#"["orchid","unknown"]"#] {
            assert!(
                save(root.path(), EMPTY, request, &ctx).is_err(),
                "unexpected acceptance of {request}"
            );
            hics_fm_test_fs::assert_absent!(path, "invalid request created palette");
        }
        for source in
            ["[".to_owned(), "[tags.Orchid]\n[tags.orchid]\n".to_owned(), "#".repeat(65535)]
        {
            fs::write(&path, &source)?;
            assert!(
                save(root.path(), EMPTY, SET, &ctx).is_err(),
                "unsafe merge succeeded for {} bytes",
                source.len()
            );
            assert_eq!(
                fs::read_to_string(&path)?,
                source,
                "rejected edit must preserve original bytes"
            );
        }
        let target = root.path().join("outside");
        fs::rename(&path, &target)?;
        fs::write(&target, "")?;
        symlink(&target, &path)?;
        assert!(save(root.path(), EMPTY, SET, &ctx).is_err(), "writer must reject symlink");
        assert_eq!(fs::read_link(path)?, target, "writer replaced a symlink");
        assert_eq!(fs::metadata(target)?.len(), 0, "writer followed a symlink");
        Ok(())
    }
}
