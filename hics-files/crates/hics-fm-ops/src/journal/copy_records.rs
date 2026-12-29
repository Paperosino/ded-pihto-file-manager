//! Encode copy receipts and bounded Undo groups for journal publication.
use super::*;

impl Journal {
    // No fence separates a staged window step and its unpublished commit.
    // Keep both LF terminators: a short write can still leave a complete step.
    pub(crate) fn append_window_receipt(
        &mut self,
        step: Event,
        commit: Result<Event, JournalError>,
    ) -> Result<(), JournalError> {
        self.writable()?;
        let end = match commit {
            Ok(event) => event,
            Err(error) => {
                self.append(step)?;
                return Err(error);
            },
        };
        let Some(mut bytes) = self.window_receipt_bytes(&step, &end) else {
            // Preserve the checked prefix even if the commit is rejected.
            self.append(step)?;
            return self.append_window_commit(end);
        };
        self.write_records(&bytes, false)?;
        // Keep only the common allocation. Oversized paths must not inflate an idle journal.
        if bytes.capacity() <= 4096 {
            bytes.clear();
            self.receipt_buffer = bytes;
        }
        #[cfg(test)]
        {
            self.paired_receipts += 1;
        }
        self.reservations.remove(&step.op);
        self.accept(step);
        self.accept(end);
        Ok(())
    }

    fn window_receipt_bytes(&mut self, step: &Event, end: &Event) -> Option<Vec<u8>> {
        let slot = self.reservations.get(&step.op)?;
        if slot.events != 2
            || self.window_begin(step.op).is_none()
            || step.op != end.op
            || !matches!(step.kind, EventKind::StepDone { step: 0, unsafe_direct: false, .. })
            || !matches!(end.kind, EventKind::Commit { items: 1, .. })
            || self.events.len() + 2 > self.limits.events
        {
            return None;
        }
        // For a reserved v1 CopyFile both validators use the same unique
        // Begin. A step updates last_steps but leaves the operation Pending.
        if step.v != 1 || end.v != 1 || step.retirement.is_some() || end.retirement.is_some() {
            return None;
        }
        self.validate(step).ok()?;
        self.validate(end).ok()?;
        let mut bytes = std::mem::take(&mut self.receipt_buffer);
        bytes.reserve_exact(512);
        for event in [step, end] {
            let start = bytes.len();
            serde_json::to_writer(&mut bytes, event).ok()?;
            bytes.push(b'\n');
            if bytes.len() - start > self.limits.record_bytes || bytes.len() > slot.bytes {
                return None;
            }
        }
        Some(bytes)
    }

