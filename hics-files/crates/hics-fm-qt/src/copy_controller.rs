//! Qt entry points for the copy job.
use super::*;
use crate::worker::recover_worker;

// A measured shortage stops before the next mutation, after draining every
// returned receipt. Never infer the tail from the truncated UI rows or copied
// count (skips also consume slots). No conflict decisions or direct-write consent
// may travel to another destination.
pub(super) fn remaining_selection(report: &Report, wire: &str) -> Option<String> {
    if report.phase != 6
        || report.space_warning_kind != "short"
        || report.processed >= report.total
        || report.uncertain_direct.is_some()
        || report.symbolic_links
        || report.hardlinks
    {
        return None;
    }
    let items = copy_sources::decode(wire).ok()?;
    if items.len() != report.total {
        return None;
    }
    let tail = items.get(report.processed..)?;
    if tail
        .iter()
        .any(|item| item.expected.is_none() || hics_fm_core::is_document_portal_uri(&item.uri))
    {
        return None;
    }
    copy_sources::encode(tail).ok()
}

impl CopyJobRust {
    fn accepts_loaded_report(&self, token: &CancellationToken, serial: u64) -> bool {
        !token.is_cancelled() && self.serial == serial && !self.has_report
    }
}

impl qobject::CopyJob {
    fn apply_progress(
        mut self: Pin<&mut Self>,
        serial: u64,
        snapshot: &str,
    ) -> Option<tokio::time::Instant> {
        if self.rust().serial != serial || !*self.busy() {
            return None;
        }
        let entered = tokio::time::Instant::now();
        self.as_mut().set_snapshot(QString::from(snapshot));
        Some(entered)
    }

