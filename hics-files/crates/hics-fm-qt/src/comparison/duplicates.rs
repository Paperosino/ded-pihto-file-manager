//! Candidate grouping only. A hash match never establishes equality.
use super::*;
use std::hash::{DefaultHasher, Hasher};

struct Candidate {
    file: Node,
    changed: Timestamp,
}

async fn stamp(file: &Node, cx: &OpContext) -> Result<Timestamp, VfsError> {
    let stat =
        LocalBackend.stat(&file.uri, Follow::NoFollow, StatSync::Refresh, cx.child()).await?;
    if stat.kind != EntryKind::File
        || stat.nlink != file.links
        || stat.mtime != file.modified
        || stat.size != file.size
        || !file.identity.is_some_and(|id| {
            stat.ino == Some(id.inode) && stat.dev == (id.device_major, id.device_minor)
        })
    {
        return Err(invalid("changed duplicate candidate"));
    }
    stat.ctime.ok_or_else(|| invalid("missing change time"))
}

async fn digest(file: Node, cx: &OpContext) -> Result<(u64, Candidate), VfsError> {
    let changed = stamp(&file, cx).await?;
    let handle = LocalBackend.open_read(&file.uri, cx.child()).await?;
    let mut hasher = DefaultHasher::new();
    let mut remaining = file.size.ok_or_else(|| invalid("missing size"))?;
    let mut offset = 0;
    while remaining > 0 {
        cx.copy_step().await?;
        let n = u32::try_from(remaining.min(256 * 1024)).map_err(|_| invalid("range"))?;
        let chunk = handle.read_at(offset, n, cx.child()).await?;
        if chunk.is_empty() {
            return Err(invalid("short duplicate candidate"));
        }
        offset += chunk.len() as u64;
        remaining -= chunk.len() as u64;
        hasher.write(&chunk);
    }
    if stamp(&file, cx).await? != changed {
        return Err(invalid("changed during read"));
    }
    Ok((hasher.finish(), Candidate { file, changed }))
}

async fn collect(
    root: Uri,
    cx: &OpContext,
    report: &mut Report,
) -> Result<BTreeMap<u64, Vec<Node>>, VfsError> {
    let mut sizes = BTreeMap::<u64, Vec<Node>>::new();
    let mut queue = VecDeque::from([(root, String::new(), 0usize)]);
    let mut budget = PATH_BUDGET;
    let mut count = 0;
    while let Some((dir, prefix, depth)) = queue.pop_front() {
        cx.copy_step().await?;
        let Ok(entries) = children(&dir, cx, &mut budget).await else {
            cx.check()?;
            report.skipped += 1;
            continue;
        };
        for mut file in entries.into_values() {
            count += 1;
            if count > LIMIT {
                return Err(invalid("duplicate scan limit"));
            }
            file.label = format!("{prefix}{}", file.label);
            match file.kind {
                EntryKind::Directory => {
                    if depth >= 128 {
                        return Err(invalid("duplicate scan depth"));
                    }
                    queue.push_back((file.uri, format!("{}/", file.label), depth + 1));
                },
                EntryKind::File => match (file.size, file.identity, file.modified) {
                    (Some(size), Some(_), Some(_)) => sizes.entry(size).or_default().push(file),
                    _ => report.skipped += 1,
                },
                EntryKind::Unknown => report.skipped += 1,
                _ => {},
            }
        }
    }
    Ok(sizes)
}

pub(in crate::comparison) struct Group {
    pub(in crate::comparison) start: usize,
    pub(in crate::comparison) count: usize,
    members: Vec<Candidate>,
}

impl Group {
    pub(in crate::comparison) async fn prepare(
        self,
        newest: bool,
        cx: OpContext,
    ) -> Result<String, VfsError> {
        let keep = if newest { self.members.last() } else { self.members.first() }
            .ok_or_else(|| invalid("empty duplicate group"))?;
        let mut sources = Vec::new();
        for entry in &self.members {
            cx.copy_step().await?;
            if stamp(&entry.file, &cx).await? != entry.changed {
                return Err(invalid("duplicate changed before review"));
            }
            if entry.file.identity != keep.file.identity {
                if !same_bytes(&keep.file, &entry.file, &cx).await? {
                    return Err(invalid("no longer duplicates"));
                }
                sources.push(crate::copy_sources::Source {
                    uri: entry.file.uri.clone(),
                    expected: entry.file.identity,
                });
            }
        }
        for entry in &self.members {
            cx.copy_step().await?;
            if stamp(&entry.file, &cx).await? != entry.changed {
                return Err(invalid("duplicate changed during review"));
            }
        }
        if sources.is_empty() {
            return Err(invalid("no duplicate targets"));
        }
        crate::copy_sources::encode(&sources).map_err(|_| invalid("duplicate source limit"))
    }
}

