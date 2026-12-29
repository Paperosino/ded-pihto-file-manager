//! A checked inverse is an ordinary no-replace rename, never another offer.
use super::*;
use hics_fm_vfs::LocalIdentity;

pub(super) enum MoveMode {
    Ordinary,
    Exchange { original: LocalIdentity, parent: LocalIdentity },
    Forward,
    Selection(Option<OpId>, usize),
    Inverse { op: OpId, parents: [ObjectIdentity; 2] },
}

pub(super) struct Plan {
    pub(super) op: OpId,
    from: String,
    to: String,
    trash_info: Option<ObjectIdentity>,
    chain: Option<[OpId; 2]>,
    expected: ObjectIdentity,
    parents: [ObjectIdentity; 2],
}

/// Presentation of a validated journal offer. Never infer this from a pathname.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum UndoKind {
    /// A reversible removal with a pinned trash metadata receipt.
    Trash,
    /// One cross-directory rename.
    Move,
    /// Multiple items covered by a single move plan.
    MoveGroup,
    /// Batch name edits in one directory.
    RenameGroup,
    /// Undo an empty file creation by removing that exact created object.
    CreateFile,
    /// Remove the checked directory only while it is still empty.
    CreateFolder,
}

/// Consistent offer IDs and presentation from a single journal read.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct UndoState {
    /// Latest permitted inverse.
    pub undo: Option<OpId>,
    /// Latest permitted replay.
    pub redo: Option<OpId>,
    /// Describes the inverse, or the replay if no inverse is available.
    pub kind: Option<UndoKind>,
}

pub(super) struct CreatePlan {
    parent: ObjectIdentity,
    kind: UndoKind,
    pub(super) op: OpId,
    target: String,
    expected: ObjectIdentity,
}

/// Owned by one user gesture. Never reconstruct selection membership by time,
/// names, or proximity of removals in a shared journal.
pub struct TrashSelection {
    tail: Option<OpId>,
    requested: usize,
}

impl Journal {
    /// Read the offer before a writer is attached.
    ///
    /// # Errors
    /// Returns journal validation and snapshot read errors.
    pub fn undo_state(path: &std::path::Path) -> Result<UndoState, JournalError> {
        Self::open_snapshot(path, Limits::default())?.read_undo_state()
    }

    /// # Errors: returns an error when the operation fails.
    pub(super) fn read_undo_state(&self) -> Result<UndoState, JournalError> {
        if let Some(plan) = self.last_move()? {
            let kind = if plan.trash_info.is_some() { UndoKind::Trash } else { UndoKind::Move };
            return Ok(UndoState { undo: Some(plan.op), redo: None, kind: Some(kind) });
        }
        if let Some(plan) = self.last_create()? {
            return Ok(UndoState { undo: Some(plan.op), redo: None, kind: Some(plan.kind) });
        }
        let undo = self.last_batch()?;
        let redo = self.last_redo()?;
        let kind = undo.or(redo).map(|id| {
            if self.is_move_group(id) { UndoKind::MoveGroup } else { UndoKind::RenameGroup }
        });
        Ok(UndoState { undo, redo, kind })
    }

    /// # Errors: returns an error when the operation fails.
    /// Offer only the last committed, fully observed move. Older journal
    /// versions have no parent observations and are deliberately ineligible.
    pub fn latest_move(path: &std::path::Path) -> Result<Option<OpId>, JournalError> {
        Ok(Self::open_snapshot(path, Limits::default())?.last_move()?.map(|p| p.op))
    }

