//! Recoverable cross-filesystem tree move. Retained data is never auto-purged.
use hics_fm_core::Uri;
use hics_fm_vfs::{EntryKind, Follow, LocalIdentity, OpContext, StatSync, VfsBackend as _};

/// Review-required location, persisted before any source claim.
#[derive(Clone, Debug)]
pub(crate) struct MoveTreeRecovery {
    pub op: hics_fm_ops::OpId,
    pub quarantine: Uri,
    pub intended_payload: Uri,
    pub payload: Option<Uri>,
    pub disposition: Option<hics_fm_backend_local::RetirementDisposition>,
}
/// Every result remains a partial, review-required move. No source data is purged.
#[derive(Debug)]
pub(crate) struct MoveTreeOutcome {
    pub source: Uri,
    pub target: Uri,
    pub recovery: MoveTreeRecovery,
    pub disposition: hics_fm_backend_local::RetirementDisposition,
    pub detail: String,
}
/// Failure preserves known effects and review location instead of claiming rollback.
#[derive(Debug)]
pub(crate) struct MoveTreeFailure {
    pub phase: &'static str,
    pub source: Uri,
    pub target: Uri,
    pub destination_may_exist: bool,
    pub recovery: Option<MoveTreeRecovery>,
    pub detail: String,
}
impl MoveTreeFailure {
    pub(crate) fn user_message(&self) -> String {
        if self.phase == "copy_with_links" {
            crate::model::message(
                "move_links_incomplete",
                &[self.source.as_str(), self.target.as_str(), &self.detail],
            )
            .to_string()
        } else {
            crate::model::message("move_tree_incomplete", &[&self.to_string()]).to_string()
        }
    }
}
impl std::fmt::Display for MoveTreeFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}: {} (source={}, target={}, copied={}, recovery={})",
            self.phase,
            self.detail,
            self.source,
            self.target,
            self.destination_may_exist,
            self.recovery.as_ref().map_or_else(
                || "none".to_owned(),
                |value| value
                    .payload
                    .as_ref()
                    .map_or_else(|| "unknown".to_owned(), ToString::to_string)
            )
        )
    }
}
/// Preserve the backend outcome even when durable StepDone recording fails.
fn retirement_failure(
    source: &Uri,
    target: &Uri,
    mut recovery: MoveTreeRecovery,
    error: hics_fm_ops::RetirementExecutionError<hics_fm_backend_local::RetirementClaim>,
) -> MoveTreeFailure {
    let detail = match error {
        hics_fm_ops::RetirementExecutionError::Journal { outcome, error } => {
            recovery.payload = outcome.payload;
            recovery.disposition = Some(outcome.disposition);
            format!("{}; retained observation journal failed: {error}", outcome.detail)
        },
        hics_fm_ops::RetirementExecutionError::Backend(error) => {
            recovery.payload = None;
            recovery.disposition = None;
            format!("retirement backend: {error}")
        },
        hics_fm_ops::RetirementExecutionError::Worker(error) => {
            recovery.payload = None;
            recovery.disposition = None;
            format!("retirement worker: {error}")
        },
        hics_fm_ops::RetirementExecutionError::WorkerFailure { op, source } => {
            recovery.payload = None;
            recovery.disposition = None;
            format!("retirement worker at {op}: {source}")
        },
        // A newer engine may have completed the mutation. Do not infer either
        // removal or a safe retry from a variant this UI does not recognize.
        _ => {
            recovery.payload = None;
            recovery.disposition = None;
            "retirement outcome unknown".to_owned()
        },
    };
    MoveTreeFailure {
        phase: "source_retirement",
        source: source.clone(),
        target: target.clone(),
        destination_may_exist: true,
        recovery: Some(recovery),
        detail,
    }
}
fn parent(uri: &Uri) -> Result<Uri, String> {
    let bytes = uri.local_bytes();
    let split = bytes
        .iter()
        .rposition(|byte| *byte == b'/')
        .ok_or_else(|| "missing URI parent".to_owned())?;
    if split + 1 == bytes.len() {
        return Err("non-leaf source/destination".to_owned());
    }
    Uri::from_absolute_bytes(if split == 0 {
        b"/"
    } else {
        bytes.get(..split).ok_or("missing URI parent")?
    })
    .map_err(|error| error.to_string())
}
fn child(parent: &Uri, name: &[u8]) -> Result<Uri, String> {
    let mut bytes = parent.local_bytes().to_vec();
    if !bytes.ends_with(b"/") {
        bytes.push(b'/');
    }
    bytes.extend_from_slice(name);
    Uri::from_absolute_bytes(&bytes).map_err(|error| error.to_string())
}
/// Copy a selected tree, verify exact receipt coverage and byte/namespace equivalence,
/// then claim its source into a same-filesystem descriptor-anchored quarantine.
/// Selected identity and cancellation are supplied by the caller. There is no automatic
/// recursive deletion; the returned outcome must be presented as partial/review-required.
pub(crate) async fn move_directory_across_filesystems(
    source: &Uri,
    target: &Uri,
    selected: LocalIdentity,
    context: OpContext,
) -> Result<MoveTreeOutcome, MoveTreeFailure> {
    let failed = |phase, copied, recovery, detail: String| MoveTreeFailure {
        phase,
        source: source.clone(),
        target: target.clone(),
        destination_may_exist: copied,
        recovery,
        detail,
    };
    let backend = hics_fm_backend_local::LocalBackend;
    let observed = backend
        .stat(source, Follow::NoFollow, StatSync::Refresh, context.child())
        .await
        .map_err(|error| failed("source_precondition", false, None, error.to_string()))?;
    let identity = observed
        .local_identity
        .filter(|id| selected.matches_observation(*id))
        .filter(|_| observed.kind == EntryKind::Directory)
        .ok_or_else(|| {
            failed(
                "source_precondition",
                false,
                None,
                "selected source identity/type changed".to_owned(),
            )
        })?;
    let plan = hics_fm_ops::plan_tree_ref(
        &backend,
        source.clone(),
        identity,
        hics_fm_ops::TreeLimits::default(),
        context.child(),
    )
    .await
    .map_err(|error| failed("planning", false, None, error.to_string()))?;
    let target_parent =
        parent(target).map_err(|error| failed("destination_precondition", false, None, error))?;
    let expected_parent = backend
        .stat(&target_parent, Follow::NoFollow, StatSync::Refresh, context.child())
        .await
        .map_err(|error| failed("destination_precondition", false, None, error.to_string()))?
        .local_identity
        .ok_or_else(|| {
            failed(
                "destination_precondition",
                false,
                None,
                "destination parent identity missing".to_owned(),
            )
        })?;
    if context.destination_guard.as_ref().is_some_and(|(uri, captured)| {
        uri != &target_parent || !captured.matches_observation(expected_parent)
    }) {
        return Err(failed(
            "destination_precondition",
            false,
            None,
            "destination parent changed since paste began".to_owned(),
        ));
    }
    let space = backend
        .filesystem_space(&target_parent, context.child())
        .await
        .map_err(|error| failed("space_preflight", false, None, error.to_string()))?;
    let entries =
        plan.entries.iter().map(|node| (node.entry.kind, node.entry.size)).collect::<Vec<_>>();
    let required = required_units(&entries, space.allocation_unit).ok_or_else(|| {
        failed("space_preflight", false, None, "source allocation estimate unavailable".to_owned())
    })?;
    if space.read_only || required > space.available_bytes {
        return Err(failed(
            "space_preflight",
            false,
            None,
            format!(
                "read_only={}, required={}, available={}",
                space.read_only, required, space.available_bytes
            ),
        ));
    }
    let engine = crate::operations::engine()
        .await
        .map_err(|error| failed("journal", false, None, error.to_string()))?;
    let receipts = engine
        .copy_tree(
            &plan,
            target.clone(),
            expected_parent,
            {
                let mut options = hics_fm_vfs::CopyFileOptions::private_data();
                options.preserve_mode = true;
                options.preserve_owner = true;
                options.preserve_times = true;
                options.preserve_xattrs = true;
                options.preserve_acl = true;
                options.allow_metadata_warnings = true;
                options
            },
            context.child(),
        )
        .await
        .map_err(|error| {
            failed(
                if plan.hardlink_groups.is_empty() { "copy" } else { "copy_with_links" },
                true,
                None,
                error.to_string(),
            )
        })?;
    let pairs = hics_fm_ops::retirement_coverage(&plan, &receipts, target)
        .map_err(|error| failed("receipt_coverage", true, None, error.to_string()))?;
    let nodes = pairs
        .into_iter()
        .map(|pair| hics_fm_backend_local::RetirementNode {
            relative: pair.relative,
            kind: pair.kind,
            source: pair.source,
            target: pair.target,
        })
        .collect();
    retire_verified(source, target, identity, nodes, context).await
}

