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
    assert!(publication_entry_matches(&uri, Some(&uri), expected, Some(expected)));
    assert!(!publication_entry_matches(&uri, Some(&other), expected, Some(expected)));
    assert!(!publication_entry_matches(&uri, None, expected, Some(expected)));
    assert!(!publication_entry_matches(&uri, Some(&uri), expected, None));
    assert!(!publication_entry_matches(&uri, Some(&uri), expected, Some(identity(8))));
    for actual in [
        hics_fm_vfs::LocalIdentity { birth: None, ..expected },
        hics_fm_vfs::LocalIdentity { birth: Some((9, 0)), ..expected },
        hics_fm_vfs::LocalIdentity { mount_id: None, ..expected },
        hics_fm_vfs::LocalIdentity { mount_id: Some(9), ..expected },
    ] {
        assert!(!publication_entry_matches(&uri, Some(&uri), expected, Some(actual)));
        assert!(publication_entry_matches(&uri, Some(&uri), actual, Some(actual)));
    }
    let optional = hics_fm_vfs::LocalIdentity { birth: None, mount_id: None, ..expected };
    assert!(publication_entry_matches(&uri, Some(&uri), optional, Some(optional)));
    assert!(!publication_entry_matches(&uri, Some(&uri), optional, Some(expected)));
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
    context.navigate("file:///a".into());
    context.select_all(&[(old.to_string(), id)]);
    let revision = context.revision();
    let token = context.begin_rename();
    context.finish_rename(&token, &old, &new, false);
    assert!(publication_selection_admitted(&context, &new, &id, false, revision));
    assert!(!publication_selection_admitted(&context, &new, &id, true, revision));
    context.move_lead(other.to_string());
    assert!(!publication_selection_admitted(&context, &new, &id, false, revision));
    context.select_all(&[(new.to_string(), identity(8))]);
    assert!(!publication_selection_admitted(&context, &new, &id, false, revision));
    context.navigate("file:///b".into());
    context.finish_rename(&token, &old, &new, false);
    assert!(!publication_selection_admitted(&context, &new, &id, false, revision));
    assert!(!publication_selection_admitted(&context, &new, &id, true, revision));
    Ok(())
}
#[test]
fn mkdir_admission_is_cancelled_even_by_external_selection_reconciliation()
-> Result<(), Box<dyn std::error::Error>> {
    let uri = Uri::parse("file:///a/new")?;
    let id = identity(7);
    let mut context = hics_fm_core::SelectionContext::default();
    context.navigate("file:///a".into());
    context.select_all(&[("file:///a/existing".into(), identity(8))]);
    let revision = context.revision();
    assert!(publication_selection_admitted(&context, &uri, &id, true, revision));
    let observation = context.begin_observation("file:///a");
    context.finish_observation(&observation, &[], true);
    assert!(!publication_selection_admitted(&context, &uri, &id, true, revision));
    Ok(())
}