    /// # Errors: returns an error when the operation fails.
    pub(super) fn last_move(&self) -> Result<Option<Plan>, JournalError> {
        if self.tail_offset().is_some() || self.unresolved().next().is_some() {
            return Ok(None);
        }
        let Some(cursor) = self.trash_cursor() else { return Ok(None) };
        let Some(last) = self.events().iter().rev().find(|e| e.op == cursor) else {
            return Ok(None);
        };
        if !matches!(last.kind, EventKind::Commit { items: 1, warnings: None, .. })
            || last.ts < crate::journal::history_cutoff()?
        {
            return Ok(None);
        }
        let mut events = self.events().iter().rev().filter(|e| e.op == last.op).skip(1);
        let Some(Event {
            trash_anchors,
            kind: EventKind::StepDone { observed: Some(after), created: Some(created), step: 0, .. },
            ..
        }) = events.next()
        else {
            return Ok(None);
        };
        let Some(Event {
            move_parents,
            trash_chain,
            kind:
                EventKind::Begin { kind, observed: Some(before), source: Some(source), target, .. },
            ..
        }) = events.next()
        else {
            return Ok(None);
        };
        let ([first_parent, second_parent], trash_info) =
            match (kind, move_parents, trash_anchors.as_deref()) {
                (MutationKind::Rename, Some(p), None) if target == created => (**p, None),
                (MutationKind::Trash, None, Some([first, second, info]))
                    if target == source && created != source && info.birth.is_some() =>
                {
                    ([*first, *second], Some(*info))
                },
                _ => return Ok(None),
            };
        if before != after
            || before.birth.is_none()
            || [first_parent, second_parent].iter().any(|p| p.birth.is_none())
        {
            return Ok(None);
        }
        Ok(Some(Plan {
            op: last.op,
            from: created.clone(),
            trash_info,
            chain: *trash_chain,
            to: source.clone(),
            expected: *after,
            parents: [second_parent, first_parent],
        }))
    }

    /// Offer only the last fully observed creation with a recorded parent.
    pub(super) fn last_create(&self) -> Result<Option<CreatePlan>, JournalError> {
        if self.tail_offset().is_some() || self.unresolved().next().is_some() {
            return Ok(None);
        }
        let Some(last) = self.events().last() else { return Ok(None) };
        if !matches!(last.kind, EventKind::Commit { items: 1, warnings: None, .. })
            || last.ts < crate::journal::history_cutoff()?
        {
            return Ok(None);
        }
        let mut events = self.events().iter().rev().filter(|e| e.op == last.op).skip(1);
        let Some(Event {
            kind: EventKind::StepDone { observed: Some(after), created: Some(created), step: 0, .. },
            ..
        }) = events.next()
        else {
            return Ok(None);
        };
        let Some(Event {
            kind: EventKind::Begin { kind, source: None, target, create_file, mkdir, .. },
            ..
        }) = events.next()
        else {
            return Ok(None);
        };
        let (kind, parent) = match (kind, create_file, mkdir) {
            (MutationKind::CreateFile, Some(policy), None) => {
                (UndoKind::CreateFile, policy.expected_parent)
            },
            (MutationKind::Mkdir, None, Some(policy)) => {
                (UndoKind::CreateFolder, policy.expected_parent)
            },
            _ => return Ok(None),
        };
        if target != created || after.birth.is_none() || parent.birth.is_none() {
            return Ok(None);
        }
        Ok(Some(CreatePlan {
            op: last.op,
            target: created.clone(),
            expected: *after,
            parent,
            kind,
        }))
    }
}

impl OperationEngine {
    /// Query both commands under the same writer lock.
    ///
    /// # Errors
    /// Returns an error if the journal is unavailable or invalid.
    pub async fn undo_state(&self) -> Result<UndoState, OperationError> {
        self.journal(|j| Ok(j.read_undo_state()?)).await
    }

    /// # Errors: returns an error when the operation fails.
    /// Query the active writer without reopening its exclusively locked file.
    /// The boolean distinguishes a single move from a rename group.
    pub async fn latest_undo(&self) -> Result<Option<(OpId, bool)>, OperationError> {
        self.journal(|j| {
            if let Some(plan) = j.last_move()? {
                return Ok(Some((plan.op, true)));
            }
            Ok(j.last_batch()?.map(|id| (id, j.is_move_group(id))))
        })
        .await
    }

    /// # Errors: returns an error when the operation fails.
    /// Latest committed undo group that can be redone, if any.
    pub async fn latest_redo(&self) -> Result<Option<OpId>, OperationError> {
        self.journal(|journal| Ok(journal.last_redo()?)).await
    }