/// A single regular file uses the same durable claim and explicit restore as a tree.
pub(crate) async fn retire_verified(
    source: &Uri,
    target: &Uri,
    identity: LocalIdentity,
    nodes: Vec<hics_fm_backend_local::RetirementNode>,
    context: OpContext,
) -> Result<MoveTreeOutcome, MoveTreeFailure> {
    let failed = |phase, copied, recovery, detail: String| MoveTreeFailure {
        phase,
        source: source.clone(),
        target: target.clone(),
        destination_may_exist: copied,
        recovery,
        detail,
    };
    let engine = crate::operations::engine()
        .await
        .map_err(|error| failed("journal", true, None, error.to_string()))?;
    let backend = hics_fm_backend_local::LocalBackend;
    let prepared = backend
        .prepare_retirement(source.clone(), target.clone(), nodes, context.child())
        .await
        .map_err(|error| failed("readback_verification", true, None, error.to_string()))?;
    let nonce = hics_fm_ops::OpId::new()
        .map_err(|error| failed("retirement_admission", true, None, error.to_string()))?;
    let name = format!(".hics-retained-{nonce}").into_bytes();
    let source_parent =
        parent(source).map_err(|error| failed("retirement_admission", true, None, error))?;
    let quarantine = child(&source_parent, &name)
        .map_err(|error| failed("retirement_admission", true, None, error))?;
    let payload = child(&quarantine, b"payload")
        .map_err(|error| failed("retirement_admission", true, None, error))?;
    let review = engine
        .begin_retirement_review(source.clone(), payload.clone(), identity, context.child())
        .await
        .map_err(|error| failed("retirement_journal", true, None, error.to_string()))?;
    let mut recovery = MoveTreeRecovery {
        op: review.op(),
        quarantine,
        intended_payload: payload,
        payload: None,
        disposition: None,
    };
    let claim = review
        .run_retirement_anchored(context.child(), move |context| async move {
            let claim = hics_fm_backend_local::LocalBackend
                .claim_retirement(prepared, name, context)
                .await?;
            let actual = claim.payload.clone().zip(claim.observed);
            let anchor = claim.anchor.map(|anchor| hics_fm_ops::RetainedSourceAnchor {
                source_parent: anchor.source_parent.into(),
                quarantine: anchor.quarantine.into(),
                payload: anchor.payload.into(),
            });
            Ok((claim, actual, anchor))
        })
        .await
        .map_err(|error| retirement_failure(source, target, recovery.clone(), error))?;
    recovery.payload = claim.payload.clone();
    recovery.disposition = Some(claim.disposition);
    Ok(MoveTreeOutcome {
        source: source.clone(),
        target: target.clone(),
        recovery,
        disposition: claim.disposition,
        detail: claim.detail,
    })
}

