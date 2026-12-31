//! history module for src.
use crate::Uri;

/// Bounded navigation history for one view. Reloading the current URI adds no visit.
///
/// Reloading keeps the forward branch. Visiting another location replaces it.
///
/// ```
/// use hics_fm_core::{NavigationHistory, Uri};
/// let mut h = NavigationHistory::default();
/// let root = Uri::parse("file:///").unwrap();
/// let docs = root.join(b"docs").unwrap();
/// h.visit(root.clone());
/// h.visit(docs.clone());
/// assert!(h.can_back());
/// assert_eq!(h.back(), Some(root.clone()));
/// h.visit(root.clone());
/// assert!(h.can_forward());
/// assert_eq!(h.forward(), Some(docs));
/// assert_eq!(h.back(), Some(root.clone()));
/// for i in 0..NavigationHistory::LIMIT {
///     h.visit(root.join(i.to_string().as_bytes()).unwrap());
/// }
/// assert!(!h.can_forward());
/// while h.can_back() { h.back(); }
/// assert_ne!(h.current(), Some(&root));
/// ```
#[derive(Clone, Debug, Default)]
pub struct NavigationHistory {
    visits: Vec<Uri>,
    cursor: usize,
}
impl NavigationHistory {
    /// Forget a visit by position without navigating. None clears both branches.
    /// The current position remains the anchor for subsequent navigation.
    ///
    /// ```
    /// use hics_fm_core::{NavigationHistory, Uri};
    /// let mut history = NavigationHistory::default();
    /// for path in ["/a", "/b", "/a", "/c"] {
    ///     history.visit(Uri::from_absolute_bytes(path.as_bytes()).unwrap());
    /// }
    /// let current = history.back();
    /// assert!(!history.forget(Some(2)));
    /// assert!(history.forget(Some(0)));
    /// assert_eq!(history.cursor(), 1);
    /// assert_eq!(history.current(), current.as_ref());
    /// assert!(history.can_forward());
    /// assert!(history.forget(None));
    /// assert!(!history.can_back() && !history.can_forward());
    /// assert_eq!(history.current(), current.as_ref());
    /// ```
    pub fn forget(&mut self, index: Option<usize>) -> bool {
        if let Some(i) = index {
            if i >= self.visits.len() || i == self.cursor {
                return false;
            }
            self.visits.remove(i);
            if i < self.cursor {
                self.cursor -= 1;
            }
        } else {
            if self.visits.len() < 2 {
                return false;
            }
            self.visits.drain(..self.cursor);
            self.visits.truncate(1);
            self.cursor = 0;
        }
        true
    }

    /// Maximum retained visits per view.
    ///
    /// ```
    /// use hics_fm_core::{NavigationHistory, Uri};
    /// let mut history = NavigationHistory::default();
    /// for i in 0..=NavigationHistory::LIMIT {
    ///     history.visit(Uri::from_absolute_bytes(format!("/visit/{i}").as_bytes()).unwrap());
    /// }
    /// while history.back().is_some() {}
    /// assert_eq!(history.current(), Some(&Uri::from_absolute_bytes(b"/visit/1").unwrap()));
    /// ```
    pub const LIMIT: usize = 256;

    /// Record an explicit navigation, discarding a forward branch only for a new URI.
    ///
    /// ```
    /// use hics_fm_core::{NavigationHistory, Uri};
    /// let mut history = NavigationHistory::default();
    /// let home = Uri::from_absolute_bytes(b"/home").unwrap();
    /// history.visit(home.clone());
    /// let docs = home.join(b"docs").unwrap();
    /// history.visit(docs.clone());
    /// assert_eq!(history.back(), Some(home.clone()));
    /// history.visit(home.clone());
    /// assert!(history.can_forward());
    /// history.visit(home.join(b"music").unwrap());
    /// assert!(!history.can_forward());
    /// ```
    pub fn visit(&mut self, uri: Uri) {
        if self.current() == Some(&uri) {
            return;
        }
        if !self.visits.is_empty() {
            self.visits.truncate(self.cursor + 1);
        }
        self.visits.push(uri);
        if self.visits.len() > Self::LIMIT {
            self.visits.remove(0);
        }
        self.cursor = self.visits.len() - 1;
    }

    /// Retained visits in chronological order, oldest first.
    #[must_use]
    pub fn visits(&self) -> &[Uri] {
        &self.visits
    }

    /// Index of the current visit in [`Self::visits`].
    #[must_use]
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Seek to a retained visit without discarding the forward branch.
    ///
    /// Returns the selected URI, or `None` when `index` is not a retained visit; an invalid
    /// index leaves the cursor unchanged.
    #[must_use]
    pub fn seek(&mut self, index: usize) -> Option<Uri> {
        if index >= self.visits.len() {
            return None;
        }
        self.cursor = index;
        self.current().cloned()
    }

