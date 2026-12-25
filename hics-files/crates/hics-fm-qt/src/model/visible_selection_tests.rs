//! visible selection tests module (tests).
use super::*;

#[test]
fn filtering_retains_identity_but_limits_count_and_command_targets() {
    let mut selection = Selection::default();
    selection.select_all(&[EntryId(1), EntryId(2)]);
    let filtered = BTreeMap::from([(EntryId(2), 0)]);
    assert_eq!(visible_selection_ids(&selection, &filtered), vec![EntryId(2)]);
    assert_eq!(selection.ids().collect::<Vec<_>>(), vec![EntryId(1), EntryId(2)]);
    let all = BTreeMap::from([(EntryId(1), 0), (EntryId(2), 1)]);
    assert_eq!(visible_selection_ids(&selection, &all).len(), 2);
    // Only a confirmed removal prunes the retained hidden identity.
    selection.reconcile(&BTreeSet::from([EntryId(2)]));
    assert_eq!(selection.ids().collect::<Vec<_>>(), vec![EntryId(2)]);
}

#[test]
fn confirmed_removal_preserves_the_lead_of_a_surviving_focused_row() {
    let mut selection = Selection::default();
    selection.select_all(&[EntryId(1), EntryId(2), EntryId(3)]);
    selection.reconcile(&BTreeSet::from([EntryId(1), EntryId(3)]));
    assert_eq!(
        selection.lead(),
        Some(EntryId(3)),
        "removing another row must not move focus off the surviving lead"
    );
    assert_eq!(
        selection.ids().collect::<Vec<_>>(),
        vec![EntryId(1), EntryId(3)],
        "only the confirmed removed identity may be pruned"
    );
    let filtered = BTreeMap::from([(EntryId(1), 0)]);
    assert_eq!(visible_selection_ids(&selection, &filtered), vec![EntryId(1)]);
    assert_eq!(
        selection.lead(),
        Some(EntryId(3)),
        "filtering must not drop the remembered focus identity before removal is confirmed"
    );
}
