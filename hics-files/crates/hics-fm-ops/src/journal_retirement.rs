//! Retirement-specific journal validation, kept out of journal.rs to bound file size.
use crate::MutationKind;
use crate::journal::{Event, EventKind, RetirementIntent};
use hics_fm_core::Uri;

pub(super) fn retirement_event_valid(events: &[Event], event: &Event) -> bool {
    let supported = matches!(
        (event.v, event.retirement, &event.kind),
        (
            1,
            None,
            EventKind::Begin { .. }
                | EventKind::StepDone { .. }
                | EventKind::Commit { .. }
                | EventKind::Abort { .. }
                | EventKind::Reviewed
                | EventKind::CopyPart { .. }
                | EventKind::CopyBatch { .. }
        ) | (
            3,
            None,
            EventKind::BatchBegin { .. }
                | EventKind::BatchPlan { .. }
                | EventKind::BatchReady
                | EventKind::BatchRolledBack
                | EventKind::StepDone { .. }
                | EventKind::Commit { .. }
        ) | (2, None, EventKind::StepDone { .. })
            | (
                2,
                Some(
                    RetirementIntent::RetainedSource
                        | RetirementIntent::RestoreSource
                        | RetirementIntent::PurgeSource
                ),
                EventKind::Begin { kind: MutationKind::Rename, .. },
            )
    );
    let anchor_valid = event.retained_anchor.is_none_or(|anchor| anchor.valid())
        && (event.retained_anchor.is_none()
            || (event.v == 2 && matches!(event.kind, EventKind::StepDone { .. })));
    let restore_begin = event.retirement == Some(RetirementIntent::RestoreSource);
    let purge_begin = event.retirement == Some(RetirementIntent::PurgeSource);
    let restore_valid = if restore_begin {
        event.restore_of.is_some_and(|op| {
            events
                .iter()
                .any(|e| e.op == op && e.retirement == Some(RetirementIntent::RetainedSource))
        }) && event.restore_claim.as_ref().is_some_and(|uri| Uri::parse(uri).is_ok())
            && event.restore_result.is_none()
    } else if purge_begin {
        event.restore_of.is_some_and(|op| {
            events
                .iter()
                .any(|e| e.op == op && e.retirement == Some(RetirementIntent::RetainedSource))
        }) && event.restore_claim.is_none()
            && event.restore_result.is_none()
    } else {
        event.restore_of.is_none() && event.restore_claim.is_none()
    };
    let restore_begin_event = || {
        events.iter().find(|e| {
            e.op == event.op
                && matches!(
                    e.retirement,
                    Some(RetirementIntent::RestoreSource | RetirementIntent::PurgeSource)
                )
        })
    };
    let result_valid = event.restore_result.as_ref().is_none_or(|result| {
        event.v == 2
            && matches!(event.kind, EventKind::StepDone { .. })
            && result.valid()
            && restore_begin_event().is_some_and(|begin| {
                if let crate::RetainedSourceRestore::Purged { payload, observed } = result {
                    return begin.retirement == Some(RetirementIntent::PurgeSource)
                        && matches!(
                            &begin.kind,
                            EventKind::Begin { target, .. } if target == payload
                        )
                        && matches!(
                            &event.kind,
                            EventKind::StepDone { observed: Some(done), .. }
                                if done == observed
                        );
                }
                if begin.retirement == Some(RetirementIntent::PurgeSource) {
                    return matches!(result, crate::RetainedSourceRestore::Unknown { .. });
                }
                match (&begin.kind, result, &event.kind) {
                    (
                        EventKind::Begin { target, observed: Some(expected), .. },
                        crate::RetainedSourceRestore::Restored { source, observed },
                        EventKind::StepDone {
                            created: Some(created), observed: Some(done), ..
                        },
                    ) => {
                        source == target
                            && observed == expected
                            && done == expected
                            && created == source
                    },
                    (_, crate::RetainedSourceRestore::Unknown { .. }, _) => true,
                    _ => false,
                }
            })
    });
    let commit_valid = !matches!(event.kind, EventKind::Commit { .. })
        || restore_begin_event().is_none()
        || events
            .iter()
            .rev()
            .find(|e| e.op == event.op && matches!(e.kind, EventKind::StepDone { .. }))
            .is_some_and(|e| {
                matches!(
                    e.restore_result,
                    Some(
                        crate::RetainedSourceRestore::Restored { .. }
                            | crate::RetainedSourceRestore::Purged { .. }
                    )
                )
            });
    supported && anchor_valid && restore_valid && result_valid && commit_valid
}
