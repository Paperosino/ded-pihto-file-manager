//! Client side of scripts/test-dav-tls.py. Only the local fixture is accepted.
use hics_fm_storage::native::Browser;
use zeroize::Zeroizing;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let port = std::env::var("HICS_DAV_TEST_PORT")?.parse::<u16>()?;
    let mode = std::env::args().nth(1);
    let address = if mode.as_deref() == Some("s3") {
        format!("s3://127.0.0.1:{port}/fixture/")
    } else {
        format!("davs://127.0.0.1:{port}/docs/")
    };
    let result = Browser::connect(&address, String::new(), Zeroizing::new(String::new())).await;
    match mode.as_deref() {
        Some("s3") => assert_eq!(result?.1["scheme"], "s3"),
        Some("ok") => {
            let (_, listing) = result?;
            assert_eq!(listing["scheme"], "https");
        },
        Some("bad-key") => assert_eq!(result.err(), Some("tlsProfile")),
        Some("reject") => assert_eq!(result.err(), Some("connection")),
        _ => return Err("invalid fixture".into()),
    }
    Ok(())
}