    /// Current location, absent before the first visit.
    ///
    /// ```
    /// use hics_fm_core::{NavigationHistory, Uri};
    /// let mut history = NavigationHistory::default();
    /// assert_eq!(history.current(), None);
    /// let path = Uri::from_absolute_bytes(b"/archive/\xff").unwrap();
    /// history.visit(path.clone());
    /// assert_eq!(history.current(), Some(&path));
    /// ```
    #[must_use]
    pub fn current(&self) -> Option<&Uri> {
        self.visits.get(self.cursor)
    }

    /// Whether a preceding visit exists.
    ///
    /// ```
    /// use hics_fm_core::{NavigationHistory, Uri};
    /// let mut history = NavigationHistory::default();
    /// let home = Uri::from_absolute_bytes(b"/home").unwrap();
    /// history.visit(home.clone());
    /// history.visit(home.clone());
    /// assert!(!history.can_back());
    /// history.visit(home.join(b"docs").unwrap());
    /// assert!(history.can_back());
    /// ```
    #[must_use]
    pub fn can_back(&self) -> bool {
        !self.visits.is_empty() && self.cursor > 0
    }

    /// Whether a following visit exists.
    ///
    /// ```
    /// use hics_fm_core::{NavigationHistory, Uri};
    /// let mut history = NavigationHistory::default();
    /// let home = Uri::from_absolute_bytes(b"/home").unwrap();
    /// history.visit(home.clone());
    /// let docs = home.join(b"docs").unwrap();
    /// history.visit(docs.clone());
    /// assert!(!history.can_forward());
    /// assert_eq!(history.back(), Some(home));
    /// assert!(history.can_forward());
    /// ```
    #[must_use]
    pub fn can_forward(&self) -> bool {
        self.cursor + 1 < self.visits.len()
    }

    /// Move to the preceding visit. An exhausted history is unchanged.
    ///
    /// ```
    /// use hics_fm_core::{NavigationHistory, Uri};
    /// let mut history = NavigationHistory::default();
    /// let home = Uri::from_absolute_bytes(b"/home").unwrap();
    /// history.visit(home.clone());
    /// let docs = home.join(b"docs").unwrap();
    /// history.visit(docs.clone());
    /// assert_eq!(history.back(), Some(home.clone()));
    /// assert_eq!(history.back(), None);
    /// assert_eq!(history.current(), Some(&home));
    /// ```
    pub fn back(&mut self) -> Option<Uri> {
        if !self.can_back() {
            return None;
        }
        self.cursor -= 1;
        self.current().cloned()
    }

    /// Move to the following visit. An exhausted history is unchanged.
    ///
    /// ```
    /// use hics_fm_core::{NavigationHistory, Uri};
    /// let mut history = NavigationHistory::default();
    /// let home = Uri::from_absolute_bytes(b"/home").unwrap();
    /// history.visit(home.clone());
    /// let docs = home.join(b"docs").unwrap();
    /// history.visit(docs.clone());
    /// assert_eq!(history.back(), Some(home));
    /// assert_eq!(history.forward(), Some(docs.clone()));
    /// assert_eq!(history.forward(), None);
    /// assert_eq!(history.current(), Some(&docs));
    /// ```
    pub fn forward(&mut self) -> Option<Uri> {
        if !self.can_forward() {
            return None;
        }
        self.cursor += 1;
        self.current().cloned()
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branching_reload_and_boundaries() -> Result<(), crate::UriError> {
        let a = Uri::from_absolute_bytes(b"/a")?;
        let b = Uri::from_absolute_bytes(b"/b")?;
        let c = Uri::from_absolute_bytes(b"/c")?;
        let mut history = NavigationHistory::default();
        assert_eq!(history.back(), None);
        assert_eq!(history.forward(), None);
        history.visit(a.clone());
        history.visit(b.clone());
        assert_eq!(history.back(), Some(a.clone()));
        history.visit(a.clone()); // Refresh preserves the forward branch.
        assert!(
            history.can_forward(),
            "refresh at the current location lost the forward branch: {history:?}"
        );
        assert_eq!(history.forward(), Some(b));
        assert_eq!(history.back(), Some(a));
        history.visit(c.clone());
        assert!(
            !history.can_forward(),
            "following a different branch retained a forward destination: {history:?}"
        );
        assert_eq!(history.current(), Some(&c));
        Ok(())
    }

    #[test]
    fn bounded_visits_preserve_raw_path_bytes() -> Result<(), crate::UriError> {
        let mut history = NavigationHistory::default();
        for n in 0..300 {
            history.visit(Uri::from_absolute_bytes(format!("/visit/{n}").as_bytes())?);
        }
        let mut count = 1;
        while history.back().is_some() {
            count += 1;
        }
        assert_eq!(count, NavigationHistory::LIMIT);
        let raw = Uri::from_absolute_bytes(b"/raw/\xff")?;
        history.visit(raw.clone());
        assert_eq!(history.current(), Some(&raw));
        assert!(
            !history.can_forward(),
            "new non-UTF8 location must end the forward history: {history:?}"
        );
        Ok(())
    }
}
