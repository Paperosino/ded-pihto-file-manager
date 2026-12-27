//! SEC-001. No filename is passed as an argument or opened by the decoder.
use super::{CancellationToken, Instant, helper_path, isolation_header, run_helper_observed};
use hics_fm_backend_local::{SNIFF_LIMIT, sealed::sealed_input};

fn parse(bytes: &[u8]) -> Option<&str> {
    let (level, body) = isolation_header(bytes).ok()?;
    if level != "bwrap+seccomp+landlock" {
        return None;
    }
    let value = std::str::from_utf8(body.strip_prefix(b"M:")?).ok()?;
    let (kind, subtype) = value.split_once('/')?;
    for token in [kind, subtype] {
        if token.is_empty()
            || token.len() > 127
            || !token.bytes().all(|c| c.is_ascii_alphanumeric() || b"!#$&^_.+-".contains(&c))
        {
            return None;
        }
    }
    Some(if value == "application/x-pkcs12" { "application/pkcs12" } else { value })
}

pub(crate) fn isolated_mime(
    name: &str,
    prefix: &[u8],
    cancel: &CancellationToken,
    deadline: Instant,
) -> Option<String> {
    if name.is_empty()
        || name.len() > 4096
        || name.contains(['/', '\0'])
        || prefix.is_empty()
        || prefix.len() > SNIFF_LIMIT
        || cancel.is_cancelled()
        || Instant::now() >= deadline
    {
        return None;
    }
    let mut frame = Vec::with_capacity(name.len() + 1 + prefix.len());
    frame.extend_from_slice(name.as_bytes());
    frame.push(0);
    frame.extend_from_slice(prefix);
    let input = sealed_input(&frame).ok()?;
    let helper = helper_path().ok()?;
    let reply =
        run_helper_observed(&input, &helper, cancel, deadline, true, &["--mime"], |_| {}).ok()?;
    parse(&reply).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn rejects_unconfined_and_malformed_mime() {
        for invalid in [
            "S:none\nM:image/png",
            "S:bwrap+seccomp+landlock\nM:image/png\n",
            "S:bwrap+seccomp+landlock\nM:foo/bar/baz",
            "S:bwrap+seccomp+landlock\nM:/png",
            "S:bwrap+seccomp+landlock\nE:error",
        ] {
            assert_eq!(parse(invalid.as_bytes()), None, "invalid response {invalid}");
        }
    }

    #[test]
    fn sealed_prefix_uses_mime_worker_even_for_media_like_basename() {
        let cancel = CancellationToken::new();
        let guess = |name, bytes: &[u8]| {
            isolated_mime(name, bytes, &cancel, Instant::now() + Duration::from_secs(2))
        };
        let mut prefix = [0; SNIFF_LIMIT];
        prefix[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        assert_eq!(guess("ID3", &prefix).as_deref(), Some("image/png"));
        assert_eq!(guess("invalid/name", &prefix), None);
        assert_eq!(guess("too-big", &[0; SNIFF_LIMIT + 1]), None);
        cancel.cancel();
        assert_eq!(guess("ID3", &prefix), None);
    }
}