async fn publish(
    group: Vec<Candidate>,
    size: u64,
    cx: &OpContext,
    report: &mut Report,
) -> Result<(), VfsError> {
    if group.len() < 2 {
        return Ok(());
    }
    let mut copies = BTreeMap::new();
    for candidate in group {
        cx.check()?;
        let file = candidate.file;
        if stamp(&file, cx).await.ok() != Some(candidate.changed) {
            report.skipped += 1;
            continue;
        }
        let id = file.identity.ok_or_else(|| invalid("missing identity"))?;
        copies
            .entry((id.device_major, id.device_minor, id.inode))
            .or_insert_with(Vec::new)
            .push(Candidate { file, changed: candidate.changed });
    }
    if copies.len() < 2 {
        return Ok(());
    }
    // Keep an inode that has names outside this tree, if possible.
    let removable = copies
        .values()
        .filter(|names| {
            names.first().and_then(|f| f.file.links).map(|n| n as usize) == Some(names.len())
        })
        .count();
    let extra = removable.min(copies.len() - 1) as u64;
    let saving = size.checked_mul(extra).ok_or_else(|| invalid("duplicate size overflow"))?;
    report.savings =
        report.savings.checked_add(saving).ok_or_else(|| invalid("duplicate total overflow"))?;
    report.sets += 1;
    let unique = copies.len();
    let mut members: Vec<_> = copies.into_values().flatten().collect();
    members
        .sort_by_cached_key(|c| (c.file.modified.map(|t| (t.sec, t.nsec)), c.file.uri.to_string()));
    let start = report.groups[0].len();
    let paths = members.len();
    // Only group headers (including page continuations) need the source URI.
    // Use the lossless URI, never reconstruct a path from a display label.
    let preview = members.iter().find_map(|candidate| {
        let uri = candidate.file.uri.to_string();
        let (_, ext) = uri.rsplit_once('.')?;
        ["png", "jpg", "jpeg", "gif", "webp", "bmp"]
            .iter()
            .any(|suffix| ext.eq_ignore_ascii_case(suffix))
            .then_some(uri)
    });
    for (index, candidate) in members.iter().enumerate() {
        let file = &candidate.file;
        let header = index == 0 || (start + index).is_multiple_of(100);
        report.groups[0].push(
            serde_json::json!({
                "preview": if header { preview.as_deref() } else { None },
                "path": file.label, "set": report.sets, "size": size.to_string(),
                "linked": file.links.is_some_and(|n| n > 1),
                "paths": paths, "copies": unique, "saving": saving.to_string(),
                "oldest": members.first().is_some_and(|c| c.file.identity == file.identity),
                "newest": members.last().is_some_and(|c| c.file.identity == file.identity)
            })
            .to_string(),
        );
    }
    report.duplicates.push(Group { start, count: paths, members });
    Ok(())
}

pub(in crate::comparison) async fn scan(root: Uri, cx: OpContext) -> Result<Report, VfsError> {
    let mut report = Report::default();
    let sizes = collect(root, &cx, &mut report).await?;
    for (size, files) in sizes.into_iter().rev().filter(|(_, files)| files.len() > 1) {
        let mut buckets = BTreeMap::<u64, Vec<Vec<Candidate>>>::new();
        'files: for file in files {
            cx.copy_step().await?;
            let Ok((hash, candidate)) = digest(file, &cx).await else {
                report.skipped += 1;
                continue;
            };
            let groups = buckets.entry(hash).or_default();
            for group in groups.iter_mut() {
                let Some(reference) = group.first() else { continue };
                match same_bytes(&reference.file, &candidate.file, &cx).await {
                    Ok(true) => {
                        group.push(candidate);
                        continue 'files;
                    },
                    Ok(false) => {},
                    Err(_) => {
                        report.skipped += 1;
                        continue 'files;
                    },
                }
            }
            groups.push(vec![candidate]);
        }
        for group in buckets.into_values().flatten() {
            publish(group, size, &cx, &mut report).await?;
        }
    }
    cx.check()?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_core::DirGeneration;
    use std::{fs, os::unix::ffi::OsStrExt};

    #[tokio::test]
    async fn duplicates_count_inodes_and_revalidate_before_publication()
    -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("tree");
        fs::create_dir(&root)?;
        for (name, data) in [
            ("a", "abc"),
            ("b", "abc"),
            ("c", "xyz"),
            ("zero", ""),
            ("empty", ""),
            ("same", "one inode"),
            ("solo", "unique"),
        ] {
            fs::write(root.join(name), data)?;
        }
        fs::hard_link(root.join("a"), root.join("alias"))?;
        fs::hard_link(root.join("same"), root.join("other"))?;
        let uri = Uri::from_absolute_bytes(root.as_os_str().as_bytes())?;
        let cx = OpContext::new(DirGeneration(1));
        let report = scan(uri.clone(), cx.child()).await?;
        assert_eq!(
            (report.sets, report.savings, report.skipped),
            (2, 3, 0),
            "hardlinks and zero-length sets"
        );
        assert_eq!(report.groups[0].len(), 5, "three names and two empty files");
        fs::hard_link(root.join("b"), tmp.path().join("outside-b"))?;
        fs::hard_link(root.join("a"), tmp.path().join("outside-a"))?;
        let result = scan(uri.clone(), cx.child()).await?;
        assert_eq!(result.savings, 0, "external links retain both inodes");
        let mut report = Report::default();
        let mut files = collect(uri.clone(), &cx, &mut report).await?;
        let mut group = Vec::new();
        for file in files.remove(&3).ok_or("size bucket")? {
            if matches!(file.label.as_str(), "a" | "b") {
                group.push(digest(file, &cx).await?.1);
            }
        }
        fs::write(root.join("b"), b"new contents")?;
        publish(group, 3, &cx, &mut report).await?;
        assert_eq!((report.sets, report.skipped), (0, 1), "change invalidates match");
        cx.cancellation.cancel();
        assert!(matches!(scan(uri, cx).await, Err(VfsError::Cancelled)), "cancelled before scan");
        Ok(())
    }
}
