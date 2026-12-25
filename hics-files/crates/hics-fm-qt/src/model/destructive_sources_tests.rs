//! destructive sources tests module (tests).
use super::*;

#[test]
fn tree_trash_admission_refuses_duplicate_and_conflicting_source_records() -> Result<(), String> {
    let source = crate::copy_sources::Source {
        uri: Uri::parse("file:///parent/item").map_err(|error| error.to_string())?,
        expected: Some(hics_fm_vfs::LocalIdentity {
            device_major: 0,
            device_minor: 1,
            inode: 42,
            mount_id: None,
            birth: None,
        }),
    };
    let duplicate = crate::copy_sources::encode(&[source.clone(), source.clone()])?;
    assert!(
        strict_tree_sources(&duplicate).is_err(),
        "duplicate tree sources passed trash admission"
    );
    // The shared decoder's established clipboard/flat behavior is unchanged.
    assert_eq!(destructive_sources(&duplicate)?, vec![source.clone()]);
    let mut conflict = source.clone();
    conflict.expected = conflict.expected.map(|mut identity| {
        identity.inode += 1;
        identity
    });
    assert!(
        strict_tree_sources(&crate::copy_sources::encode(&[source.clone(), conflict])?).is_err(),
        "conflicting identities for one URI passed admission"
    );
    assert_eq!(
        strict_tree_sources(&crate::copy_sources::encode(&[source.clone()])?)?,
        vec![source]
    );
    Ok(())
}

#[test]
fn tree_trash_groups_component_ancestors_without_lossy_prefixes() -> Result<(), String> {
    let identity = hics_fm_vfs::LocalIdentity {
        device_major: 0,
        device_minor: 1,
        inode: 42,
        mount_id: None,
        birth: None,
    };
    let sources =
        [b"/a/raw-\xff/child".as_slice(), b"/a/raw-\xff", b"/a/raw-\xff-other/item", b"/b/file"]
            .into_iter()
            .map(|path| {
                let uri = Uri::from_absolute_bytes(path).map_err(|error| error.to_string())?;
                checked_trash_source(uri, Some(identity)).map_err(|error| error.to_string())
            })
            .collect::<Result<Vec<_>, _>>()?;
    let groups = tree_trash_groups(sources);
    assert_eq!(groups.len(), 3);
    let nested = groups.iter().find(|group| group.len() == 2).ok_or("nested group")?;
    assert_eq!(nested[0].1.as_os_str().as_bytes(), b"/a/raw-\xff");
    assert_eq!(nested[1].1.as_os_str().as_bytes(), b"/a/raw-\xff/child");
    Ok(())
}

#[tokio::test]
async fn tree_trash_preflight_refuses_changed_child_symlink_ancestor_and_cancellation()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let directory = root.path().join("parent");
    std::fs::create_dir(&directory)?;
    std::fs::write(directory.join("child"), b"original")?;
    async fn captured(path: &Path) -> Result<CheckedTrashSource, Box<dyn std::error::Error>> {
        let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
        let metadata = LocalBackend
            .stat(
                &uri,
                hics_fm_vfs::Follow::NoFollow,
                StatSync::Refresh,
                OpContext::new(DirGeneration(1)),
            )
            .await?;
        checked_trash_source(uri, metadata.local_identity).map_err(|error| error.to_string().into())
    }
    let group = vec![captured(&directory).await?, captured(&directory.join("child")).await?];
    let cancellation = CancellationToken::new();
    assert!(
        preflight_tree_trash(&group, 1, &cancellation).await.is_ok(),
        "unchanged captured group refused"
    );
    let mut weaker = group.clone();
    for (_, _, identity) in &mut weaker {
        identity.mount_id = None;
        identity.birth = None;
    }
    assert!(
        preflight_tree_trash(&weaker, 1, &cancellation).await.is_ok(),
        "compatible weaker identity refused"
    );
    // Frozen optional fields may be strengthened by a later observation;
    // these checks do not turn check-then-rename into an atomic inode condition.

    std::fs::write(root.path().join("replacement"), b"replacement")?;
    std::fs::rename(root.path().join("replacement"), directory.join("child"))?;
    assert!(
        preflight_tree_trash(&group, 1, &cancellation).await.is_err(),
        "stale group passed preflight"
    );
    assert_eq!(std::fs::read(directory.join("child"))?, b"replacement");
    std::os::unix::fs::symlink(&directory, root.path().join("link"))?;
    let link = root.path().join("link");
    let linked = vec![captured(&link).await?, captured(&link.join("child")).await?];
    assert!(
        preflight_tree_trash(&linked, 1, &cancellation).await.is_err(),
        "link substitution passed preflight"
    );
    // A selected directory must not cover an entry reached through an
    // unselected intermediate symlink, even when its referent identity matches.
    let outside = root.path().join("outside");
    std::fs::create_dir(&outside)?;
    std::fs::write(outside.join("leaf"), b"outside")?;
    std::os::unix::fs::symlink(&outside, directory.join("via-link"))?;
    let intermediate_link =
        vec![captured(&directory).await?, captured(&directory.join("via-link/leaf")).await?];
    assert!(
        preflight_tree_trash(&intermediate_link, 1, &cancellation).await.is_err(),
        "intermediate symlink passed trash guard"
    );
    std::fs::create_dir(directory.join("nested"))?;
    std::fs::write(directory.join("nested/leaf"), b"inside")?;
    let intermediate_directory =
        vec![captured(&directory).await?, captured(&directory.join("nested/leaf")).await?];
    assert!(
        preflight_tree_trash(&intermediate_directory, 1, &cancellation).await.is_ok(),
        "original intermediate directory refused"
    );
    cancellation.cancel();
    assert!(
        preflight_tree_trash(&[captured(&directory).await?], 1, &cancellation).await.is_err(),
        "cancelled preflight succeeded"
    );
    Ok(())
}