    /// # Errors: returns an error when the operation fails.
    /// Persist both parent observations for an explicit move, preserving
    /// single-syscall publication and the normal EXDEV fallback contract.
    pub async fn move_checked(
        &self,
        source: Uri,
        target: Uri,
        expected: LocalIdentity,
        context: OpContext,
    ) -> Result<Receipt, OperationError> {
        self.execute_mode(
            Mutation::Rename { source, target, expected_source: Some(expected) },
            context,
            MoveMode::Forward,
        )
        .await
    }

    /// Atomically publish a completed staging object and preserve its displaced
    /// sibling under the staging name. This is not a reversible ordinary move.
    ///
    /// # Errors
    /// Returns an error on changed identities, unsupported atomic exchange, or
    /// uncertain publication. Never delete either name in response to failure.
    pub async fn exchange_checked(
        &self,
        staged: Uri,
        target: Uri,
        expected_staged: LocalIdentity,
        expected_target: LocalIdentity,
        expected_parent: LocalIdentity,
        context: OpContext,
    ) -> Result<Receipt, OperationError> {
        if staged == target
            || !staged.is_local()
            || !target.is_local()
            || expected_staged.matches_observation(expected_target)
        {
            return Err(
                VfsError::InvalidInput("exchange requires distinct local items".into()).into()
            );
        }
        self.execute_mode(
            Mutation::Rename { source: staged, target, expected_source: Some(expected_staged) },
            context,
            MoveMode::Exchange { original: expected_target, parent: expected_parent },
        )
        .await
    }

    /// # Errors: returns an error when the operation fails.
    /// Invert only the exact offered operation. No path from the UI is trusted.
    pub async fn undo_move(
        &self,
        op: OpId,
        context: OpContext,
    ) -> Result<(Receipt, Uri), OperationError> {
        context.check()?;
        let plan = self
            .journal(move |j| Ok(j.last_move()?.filter(|p| p.op == op)))
            .await?
            .ok_or_else(|| VfsError::InvalidInput("move undo unavailable".into()))?;
        let id = plan.expected;
        let expected = LocalIdentity {
            device_major: id.device_major,
            device_minor: id.device_minor,
            inode: id.inode,
            birth: id.birth,
            mount_id: None,
        };
        let moved_from = parse(&plan.from)?;
        let target = parse(&plan.to)?;
        let mutation = if let Some(info) = plan.trash_info {
            let identity = LocalIdentity {
                device_major: info.device_major,
                device_minor: info.device_minor,
                inode: info.inode,
                birth: info.birth,
                mount_id: None,
            };
            let entry = self
                .0
                .backend
                .resolve_trashed(&moved_from, &target, identity, context.child())
                .await?;
            Mutation::RestoreTrash { entry: Box::new(entry), target, expected }
        } else {
            Mutation::Rename { source: moved_from.clone(), target, expected_source: Some(expected) }
        };
        let receipt = self
            .execute_mode(mutation, context, MoveMode::Inverse { op, parents: plan.parents })
            .await?;
        Ok((receipt, moved_from))
    }

    /// # Errors: returns an error when the operation fails.
    /// Remove only the exact empty object created by the offered create operation.
    pub async fn undo_create(
        &self,
        op: OpId,
        context: OpContext,
    ) -> Result<(Receipt, Uri), OperationError> {
        context.check()?;
        let plan = self
            .journal(move |j| Ok(j.last_create()?.filter(|p| p.op == op)))
            .await?
            .ok_or_else(|| VfsError::InvalidInput("create undo unavailable".into()))?;
        let target = parse(&plan.target)?;
        let identity = |id: ObjectIdentity| LocalIdentity {
            device_major: id.device_major,
            device_minor: id.device_minor,
            inode: id.inode,
            birth: id.birth,
            mount_id: None,
        };
        let mut context = context;
        context.creation_parent = Some(identity(plan.parent));
        let expected = identity(plan.expected);
        let source = target.clone();
        let mutation = match plan.kind {
            UndoKind::CreateFolder => Mutation::RemoveEmptyDirectory { source, expected },
            UndoKind::CreateFile => Mutation::DeletePermanent { source, expected },
            _ => return Err(VfsError::InvalidInput("invalid creation kind".into()).into()),
        };
        let receipt = self.execute(mutation, context).await?;
        Ok((receipt, target))
    }

