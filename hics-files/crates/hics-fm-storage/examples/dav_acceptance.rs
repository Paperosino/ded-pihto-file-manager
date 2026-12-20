//! Run only from the isolated loopback DAV test harness.
use hics_fm_storage::native::Browser;
use zeroize::Zeroizing;
type TestResult = Result<(), Box<dyn std::error::Error>>;
fn main() -> TestResult {
    hics_fm_storage::StoragePaths::from_environment()?.install()?;
    tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(exercise())
}
async fn exercise() -> TestResult {
    let port = std::env::var("HICS_DAV_TEST_PORT")?.parse::<u16>()?;
    let root = std::path::PathBuf::from(std::env::var_os("HOME").ok_or("HOME")?);
    if !root.starts_with("/var/tmp/dpfm") || !root.join(".dav-test").is_file() || port < 1024 {
        return Err("isolated server required".into());
    }
    let cloud = std::env::var("HICS_DAV_SERVER")? == "nextcloud";
    let (prefix, user) =
        if cloud { ("/remote.php/dav/files/fixture", "fixture") } else { ("", "") };
    let url = format!("davs://127.0.0.1:{port}{prefix}/docs/");
    let password = Zeroizing::new(std::env::var("HICS_DAV_TEST_PASS")?);
    let (mut browser, view) = Browser::connect(&url, user.into(), password).await?;
    assert_eq!(view["items"].as_array().ok_or("listing")?.len(), 0);
    let source = format!("file://{}/source", root.display());
    let listing = browser.create("upload", -1, &source, "result.bin", None).await?;
    assert_eq!(listing["items"][0]["label"], "result.bin");
    let local = format!("file://{}", root.display());
    browser.download(0, &local).await?;
    assert!(std::fs::read(root.join("source"))? == std::fs::read(root.join("result.bin"))?);
    assert_eq!(listing["items"][0]["guarded"], cloud);
    // Apache returned a weak tag. Nextcloud's test bridge simulates a concurrent edit.
    for action in ["replace", "delete"] {
        assert_eq!(
            browser
                .create(action, 0, &source, "result.bin", None)
                .await
                .err()
                .map(hics_fm_storage::StorageError::code),
            Some("changed")
        );
    }
    if cloud {
        for name in ["interrupted.bin", "lost-ack.bin"] {
            browser.create("upload", -1, &source, name, None).await?;
        }
        assert_eq!(
            browser
                .create("upload", -1, &source, "rejected.bin", None)
                .await
                .err()
                .map(hics_fm_storage::StorageError::code),
            Some("noSpace")
        );
        let interrupt = tokio::sync::Notify::new();
        tokio::select! {
            _=interrupt.notified()=>{},
            result=browser.create_reporting("upload",-1,&source,"cancelled.bin",None,|_|interrupt.notify_one())=>return Err(format!("expected cancellation, got {result:?}").into()),
        }
        // The TLS bridge acknowledges actual server cleanup with a fixture marker.
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            while !root.join(".cleaned").exists() {
                tokio::time::sleep(std::time::Duration::from_millis(30)).await;
            }
        })
        .await?;
    }
    println!("PASS: exact DAV round trip and conditional writes");
    Ok(())
}
