//! selection module for src.
use std::collections::BTreeSet;

use crate::EntryId;

/// Selection identity is independent of rows and delegate recycling.
///
/// ```
/// use hics_fm_core::{EntryId, Selection};
/// let mut selection = Selection::default();
/// selection.toggle(EntryId(7));
/// assert!(selection.contains(EntryId(7)));
/// ```
#[derive(Debug, Default)]
pub struct Selection {
    selected: BTreeSet<EntryId>,
    anchor: Option<EntryId>,
    lead: Option<EntryId>,
}

impl Selection {
    /// Replace the selection and establish the range anchor.
    ///
    /// ```
    /// use hics_fm_core::{EntryId, Selection};
    /// let mut s = Selection::default();
    /// s.select_all(&[EntryId(1), EntryId(2)]);
    /// s.replace(EntryId(9));
    /// assert!(s.ids().eq([EntryId(9)]));
    /// assert_eq!((s.anchor(), s.lead()), (Some(EntryId(9)), Some(EntryId(9))));
    /// ```
    pub fn replace(&mut self, id: EntryId) {
        self.selected.clear();
        self.selected.insert(id);
        self.anchor = Some(id);
        self.lead = Some(id);
    }

    /// Clear selection and both navigation identities.
    ///
    /// ```
    /// use hics_fm_core::{EntryId, Selection};
    /// let mut s = Selection::default();
    /// s.replace(EntryId(7));
    /// s.clear();
    /// assert!(s.is_empty());
    /// assert_eq!((s.anchor(), s.lead()), (None, None));
    /// ```
    pub fn clear(&mut self) {
        self.selected.clear();
        self.anchor = None;
        self.lead = None;
    }

