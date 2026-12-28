use super::*;
use std::fs;

pub(super) async fn exercise() -> Result<(), Box<dyn std::error::Error>> {
    let base = std::path::PathBuf::from(std::env::args_os().nth(1).ok_or("missing fixture")?);
    let backing = base.join("backing");
    for case in ["size-root", "size-child"] {
        let cancel = case == "size-root";
        fs::create_dir(backing.join(case))?;
        let path = base.join("mount").join(case);
        let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
        let mut cx = OpContext::new(DirGeneration(1));
        cx.deadline = Some(Instant::now() + Duration::from_secs(if cancel { 6 } else { 2 }));
        let mut op = LocalBackend.directory_size(&uri, cx.child());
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
    }
    println!("PASS mounted tree size root cancelled and child timed out during local navigation");
    Ok(())
}
