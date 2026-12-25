//! type ahead module for model.
use super::*;
impl qobject::FolderModel {
    pub fn clear_type_ahead(mut self: Pin<&mut Self>) {
        self.rust().type_ahead_cancellation.cancel();
        self.as_mut().rust_mut().type_ahead_pending = None;
        self.as_mut().rust_mut().type_ahead_identity = None;
        self.as_mut().set_type_ahead_match(QString::default());
        self.as_mut().set_type_ahead_error(QString::default());
    }
    pub fn find_type_ahead(
        mut self: Pin<&mut Self>,
        prefix: &QString,
        current: i32,
        reverse: bool,
        include_current: bool,
    ) {
        if self.rust().busy || self.rust().sorting || self.rust().projecting {
            return;
        }
        let text = prefix.to_string();
        if text.is_empty() {
            self.clear_type_ahead();
            return;
        }
        if text.len() > 16 * 1024 {
            self.as_mut().clear_type_ahead();
            self.set_type_ahead_error(message(codes::SEARCH_TEXT_TOO_LONG, &[]));
            return;
        }
        let Some(serial) = self.rust().type_ahead_serial.checked_add(1) else {
            return;
        };
        let current = self.entry_at_row(current).map(|entry| entry.id);
        self.as_mut().rust_mut().type_ahead_serial = serial;
        self.rust().type_ahead_cancellation.cancel();
        self.as_mut().rust_mut().type_ahead_identity = None;
        self.as_mut().set_type_ahead_match(QString::default());
        self.as_mut().set_type_ahead_error(QString::default());
        let request = TypeAheadRequest { prefix: text, current, reverse, include_current, serial };
        if self.rust().type_ahead_searching {
            self.as_mut().rust_mut().type_ahead_pending = Some(request);
        } else {
            self.launch_type_ahead(request);
        }
    }
    pub(super) fn launch_type_ahead(mut self: Pin<&mut Self>, request: TypeAheadRequest) {
        let Some(runtime) = crate::runtime_handle() else {
            self.set_type_ahead_error(message(codes::RUNTIME_UNAVAILABLE, &[]));
            return;
        };
        let entries = Arc::clone(&self.rust().entries);
        let visible = self.rust().visible.clone();
        let generation = self.rust().generation;
        let current = request
            .current
            .and_then(|id| self.rust().row_by_id.get(&id))
            .and_then(|row| usize::try_from(*row).ok());
        let cancellation = CancellationToken::new();
        self.as_mut().rust_mut().type_ahead_cancellation = cancellation.clone();
        self.as_mut().set_type_ahead_searching(true);
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let mut context = OpContext::new(DirGeneration(generation));
            context.cancellation = cancellation.clone();
            context.deadline = Some(std::time::Instant::now() + std::time::Duration::from_secs(30));
            let serial = request.serial;
            let result = tokio::task::spawn_blocking(move || {
                crate::type_ahead::search(
                    &entries,
                    &visible,
                    &request.prefix,
                    current,
                    request.reverse,
                    request.include_current,
                    &context,
                )
            })
            .await;
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if !cancellation.is_cancelled()
                    && model.rust().generation == generation
                    && model.rust().type_ahead_serial == serial
                {
                    match result {
                        Ok(Ok(Some((id, name)))) => {
                            let row = model.rust().row_by_id.get(&id).copied();
                            if let Some(row) = row {
                                model.as_mut().rust_mut().type_ahead_identity = Some(id);
                                model.as_mut().set_type_ahead_match(QString::from(&name));
                                // A property subscriber may navigate, cancel or replace the request.
                                if !cancellation.is_cancelled()
                                    && model.rust().generation == generation
                                    && model.rust().type_ahead_serial == serial
                                {
                                    model.as_mut().type_ahead_found(row);
                                }
                            }
                        },
                        Ok(Ok(None)) => {},
                        Ok(Err(error)) => model.as_mut().set_type_ahead_error(
                            crate::model::message("action_find", &[&error.to_string()]),
                        ),
                        Err(error) => model.as_mut().set_type_ahead_error(crate::model::message(
                            "action_find",
                            &[&error.to_string()],
                        )),
                    }
                }
                // Always release admission, including cancelled/old-generation completions.
                let pending = model.as_mut().rust_mut().type_ahead_pending.take();
                if let Some(pending) = pending {
                    model.launch_type_ahead(pending);
                } else {
                    model.as_mut().set_type_ahead_searching(false);
                }
            }));
        });
    }
}
