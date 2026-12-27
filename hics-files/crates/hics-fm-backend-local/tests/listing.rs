//! Real temporary filesystem checks for the listing contract.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{EntryKind, ListOptions, OpContext, VfsBackend, VfsError};
use std::{
    collections::BTreeSet,
    ffi::{OsStr, OsString},
    fs,
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::{MetadataExt, symlink},
    },
    time::{Duration, Instant},
};

#[tokio::test]
async fn listing_preserves_bytes_symlinks_and_generation() -> Result<(), Box<dyn std::error::Error>>
{
    let dir = tempfile::tempdir()?;
    let raw = OsString::from_vec(vec![b'x', 0xff]);
    fs::write(dir.path().join(&raw), b"payload")?;
    fs::create_dir(dir.path().join("folder"))?;
    fs::write(dir.path().join(".hidden"), b"")?;
    symlink("missing", dir.path().join("broken"))?;
    let uri = Uri::from_absolute_bytes(dir.path().as_os_str().as_bytes())?;
    let mut options = ListOptions::default();
    options.stat_all = true;
    options.include_hidden = false;
    let mut stream = LocalBackend.list(&uri, options, OpContext::new(DirGeneration(77)))?;
    let mut entries = Vec::new();
    let mut completed = false;
    while let Some(batch) = stream.next().await {
        let batch = batch?;
        assert_eq!(batch.generation, DirGeneration(77));
        completed |= batch.complete;
        entries.extend(batch.entries);
    }
    stream.close().await?;
    assert!(completed, "generation 77 must deliver its terminal batch");
    for row in &entries {
        let path = dir.path().join(OsStr::from_bytes(row.name.as_bytes()));
        let disk = fs::symlink_metadata(path)?;
        assert_eq!((row.uid, row.gid), (Some(disk.uid()), Some(disk.gid())));
        assert_eq!(row.allocated, Some(disk.blocks() * 512));
        let time = row.modified.ok_or("mtime")?;
        assert_eq!((time.sec, i64::from(time.nsec)), (disk.mtime(), disk.mtime_nsec()));
        let id = row.local_identity.ok_or("identity")?;
        assert_eq!(
            (id.device_major, id.device_minor, id.inode),
            (libc::major(disk.dev()), libc::minor(disk.dev()), disk.ino())
        );
    }
    let names: BTreeSet<_> = entries.iter().map(|e| e.name.as_bytes()).collect();
    assert_eq!(names, BTreeSet::from([raw.as_bytes(), b"folder".as_slice(), b"broken".as_slice()]));
    assert!(
        entries.iter().any(|e| e.name.as_bytes() == b"broken"
            && e.kind == EntryKind::Symlink
            && e.broken_link),
        "broken target must still yield a symlink row, got {entries:?}"
    );
    assert!(
        entries.iter().any(|e| e.name.as_bytes() == raw.as_bytes() && e.size == Some(7)),
        "raw name {raw:?} must have size 7, got {entries:?}"
    );
    // REQ-META-037: `AT_SYMLINK_NOFOLLOW` for every listing entry. A followed stat would
    // report the target's size — and there is no target here, so it would fail outright.
    // The link's own size is the length of its target string ("original" and "missing").
    assert!(
        entries
            .iter()
            .any(|e| e.name.as_bytes() == b"broken" && e.size == Some("missing".len() as u64)),
        "a symlink's size is the length of its target text, not the target's size"
    );
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn cancellation_releases_a_backpressured_producer() -> Result<(), Box<dyn std::error::Error>>
{
    let dir = tempfile::tempdir()?;
    for n in 0..5000 {
        fs::write(dir.path().join(format!("file{n}")), b"")?;
    }
    let uri = Uri::from_absolute_bytes(dir.path().as_os_str().as_bytes())?;
    let context = OpContext::new(DirGeneration(1));
    let token = context.cancellation.clone();
    let mut options = ListOptions::default();
    options.batch_max = 256;
    let mut stream = LocalBackend.list(&uri, options, context)?;
    assert!(
        stream.next().await.transpose()?.is_some(),
        "producer must supply a first batch before cancellation"
    );
    token.cancel();
    assert!(
        matches!(stream.next().await, Some(Err(VfsError::Cancelled))),
        "backpressured stream must report cancellation rather than EOF"
    );
    tokio::time::timeout(Duration::from_secs(3), stream.close()).await??;
    assert_eq!(fs::read_dir(dir.path())?.count(), 5000);
    for n in 0..5000 {
        let metadata = fs::symlink_metadata(dir.path().join(format!("file{n}")))?;
        assert!(metadata.is_file() && metadata.len() == 0, "entry {n} changed");
    }
    Ok(())
}

#[tokio::test]
async fn missing_directory_and_expired_deadline_are_errors()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let uri = Uri::from_absolute_bytes(dir.path().join("missing").as_os_str().as_bytes())?;
    let mut stream =
        LocalBackend.list(&uri, ListOptions::default(), OpContext::new(DirGeneration(1)))?;
    assert!(
        matches!(stream.next().await, Some(Err(VfsError::NotFound { .. }))),
        "missing directory must surface NotFound"
    );
    stream.close().await?;
    let mut context = OpContext::new(DirGeneration(2));
    context.deadline = Some(Instant::now());
    assert!(
        matches!(LocalBackend.list(&uri, ListOptions::default(), context), Err(VfsError::Timeout)),
        "expired generation 2 must be rejected before admission"
    );
    Ok(())
}

