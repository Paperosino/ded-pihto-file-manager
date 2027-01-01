//! namespace edits module for model.
use super::*;
impl qobject::FolderModel {
    pub fn cancel_namespace_edit(self: Pin<&mut Self>) {
        // Only the worker may decide whether the commit already won.
        if self.rust().creating_directory {
            self.rust().creation_cancellation.cancel();
        }
    }

    pub fn clear_creation_error(mut self: Pin<&mut Self>) {
        if !self.rust().creating_directory {
            self.as_mut().rust_mut().rename_target = None;
            self.as_mut().set_rename_escaped(false);
            self.set_creation_error(QString::default());
        }
    }
    pub fn prepare_rename(mut self: Pin<&mut Self>) -> bool {
        if self.rust().creating_directory
            || self.rust().busy
            || self.visible_selected_ids().len() != 1
        {
            return false;
        }
        let row = self
            .visible_selected_ids()
            .first()
            .and_then(|id| self.rust().row_by_id.get(id).copied());
        let Some(entry) = row.and_then(|row| self.entry_at_row(row)).cloned() else {
            return false;
        };
        let Some(parent) = self.rust().uri.clone() else {
            return false;
        };
        let Ok(source) = entry.resolve_uri(&parent) else {
            return false;
        };
        let display = QString::from(entry.name.edit_text().as_ref());
        let escaped = entry.name.needs_escaped_edit();
        let directory = entry.kind == EntryKind::Directory;
        let selection_owner = self.rust().selection_context.clone();
        let selection_rename = selection_owner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .begin_rename();
        self.as_mut().rust_mut().rename_target = Some(RenameTarget {
            id: entry.id,
            tree_scope: None,
            selection_rename: Some(selection_rename),
            selection_owner: Some(selection_owner),
            subtree: directory,
            identity: entry.local_identity,
            parent: parent.clone(),
            source,
            name: entry.name,
        });
        self.as_mut().set_rename_escaped(escaped);
        self.as_mut().set_rename_name(display);
        self.as_mut().set_rename_directory(directory);
        self.rust().uri.as_ref() == Some(&parent) && !self.rust().busy
    }
    pub fn prepare_tree_rename(mut self: Pin<&mut Self>, snapshot: &QString) -> bool {
        if self.rust().creating_directory || self.rust().busy {
            return false;
        }
        let Some(root) = self.rust().uri.clone() else { return false };
        let Some((source, identity, parent, name)) = tree_rename_source(&snapshot.to_string())
        else {
            return false;
        };
        // Admission uses the frozen selection receipt and current visible tree row. Never
        // acquire a replacement identity from a later observation of the same pathname.
        if self.tree_selected_receipts() != vec![(source.to_string(), identity)] {
            return false;
        }
        let directory = tree_state(self.rust())
            .rows(&root)
            .iter()
            .find(|row| row.uri == source)
            .map(|row| row.directory);
        let Some(directory) = directory else { return false };
        let display = QString::from(name.edit_text().as_ref());
        let escaped = name.needs_escaped_edit();
        let selection_owner = self.rust().selection_context.clone();
        let selection_rename = selection_owner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .begin_rename();
        self.as_mut().rust_mut().rename_target = Some(RenameTarget {
            id: EntryId(0),
            tree_scope: Some(root),
            selection_rename: Some(selection_rename),
            selection_owner: Some(selection_owner),
            subtree: directory,
            identity: Some(identity),
            parent,
            source,
            name,
        });
        self.as_mut().set_rename_escaped(escaped);
        self.as_mut().set_rename_name(display);
        self.as_mut().set_rename_directory(directory);
        true
    }
    pub fn rename_entry(mut self: Pin<&mut Self>, name: &QString) {
        if self.rust().creating_directory || self.rust().busy {
            return;
        }
        let Some(target) = self.rust().rename_target.clone() else {
            self.as_mut().set_creation_error(message(codes::FOLDER_MOVED_OUT, &[""]));
            return;
        };
        if !rename_scope_matches(&target, self.rust().uri.as_ref()) {
            let name = target.name.display_one_line().into_owned();
            self.set_creation_error(message(codes::FOLDER_MOVED_OUT, &[&name]));
            return;
        }
        let desired = if target.name.needs_escaped_edit() {
            match EntryName::from_escaped_text(&name.to_string()) {
                Ok(name) => name,
                Err(_) => {
                    self.set_creation_error(message(codes::INVALID_BYTE_NAME, &[]));
                    return;
                },
            }
        } else {
            match EntryName::new(name.to_string().into_bytes()) {
                Ok(name) => name,
                Err(_) => {
                    self.set_creation_error(message(codes::INVALID_ENTRY_NAME, &[]));
                    return;
                },
            }
        };
        if desired == target.name {
            self.as_mut().clear_creation_error();
            self.entry_edit_finished();
            return;
        }
        let Some(identity) = target.identity else {
            self.set_creation_error(message(codes::MISSING_SOURCE_IDENTITY, &[]));
            return;
        };
        self.start_namespace_change(desired, Some((target.source, identity)), false, None);
    }
    pub fn create_directory(self: Pin<&mut Self>, name: &QString) {
        self.create_entry(name, false);
    }
    pub fn create_file(self: Pin<&mut Self>, name: &QString) {
        self.create_entry(name, true);
    }
    pub(super) fn create_entry(mut self: Pin<&mut Self>, name: &QString, file: bool) {
        if self.rust().creating_directory || self.rust().busy {
            return;
        }
        self.as_mut().rust_mut().rename_target = None;
        let name = match EntryName::new(name.to_string().into_bytes()) {
            Ok(name) => name,
            Err(_) => {
                self.set_creation_error(message(codes::INVALID_ENTRY_NAME, &[]));
                return;
            },
        };
        self.start_namespace_change(name, None, file, None);
    }
    pub(super) fn start_namespace_change(
        mut self: Pin<&mut Self>,
        name: EntryName,
        source: Option<(Uri, hics_fm_vfs::LocalIdentity)>,
        file: bool,
        template: Option<clipboard_document::Input>,
    ) {
        if name.contains_bidi_controls() {
            self.set_creation_error(message(codes::BIDI_CONTROLS_IN_NAME, &[]));
            return;
        }
        let Some(scope) = self.rust().uri.clone() else { return };
        let rename_target = self.rust().rename_target.clone().filter(|_| source.is_some());
        let parent = rename_target
            .as_ref()
            .map(|target| target.parent.clone())
            .unwrap_or_else(|| scope.clone());
        let target = match child_uri(&parent, &name) {
            Ok(uri) => uri,
            Err(error) => {
                self.set_creation_error(crate::model::message(
                    "action_create",
                    &[&error.to_string()],
                ));
                return;
            },
        };
        let Some(runtime) = crate::runtime_handle() else {
            self.set_creation_error(message(codes::RUNTIME_UNAVAILABLE, &[]));
            return;
        };
        let Some(serial) = self.rust().creation_serial.checked_add(1) else {
            self.set_creation_error(internal_state("creation_serial_exhausted"));
            return;
        };
        let publication_owner = self.rust().selection_context.clone();
        let publication_revision =
            publication_owner.lock().unwrap_or_else(std::sync::PoisonError::into_inner).revision();
        let mut context = OpContext::new(DirGeneration(self.rust().generation));
        context.deadline = Some(std::time::Instant::now() + std::time::Duration::from_secs(30));
        self.as_mut().rust_mut().creation_serial = serial;
        self.as_mut().rust_mut().creation_cancellation = context.cancellation.clone();
        self.as_mut().set_creating_directory(true);
        self.as_mut().set_creation_error(QString::default());
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let from_template = template.is_some();
            let renaming = source.is_some();
            // Preserve exactly the namespace operands passed to the worker.
            let committed_rename =
                source.as_ref().map(|(source, _)| (source.clone(), target.clone()));
            let result = crate::worker::recover_worker("namespace_edit", async {
                let limit = hics_fm_backend_local::LocalBackend
                    .filesystem_space(&parent, context.child())
                    .await
                    .ok()
                    .and_then(|space| space.max_name_bytes);
                if let Some(max) = limit.filter(|&max| {
                    u64::try_from(name.as_bytes().len()).is_ok_and(|length| length > max)
                }) {
                    Err(hics_fm_ops::OperationError::Backend(VfsError::NameTooLong {
                        source: std::io::Error::from_raw_os_error(libc::ENAMETOOLONG),
                        uri: target,
                        max: Some(max),
                    }))
                } else if let Some(template) = template {
                    template.create(target, context).await
                } else if file {
                    crate::operations::create_file(target, context).await
                } else {
                    crate::operations::execute(source, target, context).await
                }
            })
            .await
            .unwrap_or_else(|()| Err(hics_fm_ops::OperationError::Worker("namespace_edit".into())));
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if model.rust().creation_serial != serial {
                    return;
                }
                let error =
                    match &result {
                        Err(hics_fm_ops::OperationError::Backend(VfsError::Cancelled)) => {
                            message(codes::OPERATION_CANCELLED, &[])
                        },
                        Err(hics_fm_ops::OperationError::Backend(VfsError::ReadOnly {
                            ..
                        })) => message("copy_readonly", &[]),
                        Err(hics_fm_ops::OperationError::Backend(VfsError::Io {
                            source, ..
                        })) if source.raw_os_error() == Some(libc::EROFS) => {
                            message("copy_readonly", &[])
                        },
                        Ok(_) => QString::default(),
                        Err(hics_fm_ops::OperationError::Backend(VfsError::InvalidInput(key)))
                            if matches!(
                                key.as_str(),
                                "rename.reserved_device" | "rename.forbidden_character"
                            ) =>
                        {
                            message(key, &[])
                        },
                        Err(hics_fm_ops::OperationError::Backend(VfsError::NameTooLong {
                            max: Some(max),
                            ..
                        })) => message(
                            codes::ENTRY_NAME_TOO_LONG,
                            &[&name.as_bytes().len().to_string(), &max.to_string()],
                        ),
                        Err(hics_fm_ops::OperationError::Backend(VfsError::Io {
                            source, ..
                        })) if source.kind() == std::io::ErrorKind::AlreadyExists => {
                            message(codes::DESTINATION_EXISTS, &[name.display_one_line().as_ref()])
                        },
                        Err(hics_fm_ops::OperationError::Backend(VfsError::PermissionDenied {
                            ..
                        })) => message(
                            if renaming {
                                codes::RENAME_PERMISSION
                            } else if file {
                                codes::CREATE_FILE_PERMISSION
                            } else {
                                codes::CREATE_DIRECTORY_PERMISSION
                            },
                            &[],
                        ),
                        Err(hics_fm_ops::OperationError::Backend(VfsError::SourceChanged {
                            ..
                        })) if renaming => message(codes::RENAME_SOURCE_CHANGED, &[]),
                        Err(hics_fm_ops::OperationError::Backend(VfsError::NotFound {
                            ..
                        })) if renaming => message(codes::RENAME_SOURCE_MISSING, &[]),
                        Err(hics_fm_ops::OperationError::Backend(
                            VfsError::SourceChanged { .. } | VfsError::NotFound { .. },
                        )) if from_template => message(codes::SOURCE_CHANGED, &[]),
                        Err(hics_fm_ops::OperationError::Backend(error)) if from_template => {
                            vfs_guidance(error)
                        },
                        Err(hics_fm_ops::OperationError::Uncertain { op, detail }) => {
                            message(codes::NAMESPACE_UNCERTAIN, &[&op.to_string(), detail])
                        },
                        Err(hics_fm_ops::OperationError::Worker(error)) => {
                            message(codes::NAMESPACE_WORKER_FAILED, &[error])
                        },
                        Err(hics_fm_ops::OperationError::WorkerFailure { op, source }) => {
                            message(codes::NAMESPACE_WORKER_FAILED, &[&format!("{op}: {source}")])
                        },
                        Err(hics_fm_ops::OperationError::RecoveryRequired) => {
                            message(codes::NAMESPACE_RECOVERY_REQUIRED, &[])
                        },
                        Err(hics_fm_ops::OperationError::Journal(error)) => {
                            message(codes::NAMESPACE_JOURNAL_FAILED, &[&error.to_string()])
                        },
                        Err(error) => message(
                            if renaming {
                                codes::RENAME_FAILED
                            } else if file {
                                codes::CREATE_FILE_FAILED
                            } else {
                                codes::CREATE_DIRECTORY_FAILED
                            },
                            &[&error.to_string()],
                        ),
                    };
                model.as_mut().set_creation_error(error);
                model.as_mut().set_creating_directory(false);
                if model.rust().creation_serial != serial {
                    return;
                }
                if let Ok(receipt) = result.as_ref() {
                    if model.rust().uri.as_ref() != Some(&scope) {
                        return;
                    }
                    if name.is_hidden() {
                        model.as_mut().set_show_hidden(true);
                    }
                    if model.rust().creation_serial != serial
                        || model.rust().uri.as_ref() != Some(&scope)
                    {
                        return;
                    }
                    // Refresh can synchronously publish QML signals. Do not touch its
                    // QObject afterwards; queue a lifetime-checked terminal notification.
                    let refresh_then_notify = move |model: Pin<&mut qobject::FolderModel>| {
                        let qt = model.qt_thread();
                        model.refresh();
                        if let Some((source, target)) = committed_rename {
                            crate::delivery(qt.queue(move |mut model| {
                                crate::require_gui_thread();
                                if model.rust().creation_serial != serial
                                    || model.rust().uri.as_ref() != Some(&scope)
                                {
                                    return;
                                }
                                let source = QString::from(source.as_str());
                                let target = QString::from(target.as_str());
                                model.as_mut().rename_committed(&source, &target);
                            }));
                        }
                    };
                    let identity = namespace_receipt_identity(
                        receipt,
                        rename_target.as_ref().and_then(|frozen| frozen.identity),
                    );
                    if let Some(frozen) = rename_target.as_ref().filter(|_| identity.is_some()) {
                        {
                            let destination = receipt.target.clone();
                            if let Some(admission) = frozen.selection_rename.as_ref().filter(|_| {
                                frozen.selection_owner.as_ref().is_some_and(|owner| {
                                    Arc::ptr_eq(owner, &model.rust().selection_context)
                                })
                            }) {
                                model
                                    .rust()
                                    .selection_context
                                    .lock()
                                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                                    .finish_rename(
                                        admission,
                                        &frozen.source,
                                        &destination,
                                        frozen.subtree,
                                    );
                            }
                            // Rename the current expansion paths, not an old captured
                            // projection. A branch collapsed meanwhile stays collapsed.
                            if let Some(root) = frozen.tree_scope.as_ref() {
                                let mut tree = tree_state(model.rust());
                                let expanded = tree
                                    .expanded_uris()
                                    .into_iter()
                                    .filter_map(|uri| {
                                        remap_tree_uri(&uri, &frozen.source, &destination)
                                    })
                                    .collect::<Vec<_>>();
                                tree.restore_expanded(&expanded);
                                // tree_reset restores paths from the session on refresh.
                                crate::view_store::remember_tree(root, &expanded);
                            }
                        }
                        model.as_mut().rust_mut().rename_target = None;
                        model.as_mut().sync_selection_context();
                        if let Some(identity) = identity {
                            let after_generation = model.rust().generation;
                            model.as_mut().rust_mut().pending_created = Some(PendingCreated {
                                parent: parent.clone(),
                                target: receipt.target.clone(),
                                name: name.clone(),
                                identity,
                                owner: publication_owner,
                                revision: publication_revision,
                                after_generation,
                                create: false,
                            });
                        }
                        refresh_then_notify(model);
                        return;
                    }
                    // The committed rename is ours, so its old row disappearing is expected.
                    // Uncommitted drafts still retain the stale-target protection in refresh.
                    model.as_mut().rust_mut().rename_target = None;
                    // An already-running read predates this commit and cannot consume the hint.
                    let after_generation = model.rust().generation;
                    // Conservative mkdir admission: even external reconciliation changes
                    // cancel auto-selection rather than overwriting newer user intent.
                    model.as_mut().rust_mut().pending_created =
                        identity.filter(|_| !renaming).map(|identity| PendingCreated {
                            parent: parent.clone(),
                            target: receipt.target.clone(),
                            name: name.clone(),
                            identity,
                            owner: publication_owner,
                            revision: publication_revision,
                            after_generation,
                            create: true,
                        });
                    refresh_then_notify(model);
                }
            }));
        });
    }

    pub(super) fn publish_pending_created(mut self: Pin<&mut Self>, generation: u64) {
        let Some(pending) = self
            .as_mut()
            .rust_mut()
            .pending_created
            .take_if(|pending| generation > pending.after_generation)
        else {
            return;
        };
        if self.rust().uri.as_ref() != Some(&pending.parent)
            || !Arc::ptr_eq(&pending.owner, &self.rust().selection_context)
        {
            return;
        }
        {
            let context = pending.owner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if !publication_selection_admitted(
                &context,
                &pending.target,
                &pending.identity,
                pending.create,
                pending.revision,
            ) {
                return;
            }
        }
        let row = self
            .rust()
            .visible
            .iter()
            .position(|&index| {
                let Some(entry) = self.rust().entries.get(index) else { return false };
                entry.name.as_bytes() == pending.name.as_bytes()
                    && publication_entry_matches(
                        &pending.target,
                        entry.resolve_uri(&pending.parent).ok().as_ref(),
                        pending.identity,
                        entry.local_identity,
                    )
            })
            .and_then(|row| i32::try_from(row).ok());
        if let Some(row) = row {
            if pending.create {
                self.as_mut().select_row(row, 0);
            }
            if self.rust().generation == generation {
                self.as_mut().directory_created(row);
            }
        }
    }
}