    pub fn undo_copy(mut self: Pin<&mut Self>) {
        if *self.busy() || !*self.can_undo() {
            return;
        }
        let Some(op) = self.rust().undo_op else { return };
        let Some(runtime) = crate::runtime_handle() else { return };
        let context = OpContext::new(DirGeneration(0));
        self.as_mut().rust_mut().cancellation = context.cancellation.clone();
        let target = self
            .rust()
            .last_report
            .as_ref()
            .and_then(|report| report.get("requestedTarget")?.as_str())
            .map(str::to_owned);
        self.as_mut().set_busy(true);
        self.as_mut().set_can_undo(false);
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let result = recover_worker("copy.undo", async {
                let engine = crate::operations::engine().await?;
                engine.undo_copy_batch(op, context).await
            })
            .await;
            crate::delivery(qt.queue(move |mut job| {
                crate::require_gui_thread();
                job.as_mut().set_busy(false);
                job.as_mut().rust_mut().undo_op = None;
                job.as_mut().set_can_undo(false);
                if let Ok(Ok(receipts)) = result {
                    let parents: std::collections::BTreeSet<_> = receipts
                        .iter()
                        .filter_map(|receipt| {
                            receipt.target.as_str().rsplit_once('/').map(|(p, _)| p)
                        })
                        .collect();
                    for parent in parents {
                        job.as_mut().directory_changed(&QString::from(parent));
                    }
                } else {
                    // A previous step may already have removed a target.
                    if let Some(target) = target {
                        job.as_mut().directory_changed(&QString::from(&target));
                    }
                    job.as_mut().set_report_error(true);
                    job.as_mut().set_report_status(crate::model::message("copy_undo_stopped", &[]));
                }
            }));
        });
    }
    pub fn reset(mut self: Pin<&mut Self>) {
        if !*self.busy() {
            self.as_mut().set_update_guard(QString::default());
            self.as_mut().rust_mut().remembered_conflicts = None;
            self.as_mut().rust_mut().space_prompt = None;
            self.as_mut().set_snapshot(QString::default());
        }
    }
    pub fn request_pause(mut self: Pin<&mut Self>, paused: bool) {
        if *self.busy() {
            self.rust().pause_control.request(paused);
            self.as_mut().set_pause_requested(paused);
        }
    }
    pub fn cancel_report_load(mut self: Pin<&mut Self>) {
        if *self.restoring_report() {
            self.rust().load_cancellation.cancel();
            self.as_mut().set_report_status(crate::model::message("report_cancelled", &[]));
            self.set_restoring_report(false);
        }
    }
    pub fn load_saved_report(mut self: Pin<&mut Self>) {
        if *self.has_report() || *self.busy() || *self.saving_report() || *self.restoring_report() {
            return;
        }
        let Some(runtime) = crate::runtime_handle() else {
            return;
        };
        let serial = self.rust().serial;
        let token = CancellationToken::new();
        self.as_mut().rust_mut().load_cancellation = token.clone();
        let worker = token.clone();
        self.as_mut().set_restoring_report(true);
        self.as_mut().set_report_error(false);
        self.as_mut().set_report_status(crate::model::message("report_loading", &[]));
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let result = tokio::task::spawn_blocking(move || -> Result<_, String> {
                let cancelled = || worker.is_cancelled();
                let stopped = || crate::model::message("report_cancelled", &[]).to_string();
                if cancelled() {
                    return Err(stopped());
                }
                let journal = crate::operations::journal_path().map_err(|e| e.to_string())?;
                let parent = journal
                    .parent()
                    .ok_or_else(|| crate::model::message("report_state", &[]).to_string())?;
                let Some(loaded) =
                    crate::report_store::load_until(&parent.join("reports"), &cancelled)
                        .map_err(|e| e.to_string())?
                else {
                    return Ok(None);
                };
                use std::os::unix::ffi::OsStrExt;
                let uri = Uri::from_absolute_bytes(loaded.path.as_os_str().as_bytes())
                    .map_err(|e| e.to_string())?
                    .to_string();
                let archive = Arc::new(loaded.report);
                let pages =
                    crate::report_pages::ReportPages::new_until(archive.clone(), &cancelled)
                        .map(Arc::new)
                        .ok_or_else(stopped)?;
                let errors = report_errors_until(&archive, &cancelled);
                if cancelled() {
                    return Err(stopped());
                }
                Ok(Some((archive, pages, loaded.summary, uri, errors)))
            })
            .await
            .map_err(|_| crate::model::message("vfs.worker", &[]).to_string())
            .and_then(|result| result);
            crate::delivery(qt.queue(move |mut job| {
                crate::require_gui_thread();
                if !job.rust().accepts_loaded_report(&token, serial) {
                    return;
                }
                job.as_mut().set_restoring_report(false);
                match result {
                    Ok(Some((archive, pages, summary, uri, errors))) => {
                        job.as_mut().set_report_errors(QString::from(&errors));
                        job.as_mut().rust_mut().last_report = Some(archive);
                        job.as_mut().rust_mut().report_pages = Some(pages);
                        job.as_mut().set_report_summary(QString::from(&summary));
                        job.as_mut().set_report_uri(QString::from(&uri));
                        job.as_mut().set_report_status(crate::model::message("report_loaded", &[]));
                        job.as_mut().set_has_report(true);
                    },
                    Ok(None) => {
                        job.as_mut().set_report_status(crate::model::message("report_absent", &[]))
                    },
                    Err(error) => {
                        job.as_mut().set_report_error(true);
                        job.as_mut().set_report_status(crate::model::message(
                            "report_load_failed",
                            &[&error.to_string()],
                        ));
                    },
                }
            }));
        });
    }
    pub fn cancel_report_save(self: Pin<&mut Self>) {
        self.rust().save_cancellation.cancel();
    }
    pub fn save_report(mut self: Pin<&mut Self>) {
        if *self.saving_report() {
            return;
        }
        let Some(report) = self.rust().last_report.clone() else {
            return;
        };
        let Some(runtime) = crate::runtime_handle() else {
            return;
        };
        let serial = self.rust().report_serial;
        let cancel = CancellationToken::new();
        self.as_mut().rust_mut().save_cancellation = cancel.clone();
        self.as_mut().set_report_error(false);
        self.as_mut().set_saving_report(true);
        self.as_mut().set_report_status(crate::model::message("report_saving", &[]));
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let result = tokio::task::spawn_blocking(move || -> Result<_, String> {
                let journal =
                    crate::operations::journal_path().map_err(|error| error.to_string())?;
                let parent = journal
                    .parent()
                    .ok_or_else(|| crate::model::message("report_state", &[]).to_string())?;
                let stopped = std::cell::Cell::new(false);
                let result =
                    crate::report_store::save_until(&report, &parent.join("reports"), &|| {
                        stopped.set(cancel.is_cancelled());
                        stopped.get()
                    });
                if stopped.get() {
                    return Ok(None);
                }
                let saved = result.map_err(|error| error.to_string())?;
                use std::os::unix::ffi::OsStrExt;
                let uri = Uri::from_absolute_bytes(saved.path.as_os_str().as_bytes())
                    .map_err(|error| error.to_string())?;
                Ok(Some((uri.to_string(), saved.durability_warning)))
            })
            .await
            .map_err(|_| crate::model::message("vfs.worker", &[]).to_string())
            .and_then(|result| result);
            crate::delivery(qt.queue(move |mut job| {
                crate::require_gui_thread();
                if job.rust().report_serial != serial {
                    job.as_mut().set_saving_report(false);
                    return;
                }
                match result {
                    Ok(None) => {
                        job.as_mut().set_report_error(false);
                        job.as_mut()
                            .set_report_status(crate::model::message("operation_cancelled", &[]));
                    },
                    Ok(Some((uri, warning))) => {
                        job.as_mut().set_report_error(warning.is_some());
                        job.as_mut().set_report_uri(QString::from(&uri));
                        job.as_mut().set_report_status(QString::from(
                            &if let Some(warning) = warning {
                                crate::model::message("report_durability", &[&warning.to_string()])
                                    .to_string()
                            } else {
                                crate::model::message("report_saved", &[]).to_string()
                            },
                        ));
                    },
                    Err(error) => {
                        job.as_mut().set_report_error(true);
                        job.as_mut().set_report_status(crate::model::message(
                            "report_save_failed",
                            &[&error.to_string()],
                        ));
                    },
                }
                // Direct Qt observers must see the final status before controls are enabled.
                job.as_mut().set_saving_report(false);
            }));
        });
    }
    pub fn load_report_page(self: Pin<&mut Self>, page: i32, problems: bool) {
        self.request_report_page(page, problems, String::new());
    }
    pub fn search_report_page(self: Pin<&mut Self>, page: i32, problems: bool, query: &QString) {
        self.request_report_page(page, problems, query.to_string());
    }
    fn request_report_page(mut self: Pin<&mut Self>, page: i32, problems: bool, query: String) {
        let Some(serial) = self.rust().page_serial.checked_add(1) else {
            self.as_mut().set_report_page_error(QString::from(
                &crate::model::message("report_requests", &[]).to_string(),
            ));
            return;
        };
        self.rust().page_cancellation.cancel();
        self.as_mut().rust_mut().page_cancellation = CancellationToken::new();
        self.as_mut().rust_mut().page_serial = serial;
        self.as_mut().rust_mut().pending_page = Some((page, problems, query, serial));
        self.as_mut().set_report_page(QString::default());
        self.as_mut().set_report_page_error(QString::default());
        self.start_report_page();
    }
    fn start_report_page(mut self: Pin<&mut Self>) {
        if *self.report_loading() {
            return;
        }
        let Some((page, problems, query, serial)) = self.as_mut().rust_mut().pending_page.take()
        else {
            return;
        };
        let Some(pages) = self.rust().report_pages.clone() else {
            return;
        };
        let Some(runtime) = crate::runtime_handle() else {
            return;
        };
        let report_serial = self.rust().report_serial;
        let cancellation = self.rust().page_cancellation.clone();
        let qt = self.qt_thread();
        self.as_mut().set_report_loading(true);
        runtime.spawn(async move {
            let worker_cancellation = cancellation.clone();
            let result = tokio::task::spawn_blocking(move || {
                pages.search(page, problems, &query, &worker_cancellation)
            })
            .await
            .unwrap_or_else(|_| {
                let reason = crate::model::message("vfs.worker", &[]).to_string();
                Err(crate::model::message("report_read", &[&reason]).to_string())
            });
            crate::delivery(qt.queue(move |mut job| {
                crate::require_gui_thread();
                job.as_mut().set_report_loading(false);
                if !cancellation.is_cancelled()
                    && job.rust().page_serial == serial
                    && job.rust().report_serial == report_serial
                {
                    match result {
                        Ok(page) => job.as_mut().set_report_page(QString::from(&page)),
                        Err(error) => job.as_mut().set_report_page_error(QString::from(&error)),
                    }
                }
                job.start_report_page();
            }));
        });
    }
    pub fn cancel_report_page(mut self: Pin<&mut Self>) {
        self.rust().page_cancellation.cancel();
        self.as_mut().rust_mut().pending_page = None;
        self.as_mut().set_report_page(QString::default());
        self.as_mut().set_report_page_error(QString::default());
    }
    pub fn cancel(self: Pin<&mut Self>) {
        self.rust().cancellation.cancel();
    }
    pub fn start_frozen(
        mut self: Pin<&mut Self>,
        sources: &QString,
        target: &QString,
        target_snapshot: &QString,
        operation: &QString,
        allow_low_space: bool,
        keep_both: bool,
    ) {
        if *self.busy() {
            return;
        }
        let guard =
            crate::copy_sources::decode(&target_snapshot.to_string()).and_then(|mut sources| {
                if sources.len() != 1 {
                    return Err(crate::model::message("job_snapshot", &[]).to_string());
                }
                let source = sources.remove(0);
                let identity = source
                    .expected
                    .ok_or_else(|| crate::model::message("job_identity", &[]).to_string())?;
                if source.uri.to_string() != target.to_string() {
                    return Err(crate::model::message("job_changed", &[]).to_string());
                }
                Ok((source.uri, identity))
            });
        match guard {
            Ok(guard) => self.as_mut().start_inner(
                sources,
                target,
                allow_low_space,
                keep_both,
                Some(guard),
                match operation.to_string().as_str() {
                    "portal" => LinkMode::Portal,
                    "link" => LinkMode::Symbolic,
                    "copy" => LinkMode::None,
                    _ => return,
                },
            ),
            Err(error) => {
                self.as_mut().set_snapshot(QString::from(&Report::failure(error).encode(true)))
            },
        }
    }
    pub fn start_hardlinks(
        mut self: Pin<&mut Self>,
        sources: &QString,
        target: &QString,
        keep_both: bool,
    ) {
        if *self.busy() {
            return;
        }
        let request = self.as_mut().rust_mut().link_request.take();
        self.as_mut().set_hardlink_ready(false);
        if let Some((old_sources, old_target, dir, identity)) = request
            && old_sources == sources.to_string()
            && old_target == target.to_string()
        {
            self.start_inner(
                sources,
                target,
                false,
                keep_both,
                Some((dir, identity)),
                LinkMode::Hard,
            );
            return;
        }
        let failure = Report::failure(crate::model::message("job_changed", &[]).to_string());
        self.as_mut().set_snapshot(QString::from(&failure.encode(true)));
    }
    pub fn start(
        self: Pin<&mut Self>,
        sources: &QString,
        target: &QString,
        allow_low_space: bool,
        keep_both: bool,
    ) {
        self.start_inner(sources, target, allow_low_space, keep_both, None, LinkMode::None);
    }
    fn start_inner(
        mut self: Pin<&mut Self>,
        sources: &QString,
        target: &QString,
        allow_low_space: bool,
        keep_both: bool,
        guard: Option<(Uri, hics_fm_vfs::LocalIdentity)>,
        links: LinkMode,
    ) {
        if *self.busy() {
            return;
        }
        let Some(runtime) = crate::runtime_handle() else {
            self.as_mut().set_snapshot(QString::from(
                &Report::failure(crate::model::message("job_runtime", &[]).to_string())
                    .encode(true),
            ));
            return;
        };
        let Some(serial) = self.rust().serial.checked_add(1) else {
            self.as_mut().set_snapshot(QString::from(
                &Report::failure(crate::model::message("job_limit", &[]).to_string()).encode(true),
            ));
            return;
        };
        if *self.restoring_report() {
            // A new copy supersedes the pending restore; do not leave its reading text behind.
            self.as_mut().set_report_status(QString::default());
            self.as_mut().set_report_error(false);
        }
        let sources = sources.to_string();
        let target = target.to_string();
        let mut context = OpContext::new(DirGeneration(serial));
        let update_guard = self.update_guard().to_string();
        let exceptions = self.conflict_exceptions().to_string();
        let Some(policy) = ConflictPolicy::decode(keep_both, &exceptions) else {
            let error = Report::failure(crate::model::message("job_changed", &[]).to_string());
            self.as_mut().set_snapshot(QString::from(&error.encode(true)));
            return;
        };
        let mut guard = guard;
        let resolutions = if let Some(decision) = &policy.decision {
            let Some(selected) =
                self.rust()
                    .observed_conflicts
                    .as_ref()
                    .filter(|_| links == LinkMode::None)
                    .and_then(|scan| {
                        let (dir, observed) = scan.folder.as_ref()?;
                        if guard.as_ref().is_some_and(|(uri, id)| {
                            uri != dir || !id.matches_observation(*observed)
                        }) {
                            return None;
                        }
                        if guard.is_none() {
                            guard = scan.folder.clone();
                        }
                        scan.resolve(&sources, &target, decision)
                    })
            else {
                let error = Report::failure(crate::model::message("job_changed", &[]).to_string());
                self.as_mut().set_snapshot(QString::from(&error.encode(true)));
                return;
            };
            selected
        } else {
            BTreeMap::new()
        };
        let confirmed = self.as_mut().rust_mut().space_prompt.take().filter(|prompt| {
            allow_low_space
                && prompt.sources == sources
                && prompt.target == target
                && prompt.policy == policy
                && prompt.observations == resolutions
                && prompt.mode == links
        });
        if allow_low_space && policy.decision.is_some() && confirmed.is_none() {
            let error = Report::failure(crate::model::message("job_changed", &[]).to_string());
            self.as_mut().set_snapshot(QString::from(&error.encode(true)));
            return;
        }
        let allow_low_space = confirmed.is_some();
        context.direct_copy_confirmed = confirmed.is_some_and(|p| p.short);
        context.destination_guard = guard;
        let pause = Arc::new(CopyPause::default());
        context.copy_pause = Some(pause.clone());
        self.as_mut().rust_mut().pause_control = pause;
        self.as_mut().set_pause_requested(false);
        self.as_mut().cancel_report_load();
        self.as_mut().rust_mut().serial = serial;
        self.as_mut().rust_mut().cancellation = context.cancellation.clone();
        let qt = self.qt_thread();
        let progress_qt = self.qt_thread();
        self.as_mut()
            .set_snapshot(QString::from(&Report { phase: 1, ..Report::default() }.encode(true)));
        self.as_mut().set_busy(true);
        // Keep report rows and Undo identities on the worker. A presentation
        // tick must never clone the accumulated data under the shared lock.
        // LOCK: The producer replaces one latest report while the timer samples it. A FIFO would retain stale reports.
        let latest_report: Arc<Mutex<Option<Arc<Report>>>> = Arc::new(Mutex::new(None));
        let finished = Arc::new(AtomicBool::new(false));
        #[cfg(test)]
        if sources == tests::RETRY {
            tests::queue_late(self.as_ref().get_ref(), serial - 1);
        }
        let timer_latest = latest_report.clone();
        let timer_finished = finished.clone();
        let timer_qt = progress_qt.clone();
        let _timer = runtime.spawn(async move {
            let mut timer_estimate = TransferEstimate::default();
            let mut presentation_tick = 0u64;
            // Keep at most one callback in flight. Rate limiting uses the
            // confirmed delivery window even if the GUI thread stalls.
            let mut cadence = cadence::Cadence::default();
            let trace = std::env::var_os("HICS_FM_TRACE_COPY_CADENCE").is_some();
            let mut previous = None;
            let mut deadline = tokio::time::Instant::now();
            loop {
                tokio::time::sleep_until(deadline).await;
                let woke = tokio::time::Instant::now();
                if timer_finished.load(Ordering::Acquire) {
                    break;
                }
                let Some(report) =
                    timer_latest.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
                else {
                    deadline = tokio::time::Instant::now() + UPDATE_PERIOD;
                    continue;
                };
                let mut snapshot = report.progress_snapshot(&mut timer_estimate, Instant::now());
                presentation_tick += 1;
                // A presentation refresh is still a progress update: the UI must be able
                // to redraw at the promised cadence even when a single large object has
                // not produced a new byte count during this 100 ms window.
                if let Some(fields)=snapshot.as_object_mut(){fields.insert("presentedAt".into(),json!(presentation_tick));}
                let snapshot = snapshot.to_string();
                let (ack, delivered) = tokio::sync::oneshot::channel();
                let queued = tokio::time::Instant::now();
                if timer_qt
                    .queue(move |job| {
                        crate::require_gui_thread();
                        if let Some(entered) = job.apply_progress(serial, &snapshot) {
                            // Receiver may already be gone during runtime shutdown.
                            if ack.send((entered,tokio::time::Instant::now())).is_err() { tracing::debug!(target:"hics_files", component="copy_job", "Request closed before reply"); }
                        }
                    })
                    .is_err()
                {
                    break;
                }
                let Ok((entered,at)) = delivered.await else { break };
                if trace {
                    if let Some(last) = previous {
                        let gap = entered.duration_since(last).as_micros();
                        if gap > 110_000 || at.duration_since(entered).as_millis() >= 5 {
                            tracing::warn!(target:"hics_files", component="copy_cadence", tick=presentation_tick,
                                gap_us=gap, planned_us=deadline.duration_since(last).as_micros(),
                                wake_us=woke.duration_since(deadline).as_micros(),
                                prepare_us=queued.duration_since(woke).as_micros(),
                                queue_us=entered.duration_since(queued).as_micros(),
                                apply_us=at.duration_since(entered).as_micros(),
                                "Slow copy presentation");
                        }
                    }
                    previous = Some(entered);
                }
                deadline = cadence.after_delivery(deadline, at);
            }
        });
        let mut progress = {
            let latest_report = latest_report.clone();
            move |state: &Report| {
                let sample = Arc::new(state.presentation());
                *crate::worker::lock(&latest_report) = Some(sample);
            }
        };
        let failed_target = target.clone();
        let cancellation = context.cancellation.clone();
        let work = async move {
            #[cfg(test)]
            if sources == tests::FAULT {
                tokio::task::yield_now().await;
                std::panic::resume_unwind(Box::new("copy worker fault"));
            }
            let mut requested = Vec::new();
            let request = if !update_guard.is_empty()
                && (links != LinkMode::None
                    || context.destination_guard.is_none()
                    || !crate::comparison::validate_update(
                        &update_guard,
                        &sources,
                        &target,
                        &context,
                    )
                    .await)
            {
                Err(crate::model::message("job_changed", &[]).to_string())
            } else if links == LinkMode::Portal {
                portal_transfer::retrieve(&sources, &mut context).await
            } else {
                let allow_documents =
                    links == LinkMode::None && context.destination_guard.is_none();
                match parse_request_for_copy(&sources, &target, allow_documents) {
                    Ok((items, dest))
                        if items.iter().any(|s| hics_fm_core::is_document_portal_uri(&s.uri)) =>
                    {
                        portal_transfer::pin_selection(items, dest, &mut context).await
                    },
                    other => other,
                }
            };
            let mut report = match request {
                Ok((sources, target)) => {
                    requested = sources
                        .iter()
                        .map(|source| Value::String(source.uri.to_string()))
                        .collect();
                    match crate::operations::engine().await {
                        Ok(engine) => {
                            let mut undo_context = OpContext::new(context.generation);
                            if matches!(links, LinkMode::None | LinkMode::Portal) {
                                let rows = Arc::new(hics_fm_vfs::CopyPublications::default());
                                context.copy_publications = Some(rows.clone());
                                undo_context.copy_publications = Some(rows);
                            }
                            let mut report = if links == LinkMode::Symbolic {
                                link_batch::run(
                                    engine,
                                    sources,
                                    target,
                                    context,
                                    BatchOptions {
                                        allow_low_space,
                                        keep_both,
                                        exceptions: policy.exceptions.clone(),
                                        hardlinks: links == LinkMode::Hard,
                                        ..BatchOptions::default()
                                    },
                                    &mut progress,
                                )
                                .await
                            } else {
                                run_batch(
                                    engine,
                                    &LocalBackend,
                                    sources,
                                    target,
                                    context,
                                    BatchOptions {
                                        resolutions: resolutions.clone(),
                                        allow_low_space,
                                        keep_both,
                                        exceptions: policy.exceptions.clone(),
                                        hardlinks: links == LinkMode::Hard,
                                        ..BatchOptions::default()
                                    },
                                    &mut progress,
                                )
                                .await
                            };
                            // Copy-batch Undo removes creations. It cannot reverse an
                            // exchange, including one in a mixed selection.
                            if !report.created_targets.is_empty()
                                && !policy.decision.as_ref().is_some_and(|d| d.replaces())
                            {
                                let entries = report
                                    .created_targets
                                    .iter()
                                    .map(|(target, identity)| hics_fm_ops::CopyBatchEntry {
                                        target: target.clone(),
                                        identity: (*identity).into(),
                                    })
                                    .collect();
                                match engine.remember_copy_batch(entries, undo_context).await {
                                    Ok(op) => report.undo_op = Some(op),
                                    Err(_) => {
                                        report.warnings += 1;
                                        if !report.error.is_empty() {
                                            report.error.push('\n');
                                        }
                                        report.error.push_str(
                                            &crate::model::message("copy_undo_unavailable", &[])
                                                .to_string(),
                                        );
                                    },
                                }
                            }
                            report
                        },
                        Err(error) => Report {
                            total: sources.len(),
                            ..Report::failure(error_message(&error))
                        },
                    }
                },
                Err(error) => Report::failure(error),
            };
            // Preflight can fail before the batch is constructed. Keep its operation in the report.
            report.symbolic_links = links == LinkMode::Symbolic;
            report.hardlinks = links == LinkMode::Hard;
            if links == LinkMode::Portal && report.phase == 6 {
                // A transfer key is single-use. Never retry by reopening its paths.
                report =
                    Report::failure(crate::model::message("copy_space_failed", &[]).to_string());
            }
            let changed =
                report.changed || report.copied > 0 || (report.phase == 5 && report.total > 0);
            // Only confirmed, top-level publications can become the next selection.
            let published = Uri::parse(&target)
                .ok()
                .or_else(|| Uri::from_absolute_bytes(target.as_bytes()).ok())
                .and_then(|parent| {
                    let entries: Vec<_> = report
                        .created_targets
                        .iter()
                        .filter_map(|(path, id)| {
                            let uri = Uri::parse(path).ok()?;
                            let bytes = uri.local_bytes();
                            let split = bytes.iter().rposition(|b| *b == b'/')?;
                            let dir = bytes.get(..split.max(1))?;
                            if dir != parent.local_bytes() {
                                return None;
                            }
                            Some(Source { uri, expected: Some(*id) })
                        })
                        .collect();
                    if entries.is_empty() { None } else { copy_sources::encode(&entries).ok() }
                });
            let undo_op = report.undo_op;
            let snapshot = if links == LinkMode::None
                && update_guard.is_empty()
                && let Some(tail) = remaining_selection(&report, &sources)
            {
                let mut value = report.snapshot_value(true);
                value["remainingSelection"] = Value::String(tail);
                value.to_string()
            } else {
                report.encode(true)
            };
            let summary = report.encode(false);
            let prompt = (report.phase == 6).then(|| SpacePrompt {
                sources,
                target: target.clone(),
                policy,
                observations: resolutions,
                mode: links,
                short: report.space_warning_kind == "short",
            });
            let archive = if report.phase == 6 {
                None
            } else {
                Some(Arc::new(archive_report(report, requested, target.clone())))
            };
            let errors = archive.as_deref().map(report_errors).unwrap_or_default();
            let pages = archive
                .as_ref()
                .map(|archive| Arc::new(crate::report_pages::ReportPages::new(archive.clone())));
            crate::delivery(qt.queue(move |mut job| {
                crate::require_gui_thread();
                if job.rust().serial != serial {
                    return;
                }
                job.as_mut().rust_mut().space_prompt = prompt;
                job.as_mut().rust_mut().undo_op = undo_op;
                job.as_mut().set_can_undo(undo_op.is_some());
                if let Some(archive) = archive {
                    job.rust().page_cancellation.cancel();
                    job.as_mut().rust_mut().last_report = Some(archive);
                    job.as_mut().set_report_errors(QString::from(&errors));
                    job.as_mut().rust_mut().report_pages = pages;
                    job.as_mut().rust_mut().pending_page = None;
                    job.as_mut().set_report_page(QString::default());
                    job.as_mut().set_report_page_error(QString::default());
                    job.as_mut().rust_mut().report_serial = serial;
                    job.as_mut().set_report_summary(QString::from(&summary));
                    job.as_mut().set_report_status(QString::default());
                    job.as_mut().set_report_uri(QString::default());
                    job.as_mut().set_report_error(false);
                    job.as_mut().set_has_report(true);
                }
                job.as_mut().set_snapshot(QString::from(&snapshot));
                job.as_mut().set_pause_requested(false);
                job.as_mut().set_busy(false);
                if changed {
                    job.as_mut().directory_changed(&QString::from(&target));
                    if let Some(entries) = published {
                        job.entries_published(&QString::from(&target), &QString::from(&entries));
                    }
                }
            }));
        };
        hics_fm_vfs::spawner::track_service_on(&runtime, async move {
            if finish_copy(work, &finished, &cancellation).await.is_ok() {
                return;
            }
            crate::delivery(progress_qt.queue(move |mut job| {
                crate::require_gui_thread();
                if job.rust().serial != serial || !*job.busy() {
                    return;
                }
                let failure = Report::failure(crate::model::message("vfs.worker", &[]).to_string());
                job.as_mut().rust_mut().undo_op = None;
                job.as_mut().set_can_undo(false);
                job.as_mut().set_snapshot(QString::from(&failure.encode(true)));
                job.as_mut().set_pause_requested(false);
                job.as_mut().set_busy(false);
                // Publication may have preceded the panic, even without a receipt.
                #[cfg(test)]
                tests::queue_late(job.as_ref().get_ref(), serial);
                job.as_mut().directory_changed(&QString::from(&failed_target));
            }));
        });
    }
}

