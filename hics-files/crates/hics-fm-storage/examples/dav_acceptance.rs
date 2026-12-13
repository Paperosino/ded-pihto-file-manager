//! Run only from the isolated loopback DAV test harness.
use hics_fm_storage::native::Browser;
use zeroize::Zeroizing;
type TestResult = Result<(), Box<dyn std::error::Error>>;
fn main() -> TestResult {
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
            browser.create(action, 0, &source, "result.bin", None).await.err(),
            Some("changed")
        );
    }
    if cloud {
        assert_eq!(
            browser.create("upload", -1, &source, "interrupted.bin", None).await.err(),
            Some("connection")
        );
    }
    println!("PASS: exact DAV round trip and conditional writes");
    Ok(())
}
