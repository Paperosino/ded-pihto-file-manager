//! retention module for journal.
use super::*;
impl Journal {
    // Compact only independent, settled operations. Never discard recovery evidence,
    // retained payloads, linked inverses or a reservation that has not yet begun.
    /// # Errors: returns an error when the operation fails.
    pub(super) fn retain_history(&mut self, original: Option<OpId>) -> Result<(), JournalError> {
        use std::collections::BTreeSet;
        let reserved = self.reservations.keys().filter(|id| !self.states.contains_key(id)).count();
        let full = self.states.len() + reserved >= self.limits.operations;
        let cutoff = history_cutoff()?;
        // The common case is a contiguous history of independent successful
        // file copies. No group graph or second JSON decode is needed there.
        if original.is_none() && self.only_clean_copies(&cutoff) {
            if !full {
                return Ok(());
            }
            let oldest = self.events.first().ok_or(JournalError::Capacity)?.op;
            return self.compact(&BTreeSet::from([oldest]), true);
        }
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

        self.compact(&expired, false)
    }

    fn only_clean_copies(&self, cutoff: &str) -> bool {
        self.reservations.is_empty()
            && self.image.is_some()
            && self.events.len() == self.states.len() * 3
            && self.events.chunks_exact(3).all(|group| {
                let [first, step, commit] = group else { return false };
                group.iter().all(|e| e.op == first.op && e.v == 1 && e.retirement.is_none())
                    && matches!(first.kind, EventKind::Begin { kind: MutationKind::CopyFile, .. })
                    && matches!(step.kind, EventKind::StepDone { unsafe_direct: false, .. })
                    && matches!(commit.kind, EventKind::Commit { warnings: None, .. })
                    && commit.ts.as_str() >= cutoff
            })
    }

    /// # Errors: returns an error when the operation fails.
    /// Reclaim slots for a local window in one rotation. This is only allowed
    /// inside the same in-flight copy job: the caller holds every receipt for
    /// the final grouped Undo. Never evict history from another operation here.
    pub(crate) fn prepare_copy_slots(
        &mut self,
        recent: &[OpId],
        incoming: usize,
    ) -> Result<(), JournalError> {
        self.writable()?;
        let limit = self.limits.operations;
        let len = self.states.len();
        if !(2..=64).contains(&incoming)
            || incoming >= limit
            || recent.len() != len
            || len + incoming <= limit
            || !self.reservations.is_empty()
            || self.image.is_none()
            || self.events.len() != len * 3
        {
            return Ok(());
        }
        let cutoff = history_cutoff()?;
        let contiguous = self.only_clean_copies(&cutoff);
        if !contiguous
            && !self.events.iter().all(|e| {
                e.v == 1
                    && e.retirement.is_none()
                    && self.state(e.op) == Some(State::Committed)
                    && match &e.kind {
                        EventKind::Begin { kind: MutationKind::CopyFile, .. }
                        | EventKind::StepDone { unsafe_direct: false, .. } => true,
                        EventKind::Commit { warnings: None, .. } => e.ts >= cutoff,
                        _ => false,
                    }
            })
        {
            return Ok(());
        }
        let ids =
            self.events.iter().filter(|e| matches!(e.kind, EventKind::Begin { .. })).map(|e| e.op);
        if !ids.eq(recent.iter().copied()) {
            return Ok(());
        }
        let expired = recent.iter().take(len + incoming - limit).copied().collect();
        self.compact(&expired, contiguous)
    }

    fn compact(
        &mut self,
        expired: &std::collections::BTreeSet<OpId>,
        prefix: bool,
    ) -> Result<(), JournalError> {
        // Preserve unknown compatible fields byte-for-byte. Refuse if the file was
        // altered outside our writer, rather than replacing someone else's records.
        use std::os::unix::fs::FileExt;
        let mut raw = vec![0; self.bytes];
        self.file.read_exact_at(&mut raw, 0)?;
        // Exact bytes also protect extension fields ignored by serde.
        if self.image.as_ref().is_some_and(|known| known != &raw) {
            return Err(JournalError::UnsafeFile);
        }
        let mut kept = Vec::with_capacity(raw.len());
        if prefix {
            // The entire image matched. Only find the end of the retired
            // triplets, then copy the rest in one pass.
            let (end, _) = raw
                .iter()
                .enumerate()
                .filter(|(_, b)| **b == b'\n')
                .nth(expired.len() * 3 - 1)
                .ok_or(JournalError::UnsafeFile)?;
            kept.extend_from_slice(raw.get(end + 1..).ok_or(JournalError::UnsafeFile)?);
        } else {
            let mut lines = raw.split_inclusive(|b| *b == b'\n');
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
            if lines.next().is_some() {
                return Err(JournalError::UnsafeFile);
            }
        }
        if self.file.metadata()?.len() != self.bytes as u64 {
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

impl Journal {
    /// Write independent normal-copy intents under one writer lock. An empty
    /// queue declines to ordinary admission before writing anything.
    pub(crate) fn begin_copy_window(
        &mut self,
        requests: &[(hics_fm_core::Uri, hics_fm_core::Uri, hics_fm_vfs::CopyFileOptions, u64)],
    ) -> Result<std::collections::VecDeque<(OpId, ObjectIdentity)>, JournalError> {
        use std::collections::VecDeque;
        self.writable()?;
        if !(2..=64).contains(&requests.len())
            || self.states.len() + requests.len() > self.limits.operations
            || !self.reservations.is_empty()
        {
            return Ok(VecDeque::new());
        }
        let mut records = Vec::with_capacity(requests.len());
        let mut ids = VecDeque::with_capacity(requests.len());
        for (src, dst, options, _) in requests {
            let Some(source) = options.expected_source else { return Ok(VecDeque::new()) };
            if options.strict_durability || !src.is_local() || !dst.is_local() {
                return Ok(VecDeque::new());
            }
            let op = OpId::new()?;
            let observed = ObjectIdentity::from(source);
            let begin = Event::new(
                op,
                EventKind::Begin {
                    copy: Some(crate::CopyPolicy::from(*options)),
                    observed: Some(observed),
                    kind: MutationKind::CopyFile,
                    source: Some(src.to_string()),
                    target: dst.to_string(),
                    mkdir: None,
                    create_file: None,
                    hardlink: None,
                    directory_metadata: None,
                    symlink: None,
                },
            )?;
            self.validate(&begin)?;
            let bytes =
                serde_json::to_vec(&begin).map_err(|_| JournalError::Invalid("copy intent"))?.len()
                    + 1;
            if bytes > self.limits.record_bytes {
                return Ok(VecDeque::new());
            }
            // Step repeats the encoded target. Allow at least the ordinary
            // identity, warning and terminal record allowance in addition.
            records.push((begin, bytes * 2 + 8192));
            ids.push_back((op, observed));
        }
        // No reservations existed on entry. Do not rotate history partway
        // through a window or expose a partial reservation to another writer.
        for (begin, budget) in &records {
            if self.space(begin.op, 3, *budget, true).is_err()
                || self.reservations.insert(begin.op, (3, *budget)).is_some()
            {
                self.reservations.clear();
                return Ok(VecDeque::new());
            }
        }
        for (begin, _) in records {
            if let Err(error) = self.append_record(begin, true) {
                self.poisoned = true;
                return Err(error);
            }
        }
        self.sync_for_recovery()?;
        Ok(ids)
    }
}
