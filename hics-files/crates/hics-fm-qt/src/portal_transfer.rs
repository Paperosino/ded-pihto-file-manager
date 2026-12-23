//! Only FileTransfer may resolve an external drag key. Never reuse URI-list data.
use super::{LocalBackend, OpContext, Source, Uri};
use std::{collections::HashMap, sync::Arc, time::Duration};

fn failure() -> String {
    crate::model::message("paste_list", &[]).to_string()
}

async fn paths(key: &str) -> std::io::Result<Vec<String>> {
    use std::process::Stdio;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut command =
        tokio::process::Command::new(std::env::current_exe()?.with_file_name("hics-fm-cli"));
    command.env_clear();
    for var in ["DBUS_SESSION_BUS_ADDRESS", "XDG_RUNTIME_DIR", "HOME", "TMPDIR"] {
        if let Some(value) = std::env::var_os(var) {
            command.env(var, value);
        }
    }
    let mut worker = command
        .arg("--receive-file-transfer")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let failed = || std::io::Error::other("FileTransfer unavailable");
    let mut input = worker.stdin.take().ok_or_else(failed)?;
    input.write_all(key.as_bytes()).await?;
    drop(input);
    let mut output = Vec::new();
    worker.stdout.take().ok_or_else(failed)?.take(1024 * 1024).read_to_end(&mut output).await?;
    if output.len() >= 1024 * 1024 || !worker.wait().await?.success() {
        return Err(failed());
    }
    Ok(serde_json::from_slice(&output)?)
}

pub(super) async fn retrieve(
    key: &str,
    context: &mut OpContext,
) -> Result<(Vec<Source>, Uri), String> {
    let target = context.destination_guard.as_ref().ok_or_else(failure)?.0.clone();
    if key.is_empty() || key.len() > 256 || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(failure());
    }
    let names = tokio::select! {
        () = context.cancellation.cancelled() => return Err(crate::model::message("copy_cancelled", &[]).to_string()),
        result = tokio::time::timeout(Duration::from_secs(10), paths(key)) =>
            result.map_err(|_| failure())?.map_err(|_| failure())?,
    };
    if names.is_empty() || names.len() > 32 {
        return Err(failure());
    }
    let mut grants = HashMap::new();
    let mut sources = Vec::new();
    for path in names {
        if path.len() > 4096
            || !path.starts_with('/')
            || path[1..].split('/').any(|s| matches!(s, "" | "." | ".."))
        {
            return Err(failure());
        }
        let uri = Uri::from_absolute_bytes(path.as_bytes()).map_err(|_| failure())?;
        if grants.contains_key(&uri) {
            return Err(failure());
        }
        let (file, id) = LocalBackend
            .pin_document(uri.clone(), context.child())
            .await
            .map_err(|e| crate::model::vfs_guidance(&e).to_string())?;
        grants.insert(uri.clone(), file);
        sources.push(Source { uri, expected: Some(id) });
    }
    context.portal_sources = Some(Arc::new(grants));
    Ok((sources, target))
}
