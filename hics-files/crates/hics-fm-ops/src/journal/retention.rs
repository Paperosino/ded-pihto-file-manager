//! retention module for journal.
use super::opening::{check_named_file, open_leaf};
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
                EventKind::BatchBegin { folder_of: Some(id), .. }
                | EventKind::BatchBegin { undo_of: Some(id), .. } => *roots.get(&id).unwrap_or(&id),
                _ => *roots.get(&event.op).unwrap_or(&event.op),
            };
            let group = event.trash_chain.map_or(group, |[root, _]| root);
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
        let (expired, contiguous) = self.copy_expiry(recent, incoming)?;
        if expired.is_empty() {
            return Ok(());
        }
        self.compact(&expired, contiguous)
    }

    fn copy_expiry(
        &self,
        recent: &[OpId],
        incoming: usize,
    ) -> Result<(std::collections::BTreeSet<OpId>, bool), JournalError> {
        self.writable()?;
        let limit = self.limits.operations;
        let len = self.states.len();
        if !(2..=crate::OperationEngine::COPY_ROTATION_FILES).contains(&incoming)
            || incoming >= limit
            || recent.len() != len
            || len + incoming <= limit
            || !self.reservations.is_empty()
            || self.image.is_none()
            || self.events.len() != len * 3
        {
            return Ok(Default::default());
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
            return Ok(Default::default());
        }
        let ids =
            self.events.iter().filter(|e| matches!(e.kind, EventKind::Begin { .. })).map(|e| e.op);
        if !ids.eq(recent.iter().copied()) {
            return Ok(Default::default());
        }
        let expired = recent.iter().take(len + incoming - limit).copied().collect();
        Ok((expired, contiguous))
    }

    fn compact(
        &mut self,
        expired: &std::collections::BTreeSet<OpId>,
        prefix: bool,
    ) -> Result<(), JournalError> {
        if !self.replace_segment(expired, prefix, &[], 0)? {
            return Err(JournalError::Capacity);
        }
        self.sync_rotation()
    }

    // Include the next normal window's Begins in the replacement itself.
    // The old segment stays live until the complete new image is synced.
    // Return false on insufficient space without expiring any old event.
    fn replace_segment(
        &mut self,
        expired: &std::collections::BTreeSet<OpId>,
        prefix: bool,
        intents: &[u8],
        budget: usize,
    ) -> Result<bool, JournalError> {
        // Preserve unknown compatible fields byte-for-byte. Refuse if the file was
        // altered outside our writer, rather than replacing someone else's records.
        use std::os::unix::fs::FileExt;
        let mut raw = vec![0; self.bytes];
        self.file.read_exact_at(&mut raw, 0)?;
        // Exact bytes also protect extension fields ignored by serde.
        if self.image.as_ref().is_some_and(|known| known != &raw) {
            return Err(JournalError::UnsafeFile);
        }
        let mut kept = raw;
        // The verified segment and in-memory events must make exactly the
        // same retention decisions. Compute membership only once per event.
        let mut keep = Vec::new();
        if prefix {
            // The entire image matched. Only find the end of the retired
            // triplets, then copy the rest in one pass.
            let mut end = 0;
            for _ in 0..expired.len() * 3 {
                end += record_len(kept.get(end..).ok_or(JournalError::UnsafeFile)?)
                    .ok_or(JournalError::UnsafeFile)?;
            }
            kept.drain(..end);
        } else {
            keep.extend(self.events.iter().map(|event| !expired.contains(&event.op)));
            retain_lines(
                &mut kept,
                self.events.iter().zip(keep.iter().copied()),
                self.image.is_none(),
            )?;
        }
        if kept.len().checked_add(budget).is_none_or(|n| n > self.limits.bytes) {
            return Ok(false);
        }
        kept.extend_from_slice(intents);
        if self.file.metadata()?.len() != self.bytes as u64 {
            return Err(JournalError::UnsafeFile);
        }
        use rustix::fs::{AtFlags, FlockOperation, OFlags, flock, renameat, unlinkat};
        // The parent and both locks survive rotation. A renamed parent never
        // redirects the temporary file, the commit, or the failure cleanup.
        let stage = CString::new(format!(".journal-{}", OpId::new()?))
            .map_err(|_| JournalError::UnsafeFile)?;
        let mut replacement = open_leaf(
            &self.directory,
            &stage,
            OFlags::RDWR | OFlags::APPEND | OFlags::CREATE | OFlags::EXCL,
        )?;
        let publish = (|| -> Result<(), JournalError> {
            flock(&replacement, FlockOperation::NonBlockingLockExclusive)
                .map_err(std::io::Error::from)?;
            replacement.write_all(&kept)?;
            replacement.sync_all()?;
            check_named_file(&replacement, &self.directory, &stage)?;
            check_named_file(&self.file, &self.directory, &self.name)?;
            renameat(&self.directory, stage.as_c_str(), &self.directory, self.name.as_c_str())
                .map_err(std::io::Error::from)?;
            Ok(())
        })();
        if let Err(error) = publish {
            if check_named_file(&replacement, &self.directory, &stage).is_ok() {
                unlinkat(&self.directory, stage.as_c_str(), AtFlags::empty())
                    .map_err(std::io::Error::from)?;
            }
            return Err(error);
        }
        // Compaction can move a still-pending Begin owned by another job.
        for slot in self.reservations.values_mut() {
            slot.window_begin = None;
        }
        self.file = replacement;
        self.bytes = kept.len();
        self.image = (kept.len() <= IMAGE_LIMIT).then_some(kept);
        if prefix {
            // only_clean_copies proved one ordered triplet per operation.
            self.events.drain(..expired.len() * 3);
        } else {
            let mut retained = keep.into_iter();
            self.events
                .retain(|event| retained.next().unwrap_or_else(|| !expired.contains(&event.op)));
        }
        for id in expired {
            self.states.remove(id);
            self.last_steps.remove(id);
        }
        Ok(true)
    }

    fn sync_rotation(&mut self) -> Result<(), JournalError> {
        if let Err(error) = self.directory.sync_all() {
            self.poisoned = true;
            return Err(error.into());
        }
        Ok(())
    }
}