async fn finish_copy(
    work: impl std::future::Future<Output = ()>,
    finished: &AtomicBool,
    cancellation: &CancellationToken,
) -> Result<(), ()> {
    let result = recover_worker("copy", work).await;
    finished.store(true, Ordering::Release);
    if result.is_err() {
        // Stop any children still holding a token after the producer unwound.
        cancellation.cancel();
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) const FAULT: &str = "arc024-fault";
    pub(super) const RETRY: &str = "arc024-retry";
    static DELIVERIES: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

    pub(super) fn queue_late(job: &qobject::CopyJob, serial: u64) {
        crate::delivery(job.qt_thread().queue(move |job| {
            crate::require_gui_thread();
            let bit = if *job.busy() { 2 } else { 1 };
            if job.apply_progress(serial, "stale").is_none() {
                DELIVERIES.fetch_or(bit, Ordering::Release);
            }
        }));
    }

    #[test]
    fn cancelled_error_export_already_queued_cannot_replace_retry() {
        let mut job = CopyJobRust::default();
        let serial = job.serial;
        let old = job.load_cancellation.clone();
        let report = json!({"results": [
            {"status": "error", "uri": "file:///late", "detail": "private"}
        ]});
        let ready = report_errors_until(&report, &|| old.is_cancelled());
        assert_eq!(ready, "file:///late: […]", "worker must finish before cancellation");
        assert!(job.accepts_loaded_report(&old, serial), "initial load was not eligible");

        // A retry can start before the old GUI callback runs. Loading a saved
        // report does not advance the transfer serial.
        job.load_cancellation.cancel();
        job.load_cancellation = CancellationToken::new();
        let retry = job.load_cancellation.clone();
        assert!(!job.accepts_loaded_report(&old, serial), "late error export accepted");
        assert!(job.accepts_loaded_report(&retry, serial), "retry incorrectly suppressed");
        assert!(!job.accepts_loaded_report(&retry, serial + 1), "wrong transfer accepted");
        job.has_report = true;
        assert!(!job.accepts_loaded_report(&retry, serial), "existing report overwritten");
    }

    #[test]
    fn panic_boundary_qt() -> Result<(), Box<dyn std::error::Error>> {
        const CHILD: &str = "HICS_FM_ARC024_CHILD";
        if std::env::var_os(CHILD).is_none() {
            // Qt and the host runtime both bind a process-wide GUI thread.
            let name = "copy_job::controller::tests::panic_boundary_qt";
            let output = std::process::Command::new(std::env::current_exe()?)
                .args(["--exact", name, "--test-threads=1"])
                .env(CHILD, "1")
                .env("QT_QUICK_BACKEND", "software")
                .env("QT_FORCE_STDERR_LOGGING", "1")
                .env("QT_QPA_PLATFORM", "offscreen")
                .env("QML_DISABLE_DISK_CACHE", "1")
                .output()?;
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                output.status.success() && stdout.contains("1 passed"),
                "Qt child failed: {stdout} {}",
                String::from_utf8_lossy(&output.stderr)
            );
            return Ok(());
        }
        let runtime =
            tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
        let status = crate::with_runtime(&runtime, |_| {
            let _app = cxx_qt_lib::QGuiApplication::new();
            let mut engine = cxx_qt_lib::QQmlApplicationEngine::new();
            crate::smoke(engine.pin_mut(), &QString::from(FAULT), -1)
        })
        .ok_or("failed to bind the Qt runtime")?;
        assert_eq!(status, 0, "Qt progress probe failed");
        assert_eq!(DELIVERIES.load(Ordering::Acquire), 3, "missing late delivery");
        Ok(())
    }

    #[tokio::test]
    async fn copy_panic_stops_presentation_and_cancels_children() {
        let finished = AtomicBool::new(false);
        let token = CancellationToken::new();
        let child = token.child_token();
        let work = async {
            tokio::task::yield_now().await;
            std::panic::resume_unwind(Box::new("copy worker fault"))
        };
        assert!(finish_copy(work, &finished, &token).await.is_err(), "copy panic was swallowed");
        assert!(finished.load(Ordering::Acquire), "timer still running after panic");
        assert!(child.is_cancelled(), "child still running");
    }

    #[tokio::test]
    async fn normal_copy_stops_presentation_without_cancelling() {
        let finished = AtomicBool::new(false);
        let token = CancellationToken::new();
        assert!(finish_copy(async {}, &finished, &token).await.is_ok(), "successful copy failed");
        assert!(finished.load(Ordering::Acquire), "timer still running after success");
        assert!(!token.is_cancelled(), "successful copy cancelled");
    }
}
