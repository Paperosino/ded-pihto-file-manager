//! Pane-owned selection. Projection IDs never escape their listing generation.
use std::collections::{BTreeMap, VecDeque};

#[derive(Clone, Debug, PartialEq, Eq)]
struct Scope<I> {
    items: BTreeMap<String, I>,
    admitted: BTreeMap<String, u64>,
    anchor: Option<String>,
    lead: Option<String>,
    anchor_admitted: u64,
    lead_admitted: u64,
}
/// A parent listing's removal authority. Newer selections and scopes are protected.
#[derive(Clone, Debug)]
pub struct SelectionObservation {
    parent: String,
    serial: u64,
    epoch: u64,
    revision: u64,
}
/// Frozen selection authority admitted when a rename editor opens.
#[derive(Clone, Debug)]
pub struct SelectionRename<I> {
    current: Scope<I>,
    preview: Option<Scope<I>>,
    epoch: u64,
    revision: u64,
}
/// `I` is a frozen backend identity receipt, not a row ID.
///
/// Cancel a preview, migrate a selected identity, then remove a stale receipt.
///
/// ```
/// use hics_fm_core::{SelectionContext, SelectionObservation, SelectionRename, Uri};
/// let mut s = SelectionContext::<u64>::default();
/// s.navigate("file:///docs");
/// let rows = [("file:///docs/a".to_owned(), 1), ("file:///docs/b".to_owned(), 2)];
/// let rev = s.revision();
/// s.select(&rows[0], 0, &rows);
/// s.anchor_if_absent(&rows[0].0);
/// assert!(s.revision() > rev);
/// assert!(s.begin_preview(false));
/// s.apply_matches(&rows[1..], Some(false));
/// assert!(s.preview_active());
/// s.finish_preview(false);
/// assert!(s.contains(&rows[0].0, &1));
/// s.invert(&rows);
/// assert_eq!(s.receipt(&rows[1].0), Some(&2));
/// s.select_all(&rows);
/// s.move_lead(&rows[0].0);
/// assert_eq!(s.lead(), Some(rows[0].0.as_str()));
/// assert_eq!(s.len(), 2);
/// s.clear();
/// assert!(s.is_empty());
/// s.select(&rows[0], 0, &rows);
/// let token: SelectionRename<u64> = s.begin_rename();
/// let from = Uri::parse(&rows[0].0).unwrap();
/// let to = Uri::parse("file:///docs/c").unwrap();
/// s.finish_rename(&token, &from, &to, false);
/// assert!(s.contains(to.as_str(), &1));
/// s.rename_receipt(to.as_str(), from.as_str(), &1);
/// assert!(s.contains(from.as_str(), &1));
/// let scan: SelectionObservation = s.begin_observation("file:///docs");
/// assert!(s.needs_observation_entries());
/// s.finish_observation(&scan, &[], true);
/// assert!(s.is_empty());
/// ```
#[derive(Clone, Debug)]
pub struct SelectionContext<I> {
    current: Scope<I>,
    scope: Option<String>,
    recent: VecDeque<(String, Scope<I>)>,
    revision: u64,
    epoch: u64,
    serial: u64,
    observations: BTreeMap<String, u64>,
    preview: Option<(u64, Scope<I>, bool)>,
}
impl<I> Default for Scope<I> {
    fn default() -> Self {
        Self {
            items: BTreeMap::new(),
            admitted: BTreeMap::new(),
            anchor: None,
            lead: None,
            anchor_admitted: 0,
            lead_admitted: 0,
        }
    }
}
impl<I> Default for SelectionContext<I> {
    fn default() -> Self {
        Self {
            current: Scope::default(),
            scope: None,
            recent: VecDeque::new(),
            revision: 0,
            epoch: 0,
            serial: 0,
            observations: BTreeMap::new(),
            preview: None,
        }
    }
}
impl<I: Clone + Eq> SelectionContext<I> {
    fn changed(&mut self, before: Scope<I>) {
        // Restoring a preview may copy an older cursor stamp. Identical cursor values
        // are a no-op and must keep their latest admission authority.
        if before.anchor == self.current.anchor {
            self.current.anchor_admitted = before.anchor_admitted;
        }
        if before.lead == self.current.lead {
            self.current.lead_admitted = before.lead_admitted;
        }
        if before != self.current {
            self.revision = self.revision.saturating_add(1);
            if before.anchor != self.current.anchor {
                self.current.anchor_admitted = self.revision;
            }
            if before.lead != self.current.lead {
                self.current.lead_admitted = self.revision;
            }
            self.current.admitted.retain(|uri, _| self.current.items.contains_key(uri));
            for (uri, receipt) in &self.current.items {
                if before.items.get(uri) != Some(receipt) {
                    // PERF: selection/range_100k. Receipts outlive the projection.
                    self.current.admitted.insert(uri.clone(), self.revision);
                }
            }
        }
    }
    /// Monotonic owner revision for retained receipts, cursor changes and navigation.
    /// Projection-only changes do not advance it; observers must also watch their rows.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// Retained receipt count, including hidden and collapsed objects.
    /// This is not an operation target count; intersect with the current projection first.
    pub fn len(&self) -> usize {
        self.current.items.len()
    }
    /// Whether no receipt is retained, irrespective of the visible projection.
    pub fn is_empty(&self) -> bool {
        self.current.items.is_empty()
    }
    /// Global cursor URI, which may remain unselected after a toggle or be off projection.
    pub fn lead(&self) -> Option<&str> {
        self.current.lead.as_deref()
    }
    /// Frozen selected identity at this URI; never refresh it from a later observation.
    pub fn receipt(&self, uri: &str) -> Option<&I> {
        self.current.items.get(uri)
    }
    /// Whether both the URI and its frozen receipt match an observed object.
    /// Equal local row IDs or equal identities under another URI do not establish selection.
    pub fn contains(&self, uri: &str, identity: &I) -> bool {
        self.receipt(uri) == Some(identity)
    }
    /// Enter an actual user navigation scope, restoring its recent frozen selection or empty.
    /// Up to sixteen departed scopes retain receipts, anchor and lead; scroll is a UI concern.
    /// A different scope invalidates observations and previews. Representation changes must
    /// not call this method, and revisiting the already active scope is a no-op.
    pub fn navigate(&mut self, uri: &str) {
        if self.scope.as_deref() == Some(uri) {
            return;
        }
        self.epoch = self.epoch.saturating_add(1);
        self.observations.clear();
        self.preview = None;
        if let Some(previous) = self.scope.replace(uri.to_owned()) {
            self.recent.retain(|(key, _)| key != &previous);
            self.recent.push_back((previous, std::mem::take(&mut self.current)));
        }
        self.current = self
            .recent
            .iter()
            .position(|(key, _)| key == uri)
            .and_then(|index| self.recent.remove(index))
            .map(|(_, state)| state)
            .unwrap_or_default();
        while self.recent.len() > 16 {
            self.recent.pop_front();
        }
        self.revision = self.revision.saturating_add(1);
    }
    /// Explicitly deselect everything and clear anchor/lead in the current navigation scope.
    /// An active preview can still restore its admitted base when cancelled.
    pub fn clear(&mut self) {
        let before = std::mem::take(&mut self.current);
        self.changed(before);
    }
    /// Replace selection with the supplied visible order, anchoring first and leading last.
    /// During an additive preview, union these hits with its full retained base instead.
    /// Callers supply only observations from their actual published projection.
    // PERF: selection/range_100k. Receipts outlive the projection.
    pub fn select_all(&mut self, order: &[(String, I)]) {
        let before = self.current.clone();
        self.current.items = self
            .preview
            .as_ref()
            .filter(|(epoch, _, additive)| *epoch == self.epoch && *additive)
            .map(|(_, state, _)| state.items.clone())
            .unwrap_or_default();
        self.current.items.extend(order.iter().cloned());
        self.current.anchor = self
            .preview
            .as_ref()
            .filter(|(_, _, additive)| *additive)
            .and_then(|(_, state, _)| state.anchor.clone())
            .or_else(|| order.first().map(|(uri, _)| uri.clone()));
        self.current.lead = order.last().map(|(uri, _)| uri.clone());
        self.changed(before);
    }
    /// Apply a frozen pattern result. None replaces, true adds, false subtracts.
    /// Addition and subtraction leave receipts outside the visible projection alone.
    // PERF: selection/range_100k. Receipts outlive the projection.
    pub fn apply_matches(&mut self, matches: &[(String, I)], additive: Option<bool>) {
        let Some(add) = additive else {
            self.select_all(matches);
            return;
        };
        let before = self.current.clone();
        if add {
            self.current.items.extend(matches.iter().cloned());
            if let Some((uri, _)) = matches.last() {
                self.current.lead = Some(uri.clone());
            }
            if self.current.anchor.is_none() {
                self.current.anchor = matches.first().map(|(uri, _)| uri.clone());
            }
        } else {
            for (uri, id) in matches {
                if self.contains(uri, id) {
                    self.current.items.remove(uri);
                    if self.current.anchor.as_ref() == Some(uri) {
                        self.current.anchor = None;
                    }
                    if self.current.lead.as_ref() == Some(uri) {
                        self.current.lead = None;
                    }
                }
            }
        }
        self.changed(before);
    }
    /// Move the logical cursor for an explicit user navigation intent, retaining all
    /// frozen selected receipts and the range anchor. The caller validates visibility;
    /// representation fallback cursors must not overwrite an off-projection lead.
    pub fn move_lead(&mut self, uri: &str) {
        if self.current.lead.as_deref() == Some(uri) {
            return;
        }
        self.current.lead = Some(uri.to_owned());
        self.revision = self.revision.saturating_add(1);
        self.current.lead_admitted = self.revision;
    }
    /// Establish a keyboard range anchor without selecting its URI or moving the lead.
    pub fn anchor_if_absent(&mut self, uri: &str) {
        let before = self.current.clone();
        if self.current.anchor.is_none() {
            self.current.anchor = Some(uri.to_owned());
        }
        self.changed(before);
    }
    /// Apply a visible target gesture: bit 0 toggles/adds, bit 1 ranges in `order`.
    /// Plain selection replaces; Shift without a visible anchor starts at the target.
    /// Ctrl preserves the anchor, and Ctrl+Shift adds the inclusive range.
    pub fn select(&mut self, target: &(String, I), modifiers: i32, order: &[(String, I)]) {
        let before = self.current.clone();
        if modifiers & 2 != 0 {
            let Some(end) = order.iter().position(|(uri, _)| uri == &target.0) else { return };
            let start = self
                .current
                .anchor
                .as_ref()
                .and_then(|anchor| order.iter().position(|(uri, _)| uri == anchor));
            let anchor = start.unwrap_or(end);
            let Some(range) = order.get(anchor.min(end)..=anchor.max(end)) else { return };
            if modifiers & 1 == 0 {
                self.current.items.clear();
            }
            for (uri, identity) in range {
                // PERF: selection/range_100k. Receipts outlive the projection.
                self.current.items.entry(uri.clone()).or_insert_with(|| identity.clone());
            }
            if start.is_none() {
                self.current.anchor = Some(target.0.clone());
            }
        } else if modifiers & 1 != 0 {
            if self.current.items.remove(&target.0).is_none() {
                self.current.items.insert(target.0.clone(), target.1.clone());
            }
        } else {
            self.current.items.clear();
            self.current.items.insert(target.0.clone(), target.1.clone());
            self.current.anchor = Some(target.0.clone());
        }
        self.current.lead = Some(target.0.clone());
        self.changed(before);
    }
    /// Replace selection with its complement in the supplied visible order.
    /// No off-projection URI is added; an invisible anchor or lead is cleared.
    pub fn invert(&mut self, order: &[(String, I)]) {
        let before = self.current.clone();
        self.current.items =
            order.iter().filter(|(uri, _)| !before.items.contains_key(uri)).cloned().collect();
        if !order.iter().any(|(uri, _)| Some(uri) == self.current.anchor.as_ref()) {
            self.current.anchor = None;
        }
        if !order.iter().any(|(uri, _)| Some(uri) == self.current.lead.as_ref()) {
            self.current.lead = None;
        }
        self.changed(before);
    }
    /// Follow a confirmed unique physical rename without changing its receipt.
    pub fn rename_receipt(&mut self, from: &str, to: &str, identity: &I) {
        fn migrate<I: Clone + Eq>(scope: &mut Scope<I>, from: &str, to: &str, identity: &I) {
            if scope.items.get(from).is_some_and(|receipt| receipt != identity) {
                return;
            }
            if scope.items.get(from) == Some(identity) && !scope.items.contains_key(to) {
                if let Some(receipt) = scope.items.remove(from) {
                    scope.items.insert(to.to_string(), receipt);
                }
                if let Some(revision) = scope.admitted.remove(from) {
                    scope.admitted.insert(to.to_string(), revision);
                }
            }
            if scope.anchor.as_deref() == Some(from) {
                scope.anchor = Some(to.to_string());
            }
            if scope.lead.as_deref() == Some(from) {
                scope.lead = Some(to.to_string());
            }
        }
        let before = self.current.clone();
        migrate(&mut self.current, from, to, identity);
        if let Some((epoch, state, _)) = &mut self.preview
            && *epoch == self.epoch
        {
            migrate(state, from, to, identity);
        }
        self.changed(before);
    }
    /// Capture receipts and their admission stamps, without observing the filesystem.
    pub fn begin_rename(&self) -> SelectionRename<I> {
        SelectionRename {
            current: self.current.clone(),
            preview: self.preview.as_ref().map(|(_, state, _)| state.clone()),
            epoch: self.epoch,
            revision: self.revision,
        }
    }
    /// Follow a confirmed rename for captured identities still retained at their source.
    /// Removing then reselecting the same identity follows that physical object too.
    /// A directory includes byte-component descendants. An older destination receipt is
    /// stale after a successful no-replace rename; a newer destination selection wins.
    /// In that collision the old source receipt is retired, never left at its obsolete URI.
    pub fn finish_rename(
        &mut self,
        admission: &SelectionRename<I>,
        from: &crate::Uri,
        to: &crate::Uri,
        subtree: bool,
    ) {
        if admission.epoch != self.epoch || from == to {
            return;
        }
        let remap = |uri: &str| -> Option<String> {
            let uri = crate::Uri::parse(uri).ok()?;
            let raw = uri.local_bytes();
            let prefix = from.local_bytes();
            if raw != prefix
                && !(subtree && raw.starts_with(prefix) && raw.get(prefix.len()) == Some(&b'/'))
            {
                return None;
            }
            let mut mapped = to.local_bytes().to_vec();
            mapped.extend_from_slice(raw.strip_prefix(prefix)?);
            crate::Uri::from_absolute_bytes(&mapped).ok().map(|uri| uri.to_string())
        };
        let migrate = |scope: &mut Scope<I>, captured: &Scope<I>| {
            for (uri, identity) in &captured.items {
                let Some(destination) = remap(uri) else { continue };
                if scope.items.get(uri) != Some(identity) {
                    continue;
                }
                scope.items.remove(uri);
                let stamp = scope.admitted.remove(uri);
                if scope.admitted.get(&destination).is_some_and(|stamp| *stamp > admission.revision)
                {
                    continue;
                }
                scope.items.insert(destination.clone(), identity.clone());
                if let Some(stamp) = stamp {
                    scope.admitted.insert(destination, stamp);
                }
            }
            if scope.anchor == captured.anchor
                && scope.anchor_admitted == captured.anchor_admitted
                && let Some(mapped) = scope.anchor.as_deref().and_then(remap)
            {
                scope.anchor = Some(mapped);
            }
            if scope.lead == captured.lead
                && scope.lead_admitted == captured.lead_admitted
                && let Some(mapped) = scope.lead.as_deref().and_then(remap)
            {
                scope.lead = Some(mapped);
            }
        };
        let before = self.current.clone();
        migrate(&mut self.current, &admission.current);
        if let Some((epoch, state, _)) = &mut self.preview
            && *epoch == self.epoch
        {
            migrate(state, admission.preview.as_ref().unwrap_or(&admission.current));
        }
        self.changed(before);
    }
    /// Whether this scope currently accepts temporary band selection updates.
    pub fn preview_active(&self) -> bool {
        self.preview.is_some()
    }

