//! Count actual requests, including any hidden transport retries.
use super::*;
use tokio::{io::AsyncReadExt, net::TcpListener};

#[tokio::test]
async fn dav_denial_is_terminal() -> std::result::Result<(), Box<dyn std::error::Error>> {
    for status in [401, 403] {
        for upload in [false, true] {
            let server = TcpListener::bind("127.0.0.1:0").await?;
            let url = Url::parse(&format!("http://{}/file", server.local_addr()?))?;
            crate::native::ensure_tls_provider();
            let client = Client::builder().no_proxy().build()?;
            let mut file = tokio::fs::File::from_std(tempfile::tempfile()?);
            let stamp = identity(&file.metadata().await?);
            let mut repeats = 0;
            let row = Entry {
                label: "file".into(),
                url,
                directory: false,
                etag: None,
                listed_size: None,
                sftp_mtime: None,
                confirmed_file: true,
            };
            let operation = async {
                if upload {
                    upload::stage_file(
                        &client,
                        "test",
                        "",
                        &row.url,
                        &mut file,
                        stamp,
                        &mut upload::Attempts::new(&mut |_| repeats += 1),
                    )
                    .await
                    .map(|_| ())
                } else {
                    download_dav(
                        &flow::Flow::new(4, 8),
                        &client,
                        "test",
                        "",
                        &row,
                        &mut || repeats += 1,
                        &mut file,
                    )
                    .await
                }
            };
            let mut methods = Vec::new();
            let serve = async {
                while methods.len() < 3 {
                    let (mut stream, _) = server.accept().await?;
                    let mut bytes = Vec::new();
                    while !bytes.ends_with(b"\r\n\r\n") {
                        assert!(bytes.len() < 8192);
                        bytes.push(stream.read_u8().await?);
                    }
                    let method = String::from_utf8(bytes)?
                        .split_whitespace()
                        .next()
                        .ok_or("method")?
                        .to_owned();
                    let code = if method == "OPTIONS" { 200 } else { status };
                    methods.push(method);
                    assert!(methods.len() <= 2);
                    stream.write_all(format!("HTTP/1.1 {code} Test\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()).await?;
                    stream.shutdown().await?;
                }
                Ok::<(), Box<dyn std::error::Error>>(())
            };
            tokio::select! {
                outcome = operation => assert_eq!(outcome.map_err(crate::StorageError::code),Err("signIn")),
                result = serve => result?,
                () = tokio::time::sleep(Duration::from_secs(3)) => panic!("request stalled"),
            }
            assert_eq!(repeats, 0);
            assert_eq!(methods, if upload { vec!["OPTIONS", "PUT"] } else { vec!["GET"] });
        }
    }
    Ok(())
}
