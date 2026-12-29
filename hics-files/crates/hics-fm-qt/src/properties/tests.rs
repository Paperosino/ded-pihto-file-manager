use super::*;

#[test]
fn mime_cancellation_keeps_sibling_reads_and_rejects_replaced_work() {
    let mut model = PropertiesModelRust::default();
    let sibling = model.cancellation.child_token();
    let first = model.type_context();
    let retry = model.type_context();
    assert!(first.cancellation.is_cancelled(), "old MIME job remained live");
    assert!(!retry.cancellation.is_cancelled(), "new MIME job inherited cancellation");
    model.type_token.cancel();
    assert!(retry.cancellation.is_cancelled(), "Stop did not reach MIME worker");
    assert!(!sibling.is_cancelled(), "Stop cancelled a sibling operation");
    let last = model.type_context();
    drop(model);
    assert!(last.cancellation.is_cancelled(), "MIME worker outlived its owner");
    assert!(sibling.is_cancelled(), "detection detached the original dialog token");
}

#[tokio::test]
async fn save_panic_after_stop_is_delivered_as_worker_failure() {
    for op in ["acl", "permissions"] {
        let dialog = CancellationToken::new();
        let stop = dialog.child_token();
        let result = guarded_save::<()>(op, async {
            stop.cancel();
            tokio::task::yield_now().await;
            std::panic::resume_unwind(Box::new("private payload"))
        })
        .await;
        assert!(
            matches!(result, Err(hics_fm_ops::OperationError::Worker(id)) if id == op),
            "A worker panic must return a worker error with the original operation ID"
        );
        assert!(
            !dialog.is_cancelled(),
            "A worker panic must leave the dialog cancellation token unchanged"
        );
    }
}

mod count_wiring {

    /// A usable directory link count produces a lower bound ending in `+`; filesystems
    /// without that convention need an exact count instead.
    #[test]
    fn a_directory_reports_a_count_from_its_link_count() -> Result<(), std::io::Error> {
        use std::os::unix::fs::MetadataExt;
        let root = tempfile::tempdir()?;
        std::fs::create_dir(root.path().join("sub-a"))?;
        std::fs::create_dir(root.path().join("sub-b"))?;
        std::fs::write(root.path().join("file.txt"), b"x")?;
        let nlink = u32::try_from(std::fs::metadata(root.path())?.nlink())
            .map_err(|_| std::io::Error::other("link count does not fit"))?;
        let bound = hics_fm_core::EntryCount::from_nlink(nlink);
        if nlink >= 2 {
            let count = bound.ok_or_else(|| std::io::Error::other("missing usable bound"))?;
            // Two subdirectories contribute links; the file contributes none.
            assert_eq!(count.lower(), 2);
            assert_eq!(count.display(), "2+");
        } else {
            // btrfs reports nlink=1 for directories, without a subdirectory estimate.
            assert_eq!(bound, None, "do not fabricate a lower bound");
        }
        let counted = std::fs::read_dir(root.path())?.collect::<Result<Vec<_>, _>>()?.len() as u64;
        assert_eq!(counted, 3, "count both subdirectories and the file");
        let exact = hics_fm_core::EntryCount::best(Some(counted), Some(nlink));
        assert_eq!(exact, Some(hics_fm_core::EntryCount::Exact(3)));
        assert_eq!(exact.map(|count| count.display()), Some("3".to_owned()));
        Ok(())
    }
}

#[test]
fn unresolved_principals_fall_back_independently() {
    let ids = Some((21, 42));
    assert_eq!(principal_text(ids, None, |_, _| None).0, "21:42");
    assert_eq!(principal_text(ids, None, |group, _| group.then(|| "staff".into())).0, "21:staff");
    assert_eq!(principal_text(ids, None, |group, _| (!group).then(|| "user".into())).0, "user:42");
}

#[test]
fn capability_states_retain_their_distinct_reason_in_validation_json() {
    use hics_fm_backend_local::{CapabilityInspection, CapabilitySet};
    let present = CapabilitySet {
        permitted: vec!["cap_setuid"],
        inheritable: vec!["cap_dac_read_search"],
        effective: true,
        root_id: Some(1000),
    };
    let (encoded, issue) = encode_capabilities(&CapabilityInspection::Present(present));
    assert_eq!(encoded["permitted"], serde_json::json!(["cap_setuid"]), "permitted set");
    assert_eq!(
        encoded["inheritable"],
        serde_json::json!(["cap_dac_read_search"]),
        "inheritable set"
    );
    assert_eq!(encoded["effective"], serde_json::json!(true), "effective flag");
    assert_eq!(encoded["rootId"], serde_json::json!(1000), "root id");
    assert!(issue.is_null(), "present capabilities must not carry an issue");
    for (state, expected) in [
        (CapabilityInspection::Absent, serde_json::Value::Null),
        (CapabilityInspection::Unsupported, serde_json::json!("unsupported")),
        (CapabilityInspection::PermissionDenied, serde_json::json!("denied")),
        (CapabilityInspection::Unreadable, serde_json::json!("unreadable")),
        (CapabilityInspection::Invalid, serde_json::json!("invalid")),
    ] {
        let (encoded, issue) = encode_capabilities(&state);
        assert!(encoded.is_null(), "capability payload must stay empty for {state:?}");
        assert_eq!(issue, expected, "issue category for {state:?}");
    }
}

#[test]
fn xattr_names_escape_control_bytes_and_distinguish_literal_backslashes() {
    assert_eq!(escaped_attribute(b"user.\xff"), r"user.\xFF");
    assert_eq!(escaped_attribute(br"user.\xFF"), r"user.\\xFF");
    assert_eq!(escaped_attribute("user.я/\n".as_bytes()), r"user.я/\n");
    assert_eq!(escaped_attribute("user.\u{202e}".as_bytes()), r"user.\u{202e}");
}

#[test]
fn acl_error_causes_keep_their_distinct_localized_messages()
-> Result<(), Box<dyn std::error::Error>> {
    let uri = hics_fm_core::Uri::parse("file:///var/tmp/x")?;
    let unsupported = VfsError::Unsupported { op: "set_acl", scheme: "file" };
    let denied = VfsError::PermissionDenied { uri: uri.clone() };
    let invalid = VfsError::InvalidInput("bad acl".into());
    let changed = VfsError::SourceChanged { uri: uri.clone() };
    let read_only = VfsError::from_io(std::io::Error::from_raw_os_error(libc::EROFS), &uri);
    assert_eq!(describe_acl_error(&unsupported), message(codes::ACL_UNSUPPORTED, &[]));
    assert_eq!(describe_acl_error(&denied), message(codes::ACL_PERMISSION, &[]));
    let remote = VfsError::NfsMetadataDenied {
        uri: uri.clone(),
        source: std::io::Error::from_raw_os_error(libc::EPERM),
    };
    assert_eq!(
        describe_acl_error(&remote).to_string(),
        "The NFS server restricts changes to file metadata."
    );
    assert_ne!(describe_acl_error(&remote), describe_acl_error(&denied));
    assert_eq!(describe_acl_error(&invalid), message(codes::ACL_INVALID, &[]));
    assert_eq!(describe_acl_error(&changed), message(codes::ACL_CHANGED, &[]));
    assert_eq!(describe_acl_error(&read_only), message(codes::ACL_READ_ONLY, &[]));
    assert_eq!(describe_acl_error(&VfsError::Cancelled), message(codes::OPERATION_CANCELLED, &[]));
    Ok(())
}
