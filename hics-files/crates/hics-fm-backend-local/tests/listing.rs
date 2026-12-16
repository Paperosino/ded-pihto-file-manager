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
    assert!(completed);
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
    assert!(entries.iter().any(|e| e.name.as_bytes() == b"broken" && e.kind == EntryKind::Symlink));
    assert!(entries.iter().any(|e| e.name.as_bytes() == raw.as_bytes() && e.size == Some(7)));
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

#[tokio::test]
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
    assert!(stream.next().await.transpose()?.is_some());
    token.cancel();
    assert!(matches!(stream.next().await, Some(Err(VfsError::Cancelled))));
    tokio::time::timeout(Duration::from_secs(3), stream.close()).await??;
    Ok(())
}

#[tokio::test]
async fn missing_directory_and_expired_deadline_are_errors()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let uri = Uri::from_absolute_bytes(dir.path().join("missing").as_os_str().as_bytes())?;
    let mut stream =
        LocalBackend.list(&uri, ListOptions::default(), OpContext::new(DirGeneration(1)))?;
    assert!(matches!(stream.next().await, Some(Err(VfsError::NotFound { .. }))));
    stream.close().await?;
    let mut context = OpContext::new(DirGeneration(2));
    context.deadline = Some(Instant::now());
    assert!(matches!(
        LocalBackend.list(&uri, ListOptions::default(), context),
        Err(VfsError::Timeout)
    ));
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
    assert!(original.is_some());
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
        assert!(
            expected.matches_observation(actual),
            "Cached listing weakened identity for {:?}: {expected:?} -> {actual:?}",
            before.name
        );
        assert!(actual.matches_observation(expected));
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
        assert!(!id.matches_observation(changed));
        changed = id;
        changed.device_major ^= 1;
        assert!(!id.matches_observation(changed));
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
    assert!(handle.read_at(8, 1, cx()).await?.is_empty());
    assert!(handle.read_at(u64::MAX, 2, cx()).await.is_err());
    assert!(handle.read_at(0, u32::MAX, cx()).await.is_err());
    let cancelled = cx();
    cancelled.cancellation.cancel();
    assert!(matches!(second.read_at(0, 1, cancelled).await, Err(VfsError::Cancelled)));
    second.close();
    handle.close();
    assert!(handle.read_at(0, 1, cx()).await.is_err());
    fs::remove_file(&leaf)?;
    symlink("saved", &leaf)?;
    assert!(LocalBackend.open_read(&uri, cx()).await.is_err());
    Ok(())
}
