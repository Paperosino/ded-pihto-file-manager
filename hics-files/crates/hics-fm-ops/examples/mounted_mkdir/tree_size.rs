use super::*;
use std::fs;

pub(super) fn fields(
    uri: &Uri,
    id: hics_fm_vfs::LocalIdentity,
    cache: &std::path::Path,
    config: &std::path::Path,
) -> Option<Vec<u8>> {
    use std::os::unix::fs::MetadataExt;
    let path = std::path::Path::new(std::ffi::OsStr::from_bytes(uri.local_bytes()));
    let ino = fs::metadata(path).ok()?.ino();
    (ino == id.inode
        && cache == std::path::Path::new("/cache")
        && config == std::path::Path::new("/config"))
    .then(|| ino.to_le_bytes().to_vec())
}

async fn custom(
    uri: &Uri,
    id: hics_fm_vfs::LocalIdentity,
    cx: OpContext,
) -> Result<Vec<u8>, VfsError> {
    hics_fm_backend_local::inspect_fields(
        uri,
        id,
        cx,
        std::path::Path::new("/cache"),
        std::path::Path::new("/config"),
    )
    .await
}

pub(super) async fn exercise() -> Result<(), Box<dyn std::error::Error>> {
    let base = std::path::PathBuf::from(std::env::args_os().nth(1).ok_or("missing fixture")?);
    let backing = base.join("backing");
    for case in [
        "size-root",
        "size-child",
        "inspect-cancel",
        "inspect-timeout",
        "fields-cancel",
        "fields-timeout",
        "readacl-cancel",
        "readacl-timeout",
    ] {
        let cancel =
            matches!(case, "size-root" | "inspect-cancel" | "fields-cancel" | "readacl-cancel");
        fs::create_dir(backing.join(case))?;
        let path = base.join("mount").join(case);
        let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
        let inspect = !case.starts_with("size-");
        let expected = if inspect {
            Some(
                LocalBackend
                    .stat(
                        &uri,
                        Follow::NoFollow,
                        StatSync::Refresh,
                        OpContext::new(DirGeneration(1)),
                    )
                    .await?
                    .local_identity
                    .ok_or("no directory identity")?,
            )
        } else {
            None
        };
        let mut cx = OpContext::new(DirGeneration(1));
        cx.deadline = Some(Instant::now() + Duration::from_secs(if cancel { 6 } else { 2 }));
        let child = cx.child();
        let target = uri.clone();
        let mut op = Box::pin(async move {
            if let Some(id) = expected {
                if case.starts_with("readacl-") {
                    return LocalBackend.access_acl(&target, child).await.map(|_| ());
                }
                if case.starts_with("fields-") {
                    return custom(&target, id, child).await.map(|_| ());
                }
                hics_fm_backend_local::inspect_file(target, id, child).await.map(|_| ())
            } else {
                LocalBackend.directory_size(&target, child).await.map(|_| ())
            }
        });
        let marker = backing.join(format!("entered-{case}"));
        timeout(Duration::from_secs(3), async {
            while !marker.try_exists()? {
                tokio::select! {
                    result=&mut op=>return Err(format!("early {case} {result:?}").into()),
                    ()=sleep(Duration::from_millis(10))=>{}
                }
            }
            Ok::<_, Box<dyn std::error::Error>>(())
        })
        .await??;
        let local = Uri::from_absolute_bytes(base.as_os_str().as_bytes())?;
        let ready = timeout(
            Duration::from_secs(1),
            LocalBackend.prepare_open(&local, OpContext::new(DirGeneration(2))),
        )
        .await??;
        assert!(matches!(ready, hics_fm_backend_local::PreparedOpen::Directory(_)));
        if cancel {
            cx.cancellation.cancel();
        }
        let result = timeout(Duration::from_secs(if cancel { 1 } else { 3 }), op).await;
        fs::write(backing.join(format!("release-{case}")), b"")?;
        let result = result?;
        assert!(
            matches!(
                (cancel, &result),
                (true, Err(VfsError::Cancelled)) | (false, Err(VfsError::Timeout))
            ),
            "{case}: {result:?}"
        );
        if let Some(id) = expected {
            if case.starts_with("readacl-") {
                let v = LocalBackend.access_acl(&uri, OpContext::new(DirGeneration(3))).await?;
                assert!(!v.extended && v.entries.is_empty(), "{case}: unexpected ACL {v:?}");
                continue;
            }
            if case.starts_with("fields-") {
                assert_eq!(
                    custom(&uri, id, OpContext::new(DirGeneration(3))).await?,
                    id.inode.to_le_bytes(),
                    "{case}: retry"
                );
                continue;
            }
            let mut other = id;
            other.inode ^= 1;
            let changed = hics_fm_backend_local::inspect_file(
                uri.clone(),
                other,
                OpContext::new(DirGeneration(3)),
            )
            .await;
            assert!(
                matches!(changed, Err(VfsError::SourceChanged { .. })),
                "{case} accepted wrong identity: {changed:?}"
            );
            let value =
                hics_fm_backend_local::inspect_file(uri, id, OpContext::new(DirGeneration(3)))
                    .await?;
            assert_eq!(value.stat.local_identity, Some(id), "{case}: retry identity");
        }
    }
    println!(
        "PASS mounted properties, access ACL and fields cancelled and timed out, retry identity preserved"
    );
    println!("PASS mounted tree size root cancelled and child timed out during local navigation");
    Ok(())
}
