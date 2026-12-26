//! Optional Samba client. The distro binding preserves typed NT status errors.
use super::*;
use std::process::Stdio;

pub(super) fn valid_component(name: &str) -> bool {
    valid_name(name)
        && !name.contains(['<', '>', ':', '"', '|', '?', '*'])
        && !name.ends_with([' ', '.'])
}

use tokio::io::{AsyncWrite, AsyncWriteExt};

/// # Errors: returns an error when the operation fails.
pub(super) async fn run(
    url: &Url,
    user: &str,
    password: &str,
    action: &str,
    out: &mut (impl AsyncWrite + Unpin),
) -> Result<()> {
    request(url, user, password, serde_json::json!(action), None, out).await
}

/// # Errors: returns an error when the operation fails.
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
/// # Errors: returns an error when the operation fails.
pub(super) async fn request(
    url: &Url,
    user: &str,
    password: &str,
    action: serde_json::Value,
    source: Option<Source<'_>>,
    out: &mut (impl AsyncWrite + Unpin),
) -> Result<()> {
    let mut parts = url
        .path_segments()
        .ok_or(crate::StorageError::Invalid)?
        .filter(|v| !v.is_empty())
        .map(decode);
    let share = parts.next().ok_or(crate::StorageError::MissingFolder)??;
    let path = parts.collect::<Result<Vec<_>>>()?;
    if !valid_component(&share) || path.iter().any(|v| !valid_component(v)) {
        return Err(crate::StorageError::Invalid);
    }
    let host = url.host_str().ok_or(crate::StorageError::Invalid)?.trim_matches(['[', ']']);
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
        .map_err(|_| crate::StorageError::Invalid)?,
    );
    let python = std::env::var_os("HICS_SMB_PYTHON")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("/usr/bin/python3"));
    if !python.is_absolute() {
        return Err(crate::StorageError::SmbUnavailable);
    }
    let mut child = tokio::process::Command::new(python)
        .env("XDG_STATE_HOME", &crate::profile::paths()?.state)
        .args(["-I", "-B", "-c", include_str!("smb_worker.py")])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| crate::StorageError::SmbUnavailable)?;
    let mut input = child.stdin.take().ok_or(crate::StorageError::Connection)?;
    input.write_all(&request).await.map_err(|_| crate::StorageError::Connection)?;
    input.write_all(b"\n").await.map_err(|_| crate::StorageError::Connection)?;
    drop(request);
    let writing = source.is_some() || action == "folder" || action.is_object();
    let mut complete = source.is_none();
    if let Some((src, before)) = source {
        // A server-side refusal can close the pipe early. Read its typed error below.
        let copy = async {
            let mut buf = vec![0; 65536];
            let mut sent = 0;
            while sent < before.2 {
                let cap = usize::try_from((before.2 - sent).min(65536))
                    .map_err(|_| crate::StorageError::Limit)?;
                let n = src
                    .read(buf.get_mut(..cap).ok_or(crate::StorageError::Limit)?)
                    .await
                    .map_err(|_| crate::StorageError::Local)?;
                if n == 0 {
                    break;
                }
                input
                    .write_all(buf.get(..n).ok_or(crate::StorageError::Transfer)?)
                    .await
                    .map_err(|_| crate::StorageError::Connection)?;
                sent += n as u64;
                crate::progress::record(sent, Some(before.2));
            }
            Ok::<_, crate::StorageError>(sent)
        };
        if let Ok(count) = copy.await {
            if count != before.2
                || transfer::identity(
                    &src.metadata().await.map_err(|_| crate::StorageError::Local)?,
                ) != before
            {
                return Err(crate::StorageError::Changed);
            }
            complete = input.write_all(b"!").await.is_ok();
        }
    }
    drop(input);
    let mut stream = child.stdout.take().ok_or(crate::StorageError::Connection)?;
    let mut buf = vec![0; 65536];
    let total = if action == "download" { stream.read_u64().await.ok() } else { None };
    let mut bytes = 0usize;
    loop {
        let n = stream.read(&mut buf).await.map_err(|_| crate::StorageError::Connection)?;
        if n == 0 {
            break;
        }
        bytes = bytes.saturating_add(n);
        if (action == "preview" && bytes > MAX_PREVIEW)
            || (action == "list" && bytes > 16 * 1024 * 1024)
        {
            return Err(crate::StorageError::Limit);
        }
        out.write_all(buf.get(..n).ok_or(crate::StorageError::Transfer)?)
            .await
            .map_err(|_| crate::StorageError::Local)?;
        if action == "download" {
            crate::progress::record(bytes as u64, total);
        }
    }
    let result = child.wait_with_output().await.map_err(|_| crate::StorageError::Connection)?;
    if result.status.success() {
        if action == "download" && total != Some(bytes as u64) {
            return Err(crate::StorageError::Changed);
        }
        return if complete { Ok(()) } else { Err(crate::StorageError::Unconfirmed) };
    }
    let mut lines = result.stderr.trim_ascii_end().rsplit(|b| *b == b'\n');
    let code = match lines.next() {
        Some(b"restored") => crate::StorageError::SmbRestored,
        Some(b"writerUnavailable") => crate::StorageError::SmbWriterUnavailable,
        Some(b"recovery") => crate::StorageError::SmbRecovery,
        Some(b"changed") => crate::StorageError::Changed,
        Some(b"locked") => crate::StorageError::Locked,
        Some(b"signIn") => crate::StorageError::SignIn,
        Some(b"denied") => crate::StorageError::Denied,
        Some(b"missingFolder") => crate::StorageError::MissingFolder,
        Some(b"unsupported") => crate::StorageError::Unsupported,
        Some(b"smbUnavailable") => crate::StorageError::SmbUnavailable,
        Some(b"exists") => crate::StorageError::Exists,
        Some(b"limit") => crate::StorageError::Limit,
        _ if writing => crate::StorageError::Unconfirmed,
        _ => crate::StorageError::Connection,
    };
    let status = lines
        .next()
        .and_then(|s| s.strip_prefix(b"NTSTATUS="))
        .and_then(|n| std::str::from_utf8(n).ok())
        .and_then(|n| n.parse().ok());
    Err(status.map_or(code, |n| crate::protocol::status("NTSTATUS", n, code)))
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
