//! Event validation for journal.
use super::*;

impl Journal {
    pub(super) fn window_begin(&self, op: OpId) -> Option<&Event> {
        let index = self.reservations.get(&op)?.window_begin?;
        self.events.get(index).filter(|e| {
            e.op == op
                && e.v == 1
                && e.retirement.is_none()
                && matches!(e.kind, EventKind::Begin { kind: MutationKind::CopyFile, .. })
        })
    }

    // Only live CopyFile reservations can supply a unique, checked Begin.
    // Its fields determine permissions, archive evidence and warning policy.
    // State and step ordering are still checked against states and last_steps.
    fn validation_inputs(&self, event: &Event) -> &[Event] {
        if event.v == 1
            && event.retirement.is_none()
            && matches!(event.kind, EventKind::StepDone { .. } | EventKind::Commit { .. })
        {
            if let Some(begin) = self.window_begin(event.op) {
                return std::slice::from_ref(begin);
            }
        }
        self.validation_history(event)
    }

    // A copy window writes all Begins before its first Step. A unique
    // accepted Begin still starts the complete history of that op, including
    // after replay and rotation. Keep the whole suffix, not just the adjacent
    // step. Retirement and rename batch validation may refer to other ops.
    pub(super) fn validation_history(&self, event: &Event) -> &[Event] {
        let all = self.events.as_slice();
        if event.v != 1 || event.retirement.is_some() {
            return all;
        }
        match event.kind {
            EventKind::Begin { kind: MutationKind::CopyFile, .. }
                if !self.states.contains_key(&event.op) =>
            {
                &[]
            },
            EventKind::StepDone { .. } | EventKind::Commit { .. } => {
                let first = all.iter().rposition(|e| {
                    e.op == event.op
                        && e.v == 1
                        && e.retirement.is_none()
                        && matches!(e.kind, EventKind::Begin { kind: MutationKind::CopyFile, .. })
                });
                first.and_then(|index| all.get(index..)).unwrap_or(all)
            },
            _ => all,
        }
    }

    pub(super) fn validate(&self, event: &Event) -> Result<(), JournalError> {
        self.validate_after_rotation(event, 0)
    }

