//! history module for src.
use crate::Uri;

/// Bounded navigation history for one view. Reloading the current URI adds no visit.
#[derive(Clone, Debug, Default)]
pub struct NavigationHistory {
    visits: Vec<Uri>,
    cursor: usize,
}
impl NavigationHistory {
    /// Maximum retained visits per view.
    pub const LIMIT: usize = 256;

    /// Record an explicit navigation, discarding a forward branch only for a new URI.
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

    /// Current location, absent before the first visit.
    #[must_use]
    pub fn current(&self) -> Option<&Uri> {
        self.visits.get(self.cursor)
    }

    /// Whether a preceding visit exists.
    #[must_use]
    pub fn can_back(&self) -> bool {
        !self.visits.is_empty() && self.cursor > 0
    }

    /// Whether a following visit exists.
    #[must_use]
    pub fn can_forward(&self) -> bool {
        self.cursor + 1 < self.visits.len()
    }

    /// Move to the preceding visit. An exhausted history is unchanged.
    pub fn back(&mut self) -> Option<Uri> {
        if !self.can_back() {
            return None;
        }
        self.cursor -= 1;
        self.current().cloned()
    }

    /// Move to the following visit. An exhausted history is unchanged.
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