    /// # Errors: returns an error when the operation fails.
    pub(super) async fn move_parent(
        &self,
        child: &Uri,
        cx: &OpContext,
    ) -> Result<(Uri, LocalIdentity), VfsError> {
        cx.check()?;
        let parent = parse(&parent_key(child)?)?;
        let stat =
            self.0.backend.stat(&parent, Follow::NoFollow, StatSync::Refresh, cx.child()).await?;
        if stat.kind != EntryKind::Directory {
            return Err(VfsError::DestinationChanged { uri: parent });
        }
        let id = stat
            .local_identity
            .ok_or(VfsError::Unsupported { op: "move parent identity", scheme: "file" })?;
        Ok((parent, id))
    }

    /// # Errors: returns an error when the operation fails.
    pub(super) async fn prepare_move(
        &self,
        mode: &MoveMode,
        source: Option<&Uri>,
        target: &Uri,
        cx: &mut OpContext,
    ) -> Result<Option<[ObjectIdentity; 2]>, VfsError> {
        if matches!(mode, MoveMode::Ordinary | MoveMode::Selection(..)) {
            return Ok(None);
        }
        let source = source.ok_or_else(|| VfsError::InvalidInput("missing move source".into()))?;
        let (from, a) = self.move_parent(source, cx).await?;
        let (to, b) = self.move_parent(target, cx).await?;
        let current = [a.into(), b.into()];
        if let Some((parent, id)) = &cx.destination_guard {
            if parent != &to || !id.matches_observation(b) {
                return Err(VfsError::DestinationChanged { uri: to });
            }
        }
        cx.rename_source_guard = Some((from.clone(), a));
        cx.destination_guard = Some((to.clone(), b));
        if let MoveMode::Exchange { parent, .. } = mode {
            if from != to || !parent.matches_observation(a) || a != b {
                return Err(VfsError::DestinationChanged { uri: to });
            }
            // An exchange does not create an empty slot for no-replace Undo.
            return Ok(None);
        }
        if let MoveMode::Inverse { parents, .. } = mode {
            let [src, dst] = parents;
            let [now_src, now_dst] = current;
            if *src != now_src {
                return Err(VfsError::SourceChanged { uri: from });
            }
            if *dst != now_dst {
                return Err(VfsError::DestinationChanged { uri: to });
            }
            // Keep the offer retryable on a known collision. The syscall
            // remains authoritative when another writer wins after this check.
            match self.0.backend.stat(target, Follow::NoFollow, StatSync::Refresh, cx.child()).await
            {
                Err(VfsError::NotFound { .. }) => {},
                Err(e) => return Err(e),
                Ok(_) => {
                    return Err(VfsError::Io {
                        uri: Some(target.clone()),
                        source: std::io::ErrorKind::AlreadyExists.into(),
                    });
                },
            }
            return Ok(None);
        }
        Ok(Some(current))
    }
}

impl TrashSelection {
    /// Start a new Delete gesture with the number of admitted top-level items.
    #[must_use]
    pub const fn new(requested: usize) -> Self {
        Self { tail: None, requested }
    }
}

