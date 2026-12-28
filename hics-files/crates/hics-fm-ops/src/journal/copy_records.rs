//! Prepare a bounded Undo group once and reuse the exact bytes for publication.
use super::*;

impl Journal {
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