    /// # Errors: returns an error when the operation fails.
    pub(crate) fn append_copy(
        &mut self,
        op: OpId,
        entries: Vec<CopyBatchEntry>,
    ) -> Result<(), JournalError> {
        self.writable()?;
        if self.reservations.contains_key(&op) {
            return Err(JournalError::Invalid("copy group reused a reserved operation"));
        }
        let events = crate::journal_copy_batch::split(op, entries, self.limits.record_bytes)?;
        // Preflight every serialized line before writing even the first part.
        // Retain offsets into one buffer instead of re-encoding each event for
        // the size check, whole-group reservation and individual append.
        let mut bytes = Vec::new();
        let mut ends = Vec::with_capacity(events.len());
        let available = self.limits.bytes.saturating_sub(self.bytes);
        for event in &events {
            let start = bytes.len();
            serde_json::to_writer(&mut bytes, event).map_err(|_| JournalError::Capacity)?;
            bytes.push(b'\n');
            if bytes.len() > available || bytes.len() - start > self.limits.record_bytes {
                return Err(JournalError::Capacity);
            }
            ends.push(bytes.len());
        }
        self.space(op, events.len(), bytes.len(), false)?;
        let mut start = 0;
        for (event, end) in events.into_iter().zip(ends) {
            // Validate against the newly accepted prefix, as on JSONL replay.
            self.validate(&event)?;
            self.write_checked(event, &bytes[start..end], false)?;
            start = end;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_vfs::LocalIdentity;

    #[test]
    fn window_receipt_keeps_replay_boundaries() -> Result<(), Box<dyn std::error::Error>> {
        use hics_fm_core::Uri;
        use hics_fm_vfs::CopyFileOptions;

        let root = tempfile::tempdir()?;
        let path = root.path().join("undo.jsonl");
        let mut journal = Journal::open(&path, Limits::default())?;
        let mut options = CopyFileOptions::private_data();
        options.expected_source = Some(LocalIdentity {
            device_major: 1,
            device_minor: 2,
            inode: 3,
            mount_id: None,
            birth: None,
        });
        let source = Uri::parse("file:///source")?;
        let requests = [
            (source.clone(), Uri::parse("file:///first")?, options, 1),
            (source, Uri::parse("file:///second")?, options, 1),
        ];
        let ids = journal.begin_copy_window(&[], &requests)?;
        assert_eq!(ids.len(), 2, "fixture did not reserve a normal copy window");
        let first = ids[0].0;
        let second = ids[1].0;
        let step = |op, target: &Uri| {
            Event::new(
                op,
                EventKind::StepDone {
                    observed: None,
                    step: 0,
                    created: Some(target.to_string()),
                    tmp: None,
                    unsafe_direct: false,
                },
            )
        };
        let done = step(first, &requests[0].1)?;
        let end = Event::new(first, EventKind::Commit { warnings: None, items: 1, bytes: 1 })?;
        let mut bytes = std::fs::read(&path)?;
        let start = bytes.len();
        serde_json::to_writer(&mut bytes, &done)?;
        bytes.push(b'\n');
        let split = bytes.len();
        serde_json::to_writer(&mut bytes, &end)?;
        bytes.push(b'\n');
        assert_eq!(
            journal.window_receipt_bytes(&done, &end).as_deref(),
            Some(&bytes[start..]),
            "window did not encode both original JSONL lines together"
        );
        journal.append_window_receipt(done, Ok(end))?;
        assert!(journal.receipt_buffer.is_empty(), "receipt retained a serialized prefix");
        let allocation = journal.receipt_buffer.as_ptr();
        let next = step(second, &requests[1].1)?;
        let commit = Event::new(second, EventKind::Commit { warnings: None, items: 1, bytes: 1 })?;
        let encoded = journal.window_receipt_bytes(&next, &commit).ok_or("missing receipt")?;
        assert_eq!(encoded.as_ptr(), allocation, "second receipt allocated a new buffer");
        assert_eq!(
            encoded,
            format!("{}\n{}\n", serde_json::to_string(&next)?, serde_json::to_string(&commit)?)
                .as_bytes(),
            "second receipt contains stale bytes"
        );
        assert_eq!(std::fs::read(&path)?, bytes, "combined write changed receipt bytes");
        assert!(!journal.reservations.contains_key(&first), "commit retained its reservation");
        let snapshot = root.path().join("snapshot");
        for cut in [start, split - 1, split, bytes.len() - 1, bytes.len()] {
            std::fs::copy(&path, &snapshot)?;
            std::fs::OpenOptions::new().write(true).open(&snapshot)?.set_len(cut as u64)?;
            let replay = Journal::open_existing(&snapshot, Limits::default())?;
            let expected = if cut == bytes.len() { State::Committed } else { State::Pending };
            assert_eq!(replay.state(first), Some(expected), "wrong receipt at byte {cut}");
            assert_eq!(replay.last_steps.contains_key(&first), cut >= split, "step at byte {cut}");
            assert_eq!(replay.state(second), Some(State::Pending), "neighbour changed at {cut}");
        }
        let warnings =
            Some(crate::MetadataWarnings { xattrs_unsupported: true, ..Default::default() });
        let rejected = Event::new(second, EventKind::Commit { warnings, items: 1, bytes: 1 })?;
        assert!(
            matches!(
                journal.append_window_receipt(step(second, &requests[1].1)?, Ok(rejected)),
                Err(JournalError::Invalid(_))
            ),
            "forbidden metadata warning passed paired validation"
        );
        journal.sync_for_recovery()?;
        drop(journal);
        let replay = Journal::open_existing(&path, Limits::default())?;
        assert_eq!(replay.state(second), Some(State::Pending), "rejected commit became durable");
        assert_eq!(replay.last_steps.get(&second), Some(&0), "rejected commit lost its step");
        Ok(())
    }

    fn batch() -> Vec<CopyBatchEntry> {
        (1..=64)
            .map(|inode| CopyBatchEntry {
                target: format!("file:///folder/escaped%20name%23{inode}"),
                identity: LocalIdentity {
                    device_major: 1,
                    device_minor: 2,
                    inode,
                    mount_id: Some(23),
                    birth: Some((101, 202)),
                }
                .into(),
            })
            .collect()
    }

    #[test]
    fn multipart_undo_rejects_excess_before_first_write() -> Result<(), Box<dyn std::error::Error>>
    {
        let root = tempfile::tempdir()?;
        let path = root.path().join("journal");
        let mut journal = Journal::open(&path, Limits::default())?;
        let template = batch().pop().ok_or("missing entry")?;
        let entries = (0..10_001)
            .map(|n| CopyBatchEntry { target: format!("file:///unique/{n}"), ..template.clone() })
            .collect();
        assert!(
            matches!(
                journal.append_copy(OpId::new()?, entries),
                Err(JournalError::Invalid("copy batch requires 1..10000 entries"))
            ),
            "The journal must reject copy batches larger than 10000 entries with a size error"
        );
        assert!(
            journal.events().is_empty(),
            "An oversized copy batch must leave the journal empty"
        );
        assert_eq!(std::fs::metadata(path)?.len(), 0);
        Ok(())
    }

    #[test]
    fn multipart_undo_preflights_every_line_and_replays_exact_bytes()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("undo.jsonl");
        let limits = Limits { record_bytes: 1024, ..Limits::default() };
        let mut journal = Journal::open(&path, limits)?;
        let group = batch();
        let mut duplicate = group.clone();
        let first = duplicate.first().ok_or("missing first entry")?.target.clone();
        duplicate.last_mut().ok_or("missing final entry")?.target = first;
        assert!(
            matches!(journal.append_copy(OpId::new()?, duplicate), Err(JournalError::Invalid(_))),
            "a duplicate in the last part must not leave an incomplete group"
        );
        let mut oversized = group.clone();
        oversized.last_mut().ok_or("missing final entry")?.target.push_str(&"a".repeat(1024));
        assert!(
            matches!(journal.append_copy(OpId::new()?, oversized), Err(JournalError::Capacity)),
            "a single oversized tail entry must reject the entire group"
        );
        assert_eq!(std::fs::metadata(&path)?.len(), 0, "preflight leaked a partial group");
        let id = OpId::new()?;
        journal.append_copy(id, group.clone())?;
        assert!(journal.events().len() > 1, "fixture must exercise multiple records");
        let mut expected = Vec::new();
        for event in journal.events() {
            serde_json::to_writer(&mut expected, event)?;
            expected.push(b'\n');
        }
        assert_eq!(std::fs::read(&path)?, expected, "on-disk group differs from accepted events");
        drop(journal);
        let reopened = Journal::open_existing(&path, limits)?;
        assert_eq!(reopened.last_copy_batch()?, Some((id, group)));
        Ok(())
    }
}