async fn observed_entries(
    uri: &Uri,
) -> Result<Vec<hics_fm_vfs::DirEntry>, Box<dyn std::error::Error>> {
    let mut options = ListOptions::default();
    options.stat_all = true;
    let mut stream = LocalBackend.list(uri, options, OpContext::new(DirGeneration(9)))?;
    let mut result = Vec::new();
    while let Some(batch) = stream.next().await {
        result.extend(batch?.entries);
    }
    stream.close().await?;
    Ok(result)
}

#[tokio::test]
async fn object_identity_distinguishes_links_and_atomic_replacement()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("original"), b"first")?;
    fs::hard_link(dir.path().join("original"), dir.path().join("hardlink"))?;
    symlink("original", dir.path().join("symlink"))?;
    let uri = Uri::from_absolute_bytes(dir.path().as_os_str().as_bytes())?;
    let first = observed_entries(&uri).await?;
    let identity = |entries: &[hics_fm_vfs::DirEntry], name: &[u8]| {
        entries.iter().find(|entry| entry.name.as_bytes() == name).and_then(|e| e.local_identity)
    };
    let original = identity(&first, b"original");
    assert!(original.is_some(), "original fixture must provide an identity");
    assert_eq!(original, identity(&first, b"hardlink"));
    assert_ne!(original, identity(&first, b"symlink"));
    let second = observed_entries(&uri).await?;
    assert_eq!(original, identity(&second, b"original"));
    // Keep the old inode alive via hardlink, making this replacement test independent of inode reuse.
    fs::write(dir.path().join("replacement"), b"second")?;
    fs::rename(dir.path().join("replacement"), dir.path().join("original"))?;
    let replaced = observed_entries(&uri).await?;
    assert_ne!(original, identity(&replaced, b"original"));
    assert_eq!(original, identity(&replaced, b"hardlink"));
    Ok(())
}

