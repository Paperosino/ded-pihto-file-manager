//! Archive paths retain raw bytes at every layer.
use crate::{Error, MAX_ARCHIVE_CHAIN_DEPTH, Result, invalid};
use hics_fm_core::Uri;
use hics_fm_vfs::VfsError;

/// A local archive and its nested entry selectors.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Address {
    pub(crate) outer: Uri,
    pub(crate) chain: Vec<Vec<u8>>,
    pub(crate) inner: Vec<u8>,
}

pub(crate) fn sanitize(raw: &[u8]) -> Result<Vec<u8>> {
    let mut path = raw.to_vec();
    path.iter_mut().filter(|c| **c == b'\\').for_each(|c| *c = b'/');
    if path.last() == Some(&b'/') {
        path.pop();
    }
    if path.len() > 4096 || path.split(|c| *c == b'/').any(|p| p.len() > 255) {
        return invalid("ZIP name exceeds component (255 bytes) or path (4096 bytes) limit");
    }
    if path.is_empty()
        || path.contains(&0)
        || path.split(|c| *c == b'/').any(|p| {
            p.is_empty()
                || p == b".."
                || p == b"."
                || p.get(1) == Some(&b':') && p[0].is_ascii_alphabetic()
        })
    {
        return invalid("unsafe archive entry name");
    }
    Ok(path)
}

fn encode(path: &[u8]) -> String {
    let mut result = String::new();
    for &byte in path {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            result.push(char::from(byte));
        } else {
            result.push_str(&format!("%{byte:02X}"));
        }
    }
    result
}

impl Address {
    /// Parse an archive URI. The outermost ZIP counts as level one.
    pub fn parse(text: &str, max_chain_depth: usize) -> Result<Self> {
        if text.len() > 65536 {
            return invalid("archive URI too long");
        }
        let mut rest =
            text.strip_prefix("archive://").ok_or(Error::Invalid("expected archive URI"))?;
        let mut depth = 1;
        while let Some(tail) = rest.strip_prefix("archive%3A%2F%2F") {
            depth += 1;
            rest = tail;
        }
        if depth > max_chain_depth.min(MAX_ARCHIVE_CHAIN_DEPTH)
            || rest.matches("!/").count() > max_chain_depth.min(MAX_ARCHIVE_CHAIN_DEPTH)
        {
            return Err(
                VfsError::Unsupported { op: "archive.max_chain_depth", scheme: "archive" }.into()
            );
        }
        let mut components = rest.split("!/");
        let disk = components.next().ok_or(Error::Invalid("archive path"))?;
        let disk = if depth > 1 { disk.replace("%2F", "/") } else { disk.to_owned() };
        if disk.contains('!') {
            return invalid("escape literal ! as %21");
        }
        let outer = Uri::parse(&format!("file://{disk}"))
            .map_err(|_| Error::Invalid("invalid outer URI"))?;
        let mut paths = Vec::new();
        for part in components {
            if part.contains('!') {
                return invalid("escape literal ! as %21");
            }
            let parsed = Uri::parse(&format!("file:///{part}"))
                .map_err(|_| Error::Invalid("invalid entry URI"))?;
            let inner = &parsed.local_bytes()[1..];
            paths.push(if inner.is_empty() { Vec::new() } else { sanitize(inner)? });
        }
        if paths.len() != depth {
            return invalid("missing or ambiguous archive separator");
        }
        let inner = paths.pop().ok_or(Error::Invalid("missing archive entry"))?;
        if paths.iter().any(Vec::is_empty) {
            return invalid("missing nested archive name");
        }
        Ok(Self { outer, chain: paths, inner })
    }
    /// Select the parent directory and return the exact child name, or None at root.
    pub fn select_parent(&mut self) -> Option<Vec<u8>> {
        if self.inner.is_empty() {
            return None;
        }
        let start = self.inner.iter().rposition(|b| *b == b'/').map_or(0, |p| p + 1);
        let name = self.inner.split_off(start);
        self.inner.truncate(start.saturating_sub(1));
        Some(name)
    }

    /// Encode an entry within the selected archive without decoding its filename.
    pub fn entry_uri(&self, path: &[u8], directory: bool) -> String {
        let mut prefix = "archive://".to_owned();
        prefix.push_str(&"archive%3A%2F%2F".repeat(self.chain.len()));
        let outer = encode(self.outer.local_bytes());
        if self.chain.is_empty() {
            prefix.push_str(&outer);
        } else {
            prefix.push_str(&outer.replace('/', "%2F"));
        }
        for inner in &self.chain {
            prefix.push_str("!/");
            prefix.push_str(&encode(inner));
        }
        prefix.push_str("!/");
        prefix.push_str(&encode(path));
        if directory && !path.is_empty() {
            prefix.push('/');
        }
        prefix
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_components_are_rejected_before_path_use() {
        for i in 0..10 {
            for raw in [
                format!("/item{i}"),
                format!("x{i}/../y"),
                format!("C:\\item{i}"),
                format!("item{i}\0name"),
            ] {
                let result = sanitize(raw.as_bytes());
                assert!(
                    result.is_err(),
                    "expected invalid archive component {raw:?}, got {result:?}"
                );
            }
        }
    }
    #[test]
    fn encoded_dangerous_characters_retain_exact_identity() -> Result<()> {
        for i in 0..20 {
            let outer = format!("/tmp/файл # % !{i}");
            let name = format!("имя !%# {i}");
            let text =
                format!("archive://{}!/{}", encode(outer.as_bytes()), encode(name.as_bytes()));
            let address = Address::parse(&text, 2)?;
            assert_eq!(address.outer.local_bytes(), outer.as_bytes(), "outer path {i}");
            assert_eq!(address.inner, name.as_bytes(), "inner path {i}");
            assert_eq!(address.entry_uri(&address.inner, false), text);
        }
        Ok(())
    }
}