#[test]
fn trash_admission_requires_listed_identity_and_preserves_raw_path() -> Result<(), String> {
    use std::os::unix::ffi::OsStrExt;
    let uri = Uri::from_absolute_bytes(b"/listed/raw-\xff").map_err(|error| error.to_string())?;
    assert!(
        checked_trash_source(uri.clone(), None).is_err(),
        "trash allowed without a listed identity: {uri:?}"
    );
    let expected = hics_fm_vfs::LocalIdentity {
        device_major: 8,
        device_minor: 2,
        inode: 42,
        mount_id: Some(7),
        birth: None,
    };
    let (captured_uri, path, captured_identity) =
        checked_trash_source(uri.clone(), Some(expected)).map_err(|error| error.to_string())?;
    assert_eq!(captured_uri, uri);
    assert_eq!(path.as_os_str().as_bytes(), b"/listed/raw-\xff");
    assert_eq!(captured_identity, expected);
    Ok(())
}

#[test]
fn frozen_sources_require_identity_and_preserve_raw_mixed_parents() -> Result<(), String> {
    for invalid in ["", "[]", "[\"file:///a\"]", r#"[{"uri":"file:///a","identity":null}]"#] {
        assert!(destructive_sources(invalid).is_err(), "invalid frozen selection passed admission");
    }
    let identity = hics_fm_vfs::LocalIdentity {
        device_major: 0,
        device_minor: 1,
        inode: u64::MAX,
        mount_id: None,
        birth: None,
    };
    let sources = vec![
        crate::copy_sources::Source {
            uri: Uri::from_absolute_bytes(b"/one/raw-\xff").map_err(|e| e.to_string())?,
            expected: Some(identity),
        },
        crate::copy_sources::Source {
            uri: Uri::parse("file:///two/link").map_err(|e| e.to_string())?,
            expected: Some(identity),
        },
    ];
    let captured = crate::copy_sources::encode(&sources)?;
    assert_eq!(destructive_sources(&captured)?, sources);
    let names: Vec<String> = serde_json::from_str(&source_names_snapshot(&captured)?)
        .map_err(|error| error.to_string())?;
    assert_eq!(
        names,
        vec![
            EntryName::new(b"raw-\xff".to_vec())
                .map_err(|e| e.to_string())?
                .display_one_line()
                .into_owned(),
            "link".into()
        ]
    );
    // Full confirmation count is preserved beyond Tree's short display summary.
    let many = (0..75)
        .map(|index| {
            Ok(crate::copy_sources::Source {
                uri: Uri::parse(&format!("file:///parent-{index}/item-{index}"))
                    .map_err(|error| error.to_string())?,
                expected: Some(identity),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let labels: Vec<String> =
        serde_json::from_str(&source_names_snapshot(&crate::copy_sources::encode(&many)?)?)
            .map_err(|error| error.to_string())?;
    assert_eq!(labels.len(), 75);
    let duplicated = crate::copy_sources::encode(&[sources[0].clone(), sources[0].clone()])?;
    assert_eq!(destructive_sources(&duplicated)?.len(), 1);
    let mut conflicting = sources[0].clone();
    conflicting.expected.as_mut().ok_or("identity")?.inode = 1;
    assert!(
        destructive_sources(&crate::copy_sources::encode(&[sources[0].clone(), conflicting])?)
            .is_err(),
        "conflicting frozen sources allowed"
    );
    Ok(())
}
