//! Publication for FolderModel.
use super::*;

pub(super) fn publication_identity_matches(
    expected: hics_fm_vfs::LocalIdentity,
    actual: Option<hics_fm_vfs::LocalIdentity>,
) -> bool {
    // Preserve the provider's frozen observation, including optional fields. Known
    // fields may not disappear/change; absent birth/mount inherits the provider's
    // weaker identity guarantee and cannot prove absence of inode reuse/remount.
    actual == Some(expected)
}
pub(super) fn publication_entry_matches(
    target: &Uri,
    observed_uri: Option<&Uri>,
    expected: hics_fm_vfs::LocalIdentity,
    actual: Option<hics_fm_vfs::LocalIdentity>,
) -> bool {
    observed_uri == Some(target) && publication_identity_matches(expected, actual)
}
pub(super) fn publication_selection_admitted(
    context: &hics_fm_core::SelectionContext<hics_fm_vfs::LocalIdentity>,
    target: &Uri,
    identity: &hics_fm_vfs::LocalIdentity,
    create: bool,
    revision: u64,
) -> bool {
    if create {
        context.revision() == revision
    } else {
        context.contains(target.as_str(), identity) && context.lead() == Some(target.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn identity(inode: u64) -> hics_fm_vfs::LocalIdentity {
        hics_fm_vfs::LocalIdentity {
            device_major: 1,
            device_minor: 2,
            inode,
            mount_id: Some(3),
            birth: Some((4, 5)),
        }
    }
    #[test]
    fn publication_requires_exact_uri_and_full_frozen_identity()
    -> Result<(), Box<dyn std::error::Error>> {
        let uri = Uri::parse("file:///a/new%FF")?;
        let other = Uri::parse("file:///a/other%FF")?;
        let expected = identity(7);
        assert!(
            publication_entry_matches(&uri, Some(&uri), expected, Some(expected)),
            "identical publication rejected: {uri:?} {expected:?}"
        );
        assert!(
            !publication_entry_matches(&uri, Some(&other), expected, Some(expected)),
            "foreign URI {other:?} matched {uri:?}"
        );
        assert!(
            !publication_entry_matches(&uri, None, expected, Some(expected)),
            "missing URI accepted for {uri:?}"
        );
        assert!(
            !publication_entry_matches(&uri, Some(&uri), expected, None),
            "missing identity accepted for {uri:?}"
        );
        assert!(
            !publication_entry_matches(&uri, Some(&uri), expected, Some(identity(8))),
            "replacement inode 8 accepted as {expected:?}"
        );
        for actual in [
            hics_fm_vfs::LocalIdentity { birth: None, ..expected },
            hics_fm_vfs::LocalIdentity { birth: Some((9, 0)), ..expected },
            hics_fm_vfs::LocalIdentity { mount_id: None, ..expected },
            hics_fm_vfs::LocalIdentity { mount_id: Some(9), ..expected },
        ] {
            assert!(
                !publication_entry_matches(&uri, Some(&uri), expected, Some(actual)),
                "identity mismatch accepted: {actual:?} vs {expected:?}"
            );
            assert!(
                publication_entry_matches(&uri, Some(&uri), actual, Some(actual)),
                "identity rejected itself: {actual:?}"
            );
        }
        let optional = hics_fm_vfs::LocalIdentity { birth: None, mount_id: None, ..expected };
        assert!(
            publication_entry_matches(&uri, Some(&uri), optional, Some(optional)),
            "matching optional identity rejected: {optional:?}"
        );
        assert!(
            !publication_entry_matches(&uri, Some(&uri), optional, Some(expected)),
            "different optional evidence accepted: {optional:?} vs {expected:?}"
        );
        Ok(())
    }
    #[test]
    fn rename_migration_is_not_create_authority_and_newer_intent_wins()
    -> Result<(), Box<dyn std::error::Error>> {
        let old = Uri::parse("file:///a/old%FF")?;
        let new = Uri::parse("file:///a/new%FE")?;
        let other = Uri::parse("file:///a/other")?;
        let id = identity(7);
        let mut context = hics_fm_core::SelectionContext::default();
        context.navigate("file:///a");
        context.select_all(&[(old.to_string(), id)]);
        let revision = context.revision();
        let token = context.begin_rename();
        context.finish_rename(&token, &old, &new, false);
        assert!(
            publication_selection_admitted(&context, &new, &id, false, revision),
            "rename migration lost selection authority"
        );
        assert!(
            !publication_selection_admitted(&context, &new, &id, true, revision),
            "rename token authorized creation"
        );
        context.move_lead(&other.to_string());
        assert!(
            !publication_selection_admitted(&context, &new, &id, false, revision),
            "stale rename receipt overrode newer intent"
        );
        context.select_all(&[(new.to_string(), identity(8))]);
        assert!(
            !publication_selection_admitted(&context, &new, &id, false, revision),
            "creation ignored selection revision"
        );
        context.navigate("file:///b");
        context.finish_rename(&token, &old, &new, false);
        assert!(
            !publication_selection_admitted(&context, &new, &id, false, revision),
            "old rename selection survived reconciliation"
        );
        assert!(
            !publication_selection_admitted(&context, &new, &id, true, revision),
            "creation accepted obsolete selection"
        );
        Ok(())
    }
    #[test]
    fn mkdir_admission_is_cancelled_even_by_external_selection_reconciliation()
    -> Result<(), Box<dyn std::error::Error>> {
        let uri = Uri::parse("file:///a/new")?;
        let id = identity(7);
        let mut context = hics_fm_core::SelectionContext::default();
        context.navigate("file:///a");
        context.select_all(&[("file:///a/existing".into(), identity(8))]);
        let revision = context.revision();
        assert!(
            publication_selection_admitted(&context, &uri, &id, true, revision),
            "unchanged mkdir revision {revision} denied"
        );
        let observation = context.begin_observation("file:///a");
        context.finish_observation(&observation, &[], true);
        assert!(
            !publication_selection_admitted(&context, &uri, &id, true, revision),
            "external reconciliation failed to invalidate revision {revision}"
        );
        Ok(())
    }
}