impl MoveMode {
    pub(super) fn check_admission(
        &self,
        journal: &Journal,
        id: OpId,
    ) -> Result<Option<[OpId; 2]>, OperationError> {
        match *self {
            Self::Selection(previous, requested) => {
                // Both the removal and its inverse need an operation slot.
                // Preserve independent receipts for oversized selections.
                if !journal.fits_trash_selection(requested) {
                    return Ok(None);
                }
                // A concurrent action or a portal operation breaks the chain.
                let link = previous.and_then(|member| {
                    let head = journal.events().last()?;
                    if head.op != member
                        || !matches!(head.kind, EventKind::Commit { items: 1, warnings: None, .. })
                    {
                        return None;
                    }
                    let [root, _] = journal
                        .events()
                        .iter()
                        .rev()
                        .find(|e| {
                            e.op == member
                                && matches!(
                                    e.kind,
                                    EventKind::Begin { kind: MutationKind::Trash, .. }
                                )
                        })?
                        .trash_chain?;
                    Some([root, member])
                });
                Ok(Some(link.unwrap_or([id, id])))
            },
            Self::Inverse { op, .. } => {
                let plan = journal.last_move()?.filter(|p| p.op == op).ok_or_else(|| {
                    VfsError::InvalidInput("move no longer at journal head".into())
                })?;
                Ok(plan.chain.map(|[root, _]| [root, op]))
            },
            _ => Ok(None),
        }
    }
}

impl Journal {
    pub(crate) fn committed_trash_link(&self, member: OpId, root: OpId) -> Option<OpId> {
        if self.state(member) != Some(crate::State::Committed) {
            return None;
        }
        let begin = self.events().iter().rev().find(|e| {
            e.op == member && matches!(e.kind, EventKind::Begin { kind: MutationKind::Trash, .. })
        })?;
        let [group, previous] = begin.trash_chain?;
        (root == group).then_some(previous)
    }

    /// Only a committed, explicitly paired inverse can expose the next member.
    pub(crate) fn trash_cursor(&self) -> Option<OpId> {
        let head = self.events().last()?;
        if !matches!(head.kind, EventKind::Commit { items: 1, warnings: None, .. }) {
            return None;
        }
        let begin = self
            .events()
            .iter()
            .rev()
            .find(|e| e.op == head.op && matches!(e.kind, EventKind::Begin { .. }))?;
        if !matches!(begin.kind, EventKind::Begin { kind: MutationKind::RestoreTrash, .. }) {
            return Some(head.op);
        }
        let [root, member] = begin.trash_chain?;
        let previous = self.committed_trash_link(member, root)?;
        if member == root || previous == member {
            return None;
        }
        self.committed_trash_link(previous, root)?;
        Some(previous)
    }
}

impl OperationEngine {
    /// Append a checked local removal to a single selection.
    ///
    /// # Errors
    /// Returns the ordinary journal or removal error. No failed item is linked.
    pub async fn trash_selected(
        &self,
        selection: &mut TrashSelection,
        source: Uri,
        expected: LocalIdentity,
        context: OpContext,
    ) -> Result<Receipt, OperationError> {
        let receipt = self
            .execute_mode(
                Mutation::Trash { source, expected },
                context,
                MoveMode::Selection(selection.tail, selection.requested),
            )
            .await?;
        selection.tail = Some(receipt.op);
        Ok(receipt)
    }

    /// Restore the exact offered selection in reverse order. Every success
    /// updates the caller's refresh list, including before a later collision.
    ///
    /// # Errors
    /// Stops at the first failed member. The journal cursor remains authoritative.
    pub async fn undo_move_selection(
        &self,
        mut op: OpId,
        context: OpContext,
        refreshed: &mut Vec<Uri>,
    ) -> Result<OpId, OperationError> {
        loop {
            context.check()?;
            let next = self
                .journal(move |j| {
                    let plan = j
                        .last_move()?
                        .filter(|p| p.op == op)
                        .ok_or_else(|| VfsError::InvalidInput("stale selection".into()))?;
                    Ok(plan.chain.and_then(|[root, prev]| (root != op).then_some(prev)))
                })
                .await?;
            let (receipt, from) = self.undo_move(op, context.child()).await?;
            refreshed.extend([from, receipt.target]);
            let Some(previous) = next else { return Ok(receipt.op) };
            op = previous;
        }
    }
}

fn parse(raw: &str) -> Result<Uri, VfsError> {
    Uri::parse(raw).map_err(|e| VfsError::InvalidInput(e.to_string()))
}
