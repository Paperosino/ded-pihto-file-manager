//! A speculative window must never publish an unpolled suffix.
use hics_fm_backend_local::{LocalBackend, install_mount_reader, mounted_read_process};
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{CopyFileOptions, CopyPause, Follow, OpContext, StatSync, VfsBackend, VfsError};
use std::{fs, path::Path, sync::Arc, time::Duration};

fn uri(p: &Path) -> Result<Uri, hics_fm_core::UriError> {
    Uri::from_absolute_bytes(p.as_os_str().as_encoded_bytes())
}

#[tokio::test]
async fn only_the_polled_prefix_can_publish() -> Result<(), Box<dyn std::error::Error>> {
    install_mount_reader();
    assert!(mounted_read_process().is_none(), "test must run as the parent");
    let tmp = tempfile::tempdir()?;
    let dst = tmp.path().join("dst");
    fs::create_dir(&dst)?;
    let dir = uri(&dst)?;
    let mut cx = OpContext::new(DirGeneration(1));
    cx.batch_directory = Some((dir.clone(), Arc::new(fs::File::open(&dst)?)));
    let mut policy = CopyFileOptions::private_data();
    policy.expected_target_parent = LocalBackend
        .stat(&dir, Follow::NoFollow, StatSync::Refresh, cx.child())
        .await?
        .local_identity;
    let mut files = vec![];
    for i in 0..32_u8 {
        let path = tmp.path().join(i.to_string());
        fs::write(&path, [i])?;
        let src = uri(&path)?;
        policy.expected_source = LocalBackend
            .stat(&src, Follow::NoFollow, StatSync::Refresh, cx.child())
            .await?
            .local_identity;
        files.push((src, uri(&dst.join(i.to_string()))?, policy, 1));
    }
    files[4].2.strict_durability = true;
    assert!(LocalBackend.stage_window(&files, &cx).is_none(), "strict window must decline");
    files[4].2.strict_durability = false;
    let pause = Arc::new(CopyPause::default());
    cx.copy_pause = Some(pause.clone());
    pause.request(true);
    let mut changes = pause.subscribe();
    let mut window = LocalBackend.stage_window(&files, &cx).ok_or("local window declined")?;
    tokio::time::timeout(
        Duration::from_secs(3),
        changes.wait_for(|o| o.status() == hics_fm_vfs::PauseStatus::Paused),
    )
    .await??;
    assert_eq!(fs::read_dir(&dst)?.count(), 0, "pause must precede publication");
    pause.request(false);
    let first = window.pop_front().ok_or("missing first")?.await?;
    assert!(matches!(first.observation, Some(Ok(_))), "published name observed");
    assert_eq!(fs::read(dst.join("0"))?, [0], "first byte");
    fs::write(dst.join("1"), b"occupied")?;
    let second = window.pop_front().ok_or("missing second")?.await;
    assert!(second.is_err(), "a concurrent creator wins");
    drop(window);
    assert_eq!(fs::read(dst.join("1"))?, b"occupied", "never replace a concurrent file");
    let mut next = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if let Some(window) = LocalBackend.stage_window(&files, &cx) {
                break window;
            }
            tokio::task::yield_now().await;
        }
    })
    .await?;
    cx.cancellation.cancel();
    let cancelled = next.pop_front().ok_or("missing cancellation probe")?.await;
    assert!(matches!(cancelled, Err(VfsError::Cancelled)), "cancellation wins before publication");
    drop(next);
    assert_eq!(fs::read_dir(dst)?.count(), 2, "unpolled suffix must remain absent");
    Ok(())
}
