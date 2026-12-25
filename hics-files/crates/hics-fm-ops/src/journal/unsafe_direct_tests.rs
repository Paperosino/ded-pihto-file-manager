//! unsafe direct tests module (tests).
use super::*;

fn step(op: OpId, unsafe_direct: bool) -> Result<Event, JournalError> {
    Event::new(
        op,
        EventKind::StepDone {
            observed: None,
            step: 0,
            created: Some("file:///tmp/target".into()),
            tmp: None,
            unsafe_direct,
        },
    )
}

/// REQ-OPS-950: a step that skipped staging carries the marker, and a staged step does
/// not. The marker has to survive serialisation, because that is the only form recovery
/// ever reads.
#[test]
fn the_unsafe_flag_survives_serialisation() -> Result<(), Box<dyn std::error::Error>> {
    let op = OpId::new()?;
    let safe = serde_json::to_string(&step(op, false)?)?;
    let unsafe_line = serde_json::to_string(&step(op, true)?)?;
    assert!(
        !safe.contains("unsafe_direct"),
        "a staged step must not claim the unsafe marker: {safe}"
    );
    assert!(
        unsafe_line.contains("unsafe_direct"),
        "a direct step must carry the marker: {unsafe_line}"
    );
    let back: Event = serde_json::from_str(&unsafe_line)?;
    match back.kind {
        EventKind::StepDone { unsafe_direct, .. } => {
            assert!(unsafe_direct, "the marker must survive the round trip");
        },
        other => return Err(format!("wrong kind: {other:?}").into()),
    }
    // A record written before this field existed must still decode, and must read as
    // staged: that is what it was. Removing the field from a real encoded line is the
    // honest way to build that record.
    let legacy_line = unsafe_line.replace(",\"unsafe_direct\":true", "");
    assert!(legacy_line.contains("tmp"), "the line still carries the other fields");
    let legacy: Event = serde_json::from_str(&legacy_line)?;
    match legacy.kind {
        EventKind::StepDone { unsafe_direct, .. } => {
            assert!(!unsafe_direct, "an older record reads as staged");
        },
        other => return Err(format!("wrong kind: {other:?}").into()),
    }
    Ok(())
}

/// The kind itself tells recovery whether a completed copy may be assumed whole.
#[test]
fn the_unsafe_kind_is_marked_unsafe() {
    assert!(
        MutationKind::CopyFileUnsafe.is_unsafe(),
        "CopyFileUnsafe lost its unsafe classification"
    );
    assert!(
        !MutationKind::CopyFile.is_unsafe(),
        "staged CopyFile unexpectedly classified as unsafe"
    );
    assert_eq!(MutationKind::CopyFileUnsafe.report_name(), "copy-unsafe");
    assert_eq!(MutationKind::CopyFile.report_name(), "copy");
}
