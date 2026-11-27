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
    pub fn replace(&mut self, id: EntryId) {
        self.selected.clear();
        self.selected.insert(id);
        self.anchor = Some(id);
        self.lead = Some(id);
    }

    /// Clear selection and both navigation identities.
    pub fn clear(&mut self) {
        self.selected.clear();
        self.anchor = None;
        self.lead = None;
    }

    /// Selected identities, independent of projected row order.
    pub fn ids(&self) -> impl Iterator<Item = EntryId> + '_ {
        self.selected.iter().copied()
    }

    /// Select all visible identities, with anchor first and lead last.
    pub fn select_all(&mut self, order: &[EntryId]) {
        self.selected = order.iter().copied().collect();
        self.anchor = order.first().copied();
        self.lead = order.last().copied();
    }

    /// Replace the selection with its complement in the visible set only.
    /// Keep visible anchor/lead identities, even when now unselected; discard stale ones.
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
    #[must_use]
    pub fn lead(&self) -> Option<EntryId> {
        self.lead
    }

    /// Establish an absent keyboard-range anchor without selecting the cursor.
    /// Mouse range selection deliberately does not call this: no-anchor Shift-click
    /// must still select only its target.
    pub fn anchor_if_absent(&mut self, id: EntryId) {
        if self.anchor.is_none() {
            self.anchor = Some(id);
        }
    }

    /// Add an anchored display-order range, preserving existing selection.
    pub fn add_range(&mut self, target: EntryId, order: &[EntryId]) {
        let previous = self.selected.clone();
        self.select_range(target, order);
        self.selected.extend(previous);
    }

    /// Toggle an object, preserving the established range anchor.
    pub fn toggle(&mut self, id: EntryId) {
        if !self.selected.remove(&id) {
            self.selected.insert(id);
        }
        self.lead = Some(id);
    }

    /// Replace selection with the inclusive range in the current projected order.
    /// If an anchor disappeared, use the target as the new anchor.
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
    #[must_use]
    pub fn contains(&self, id: EntryId) -> bool {
        self.selected.contains(&id)
    }

    /// Number of selected objects.
    #[must_use]
    pub fn len(&self) -> usize {
        self.selected.len()
    }

    /// Whether no objects are selected.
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
        assert!(s.is_empty());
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
        assert!(s.contains(EntryId(1)));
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
        assert!(!selection.contains(EntryId(9)));
        assert_eq!(selection.lead(), None);
        selection.invert(&[]);
        assert!(selection.is_empty());
    }
    #[test]
    fn keyboard_empty_range_starts_at_cursor_without_changing_mouse_fallback() {
        let order = [EntryId(1), EntryId(2), EntryId(3)];
        let mut selection = Selection::default();
        selection.anchor_if_absent(EntryId(1));
        assert!(selection.is_empty());
        selection.select_range(EntryId(2), &order);
        assert_eq!(selection.ids().collect::<Vec<_>>(), vec![EntryId(1), EntryId(2)]);
        selection.anchor_if_absent(EntryId(3));
        selection.select_range(EntryId(3), &order);
        assert_eq!(selection.len(), 3);
        selection.clear();
        selection.select_range(EntryId(2), &order);
        assert_eq!(selection.ids().collect::<Vec<_>>(), vec![EntryId(2)]);
    }
}
