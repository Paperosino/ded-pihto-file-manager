//! Optional Samba client. The distro binding preserves typed NT status errors.
use super::*;
use std::process::Stdio;

pub(super) fn valid_component(name: &str) -> bool {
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
    request(url, user, password, serde_json::json!(action), None, out).await
}

pub(super) async fn upload(
    url: &Url,
    user: &str,
    password: &str,
    src: &mut tokio::fs::File,
    before: transfer::Stamp,
) -> Result<()> {
    request(
        url,
        user,
        password,
        serde_json::json!(before.2),
        Some((src, before)),
        &mut tokio::io::sink(),
    )
    .await
}

type Source<'a> = (&'a mut tokio::fs::File, transfer::Stamp);
pub(super) async fn request(
    url: &Url,
    user: &str,
    password: &str,
    action: serde_json::Value,
    source: Option<Source<'_>>,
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
            &action,
        ))
        .map_err(|_| "invalid")?,
    );
    let python = std::env::var_os("HICS_SMB_PYTHON")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("/usr/bin/python3"));
    if !python.is_absolute() {
        return Err("smbUnavailable");
    }
    let mut child = tokio::process::Command::new(python)
        .args(["-I", "-B", "-c", include_str!("smb_worker.py")])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| "smbUnavailable")?;
    let mut input = child.stdin.take().ok_or("connection")?;
    input.write_all(&request).await.map_err(|_| "connection")?;
    input.write_all(b"\n").await.map_err(|_| "connection")?;
    drop(request);
    let writing = source.is_some() || action == "folder" || action.is_object();
    let mut complete = source.is_none();
    if let Some((src, before)) = source {
        // A server-side refusal can close the pipe early. Read its typed error below.
        let copy = async {
            let mut buf = vec![0; 65536];
            let mut sent = 0;
            while sent < before.2 {
                let cap = usize::try_from((before.2 - sent).min(65536)).map_err(|_| "limit")?;
                let n = src.read(&mut buf[..cap]).await.map_err(|_| "local")?;
                if n == 0 {
                    break;
                }
                input.write_all(&buf[..n]).await.map_err(|_| "connection")?;
                sent += n as u64;
                crate::progress::record(sent, Some(before.2));
            }
            Ok::<_, &str>(sent)
        };
        if let Ok(count) = copy.await {
            if count != before.2
                || transfer::identity(&src.metadata().await.map_err(|_| "local")?) != before
            {
                return Err("changed");
            }
            complete = input.write_all(b"!").await.is_ok();
        }
    }
    drop(input);
    let mut stream = child.stdout.take().ok_or("connection")?;
    let mut buf = vec![0; 65536];
    let total = if action == "download" { stream.read_u64().await.ok() } else { None };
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
        if action == "download" {
            crate::progress::record(bytes as u64, total);
        }
    }
    let result = child.wait_with_output().await.map_err(|_| "connection")?;
    if result.status.success() {
        if action == "download" && total != Some(bytes as u64) {
            return Err("changed");
        }
        return if complete { Ok(()) } else { Err("unconfirmed") };
    }
    let mut lines = result.stderr.trim_ascii_end().rsplit(|b| *b == b'\n');
    let code = match lines.next() {
        Some(b"restored") => "smbRestored",
        Some(b"writerUnavailable") => "smbWriterUnavailable",
        Some(b"recovery") => "smbRecovery",
        Some(b"changed") => "changed",
        Some(b"locked") => "locked",
        Some(b"signIn") => "signIn",
        Some(b"denied") => "denied",
        Some(b"missingFolder") => "missingFolder",
        Some(b"unsupported") => "unsupported",
        Some(b"smbUnavailable") => "smbUnavailable",
        Some(b"exists") => "exists",
        Some(b"limit") => "limit",
        _ if writing => "unconfirmed",
        _ => "connection",
    };
    let status = lines
        .next()
        .and_then(|s| s.strip_prefix(b"NTSTATUS="))
        .and_then(|n| std::str::from_utf8(n).ok())
        .and_then(|n| n.parse().ok());
    Err(status.map_or(code, |n| crate::protocol::status("NTSTATUS", n, code)))
}

#[test]
fn share_and_file_names_are_validated_before_connect() {
    for invalid in
        ["a:b", "a?", "x*", "a|b", "a<", "a>", "a\"", "..", "x.", "x ", "a/b", "a\\b", "a\n"]
    {
        assert!(!valid_component(invalid), "accepted invalid SMB component {invalid:?}");
    }
    assert!(
        valid_component("Папка & 2026"),
        "rejected a legal Cyrillic SMB component with spaces and ampersand"
    );
}
