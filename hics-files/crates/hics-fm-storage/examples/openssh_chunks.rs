//! OpenSSH subsystem over inherited local pipes, no listener or system account fixture.
use hics_fm_storage::native::pump;
use std::process::Stdio;
use tokio::io::AsyncReadExt;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir_in("/var/tmp/dpfm")?;
    let mut server = tokio::process::Command::new("/usr/lib/ssh/sftp-server")
        .args(["-e", "-l", "DEBUG3"])
        .current_dir(root.path())
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut trace = server.stderr.take().ok_or("stderr")?;
    let log = tokio::spawn(async move {
        let mut text = String::new();
        trace.read_to_string(&mut text).await?;
        Ok::<_, std::io::Error>(text)
    });
    let pipe =
        tokio::io::join(server.stdout.take().ok_or("stdout")?, server.stdin.take().ok_or("stdin")?);
    let session = russh_sftp::client::SftpSession::new(pipe).await?;
    let data = vec![19u8; 32768 * 4 + 27];
    let writer = session.create("payload.bin").await?;
    pump(data.as_slice(), writer).await?;
    let reader = session.open("payload.bin").await?;
    let mut out = Vec::new();
    pump(reader, &mut out).await?;
    assert_eq!(data, out);
    session.close().await?;
    drop(session);
    assert!(
        tokio::time::timeout(std::time::Duration::from_secs(5), server.wait()).await??.success()
    );
    let trace = log.await??;
    for op in ["read \"", "write \""] {
        let lengths = trace
            .lines()
            .filter(|l| l.contains(op))
            .filter_map(|l| l.split_once(" len ")?.1.trim().parse::<usize>().ok())
            .collect::<Vec<_>>();
        assert!(
            lengths.iter().all(|v| *v <= 32768)
                && lengths.iter().filter(|v| **v == 32768).count() >= 4,
            "{op} {lengths:?} {trace}"
        );
    }
    println!("PASS: OpenSSH subsystem, 32 KiB read and write ceilings and exact round trip");
    Ok(())
}