    /// Admit one scope-bound rubber-band transaction, returning false if one is active.
    /// Its complete receipt/anchor/lead base stays internal; additive updates retain that base.
    pub fn begin_preview(&mut self, additive: bool) -> bool {
        if self.preview.is_some() {
            return false;
        }
        self.preview = Some((self.epoch, self.current.clone(), additive));
        true
    }
    /// Commit a preview, or restore its reconciled base on cancellation.
    /// A navigation scope change invalidates the transaction, so late cancellation is inert.
    pub fn finish_preview(&mut self, commit: bool) {
        if let Some((epoch, state, _)) = self.preview.take()
            && !commit
            && epoch == self.epoch
        {
            let before = self.current.clone();
            self.current = state;
            self.changed(before);
        }
    }
    /// Issue removal authority at request admission, shared across attached projections.
    /// Only the latest admitted request for this parent and navigation epoch may reconcile.
    pub fn begin_observation(&mut self, parent: &str) -> SelectionObservation {
        self.serial = self.serial.saturating_add(1);
        self.observations.insert(parent.to_string(), self.serial);
        SelectionObservation {
            parent: parent.to_string(),
            serial: self.serial,
            epoch: self.epoch,
            revision: self.revision,
        }
    }
    /// Even an empty selection can retain a cursor, range anchor or preview base.
    /// Callers may omit receipt construction only while holding this same context
    /// through completion of the observation.
    #[must_use]
    pub fn needs_observation_entries(&self) -> bool {
        !self.current.items.is_empty()
            || self.current.anchor.is_some()
            || self.current.lead.is_some()
            || self.preview.is_some()
    }

