//! Tree delete for FolderModel.
use super::*;

pub(super) struct TreeDeleteSelectionIntent {
    owner: TreeSelectionOwner,
    revision: u64,
    pub(super) generation: u64,
    pub(super) lead: Option<String>,
    order: Vec<TreeReceipt>,
}
impl TreeDeleteSelectionIntent {
    pub(super) fn capture(model: &qobject::FolderModel, tree: bool) -> Self {
        let owner = Arc::clone(&model.rust().selection_context);
        let context = owner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let revision = context.revision();
        let lead = context.lead().map(str::to_owned);
        drop(context);
        Self {
            owner,
            revision,
            lead,
            generation: model.rust().generation,
            order: if tree { model.tree_context_order() } else { model.context_order() },
        }
    }
    pub(super) fn candidates(&self, targets: &BTreeSet<String>) -> Vec<TreeReceipt> {
        self.lead
            .as_ref()
            .and_then(|lead| self.order.iter().position(|(uri, _)| uri == lead))
            .map(|index| {
                self.order
                    .iter()
                    .skip(index + 1)
                    .chain(self.order.iter().take(index).rev())
                    .filter(|(uri, _)| !targets.contains(uri))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }
    pub(super) fn apply(
        &self,
        owner: &TreeSelectionOwner,
        generation: u64,
        removed: &[TreeReceipt],
        successor: Option<TreeReceipt>,
        cancelled: bool,
    ) {
        if self.order.is_empty()
            || generation != self.generation
            || !Arc::ptr_eq(&self.owner, owner)
        {
            return;
        }
        let mut context = owner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if context.revision() != self.revision || removed.is_empty() {
            return;
        }
        for receipt in removed {
            if context.contains(&receipt.0, &receipt.1) {
                context.select(receipt, 1, &[]);
            }
        }
        let lead_removed =
            self.lead.as_ref().is_some_and(|lead| removed.iter().any(|(uri, _)| uri == lead));
        if !lead_removed {
            if let Some(lead) = &self.lead {
                context.move_lead(lead);
            }
        } else if context.is_empty() {
            context.clear();
            if !cancelled {
                if let Some(successor) = successor {
                    context.select(&successor, 0, &[]);
                }
            }
        } else {
            // REQ-A11Y-017: the removed lead hands focus to the next surviving selected
            // row after it (then previous), not to whichever selected row happens to be
            // first in original order. Keep the original-order scan only as a fallback.
            let targets: BTreeSet<String> = removed.iter().map(|(uri, _)| uri.clone()).collect();
            let next_lead = self
                .candidates(&targets)
                .into_iter()
                .find(|(uri, identity)| context.contains(uri, identity))
                .map(|(uri, _)| uri)
                .or_else(|| {
                    self.order
                        .iter()
                        .find(|(uri, identity)| context.contains(uri, identity))
                        .map(|(uri, _)| uri.clone())
                });
            if let Some(uri) = next_lead {
                context.move_lead(&uri);
            }
        }
    }
}

#[cfg(test)]
mod tests {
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
        let deleted = receipt("deleted", 2);
        let order = vec![receipt("previous", 1), deleted.clone(), receipt("next", 3)];
        let owner = TreeSelectionOwner::default();
        let mut context = selection(&owner);
        context.select(&deleted, 0, &order);
        let revision = context.revision();
        drop(context);
        (
            TreeDeleteSelectionIntent {
                owner,
                revision,
                generation: 7,
                lead: Some(deleted.0.clone()),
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
            context.move_lead(&order[0].0);
            intent.lead = Some(order[0].0.clone());
            intent.revision = context.revision();
        }
        intent.apply(&intent.owner, 7, &order[1..2], None, false);
        let context = selection(&intent.owner);
        assert_eq!(context.lead(), Some(order[0].0.as_str()));
    }

    #[test]
    fn removing_another_selected_row_keeps_focus_on_the_surviving_lead() {
        let (mut intent, order) = fixture();
        {
            let mut context = selection(&intent.owner);
            context.select_all(&order[..2]);
            context.move_lead(&order[0].0);
            intent.lead = Some(order[0].0.clone());
            intent.revision = context.revision();
        }
        intent.apply(&intent.owner, 7, &order[1..2], Some(order[2].clone()), false);
        let context = selection(&intent.owner);
        assert_eq!(context.len(), 1, "only the surviving selected row may remain");
        assert!(
            context.contains(&order[0].0, &order[0].1),
            "surviving focused row lost selection after removing another row"
        );
        assert!(
            !context.contains(&order[1].0, &order[1].1),
            "confirmed removed row retained selection"
        );
        assert_eq!(
            context.lead(),
            Some(order[0].0.as_str()),
            "focus left the surviving lead when a different row was removed"
        );
    }

    #[test]
    fn removing_the_lead_with_other_selected_rows_focuses_a_surviving_row() {
        let (mut intent, order) = fixture();
        {
            let mut context = selection(&intent.owner);
            context.select(&order[0], 1, &order);
            context.move_lead(&order[1].0);
            intent.lead = Some(order[1].0.clone());
            intent.revision = context.revision();
        }
        intent.apply(&intent.owner, 7, &order[1..2], None, false);
        let context = selection(&intent.owner);
        assert_eq!(context.len(), 1, "only the surviving selected row may remain");
        assert!(
            context.contains(&order[0].0, &order[0].1),
            "surviving selected row lost after removing the focused lead"
        );
        assert!(
            !context.contains(&order[1].0, &order[1].1),
            "confirmed removed lead retained selection"
        );
        assert_eq!(
            context.lead(),
            Some(order[0].0.as_str()),
            "focus did not move to a surviving selected row after the lead was removed"
        );
    }

    #[test]
    fn removing_the_lead_prefers_next_surviving_selected_row_over_earlier_selected_rows() {
        let (mut intent, order) = fixture();
        {
            let mut context = selection(&intent.owner);
            context.select_all(&order);
            context.move_lead(&order[1].0);
            intent.lead = Some(order[1].0.clone());
            intent.revision = context.revision();
        }
        let targets = BTreeSet::from([order[1].0.clone()]);
        assert_eq!(
            intent.candidates(&targets),
            vec![order[2].clone(), order[0].clone()],
            "delete candidates must be next survivors before previous survivors"
        );
        intent.apply(&intent.owner, 7, &order[1..2], None, false);
        let context = selection(&intent.owner);
        assert_eq!(context.len(), 2, "both selected survivors must remain selected");
        assert!(
            context.contains(&order[0].0, &order[0].1),
            "earlier selected survivor lost selection after the lead was removed"
        );
        assert!(
            context.contains(&order[2].0, &order[2].1),
            "later selected survivor lost selection after the lead was removed"
        );
        assert!(
            !context.contains(&order[1].0, &order[1].1),
            "confirmed removed lead retained selection"
        );
        assert_eq!(
            context.lead(),
            Some(order[2].0.as_str()),
            "focus must move to the next surviving selected row after the removed lead, \
         not to the first absolute selected row ({})",
            order[0].0
        );
    }

    #[test]
    fn stale_next_identity_is_skipped_and_previous_survivor_becomes_focus() {
        let (intent, order) = fixture();
        let candidates = intent.candidates(&BTreeSet::from([order[1].0.clone()]));
        let replacement = receipt("next", 99);
        let successor = candidates.into_iter().find_map(|candidate| {
            let observed = if candidate.0 == replacement.0 { replacement.1 } else { candidate.1 };
            validated_tree_successor(candidate, Some(observed))
        });
        assert_eq!(
            successor,
            Some(order[0].clone()),
            "a stale next-row identity must be skipped and the previous survivor used"
        );
        intent.apply(&intent.owner, 7, &order[1..2], successor, false);
        let context = selection(&intent.owner);
        assert!(
            context.contains(&order[0].0, &order[0].1),
            "validated previous survivor was not focused after the lead was removed"
        );
        assert!(
            !context.contains(&order[2].0, &order[2].1),
            "stale next row must never receive focus or selection"
        );
        assert_eq!(
            context.lead(),
            Some(order[0].0.as_str()),
            "focus did not move to the previous surviving row"
        );
    }
}
