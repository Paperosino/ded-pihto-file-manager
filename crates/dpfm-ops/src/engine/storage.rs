//! Non-replayable receipts for storage workers. Never persist a server address,
//! credentials, user-selected names or untrusted protocol error messages.
use super::{Event, EventKind, JournalError, MutationKind, OpId, OperationEngine, OperationError};
use tokio::sync::OwnedSemaphorePermit;

/// Terminal observation at the storage adapter boundary. An unconfirmed request
/// must not be interpreted as proof that a server rolled back a mutation.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub enum StorageOutcome {
    /// Adapter confirmed successful completion.
    Confirmed,
    /// Adapter returned an error, possibly after publication.
    Unconfirmed,
    /// The caller stopped waiting.
    Cancelled,
    /// Protocol deadline expired.
    TimedOut,
}

/// Admission held through terminal journaling. An interrupted begin stays reviewable.
#[must_use]
pub struct StorageAttempt {
    engine: OperationEngine,
    id: OpId,
    _permit: OwnedSemaphorePermit,
    finished: bool,
}

impl Drop for StorageAttempt {
    fn drop(&mut self) {
        if !self.finished {
            self.engine.0.paused.store(true, std::sync::atomic::Ordering::Release);
        }
    }
}

impl OperationEngine {
    /// # Errors: returns an error when the operation fails.
    /// Reserve and sync the intent before polling a storage mutation.
    /// Only stable action labels accepted by the journal are permitted.
    pub async fn begin_storage(&self, action: &str) -> Result<StorageAttempt, OperationError> {
        self.ready()?;
        if !crate::journal::storage_action(action) {
            return Err(JournalError::Invalid("unknown storage mutation").into());
        }
        let permit =
            self.0.running.clone().try_acquire_owned().map_err(|_| OperationError::Busy)?;
        self.ready()?;
        let id = OpId::new()?;
        let begin = Event::new(
            id,
            EventKind::Begin {
                kind: MutationKind::Storage,
                target: action.to_owned(),
                source: None,
                observed: None,
                copy: None,
                mkdir: None,
                create_file: None,
                hardlink: None,
                directory_metadata: None,
                symlink: None,
            },
        )?;
        let engine = self.clone();
        self.journal(move |journal| {
            engine.ready()?;
            journal.reserve(id, 3, 4096)?;
            if let Err(error) = journal.append(begin) {
                journal.release_reservation(id);
                return Err(error.into());
            }
            Ok(StorageAttempt { engine, id, _permit: permit, finished: false })
        })
        .await
    }
}
impl StorageAttempt {
    /// Identifier shared by begin, checkpoint and outcome.
    pub fn id(&self) -> OpId {
        self.id
    }

    /// # Errors: returns an error when the operation fails.
    /// Settle the attempt. A failed transfer ends the attempt without granting
    /// any inverse authority. Protocol-specific recovery still owns remote parts.
    pub async fn finish(mut self, outcome: StorageOutcome) -> Result<(), OperationError> {
        let engine = self.engine.clone();
        engine
            .journal(move |journal| {
                let id = self.id;
                let terminal = match outcome {
                    StorageOutcome::Confirmed => {
                        journal.append(Event::new(
                            id,
                            EventKind::StepDone {
                                step: 0,
                                observed: None,
                                created: None,
                                tmp: None,
                                unsafe_direct: false,
                            },
                        )?)?;
                        EventKind::Commit { items: 1, bytes: 0, warnings: None }
                    },
                    StorageOutcome::Unconfirmed => {
                        EventKind::Abort { reason: "storage.unconfirmed".into() }
                    },
                    StorageOutcome::Cancelled => {
                        EventKind::Abort { reason: "storage.cancelled_unconfirmed".into() }
                    },
                    StorageOutcome::TimedOut => {
                        EventKind::Abort { reason: "storage.timeout_unconfirmed".into() }
                    },
                };
                journal.append(Event::new(id, terminal)?)?;
                self.finished = true;
                drop(self);
                Ok(())
            })
            .await
    }
}