    /// Reconcile live receipts and the preview base against a complete parent listing.
    /// `complete` must be false for failed, cancelled, truncated or filtered observations.
    /// A receipt chosen after admission is protected; older removed/replaced receipts are
    /// dropped without adopting the observed replacement. Stale scope/parent tokens are inert.
    pub fn finish_observation(
        &mut self,
        observation: &SelectionObservation,
        entries: &[(String, I)],
        complete: bool,
    ) {
        if !complete
            || observation.epoch != self.epoch
            || self.observations.get(&observation.parent) != Some(&observation.serial)
        {
            return;
        }
        self.observations.remove(&observation.parent);
        if !self.needs_observation_entries() {
            return;
        }
        let observed: BTreeMap<_, _> =
            entries.iter().map(|(uri, identity)| (uri.as_str(), identity)).collect();
        // Reconciliation can only remove items and cursors. Surviving
        // receipts keep their original admission revision.
        let count = self.current.items.len();
        let anchor = self.current.anchor.is_some();
        let lead = self.current.lead.is_some();
        Self::reconcile_scope(&mut self.current, observation, &observed);
        if let Some((epoch, preview, _)) = &mut self.preview
            && *epoch == self.epoch
        {
            Self::reconcile_scope(preview, observation, &observed);
        }
        let removed_anchor = anchor && self.current.anchor.is_none();
        let removed_lead = lead && self.current.lead.is_none();
        if count != self.current.items.len() || removed_anchor || removed_lead {
            self.revision = self.revision.saturating_add(1);
            if removed_anchor {
                self.current.anchor_admitted = self.revision;
            }
            if removed_lead {
                self.current.lead_admitted = self.revision;
            }
        }
    }
    fn reconcile_scope(
        scope: &mut Scope<I>,
        observation: &SelectionObservation,
        observed: &BTreeMap<&str, &I>,
    ) {
        let direct = |uri: &str| {
            uri.rsplit_once('/').map(|(prefix, _)| prefix)
                == Some(observation.parent.trim_end_matches('/'))
        };
        scope.items.retain(|uri, identity| {
            !direct(uri)
                || scope.admitted.get(uri).is_some_and(|revision| *revision > observation.revision)
                || observed.get(uri.as_str()).is_some_and(|actual| *actual == &*identity)
        });
        scope.admitted.retain(|uri, _| scope.items.contains_key(uri));
        let missing = |uri: &String| {
            direct(uri) && !observed.contains_key(uri.as_str()) && !scope.items.contains_key(uri)
        };
        if scope.anchor_admitted <= observation.revision
            && scope.anchor.as_ref().is_some_and(missing)
        {
            scope.anchor = None;
        }
        if scope.lead_admitted <= observation.revision && scope.lead.as_ref().is_some_and(missing) {
            scope.lead = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_listing_can_skip_receipts_but_cursors_and_previews_cannot() {
        let mut ctx = SelectionContext::<u64>::default();
        ctx.navigate("file:///a");
        let observation = ctx.begin_observation("file:///a");
        assert!(!ctx.needs_observation_entries(), "idle context requested receipts");
        ctx.finish_observation(&observation, &[], true);
        assert!(ctx.observations.is_empty(), "idle observation leaked");
        assert!(ctx.begin_preview(false), "failed to start preview");
        assert!(ctx.needs_observation_entries(), "preview base must be reconciled");
        ctx.finish_preview(false);
        ctx.anchor_if_absent("file:///a/x");
        assert!(ctx.needs_observation_entries(), "anchor without selection");
        ctx.clear();
        ctx.move_lead("file:///a/x");
        assert!(ctx.needs_observation_entries(), "cursor without selection");
        ctx.select_all(&[item("file:///a/x", 1)]);
        assert!(ctx.needs_observation_entries(), "live selection");
    }

    #[test]
    fn navigation_and_reconciliation_move_receipts_without_cloning() {
        #[derive(Eq, PartialEq)]
        struct Receipt(u64, std::rc::Rc<std::cell::Cell<usize>>);
        impl Clone for Receipt {
            fn clone(&self) -> Self {
                self.1.set(self.1.get() + 1);
                Self(self.0, std::rc::Rc::clone(&self.1))
            }
        }
        let mut ctx = SelectionContext::default();
        ctx.navigate("file:///a");
        let uri = "file:///a/x";
        let count = std::rc::Rc::new(std::cell::Cell::new(0));
        let receipt = |n| Receipt(n, std::rc::Rc::clone(&count));
        ctx.current.items.insert(uri.into(), receipt(1));
        ctx.current.admitted.insert(uri.into(), ctx.revision());
        ctx.navigate("file:///b");
        assert!(ctx.is_empty(), "old selection leaked into new folder");
        ctx.navigate("file:///a");
        let same = ctx.begin_observation("file:///a");
        let rev = ctx.revision();
        ctx.finish_observation(&same, &[(uri.into(), receipt(1))], true);
        assert_eq!(ctx.revision(), rev, "unchanged receipt issued a revision");
        assert!(ctx.contains(uri, &receipt(1)), "selection lost after round trip");
        let replaced = ctx.begin_observation("file:///a");
        ctx.finish_observation(&replaced, &[(uri.into(), receipt(2))], true);
        assert_eq!(ctx.revision(), rev + 1, "replacement must publish one revision");
        assert!(ctx.is_empty(), "replacement adopted an old selection");
        assert_eq!(count.get(), 0, "unexpected receipt clones");
    }

    fn item(uri: &str, inode: u64) -> (String, u64) {
        (uri.into(), inode)
    }
    #[test]
    fn pattern_actions_preserve_unmatched_receipts_and_check_identity() {
        let mut context = SelectionContext::default();
        context.apply_matches(&[("a".into(), 1), ("hidden".into(), 2)], None);
        context.apply_matches(&[("b".into(), 3)], Some(true));
        assert_eq!(context.len(), 3, "add must retain hidden selection");
        context.apply_matches(&[("a".into(), 9), ("b".into(), 3)], Some(false));
        assert!(
            context.contains("a", &1) && context.contains("hidden", &2) && context.len() == 2,
            "subtract must not remove a replacement by name"
        );
        context.apply_matches(&[], None);
        assert!(context.is_empty(), "replace with no matches must clear selection");
    }

    #[test]
    fn mixed_parents_filter_and_replacement_keep_frozen_receipts() {
        let a = item("file:///a/x", 1);
        let b = item("file:///b/x", 1);
        let mut context = SelectionContext::default();
        context.select_all(&[a.clone(), b.clone()]);
        let observation = context.begin_observation("file:///a");
        context.finish_observation(&observation, &[], false);
        assert_eq!(context.len(), 2); // An incomplete/filtered observation has no removal authority.
        let observation = context.begin_observation("file:///a");
        context.finish_observation(&observation, &[item("file:///a/x", 2)], true);
        assert!(!context.contains(&a.0, &2), "replacement identity 2 inherited selection for a");
        assert_eq!(context.receipt(&a.0), None);
        assert!(context.contains(&b.0, &1), "identity 1 lost selection at b");
        let observation = context.begin_observation("file:///b");
        context.finish_observation(&observation, &[b], true);
        assert_eq!(context.len(), 1);
    }
    #[test]
    fn navigation_memory_and_projection_handoff_are_separate() {
        let mut context = SelectionContext::default();
        context.navigate("file:///a");
        context.select_all(&[item("file:///a/x", 5)]);
        let revision = context.revision();
        assert!(context.contains("file:///a/x", &5), "identity 5 not selected at a/x");
        assert_eq!(context.revision(), revision);
        context.navigate("file:///b");
        assert!(context.is_empty(), "stale selection survived reconciliation");
        context.navigate("file:///a");
        assert!(context.contains("file:///a/x", &5), "identity 5 lost at a/x");
        for index in 0..18 {
            context.navigate(&format!("file:///other{index}"));
        }
        context.navigate("file:///a");
        assert!(context.is_empty(), "explicit clear left selected entries");
    }
    #[test]
    fn stale_observations_cannot_prune_other_models_new_selection_or_navigation() {
        let mut context = SelectionContext::default();
        context.navigate("file:///a");
        let old = context.begin_observation("file:///a");
        context.select_all(&[item("file:///a/x", 1)]);
        context.finish_observation(&old, &[], true);
        assert_eq!(context.len(), 1);
        let old = context.begin_observation("file:///a");
        let new = context.begin_observation("file:///a");
        context.finish_observation(&old, &[], true);
        assert_eq!(context.len(), 1);
        context.finish_observation(&new, &[item("file:///a/x", 1)], true);
        let old = context.begin_observation("file:///a");
        context.navigate("file:///b");
        context.select_all(&[item("file:///b/y", 2)]);
        context.finish_observation(&old, &[], true);
        assert!(context.contains("file:///b/y", &2), "identity 2 lost at b/y");
    }
    #[test]
    fn band_rollback_restores_hidden_receipts_and_anchor() {
        let mut context = SelectionContext::default();
        let a = item("file:///a/x", 1);
        let b = item("file:///b/y", 2);
        context.select_all(&[a.clone(), b.clone()]);
        context.begin_preview(false);
        context.select_all(std::slice::from_ref(&a));
        context.finish_preview(false);
        assert!(context.contains(&b.0, &2), "second identity lost selection at b");
        assert_eq!(context.lead(), Some(b.0.as_str()));
        context.select(&a, 2, &[a.clone(), b]);
        assert_eq!(context.len(), 1);
    }
    #[test]
    fn additive_band_retains_hidden_base_and_replaces_previous_hits() {
        let mut context = SelectionContext::default();
        let hidden = item("file:///a/hidden", 1);
        let first = item("file:///a/first", 2);
        let last = item("file:///a/last", 3);
        context.select_all(std::slice::from_ref(&hidden));
        assert!(context.begin_preview(true), "preview admission unexpectedly refused");
        context.select_all(std::slice::from_ref(&first));
        assert!(context.contains(&hidden.0, &1), "preview lost hidden selection");
        context.select_all(std::slice::from_ref(&last));
        assert!(context.contains(&hidden.0, &1), "preview update removed hidden identity 1");
        assert_eq!(context.receipt(&first.0), None);
        assert!(context.contains(&last.0, &3), "range preview missing last identity 3");
        context.finish_preview(true);
        assert_eq!(context.len(), 2);
        // The hidden original anchor still governs a later visible range gesture.
        context.select(&first, 2, &[hidden.clone(), first.clone(), last]);
        assert!(context.contains(&hidden.0, &1), "hidden identity missing after preview");
        assert!(context.contains(&first.0, &2), "first identity missing after preview");
        assert_eq!(context.len(), 2);
    }
    #[test]
    fn later_selection_does_not_protect_earlier_deleted_receipts() {
        let mut context = SelectionContext::default();
        let a = item("file:///a/x", 1);
        let b = item("file:///a/y", 2);
        context.select_all(std::slice::from_ref(&a));
        let observation = context.begin_observation("file:///a");
        context.select(&b, 1, &[a.clone(), b.clone()]);
        context.finish_observation(&observation, &[], true);
        assert_eq!(context.receipt(&a.0), None);
        assert!(context.contains(&b.0, &2), "selection failed to preserve b identity 2");
        assert_eq!(
            context.lead(),
            Some(b.0.as_str()),
            "a stale observation cannot clear the newer selected cursor"
        );
        context.begin_preview(false);
        let observation = context.begin_observation("file:///a");
        context.select_all(&[]);
        context.finish_observation(&observation, &[], true);
        context.finish_preview(false);
        assert!(context.is_empty(), "Escape cannot resurrect a confirmed deletion");
    }
    #[test]
    fn confirmed_rename_keeps_receipt_and_preview_without_adopting_replacement() {
        let mut context = SelectionContext::default();
        context.select_all(&[item("file:///a/old", 7)]);
        context.begin_preview(false);
        context.rename_receipt("file:///a/old", "file:///a/new", &7);
        assert!(context.contains("file:///a/new", &7), "renamed identity 7 not selected");
        assert_eq!(context.lead(), Some("file:///a/new"));
        context.finish_preview(false);
        assert!(context.contains("file:///a/new", &7), "refresh dropped renamed identity 7");
        context.rename_receipt("file:///a/new", "file:///a/replacement", &8);
        assert!(context.contains("file:///a/new", &7), "rename reconciliation lost new URI");
        assert!(
            !context.contains("file:///a/replacement", &8),
            "unrelated replacement 8 inherited selection"
        );
        assert_eq!(context.lead(), Some("file:///a/new"));
    }
    fn rename(
        context: &mut SelectionContext<u64>,
        token: &SelectionRename<u64>,
        subtree: bool,
    ) -> Result<(), crate::UriError> {
        context.finish_rename(
            token,
            &crate::Uri::parse("file:///a/old%FF")?,
            &crate::Uri::parse("file:///a/new%FE")?,
            subtree,
        );
        Ok(())
    }
    #[test]
    fn directory_rename_preserves_encoded_hidden_descendants_and_component_boundaries()
    -> Result<(), crate::UriError> {
        let mut context = SelectionContext::default();
        context.select_all(&[
            item("file:///a/old%FF", 1),
            item("file:///a/old%FF/.hidden/%25%80", 2),
            item("file:///a/old%FF-sibling/child", 3),
        ]);
        context.begin_preview(false);
        let token = context.begin_rename();
        rename(&mut context, &token, true)?;
        assert!(context.contains("file:///a/new%FE", &1), "raw rename lost destination identity 1");
        assert!(
            context.contains("file:///a/new%FE/.hidden/%25%80", &2),
            "hidden descendant lost escaped percent or byte 80"
        );
        assert!(
            context.contains("file:///a/old%FF-sibling/child", &3),
            "prefix sibling incorrectly remapped"
        );
        context.finish_preview(false);
        assert!(
            context.contains("file:///a/new%FE/.hidden/%25%80", &2),
            "hidden raw descendant lost after reconciliation"
        );
        assert_eq!(context.receipt("file:///a/old%FF"), None);
        Ok(())
    }
    #[test]
    fn rename_follows_reselected_identity_without_reviving_removed_or_replaced_receipts()
    -> Result<(), crate::UriError> {
        let mut context = SelectionContext::default();
        let root = item("file:///a/old%FF", 1);
        let removed = item("file:///a/old%FF/removed", 2);
        let replaced = item("file:///a/old%FF/replaced", 3);
        context.select_all(&[root.clone(), removed, replaced]);
        let token = context.begin_rename();
        context.clear();
        context.select_all(&[root, item("file:///a/old%FF/replaced", 4)]);
        context.move_lead("file:///elsewhere/new-intent");
        rename(&mut context, &token, true)?;
        assert!(context.contains("file:///a/new%FE", &1), "renamed root missing at new FE URI");
        assert_eq!(context.receipt("file:///a/new%FE/removed"), None);
        assert_eq!(context.receipt("file:///a/new%FE/replaced"), None);
        assert!(
            context.contains("file:///a/old%FF/replaced", &4),
            "replaced descendant moved without proof"
        );
        assert_eq!(context.lead(), Some("file:///elsewhere/new-intent"));
        Ok(())
    }
    #[test]
    fn rename_does_not_overwrite_a_newer_cursor_even_at_the_same_source_uri()
    -> Result<(), crate::UriError> {
        let mut context = SelectionContext::default();
        let source = item("file:///a/old%FF", 1);
        context.select_all(std::slice::from_ref(&source));
        let token = context.begin_rename();
        context.clear();
        context.select_all(&[source]);
        rename(&mut context, &token, true)?;
        assert!(context.contains("file:///a/new%FE", &1), "renamed parent identity lost");
        assert_eq!(context.lead(), Some("file:///a/old%FF"));
        assert_eq!(context.current.anchor.as_deref(), Some("file:///a/old%FF"));
        Ok(())
    }
    #[test]
    fn rename_replaces_stale_destination_but_preserves_newer_destination_selection()
    -> Result<(), crate::UriError> {
        let mut context = SelectionContext::default();
        let source = item("file:///a/old%FF", 1);
        let destination = item("file:///a/new%FE", 9);
        context.select_all(&[source.clone(), destination.clone()]);
        let token = context.begin_rename();
        rename(&mut context, &token, false)?;
        assert!(context.contains(&destination.0, &1), "destination missing first identity");
        assert_eq!(context.len(), 1);
        context.select_all(std::slice::from_ref(&source));
        let token = context.begin_rename();
        context.select(&destination, 1, &[source, destination.clone()]);
        rename(&mut context, &token, false)?;
        assert!(context.contains(&destination.0, &9), "destination replacement missing identity 9");
        assert_eq!(context.receipt("file:///a/old%FF"), None);
        assert_eq!(context.lead(), Some(destination.0.as_str()));
        Ok(())
    }
    #[test]
    fn preview_started_after_admission_cannot_restore_old_paths_or_removed_receipts()
    -> Result<(), crate::UriError> {
        let mut context = SelectionContext::default();
        context.select_all(&[item("file:///a/old%FF", 1), item("file:///a/old%FF/gone", 2)]);
        let token = context.begin_rename();
        let observation = context.begin_observation("file:///a/old%FF");
        context.finish_observation(&observation, &[], true);
        context.begin_preview(false);
        context.select_all(&[]);
        rename(&mut context, &token, true)?;
        context.finish_preview(false);
        assert!(context.contains("file:///a/new%FE", &1), "new FE URI missing after migration");
        assert_eq!(context.receipt("file:///a/old%FF"), None);
        assert_eq!(context.receipt("file:///a/new%FE/gone"), None);
        assert_eq!(context.len(), 1);
        Ok(())
    }
    #[test]
    fn file_rename_is_exact_and_navigation_invalidates_directory_authority()
    -> Result<(), crate::UriError> {
        let mut context = SelectionContext::default();
        context.select_all(&[item("file:///a/old%FF", 1), item("file:///a/old%FF/child", 2)]);
        let token = context.begin_rename();
        rename(&mut context, &token, false)?;
        assert!(context.contains("file:///a/new%FE", &1), "new FE URI missing on completion");
        assert!(
            context.contains("file:///a/old%FF/child", &2),
            "old FF child incorrectly migrated"
        );
        let token = context.begin_rename();
        context.navigate("file:///other");
        context.select_all(&[item("file:///a/old%FF", 3)]);
        rename(&mut context, &token, true)?;
        assert!(
            context.contains("file:///a/old%FF", &3),
            "replacement 3 lost selection at old FF URI"
        );
        Ok(())
    }
    #[test]
    fn explicit_cursor_movement_preserves_frozen_selection_and_range_anchor() {
        let mut context = SelectionContext::default();
        let a = item("file:///a/a", 1);
        let b = item("file:///b/b", 2);
        let c = item("file:///b/c", 3);
        let order = [a.clone(), b.clone(), c.clone()];
        context.select(&a, 0, &order);
        context.select(&b, 1, &order);
        let before = context.current.items.clone();
        let anchor = context.current.anchor.clone();
        let revision = context.revision();
        context.move_lead(&c.0);
        assert_eq!(context.current.items, before);
        assert_eq!(context.current.anchor, anchor);
        assert_eq!(context.lead(), Some(c.0.as_str()));
        assert!(
            context.revision() > revision,
            "selection revision did not advance beyond {revision}"
        );
        let revision = context.revision();
        context.move_lead(&c.0);
        assert_eq!(context.revision(), revision);
        context.select(&b, 2, &order);
        assert_eq!(context.len(), 2);
        assert!(
            context.contains(&a.0, &1),
            "first selected identity missing after revision change"
        );
        assert!(
            context.contains(&b.0, &2),
            "second selected identity missing after revision change"
        );
    }
    #[test]
    fn old_observation_cannot_clear_new_unselected_cursor_or_anchor() {
        let mut context = SelectionContext::default();
        context.select_all(&[item("file:///a/old", 1)]);
        let observation = context.begin_observation("file:///a");
        context.move_lead("file:///a/new");
        let lead_stamp = context.current.lead_admitted;
        context.move_lead("file:///a/new");
        assert_eq!(context.current.lead_admitted, lead_stamp);
        context.finish_observation(&observation, &[], true);
        assert!(context.is_empty(), "an old receipt is pruned independently of the newer cursor");
        assert_eq!(context.lead(), Some("file:///a/new"));
        assert_eq!(context.current.anchor, None);
        let next = context.begin_observation("file:///a");
        context.anchor_if_absent("file:///a/new");
        let anchor_stamp = context.current.anchor_admitted;
        context.anchor_if_absent("file:///a/new");
        assert_eq!(context.current.anchor_admitted, anchor_stamp);
        context.finish_observation(&next, &[], true);
        assert_eq!(
            context.lead(),
            None,
            "a fresh observation may prune the previously moved cursor"
        );
        assert_eq!(context.current.anchor.as_deref(), Some("file:///a/new"));
        let next = context.begin_observation("file:///a");
        context.finish_observation(&next, &[], true);
        assert_eq!(context.current.anchor, None);
    }
}
