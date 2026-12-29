//! Capacity for journal.
use super::*;

pub(super) struct Reservation {
    pub(super) events: usize,
    pub(super) bytes: usize,
    // Only the writer that admitted a local copy window knows its Begin offsets.
    pub(super) window_begin: Option<usize>,
}

impl Journal {
    pub(crate) fn fits_trash_selection(&self, count: usize) -> bool {
        count > 1 && count <= self.limits.operations / 2 && count <= self.limits.events / 6
    }

    /// # Errors: returns an error when the operation fails.
    /// Check per-record capacity for a complete streamed intent before writing its header.
    pub(crate) fn check_records(&self, records: &[Event]) -> Result<(), JournalError> {
        for record in records {
            let bytes =
                serde_json::to_vec(record).map_err(|_| JournalError::Invalid("serialization"))?;
            if bytes.len() + 1 > self.limits.record_bytes {
                return Err(JournalError::Capacity);
            }
        }
        Ok(())
    }
    /// # Errors: returns an error when the operation fails.
    /// Reserve terminal-event capacity before mutation. The writer protects this budget
    /// from all other appends until commit/abort. This is not a retention policy.
    pub fn reserve(&mut self, op: OpId, events: usize, bytes: usize) -> Result<(), JournalError> {
        self.reserve_protecting(op, events, bytes, None)
    }
    /// # Errors: returns an error when the operation fails.
    pub(crate) fn reserve_protecting(
        &mut self,
        op: OpId,
        events: usize,
        bytes: usize,
        original: Option<OpId>,
    ) -> Result<(), JournalError> {
        self.writable()?;
        if self.states.contains_key(&op) || self.reservations.contains_key(&op) || events < 2 {
            return Err(JournalError::Invalid("invalid reservation"));
        }
        if events > self.limits.events || bytes > self.limits.bytes {
            return Err(JournalError::Capacity);
        }
        self.retain_history(original)?;
        self.space(op, events, bytes, true)?;
        self.reservations.insert(op, Reservation { events, bytes, window_begin: None });
        Ok(())
    }
    /// Release unused admission only when no operation is pending.
    pub fn release_reservation(&mut self, op: OpId) {
        if self.state(op) != Some(State::Pending) {
            self.reservations.remove(&op);
        }
    }
    /// # Errors: returns an error when the operation fails.
    /// Flush a pending recovery boundary without claiming commit or rollback.
    pub fn sync_for_recovery(&mut self) -> Result<(), JournalError> {
        self.writable()?;
        if let Err(error) = self.file.sync_all() {
            self.poisoned = true;
            return Err(error.into());
        }
        Ok(())
    }
    pub(super) fn writable(&self) -> Result<(), JournalError> {
        if self.read_only {
            return Err(JournalError::ReadOnly);
        }
        if self.poisoned {
            return Err(JournalError::Poisoned);
        }
        if self.tail_offset.is_some() {
            return Err(JournalError::TornTail);
        }
        Ok(())
    }
    pub(super) fn space(
        &self,
        own: OpId,
        events: usize,
        bytes: usize,
        new_op: bool,
    ) -> Result<(), JournalError> {
        let (mut event_total, mut byte_total, mut op_total) =
            (self.events.len(), self.bytes, self.states.len());
        for (id, slot) in &self.reservations {
            if *id == own {
                continue;
            }
            event_total = event_total.checked_add(slot.events).ok_or(JournalError::Capacity)?;
            byte_total = byte_total.checked_add(slot.bytes).ok_or(JournalError::Capacity)?;
            if !self.states.contains_key(id) {
                op_total += 1;
            }
        }
        if event_total.checked_add(events).is_none_or(|n| n > self.limits.events)
            || byte_total.checked_add(bytes).is_none_or(|n| n > self.limits.bytes)
            || op_total + usize::from(new_op) > self.limits.operations
        {
            return Err(JournalError::Capacity);
        }
        Ok(())
    }
}
