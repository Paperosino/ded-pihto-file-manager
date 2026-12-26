//! Companion to the disposable MinIO fixture. No external endpoint is accepted.
use hics_fm_storage::native::Browser;
use object_store::{ObjectStoreExt, aws::AmazonS3Builder, path::Path};
use zeroize::Zeroizing;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    hics_fm_storage::StoragePaths::from_environment()?.install()?;
    let port = std::env::var("HICS_S3_PORT")?.parse::<u16>()?;
    let secret = Zeroizing::new(std::env::var("HICS_S3_FIXTURE")?);
    let endpoint = format!("127.0.0.1:{port}");
    hics_fm_storage::native::ensure_tls_provider();
    let bucket = AmazonS3Builder::new()
        .with_endpoint(format!("https://{endpoint}"))
        .with_bucket_name("fixture")
        .with_access_key_id("fixture")
        .with_secret_access_key(secret.as_str())
        .with_region("us-east-1")
        .build()?;
    let prefix = format!("race-{:016x}", getrandom::u64().map_err(|_| "fixture id")?);
    let origin = Path::parse(format!("{prefix}/a.txt"))?;
    let occupied = Path::parse(format!("{prefix}/b.txt"))?;
    let url = format!("s3://{endpoint}/fixture/{prefix}/");
    let original = bucket.put(&origin, "alpha".into()).await?;
    let (mut browser, view) = Browser::connect(&url, "fixture", secret.clone()).await?;
    assert_eq!(view["items"][0]["label"], "a.txt");
    let other = bucket.put(&occupied, "bravo".into()).await?;
    assert_eq!(
        browser
            .create("rename", 0, "", "b.txt", None)
            .await
            .err()
            .map(hics_fm_storage::StorageError::code),
        Some("exists")
    );
    assert_eq!(bucket.head(&origin).await?.version, original.version);
    assert_eq!(bucket.head(&occupied).await?.version, other.version);
    let local = tempfile::tempdir_in("/var/tmp/dpfm")?;
    let path = local.path().join("payload.bin");
    std::fs::write(&path, b"must not replace an existing object")?;
    let uri = format!("file://{}", path.display());
    let conflict = browser.create("upload", -1, &uri, "b.txt", None).await;
    assert_eq!(conflict.err().map(hics_fm_storage::StorageError::code), Some("exists"));
    assert_eq!(bucket.head(&occupied).await?.version, other.version);
    let changed = bucket.put(&origin, "gamma".into()).await?;
    let (outcome, cause) =
        hics_fm_storage::protocol::diagnosed(browser.create("rename", 0, "", "c.txt", None)).await;
    assert_eq!(outcome.err().map(hics_fm_storage::StorageError::code), Some("changed"));
    assert!(matches!(cause, Some(hics_fm_vfs::VfsError::Protocol { scheme: "S3", reason: 412 })));
    assert_eq!(bucket.head(&origin).await?.version, changed.version);
    let third = Path::parse(format!("{prefix}/c.txt"))?;
    assert!(matches!(bucket.head(&third).await, Err(object_store::Error::NotFound { .. })));
    drop(browser);
    let body: Vec<u8> = (0..=250_u8).cycle().take(17 * 1024 * 1024 + 7).collect();
    bucket.put(&origin, body.clone().into()).await?;
    let (mut large, _) = Browser::connect(&url, "fixture", secret).await?;
    let temp = tempfile::tempdir_in("/var/tmp/dpfm")?;
    large.download(0, &format!("file://{}", temp.path().display())).await?;
    assert!(std::fs::read(temp.path().join("a.txt"))? == body);
    println!("PASS: conditional S3 ranges, 17 MiB and 7 bytes");
    println!("PASS: MinIO rejects stale source and occupied target after listing");
    Ok(())
}