impl Journal {
    // Only the unclaimed suffix can be aborted. Fence it together with any
    // unpublished commits, even if validation stops us partway through.
    pub(crate) fn finish_copy_window(
        &mut self,
        mut unclaimed: impl Iterator<Item = OpId>,
    ) -> Result<(), JournalError> {
        self.writable()?;
        let result = unclaimed.try_for_each(|op| {
            let abort = Event::new(
                op,
                EventKind::Abort { reason: "copy window stopped before execution".into() },
            )?;
            self.append_record(abort, true)
        });
        if !self.poisoned {
            self.sync_for_recovery()?;
        }
        result
    }

    /// Write independent normal-copy intents under one writer lock. An empty
    /// queue declines to ordinary admission before writing anything.
    pub(crate) fn begin_copy_window(
        &mut self,
        recent: &[OpId],
        requests: &[(hics_fm_core::Uri, hics_fm_core::Uri, hics_fm_vfs::CopyFileOptions, u64)],
    ) -> Result<std::collections::VecDeque<(OpId, ObjectIdentity)>, JournalError> {
        use std::collections::VecDeque;
        let (expired, contiguous) = self.copy_expiry(recent, requests.len())?;
        if (requests.len() > crate::OperationEngine::COPY_PROBE_FILES
            && (expired.is_empty() || recent.len() != self.limits.operations))
            || !(2..=crate::OperationEngine::COPY_ROTATION_FILES).contains(&requests.len())
            || self.states.len() - expired.len() + requests.len() > self.limits.operations
            || !self.reservations.is_empty()
        {
            return Ok(VecDeque::new());
        }
        // With no outstanding reservations we can check the entire window
        // once. Each independent Begin must also be unique within the buffer.
        let mut records = Vec::with_capacity(requests.len());
        let mut encoded = Vec::new();
        let mut remaining = BTreeMap::new();
        let mut budget = 0usize;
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
            self.validate_after_rotation(&begin, expired.len())?;
            let start = encoded.len();
            serde_json::to_writer(&mut encoded, &begin)
                .map_err(|_| JournalError::Invalid("copy intent"))?;
            encoded.push(b'\n');
            let bytes = encoded.len() - start;
            if bytes > self.limits.record_bytes {
                return Ok(VecDeque::new());
            }
            // Reserve Begin plus another encoded target and terminal allowance.
            let allowance = bytes + 8192;
            let Some(total) = budget.checked_add(bytes + allowance) else {
                return Ok(VecDeque::new());
            };
            let slot = Reservation {
                events: 2,
                bytes: allowance,
                window_begin: Some(self.events.len() - expired.len() * 3 + records.len()),
            };
            if total > self.limits.bytes || remaining.insert(op, slot).is_some() {
                return Ok(VecDeque::new());
            }
            budget = total;
            records.push(begin);
            ids.push_back((op, observed));
        }
        // A planned rotation can only retire complete, settled copy triples.
        if self.events.len() - expired.len() * 3 + records.len() * 3 > self.limits.events {
            return Ok(VecDeque::new());
        }
        if expired.is_empty() {
            if self.bytes.checked_add(budget).is_none_or(|n| n > self.limits.bytes) {
                return Ok(VecDeque::new());
            }
            self.write_records(&encoded, true)?;
        } else if !self.replace_segment(&expired, contiguous, &encoded, budget)? {
            return Ok(VecDeque::new());
        }
        self.reservations = remaining;
        for begin in records {
            self.accept(begin);
        }
        // The new name is visible, so mirror the exact pending intents even
        // on a lost directory sync acknowledgement. Poison before returning
        // an error; no copy may start before both barriers have succeeded.
        if !expired.is_empty() {
            self.sync_rotation()?;
        }
        Ok(ids)
    }
}

