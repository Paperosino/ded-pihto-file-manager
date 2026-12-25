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
    let root = &plan.entries[0].source;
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
        match step {
            TreeStep::CreateDirectory(_)
                if node.entry.kind == EntryKind::Directory && state[i] == 0 =>
            {
                let created = receipt
                    .created_directory
                    .ok_or_else(|| invalid("directory creation proof missing"))?;
                if !compatible(created, actual) {
                    return Err(invalid("directory receipt identity mismatch"));
                }
                published[i] = Some(created);
                state[i] = 1;
            },
            TreeStep::FinalizeDirectory(_)
                if node.entry.kind == EntryKind::Directory && state[i] == 1 =>
            {
                let finalized = receipt
                    .directory_metadata
                    .ok_or_else(|| invalid("directory finalization proof missing"))?;
                if !compatible(finalized.identity, actual)
                    || !published[i].is_some_and(|id| compatible(id, actual))
                {
                    return Err(invalid("directory changed between creation and finalization"));
                }
                state[i] = 2;
            },
            TreeStep::CopyEntry(_) if node.entry.kind == EntryKind::File && state[i] == 0 => {
                let key = (source.device_major, source.device_minor, source.inode, source.birth);
                if let Some(copy) = receipt.copied {
                    let copied = copy
                        .published_identity
                        .ok_or_else(|| invalid("copied identity missing"))?;
                    if !compatible(copied, actual) || node.entry.size != Some(copy.logical_bytes) {
                        return Err(invalid("file receipt identity/size mismatch"));
                    }
                    linked.entry(key).or_insert(copied);
                    published[i] = Some(copied);
                } else {
                    let first = linked.get(&key).copied().ok_or_else(|| {
                        invalid("hardlink receipt has no earlier copied group member")
                    })?;
                    if !compatible(first, actual) {
                        return Err(invalid("hardlink group topology differs"));
                    }
                    published[i] = Some(first);
                }
                state[i] = 2;
            },
            TreeStep::CopyEntry(_) if node.entry.kind == EntryKind::Symlink && state[i] == 0 => {
                let link = receipt.symlink.ok_or_else(|| invalid("symlink receipt missing"))?;
                if !compatible(link.identity, actual) {
                    return Err(invalid("symlink publication changed"));
                }
                published[i] = Some(link.identity);
                state[i] = 2;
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
            Ok(RetirementCoverage {
                relative: nodes[i].0.clone(),
                kind: entry.entry.kind,
                source: nodes[i].2,
                target: published[i].ok_or_else(|| invalid("unpublished target entry"))?,
            })
        })
        .collect()
}

#[cfg(test)]
#[path = "retirement_coverage_tests.rs"]
mod tests;
