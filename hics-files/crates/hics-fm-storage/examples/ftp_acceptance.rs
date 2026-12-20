//! Isolated BusyBox FTP checks. The parent process verifies raw bytes on disk.
use hics_fm_storage::native::Browser;
use zeroize::Zeroizing;

type Result = std::result::Result<(), Box<dyn std::error::Error>>;
fn main() -> Result {
    hics_fm_storage::StoragePaths::from_environment()?.install()?;
    tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(run())
}

async fn run() -> Result {
    let port = std::env::var("HICS_FTP_PORT")?.parse::<u16>()?;
    let root = std::path::PathBuf::from(std::env::var_os("HOME").ok_or("HOME")?);
    if !root.starts_with("/var/tmp/dpfm") || !root.join("source").is_file() || port < 1024 {
        return Err("isolated fixture required".into());
    }
    let url = format!("ftp://127.0.0.1:{port}/");
    let (mut browser, listing) =
        Browser::connect(&url, "anonymous".into(), Zeroizing::new(String::new())).await?;
    assert_eq!(listing["items"][0]["label"], "test.txt");
    let folder = format!("file://{}", root.display());
    browser.download(0, &folder).await?;
    let source = format!("{folder}/source");
    let listing = browser.create("upload", -1, &source, "source.bin", None).await?;
    assert_eq!(listing["items"].as_array().ok_or("listing")?.len(), 2);
    Ok(())
}
