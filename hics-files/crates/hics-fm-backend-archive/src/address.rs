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
            let inner = parsed
                .local_bytes()
                .strip_prefix(b"/")
                .ok_or(Error::Invalid("missing archive root"))?;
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

    /// Enter a local container, or a member of an already open container.
    pub fn container_root(uri: &Uri) -> Result<Uri> {
        let address = if uri.is_archive() {
            let mut selected = Self::parse(uri.as_str(), MAX_ARCHIVE_CHAIN_DEPTH)?;
            if selected.inner.is_empty() || selected.chain.len() + 1 >= MAX_ARCHIVE_CHAIN_DEPTH {
                return invalid("empty member or archive depth exceeded");
            }
            selected.chain.push(std::mem::take(&mut selected.inner));
            selected
        } else {
            Self { outer: uri.clone(), chain: Vec::new(), inner: Vec::new() }
        };
        Uri::parse(&address.entry_uri(&[], false))
            .map_err(|_| Error::Invalid("invalid archive URI"))
    }

    /// The containing directory, including across nested archive boundaries.
    pub fn navigation_parent(&self) -> Result<Uri> {
        if let Some(parent) = self.parent_uri()? {
            return Ok(parent);
        }
        let mut outer = self.clone();
        if let Some(member) = outer.chain.pop() {
            outer.inner = member;
            return outer.parent_uri()?.ok_or(Error::Invalid("missing containing directory"));
        }
        let bytes = self.outer.local_bytes();
        let end = bytes.iter().rposition(|b| *b == b'/').ok_or(Error::Invalid("missing parent"))?;
        Uri::from_absolute_bytes(
            bytes.get(..end.max(1)).ok_or(Error::Invalid("invalid archive range"))?,
        )
        .map_err(|_| Error::Invalid("invalid parent"))
    }

    /// Resolve a single raw child name without interpreting it as URI syntax.
    pub fn child_uri(&self, name: &hics_fm_core::EntryName) -> Result<Uri> {
        if name.as_bytes().contains(&b'\\') {
            return invalid("ambiguous archive child");
        }
        let mut path = self.inner.clone();
        if !path.is_empty() {
            path.push(b'/');
        }
        path.extend_from_slice(name.as_bytes());
        Uri::parse(&self.entry_uri(&path, false))
            .map_err(|_| Error::Invalid("invalid child address"))
    }

    /// Ascend within the current container. Its root has no parent member.
    pub fn parent_uri(&self) -> Result<Option<Uri>> {
        let mut parent = self.clone();
        if parent.select_parent().is_none() {
            return Ok(None);
        }
        Uri::parse(&parent.entry_uri(&parent.inner, false))
            .map(Some)
            .map_err(|_| Error::Invalid("invalid parent address"))
    }

    /// Encode an entry within the selected archive without decoding its filename.
    pub fn entry_uri(&self, path: &[u8], directory: bool) -> String {
        let mut uri = self.container_prefix();
        append_member(&mut uri, path, directory);
        uri
    }

    pub(super) fn container_prefix(&self) -> String {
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
        prefix
    }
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
                || p.get(1) == Some(&b':') && p.first().is_some_and(u8::is_ascii_alphabetic)
        })
    {
        return invalid("unsafe archive entry name");
    }
    Ok(path)
}

pub(super) fn append_member(uri: &mut String, path: &[u8], directory: bool) {
    uri.reserve(path.len() + usize::from(directory));
    encode_into(uri, path);
    if directory && !path.is_empty() {
        uri.push('/');
    }
}

fn encode(path: &[u8]) -> String {
    let mut result = String::with_capacity(path.len());
    encode_into(&mut result, path);
    result
}

fn encode_into(result: &mut String, path: &[u8]) {
    use std::fmt::Write;
    for &byte in path {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            result.push(char::from(byte));
        } else {
            write!(result, "%{byte:02X}").ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn listing_prefix_reuses_only_container_bytes() -> Result<()> {
        let root = "archive://archive%3A%2F%2F%2Fdata%2Fa.zip!/z.zip!/";
        let prefix = Address::parse(root, 2)?.container_prefix();
        for (path, directory, expected) in [
            (&b"docs/a!%\xff"[..], false, "docs/a%21%25%FF"),
            (b"next", true, "next/"),
            (b"", true, ""),
        ] {
            let mut uri = prefix.clone();
            append_member(&mut uri, path, directory);
            assert_eq!(uri, format!("{root}{expected}"));
        }
        Ok(())
    }

    #[test]
    fn child_and_parent_preserve_member_bytes_and_container()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        use hics_fm_core::EntryName;
        for root in
            ["archive:///data/a%21.zip!/", "archive://archive%3A%2F%2F%2Fdata%2Fa.zip!/z.zip!/"]
        {
            let at = Address::parse(root, 2)?;
            assert_eq!(at.parent_uri()?, None);
            let folder = at.child_uri(&EntryName::new(b"docs".to_vec())?)?;
            let sub = Address::parse(folder.as_str(), 2)?;
            assert_eq!(sub.parent_uri()?.as_ref().map(Uri::as_str), Some(root));
            let member = sub.child_uri(&EntryName::new(b"x%2F!\xff".to_vec())?)?;
            assert_eq!(member.as_str(), format!("{root}docs/x%252F%21%FF"));
            assert_eq!(Address::parse(member.as_str(), 2)?.parent_uri()?, Some(folder));
            assert!(
                sub.child_uri(&EntryName::new(b"escape\\child".to_vec())?).is_err(),
                "backslash must not introduce another level"
            );
        }
        Ok(())
    }

    #[test]
    fn crossing_containers_round_trips_raw_names()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let local = Uri::from_absolute_bytes(b"/raw-\xff/a!%.zip")?;
        let root = Address::container_root(&local)?;
        assert_eq!(root.as_str(), "archive:///raw-%FF/a%21%25.zip!/");
        assert_eq!(
            Address::parse(root.as_str(), 1)?.navigation_parent()?,
            Uri::from_absolute_bytes(b"/raw-\xff")?
        );
        let member = Uri::parse(&format!("{}docs/nested%21.zip", root.as_str()))?;
        let nested = Address::container_root(&member)?;
        assert_eq!(
            Address::parse(nested.as_str(), 2)?.navigation_parent()?.as_str(),
            format!("{}docs", root.as_str())
        );
        assert!(Address::container_root(&nested).is_err(), "empty selector cannot be a container");
        Ok(())
    }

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