    // Only the prechecked, complete triples removed by this same atomic
    // replacement free slots. Identity checks still see the entire history.
    pub(super) fn validate_after_rotation(
        &self,
        event: &Event,
        retired: usize,
    ) -> Result<(), JournalError> {
        if retired != 0
            && !matches!(event.kind, EventKind::Begin { kind: MutationKind::CopyFile, .. })
        {
            return Err(JournalError::Invalid("rotation requires a copy intent"));
        }
        let history = self.validation_inputs(event);
        validation::copy_and_archive_event_valid(history, event)?;
        if let Some([root, member]) = event.trash_chain {
            let valid = match &event.kind {
                EventKind::Begin { kind: MutationKind::Trash, source: Some(source), target, .. }
                    if source == target => {
                        if event.op == root {
                            member == root
                        } else {
                            self.events.last().is_some_and(|last| last.op == member)
                                && self.committed_trash_link(member, root).is_some()
                        }
                    },
                EventKind::Begin { kind: MutationKind::RestoreTrash, source: Some(from), target, observed: Some(id), .. } => {
                    self.trash_cursor() == Some(member)
                        && self.committed_trash_link(member, root).is_some()
                        && self.events.iter().rev().filter(|e| e.op == member).any(|e| matches!(
                            &e.kind, EventKind::Begin {source: Some(source), observed: Some(before), ..}
                                if source == target && id == before))
                        && self.events.iter().rev().filter(|e| e.op == member).any(|e| matches!(
                            &e.kind, EventKind::StepDone {created: Some(path), ..} if path == from))
                },
                _ => false,
            };
            if !valid || event.v != 1 || event.retirement.is_some() {
                return Err(JournalError::Invalid("invalid trash selection link"));
            }
        }
        if event.permission_modes.is_some_and(|bits| bits.iter().any(|b| *b > 0o7777)) {
            return Err(JournalError::Invalid("invalid permission bits"));
        }
        match &event.kind {
            EventKind::Begin {
                kind: MutationKind::Permissions, source, target, observed, ..
            } if source.as_ref() == Some(target)
                && observed.is_some()
                && event.permission_modes.is_some() => {},
            EventKind::Begin { kind: MutationKind::Permissions, .. } => {
                return Err(JournalError::Invalid("missing permission intent"));
            },
            EventKind::StepDone { observed, created, step, tmp, unsafe_direct } => {
                let intent = history
                    .iter()
                    .rev()
                    .find(|e| e.op == event.op && matches!(e.kind, EventKind::Begin { .. }))
                    .and_then(|e| match e.kind {
                        EventKind::Begin { observed: original, .. } => {
                            e.permission_modes.map(|[_, mode]| (mode, original))
                        },
                        _ => None,
                    });
                if intent.is_some_and(|(_, original)| original != *observed)
                    || intent.map(|m| m.0) != event.permission_modes.map(|[mode, _]| mode)
                    || intent.is_some()
                        && (created.is_some()
                            || *step != 0
                            || tmp.is_some()
                            || *unsafe_direct
                            || observed.is_none())
                {
                    return Err(JournalError::Invalid("permission receipt mismatch"));
                }
            },
            _ if event.permission_modes.is_some() => {
                return Err(JournalError::Invalid("unexpected permissions"));
            },
            _ => {},
        }
        if let Some(anchors) = &event.trash_anchors {
            if anchors
                .iter()
                .any(|a| a.inode == 0 || a.birth.is_some_and(|(_, ns)| ns >= 1_000_000_000))
                || !matches!(
                    &event.kind,
                    EventKind::StepDone {
                        observed: Some(_),
                        created: Some(_),
                        step: 0,
                        tmp: None,
                        unsafe_direct: false
                    }
                )
                || !self.events.iter().rev().any(|e| {
                    e.op == event.op
                        && matches!(e.kind, EventKind::Begin { kind: MutationKind::Trash, .. })
                })
            {
                return Err(JournalError::Invalid("invalid trash anchors"));
            }
        }
        match (&event.kind, &event.exchange) {
            (
                EventKind::Begin {
                    kind: MutationKind::Exchange,
                    source: Some(source),
                    target,
                    observed: Some(new),
                    ..
                },
                Some(anchors),
            ) if event.v == 1
                && event.retirement.is_none()
                && source != target
                && new.inode != 0
                && *new != anchors[0]
                && anchors.iter().all(|id| {
                    id.inode != 0 && id.birth.is_none_or(|(_, ns)| ns < 1_000_000_000)
                }) => {},
            (EventKind::Begin { kind: MutationKind::Exchange, .. }, _) | (_, Some(_)) => {
                return Err(JournalError::Invalid("invalid exchange anchors"));
            },
            _ => {},
        }
        if let Some(parents) = &event.move_parents {
            if event.v != 1
                || event.retirement.is_some()
                || parents.iter().any(|id| id.inode == 0)
                || !matches!(&event.kind,EventKind::Begin{kind:MutationKind::Rename,source:Some(source),target,observed:Some(_),..} if source!=target)
            {
                return Err(JournalError::Invalid("invalid move anchors"));
            }
        }
        crate::journal_copy_batch::valid(event, self.limits.record_bytes)?;
        let text_fields = match &event.kind {
            EventKind::BatchBegin { .. }
            | EventKind::BatchPlan { .. }
            | EventKind::BatchReady
            | EventKind::BatchRolledBack
            | EventKind::CopyPart { .. }
            | EventKind::CopyBatch { .. } => [event.ts.as_str(), "", ""],
            EventKind::Begin { source, target, .. } => {
                [event.ts.as_str(), source.as_deref().unwrap_or(""), target.as_str()]
            },
            EventKind::StepDone { created, tmp, .. } => {
                [event.ts.as_str(), created.as_deref().unwrap_or(""), tmp.as_deref().unwrap_or("")]
            },
            EventKind::Abort { reason } => [event.ts.as_str(), reason.as_str(), ""],
            EventKind::Commit { .. } | EventKind::Reviewed => [event.ts.as_str(), "", ""],
        };
        if text_fields
            .into_iter()
            .try_fold(0_usize, |sum, text| sum.checked_add(text.len()))
            .is_none_or(|bytes| bytes > self.limits.record_bytes)
        {
            return Err(JournalError::Capacity);
        }
        let batch = history
            .iter()
            .find(|e| e.op == event.op && matches!(e.kind, EventKind::BatchBegin { .. }));
        let ready =
            history.iter().any(|e| e.op == event.op && matches!(e.kind, EventKind::BatchReady));
        if batch.is_some() && matches!(event.kind, EventKind::Abort { .. }) {
            return Err(JournalError::Invalid("batch requires typed verified rollback or review"));
        }
        if (event.v == 3 && !matches!(event.kind, EventKind::BatchBegin { .. }) && batch.is_none())
            || (batch.is_some()
                && matches!(event.kind, EventKind::StepDone { .. } | EventKind::Commit { .. })
                && (event.v != 3 || !ready))
        {
            return Err(JournalError::Invalid("batch not ready or wrong version"));
        }
        if let (Some(begin), EventKind::Commit { items, .. }) = (batch, &event.kind) {
            if let EventKind::BatchBegin { count, .. } = begin.kind {
                let steps = self
                    .events
                    .iter()
                    .filter(|e| e.op == event.op && matches!(e.kind, EventKind::StepDone { .. }))
                    .count() as u64;
                if *items != count || steps != count * 2 {
                    return Err(JournalError::Invalid("incomplete batch commit"));
                }
            }
        }
        if !crate::journal_retirement::retirement_event_valid(history, event) || event.op.0.is_nil()
        {
            return Err(JournalError::Invalid(
                "unknown version, invalid retirement intent or nil ID",
            ));
        }
        if self.events.len() - retired * 3 >= self.limits.events {
            return Err(JournalError::Capacity);
        }
        let uri = |text: &str| {
            Uri::parse(text).map(|_| ()).map_err(|_| JournalError::Invalid("invalid local URI"))
        };
        match &event.kind {
            EventKind::BatchBegin { count, undo_of, folder_of } => {
                if let Some(id) = folder_of {
                    if undo_of.is_some()
                        || self.events.last().is_none_or(|e| e.op != *id)
                        || self.state(*id) != Some(State::Committed)
                        || !self.events.iter().any(|e| {
                            e.op == *id
                                && matches!(
                                    e.kind,
                                    EventKind::Begin {
                                        kind: MutationKind::Mkdir,
                                        mkdir: Some(_),
                                        ..
                                    }
                                )
                        })
                    {
                        return Err(JournalError::Invalid("missing checked group directory"));
                    }
                }
                if *count == 0 || *count > 10_000 || self.states.contains_key(&event.op) {
                    return Err(JournalError::Invalid("invalid batch begin"));
                }
                if self.states.len() >= self.limits.operations {
                    return Err(JournalError::Capacity);
                }
                if let Some(original) = undo_of {
                    if self.state(*original) != Some(State::Committed)
                        || !self.events.iter().any(|e| e.op == *original && matches!(e.kind, EventKind::BatchBegin { .. }))
                        || self.events.iter().any(|e| matches!(e.kind, EventKind::BatchBegin { undo_of: Some(id), .. } if id == *original) && self.state(e.op) != Some(State::RolledBack)) {
                        return Err(JournalError::Invalid("batch undo unavailable"));
                    }
                }
            },
            EventKind::BatchPlan { index, entry } => {
                if let Some(id) = self.folder_creation(event.op) {
                    self.validate_folder_pair(id, entry)?;
                }
                let count = self.events.iter().find_map(|e| {
                    if e.op == event.op {
                        if let EventKind::BatchBegin { count, .. } = e.kind {
                            Some(count)
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                });
                let planned = self
                    .events
                    .iter()
                    .filter(|e| e.op == event.op && matches!(e.kind, EventKind::BatchPlan { .. }))
                    .count() as u64;
                if self.events.iter().any(|e| e.op == event.op && matches!(&e.kind, EventKind::BatchPlan { entry: previous, .. } if previous.source == entry.source || previous.target == entry.target || previous.staging == entry.source || previous.staging == entry.target || entry.staging == previous.source || entry.staging == previous.target)) {
                    return Err(JournalError::Invalid("duplicate or overlapping batch names"));
                }
                if self.state(event.op) != Some(State::Pending)
                    || count.is_none_or(|n| *index >= n)
                    || *index != planned
                    || self
                        .events
                        .iter()
                        .any(|e| e.op == event.op && matches!(e.kind, EventKind::BatchReady))
                    || !entry.valid(event.op, *index)
                {
                    return Err(JournalError::Invalid("invalid batch plan"));
                }
            },
            EventKind::BatchReady => {
                let count = self.events.iter().find_map(|e| {
                    if e.op == event.op {
                        if let EventKind::BatchBegin { count, .. } = e.kind {
                            Some(count)
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                });
                if count
                    != Some(
                        self.events
                            .iter()
                            .filter(|e| {
                                e.op == event.op && matches!(e.kind, EventKind::BatchPlan { .. })
                            })
                            .count() as u64,
                    )
                    || self.state(event.op) != Some(State::Pending)
                    || self
                        .events
                        .iter()
                        .any(|e| e.op == event.op && matches!(e.kind, EventKind::BatchReady))
                {
                    return Err(JournalError::Invalid("incomplete batch plan"));
                }
            },
            EventKind::BatchRolledBack => {
                if !ready
                    || self.state(event.op) != Some(State::Pending)
                    || !self
                        .events
                        .iter()
                        .any(|e| e.op == event.op && matches!(e.kind, EventKind::BatchBegin { .. }))
                {
                    return Err(JournalError::Invalid("rollback outside batch"));
                }
            },
            EventKind::Begin {
                kind,
                source,
                target,
                copy,
                mkdir,
                create_file,
                hardlink,
                observed,
                directory_metadata,
                symlink,
            } => {
                if *kind == MutationKind::BatchRename {
                    return Err(JournalError::Invalid(
                        "batch requires streamed version-three header",
                    ));
                }
                if self.states.contains_key(&event.op) {
                    return Err(JournalError::Invalid("duplicate begin"));
                }
                if self.states.len() - retired >= self.limits.operations {
                    return Err(JournalError::Capacity);
                }
                if !matches!(
                    kind,
                    MutationKind::Mkdir | MutationKind::CreateFile | MutationKind::Storage
                ) != source.is_some()
                {
                    return Err(JournalError::Invalid("source/kind mismatch"));
                }
                if matches!(kind, MutationKind::Trash | MutationKind::RestoreTrash)
                    && (observed.is_none()
                        || (*kind == MutationKind::Trash) != (source.as_ref() == Some(target)))
                {
                    return Err(JournalError::Invalid("invalid trash operation intent"));
                }
                if matches!(
                    kind,
                    MutationKind::DeletePermanent | MutationKind::UserMetadata | MutationKind::Acl
                ) && (source.as_ref() != Some(target)
                    || !observed
                        .is_some_and(|id| id.birth.is_none_or(|(_, ns)| ns < 1_000_000_000)))
                {
                    return Err(JournalError::Invalid(
                        "in-place operation needs one observed leaf",
                    ));
                }
                if (*kind == MutationKind::CopyFile) != copy.is_some() {
                    return Err(JournalError::Invalid("copy policy/kind mismatch"));
                }
                if (*kind == MutationKind::CopySymlink) != symlink.is_some() {
                    return Err(JournalError::Invalid("symlink policy/kind mismatch"));
                }
                if let Some(policy) = symlink {
                    if !policy.valid()
                        || observed.is_none()
                        || observed
                            .is_some_and(|id| id.birth.is_some_and(|(_, ns)| ns >= 1_000_000_000))
                    {
                        return Err(JournalError::Invalid(
                            "invalid symlink metadata/source policy",
                        ));
                    }
                }
                if (*kind == MutationKind::DirectoryMetadata) != directory_metadata.is_some() {
                    return Err(JournalError::Invalid("directory metadata policy/kind mismatch"));
                }
                if let Some(policy) = directory_metadata {
                    if !policy.valid()
                        || observed.is_none()
                        || observed
                            .is_some_and(|id| id.birth.is_some_and(|(_, ns)| ns >= 1_000_000_000))
                    {
                        return Err(JournalError::Invalid(
                            "invalid directory metadata policy/source observation",
                        ));
                    }
                }
                if (*kind == MutationKind::Hardlink) != hardlink.is_some() {
                    return Err(JournalError::Invalid("hardlink policy/kind mismatch"));
                }
                if let Some(policy) = hardlink {
                    if observed.is_none()
                        || !policy.strict_durability
                        || policy
                            .expected_parent
                            .birth
                            .is_some_and(|(_, nsec)| nsec >= 1_000_000_000)
                        || observed.is_some_and(|id| {
                            id.birth.is_some_and(|(_, nsec)| nsec >= 1_000_000_000)
                        })
                    {
                        return Err(JournalError::Invalid(
                            "invalid hardlink identity/durability policy",
                        ));
                    }
                }
                if (*kind == MutationKind::CreateFile) != create_file.is_some() {
                    return Err(JournalError::Invalid("create_file policy/kind mismatch"));
                }
                if let Some(policy) = create_file {
                    if policy.mode & !0o777 != 0
                        || !policy.strict_durability
                        || observed.is_some()
                        || policy.expected_parent.birth.is_some_and(|(_, ns)| ns >= 1_000_000_000)
                    {
                        return Err(JournalError::Invalid("invalid create_file policy"));
                    }
                }
                if let Some(policy) = mkdir {
                    if *kind != MutationKind::Mkdir
                        || policy.mode & !0o777 != 0
                        || !policy.strict_durability
                        || policy
                            .expected_parent
                            .birth
                            .is_some_and(|(_, nsec)| nsec >= 1_000_000_000)
                    {
                        return Err(JournalError::Invalid(
                            "mkdir policy/kind mismatch or invalid policy",
                        ));
                    }
                }
                if let Some(source) = source {
                    uri(source)?;
                }
                if *kind == MutationKind::Storage {
                    if observed.is_some() || !storage_action(target) {
                        return Err(JournalError::Invalid("invalid storage intent"));
                    }
                } else {
                    uri(target)?;
                }
            },
            EventKind::Reviewed => {
                if !self.unresolved().any(|id| id == event.op) {
                    return Err(JournalError::Invalid(
                        "only unresolved operations can be reviewed",
                    ));
                }
            },
            EventKind::CopyPart { index, count, .. } => {
                crate::journal_copy_batch::check_part(self, event, *index, *count)?;
            },
            EventKind::CopyBatch { .. } => {
                if self.states.contains_key(&event.op)
                    || self.events.iter().any(|e| e.op == event.op)
                {
                    return Err(JournalError::Invalid("copy batch outside its own operation"));
                }
            },
            kind => {
                if self.state(event.op) != Some(State::Pending) {
                    return Err(JournalError::Invalid("event outside pending operation"));
                }
                if self.pending_storage.contains(&event.op) {
                    let applied = self.last_steps.contains_key(&event.op);
                    match kind {
                        EventKind::StepDone {
                            observed: None,
                            step: 0,
                            created: None,
                            tmp: None,
                            unsafe_direct: false,
                        } if !applied => {},
                        EventKind::Commit { items: 1, bytes: 0, warnings: None } if applied => {},
                        EventKind::Abort { reason }
                            if !applied
                                && matches!(
                                    reason.as_str(),
                                    "storage.unconfirmed"
                                        | "storage.cancelled_unconfirmed"
                                        | "storage.timeout_unconfirmed"
                                ) => {},
                        _ => return Err(JournalError::Invalid("invalid storage transition")),
                    }
                }
                if let Some(expected) = self.pending_annotations.get(&event.op) {
                    let applied = self.last_steps.contains_key(&event.op);
                    match kind {
                        EventKind::StepDone {
                            observed: Some(id),
                            step: 0,
                            created: None,
                            tmp: None,
                            unsafe_direct: false,
                        } if !applied && id == expected => {},
                        EventKind::Commit { items: 1, bytes: 0, warnings: None } if applied => {},
                        EventKind::Abort { .. } if !applied => {},
                        _ => return Err(JournalError::Invalid("invalid annotation transition")),
                    }
                }
                if let EventKind::Commit { warnings: Some(warnings), .. } = kind {
                    let policy = history.iter().find_map(|previous| {
                        if previous.op == event.op {
                            if let EventKind::Begin { copy, directory_metadata, symlink, .. } =
                                &previous.kind
                            {
                                return Some(
                                    copy.is_some_and(|policy| {
                                        policy.allow_metadata_warnings && policy.preserve_xattrs
                                    }) || directory_metadata.as_ref().is_some_and(|policy| {
                                        policy.allow_metadata_warnings && policy.preserve_xattrs
                                    }) || symlink.as_ref().is_some_and(|policy| {
                                        policy.allow_metadata_warnings && policy.preserve_xattrs
                                    }),
                                );
                            }
                        }
                        None
                    });
                    if warnings.is_empty() || policy != Some(true) {
                        return Err(JournalError::Invalid(
                            "warnings require an explicit copy metadata-loss policy",
                        ));
                    }
                }
                if let EventKind::StepDone { step, created, tmp, .. } = kind {
                    if self.last_steps.get(&event.op).is_some_and(|previous| step <= previous) {
                        return Err(JournalError::Invalid("non-increasing step number"));
                    }
                    if let Some(created) = created {
                        uri(created)?;
                    }
                    if let Some(tmp) = tmp {
                        uri(tmp)?;
                    }
                }
            },
        }
        Ok(())
    }
}