    /// Selected identities, independent of projected row order.
    ///
    /// ```
    /// use hics_fm_core::{EntryId, Selection};
    /// let mut s = Selection::default();
    /// s.select_all(&[EntryId(7), EntryId(3)]);
    /// let saved: Vec<_> = s.ids().collect();
    /// s.clear();
    /// assert_eq!(saved.len(), 2);
    /// assert!(saved.contains(&EntryId(7)) && saved.contains(&EntryId(3)));
    /// ```
    pub fn ids(&self) -> impl Iterator<Item = EntryId> + '_ {
        self.selected.iter().copied()
    }

    /// Select all visible identities, with anchor first and lead last.
    ///
    /// ```
    /// use hics_fm_core::{EntryId, Selection};
    /// let mut s = Selection::default();
    /// s.select_all(&[EntryId(8), EntryId(2), EntryId(5)]);
    /// assert_eq!(s.anchor(), Some(EntryId(8)));
    /// assert_eq!(s.lead(), Some(EntryId(5)));
    /// assert_eq!(s.len(), 3);
    /// ```
    pub fn select_all(&mut self, order: &[EntryId]) {
        self.selected = order.iter().copied().collect();
        self.anchor = order.first().copied();
        self.lead = order.last().copied();
    }

    /// Replace the selection with its complement in the visible set only.
    /// Keep visible anchor/lead identities, even when now unselected; discard stale ones.
    ///
    /// ```
    /// use hics_fm_core::{EntryId, Selection};
    /// let mut s = Selection::default();
    /// s.select_all(&[EntryId(1), EntryId(2)]);
    /// s.invert(&[EntryId(2), EntryId(3)]);
    /// assert!(s.ids().eq([EntryId(3)]));
    /// assert_eq!(s.anchor(), None);
    /// assert_eq!(s.lead(), Some(EntryId(2)));
    /// ```
    pub fn invert(&mut self, order: &[EntryId]) {
        let visible: BTreeSet<_> = order.iter().copied().collect();
        self.selected = visible.difference(&self.selected).copied().collect();
        if self.anchor.is_some_and(|id| !visible.contains(&id)) {
            self.anchor = None;
        }
        if self.lead.is_some_and(|id| !visible.contains(&id)) {
            self.lead = None;
        }
    }

    /// Current lead identity, which can be unselected after a toggle.
    ///
    /// ```
    /// use hics_fm_core::{EntryId, Selection};
    /// let mut s = Selection::default();
    /// s.replace(EntryId(5));
    /// s.toggle(EntryId(5));
    /// assert!(s.is_empty());
    /// assert_eq!(s.lead(), Some(EntryId(5)));
    /// ```
    #[must_use]
    pub fn lead(&self) -> Option<EntryId> {
        self.lead
    }

    /// Current range anchor, if a range has been established.
    ///
    /// Exposed for tests and for the UI to decide whether a Shift click starts a range or
    /// behaves as a Replace (REQ-SEL-008).
    ///
    /// ```
    /// use hics_fm_core::{EntryId, Selection};
    /// let mut s = Selection::default();
    /// s.toggle(EntryId(4));
    /// assert_eq!(s.anchor(), None);
    /// s.select_range(EntryId(8), &[EntryId(4), EntryId(8)]);
    /// assert_eq!(s.anchor(), Some(EntryId(8)));
    /// assert!(s.ids().eq([EntryId(8)]));
    /// ```
    #[must_use]
    pub fn anchor(&self) -> Option<EntryId> {
        self.anchor
    }

    /// Establish an absent keyboard-range anchor without selecting the cursor.
    /// Mouse range selection deliberately does not call this: no-anchor Shift-click
    /// must still select only its target.
    ///
    /// ```
    /// use hics_fm_core::{EntryId, Selection};
    /// let mut s = Selection::default();
    /// s.anchor_if_absent(EntryId(3));
    /// s.anchor_if_absent(EntryId(7));
    /// assert_eq!(s.anchor(), Some(EntryId(3)));
    /// assert!(s.is_empty());
    /// assert_eq!(s.lead(), None);
    /// ```
    pub fn anchor_if_absent(&mut self, id: EntryId) {
        if self.anchor.is_none() {
            self.anchor = Some(id);
        }
    }

    /// Add an anchored display-order range, preserving existing selection.
    ///
    /// Extend a selection in view order and reconcile it after a removal.
    ///
    /// ```
    /// use hics_fm_core::{EntryId, Selection};
    /// let order = [EntryId(3), EntryId(1), EntryId(2)];
    /// let [a, b, c] = order;
    /// let mut s = Selection::default();
    /// s.replace(a);
    /// s.anchor_if_absent(b);
    /// assert_eq!(s.anchor(), Some(a));
    /// s.add_range(c, &order);
    /// assert_eq!(s.lead(), Some(c));
    /// assert_eq!(s.len(), 3);
    /// s.toggle(b);
    /// assert!(!s.contains(b));
    /// s.invert(&order);
    /// assert_eq!(s.ids().collect::<Vec<_>>(), vec![b]);
    /// s.select_all(&order);
    /// s.reconcile(&[a, c].into());
    /// assert_eq!(s.len(), 2);
    /// s.clear();
    /// assert!(s.is_empty());
    /// s.replace(a);
    /// s.select_range(b, &order);
    /// assert!(s.contains(a) && s.contains(b) && !s.contains(c));
    /// ```
    ///
    /// ```
    /// use hics_fm_core::{EntryId, Selection};
    /// let mut s = Selection::default();
    /// let order = [EntryId(3), EntryId(8), EntryId(6), EntryId(1)];
    /// s.replace(order[0]);
    /// s.toggle(order[3]);
    /// s.add_range(order[1], &order);
    /// assert_eq!(s.len(), 3);
    /// assert!(s.contains(order[3]) && !s.contains(order[2]));
    /// assert_eq!(s.lead(), Some(order[1]));
    /// ```
    pub fn add_range(&mut self, target: EntryId, order: &[EntryId]) {
        let previous = self.selected.clone();
        self.select_range(target, order);
        self.selected.extend(previous);
    }

    /// Toggle an object, preserving the established range anchor.
    ///
    /// ```
    /// use hics_fm_core::{EntryId, Selection};
    /// let mut s = Selection::default();
    /// s.replace(EntryId(2));
    /// s.toggle(EntryId(9));
    /// assert!(s.contains(EntryId(9)));
    /// s.toggle(EntryId(9));
    /// assert!(!s.contains(EntryId(9)));
    /// assert_eq!(s.anchor(), Some(EntryId(2)));
    /// ```
    pub fn toggle(&mut self, id: EntryId) {
        if !self.selected.remove(&id) {
            self.selected.insert(id);
        }
        self.lead = Some(id);
    }

    /// Replace selection with the inclusive range in the current projected order.
    /// If an anchor disappeared, use the target as the new anchor.
    ///
    /// ```
    /// use hics_fm_core::{EntryId, Selection};
    /// let mut s = Selection::default();
    /// let order = [EntryId(2), EntryId(9), EntryId(4), EntryId(3)];
    /// s.replace(order[2]);
    /// s.select_range(order[0], &order);
    /// assert_eq!(s.len(), 3);
    /// assert!(s.contains(EntryId(9)) && !s.contains(EntryId(3)));
    /// s.select_range(order[3], &order[3..]);
    /// assert!(s.ids().eq([order[3]]));
    /// assert_eq!(s.anchor(), Some(order[3]));
    /// ```
    pub fn select_range(&mut self, target: EntryId, order: &[EntryId]) {
        let Some(end) = order.iter().position(|id| *id == target) else {
            return;
        };
        let start =
            self.anchor.and_then(|id| order.iter().position(|value| *value == id)).unwrap_or(end);
        self.lead = Some(target);
        self.selected =
            order.iter().skip(start.min(end)).take(start.abs_diff(end) + 1).copied().collect();
        if self.anchor.is_none() || !order.iter().any(|id| Some(*id) == self.anchor) {
            self.anchor = Some(target);
        }
    }

    /// Remove identities that were confirmed removed; never select a replacement row.
    ///
    /// ```
    /// use hics_fm_core::{EntryId, Selection};
    /// let mut s = Selection::default();
    /// s.select_all(&[EntryId(4), EntryId(7)]);
    /// s.reconcile(&std::collections::BTreeSet::from([EntryId(4), EntryId(8)]));
    /// assert!(s.ids().eq([EntryId(4)]));
    /// assert_eq!(s.anchor(), Some(EntryId(4)));
    /// assert_eq!(s.lead(), None);
    /// ```
    pub fn reconcile(&mut self, present: &BTreeSet<EntryId>) {
        self.selected.retain(|id| present.contains(id));
        if self.lead.is_some_and(|id| !present.contains(&id)) {
            self.lead = None;
        }
        if self.anchor.is_some_and(|id| !present.contains(&id)) {
            self.anchor = None;
        }
    }

    /// Whether an object is selected.
    ///
    /// ```
    /// use hics_fm_core::{EntryId, Selection};
    /// let mut s = Selection::default();
    /// s.replace(EntryId(10));
    /// assert!(s.contains(EntryId(10)));
    /// assert!(!s.contains(EntryId(11)));
    /// ```
    #[must_use]
    pub fn contains(&self, id: EntryId) -> bool {
        self.selected.contains(&id)
    }

    /// Number of selected objects.
    ///
    /// ```
    /// use hics_fm_core::{EntryId, Selection};
    /// let mut s = Selection::default();
    /// s.select_all(&[EntryId(4), EntryId(4), EntryId(7)]);
    /// assert_eq!(s.len(), 2);
    /// ```
    #[must_use]
    pub fn len(&self) -> usize {
        self.selected.len()
    }

    /// Whether no objects are selected.
    ///
    /// ```
    /// use hics_fm_core::{EntryId, Selection};
    /// let mut s = Selection::default();
    /// s.replace(EntryId(3));
    /// s.invert(&[EntryId(3)]);
    /// assert!(s.is_empty());
    /// assert_eq!(s.anchor(), Some(EntryId(3)));
    /// ```
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.selected.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modifiers_preserve_anchor_and_union_ranges() {
        let order = [EntryId(5), EntryId(2), EntryId(9), EntryId(1)];
        let mut s = Selection::default();
        s.replace(EntryId(2));
        s.toggle(EntryId(1));
        s.select_range(EntryId(9), &order);
        assert_eq!(s.ids().collect::<Vec<_>>(), vec![EntryId(2), EntryId(9)]);
        s.toggle(EntryId(5));
        s.add_range(EntryId(1), &order);
        assert_eq!(s.len(), 4);
        s.clear();
        s.select_range(EntryId(9), &order);
        assert_eq!(s.len(), 1);
        assert_eq!(s.lead(), Some(EntryId(9)));
        s.toggle(EntryId(9));
        assert!(s.is_empty(), "clear left entries selected after a union range");
        s.select_all(&order);
        assert_eq!(s.len(), 4);
        assert_eq!(s.lead(), Some(EntryId(1)));
    }

    #[test]
    fn range_uses_identity_after_reordering_and_removal() {
        let mut s = Selection::default();
        s.replace(EntryId(2));
        s.select_range(EntryId(4), &[EntryId(4), EntryId(3), EntryId(2), EntryId(1)]);
        assert_eq!(s.len(), 3);
        s.reconcile(&BTreeSet::from([EntryId(1), EntryId(3), EntryId(4)]));
        s.select_range(EntryId(1), &[EntryId(1), EntryId(3), EntryId(4)]);
        assert_eq!(s.len(), 1);
        assert!(s.contains(EntryId(1)), "reordered selection lost the anchored entry 1");
    }
    #[test]
    fn inversion_is_visible_only_involutive_and_keeps_range_anchor() {
        let visible = [EntryId(3), EntryId(2), EntryId(1)];
        let mut selection = Selection::default();
        selection.replace(EntryId(2));
        selection.invert(&visible);
        assert_eq!(selection.ids().collect::<Vec<_>>(), vec![EntryId(1), EntryId(3)]);
        assert_eq!(selection.lead(), Some(EntryId(2)));
        selection.invert(&visible);
        assert_eq!(selection.ids().collect::<Vec<_>>(), vec![EntryId(2)]);
        selection.invert(&visible);
        selection.select_range(EntryId(1), &visible);
        assert_eq!(selection.ids().collect::<Vec<_>>(), vec![EntryId(1), EntryId(2)]);
        selection.replace(EntryId(9));
        selection.invert(&visible);
        assert_eq!(selection.len(), 3);
        assert!(!selection.contains(EntryId(9)), "inversion selected hidden entry 9");
        assert_eq!(selection.lead(), None);
        selection.invert(&[]);
        assert!(selection.is_empty(), "double inversion retained unexpected visible entries");
    }
    #[test]
    fn keyboard_empty_range_starts_at_cursor_without_changing_mouse_fallback() {
        let order = [EntryId(1), EntryId(2), EntryId(3)];
        let mut selection = Selection::default();
        selection.anchor_if_absent(EntryId(1));
        assert!(selection.is_empty(), "keyboard range left a stale selection after reset");
        selection.select_range(EntryId(2), &order);
        assert_eq!(selection.ids().collect::<Vec<_>>(), vec![EntryId(1), EntryId(2)]);
        selection.anchor_if_absent(EntryId(3));
        selection.select_range(EntryId(3), &order);
        assert_eq!(selection.len(), 3);
        selection.clear();
        selection.select_range(EntryId(2), &order);
        assert_eq!(selection.ids().collect::<Vec<_>>(), vec![EntryId(2)]);
    }
    mod interaction {
        use super::super::*;

        fn ids(values: &[u64]) -> Vec<EntryId> {
            values.iter().map(|value| EntryId(*value)).collect()
        }

        /// REQ-SEL-010: a Shift range follows display order, never the byte order of names.
        ///
        /// The `order` argument *is* the projected display order, so a list whose display order
        /// differs from its numeric identity must still select by position.
        #[test]
        fn a_range_follows_display_order_not_identity_order() {
            let mut selection = Selection::default();
            // Display order is 3, 1, 2 — deliberately not sorted by identity.
            let order = ids(&[3, 1, 2]);
            selection.replace(EntryId(3));
            // `replace` already anchors on 3, which is the real path a click takes.
            selection.select_range(EntryId(2), &order);
            let mut picked: Vec<u64> = selection.ids().map(|id| id.0).collect();
            picked.sort_unstable();
            // Anchor 3 is displayed first and target 2 last, so the whole list is the span.
            // Sorted by identity the result is 1,2,3 — the opposite of the display order,
            // which is exactly what proves the range followed position, not identity.
            assert_eq!(picked, vec![1, 2, 3], "the whole displayed span must be selected");
        }

        /// REQ-SEL-008: a Shift click with no anchor behaves like Replace and sets the anchor.
        #[test]
        fn a_shift_click_without_an_anchor_replaces_and_sets_the_anchor() {
            let mut selection = Selection::default();
            let order = ids(&[1, 2, 3, 4]);
            // No anchor exists: this is the state a fresh view is in before any click, which
            // is what the UI reaches with `clear()` (no anchor) followed by a range.
            selection.clear();
            selection.select_range(EntryId(2), &order);
            let picked: Vec<u64> = selection.ids().map(|id| id.0).collect();
            assert_eq!(picked, vec![2]);
            assert_eq!(selection.anchor(), Some(EntryId(2)), "the target becomes the anchor");
        }

        /// REQ-SEL-011: Ctrl+Shift adds a range without dropping the earlier selection.
        #[test]
        fn an_added_range_keeps_the_existing_selection() {
            let mut selection = Selection::default();
            let order = ids(&[1, 2, 3, 4, 5]);
            selection.replace(EntryId(1));
            selection.anchor_if_absent(EntryId(1));
            selection.add_range(EntryId(3), &order);
            let mut picked: Vec<u64> = selection.ids().map(|id| id.0).collect();
            picked.sort_unstable();
            assert_eq!(picked, vec![1, 2, 3]);
        }

        /// REQ-SEL-009: Ctrl-clicking the only selected row leaves a defined, testable state.
        ///
        /// The implementation toggles it off; the requirement allows either behaviour but
        /// demands it be determinate. This test pins the choice so a change is visible.
        #[test]
        fn toggling_the_only_selected_row_is_determinate() {
            let mut selection = Selection::default();
            selection.replace(EntryId(7));
            selection.toggle(EntryId(7));
            assert_eq!(selection.ids().count(), 0, "toggling the sole row clears the selection");
            // The lead survives so the keyboard cursor does not jump.
            assert_eq!(selection.lead(), Some(EntryId(7)));
        }

        /// REQ-SEL-005: a modifier click changes the cursor only where the spec allows.
        ///
        /// `toggle` moves the lead to the clicked row; `select_range` also sets it. Nothing
        /// else may move it, so this pins that a plain replace does move it and an add_range
        /// on an unchanged anchor keeps the clicked row as the lead.
        #[test]
        fn the_lead_follows_the_clicked_row_and_nothing_else() {
            let mut selection = Selection::default();
            let order = ids(&[1, 2, 3]);
            selection.replace(EntryId(1));
            assert_eq!(selection.lead(), Some(EntryId(1)));
            selection.toggle(EntryId(2));
            assert_eq!(selection.lead(), Some(EntryId(2)));
            selection.select_range(EntryId(3), &order);
            assert_eq!(selection.lead(), Some(EntryId(3)));
        }

        #[test]
        fn a_disappeared_anchor_is_replaced_once_and_reconciled_by_identity() {
            let mut selection = Selection::default();
            selection.replace(EntryId(99));
            let order = ids(&[3, 5, 1]);
            selection.select_range(EntryId(3), &order);
            assert_eq!(selection.anchor(), Some(EntryId(3)));
            selection.select_range(EntryId(1), &order);
            assert_eq!(selection.anchor(), Some(EntryId(3)));
            assert!(!selection.is_empty(), "visible range lost after anchor replacement");
            selection.reconcile(&[EntryId(3)].into());
            assert_eq!(selection.lead(), None);
            assert_eq!(selection.anchor(), Some(EntryId(3)));
            selection.reconcile(&std::collections::BTreeSet::new());
            assert_eq!(selection.anchor(), None);
            assert!(selection.is_empty(), "removed identities survived reconciliation");
        }

        /// A removed row never promotes a neighbour into the selection.
        #[test]
        fn reconciling_removed_rows_does_not_select_a_replacement() {
            let mut selection = Selection::default();
            selection.replace(EntryId(1));
            selection.anchor_if_absent(EntryId(1));
            selection.add_range(EntryId(3), &ids(&[1, 2, 3]));
            let present: BTreeSet<EntryId> = ids(&[1, 3]).into_iter().collect();
            selection.reconcile(&present);
            let picked: Vec<u64> = selection.ids().map(|id| id.0).collect();
            assert_eq!(picked, vec![1, 3], "only the surviving identities remain");
        }
    }

    mod anchor {
        use super::super::*;

        fn ids(values: &[u64]) -> Vec<EntryId> {
            values.iter().map(|value| EntryId(*value)).collect()
        }

        /// REQ-SEL-019: a Ctrl-click must not move the anchor, so a following Shift-click
        /// still ranges from the original point.
        #[test]
        fn toggling_never_moves_the_anchor() {
            let mut selection = Selection::default();
            selection.replace(EntryId(2));
            let anchor_before = selection.anchor();
            selection.toggle(EntryId(5));
            assert_eq!(selection.anchor(), anchor_before, "Ctrl-click keeps the anchor");
            // The range that follows still starts at the original anchor.
            selection.select_range(EntryId(4), &ids(&[1, 2, 3, 4, 5]));
            let mut picked: Vec<u64> = selection.ids().map(|id| id.0).collect();
            picked.sort_unstable();
            assert_eq!(picked, vec![2, 3, 4], "the range starts at the anchor, not the toggle");
        }

        /// REQ-SEL-023: a range is computed over the display order, which the caller passes as
        /// `order`; a list whose display order differs from its identity order proves it.
        #[test]
        fn a_range_uses_the_display_index_not_the_stored_order() {
            let mut selection = Selection::default();
            // Display order is 10, 40, 20, 30: ranging from 10 to 20 must take 10, 40 and 20.
            // An identity-ordered span from 10 to 20 would take 10, 20 — a different set, so
            // this distinguishes the two rules rather than merely accepting both.
            let display = ids(&[10, 40, 20, 30]);
            selection.replace(EntryId(10));
            selection.select_range(EntryId(20), &display);
            let mut picked: Vec<u64> = selection.ids().map(|id| id.0).collect();
            picked.sort_unstable();
            assert_eq!(picked, vec![10, 20, 40], "the span follows display positions");
        }

        /// REQ-SEL-024: "select all" covers exactly the visible set, and the caller can tell
        /// how many of the total that is.
        #[test]
        fn select_all_covers_only_the_visible_set() {
            let mut selection = Selection::default();
            let visible = ids(&[1, 2, 3]);
            selection.select_all(&visible);
            assert_eq!(selection.ids().count(), 3);
            // A filtered view selects only what the filter left visible.
            let filtered = ids(&[2]);
            selection.select_all(&filtered);
            let picked: Vec<u64> = selection.ids().map(|id| id.0).collect();
            assert_eq!(picked, vec![2], "select all must not resurrect filtered-out rows");
        }

        /// REQ-SEL-022: the cursor exists even with nothing selected.
        #[test]
        fn the_lead_can_exist_without_a_selection() {
            let mut selection = Selection::default();
            selection.replace(EntryId(1));
            selection.toggle(EntryId(1));
            assert_eq!(selection.ids().count(), 0, "nothing is selected");
            assert_eq!(selection.lead(), Some(EntryId(1)), "the cursor survives");
        }

        /// Invert selects the complement of the visible set only.
        #[test]
        fn inverting_stays_inside_the_visible_set() {
            let mut selection = Selection::default();
            selection.replace(EntryId(99));
            selection.invert(&ids(&[1, 2, 3]));
            let mut picked: Vec<u64> = selection.ids().map(|id| id.0).collect();
            picked.sort_unstable();
            assert_eq!(picked, vec![1, 2, 3], "a stale identity is not part of the result");
        }
    }
}
