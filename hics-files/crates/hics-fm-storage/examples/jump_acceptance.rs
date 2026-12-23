//! Loopback-only SFTP jump chain companion for scripts/test-jumps.py.
use hics_fm_storage::native::Browser;
use zeroize::Zeroizing;
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    hics_fm_storage::StoragePaths::from_environment()?.install()?;
    let port = std::env::var("HICS_JUMP_TARGET")?.parse::<u16>()?;
    let root = std::path::PathBuf::from(std::env::var_os("HOME").ok_or("fixture home")?);
    if !root.starts_with("/var/tmp/dpfm") || !root.join(".jump-test").is_file() {
        return Err("fixture home".into());
    }
    let url = format!("sftp://127.0.0.1:{port}{}/files/", root.display());
    let result =
        Browser::login(&url, &std::env::var("USER")?, Zeroizing::new(String::new()), true, false)
            .await;
    if let Some(code) = std::env::args().nth(1) {
        assert_eq!(result.err().map(hics_fm_storage::StorageError::code), Some(code.as_str()));
    } else {
        let (mut browser, view) = result?;
        assert_eq!(view["items"][0]["label"], "proof.txt");
        assert_eq!(browser.select(0).await?["preview"], "jump fixture");
    }
    Ok(())
}