impl qobject::FolderModel {
    pub fn stop_archive(self: Pin<&mut Self>) {
        if let Some(job) = &self.rust().archive_job {
            job.cancel();
        }
    }
    pub fn create_tar(self: Pin<&mut Self>, snapshot: &QString) -> bool {
        self.create_archive(snapshot, None, None, false)
    }
    pub fn create_collection_tar(self: Pin<&mut Self>, snapshot: &QString) -> bool {
        self.create_archive(snapshot, None, None, true)
    }
    pub fn create_aes_zip(
        mut self: Pin<&mut Self>,
        snapshot: &QString,
        password: &QString,
        level: i32,
    ) -> bool {
        let secret = zeroize::Zeroizing::new(password.to_string());
        if secret.is_empty() || secret.len() > 64 * 1024 {
            return false;
        }
        let Ok(level @ 0..=9) = u8::try_from(level) else { return false };
        let Some((approved, tree)) =
            self.as_mut().rust_mut().aes_preview.as_mut().and_then(|preview| preview.tree.take())
        else {
            return false;
        };
        if approved != snapshot.to_string() {
            return false;
        }
        self.create_archive(snapshot, Some((secret, tree, level)), None, false)
    }
    // Resolve the target from raw local paths, never from translated display names.
    pub fn archive_add_target(&self, snapshot: &QString) -> i32 {
        if self.rust().volume_read_only
            || self.rust().busy
            || self.rust().refreshing
            || self.selected_sources_json() != *snapshot
        {
            return -1;
        }
        let Ok(items) = strict_tree_sources(&snapshot.to_string()) else { return -1 };
        let Some(parent) = self.rust().uri.as_ref().and_then(local_path_of) else { return -1 };
        let visible = self.visible_selected_ids();
        if items.len() != 2
            || visible.len() != 2
            || !visible.iter().all(|id| {
                self.rust()
                    .row_by_id
                    .get(id)
                    .and_then(|row| self.entry_at_row(*row))
                    .is_some_and(|entry| entry.kind == EntryKind::File)
            })
        {
            return -1;
        }
        let mut target = None;
        for (index, item) in items.iter().enumerate() {
            let Some(path) = local_path_of(&item.uri) else { return -1 };
            if path.parent() != Some(parent.as_path())
                || path.file_name().and_then(|s| s.to_str()).is_none()
            {
                return -1;
            }
            if matches!(path.extension().and_then(|s| s.to_str()), Some("zip" | "tar"))
                && target.replace(index).is_some()
            {
                return -1;
            }
        }
        match target {
            Some(0) => 0,
            Some(1) => 1,
            _ => -1,
        }
    }
    pub fn add_to_archive(self: Pin<&mut Self>, snapshot: &QString) -> bool {
        let Ok(target) = usize::try_from(self.archive_add_target(snapshot)) else { return false };
        self.create_archive(snapshot, None, Some(target), false)
    }
    fn create_archive(
        mut self: Pin<&mut Self>,
        snapshot: &QString,
        secret: Option<(zeroize::Zeroizing<String>, hics_fm_backend_archive::edit::AesPlan, u8)>,
        add_target: Option<usize>,
        collection: bool,
    ) -> bool {
        if self.rust().archive_job.is_some() || self.rust().busy {
            return false;
        }
        let Some(runtime) = crate::runtime_handle() else { return false };
        let Ok(items) = strict_tree_sources(&snapshot.to_string()) else { return false };
        let Some(folder) = self.rust().uri.clone() else { return false };
        let Some(parent) = local_path_of(&folder) else { return false };
        let mut sources = Vec::new();
        let mut expected = Vec::new();
        for item in items {
            let (Some(path), Some(id)) = (local_path_of(&item.uri), item.expected) else {
                return false;
            };
            if !collection && path.parent() != Some(parent.as_path()) {
                return false;
            }
            sources.push(path);
            expected.push(id);
        }
        let Some(first) = sources.first() else { return false };
        let target = if collection {
            parent.join("Collection.tar").into_os_string()
        } else if let Some(index) = add_target {
            let Some(path) = sources.get(index) else { return false };
            path.as_os_str().to_os_string()
        } else {
            let mut path = first.as_os_str().to_os_string();
            path.push(if secret.is_some() { ".zip" } else { ".tar" });
            path
        };
        let ctx = OpContext::new(DirGeneration(self.rust().generation));
        self.as_mut().rust_mut().archive_job = Some(ctx.cancellation.clone());
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let status = tokio::task::spawn_blocking(move || {
                let path = std::path::Path::new(&target);
                let result = match secret.as_ref() {
                    None if collection => hics_fm_backend_archive::edit::create_collection_tar(
                        path, &sources, &expected, &ctx,
                    ),
                    None if add_target.is_some() => add_selected(path, &sources, &expected, &ctx),
                    Some((password, tree, level)) => tree.create(path, password, *level, &ctx),
                    None => {
                        hics_fm_backend_archive::edit::create_tar(path, &sources, &expected, &ctx)
                    },
                };
                drop(secret);
                match result {
                    Ok(()) => 0,
                    Err(hics_fm_backend_archive::Error::Invalid("duplicate member"))
                        if add_target.is_some() =>
                    {
                        4
                    },
                    Err(hics_fm_backend_archive::Error::System(rustix::io::Errno::EXIST)) => 2,
                    Err(
                        hics_fm_backend_archive::Error::Io(source)
                        | hics_fm_backend_archive::Error::Vfs(hics_fm_vfs::VfsError::Io {
                            source,
                            ..
                        }),
                    ) if source.kind() == std::io::ErrorKind::AlreadyExists => 2,
                    Err(_) if ctx.cancellation.is_cancelled() => 3,
                    Err(_) => 1,
                }
            })
            .await
            .unwrap_or(1);
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                model.as_mut().rust_mut().archive_job = None;
                // Navigation may have changed this model before publication.
                let published = if status == 0 { folder.as_str() } else { "" };
                model.as_mut().tar_finished(status, &QString::from(published));
            }));
        });
        true
    }
}

