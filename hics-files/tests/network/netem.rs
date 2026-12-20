//! Mutate only a newly isolated, disposable loopback namespace. Neither the
//! original network nor a manually invoked child runs ip or tc directly.
use super::*;
use std::process::Command;

#[tokio::test]
async fn measured_delay_reduces_admission() -> std::io::Result<()> {
    let socket = tokio::net::UdpSocket::bind("127.0.0.1:0").await?;
    socket.connect(socket.local_addr()?).await?;
    let measure = || async {
        socket.send(b"x").await.map_err(|_| crate::StorageError::Connection)?;
        let mut byte = [0; 1];
        tokio::time::timeout(Duration::from_secs(2), socket.recv(&mut byte))
            .await
            .map_err(|_| crate::StorageError::Timeout)?
            .map_err(|_| crate::StorageError::Connection)?;
        Ok(())
    };
    let flow = Flow::new(8, 16);
    if let Ok(base) = std::env::var("HICS_NETEM_BASE_NS") {
        let nanos = base.parse().map_err(std::io::Error::other)?;
        flow.lock().feedback(16, 0, Duration::from_nanos(nanos), true);
        let now = Instant::now();
        assert_eq!(flow.run(measure()).await, Ok(()));
        assert!(now.elapsed() >= Duration::from_millis(180));
        assert_eq!(flow.current(), 4);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let (_, link) = super::super::link::dial(listener.local_addr()?).await?;
        assert_eq!(link.seconds(8), 16);
        assert_eq!(link.window(32), 1);
        assert_eq!(link.chunk(65536), 16384);
        assert_eq!(link.chunk(8192), 8192);
        assert_eq!(Link::measured(Duration::from_millis(300)).window(8), 8);
        println!("NETEM-PASS");
        return Ok(());
    }
    for _ in 0..3 {
        assert_eq!(flow.run(measure()).await, Ok(()));
    }
    let baseline = flow.lock().baseline.ok_or(std::io::ErrorKind::InvalidData)?;
    let output = Command::new("unshare")
        .args([
            "--user",
            "--map-root-user",
            "--net",
            "bash",
            "-ec",
            r#"ip link set dev lo up
           tc qdisc add dev lo root netem delay 200ms
           exec "$@""#,
            "netem",
        ])
        .arg(std::env::current_exe()?)
        .args(["--exact", "native::flow::netem::measured_delay_reduces_admission", "--nocapture"])
        .env("HICS_NETEM_BASE_NS", baseline.as_nanos().to_string())
        .output()?;
    assert!(output.status.success(), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stdout).contains("NETEM-PASS"));
    Ok(())
}