#[tokio::test]
async fn cached_listing_does_not_weaken_a_refreshed_persistent_identity()
-> Result<(), Box<dyn std::error::Error>> {
    use hics_fm_vfs::StatSync;
    async fn listing(
        uri: &Uri,
        sync: StatSync,
    ) -> Result<Vec<hics_fm_vfs::DirEntry>, Box<dyn std::error::Error>> {
        let mut options = ListOptions::default();
        options.stat_all = true;
        options.stat_sync = sync;
        options.persistent_identity = true;
        let mut stream = LocalBackend.list(uri, options, OpContext::new(DirGeneration(10)))?;
        let mut rows = Vec::new();
        while let Some(batch) = stream.next().await {
            rows.extend(batch?.entries);
        }
        stream.close().await?;
        Ok(rows)
    }
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join(OsString::from_vec(b"raw-\xff".to_vec())), b"payload")?;
    fs::create_dir(dir.path().join("folder"))?;
    symlink("missing", dir.path().join("link"))?;
    let uri = Uri::from_absolute_bytes(dir.path().as_os_str().as_bytes())?;
    let refreshed = listing(&uri, StatSync::Refresh).await?;
    let cached = listing(&uri, StatSync::Cached).await?;
    assert_eq!(refreshed.len(), 3);
    assert_eq!(cached.len(), 3);
    for before in refreshed {
        let after =
            cached.iter().find(|entry| entry.name == before.name).ok_or("entry disappeared")?;
        let expected = before.local_identity.ok_or("fresh identity missing")?;
        let actual = after.local_identity.ok_or("cached identity missing")?;
        let child = uri.join(before.name.as_bytes())?;
        let direct = LocalBackend
            .stat(
                &child,
                hics_fm_vfs::Follow::NoFollow,
                StatSync::Refresh,
                OpContext::new(DirGeneration(11)),
            )
            .await?;
        assert_eq!(
            direct.local_identity,
            Some(actual),
            "listing lost publication identity for {child}"
        );
        assert_eq!(
            direct.local_identity,
            Some(expected),
            "refresh lost publication identity for {child}"
        );
        assert!(
            expected.matches_observation(actual),
            "Cached listing weakened identity for {:?}: {expected:?} -> {actual:?}",
            before.name
        );
        assert!(
            actual.matches_observation(expected),
            "reverse identity check failed for {actual:?} against {expected:?}"
        );
        assert_eq!(before.kind, after.kind);
    }
    Ok(())
}

