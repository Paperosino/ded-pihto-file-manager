//! Exact receipt/plan coverage for source-retirement readback. Not delete authorization.
use crate::{Receipt, TreePlan, TreeStep};
use hics_fm_core::Uri;
use hics_fm_vfs::{EntryKind, LocalIdentity, VfsError};
use std::collections::{BTreeMap, BTreeSet};
/// An exact source/copy pair, with identities derived from the plan and actual receipts.
#[derive(Clone, Debug)]
pub struct RetirementCoverage {
    /// Slash-separated raw relative path; empty for the root.
    pub relative: Vec<u8>,
    /// Planned kind.
    pub kind: EntryKind,
    /// Captured source identity, including the selected root.
    pub source: LocalIdentity,
    /// Published destination identity; optional receipt fields are never invented.
    pub target: LocalIdentity,
}
fn invalid(message: &str) -> VfsError {
    VfsError::InvalidInput(message.into())
}
fn identity(receipt: &Receipt) -> LocalIdentity {
    LocalIdentity {
        device_major: receipt.observed.device_major,
        device_minor: receipt.observed.device_minor,
        inode: receipt.observed.inode,
        mount_id: None,
        birth: receipt.observed.birth,
    }
}
fn compatible(a: LocalIdentity, b: LocalIdentity) -> bool {
    a.device_major == b.device_major
        && a.device_minor == b.device_minor
        && a.inode == b.inode
        && a.birth == b.birth
}
/// # Errors: returns an error when the operation fails.
/// Check ordered coverage, unique operations, target names, publication identities and
/// hardlink topology. Every node must have exactly its required create/copy/finalize steps.
pub fn retirement_coverage(
    plan: &TreePlan,
    receipts: &[Receipt],
    target: &Uri,
) -> Result<Vec<RetirementCoverage>, VfsError> {
    if plan.entries.is_empty() || plan.entries.len() > 100_000 || plan.steps.len() != receipts.len()
    {
        return Err(invalid("incomplete tree receipt coverage"));
    }
    let root = &plan.entries.first().ok_or_else(|| invalid("missing root"))?.source;
    let mut nodes = Vec::with_capacity(plan.entries.len());
    for (index, node) in plan.entries.iter().enumerate() {
        let relative = if index == 0 {
            Vec::new()
        } else {
            let tail = node
                .source
                .local_bytes()
                .strip_prefix(root.local_bytes())
                .and_then(|tail| tail.strip_prefix(b"/"))
                .ok_or_else(|| invalid("source outside planned root"))?;
            if tail.is_empty() {
                return Err(invalid("duplicate root in tree plan"));
            }
            tail.to_vec()
        };
        let mut raw = target.local_bytes().to_vec();
        if !relative.is_empty() {
            raw.push(b'/');
            raw.extend_from_slice(&relative);
        }
        let uri = Uri::from_absolute_bytes(&raw).map_err(|_| invalid("invalid target URI"))?;
        nodes.push((
            relative,
            uri,
            node.entry.local_identity.ok_or_else(|| invalid("source identity missing"))?,
        ));
    }
    let mut seen = BTreeSet::new();
    let mut state = vec![0u8; nodes.len()];
    let mut published = vec![None; nodes.len()];
    let mut linked = BTreeMap::new();
    for (step, receipt) in plan.steps.iter().zip(receipts) {
        if !seen.insert(receipt.op) {
            return Err(invalid("duplicated copy receipt operation"));
        }
        let (TreeStep::CreateDirectory(i)
        | TreeStep::CopyEntry(i)
        | TreeStep::FinalizeDirectory(i)) = *step;
        let node = plan.entries.get(i).ok_or_else(|| invalid("invalid tree step index"))?;
        let (_, expected_target, source) =
            nodes.get(i).ok_or_else(|| invalid("missing tree target"))?;
        if &receipt.target != expected_target {
            return Err(invalid("receipt target does not match planned step"));
        }
        let actual = identity(receipt);
        let status = state.get_mut(i).ok_or_else(|| invalid("missing step"))?;
        let slot = published.get_mut(i).ok_or_else(|| invalid("missing target"))?;
        match step {
            TreeStep::CreateDirectory(_)
                if node.entry.kind == EntryKind::Directory && *status == 0 =>
            {
                let created = receipt
                    .created_directory
                    .ok_or_else(|| invalid("directory creation proof missing"))?;
                if !compatible(created, actual) {
                    return Err(invalid("directory receipt identity mismatch"));
                }
                *slot = Some(created);
                *status = 1;
            },
            TreeStep::FinalizeDirectory(_)
                if node.entry.kind == EntryKind::Directory && *status == 1 =>
            {
                let finalized = receipt
                    .directory_metadata
                    .ok_or_else(|| invalid("directory finalization proof missing"))?;
                if !compatible(finalized.identity, actual)
                    || !slot.is_some_and(|id| compatible(id, actual))
                {
                    return Err(invalid("directory changed between creation and finalization"));
                }
                *status = 2;
            },
            TreeStep::CopyEntry(_) if node.entry.kind == EntryKind::File && *status == 0 => {
                let key = (source.device_major, source.device_minor, source.inode, source.birth);
                if let Some(copy) = receipt.copied {
                    let copied = copy
                        .published_identity
                        .ok_or_else(|| invalid("copied identity missing"))?;
                    if !compatible(copied, actual) || node.entry.size != Some(copy.logical_bytes) {
                        return Err(invalid("file receipt identity/size mismatch"));
                    }
                    linked.entry(key).or_insert(copied);
                    *slot = Some(copied);
                } else {
                    let first = linked.get(&key).copied().ok_or_else(|| {
                        invalid("hardlink receipt has no earlier copied group member")
                    })?;
                    if !compatible(first, actual) {
                        return Err(invalid("hardlink group topology differs"));
                    }
                    *slot = Some(first);
                }
                *status = 2;
            },
            TreeStep::CopyEntry(_) if node.entry.kind == EntryKind::Symlink && *status == 0 => {
                let link = receipt.symlink.ok_or_else(|| invalid("symlink receipt missing"))?;
                if !compatible(link.identity, actual) {
                    return Err(invalid("symlink publication changed"));
                }
                *slot = Some(link.identity);
                *status = 2;
            },
            _ => return Err(invalid("unexpected/duplicate/incomplete retirement step")),
        }
    }
    if state.iter().any(|state| *state != 2) {
        return Err(invalid("uncovered source entry"));
    }
    for group in &plan.hardlink_groups {
        let mut expected = None;
        for &index in group {
            let current = published
                .get(index)
                .copied()
                .flatten()
                .ok_or_else(|| invalid("uncovered hardlink member"))?;
            if expected.is_some_and(|id| !compatible(id, current)) {
                return Err(invalid("hardlink group not preserved"));
            }
            expected = Some(current);
        }
    }
    plan.entries
        .iter()
        .enumerate()
        .map(|(i, entry)| {
            let node = nodes.get(i).ok_or_else(|| invalid("missing node"))?;
            Ok(RetirementCoverage {
                relative: node.0.clone(),
                kind: entry.entry.kind,
                source: node.2,
                target: published
                    .get(i)
                    .copied()
                    .flatten()
                    .ok_or_else(|| invalid("unpublished target entry"))?,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    //! retirement coverage tests module (tests).
    use super::*;
    use crate::{Limits, OperationEngine, TreeLimits, plan_tree_ref};
    use hics_fm_backend_local::LocalBackend;
    use hics_fm_core::DirGeneration;
    use hics_fm_vfs::{CopyFileOptions, Follow, OpContext, StatSync, VfsBackend};
    use std::{fs, sync::Arc};
    type TestResult = Result<(), Box<dyn std::error::Error>>;
    fn context() -> OpContext {
        OpContext::new(DirGeneration(1))
    }
    fn uri(path: &std::path::Path) -> Result<Uri, Box<dyn std::error::Error>> {
        use std::os::unix::ffi::OsStrExt;
        Ok(Uri::from_absolute_bytes(path.as_os_str().as_bytes())?)
    }
    #[tokio::test]
    async fn real_copy_receipts_cover_plan_but_count_equal_forged_receipts_do_not() -> TestResult {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        fs::create_dir(&source)?;
        fs::write(source.join("file"), b"data")?;
        fs::hard_link(source.join("file"), source.join("hard"))?;
        let backend = Arc::new(LocalBackend);
        let source_uri = uri(&source)?;
        let target_uri = uri(&target)?;
        let expected = backend
            .stat(&source_uri, Follow::NoFollow, StatSync::Refresh, context())
            .await?
            .local_identity
            .ok_or("source identity")?;
        let expected_parent = backend
            .stat(&uri(root.path())?, Follow::NoFollow, StatSync::Refresh, context())
            .await?
            .local_identity
            .ok_or("parent identity")?;
        let mut plan =
            plan_tree_ref(backend.as_ref(), source_uri, expected, TreeLimits::default(), context())
                .await?;
        let engine = OperationEngine::open(
            root.path().join("state/journal.jsonl"),
            backend,
            Limits::default(),
        )
        .await?;
        let first = plan.steps.first_mut().ok_or("missing first step")?;
        let original = std::mem::replace(first, TreeStep::CopyEntry(usize::MAX));
        assert!(
            engine
                .copy_tree(
                    &plan,
                    target_uri.clone(),
                    expected_parent,
                    CopyFileOptions::private_data(),
                    context()
                )
                .await
                .is_err(),
            "invalid step was executed"
        );
        hics_fm_test_fs::assert_absent!(&target, "invalid step published a destination");
        *plan.steps.first_mut().ok_or("missing first step")? = original;
        let receipts = engine
            .copy_tree(
                &plan,
                target_uri.clone(),
                expected_parent,
                CopyFileOptions::private_data(),
                context(),
            )
            .await?;
        let (_, partial) = receipts.split_last().ok_or("missing copy receipts")?;
        assert!(
            retirement_coverage(&plan, partial, &target_uri).is_err(),
            "a partial destination must not authorize source retirement"
        );
        for name in ["file", "hard"] {
            assert_eq!(fs::read(source.join(name))?, b"data", "original {name} must survive");
        }
        let coverage = retirement_coverage(&plan, &receipts, &target_uri)?;
        assert_eq!(coverage.len(), plan.entries.len());
        let mut changed = receipts.clone();
        changed[1].op = changed[0].op;
        assert!(
            retirement_coverage(&plan, &changed, &target_uri).is_err(),
            "duplicate op IDs are not coverage"
        );
        let mut changed = receipts.clone();
        changed[1].target = uri(&root.path().join("wrong-target"))?;
        assert!(
            retirement_coverage(&plan, &changed, &target_uri).is_err(),
            "wrong target is not coverage"
        );
        let mut changed = receipts.clone();
        changed[1].observed.inode += 1;
        assert!(
            retirement_coverage(&plan, &changed, &target_uri).is_err(),
            "changed publication identity is not coverage"
        );
        let mut changed = receipts.clone();
        changed.swap(0, 1);
        assert!(
            retirement_coverage(&plan, &changed, &target_uri).is_err(),
            "reordered receipts are not coverage"
        );
        let mut changed = receipts.clone();
        changed.pop();
        assert!(
            retirement_coverage(&plan, &changed, &target_uri).is_err(),
            "missing finalization is not coverage"
        );
        let mut changed = receipts.clone();
        let file = changed
            .iter_mut()
            .find_map(|receipt| receipt.copied.as_mut())
            .ok_or("copied receipt missing")?;
        file.logical_bytes += 1;
        assert!(
            retirement_coverage(&plan, &changed, &target_uri).is_err(),
            "wrong logical length is not coverage"
        );
        assert_eq!(fs::read(source.join("file"))?, b"data");
        Ok(())
    }
}
