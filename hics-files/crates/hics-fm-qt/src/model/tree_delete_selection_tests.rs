use super::*;

fn selection(
    owner: &TreeSelectionOwner,
) -> std::sync::MutexGuard<'_, hics_fm_core::SelectionContext<hics_fm_vfs::LocalIdentity>> {
    owner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn receipt(name: &str, inode: u64) -> TreeReceipt {
    (
        format!("file:///tree/{name}"),
        hics_fm_vfs::LocalIdentity {
            device_major: 1,
            device_minor: 2,
            inode,
            mount_id: Some(3),
            birth: Some((4, 5)),
        },
    )
}
fn fixture() -> (TreeDeleteSelectionIntent, Vec<TreeReceipt>) {
    let order = vec![receipt("previous", 1), receipt("deleted", 2), receipt("next", 3)];
    let owner = TreeSelectionOwner::default();
    let mut context = selection(&owner);
    context.select(&order[1], 0, &order);
    let revision = context.revision();
    drop(context);
    (
        TreeDeleteSelectionIntent {
            owner,
            revision,
            generation: 7,
            lead: Some(order[1].0.clone()),
            order: order.clone(),
        },
        order,
    )
}
#[test]
fn next_then_previous_requires_original_identity_and_excludes_targets() {
    let (intent, order) = fixture();
    let targets = BTreeSet::from([order[1].0.clone()]);
    let candidates = intent.candidates(&targets);
    assert_eq!(candidates, vec![order[2].clone(), order[0].clone()]);
    assert_eq!(
        intent.candidates(&BTreeSet::from([order[1].0.clone(), order[2].0.clone()])),
        vec![order[0].clone()]
    );
    let replacement = receipt("next", 99);
    let successor = candidates.into_iter().find_map(|candidate| {
        let observed = if candidate.0 == replacement.0 { replacement.1 } else { order[0].1 };
        validated_tree_successor(candidate, Some(observed))
    });
    assert_eq!(successor, Some(order[0].clone()));
    assert!(
        validated_tree_successor(order[2].clone(), None).is_none(),
        "tree delete selected successor without matching identity"
    );
    intent.apply(&intent.owner, 7, &order[1..2], successor, false);
    let context = selection(&intent.owner);
    assert_eq!(context.len(), 1);
    assert!(context.contains(&order[0].0, &order[0].1), "original first item not selectable");
    assert_eq!(context.lead(), Some(order[0].0.as_str()));
}
#[test]
fn successful_delete_selects_next_and_never_retains_removed_receipt() {
    let (intent, order) = fixture();
    intent.apply(&intent.owner, 7, &order[1..2], Some(order[2].clone()), false);
    let context = selection(&intent.owner);
    assert_eq!(context.len(), 1);
    assert!(context.contains(&order[2].0, &order[2].1), "next surviving row not selected");
    assert!(!context.contains(&order[1].0, &order[1].1), "removed row retained selection");
    assert_eq!(context.lead(), Some(order[2].0.as_str()));
}
#[test]
fn changed_generation_owner_selection_or_explicit_clear_rejects_intent() {
    let (intent, order) = fixture();
    intent.apply(&intent.owner, 8, &order[1..2], Some(order[2].clone()), false);
    assert!(
        selection(&intent.owner).contains(&order[1].0, &order[1].1),
        "owner selection lost second item"
    );
    let other = TreeSelectionOwner::default();
    selection(&other).select(&order[0], 0, &order);
    intent.apply(&other, 7, &order[1..2], Some(order[2].clone()), false);
    assert!(
        selection(&other).contains(&order[0].0, &order[0].1),
        "unrelated selection owner changed"
    );
    selection(&intent.owner).select(&order[0], 0, &order);
    intent.apply(&intent.owner, 7, &order[1..2], Some(order[2].clone()), false);
    assert!(
        selection(&intent.owner).contains(&order[0].0, &order[0].1),
        "original owner lost first item"
    );
    selection(&intent.owner).clear();
    intent.apply(&intent.owner, 7, &order[1..2], Some(order[2].clone()), false);
    assert!(selection(&intent.owner).is_empty(), "deleted selection retained by owner");
}
#[test]
fn empty_projection_has_no_successor_authority_even_with_a_retained_nested_lead() {
    let (mut intent, order) = fixture();
    // An empty projection must never borrow candidates from an older Tree cache.
    intent.order.clear();
    assert!(
        intent.candidates(&BTreeSet::from([order[1].0.clone()])).is_empty(),
        "deleted candidate still returned"
    );
    intent.apply(&intent.owner, 7, &order[1..2], Some(order[2].clone()), false);
    let context = selection(&intent.owner);
    assert_eq!(context.revision(), intent.revision);
    assert_eq!(context.len(), 1);
    assert!(context.contains(&order[1].0, &order[1].1), "expected second row not selected");
    assert!(!context.contains(&order[2].0, &order[2].1), "stale third row remains selected");
}
#[test]
fn no_success_is_noop_and_cancel_never_selects_successor() {
    let (intent, order) = fixture();
    intent.apply(&intent.owner, 7, &[], Some(order[2].clone()), false);
    assert_eq!(selection(&intent.owner).revision(), intent.revision);
    intent.apply(&intent.owner, 7, &order[1..2], Some(order[2].clone()), true);
    let context = selection(&intent.owner);
    assert!(context.is_empty(), "no survivor yet context still selected");
    assert_eq!(context.lead(), None);
}
#[test]
fn partial_failure_keeps_failed_receipt_and_preserves_surviving_lead() {
    let (mut intent, order) = fixture();
    {
        let mut context = selection(&intent.owner);
        context.select_all(&order[..2]);
        intent.revision = context.revision();
    }
    intent.apply(&intent.owner, 7, &order[1..2], Some(order[2].clone()), false);
    let context = selection(&intent.owner);
    assert_eq!(context.len(), 1);
    assert!(context.contains(&order[0].0, &order[0].1), "previous survivor not selected");
    assert_eq!(context.lead(), Some(order[0].0.as_str()));
    drop(context);
    let (mut intent, order) = fixture();
    {
        let mut context = selection(&intent.owner);
        context.select_all(&order[..2]);
        context.move_lead(order[0].0.clone());
        intent.lead = Some(order[0].0.clone());
        intent.revision = context.revision();
    }
    intent.apply(&intent.owner, 7, &order[1..2], None, false);
    let context = selection(&intent.owner);
    assert_eq!(context.lead(), Some(order[0].0.as_str()));
}
