//! SHA-256 text lists use GNU two-column syntax. Parse the entire input before I/O.
use crate::copy_sources;
use hics_fm_backend_local::{LocalBackend, checksum_manifest_at, checksum_sha256_at};
use hics_fm_core::Uri;
use hics_fm_vfs::{EntryKind, Follow, LocalIdentity, OpContext, StatSync, VfsBackend, VfsError};
use serde_json::json;

struct Check {
    path: String,
    digest: Option<String>,
    identity: Option<LocalIdentity>,
}

fn valid_digest(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

fn parse(input: &str) -> Result<Vec<Check>, &'static str> {
    if input.len() > 1024 * 1024 {
        return Err("limit");
    }
    let mut list = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for line in input.lines().filter(|l| !l.is_empty()) {
        if list.len() >= 10000 {
            return Err("limit");
        }
        let (hash, rest) = line.split_at_checked(64).ok_or("format")?;
        let path = rest.strip_prefix("  ").or_else(|| rest.strip_prefix(" *")).ok_or("format")?;
        if !valid_digest(hash) {
            return Err("format");
        }
        let path = path.strip_prefix("./").unwrap_or(path);
        if path.len() > 4095
            || path.chars().any(char::is_control)
            || path.split('/').any(|p| matches!(p, "" | "." | ".."))
            || !seen.insert(path)
        {
            return Err("path");
        }
        list.push(Check {
            path: path.to_owned(),
            digest: Some(hash.to_ascii_lowercase()),
            identity: None,
        });
    }
    if list.is_empty() {
        return Err("format");
    }
    Ok(list)
}

pub(super) async fn run(
    location: String,
    selection: String,
    input: String,
    mode: i32,
    cx: OpContext,
) -> Result<String, &'static str> {
    let root = Uri::parse(&location).map_err(|_| "root")?;
    if !root.is_local() {
        return Err("root");
    }
    let info = LocalBackend
        .stat(&root, Follow::NoFollow, StatSync::Refresh, cx.child())
        .await
        .map_err(|_| "root")?;
    if info.kind != EntryKind::Directory {
        return Err("root");
    }
    let directory = info.local_identity.ok_or("root")?;
    let mut jobs = Vec::new();
    if mode == 1 && !valid_digest(input.trim()) {
        jobs = parse(&input)?;
    } else {
        let sources = copy_sources::decode(&selection).map_err(|_| "selection")?;
        if mode != 0 && sources.len() != 1 {
            return Err("selection");
        }
        for source in sources {
            let name = source.uri.local_bytes().rsplit(|b| *b == b'/').next().ok_or("path")?;
            if !source.uri.is_local() || root.join(name).ok() != Some(source.uri.clone()) {
                return Err("path");
            }
            let path = std::str::from_utf8(name).map_err(|_| "path")?;
            if path.chars().any(char::is_control) || path.contains('\\') {
                return Err("path");
            }
            let id = source.expected.ok_or("selection")?;
            match mode {
                0 | 1 => jobs.push(Check {
                    path: path.to_owned(),
                    digest: (mode == 1).then(|| input.trim().to_ascii_lowercase()),
                    identity: Some(id),
                }),
                2 => {
                    let text = checksum_manifest_at(
                        root.clone(),
                        directory,
                        name.to_vec(),
                        id,
                        cx.child(),
                    )
                    .await
                    .map_err(|e| match e {
                        VfsError::InvalidInput(_) => "format",
                        VfsError::NotFound { .. } => "missing",
                        _ => "unreadable",
                    })?;
                    jobs = parse(&text)?;
                },
                _ => return Err("format"),
            }
        }
    }
    let mut rows = Vec::new();
    let mut manifest = String::new();
    let mut complete = true;
    for job in jobs {
        cx.check().map_err(|_| "cancel")?;
        let result = checksum_sha256_at(
            root.clone(),
            directory,
            job.path.as_bytes().to_vec(),
            job.identity,
            cx.child(),
        )
        .await;
        let status = match result {
            Ok(hash) if job.digest.as_ref().is_some_and(|wanted| *wanted != hash) => "mismatch",
            Ok(hash) => {
                if mode == 0 {
                    manifest.push_str(&format!("{hash}  {}\n", job.path));
                    if manifest.len() > 1024 * 1024 {
                        return Err("limit");
                    }
                }
                "ok"
            },
            Err(VfsError::NotFound { .. }) => "missing",
            Err(VfsError::SourceChanged { .. }) => "changed",
            Err(_) => "unreadable",
        };
        complete &= status == "ok";
        rows.push(json!({"path":job.path,"state":status}));
    }
    if !complete {
        manifest.clear();
    }
    Ok(json!({"rows":rows,"manifest":manifest,"complete":complete}).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn list_rejects_traversal_duplicates_and_bad_sums() {
        let hash = "a".repeat(64);
        for path in ["../escape", "a/../x", "/etc/passwd", "a//b", "a/", "a\0b", "./../x"] {
            assert!(parse(&format!("{hash}  {path}")).is_err(), "reject {path:?}");
        }
        assert!(parse(&format!("{hash}  x\n{hash} *./x")).is_err(), "duplicate normalized path");
        assert!(parse(&format!("{}  x", "z".repeat(64))).is_err(), "nonhex hash");
        assert!(
            parse(&format!("{hash}  a b\r\n{hash} *sub/x")).is_ok_and(|v| v.len() == 2),
            "GNU text and binary"
        );
    }
}