// Recheck both captured entries on the worker before entering the backend transaction.
fn add_selected(
    target: &std::path::Path,
    sources: &[std::path::PathBuf],
    expected: &[hics_fm_vfs::LocalIdentity],
    ctx: &OpContext,
) -> Result<(), hics_fm_backend_archive::Error> {
    use hics_fm_backend_archive::{Error, edit};
    use hics_fm_backend_local::linux::observed_identity;
    use rustix::fs::{CWD, Mode, OFlags, ResolveFlags, openat2};
    let changed = || Error::Invalid("archive selection changed");
    let [a, b] = sources else { return Err(changed()) };
    let source = if a == target {
        b
    } else if b == target {
        a
    } else {
        return Err(changed());
    };
    if expected.len() != 2 || a == b || a.parent() != b.parent() {
        return Err(changed());
    }
    let mut pins = Vec::new();
    for (path, identity) in sources.iter().zip(expected) {
        let file = std::fs::File::from(openat2(
            CWD,
            path.as_path(),
            OFlags::PATH | OFlags::CLOEXEC,
            Mode::empty(),
            ResolveFlags::NO_SYMLINKS,
        )?);
        if !file.metadata()?.is_file()
            || !observed_identity(&file).is_some_and(|actual| identity.matches_observation(actual))
        {
            return Err(changed());
        }
        pins.push(file);
    }
    edit::apply(target, edit::Edit::Add(source), ctx)
}

#[cfg(test)]
mod archive_add_tests {
    use super::*;
    use hics_fm_backend_local::linux::observed_identity;
    use std::fs::{File, rename, write};

    #[test]
    fn archive_add_refuses_replaced_source_and_target() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let target = root.path().join("bundle.zip");
        let source = root.path().join("change.bin");
        let files = [source.clone(), target.clone()];
        write(&target, b"original")?;
        write(&source, b"selected")?;
        let expected = [
            observed_identity(&File::open(&source)?).ok_or("source identity")?,
            observed_identity(&File::open(&target)?).ok_or("archive identity")?,
        ];
        let ctx = OpContext::new(DirGeneration(1));
        for path in &files {
            let backup = root.path().join("backup");
            rename(path, &backup)?;
            write(path, b"new entry")?;
            assert!(
                matches!(
                    add_selected(&target, &files, &expected, &ctx),
                    Err(hics_fm_backend_archive::Error::Invalid("archive selection changed"))
                ),
                "replaced selection reached archive transaction for {path:?}"
            );
            assert_eq!(std::fs::read(path)?, b"new entry", "replacement changed for {path:?}");
            rename(&backup, path)?;
        }
        Ok(())
    }
}
