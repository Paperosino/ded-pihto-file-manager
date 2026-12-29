//! OpenSSH subsystem over inherited local pipes, no listener or system account fixture.
use hics_fm_storage::native::pump;
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::io::AsyncReadExt;

fn budget(operation: &str, elapsed: Duration, millis: u64) {
    println!("OpenSSH subsystem {operation}: {elapsed:?}");
    assert!(elapsed <= Duration::from_micros(millis * 1250), "{operation}: {elapsed:?}");
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir_in("/var/tmp/dpfm")?;
    let entries = root.path().join("entries");
    std::fs::create_dir(&entries)?;
    for i in 0..1000 {
        std::fs::write(entries.join(format!("entry-{i}")), [])?;
    }
    // v4 has a shared packet ceiling. A WRITE frame includes a variable-length
    // handle, so use separate sessions to exercise both exact 32 KiB payloads.
    let write =
        russh_sftp::client::Config { max_write_packet_len: 32768 + 25 + 256, ..Default::default() };
    let (server, log, session) = subsystem(root.path(), write).await?;
    // §7.1 LAN thresholds +25%. Local subsystem, no SSH transport latency.
    let start = Instant::now();
    let count = session.read_dir("entries").await?.count();
    assert_eq!(count, 1000);
    budget("1000 entries", start.elapsed(), 600);
    let data = vec![19u8; 32768 * 4 + 27];
    let writer = session.create("payload.bin").await?;
    pump(data.as_slice(), writer).await?;
    let mut trace = finish(server, log, session).await?;
    let read = russh_sftp::client::Config {
        max_packet_len: 32768 + 13,
        max_concurrent_reads: 1,
        ..Default::default()
    };
    let (server, log, session) = subsystem(root.path(), read).await?;
    let reader = session.open("payload.bin").await?;
    let mut out = Vec::new();
    pump(reader, &mut out).await?;
    assert_eq!(data, out);
    let mut samples = [Duration::ZERO; 21];
    for sample in &mut samples {
        let start = Instant::now();
        let attrs = session.metadata("payload.bin").await?;
        *sample = start.elapsed();
        assert_eq!(attrs.size, Some(u64::try_from(data.len())?));
    }
    samples.sort_unstable();
    budget("median stat", samples[10], 30);
    let start = Instant::now();
    session.rename("payload.bin", "renamed.bin").await?;
    budget("rename", start.elapsed(), 150);
    let start = Instant::now();
    let mut file = session.open("renamed.bin").await?;
    let mut first = [0; 65536];
    let n = file.read(&mut first).await?;
    budget("first byte", start.elapsed(), 200);
    assert!(n > 0);
    assert_eq!(first[..n], data[..n]);
    drop(file);
    trace.push_str(&finish(server, log, session).await?);
    for op in ["read \"", "write \""] {
        let lengths = trace
            .lines()
            .filter(|l| l.contains(op) && l.contains("payload.bin"))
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

type Trace = tokio::task::JoinHandle<std::io::Result<String>>;
type Session = russh_sftp::client::SftpSession;

async fn subsystem(
    root: &std::path::Path,
    config: russh_sftp::client::Config,
) -> Result<(tokio::process::Child, Trace, Session), Box<dyn std::error::Error>> {
    let mut server = tokio::process::Command::new("/usr/lib/ssh/sftp-server")
        .args(["-e", "-l", "DEBUG3"])
        .current_dir(root)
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
    let session = russh_sftp::client::SftpSession::new_with_config(pipe, config).await?;
    Ok((server, log, session))
}

async fn finish(
    mut server: tokio::process::Child,
    log: Trace,
    session: Session,
) -> Result<String, Box<dyn std::error::Error>> {
    session.close().await?;
    drop(session);
    assert!(
        tokio::time::timeout(std::time::Duration::from_secs(5), server.wait()).await??.success()
    );
    Ok(log.await??)
}
