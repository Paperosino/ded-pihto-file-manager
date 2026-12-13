//! Optional Samba client. The distro binding preserves typed NT status errors.
use super::*;
use std::process::Stdio;

fn valid_component(name: &str) -> bool {
    valid_name(name)
        && !name.contains(['<', '>', ':', '"', '|', '?', '*'])
        && !name.ends_with([' ', '.'])
}

use tokio::io::{AsyncWrite, AsyncWriteExt};

pub(super) async fn run(
    url: &Url,
    user: &str,
    password: &str,
    action: &str,
    out: &mut (impl AsyncWrite + Unpin),
) -> Result<()> {
    let mut parts = url.path_segments().ok_or("invalid")?.filter(|v| !v.is_empty()).map(decode);
    let share = parts.next().ok_or("missingFolder")??;
    let path = parts.collect::<Result<Vec<_>>>()?;
    if !valid_component(&share) || path.iter().any(|v| !valid_component(v)) {
        return Err("invalid");
    }
    let host = url.host_str().ok_or("invalid")?.trim_matches(['[', ']']);
    let request = Zeroizing::new(
        serde_json::to_vec(&(
            host,
            url.port().unwrap_or(445),
            user,
            password,
            share,
            path.join("\\"),
            action,
        ))
        .map_err(|_| "invalid")?,
    );
    let mut child = tokio::process::Command::new("/usr/bin/python3")
        .args(["-I", "-B", "-c", include_str!("smb_worker.py")])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| "smbUnavailable")?;
    child.stdin.take().ok_or("connection")?.write_all(&request).await.map_err(|_| "connection")?;
    drop(request);
    let mut stream = child.stdout.take().ok_or("connection")?;
    let mut buf = vec![0; 65536];
    let mut bytes = 0usize;
    loop {
        let n = stream.read(&mut buf).await.map_err(|_| "connection")?;
        if n == 0 {
            break;
        }
        bytes = bytes.saturating_add(n);
        if (action == "preview" && bytes > MAX_PREVIEW)
            || (action == "list" && bytes > 16 * 1024 * 1024)
        {
            return Err("limit");
        }
        out.write_all(&buf[..n]).await.map_err(|_| "local")?;
    }
    let result = child.wait_with_output().await.map_err(|_| "connection")?;
    if result.status.success() {
        return Ok(());
    }
    Err(match result.stderr.trim_ascii_end().rsplit(|b| *b == b'\n').next() {
        Some(b"changed") => "changed",
        Some(b"locked") => "locked",
        Some(b"signIn") => "signIn",
        Some(b"denied") => "denied",
        Some(b"missingFolder") => "missingFolder",
        Some(b"unsupported") => "smbUnavailable",
        Some(b"limit") => "limit",
        _ => "connection",
    })
}

#[test]
fn share_and_file_names_are_validated_before_connect() {
    for invalid in
        ["a:b", "a?", "x*", "a|b", "a<", "a>", "a\"", "..", "x.", "x ", "a/b", "a\\b", "a\n"]
    {
        assert!(!valid_component(invalid));
    }
    assert!(valid_component("Папка & 2026"));
}
