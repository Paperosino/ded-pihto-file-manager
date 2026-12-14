use super::*;

#[tokio::test]
async fn leave_ftp_while_waiting_for_greeting()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    use tokio::io::AsyncReadExt;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("ftp://{}/", listener.local_addr()?);
    let mut pending =
        Box::pin(Browser::connect(&url, "anonymous".into(), Zeroizing::new(String::new())));
    let (mut peer, _) = tokio::select! {
        _ = &mut pending => panic!("completed without greeting"),
        result = tokio::time::timeout(Duration::from_secs(5),listener.accept()) => result??,
    };
    let start = std::time::Instant::now();
    drop(pending);
    assert_eq!(tokio::time::timeout(Duration::from_millis(100), peer.read(&mut [0])).await??, 0);
    assert!(start.elapsed() <= Duration::from_millis(100));
    println!("FTP closed in {:?}", start.elapsed());
    Ok(())
}

#[tokio::test]
async fn leave_ftp_during_list_closes_both_channels()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;
    let control = TcpListener::bind("127.0.0.1:0").await?;
    let data = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("ftp://{}/", control.local_addr()?);
    let mut pending =
        Box::pin(Browser::connect(&url, "anonymous".into(), Zeroizing::new(String::new())));
    let serve = async {
        let mut commands = BufReader::new(control.accept().await?.0);
        commands.get_mut().write_all(b"220 Ready\r\n").await?;
        let passive =
            format!("229 Entering Extended Passive Mode (|||{}|)\r\n", data.local_addr()?.port());
        loop {
            let mut line = String::new();
            commands.read_line(&mut line).await?;
            let command =
                line.split_whitespace().next().ok_or(std::io::ErrorKind::UnexpectedEof)?;
            let reply = match command {
                "USER" => "230 Logged in\r\n",
                "CWD" => "250 OK\r\n",
                "FEAT" => "500 Not supported\r\n",
                "EPSV" => &passive,
                "LIST" => "150 Sending list\r\n",
                _ => return Err(std::io::ErrorKind::InvalidData.into()),
            };
            commands.get_mut().write_all(reply.as_bytes()).await?;
            if command == "LIST" {
                return Ok::<_, std::io::Error>((commands, data.accept().await?.0));
            }
        }
    };
    let (mut commands, mut contents) = tokio::select! {
        _ = &mut pending => return Err("completed before LIST".into()),
        result = tokio::time::timeout(Duration::from_secs(5),serve) => result??,
    };
    let start = std::time::Instant::now();
    drop(pending);
    tokio::time::timeout(Duration::from_millis(100), async {
        assert_eq!(commands.read(&mut [0]).await?, 0);
        assert_eq!(contents.read(&mut [0]).await?, 0);
        Ok::<_, std::io::Error>(())
    })
    .await??;
    assert!(start.elapsed() <= Duration::from_millis(100));
    println!("FTP control and data closed in {:?}", start.elapsed());
    Ok(())
}
