//! registry module for src.
use crate::{VfsBackend, VfsError};
use std::{collections::BTreeMap, sync::Arc};

struct Candidate {
    priority: i32,
    backend: Arc<dyn VfsBackend>,
}

/// Host-owned dispatch table. Register trusted implementations during setup,
/// then share immutable lookups. A missing explicit preference fails closed.
///
/// ```
/// use hics_fm_vfs::{BackendRegistry, VfsError};
/// let registry = BackendRegistry::default();
/// assert!(matches!(registry.resolve("sftp", None), Err(VfsError::BackendUnavailable { .. })));
/// ```
#[derive(Default)]
pub struct BackendRegistry(BTreeMap<String, BTreeMap<String, Candidate>>);

impl BackendRegistry {
    /// # Errors: returns an error when the operation fails.
    /// Add a named backend without silently replacing an existing binding.
    pub fn register(
        &mut self,
        scheme: &str,
        id: &str,
        priority: i32,
        backend: Arc<dyn VfsBackend>,
    ) -> Result<(), VfsError> {
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)) {
            return Err(VfsError::InvalidInput("invalid backend id".into()));
        }
        let choices = self.0.entry(canonical(scheme)?).or_default();
        let std::collections::btree_map::Entry::Vacant(slot) = choices.entry(id.to_owned()) else {
            return Err(VfsError::InvalidInput("duplicate backend id".into()));
        };
        slot.insert(Candidate { priority, backend });
        crate::view_cache::invalidate();
        Ok(())
    }

    /// # Errors: returns an error when the operation fails.
    /// Prefer the exact user setting, otherwise highest priority and then
    /// lexicographically smallest identifier regardless of registration order.
    pub fn resolve(
        &self,
        scheme: &str,
        preferred: Option<&str>,
    ) -> Result<Arc<dyn VfsBackend>, VfsError> {
        let scheme = canonical(scheme)?;
        let choices = self.0.get(&scheme).ok_or_else(|| VfsError::BackendUnavailable {
            scheme: scheme.clone(),
            reason: "unregistered_scheme",
        })?;
        if preferred.is_some() {
            crate::view_cache::invalidate();
        }
        let candidate = match preferred {
            Some(id) => choices.get(id),
            None => choices.values().min_by_key(|c| std::cmp::Reverse(c.priority)),
        };
        candidate
            .map(|c| Arc::clone(&c.backend))
            .ok_or(VfsError::BackendUnavailable { scheme, reason: "preferred_backend_missing" })
    }

    /// # Errors: returns an error when the operation fails.
    /// Resolve the provider for a typed local or archive URI.
    ///
    /// Dispatch uses the URI's scheme instead of reinterpreting an archive member as a
    /// local path. A scheme with no registration remains a typed `BackendUnavailable`.
    pub fn resolve_uri(
        &self,
        uri: &hics_fm_core::Uri,
        preferred: Option<&str>,
    ) -> Result<Arc<dyn VfsBackend>, VfsError> {
        self.resolve(uri.scheme().as_str(), preferred)
    }
}

fn canonical(s: &str) -> Result<String, VfsError> {
    if !s.starts_with(|c: char| c.is_ascii_alphabetic())
        || !s.bytes().all(|c| c.is_ascii_alphanumeric() || b"+-.".contains(&c))
    {
        return Err(VfsError::InvalidInput("invalid scheme".into()));
    }
    Ok(s.to_ascii_lowercase())
}

/// # Errors: returns an error when the operation fails.
/// Convert external transfer URIs only at the local operation boundary.
/// Virtual folders never turn into paths relative to the process.
pub fn transfer_uri(input: &str) -> Result<hics_fm_core::Uri, VfsError> {
    let (scheme, _) =
        input.split_once(':').ok_or_else(|| VfsError::InvalidInput("missing scheme".into()))?;
    match canonical(scheme)?.as_str() {
        "computer" => Err(VfsError::Unsupported { op: "copy", scheme: "computer" }),
        "trash" => Err(VfsError::Unsupported { op: "copy", scheme: "trash" }),
        "file" => hics_fm_core::Uri::parse(input)
            .map_err(|_| VfsError::InvalidInput("invalid local URI".into())),
        other => {
            Err(VfsError::BackendUnavailable { scheme: other.into(), reason: "not_local_transfer" })
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transfer_boundary_rejects_virtual_writes_before_path_resolution() -> Result<(), VfsError> {
        for input in ["computer:///", "COMPUTER:///x", "computer:/target"] {
            assert!(
                matches!(
                    transfer_uri(input),
                    Err(VfsError::Unsupported { scheme: "computer", .. })
                ),
                "computer destination {input:?} was not rejected as unsupported"
            );
        }
        for input in ["trash:///files/name", "TRASH:///%66iles/name", "trash:/files/../files/name"]
        {
            assert!(
                matches!(transfer_uri(input), Err(VfsError::Unsupported { scheme: "trash", .. })),
                "trash destination {input:?} was not rejected as unsupported"
            );
        }
        for input in ["relative", "/absolute", "file://evil/path"] {
            assert!(
                transfer_uri(input).is_err(),
                "noncanonical transfer URI {input:?} was accepted"
            );
        }
        assert_eq!(transfer_uri("file:///data/%FF")?.local_bytes(), b"/data/\xff");
        Ok(())
    }

    #[test]
    fn typed_route_selects_archive_scheme_without_a_local_fallback() -> Result<(), VfsError> {
        let registry = BackendRegistry::default();
        let archive = hics_fm_core::Uri::parse("archive:///tmp/a.zip!/member")
            .map_err(|error| VfsError::InvalidInput(error.to_string()))?;
        assert!(
            matches!(
                registry.resolve_uri(&archive, None),
                Err(VfsError::BackendUnavailable { scheme, .. }) if scheme == "archive"
            ),
            "an archive member must resolve the archive scheme, never the local file scheme"
        );
        let local = hics_fm_core::Uri::parse("file:///tmp/a")
            .map_err(|error| VfsError::InvalidInput(error.to_string()))?;
        assert!(
            matches!(
                registry.resolve_uri(&local, None),
                Err(VfsError::BackendUnavailable { scheme, .. }) if scheme == "file"
            ),
            "a local file must resolve the file scheme"
        );
        Ok(())
    }
}
