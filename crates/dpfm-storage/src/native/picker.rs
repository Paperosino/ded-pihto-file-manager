//! Resolve a picker start inside a committed network listing.
use super::{Browser, Entry, Result, Url, Value, endpoint};

impl Browser {
    /// # Errors: returns an error when the operation fails.
    /// Advance exactly one committed listing towards an explicit picker start.
    /// The caller publishes this listing before attempting another step.
    pub async fn picker_step(&mut self, start: &str) -> Result<Value> {
        let target = endpoint(start)?;
        let base = self.stack.last().ok_or(crate::StorageError::Changed)?;
        let index = picker_child(base, &target, &self.entries)?;
        self.select(i32::try_from(index).map_err(|_| crate::StorageError::Limit)?).await
    }

    /// # Errors: returns an error when the operation fails.
    /// Check the requested start against this live, credential-free session.
    pub fn picker_at(&self, start: &str) -> Result<bool> {
        let current = self.picker_uri(None).ok_or(crate::StorageError::Invalid)?;
        let target = endpoint(start)?;
        if start.split_once("://").map(|v| v.0) != current.split_once("://").map(|v| v.0) {
            return Err(crate::StorageError::Invalid);
        }
        let base = self.stack.last().ok_or(crate::StorageError::Changed)?;
        if !target.as_str().starts_with(base.as_str()) {
            return Err(crate::StorageError::Invalid);
        }
        Ok(&target == base)
    }
}

// Only walk known children of the authenticated directory. Never synthesize
// a URL for a request or follow a reference to another authority.
fn picker_child(base: &Url, target: &Url, rows: &[Entry]) -> Result<usize> {
    let bad = crate::StorageError::Invalid;
    if !base.path().ends_with('/') || !target.as_str().starts_with(base.as_str()) {
        return Err(bad);
    }
    let rest = target.path().strip_prefix(base.path()).ok_or(bad)?;
    let segment = rest.split_once('/').ok_or(crate::StorageError::Invalid)?.0;
    if segment.is_empty() {
        return Err(crate::StorageError::Invalid);
    }
    let next = target
        .as_str()
        .get(..base.as_str().len() + segment.len() + 1)
        .ok_or(crate::StorageError::Invalid)?;
    let mut found =
        rows.iter().enumerate().filter(|(_, row)| row.directory && row.url.as_str() == next);
    let (index, _) = found.next().ok_or(crate::StorageError::Changed)?;
    if found.next().is_some() {
        return Err(crate::StorageError::Changed);
    }
    Ok(index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::children;

    #[test]
    fn only_listed_unambiguous_children_are_picker_targets() -> Result<()> {
        let root = endpoint("davs://example.org:9443/docs/")?;
        let mut rows = children(&root, vec![("file".into(), false), ("a b".into(), true)])?;
        let target = endpoint("davs://example.org:9443/docs/a%20b/nested")?;
        assert_eq!(picker_child(&root, &target, &rows)?, 1);
        for bad in [
            "davs://example.org:9443/docs/file/",
            "davs://example.org:9443/docs/a%20bz/",
            "davs://example.org:9443/docs2/a%20b/",
            "davs://example.org/docs/a%20b/",
            "davs://other.example.org:9443/docs/a%20b/",
            "sftp://example.org:9443/docs/a%20b/",
        ] {
            assert!(
                picker_child(&root, &endpoint(bad)?, &rows).is_err(),
                "unexpected picker descent"
            );
        }
        rows.extend(children(&root, vec![("a b".into(), true)])?);
        assert!(picker_child(&root, &target, &rows).is_err(), "duplicate child must fail closed");
        Ok(())
    }
}
