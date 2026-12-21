use super::*;
impl Journal {
    // Compact only independent, settled operations. Never discard recovery evidence,
    // retained payloads, linked inverses or a reservation that has not yet begun.
    pub(super) fn retain_history(&mut self, original: Option<OpId>) -> Result<(), JournalError> {
        use std::collections::BTreeSet;
        let reserved = self.reservations.keys().filter(|id| !self.states.contains_key(id)).count();
        let full = self.states.len() + reserved >= self.limits.operations;
        let cutoff = history_cutoff()?;
        // A persisted inverse depends on its forward plan. Retire the whole
        // connected group or keep it intact, including rolled-back retries.
        let mut roots = std::collections::BTreeMap::new();
        let mut protected = BTreeSet::new();
        let mut terminal = std::collections::BTreeMap::new();
        for (index, event) in self.events.iter().enumerate() {
            let group = match event.kind {
                EventKind::BatchBegin { undo_of: Some(id), .. } => *roots.get(&id).unwrap_or(&id),
                _ => *roots.get(&event.op).unwrap_or(&event.op),
            };
            roots.insert(event.op, group);
            if event.retirement.is_some()
                || !matches!(event.v, 1 | 3)
                || original == Some(event.op)
                || self.reservations.contains_key(&event.op)
                || matches!(self.state(event.op), Some(State::Pending) | None)
                || self.state(event.op) == Some(State::Aborted)
                    && self.last_steps.contains_key(&event.op)
                || matches!(event.kind, EventKind::Commit { warnings: Some(_), .. })
            {
                protected.insert(group);
            }
            if matches!(
                event.kind,
                EventKind::Commit { .. } | EventKind::Abort { .. } | EventKind::BatchRolledBack
            ) {
                terminal.insert(group, (index, &event.ts));
            }
        }
        terminal.retain(|group, _| !protected.contains(group));
        let mut retired: BTreeSet<_> = terminal
            .iter()
            .filter_map(|(id, (_, ts))| {
                (ts.len() == cutoff.len() && ts.ends_with('Z') && **ts < cutoff).then_some(*id)
            })
            .collect();
        if full && retired.is_empty() {
            let oldest =
                terminal.iter().min_by_key(|(_, (i, _))| *i).ok_or(JournalError::Capacity)?;
            retired.insert(*oldest.0);
        }
        let expired: BTreeSet<_> = roots
            .into_iter()
            .filter_map(|(id, group)| retired.contains(&group).then_some(id))
            .collect();
        if expired.is_empty() {
            return Ok(());
        }

        // Preserve unknown compatible fields byte-for-byte. Refuse if the file was
        // altered outside our writer, rather than replacing someone else's records.
        use std::os::unix::fs::FileExt;
        let mut raw = vec![0; self.bytes];
        self.file.read_exact_at(&mut raw, 0)?;
        // Exact bytes also protect extension fields ignored by serde.
        if self.image.as_ref().is_some_and(|known| known != &raw) {
            return Err(JournalError::UnsafeFile);
        }
        let mut lines = raw.split_inclusive(|b| *b == b'\n');
        let mut kept = Vec::with_capacity(raw.len());
        for event in &self.events {
            let line = lines.next().ok_or(JournalError::UnsafeFile)?;
            if !line.ends_with(b"\n")
                || (self.image.is_none()
                    && serde_json::from_slice::<Event>(line).as_ref().ok() != Some(event))
            {
                return Err(JournalError::UnsafeFile);
            }
            if !expired.contains(&event.op) {
                kept.extend_from_slice(line);
            }
        }
        if lines.next().is_some() || self.file.metadata()?.len() != self.bytes as u64 {
            return Err(JournalError::UnsafeFile);
        }
        let mut replacement =
            tempfile::NamedTempFile::new_in(self.path.parent().ok_or(JournalError::UnsafeFile)?)?;
        rustix::fs::flock(
            replacement.as_file(),
            rustix::fs::FlockOperation::NonBlockingLockExclusive,
        )
        .map_err(std::io::Error::from)?;
        replacement.write_all(&kept)?;
        replacement.as_file().sync_all()?;
        check_named_file(replacement.as_file(), replacement.path())?;
        check_named_file(&self.file, &self.path)?;
        self.file = replacement.persist(&self.path).map_err(|e| e.error)?;
        self.bytes = kept.len();
        self.image = (kept.len() <= IMAGE_LIMIT).then_some(kept);
        self.events.retain(|e| !expired.contains(&e.op));
        self.states.retain(|id, _| !expired.contains(id));
        self.last_steps.retain(|id, _| !expired.contains(id));
        if let Err(error) = self.directory.sync_all() {
            self.poisoned = true;
            return Err(error.into());
        }
        Ok(())
    }
}
