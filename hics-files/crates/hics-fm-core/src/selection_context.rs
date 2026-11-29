//! Pane-owned selection. Projection IDs never escape their listing generation.
use std::collections::{BTreeMap, VecDeque};

#[derive(Clone, Debug, PartialEq, Eq)]
struct Scope<I> {
    items: BTreeMap<String, I>,
    admitted: BTreeMap<String, u64>,
    anchor: Option<String>,
    lead: Option<String>,
}
impl<I> Default for Scope<I> {
    fn default() -> Self {
        Self { items: BTreeMap::new(), admitted: BTreeMap::new(), anchor: None, lead: None }
    }
}
/// A parent listing's removal authority. Newer selections and scopes are protected.
#[derive(Clone, Debug)]
pub struct SelectionObservation {
    parent: String,
    serial: u64,
    epoch: u64,
    revision: u64,
}
/// `I` is a frozen backend identity receipt, not a row ID.
#[derive(Debug)]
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
        if before != self.current {
            self.revision = self.revision.saturating_add(1);
            self.current.admitted.retain(|uri, _| self.current.items.contains_key(uri));
            for (uri, receipt) in &self.current.items {
                if before.items.get(uri) != Some(receipt) {
                    self.current.admitted.insert(uri.clone(), self.revision);
                }
            }
        }
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn len(&self) -> usize {
        self.current.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.current.items.is_empty()
    }
    pub fn lead(&self) -> Option<&str> {
        self.current.lead.as_deref()
    }
    pub fn receipt(&self, uri: &str) -> Option<&I> {
        self.current.items.get(uri)
    }
    pub fn contains(&self, uri: &str, identity: &I) -> bool {
        self.receipt(uri) == Some(identity)
    }
    /// Actual navigation only. Representation changes must not call this.
    pub fn navigate(&mut self, uri: String) {
        if self.scope.as_ref() == Some(&uri) {
            return;
        }
        self.epoch = self.epoch.saturating_add(1);
        self.observations.clear();
        self.preview = None;
        if let Some(previous) = self.scope.replace(uri.clone()) {
            self.recent.retain(|(key, _)| key != &previous);
            self.recent.push_back((previous, self.current.clone()));
        }
        self.current = self
            .recent
            .iter()
            .position(|(key, _)| key == &uri)
            .and_then(|index| self.recent.remove(index))
            .map(|(_, state)| state)
            .unwrap_or_default();
        while self.recent.len() > 16 {
            self.recent.pop_front();
        }
        self.revision = self.revision.saturating_add(1);
    }
    pub fn clear(&mut self) {
        let before = self.current.clone();
        self.current = Scope::default();
        self.changed(before);
    }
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
    pub fn anchor_if_absent(&mut self, uri: String) {
        let before = self.current.clone();
        if self.current.anchor.is_none() {
            self.current.anchor = Some(uri);
        }
        self.changed(before);
    }
    pub fn select(&mut self, target: &(String, I), modifiers: i32, order: &[(String, I)]) {
        let before = self.current.clone();
        if modifiers & 2 != 0 {
            let Some(end) = order.iter().position(|(uri, _)| uri == &target.0) else { return };
            let start = self
                .current
                .anchor
                .as_ref()
                .and_then(|anchor| order.iter().position(|(uri, _)| uri == anchor));
            if modifiers & 1 == 0 {
                self.current.items.clear();
            }
            for (uri, identity) in
                &order[start.unwrap_or(end).min(end)..=start.unwrap_or(end).max(end)]
            {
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
        if let Some((epoch, state, _)) = &mut self.preview {
            if *epoch == self.epoch {
                migrate(state, from, to, identity);
            }
        }
        self.changed(before);
    }
    pub fn begin_preview(&mut self, additive: bool) -> bool {
        if self.preview.is_some() {
            return false;
        }
        self.preview = Some((self.epoch, self.current.clone(), additive));
        true
    }
    pub fn finish_preview(&mut self, commit: bool) {
        if let Some((epoch, state, _)) = self.preview.take() {
            if !commit && epoch == self.epoch {
                let before = self.current.clone();
                self.current = state;
                self.changed(before);
            }
        }
    }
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
        let before = self.current.clone();
        Self::reconcile_scope(&mut self.current, observation, entries);
        if let Some((epoch, preview, _)) = &mut self.preview {
            if *epoch == self.epoch {
                Self::reconcile_scope(preview, observation, entries);
            }
        }
        self.changed(before);
    }
    fn reconcile_scope(
        scope: &mut Scope<I>,
        observation: &SelectionObservation,
        entries: &[(String, I)],
    ) {
        let direct = |uri: &str| {
            uri.rsplit_once('/').map(|(prefix, _)| prefix)
                == Some(observation.parent.trim_end_matches('/'))
        };
        scope.items.retain(|uri, identity| {
            !direct(uri)
                || scope.admitted.get(uri).is_some_and(|revision| *revision > observation.revision)
                || entries.iter().any(|(actual, observed)| actual == uri && observed == identity)
        });
        scope.admitted.retain(|uri, _| scope.items.contains_key(uri));
        for cursor in [&mut scope.anchor, &mut scope.lead] {
            if cursor
                .as_ref()
                .is_some_and(|uri| direct(uri) && !entries.iter().any(|(actual, _)| actual == uri))
            {
                *cursor = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn item(uri: &str, inode: u64) -> (String, u64) {
        (uri.into(), inode)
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
        assert!(!context.contains(&a.0, &2));
        assert_eq!(context.receipt(&a.0), None);
        assert!(context.contains(&b.0, &1));
        let observation = context.begin_observation("file:///b");
        context.finish_observation(&observation, &[b], true);
        assert_eq!(context.len(), 1);
    }
    #[test]
    fn navigation_memory_and_projection_handoff_are_separate() {
        let mut context = SelectionContext::default();
        context.navigate("file:///a".into());
        context.select_all(&[item("file:///a/x", 5)]);
        let revision = context.revision();
        assert!(context.contains("file:///a/x", &5));
        assert_eq!(context.revision(), revision);
        context.navigate("file:///b".into());
        assert!(context.is_empty());
        context.navigate("file:///a".into());
        assert!(context.contains("file:///a/x", &5));
        for index in 0..18 {
            context.navigate(format!("file:///other{index}"));
        }
        context.navigate("file:///a".into());
        assert!(context.is_empty());
    }
    #[test]
    fn stale_observations_cannot_prune_other_models_new_selection_or_navigation() {
        let mut context = SelectionContext::default();
        context.navigate("file:///a".into());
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
        context.navigate("file:///b".into());
        context.select_all(&[item("file:///b/y", 2)]);
        context.finish_observation(&old, &[], true);
        assert!(context.contains("file:///b/y", &2));
    }
    #[test]
    fn band_rollback_restores_hidden_receipts_and_anchor() {
        let mut context = SelectionContext::default();
        let a = item("file:///a/x", 1);
        let b = item("file:///b/y", 2);
        context.select_all(&[a.clone(), b.clone()]);
        context.begin_preview(false);
        context.select_all(&[a.clone()]);
        context.finish_preview(false);
        assert!(context.contains(&b.0, &2));
        assert_eq!(context.lead(), Some(b.0.as_str()));
        context.select(&a, 2, &[a.clone(), b]);
        assert_eq!(context.len(), 1);
    }
    #[test]
    fn later_selection_does_not_protect_earlier_deleted_receipts() {
        let mut context = SelectionContext::default();
        let a = item("file:///a/x", 1);
        let b = item("file:///a/y", 2);
        context.select_all(&[a.clone()]);
        let observation = context.begin_observation("file:///a");
        context.select(&b, 1, &[a.clone(), b.clone()]);
        context.finish_observation(&observation, &[], true);
        assert_eq!(context.receipt(&a.0), None);
        assert!(context.contains(&b.0, &2));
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
        assert!(context.contains("file:///a/new", &7));
        assert_eq!(context.lead(), Some("file:///a/new"));
        context.finish_preview(false);
        assert!(context.contains("file:///a/new", &7));
        context.rename_receipt("file:///a/new", "file:///a/replacement", &8);
        assert!(context.contains("file:///a/new", &7));
        assert!(!context.contains("file:///a/replacement", &8));
    }
}
