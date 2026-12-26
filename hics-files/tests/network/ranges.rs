use super::*;
use tokio::{
    io::AsyncReadExt,
    net::{TcpListener, TcpStream},
};
const CHUNK_SIZE: usize = 256 * 1024;
const SIZE: usize = CHUNK_SIZE * 3 + 17;
async fn accept(listener: &TcpListener) -> std::io::Result<(TcpStream, usize, usize)> {
    let (mut s, _) = listener.accept().await?;
    let mut request = Vec::new();
    while !request.ends_with(b"\r\n\r\n") {
        assert!(request.len() < 8192);
        request.push(s.read_u8().await?);
    }
    let headers = String::from_utf8_lossy(&request).to_ascii_lowercase();
    assert!(headers.contains("if-match: \"v1\""));
    let raw = headers
        .lines()
        .find_map(|s| s.strip_prefix("range: bytes="))
        .ok_or(std::io::ErrorKind::InvalidInput)?;
    let (a, b) = raw.split_once('-').ok_or(std::io::ErrorKind::InvalidInput)?;
    Ok((s, a.parse().map_err(std::io::Error::other)?, b.parse().map_err(std::io::Error::other)?))
}
async fn reply(mut s: TcpStream, start: usize, end: usize, tag: &str) -> std::io::Result<()> {
    let n = end - start + 1;
    s.write_all(format!("HTTP/1.1 206 Partial Content\r\nContent-Length: {n}\r\nContent-Range: bytes {start}-{end}/{SIZE}\r\nETag: \"{tag}\"\r\nConnection: close\r\n\r\n").as_bytes()).await?;
    let byte = u8::try_from(start / CHUNK_SIZE).map_err(std::io::Error::other)?;
    s.write_all(&vec![byte; n]).await
}
#[tokio::test]
async fn concurrent_ranges_preserve_order_and_validator()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    for stale in [false, true] {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let url = Url::parse(&format!("http://{}/file", listener.local_addr()?))?;
        let row = Entry {
            url,
            label: "file".into(),
            directory: false,
            sftp_mtime: None,
            confirmed_file: true,
            etag: Some("\"v1\"".into()),
            listed_size: None,
        };
        crate::native::ensure_tls_provider();
        let client = Client::builder().no_proxy().build()?;
        let mut file = tokio::fs::File::from_std(tempfile::tempfile()?);
        let serve = async {
            let (s, a, b) = accept(&listener).await?;
            assert_eq!((a, b), (0, 0));
            reply(s, a, b, "v1").await?;
            let mut requests = Vec::new();
            for _ in 0..4 {
                requests.push(accept(&listener).await?);
            }
            requests.sort_by_key(|(_, a, _)| *a);
            for (i, (s, start, end)) in requests.into_iter().enumerate().rev() {
                assert_eq!(start, 1 + i * CHUNK_SIZE);
                assert_eq!(end, (start + CHUNK_SIZE).min(SIZE) - 1);
                reply(s, start, end, if stale && i == 0 { "v2" } else { "v1" }).await?;
            }
            Ok::<_, std::io::Error>(())
        };
        let mut retries = 0;
        let download = async {
            download_dav(
                &flow::Flow::new(4, 8),
                &client,
                "",
                "",
                &row,
                &mut || retries += 1,
                &mut file,
            )
            .await
        };
        let (done, received) =
            tokio::time::timeout(Duration::from_secs(5), async { tokio::join!(serve, download) })
                .await?;
        done?;
        assert_eq!(retries, 0);
        if stale {
            assert_eq!(received.map_err(crate::StorageError::code), Err("changed"));
            continue;
        }
        received?;
        use tokio::io::AsyncSeekExt;
        file.rewind().await?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).await?;
        assert_eq!(bytes.len(), SIZE);
        for (index, chunk) in bytes[1..].chunks(CHUNK_SIZE).enumerate() {
            assert!(chunk.iter().all(|b| usize::from(*b) == index));
        }
    }
    Ok(())
}

#[tokio::test]
async fn leave_drops_all_four_stalled_ranges() -> std::result::Result<(), Box<dyn std::error::Error>>
{
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let url = Url::parse(&format!("http://{}/file", listener.local_addr()?))?;
    let row = Entry {
        url,
        label: "file".into(),
        directory: false,
        sftp_mtime: None,
        confirmed_file: true,
        etag: Some("\"v1\"".into()),
        listed_size: None,
    };
    crate::native::ensure_tls_provider();
    let client = Client::builder().no_proxy().build()?;
    let mut file = tokio::fs::File::from_std(tempfile::tempfile()?);
    let flow = flow::Flow::new(4, 8);
    let mut retries = 0;
    let mut no_retry = || retries += 1;
    let mut pending =
        Box::pin(download_dav(&flow, &client, "", "", &row, &mut no_retry, &mut file));
    let mut peers = Vec::new();
    tokio::select! {
        _ = &mut pending => panic!("completed before cancellation"),
        result = tokio::time::timeout(Duration::from_secs(5), async {
            let (s,a,b) = accept(&listener).await?;
            reply(s,a,b,"v1").await?;
            for _ in 0..4 { peers.push(accept(&listener).await?.0); }
            Ok::<_,std::io::Error>(())
        }) => result??,
    }
    let start = std::time::Instant::now();
    drop(pending);
    assert_eq!(retries, 0);
    for mut peer in peers {
        assert_eq!(
            tokio::time::timeout_at(
                (start + Duration::from_millis(100)).into(),
                peer.read(&mut [0])
            )
            .await??,
            0
        );
    }
    assert!(start.elapsed() <= Duration::from_millis(100));
    println!("four DAV peers closed in {:?}", start.elapsed());
    Ok(())
}
