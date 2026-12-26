//! tree rename helpers module for model.
use super::*;
// A Tree rename carries one frozen identity and splits raw bytes, never display text.
pub(super) fn tree_rename_source(
    snapshot: &str,
) -> Option<(Uri, hics_fm_vfs::LocalIdentity, Uri, EntryName)> {
    let mut sources = strict_tree_sources(snapshot).ok()?;
    if sources.len() != 1 {
        return None;
    }
    let source = sources.pop()?;
    let identity = source.expected?;
    let bytes = source.uri.local_bytes();
    let at = bytes.iter().rposition(|byte| *byte == b'/')?;
    let parent = Uri::from_absolute_bytes(if at == 0 { b"/" } else { bytes.get(..at)? }).ok()?;
    let name = EntryName::new(bytes.get(at + 1..)?.to_vec()).ok()?;
    Some((source.uri, identity, parent, name))
}
// Listing generations do not grant mutation authority: the engine checks the frozen
// identity. They only gate migration of projection state after completion.
pub(super) fn rename_scope_matches(target: &RenameTarget, uri: Option<&Uri>) -> bool {
    match &target.tree_scope {
        Some(root) => uri == Some(root),
        None => uri == Some(&target.parent),
    }
}
pub(super) fn remap_tree_uri(uri: &Uri, from: &Uri, to: &Uri) -> Option<Uri> {
    let raw = uri.local_bytes();
    let prefix = from.local_bytes();
    if raw == prefix || (raw.starts_with(prefix) && raw.get(prefix.len()) == Some(&b'/')) {
        let mut mapped = to.local_bytes().to_vec();
        mapped.extend_from_slice(raw.get(prefix.len()..)?);
        Uri::from_absolute_bytes(&mapped).ok()
    } else {
        Some(uri.clone())
    }
}
