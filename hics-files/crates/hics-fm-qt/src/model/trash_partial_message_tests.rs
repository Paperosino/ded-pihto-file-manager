//! trash partial message tests module (tests).
use super::*;

#[test]
fn checked_trash_reports_uncertain_publication_without_claiming_source_kept()
-> Result<(), Box<dyn std::error::Error>> {
    let uri = Uri::from_absolute_bytes(b"/var/tmp/dpfm/published-trash-object")?;
    let error = VfsError::Published {
        uri: uri.clone(),
        source: std::io::Error::other("published identity could not be verified"),
    };
    let text = describe_checked_trash_error(&error).to_string();
    assert_eq!(
        text,
        message(
            codes::TRASH_PUBLISHED_UNCERTAIN,
            &[uri.as_str(), "published identity could not be verified"],
        )
        .to_string()
    );
    assert!(
        text.contains(uri.as_str()),
        "partial Trash diagnostic omitted the affected URI {uri:?}: {text:?}"
    );
    assert!(
        text.contains("published identity could not be verified"),
        "partial Trash diagnostic omitted the identity verification error: {text:?}"
    );
    assert!(
        !text.contains("The source was kept"),
        "partial publication was described as a retained source: {text:?}"
    );
    assert_ne!(text, describe_trash_error(&error).to_string());
    let unsupported =
        VfsError::Unsupported { op: "identity-checked cross-filesystem trash", scheme: "file" };
    assert_eq!(
        describe_checked_trash_error(&unsupported).to_string(),
        message(codes::TRASH_OTHER_FILESYSTEM, &[]).to_string()
    );
    let changed = VfsError::SourceChanged { uri };
    assert_eq!(
        describe_checked_trash_error(&changed).to_string(),
        describe_trash_error(&changed).to_string()
    );
    Ok(())
}

#[test]
fn retained_copy_is_explained_as_partial_with_its_location_and_reason()
-> Result<(), Box<dyn std::error::Error>> {
    let uri = Uri::from_absolute_bytes(b"/var/tmp/dpfm/retained-copy")?;
    let error =
        VfsError::Published { uri: uri.clone(), source: std::io::Error::other("copy interrupted") };
    let text = describe_trash_error(&error).to_string();
    assert!(
        text.contains("The source was kept"),
        "a partial copy must not look like a no-op refusal"
    );
    assert!(text.contains(uri.as_str()), "the retained copy must remain locatable");
    assert!(text.contains("copy interrupted"), "keep the underlying diagnostic");
    Ok(())
}

#[test]
fn readonly_mount_is_not_immutable() -> Result<(), Box<dyn std::error::Error>> {
    let uri = Uri::parse("file:///media/item")?;
    let protected = describe_trash_error(&VfsError::Immutable { uri: uri.clone() });
    let readonly = describe_trash_error(&VfsError::from_io(
        std::io::Error::from_raw_os_error(libc::EROFS),
        &uri,
    ));
    assert_eq!(protected.to_string(), message("trash_immutable", &[]).to_string());
    assert_eq!(readonly.to_string(), message("trash_read_only", &[]).to_string());
    assert_ne!(protected.to_string(), readonly.to_string());
    Ok(())
}
