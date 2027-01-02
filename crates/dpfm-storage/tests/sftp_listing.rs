//! In-memory SFTP v3 peer. Withhold each page to detect overlapping READDIR.
use std::io::Result;
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};

async fn receive(io: &mut DuplexStream, kind: u8) -> Result<Vec<u8>> {
    let len = io.read_u32().await?;
    assert!((5..4096).contains(&len), "SFTP packet length {len} outside 5..4096");
    let mut packet = vec![0; len as usize];
    io.read_exact(&mut packet).await?;
    assert_eq!(packet[0], kind);
    Ok(packet)
}
async fn reply(io: &mut DuplexStream, kind: u8, request: &[u8], payload: &[u8]) -> Result<()> {
    io.write_u32(5 + u32::try_from(payload.len()).map_err(std::io::Error::other)?).await?;
    io.write_u8(kind).await?;
    io.write_all(&request[1..5]).await?;
    io.write_all(payload).await
}
#[tokio::test]
async fn one_outstanding_readdir_per_handle() -> Result<()> {
    let (client, mut peer) = tokio::io::duplex(4096);
    let reader = tokio::spawn(async move {
        let session = russh_sftp::client::SftpSession::new(client).await?;
        let entries = session.read_dir("/folder").await?;
        Ok::<usize, russh_sftp::client::error::Error>(entries.count())
    });
    let init = receive(&mut peer, 1).await?;
    reply(&mut peer, 2, &init, &[]).await?;
    let open = receive(&mut peer, 11).await?;
    reply(&mut peer, 102, &open, b"\0\0\0\x01\xff").await?;
    for page in 0..=2 {
        let request = receive(&mut peer, 12).await?;
        assert_eq!(&request[5..], b"\0\0\0\x01\xff");
        for _ in 0..4 {
            tokio::select! {
                biased;
                packet=peer.read_u8()=>return Err(std::io::Error::other(format!("concurrent directory request {packet:?}"))),
                _=tokio::task::yield_now()=>{}
            }
        }
        if page == 2 {
            reply(&mut peer, 101, &request, &[0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0]).await?;
        } else {
            reply(
                &mut peer,
                104,
                &request,
                &[0, 0, 0, 1, 0, 0, 0, 1, b'a' + page, 0, 0, 0, 0, 0, 0, 0, 0],
            )
            .await?;
        }
    }
    let close = receive(&mut peer, 4).await?;
    reply(&mut peer, 101, &close, &[0; 12]).await?;
    assert_eq!(reader.await?.map_err(std::io::Error::other)?, 2);
    Ok(())
}