// BufRead searches a slice for LF without allocating a line. skip_until
// also counts the final unterminated fragment, which is never a record.
fn record_len(bytes: &[u8]) -> Option<usize> {
    let mut input = bytes;
    let n = std::io::BufRead::skip_until(&mut input, b'\n').ok()?;
    (bytes.get(n.checked_sub(1)?) == Some(&b'\n')).then_some(n)
}

// A window interleaves Begin and completion records. Compact adjacent
// survivors as runs in the verified scratch image. Self.image stays intact
// until publication succeeds, including on malformed or surplus records.
fn retain_lines<'a>(
    image: &mut Vec<u8>,
    records: impl Iterator<Item = (&'a Event, bool)>,
    validate: bool,
) -> Result<(), JournalError> {
    let (mut output, mut run, mut cursor) = (0, 0, 0);
    for (event, retain) in records {
        let len = record_len(image.get(cursor..).ok_or(JournalError::UnsafeFile)?)
            .ok_or(JournalError::UnsafeFile)?;
        if validate
            && serde_json::from_slice::<Event>(
                image.get(cursor..cursor + len).ok_or(JournalError::UnsafeFile)?,
            )
            .as_ref()
            .ok()
                != Some(event)
        {
            return Err(JournalError::UnsafeFile);
        }
        if !retain {
            if run != output && run < cursor {
                image.copy_within(run..cursor, output);
            }
            output += cursor - run;
            run = cursor + len;
        }
        cursor += len;
    }
    if cursor != image.len() {
        return Err(JournalError::UnsafeFile);
    }
    if run != output {
        image.copy_within(run.., output);
    }
    image.truncate(output + (cursor - run));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_vfs::{CopyFileOptions, LocalIdentity};

    #[test]
    fn record_length_requires_a_terminator_at_every_alignment() {
        for offset in 0..64 {
            for length in [0, 1, 15, 16, 31, 32, 63, 64, 255, 4096] {
                let mut bytes = vec![b'x'; offset + length];
                assert_eq!(record_len(&bytes[offset..]), None);
                bytes.extend_from_slice(b"\nsecond\n");
                assert_eq!(record_len(&bytes[offset..]), Some(length + 1));
            }
        }
    }

    #[test]
    fn interleaved_rotation_retains_exact_bytes_for_every_subset()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut events = Vec::new();
        let mut lines = Vec::new();
        for n in 0..8 {
            let event = Event::new(OpId::new()?, EventKind::Abort { reason: "a".repeat(n + 1) })?;
            let mut line = serde_json::to_vec(&event)?;
            line.extend_from_slice(b"  \n");
            events.push(event);
            lines.push(line);
        }
        let raw = lines.concat();
        for mask in 0u16..256 {
            let keep = |i: usize| mask & (1u16 << i) != 0;
            let expected: Vec<u8> = lines
                .iter()
                .enumerate()
                .filter(|(i, _)| keep(*i))
                .flat_map(|(_, v)| v.iter().copied())
                .collect();
            let mut image = raw.clone();
            let ptr = image.as_ptr();
            retain_lines(&mut image, events.iter().enumerate().map(|(i, e)| (e, keep(i))), true)?;
            assert_eq!(image, expected, "wrong retained bytes for mask {mask}");
            assert_eq!(image.as_ptr(), ptr, "reallocated scratch image");
        }
        for mut bad in [
            raw[..raw.len() - 1].to_vec(),
            [raw.as_slice(), b"extra"].concat(),
            lines.iter().rev().flatten().copied().collect(),
        ] {
            assert!(
                retain_lines(&mut bad, events.iter().map(|e| (e, false)), true).is_err(),
                "accepted malformed history"
            );
        }
        Ok(())
    }

    #[test]
    fn rotation_keeps_directory_and_rejects_replaced_leaf() -> Result<(), Box<dyn std::error::Error>>
    {
        let d = tempfile::tempdir()?;
        let root = d.path().join("journal");
        let saved = d.path().join("saved");
        std::fs::create_dir(&root)?;
        let leaf = std::ffi::OsStr::from_bytes(b"undo-\xff");
        let mut log = Journal::open(&root.join(leaf), Limits::default())?;
        let original = log.file.try_clone()?;
        std::fs::rename(&root, &saved)?;
        std::fs::create_dir(&root)?;
        std::fs::write(root.join(leaf), b"other")?;
        let purge = std::collections::BTreeSet::new();
        log.compact(&purge, false)?;
        assert_eq!(std::fs::read(root.join(leaf))?, b"other");
        assert_ne!(original.metadata()?.ino(), log.file.metadata()?.ino());
        assert_eq!(std::fs::metadata(saved.join(leaf))?.ino(), log.file.metadata()?.ino());
        assert!(
            Journal::open_existing(&saved.join(leaf), Limits::default()).is_err(),
            "replacement lost writer lock"
        );
        std::fs::rename(saved.join(leaf), saved.join("moved"))?;
        std::fs::write(saved.join(leaf), b"foreign")?;
        assert!(
            matches!(log.compact(&purge, false), Err(JournalError::UnsafeFile)),
            "rotated a foreign leaf"
        );
        assert_eq!(std::fs::read(saved.join(leaf))?, b"foreign");
        assert_eq!(std::fs::read_dir(&saved)?.count(), 2, "left a staging file");
        Ok(())
    }

    fn window_options() -> CopyFileOptions {
        let mut options = CopyFileOptions::private_data();
        options.expected_source = Some(LocalIdentity {
            device_major: 1,
            device_minor: 2,
            inode: 3,
            mount_id: None,
            birth: None,
        });
        options
    }

    #[test]
    fn window_validation_preserves_per_file_policy_across_compaction()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("undo.jsonl");
        let mut journal = Journal::open(&path, Limits::default())?;
        let mut tolerant = window_options();
        tolerant.preserve_xattrs = true;
        tolerant.allow_metadata_warnings = true;
        let source = Uri::parse("file:///source")?;
        let requests = [
            (source.clone(), Uri::parse("file:///first")?, window_options(), 1),
            (source, Uri::parse("file:///second")?, tolerant, 1),
        ];
        let ids = journal.begin_copy_window(&[], &requests)?;
        assert_eq!(ids.len(), 2);
        let first = ids[0].0;
        let second = ids[1].0;
        for ((op, _), (_, target, _, _)) in ids.into_iter().zip(requests) {
            assert_eq!(journal.window_begin(op).map(|e| e.op), Some(op));
            let step = Event::new(
                op,
                EventKind::StepDone {
                    observed: None,
                    step: 0,
                    created: Some(target.to_string()),
                    tmp: None,
                    unsafe_direct: false,
                },
            )?;
            journal.append(step.clone())?;
            assert!(
                matches!(journal.append(step), Err(JournalError::Invalid(_))),
                "accepted repeated step 0 for copy {op}"
            );
        }
        let warnings =
            Some(crate::MetadataWarnings { xattrs_unsupported: true, ..Default::default() });
        let commit =
            |op, warnings| Event::new(op, EventKind::Commit { warnings, items: 1, bytes: 1 });
        assert!(
            matches!(
                journal.append_window_commit(commit(first, warnings)?),
                Err(JournalError::Invalid(_))
            ),
            "copy {first} accepted a warning without permission"
        );
        // An offset pointing at the tolerant neighbour cannot grant its policy.
        journal.reservations.get_mut(&first).ok_or("missing reservation")?.window_begin = Some(1);
        assert!(
            journal.window_begin(first).is_none(),
            "stale offset for {first} resolved to neighbour {second}"
        );
        assert!(
            matches!(
                journal.append_window_commit(commit(first, warnings)?),
                Err(JournalError::Invalid(_))
            ),
            "fallback borrowed the warning policy of {second}"
        );
        journal.append(commit(first, None)?)?;
        assert!(
            journal.window_begin(first).is_none(),
            "commit left a live Begin index for {first}"
        );
        assert!(
            matches!(journal.append(commit(first, None)?), Err(JournalError::Invalid(_))),
            "accepted a second commit for {first}"
        );
        journal.compact(&std::collections::BTreeSet::from([first]), false)?;
        assert!(
            journal.window_begin(second).is_none(),
            "compaction kept the displaced Begin index for {second}"
        );
        journal.append_window_commit(commit(second, warnings)?)?;
        journal.finish_copy_window(std::iter::empty())?;
        drop(journal);
        let reopened = Journal::open_existing(&path, Limits::default())?;
        assert_eq!(reopened.state(first), None);
        assert_eq!(reopened.state(second), Some(State::Committed));
        Ok(())
    }

    #[test]
    fn rotation_includes_exact_window_intents_and_refuses_foreign_history()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("undo.jsonl");
        let limits = Limits { events: 9, operations: 3, ..Limits::default() };
        let mut journal = Journal::open(&path, limits)?;
        let options = window_options();
        let source = Uri::parse("file:///source")?;
        let requests = [
            (source.clone(), Uri::parse("file:///first")?, options, 1),
            (source.clone(), Uri::parse("file:///second")?, options, 1),
            (source, Uri::parse("file:///third")?, options, 1),
        ];
        let previous = journal.begin_copy_window(&[], &requests)?;
        assert_eq!(previous.len(), 3);
        let mut recent = Vec::new();
        for ((op, _), (_, target, _, _)) in previous.into_iter().zip(&requests) {
            recent.push(op);
            journal.append(Event::new(
                op,
                EventKind::StepDone {
                    observed: None,
                    step: 0,
                    created: Some(target.to_string()),
                    tmp: None,
                    unsafe_direct: false,
                },
            )?)?;
            journal.append(Event::new(
                op,
                EventKind::Commit { warnings: None, items: 1, bytes: 1 },
            )?)?;
        }
        let requests = &requests[..2];
        let old = std::fs::read(&path)?;
        let old_inode = journal.file.metadata()?.ino();
        recent.reverse();
        assert!(journal.begin_copy_window(&recent, requests)?.is_empty(), "evicted unrelated job");
        recent.reverse();
        journal.limits.bytes = 16384;
        assert!(
            journal.begin_copy_window(&recent, requests)?.is_empty(),
            "exceeded terminal budget"
        );
        journal.limits = limits;
        assert_eq!(journal.file.metadata()?.ino(), old_inode);
        assert_eq!(std::fs::read(&path)?, old, "declined windows cannot rotate");
        let group = journal.begin_copy_window(&recent, requests)?;
        assert_eq!(group.len(), 2);
        assert_ne!(journal.file.metadata()?.ino(), old_inode);
        assert_eq!(journal.reservations.len(), 2);
        let contents = std::fs::read(&path)?;
        assert_eq!(journal.image.as_deref(), Some(contents.as_slice()));
        let mut lines = contents.split_inclusive(|byte| *byte == b'\n');
        for retained in old.split_inclusive(|b| *b == b'\n').filter(|line| {
            serde_json::from_slice::<Event>(line).is_ok_and(|event| event.op == recent[2])
        }) {
            assert_eq!(lines.next(), Some(retained), "changed retained copy");
        }
        assert_eq!(lines.count(), 2, "expected exactly two new Begin records");
        let expected_events = journal.events.clone();
        let expected_states = journal.states.clone();
        let expected_steps = journal.last_steps.clone();
        drop(journal);
        let reopened = Journal::open_existing(&path, limits)?;
        assert_eq!(reopened.events, expected_events);
        assert_eq!(reopened.states, expected_states);
        assert_eq!(reopened.last_steps, expected_steps);
        assert_eq!(reopened.state(recent[0]), None);
        assert_eq!(reopened.state(recent[1]), None);
        assert_eq!(reopened.state(recent[2]), Some(State::Committed));
        for (op, _) in group {
            assert_eq!(reopened.state(op), Some(State::Pending));
        }
        Ok(())
    }

    async fn review_rotated_snapshot(
        path: &Path,
        expected: &[OpId],
    ) -> Result<(), Box<dyn std::error::Error>> {
        use crate::{OperationEngine, OperationError};
        use hics_fm_backend_local::LocalBackend;
        use hics_fm_core::DirGeneration;
        use hics_fm_vfs::OpContext;
        use std::sync::Arc;

        let limits = Limits::default();
        let before = std::fs::read(path)?;
        let engine =
            OperationEngine::open_for_recovery(path, Arc::new(LocalBackend), limits).await?;
        engine.checkpoint().await?;
        assert_eq!(std::fs::read(path)?, before, "checkpoint wrote a terminal event");
        let pending = engine.recovery_entries().await?;
        assert_eq!(pending.len(), 256);
        assert!(
            pending.iter().map(|entry| entry.op).eq(expected.iter().copied()),
            "checkpoint changed the order of pending copy IDs"
        );
        assert!(
            pending.iter().all(|entry| entry.completed_steps == 0),
            "checkpoint credited a step before the first publication"
        );

        // Review the last item, beyond the 200-row copy summary, then restart.
        let reviewed = expected[255];
        engine.acknowledge_reviewed(reviewed, OpContext::new(DirGeneration(1))).await?;
        drop(engine);
        assert!(
            matches!(
                OperationEngine::open(path, Arc::new(LocalBackend), limits).await,
                Err(OperationError::RecoveryRequired)
            ),
            "reviewing only {reviewed} unlocked the other 255 pending copies"
        );
        let report = crate::inspect_recovery_file(path, limits)?;
        assert!(report.torn_tail_offset.is_none(), "reviewing {reviewed} left a torn journal tail");
        assert!(
            report.pending.iter().map(|entry| entry.op).eq(expected[..255].iter().copied()),
            "restart lost or reordered pending copies after reviewing {reviewed}"
        );
        Ok(())
    }

    #[tokio::test]
    async fn rotated_copy_group_replays_intents_before_receipts()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("undo.jsonl");
        let snapshot = root.path().join("after-begin.jsonl");
        let limits = Limits::default();
        let mut journal = Journal::open(&path, limits)?;
        let options = window_options();
        let source = Uri::parse("file:///source")?;
        let mut recent = Vec::new();
        let mut offset = 0;
        for count in [64, 64, 64, 64, 64, 64, 64, 64, 256, 256, 136] {
            let mut requests = Vec::new();
            for index in offset..offset + count {
                let target = Uri::parse(&format!("file:///target-{index}"))?;
                requests.push((source.clone(), target, options, 1));
            }
            offset += count;
            if count > 64 {
                let mut mixed = requests.clone();
                mixed[64].2.strict_durability = true;
                let before = std::fs::read(&path)?;
                assert!(
                    journal.begin_copy_window(&recent, &mixed)?.is_empty(),
                    "extended window of {count} accepted strict file 65"
                );
                assert_eq!(std::fs::read(&path)?, before, "strict suffix caused rotation");
            }
            let ids = journal.begin_copy_window(&recent, &requests)?;
            assert_eq!(ids.len(), count);
            if count > 64 {
                std::fs::copy(&path, &snapshot)?;
                let saved = Journal::open_existing(&snapshot, limits)?;
                assert_eq!(saved.states.len(), limits.operations);
                for (id, _) in &ids {
                    assert_eq!(saved.state(*id), Some(State::Pending));
                }
                for id in &recent[..count] {
                    assert_eq!(saved.state(*id), None);
                }
                for id in &recent[count..] {
                    assert_eq!(saved.state(*id), Some(State::Committed));
                }
                drop(saved);
                if count == 256 {
                    let expected: Vec<_> = ids.iter().map(|pair| pair.0).collect();
                    review_rotated_snapshot(&snapshot, &expected).await?;
                }
            }
            for ((op, _), (_, target, _, _)) in ids.iter().copied().zip(requests) {
                assert_eq!(journal.window_begin(op).map(|e| e.op), Some(op));
                journal.append(Event::new(
                    op,
                    EventKind::StepDone {
                        observed: None,
                        step: 0,
                        created: Some(target.to_string()),
                        tmp: None,
                        unsafe_direct: false,
                    },
                )?)?;
                journal.append_window_commit(Event::new(
                    op,
                    EventKind::Commit { warnings: None, items: 1, bytes: 1 },
                )?)?;
                recent.push(op);
                if count > 64 && op == ids[63].0 {
                    // Exercise the sleep barrier on full groups and a surviving
                    // unfenced prefix on the shorter final group.
                    if count == 256 {
                        journal.sync_for_recovery()?;
                    }
                    std::fs::copy(&path, &snapshot)?;
                    let saved = Journal::open_existing(&snapshot, limits)?;
                    let pending = crate::recovery_entries(&saved);
                    assert!(
                        pending.iter().map(|e| e.op).eq(ids.iter().skip(64).map(|p| p.0)),
                        "recovery lost the pending suffix after 64 of {count} copies"
                    );
                    for (i, (id, _)) in ids.iter().enumerate() {
                        let state = if i < 64 { State::Committed } else { State::Pending };
                        assert_eq!(saved.state(*id), Some(state));
                    }
                }
            }
            journal.finish_copy_window(std::iter::empty())?;
            recent.drain(..recent.len().saturating_sub(limits.operations));
        }
        drop(journal);
        let reopened = Journal::open_existing(&path, limits)?;
        assert_eq!(reopened.states.len(), limits.operations);
        for id in recent {
            assert_eq!(reopened.state(id), Some(State::Committed));
        }
        Ok(())
    }

    #[test]
    fn stopped_copy_window_fences_only_unclaimed_files() -> Result<(), Box<dyn std::error::Error>> {
        use rustix::pipe::{PipeFlags, pipe_with};
        for fail in [false, true] {
            let root = tempfile::tempdir()?;
            let path = root.path().join("undo.jsonl");
            let mut journal = Journal::open(&path, Limits::default())?;
            let options = window_options();
            let source = Uri::parse("file:///source")?;
            let requests = [
                (source.clone(), Uri::parse("file:///attempted")?, options, 1),
                (source.clone(), Uri::parse("file:///first")?, options, 1),
                (source, Uri::parse("file:///second")?, options, 1),
            ];
            let ids = journal.begin_copy_window(&[], &requests)?;
            assert_eq!(ids.len(), 3);
            let suffix = ids.iter().skip(1).map(|pair| pair.0);
            if fail {
                // Both writes must precede the first sync, which fails on a pipe.
                let (_reader, writer) = pipe_with(PipeFlags::CLOEXEC | PipeFlags::NONBLOCK)?;
                journal.file = File::from(writer);
                assert!(
                    matches!(journal.finish_copy_window(suffix), Err(JournalError::Io(_))),
                    "final barrier on a pipe must report an I/O failure"
                );
                assert!(
                    matches!(journal.writable(), Err(JournalError::Poisoned)),
                    "writer remained usable after losing the abort barrier"
                );
            } else {
                journal.finish_copy_window(suffix)?;
            }
            assert_eq!(journal.state(ids[0].0), Some(State::Pending));
            assert_eq!(journal.state(ids[2].0), Some(State::Aborted));
            drop(journal);
            let reopened = Journal::open_existing(&path, Limits::default())?;
            assert_eq!(reopened.state(ids[0].0), Some(State::Pending));
            for (id, _) in ids.into_iter().skip(1) {
                let expected = if fail { State::Pending } else { State::Aborted };
                assert_eq!(reopened.state(id), Some(expected));
            }
        }
        Ok(())
    }

    #[test]
    fn copy_window_reserves_whole_group_before_writing() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("undo.jsonl");
        let options = window_options();
        let source = Uri::parse("file:///source")?;
        let requests = [
            (source.clone(), Uri::parse("file:///first")?, options, 1),
            (source, Uri::parse("file:///second")?, options, 1),
        ];
        for limits in [Limits { events: 5, ..Limits::default() }, Limits::new(16384, 8192, 6, 2)] {
            let mut journal = Journal::open(&path, limits)?;
            assert!(
                journal.begin_copy_window(&[], &requests)?.is_empty(),
                "insufficient terminal capacity must decline the entire window"
            );
            assert!(journal.reservations.is_empty(), "decline leaked a reservation");
            assert_eq!(std::fs::metadata(&path)?.len(), 0, "decline wrote a partial intent");
        }
        let limits = Limits { events: 6, operations: 2, ..Limits::default() };
        let mut journal = Journal::open(&path, limits)?;
        let ids = journal.begin_copy_window(&[], &requests)?;
        assert_eq!(ids.len(), 2, "exact event and operation capacity must suffice");
        let raw = std::fs::read(&path)?;
        assert_eq!(journal.image.as_deref(), Some(raw.as_slice()), "rotation image diverged");
        for (event, (id, _)) in journal.events().iter().zip(&ids) {
            assert_eq!(event.op, *id, "intent order differs from queue order");
            let allowance = serde_json::to_vec(event)?.len() + 1 + 8192;
            assert_eq!(
                journal.reservations.get(id).map(|slot| (slot.events, slot.bytes)),
                Some((2, allowance)),
                "Begin must consume only its own encoded line and one slot"
            );
        }
        drop(journal);
        let reopened = Journal::open_existing(&path, limits)?;
        for (op, _) in ids {
            assert_eq!(reopened.state(op), Some(State::Pending), "recovery lost a pending copy");
        }
        Ok(())
    }
}