/// Bytes the planned tree will occupy at the destination, rounded up to whole allocation
/// units (REQ-OPS-027).
///
/// Directories and symlinks take a unit each in the worst case; a regular file takes its
/// size rounded to the unit. `None` means the estimate is unknown — a file whose size the
/// planner could not read — and the caller must refuse rather than guess.
/// The estimator's arithmetic, separated so it can be tested without building a plan.
///
/// `entries` pairs each planned item's kind with its logical size.
fn required_units(
    entries: &[(hics_fm_vfs::EntryKind, Option<u64>)],
    allocation_unit: u64,
) -> Option<u128> {
    if allocation_unit == 0 {
        return None;
    }
    let unit = u128::from(allocation_unit);
    entries.iter().try_fold(0_u128, |sum, (kind, size)| {
        let bytes = match kind {
            hics_fm_vfs::EntryKind::File => {
                let size = u128::from((*size)?);
                size.div_ceil(unit) * unit
            },
            // A directory or a symlink needs at least one unit for its own entry.
            _ => unit,
        };
        sum.checked_add(bytes)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    type TestResult = Result<(), Box<dyn std::error::Error>>;
    fn uri(path: &[u8]) -> Result<Uri, Box<dyn std::error::Error>> {
        Ok(Uri::from_absolute_bytes(path)?)
    }
    #[test]
    fn failed_journal_preserves_actual_location_and_disposition_without_rewriting_intent()
    -> TestResult {
        use hics_fm_backend_local::{RetirementClaim, RetirementDisposition};
        let source = uri(b"/original/source")?;
        let target = uri(b"/destination/tree")?;
        let intended = uri(b"/original/.hics-retained-test/payload")?;
        let actual = uri(b"/renamed/.hics-retained-test/payload")?;
        let recovery = MoveTreeRecovery {
            op: hics_fm_ops::OpId::new()?,
            quarantine: uri(b"/original/.hics-retained-test")?,
            intended_payload: intended.clone(),
            payload: None,
            disposition: None,
        };
        let error = hics_fm_ops::RetirementExecutionError::Journal {
            outcome: RetirementClaim {
                anchor: None,
                quarantine: recovery.quarantine.clone(),
                intended_payload: intended.clone(),
                payload: Some(actual.clone()),
                observed: None,
                disposition: RetirementDisposition::RetainedChanged,
                detail: "retained after source-parent rename".to_owned(),
            },
            error: Box::new(hics_fm_ops::OperationError::Worker(
                "injected fsync failure".to_owned(),
            )),
        };
        let failure = retirement_failure(&source, &target, recovery.clone(), error);
        let known = failure.recovery.ok_or("missing recovery")?;
        assert_eq!(known.payload, Some(actual));
        assert_eq!(known.intended_payload, intended);
        assert_eq!(known.disposition, Some(RetirementDisposition::RetainedChanged));
        assert!(
            failure.destination_may_exist,
            "retained source after publication was reported as having no possible destination"
        );
        for error in [
            hics_fm_ops::RetirementExecutionError::Backend(hics_fm_vfs::VfsError::Cancelled),
            hics_fm_ops::RetirementExecutionError::Worker("worker disappeared".to_owned()),
        ] {
            let failed = retirement_failure(&source, &target, recovery.clone(), error);
            let unknown = failed.recovery.ok_or("missing intended recovery")?;
            assert_eq!(unknown.payload, None);
            assert_eq!(unknown.disposition, None);
            assert_eq!(unknown.intended_payload, known.intended_payload);
        }
        Ok(())
    }
    mod space {
        use super::super::*;

        #[test]
        fn the_estimate_rounds_each_file_up_to_a_whole_allocation_unit() {
            use hics_fm_vfs::EntryKind::{Directory, File, Symlink};
            // 4096-byte units: 1 byte -> one unit, 4097 bytes -> two units, and a directory
            // and a symlink take one unit each for their own entry: 1+2+1+1 = 5 units.
            let entries = [(File, Some(1)), (File, Some(4097)), (Directory, None), (Symlink, None)];
            assert_eq!(required_units(&entries, 4096), Some(5 * 4096));
        }

        #[test]
        fn an_unknown_file_size_refuses_to_guess() {
            use hics_fm_vfs::EntryKind::File;
            // A file whose size could not be read must not be counted as zero: the caller
            // refuses the move instead of starting one that may not fit (REQ-OPS-027).
            assert_eq!(required_units(&[(File, None)], 4096), None);
        }

        #[test]
        fn a_zero_allocation_unit_makes_the_estimate_unknown() {
            use hics_fm_vfs::EntryKind::Directory;
            assert_eq!(required_units(&[(Directory, None)], 0), None);
        }

        #[test]
        fn an_empty_plan_needs_nothing() {
            assert_eq!(required_units(&[], 4096), Some(0));
        }
    }
}