#[tokio::test]
async fn hardlink_partitions_and_timestamp_boundaries_match_disk()
-> Result<(), Box<dyn std::error::Error>> {
    use std::time::UNIX_EPOCH;
    let root = tempfile::tempdir()?;
    let uri = Uri::from_absolute_bytes(root.path().as_os_str().as_bytes())?;
    // Deterministic varying cardinalities, including non-UTF-8 leaf names.
    for i in 0_u8..24 {
        let file = root.path().join(format!("original-{i}"));
        let handle = fs::File::create(&file)?;
        let instant = match i % 3 {
            0 => UNIX_EPOCH,
            1 => UNIX_EPOCH - Duration::from_nanos(1),
            _ => UNIX_EPOCH + Duration::new(1_600_000_000, 123_456_789),
        };
        handle.set_modified(instant)?;
        for j in 0..(i % 5) {
            fs::hard_link(
                &file,
                root.path().join(OsString::from_vec(vec![0xff, b'A' + i, b'0' + j])),
            )?;
        }
    }
    let rows = observed_entries(&uri).await?;
    assert_eq!(rows.len(), 70);
    let mut groups = vec![];
    for row in rows {
        let disk = fs::symlink_metadata(root.path().join(OsStr::from_bytes(row.name.as_bytes())))?;
        let id = row.local_identity.ok_or("identity")?;
        let t = row.modified.ok_or("mtime")?;
        assert_eq!((t.sec, i64::from(t.nsec)), (disk.mtime(), disk.mtime_nsec()));
        let pair = (disk.dev(), disk.ino());
        for &(other, other_pair) in &groups {
            assert_eq!(
                id.matches_observation(other),
                pair == other_pair,
                "identity partition for {:?}",
                row.name
            );
        }
        groups.push((id, pair));
        let mut changed = id;
        changed.device_minor ^= 1;
        assert!(
            !id.matches_observation(changed),
            "changing the device minor number must separate {id:?} from {changed:?}"
        );
        changed = id;
        changed.device_major ^= 1;
        assert!(
            !id.matches_observation(changed),
            "changing the device major number must separate {id:?} from {changed:?}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn bounded_buffers_and_link_cycles() -> Result<(), Box<dyn std::error::Error>> {
    use hics_fm_vfs::{Follow, StatSync};
    let root = tempfile::tempdir()?;
    let uri = Uri::from_absolute_bytes(root.path().as_os_str().as_bytes())?;
    let cx = || OpContext::new(DirGeneration(22));
    symlink("b", root.path().join("a"))?;
    symlink("a", root.path().join("b"))?;
    let mut options = ListOptions::default();
    assert_eq!(options.dirent_buffer_kib, 64, "default getdents64 buffer in KiB");
    for kib in [0, 31, 257, usize::MAX] {
        options.dirent_buffer_kib = kib;
        assert!(
            matches!(
                LocalBackend.list(&uri, options.clone(), cx()),
                Err(VfsError::InvalidInput(_))
            ),
            "reject {kib} KiB before allocating"
        );
    }
    for kib in [32, 64, 256] {
        options.dirent_buffer_kib = kib;
        options.stat_all = true;
        let mut stream = LocalBackend.list(&uri, options.clone(), cx())?;
        let mut names = BTreeSet::new();
        while let Some(batch) = stream.next().await {
            for entry in batch?.entries {
                assert_eq!(
                    entry.kind,
                    EntryKind::Symlink,
                    "{kib} KiB must not follow {:?}",
                    entry.name
                );
                names.insert(entry.name.as_bytes().to_vec());
            }
        }
        stream.close().await?;
        assert_eq!(
            names,
            BTreeSet::from([b"a".to_vec(), b"b".to_vec()]),
            "{kib} KiB cycle listing"
        );
    }
    let link = uri.join(b"a")?;
    let result = LocalBackend.stat(&link, Follow::Follow, StatSync::Refresh, cx()).await;
    assert!(
        matches!(&result, Err(VfsError::Io{source,..}) if source.raw_os_error() == Some(libc::ELOOP)),
        "cycle {link} expected ELOOP, got {result:?}"
    );
    Ok(())
}

#[tokio::test]
async fn opaque_file_reads_survive_replacement_and_close_all_clones()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let leaf = dir.path().join("original");
    fs::write(&leaf, b"original")?;
    let uri = Uri::from_absolute_bytes(leaf.as_os_str().as_encoded_bytes())?;
    let cx = || OpContext::new(DirGeneration(1));
    let handle = LocalBackend.open_read(&uri, cx()).await?;
    let second = handle.clone();
    fs::rename(&leaf, dir.path().join("saved"))?;
    fs::write(&leaf, b"substitute")?;
    assert_eq!(handle.read_at(2, 3, cx()).await?, b"igi");
    assert_eq!(second.read_at(0, 20, cx()).await?, b"original");
    assert!(handle.read_at(8, 1, cx()).await?.is_empty(), "offset 8 is EOF of the pinned original");
    assert!(
        handle.read_at(u64::MAX, 2, cx()).await.is_err(),
        "offset u64::MAX plus two bytes must be refused"
    );
    assert!(
        handle.read_at(0, u32::MAX, cx()).await.is_err(),
        "length u32::MAX exceeds the bounded read"
    );
    let cancelled = cx();
    cancelled.cancellation.cancel();
    assert!(
        matches!(second.read_at(0, 1, cancelled).await, Err(VfsError::Cancelled)),
        "cancelled read on cloned handle must propagate Cancelled"
    );
    second.close();
    handle.close();
    assert!(handle.read_at(0, 1, cx()).await.is_err(), "closed handle must refuse a one-byte read");
    fs::remove_file(&leaf)?;
    symlink("saved", &leaf)?;
    assert!(
        LocalBackend.open_read(&uri, cx()).await.is_err(),
        "replacement symlink {uri} must not be followed by open_read"
    );
    Ok(())
}

#[tokio::test]
async fn sibling_preflight_keeps_raw_names_order_and_full_identity()
-> Result<(), Box<dyn std::error::Error>> {
    use hics_fm_vfs::{Follow, StatSync, statx_batch};
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let uri = Uri::from_absolute_bytes(root.as_os_str().as_bytes())?;
    let mut files = Vec::new();
    for i in 0..151usize {
        let name = format!("sibling-{i}").into_bytes();
        let path = root.join(OsStr::from_bytes(&name));
        match i {
            63 => {},
            75 => symlink("missing", &path)?,
            _ => fs::write(&path, vec![0; i])?,
        }
        files.push(uri.join(&name)?);
    }
    fs::write(root.join(OsStr::from_bytes(b"raw-\xff")), b"raw bytes")?;
    files.push(uri.join(b"raw-\xff")?);
    let ctx = || OpContext::new(DirGeneration(1));
    let backend = std::sync::Arc::new(LocalBackend);
    let results = statx_batch(
        backend.clone(),
        files.clone(),
        Follow::NoFollow,
        StatSync::Refresh,
        ctx(),
        std::num::NonZeroUsize::new(64).ok_or("invalid concurrency")?,
    )
    .await?;
    assert_eq!(files.len(), results.len(), "one response per input URI including failures");
    for (i, (uri, result)) in files.iter().zip(results).enumerate() {
        if i == 63 {
            assert!(
                matches!(result, Err(VfsError::NotFound { .. })),
                "missing URI at first batch boundary {uri}: {result:?}"
            );
            continue;
        }
        let row = result?;
        let expected = backend.stat(uri, Follow::NoFollow, StatSync::Refresh, ctx()).await?;
        assert_eq!(row.kind, expected.kind, "nofollow type for {uri}");
        assert_eq!(
            row.local_identity, expected.local_identity,
            "device/inode/mount and birth for {uri}"
        );
        assert_eq!(row.size, expected.size, "exact size for {uri}");
    }
    let cancelled = ctx();
    cancelled.cancellation.cancel();
    let stopped =
        backend.stat_siblings(&files, StatSync::Refresh, 64, cancelled).ok_or("not grouped")?.await;
    assert!(
        matches!(stopped, Err(VfsError::Cancelled)),
        "pre-cancelled sibling group must not publish metadata"
    );
    files.push(uri.join(b"nested")?.join(b"leaf")?);
    assert!(
        backend.stat_siblings(&files, StatSync::Refresh, 64, ctx()).is_none(),
        "different parents must not share a directory fd"
    );
    assert_eq!(fs::read(root.join(OsStr::from_bytes(b"raw-\xff")))?, b"raw bytes");
    Ok(())
}

#[tokio::test]
async fn broken_target_is_a_flag() -> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    fs::write(root.path().join("real"), b"data")?;
    for (link, target) in [
        ("ok", "real"),
        ("missing", "/nonexistent"),
        ("cycle", "cycle"),
        ("slashes", "///nonexistent"),
        ("root", "///"),
        ("spaces", "/   nonexistent"),
    ] {
        symlink(target, root.path().join(link))?;
    }
    let uri = Uri::from_absolute_bytes(root.path().as_os_str().as_bytes())?;
    let rows = observed_entries(&uri).await?;
    assert_eq!(rows.len(), 7);
    for row in rows {
        let name = row.name.as_bytes();
        assert_eq!(
            row.broken_link,
            matches!(name, b"missing" | b"cycle" | b"slashes" | b"spaces"),
            "target state for {name:?}"
        );
        if name != b"real" {
            assert_eq!(row.kind, EntryKind::Symlink);
        }
    }
    Ok(())
}

#[tokio::test]
async fn maintenance_stat_policy() -> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    fs::create_dir(root.path().join("scan-child"))?;
    fs::write(root.path().join("scan-child/scan-leaf"), b"cached")?;
    let uri = Uri::from_absolute_bytes(root.path().as_os_str().as_bytes())?;
    LocalBackend.directory_size(&uri, OpContext::new(DirGeneration(2))).await?;
    Ok(())
}
