//! Observe the actual peer, not just the model's busy property.
use super::*;
use crate::native::Browser;
use tokio::{io::AsyncReadExt, net::TcpListener};
use tokio_util::sync::CancellationToken;

#[tokio::test]
async fn leave_stalled_connections() -> std::result::Result<(), Box<dyn std::error::Error>> {
    // A profile is immutable process-wide. Other network tests must not inherit it.
    const CHILD: &str = "HICS_TEST_LEAVE_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let child = std::process::Command::new(std::env::current_exe()?)
            .args(["--exact", "metrics::leave::leave_stalled_connections", "--nocapture"])
            .env(CHILD, "1")
            .output()?;
        assert!(
            child.status.success() && String::from_utf8_lossy(&child.stdout).contains("1 passed"),
            "isolated leave probe failed or skipped: {child:?}"
        );
        println!("{}", String::from_utf8_lossy(&child.stdout));
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    crate::StoragePaths::new(
        root.join("config"),
        root.join("cache"),
        root.join("data"),
        root.join("state"),
        None,
    )?
    .install()?;
    for protocol in ["s3", "davs", "smb", "ftps", "ftp"] {
        let listener = TcpListener::bind("127.0.0.2:0").await?;
        let url = format!("{protocol}://{}/fixture/", listener.local_addr()?);
        let index = scheme(protocol);
        let token = CancellationToken::new();
        let work = Scope(Some((index, "list", None))).observe(async {
            Browser::connect(&url, "fixture".into(), zeroize::Zeroizing::new("fixture".into()))
                .await
                .map(|(_, view)| view)
        });
        let mut running = Box::pin(until_leave(&token, work));
        let mut peer = tokio::select! {
            result=&mut running=>return Err(format!("{protocol}: ended before admission: {result:?}").into()),
            accepted=tokio::time::timeout(Duration::from_secs(5),listener.accept())=>accepted??.0
        };
        assert_eq!(ACTIVE[index].load(Ordering::Relaxed), 1);
        let start = Instant::now();
        token.cancel();
        tokio::time::timeout(Duration::from_millis(100), async {
            assert!(running.await.is_none());
            assert_eq!(ACTIVE[index].load(Ordering::Relaxed), 0);
            let mut bytes = [0; 4096];
            loop {
                match peer.read(&mut bytes).await {
                    Ok(0) => break,
                    Ok(_) => {},
                    Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => break,
                    Err(e) => return Err(e),
                }
            }
            Ok::<_, std::io::Error>(())
        })
        .await??;
        println!("{protocol} zero in-flight and peer closed in {:?}", start.elapsed());
        assert!(start.elapsed() <= Duration::from_millis(100));
    }
    Ok(())
}
