//! Client side of scripts/test-dav-tls.py. Only the local fixture is accepted.
use hics_fm_storage::native::Browser;
use zeroize::Zeroizing;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    hics_fm_storage::StoragePaths::from_environment()?.install()?;
    let port = std::env::var("HICS_DAV_TEST_PORT")?.parse::<u16>()?;
    let mode = std::env::args().nth(1);
    let address = if mode.as_deref() == Some("s3") {
        format!("s3://127.0.0.1:{port}/fixture/")
    } else {
        format!("davs://127.0.0.1:{port}/docs/")
    };
    let start = std::time::Instant::now();
    let result = Browser::connect(&address, String::new(), Zeroizing::new(String::new())).await;
    let slow = std::env::var("HICS_BENCH_PROFILE").as_deref() == Ok("slow");
    if let Ok((browser, _)) = &result {
        assert_eq!(browser.operation_seconds(20), if slow { 40 } else { 20 });
    }
    match mode.as_deref() {
        Some("s3") => assert_eq!(result?.1["scheme"], "s3"),
        Some("ok") => {
            let (_, listing) = result?;
            let elapsed = start.elapsed();
            assert_eq!(listing["scheme"], "https");
            let items = listing["items"].as_array().ok_or("missing listing")?;
            assert_eq!(items.len(), 1000);
            let names = items
                .iter()
                .filter_map(|v| v["label"].as_str())
                .collect::<std::collections::HashSet<_>>();
            for i in 0..1000 {
                assert!(names.contains(format!("item-{i:04}.txt").as_str()));
            }
            // §7.1 LAN budget + 25% tolerance. Include TLS and client setup.
            println!("WebDAV 1000 entries (loopback mTLS): {elapsed:?}");
            if !slow && std::env::var("HICS_TRACE_RUNTIME").as_deref() != Ok("1") {
                let wan = std::env::var("HICS_BENCH_PROFILE").as_deref() == Ok("wan");
                let limit = if wan { 1200 } else { 400 };
                assert!(elapsed <= std::time::Duration::from_millis(limit * 125 / 100));
            }
        },
        Some("bad-key") => {
            assert_eq!(result.err().map(hics_fm_storage::StorageError::code), Some("tlsProfile"))
        },
        Some("reject") => {
            assert_eq!(result.err().map(hics_fm_storage::StorageError::code), Some("connection"))
        },
        _ => return Err("invalid fixture".into()),
    }
    Ok(())
}
