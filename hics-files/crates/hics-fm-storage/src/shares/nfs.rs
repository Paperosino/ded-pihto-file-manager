//! Only open verified kernel mounts. A command is display text, never executed here.
use super::*;
use sha2::{Digest, Sha256};

const OPTIONS: &str =
    "vers=4.2,rsize=1048576,wsize=1048576,hard,timeo=600,retrans=2,nconnect=4,noatime,actimeo=30";

pub(crate) fn source(input: &str) -> Result<String> {
    let (host, export) = input
        .strip_prefix("nfs://")
        .and_then(|v| v.split_once('/'))
        .ok_or(crate::StorageError::Invalid)?;
    if input.len() > 4096 || export.contains(['?', '#']) || host.is_empty() {
        return Err(crate::StorageError::Invalid);
    }
    if let Some(ip) = host.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        ip.parse::<std::net::Ipv6Addr>().map_err(|_| crate::StorageError::Invalid)?;
    } else if host.len() > 253
        || host.split('.').any(|part| {
            part.is_empty()
                || part.len() > 63
                || part.starts_with('-')
                || part.ends_with('-')
                || !part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return Err(crate::StorageError::Invalid);
    }
    let mut name = format!("{host}:/");
    let export = export.trim_end_matches('/');
    if !export.is_empty() {
        for (i, part) in export.split('/').enumerate() {
            let part = percent_encoding::percent_decode_str(part)
                .decode_utf8()
                .map_err(|_| crate::StorageError::Invalid)?;
            if part.is_empty()
                || matches!(part.as_ref(), "." | "..")
                || part.contains(['/', '\\'])
                || part.chars().any(|c| {
                    c.is_control() || matches!(c,'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                })
            {
                return Err(crate::StorageError::Invalid);
            }
            if i > 0 {
                name.push('/');
            }
            name.push_str(&part);
        }
    }
    Ok(name)
}

fn matches_mount(line: &[u8], source: &str) -> bool {
    let mut fields = line.split(|b| *b == b' ');
    if fields.nth(3) != Some(b"/".as_slice()) {
        return false;
    }
    fields.find(|v| *v == b"-");
    matches!(fields.next(), Some(b"nfs" | b"nfs4"))
        && fields.next().and_then(unescape).as_deref() == Some(source.as_bytes())
}

fn plan(address: &str, source: &str) -> Value {
    let hash = format!("{:x}", Sha256::digest(source.as_bytes()));
    let quoted = source.replace('\'', "'\\''");
    let args = format!("--source '{quoted}' --target /mnt/hics-nfs-{hash:.16}");
    json!({"nfs":{"address":address,"plain":format!("mount --mkdir -t nfs {args}"),"recommended":format!("mount --mkdir -t nfs -o {OPTIONS} {args}")}})
}

/// # Errors: returns an error when the operation fails.
pub(crate) fn resolve(address: &str, cancel: &Cancellable) -> Result<Value> {
    let source = source(address)?;
    if crate::routes::load(false).get("nfs").and_then(Value::as_bool) == Some(true) {
        return crate::mount_gvfs(address, "nfs", cancel);
    }
    let file = mounts::mountinfo_bytes().map_err(|_| crate::StorageError::Unavailable)?;
    for line in file.split(|b| *b == b'\n') {
        if cancel.is_cancelled() {
            return Err(crate::StorageError::Cancelled);
        }
        if matches_mount(line, &source) {
            return open(&entry(line).ok_or(crate::StorageError::Changed)?, cancel);
        }
    }
    Ok(plan(address, &source))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn kernel_mount_must_match_full_export_and_root() -> Result<()> {
        let src = source("nfs://nas.example/Work%20Files/")?;
        assert!(
            matches_mount(br"7 1 0:8 / /mnt/work rw - nfs4 nas.example:/Work\040Files rw", &src),
            "NFS4 export with kernel-escaped space failed to match Work Files"
        );
        for line in [
            "7 1 0:8 / /mnt rw - nfs nas.example:/Work rw",
            "7 1 0:8 /sub /mnt rw - nfs4 nas.example:/Work\\040Files rw",
            "7 1 0:8 / /mnt rw - cifs nas.example:/Work\\040Files rw",
        ] {
            assert!(
                !matches_mount(line.as_bytes(), &src),
                "unrelated or partial mount matched: {line:?}"
            );
        }
        assert_eq!(source("nfs://[::1]/")?, "[::1]:/");
        Ok(())
    }

    #[test]
    fn nfs_command_is_quoted_and_options_are_optional() -> Result<()> {
        for bad in [
            "nfs://-a/export",
            "nfs://user@nas/share",
            "nfs://nas:2049/share",
            "nfs://nas/%2e%2e",
            "nfs://nas/%0a",
            "nfs://nas/a%2Fb",
            "nfs://nas/path?arg",
            "nfs://nas/%E2%80%AE",
        ] {
            assert!(source(bad).is_err(), "{bad}");
        }
        let url = "nfs://nas/Work%20O%27Neil";
        let value = plan(url, &source(url)?);
        let plain = value["nfs"]["plain"].as_str().ok_or(crate::StorageError::Invalid)?;
        assert!(
            plain.contains(r"'nas:/Work O'\''Neil'")
                && !plain.contains(" -o ")
                && !plain.contains("sudo"),
            "plain NFS plan lost quoting or included options/elevation: {plain:?}"
        );
        assert!(
            value["nfs"]["recommended"].as_str().is_some_and(|v| v.contains(OPTIONS)),
            "recommended NFS command omitted the prescribed mount options"
        );
        Ok(())
    }
}
