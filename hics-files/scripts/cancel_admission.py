"""Additional mandatory probes for REQ-ENG-065 and REQ-UX-003 only."""
import ast
from pathlib import Path
import re
import runpy
import sys


# Pin the exact names separately from mutable criteria and the route inventory.
# The shared CANCELLATION and cancellation_contract floors remain mandatory.
WORKERS = {
    "api": (
        "tests::dropping_live_handles_cancels_only_their_own_scope",
    ),
    "app": (
        "shutdown::tests::paused_runtime_limits_blocked_worker_shutdown_to_remaining_budget",
    ),
    "backend-archive": (
        "backend::tests::cancelled_archive_browse_stops_before_open_list_and_decode",
        "backend::tests::streaming_cancelled_finish_publishes_no_evidence_and_poisons",
        "backend::tests::streaming_open_honors_cancellation",
        "edit::add_cancel::zip_add_cancel_preserves_original_and_retries",
        "edit::add_cancel::tar_add_cancel_preserves_original_and_retries",
        "edit::parallel::tests::changed_second_input_and_cancelled_writer_stop_the_pair",
        "edit::tests::safeguards::archive_creation_cancellation_stops_before_open_and_between_blocks",
        "extract::deflate_window::tests::cancellation_after_first_deflate_link_discards_verified_tail",
    ),
    "backend-gvfs": (
        "tests::cancellation_during_ready_poll_discards_result",
        "tests::cancellation_in_last_delivery_stops_reply",
        "tests::oversized_callback_is_split_and_cancellation_stops_delivery",
        "tracker::tests::stalled_registration_obeys_deadline_and_cancellation",
    ),
    "backend-local": (
        "acl_edit::tests::cancellation_respects_acl_commit_boundary",
        "activation_cancel_and_deadline_prevent_work",
        "blocking::tests::double_cancel_drops_late_value_after_worker_finishes_once",
        "blocking::tests::mutation::cancellation_after_commit_does_not_hide_success",
        "blocking::tests::mutation::cancellation_while_waiting_for_mutation_slot_never_runs_operation",
        "cancel_deadline_invalid_acl_policy_and_special_sources_leave_no_target",
        "cancellation_and_drop_while_worker_is_queued",
        "cancellation_and_expiry_precede_every_local_request",
        "changed_source_parent_and_cancelled_request_never_publish",
        "checksum::tests::known_vectors_and_cancelled_read",
        "copy::execute::tests::private_window_stops_without_publishing_changed_or_cancelled_sources",
        "copy::tests::blocking_pause_cancellation_acknowledges_within_one_second",
        "copy::tests::cancellation_after_publication_returns_actual_success",
        "copy::tests::cancellation_before_publication_reclaims_unnamed_inode",
        "copy::tests::native_pause_before_publication_resumes_cancels_and_revalidates",
        "copy::tests::operation_contract::cancel_at_10_50_90",
        "copy_metadata::tests::value_budget_and_cancellation_are_checked_before_allocation",
        "directory_metadata::tests::cancellation_after_mode_change_is_published_not_a_false_rollback",
        "handle::tests::earlier_deadline_and_cancellation_survive_read_limit",
        "invalid_cancelled_expired_and_missing_sources_do_not_mutate",
        "metadata::tests::admission_wait_is_cancellable_without_starting_a_worker",
        "metadata_rejects_cancelled_and_expired_contexts",
        "mounted_read::open::tests::cancellation_and_expiry_precede_dispatch",
        "mounted_read::tests::cancellation_reaps_stalled_reader_before_reuse",
        "move_entry::tests::cancelled_cross_device_copy_preserves_source_and_publishes_nothing",
        "pause_requires_resume_and_cancellation_wakes_before_publication",
        "paused_link_creation_resumes_or_cancels_without_following_any_target",
        "paused_metadata_resume_cancel_and_changed_source_are_distinct",
        "poll::tests::directory_stamp_observes_raw_namespace_missing_return_and_paused_cancel",
        "private_window_declines_then_honours_cancel",
        "rejects_replaced_parent_invalid_budget_and_cancel",
        "rejects_reserved_leaf_modes_and_cancelled_requests_without_mutation",
        "retirement::tests::cancellation_before_claim_leaves_source_and_namespace_intact",
        "retirement::tests::explicit_restore_cancellation_after_claim_retains_data_for_review",
        "size_walk_cancels_and_never_counts_a_link_target",
        "space::tests::directory_space_handles_raw_names_and_refuses_leaf_links_and_cancel",
        "trash::tests::info_bounds::cancelled_lookup_and_restore_preserve_both_names",
        "watch::tests::deletion_cancellation_and_deadline_are_explicit",
        "zero_budget_suspension_resume_and_cancellation",
    ),
    "cli": (
        "tests::cancelled_read_returns_before_blocking_worker_finishes",
    ),
    "meta": (
        "late_conflict_preserves_first_commit_and_cancellation_does_not_write",
    ),
    "ops": (
        "cancellation_during_capacity_query_prevents_begin",
        "cancelled_sibling_probe_never_requests_capacity",
        "capacity_and_precancel_prevent_mutation_before_begin",
        "copied_symlink_postpublication_faults_stay_pending_late_cancel_and_allowed_warning_commit",
        "copy_preconditions_capacity_and_cancel_do_not_publish",
        "engine::copy_batch_undo::tests::copy_batch_undo_deletes_only_observed_targets",
        "engine::retirement::tests::dropped_restore_awaiter_cancels_but_supervisor_persists_unknown",
        "folder_with_selection_rollback_and_cancellation",
        "hardlink_postpublication_errors_are_pending_late_cancel_commits_and_unsupported_never_copies",
        "iterative_depth_budgets_pause_and_cancellation_return_no_partial_plan",
        "local_listing_producer_acknowledges_pause_before_emitting_and_wakes_on_cancel",
        "partial_or_changed_metadata_is_pending_and_late_cancel_or_allowed_warning_commits",
        "phase_two_failure_and_cancellation_restore_entire_group",
        "reject_replaced_name_link_changed_bits_cancel_and_full_journal",
        "review_is_append_only_preserves_objects_and_survives_reopen",
    ),
    "qt": (
        "copy_job::tests::error_export_cancelled_between_rows_discards_prefix_and_allows_retry",
        "copy_job::tests::error_export_cancellation_at_completion_discards_last_row_and_summary",
        "copy_job::controller::tests::cancelled_error_export_already_queued_cannot_replace_retry",
        "model::navigation::volume_probe_tests::hard_refresh_stop_retires_volume_worker_and_allows_retry",
        "model::navigation::tests::late_volume_reply_cannot_reenable_mutations",
        "batch_rename::tests::cancelled_batch_undo_keeps_receipt_until_worker_finishes",
        "bookmarks::import::tests::cancelled_xbel_import_stops_between_records",
        "bookmarks::tests::cancelled_synced_bookmark_stage_preserves_old_or_absent_target",
        "bookmarks::tests::cancelled_bookmark_change_preserves_file_and_releases_lock",
        "copy_job::conflicts::tests::comparison_previews_without_mutations_and_preserves_links",
        "copy_job::conflicts::tests::duplicate_raw_names_and_dangling_link_are_conflicts",
        "copy_job::controller::tests::copy_panic_stops_presentation_and_cancels_children",
        "copy_job::controller::tests::normal_copy_stops_presentation_without_cancelling",
        "copy_job::preflight::tests::cancellation_during_last_preflight_is_not_relabelled_as_invalid_selection",
        "copy_job::preflight::tests::paused_batch_waits_before_begin_and_can_resume_or_cancel",
        "copy_job::tests::hardlink_groups_and_cancellation_do_not_publish_unintended_copies",
        "copy_job::tests::paste_cancelled_before_mutation_preserves_sources_and_destination",
        "index_search::tests::cancellation_discards_partial_pages",
        "index_search::tests::cancelled_definition_is_not_published_and_a_fresh_save_works",
        "index_worker::tests::cancellation_interrupts_exit_grace",
        "model::collection::tests::tree_sources_distinguish_replacement_and_cancelled_listing",
        "model::destructive_sources::tests::tree_trash_preflight_refuses_changed_child_symlink_ancestor_and_cancellation",
        "model::publication::tests::mkdir_admission_is_cancelled_even_by_external_selection_reconciliation",
        "model::refresh::tests::deferred_refresh_preserves_manual_cancel_until_required_work_arrives",
        "model::refresh::tests::hard_refresh_keeps_space_probe_without_making_required_work_cancellable",
        "model::refresh::tests::navigation_revokes_the_previous_refresh_timer_even_with_the_same_serial",
        "model::selection::tests::cancelled_pattern_never_returns_a_partial_selection",
        "model::tree_delete::tests::no_success_is_noop_and_cancel_never_selects_successor",
        "paste_job::tests::cancelled_drop_rejects_pinned_sources_before_delivery",
        "paste_job::tests::paste_lookup_checks_cancellation_when_delivered",
        "preferences::tests::cancelled_preferences_and_presets_keep_committed_policy",
        "preview::inspector::tests::cancellation_prevents_a_second_read",
        "preview::tests::helper_failure_missing_executable_and_initial_cancel_are_explicit",
        "preview::tests::stale_or_cancelled_reply_cannot_publish",
        "preview::thumbnail_jobs::refresh_tests::refresh_cancel_queued_releases_flight_and_retries",
        "preview::thumbnail_jobs::refresh_tests::refresh_cancel_running_reaps_helper_and_discards_late_image",
        "preview::thumbnail_jobs::tests::running_work_survives_cancellation_and_serves_late_subscribers",
        "preview::worker::tests::cancelled_media_wait_does_not_need_decoder_release",
        "properties::tests::mime_cancellation_keeps_sibling_reads_and_rejects_replaced_work",
        "properties::tests::save_panic_after_stop_is_delivered_as_worker_failure",
        "report_pages::tests::cancelled_report_index_discards_processed_and_unprocessed_rows",
        "report_pages::tests::cancelled_report_page_never_returns_plain_or_cached_rows",
        "report_pages::tests::empty_and_warning_cancelled_uncertain_results_have_explicit_membership",
        "report_store::tests::report_export_cancellation_preserves_previous_snapshot",
        "report_store::tests::report_load_cancellation_stops_read_validation_and_allows_retry",
        "report_store::tests::report_reader_retry_after_cancellation_cannot_advance_file",
        "row::tests::mime_worker::replaced_regular_identity_and_cancelled_context_are_rejected",
        "trash_model::tests::cancelled_alternative_never_returns_a_free_name",
        "trash_model::tests::cancelled_trash_listing_skips_io_and_allows_new_snapshot",
        "trash_model::tests::restore_cancelled_before_lookup_skips_both_destinations",
        "type_ahead::tests::cancellation_and_expired_deadline_prevent_search",
        "view_store::important_places_watch::tests::cancellation_awaits_started_read_and_rejects_its_late_result",
    ),
    "search": (
        "documents::tests::large_pdf_has_a_page_budget_and_honours_cancellation",
        "error::tests::preserves_io_source_and_distinguishes_cancellation",
        "execution::output::tests::cancelled_merge_and_output_discard_partial_rows_and_retry",
        "execution::tests::cancelled_index_clear_keeps_unvisited_slots_and_releases_lock",
        "execution::tests::unavailable_index_falls_back_only_for_names_and_respects_cancellation",
        "execution::tests::usage_and_purge_owned_staging",
        "extractor::tests::stalled_child_is_reaped_on_timeout_and_cancellation",
        "provider::tests::cancellation_interrupts_provider_and_rejects_late_ids",
        "recent::tests::cancelled_recent_target_rejects_late_metadata_and_allows_retry",
        "recent::tests::recent_cancellation_stops_before_next_read",
        "saved::tests::cancelled_saved_search_preserves_definition_until_publish",
    ),
    "storage": (
        "metrics::tests::scoped_metrics_balance_errors_and_cancellation",
        "native::flow::tests::adaptive_windows_are_bounded_and_cancellation_releases_slots",
        "tests::finished_gio_request_wins_late_cancellation",
    ),
    "vfs": (
        "abandoned_read_cancels_child_and_close_revokes_clones",
        "batch::tests::parent_cancel_and_deadline_bound_an_uncooperative_backend",
        "c06_c09_partial_list_cancel_and_replay",
        "c43_unlink_checked_refuses_unsupported_and_cancelled_requests",
        "c47_set_mode_checked_refuses_unsupported_and_cancelled_requests",
        "c49_set_acl_checked_refuses_unsupported_and_cancelled_requests",
        "c50_rmdir_checked_refuses_unsupported_and_cancelled_requests",
        "cancel_maps_to_cancelled",
        "cancellation_wins_over_simultaneous_resume_and_timeout",
        "pause::tests::acknowledgement_resume_and_cancellation_are_distinct",
        "queued_edits_observe_dispatch_time_and_skip_cancelled_children",
        "repeated_ten_thousand_task_cancellation_has_stable_resident_memory",
        "tests::first_budget_disarms_after_batch_and_cancel_has_priority",
        "tests::stalled_first_batch_cancels_worker_and_closes_channel",
    ),
}

# These probes need additional libtest options or an external fixture.
WINDOW = "declined_window_preserves_per_file_progress_and_cancellation"
IO = "sys::stat_batch::tests::cancel_after_submission_drains_original_and_cancel_completions"
PUBLICATION = "postpublication_replacement_and_failure_need_recovery_cancellation_still_commits"
CONNECT = (
    "metrics::leave::leave_stalled_connections",
    "native::ftp::cancel::leave_ftp_while_waiting_for_greeting",
    "native::ftp::cancel::leave_ftp_during_list_closes_both_channels",
)
SHARED = (
    "script:mounted-cancel", "script:model-contracts", "script:report-cancel",
    "script:review-cancel", "script:restore-progress", "script:permissions-progress",
    "script:cancel-pressure", "script:cancel-recent", "script:cancel-s3",
    "script:ownership-kvm-policy", "script:archive-interrupt", "script:portal-trash",
    "script:archive-mount", "script:gvfs-deadline", "script:mount-probe-app",
    "script:long-cancel", "script:cancel-search", "script:cancel-peers",
    "script:cancel-nfs", "script:cancel-mtp", "script:cancel-sftp",
)
ENGINE = (
    "script:cancel-connect", "script:cancel-io", "script:cancel-create-file",
    "script:cancel-mkdir", "script:cancel-copy-window",
)
PRODUCT = (
    "script:places-progress",
    "rust:hics-fm-qt:bookmarks::tests::cancelled_synced_bookmark_stage_preserves_old_or_absent_target",
    "rust:hics-fm-qt:bookmarks::tests::cancelled_bookmark_change_preserves_file_and_releases_lock",
    "rust:hics-fm-qt:bookmarks::edit_keeps_directory_and_refuses_a_replaced_lock",
    "rust:hics-fm-qt:places::section_state_is_bounded_and_never_redirects",
    "script:batch-cancel", "script:extract-progress", "script:namespace-cancel", "script:mount-keyboard", "script:archive-open", "script:report-operations", "script:mime-normal", "script:mime-reduced",
    "rust:hics-fm-qt:properties::tests::mime_cancellation_keeps_sibling_reads_and_rejects_replaced_work",
    "script:search-cancel-frame",
    "script:settings-stop",
    "rust:hics-fm-qt:preferences::tests::cancelled_preferences_and_presets_keep_committed_policy",
    "script:archive-progress", "script:network-connect-button", "script:network-connect-escape", "script:network-transfer",
    "script:quickview-progress",
    "script:recent-progress", "script:templates-progress", "script:ownership-kvm-cancel",
    "gui:VIEWS", "gui:TRASH", "gui:REPORT", "gui:RECOVERY", "gui:RECENT", "gui:PATTERN",
    "gui:PLACES", "gui:PREFERENCES", "gui:PERMISSIONS", "gui:ACL", "gui:MIME",
    "gui:CONFLICT_DECISIONS", "gui:STORAGE", "gui:SPLIT", "script:ux-cancel-frames",
    "rust:hics-fm-qt:model::refresh::tests::deferred_refresh_preserves_manual_cancel_until_required_work_arrives",
    "rust:hics-fm-qt:model::refresh::tests::hard_refresh_keeps_space_probe_without_making_required_work_cancellable",
    "rust:hics-fm-qt:model::refresh::tests::navigation_revokes_the_previous_refresh_timer_even_with_the_same_serial",
)


def mandatory(key):
    if key == "REQ-UX-003":
        return {*SHARED, *PRODUCT}
    if key == "REQ-ENG-065":
        workers = {f"rust:hics-fm-{package}:{test}"
                   for package, tests in WORKERS.items() for test in tests}
        return workers.union(SHARED, ENGINE)
    return set()


def commands(out, binary, cases, selected):
    py = [sys.executable, "-B"]
    cargo = ["cargo", "test", "--offline", "--locked", "-p"]
    smoke = [*py, "scripts/batch-rename-smoke.py", "--binary", binary]
    isolated = ["-u", "HICS_SFTP_GUI_CASE", "-u", "HICS_SFTP_FREEZE"]
    guest = ["HICS_NFS_BENCH=0", "HICS_NFS_SQUASH=0"]
    # Reuse the normal visual pass for the primary locale, including its human review.
    alternate = "ru" if "OWNER" in cases else "en"
    return {
        "script:report-cancel": ["bash", "qa/report-cancel/run.sh", binary, out/"report-cancel"],
        "script:places-progress": ["bash", "qa/places-progress/run.sh", binary, out/"places-progress"],
        "script:report-operations": ["bash", "qa/report-cancel/run.sh", binary, out/"report-operations", "operations"],
        **{f"script:mime-{name}": ["env", f"HICS_FM_REDUCED_MOTION={flag}", "HICS_FM_SMOKE_PROPERTIES=1",
                                 "HICS_FM_SMOKE_DETECT_TYPE=1", *py, "scripts/gui-smoke.py", "--binary", binary,
                                 "--output", out/f"mime-{name}.png"] for flag, name in enumerate(("normal", "reduced"))},
        "script:review-cancel": ["bash", "qa/report-cancel/run.sh", binary, out/"review-cancel", "review"],
        "script:quickview-progress": ["bash", "qa/ux-preview/run.sh", binary, out/"quickview-progress"],
        "script:search-cancel-frame": ["bash", "qa/search-cancel/run.sh", binary, out/"search-cancel-frame"],
        "script:settings-stop": ["bash", "qa/ux-settings/run.sh", binary, out/"settings-stop"],
        "script:archive-progress": [*py, "qa/archive-progress/run.py", binary, out/"archive-progress"],
        "script:network-transfer": ["bash", "qa/keyboard/retry-network.sh", binary, out/"network-transfer", "transfer"],
        **{f"script:network-connect-{mode}": ["bash", "qa/keyboard/retry-network.sh", binary,
                                           out/f"network-connect-{mode}", mode] for mode in ("button", "escape")},
        "script:recent-progress": ["bash", "qa/recent-progress/run.sh", binary, out/"recent-progress"],
        "script:templates-progress": ["bash", "qa/template-cancel/run.sh", binary, out/"templates-progress"],
        "script:restore-progress": ["bash", "qa/restore-progress/run.sh", binary, out/"restore-progress"],
        "script:batch-cancel": ["bash", "qa/batch-cancel/run.sh", binary, out/"batch-cancel"],
        "script:extract-progress": [*py, "qa/extract-progress/run.py", binary, out/"extract-progress"],
        "script:archive-open": ["bash", "qa/archive-open/run.sh", binary, out/"archive-open"],
        "script:mount-keyboard": [*py, "qa/keyboard/storage-devices.py", binary, out/"mount-keyboard"],
        "script:namespace-cancel": ["bash", "qa/namespace-cancel/run.sh", binary, out/"namespace-cancel"],
        "script:permissions-progress": ["bash", "qa/permissions-progress/run.sh", binary, out/"permissions-progress"],
        "script:cancel-connect": [*cargo, "hics-fm-storage", "--features", "network-acceptance", "--lib",
                                  "--", "--exact", "--show-output", *CONNECT],
        "script:cancel-copy-window": [*cargo, "hics-fm-backend-local", "--test", "copy_window",
                                      "--", "--exact", "--show-output", WINDOW],
        "script:cancel-io": [*cargo, "hics-fm-backend-local", "--lib", "--", "--exact", "--show-output", IO],
        "script:cancel-create-file": [*cargo, "hics-fm-ops", "--test", "create_file", "--", "--exact",
                                      "--show-output", PUBLICATION],
        "script:cancel-mkdir": [*cargo, "hics-fm-ops", "--test", "mkdir_checked", "--", "--exact",
                                "--show-output", PUBLICATION],
        "script:cancel-search": [*py, "scripts/test-search-cancel.py"],
        "script:cancel-peers": [*py, "qa/cancel-routes/peers.py", binary.parent, out],
        "script:cancel-nfs": ["env", "-u", "HICS_GVFS_MTP_PACKAGE", *guest, "HICS_NATIVE_ONLY=0",
                              "bash", "scripts/test-mounted-network.sh"],
        "script:cancel-mtp": ["env", *guest, "HICS_NATIVE_ONLY=1", "bash", "scripts/test-mounted-network.sh"],
        "script:cancel-sftp": ["env", *isolated, "-u", "HICS_ISOLATED_SFTP", "-u", "HICS_GVFS_GUI_CASE",
                               "-u", "HICS_BRIDGE_CASE", "cargo", "run", "--offline", "--locked",
                               "-p", "hics-fm-storage", "--example", "sftp_acceptance"],
        "script:cancel-pressure": ["env", "HICS_FM_TEST_NETWORK_PRESSURE=1", *smoke, "--flow", "storage",
                                   "--locale", "en", "--output", out/"cancel-pressure"],
        "script:cancel-recent": [*smoke, "--flow", "recent", "--locale", "ru", "--output", out/"cancel-recent"],
        "script:cancel-s3": [*smoke, "--flow", "s3", "--locale", "en", "--output", out/"cancel-s3"],
        "script:ux-cancel-frames": [*py, "qa/cancel-routes/ux.py", binary, out, "--alternate", alternate,
                                    "--mode", selected],
    }


MARKERS = {
    "script:review-cancel": ("PASS report cancellation review late delivery suppressed",),
    "script:recent-progress": ("PASS recent button cancel and retry", "PASS recent escape cancel and retry"),
    "script:templates-progress": ("PASS template button cancel and retry", "PASS template escape cancel and retry"),
    "script:restore-progress": ("PASS restore cancellation button", "PASS restore cancellation escape"),
    "script:permissions-progress": tuple("PASS permissions late cancel " + kind
                                         for kind in ("mode", "acl", "acl-escape")),
    "script:cancel-peers": ("PASS pending UDisks2 Mount cancelled, same volume refreshed",
                            "PASS multipart cancelled at part 2, original UploadId aborted once"),
    "script:cancel-pressure": ("PASS storage under network saturation", "PASS: private storage lifecycle"),
    "script:cancel-recent": ("PASS: partial XBEL, missing target, reveal",),
    "script:cancel-s3": ("PASS: one UploadId, lost part 2 response, offsets and bytes verified",
                         "PASS: S3 paging, prefix, preview and download"),
    "script:cancel-mtp": ("PASS: MTP cancel with unpublished stage and reopen",
                          "PASS: MTP picker generation, folder identity and invalidation",
                          "PASS: MTP cached generation invalidated and new object listed"),
    "script:cancel-nfs": tuple(f"PASS: mounted {mode} {result}" for mode in ("cancel", "timeout")
                               for result in ("local copy during child stall", "returned slots and reaped child")),
    "script:cancel-sftp": (
        "PASS: SFTP upload lost acknowledgement, digest, changed prefix, cleanup after refusal and cancellation",
        "PASS: stalled READ, cancellation and host key revalidation",
        "PASS: isolated SSH host verification, SFTP authentication, agent, preview, upload, copy, download and no-clobber",
    ),
    "script:cancel-search": ("Created 500000 files", "test execution::tests::cancel_disk_walk ... ok"),
}
SPECIAL_TESTS = {
    "script:cancel-io": (IO,),
    "script:cancel-copy-window": (WINDOW,),
    "script:cancel-connect": CONNECT,
    "script:cancel-create-file": (PUBLICATION,),
    "script:cancel-mkdir": (PUBLICATION,),
}
STAGES = {"script:places-progress", "script:batch-cancel", "script:extract-progress", "script:namespace-cancel", "script:mount-keyboard", "script:archive-open", "script:report-operations", "script:mime-normal", "script:mime-reduced",
          "script:search-cancel-frame", "script:settings-stop", "script:archive-progress", "script:network-connect-button", "script:network-connect-escape", "script:network-transfer", "script:quickview-progress", *MARKERS, *SPECIAL_TESTS, "script:report-cancel", "script:ux-cancel-frames"}


def require(value, message):
    if not value:
        raise ValueError(message)


def duration_ns(value):
    from decimal import Decimal
    match = re.fullmatch(r"([0-9]+(?:\.[0-9]+)?)(ns|µs|ms|s)", value)
    require(match, f"invalid Rust duration {value}")
    return Decimal(match[1]) * {"ns": 1, "µs": 1000, "ms": 10**6, "s": 10**9}[match[2]]


def audit_connect(lines):
    # tests/network/leave.rs prints the isolated libtest child's stdout.
    # Only its own stdout section may contain a second successful leave test.
    lines = [line for line in lines if line]
    # acceptance.stage_stderr appends repr(bytes) after the complete libtest
    # stdout. Never let a diagnostic supply a test name or a missing summary.
    while lines and lines[-1].startswith("[stderr] "):
        encoded = lines.pop().removeprefix("[stderr] ")
        require(encoded.startswith(("b'", 'b"')), "cancel-connect: invalid stderr prefix")
        try:
            fragment = ast.literal_eval(encoded)
        except (ValueError, SyntaxError) as error:
            raise ValueError("cancel-connect: malformed stderr") from error
        require(isinstance(fragment, bytes) and repr(fragment) == encoded,
                "cancel-connect: invalid stderr encoding")
    require(not any(line.startswith("[stderr] ") for line in lines),
            "cancel-connect: interleaved stderr")
    sections = [i for i, line in enumerate(lines) if line == "successes:"]
    require(len(sections) == 2, "cancel-connect: missing or duplicate stdout boundary")
    start, end = sections
    outer = lines[:start]
    results = [line for line in outer if line.startswith(("running ", "test "))]
    require(results[:1] == ["running 3 tests"]
            and sorted(results[1:]) == sorted(f"test {name} ... ok" for name in CONNECT),
            "cancel-connect: unexpected outer test list")
    require(sorted(lines[end + 1:-1]) == sorted("    " + name for name in CONNECT),
            "cancel-connect: incorrect successes list")

    def summary(line, count):
        require(re.fullmatch(rf"test result: ok\. {count} passed; 0 failed; 0 ignored; 0 measured"
                             r"; [0-9]+ filtered out; finished in [0-9]+(?:\.[0-9]+)?s", line), line)

    summary(lines[-1], 3)
    blocks = {}
    for line in lines[start + 1:end]:
        header = re.fullmatch(r"---- (.+) stdout ----", line)
        if header:
            name = header[1]
            require(name in CONNECT and name not in blocks, f"unexpected stdout: {name}")
            blocks[name] = []
        else:
            require(blocks, f"unscoped stdout: {line}")
            blocks[name].append(line)
    require(set(blocks) == set(CONNECT), "cancel-connect: missing stdout")
    leave, greeting, listing = CONNECT
    child = blocks[leave]
    require(len(child) == 8 and child[0] == "running 1 test" and child[-2] == f"test {leave} ... ok",
            "cancel-connect: invalid isolated test")
    summary(child[-1], 1)
    for protocol, line in zip(("s3", "davs", "smb", "ftps", "ftp"), child[1:-2], strict=True):
        prefix = f"{protocol} zero in-flight and peer closed in "
        require(line.startswith(prefix) and duration_ns(line[len(prefix):]) <= 100_000_000, line)
    for name, prefix in ((greeting, "FTP closed in "), (listing, "FTP control and data closed in ")):
        line, = blocks[name]
        require(line.startswith(prefix) and duration_ns(line[len(prefix):]) <= 100_000_000, line)


def audit(stage, text):
    require(stage in STAGES, f"unknown cancellation stage {stage}")
    lines = text.splitlines()
    require(not any(line.startswith(("SKIPPED ", "FAIL ", "FAIL:", "Traceback ")) for line in lines),
            f"{stage}: skipped or failed probe")

    def values(prefix, count=1):
        found = [line[len(prefix):] for line in lines if line.startswith(prefix)]
        require(len(found) == count, f"{stage}: expected {count} lines starting with {prefix}")
        return found

    for marker in MARKERS.get(stage, ()):
        require(lines.count(marker) == 1, f"{stage}: missing or duplicate {marker}")
    if stage == "script:places-progress":
        require(lines, "no places evidence")
        check = runpy.run_path(str(Path(__file__).resolve().parents[1] / "qa/places-progress/check.py"))
        check["verify_summary"](lines)
    elif stage == "script:batch-cancel":
        rows = [s for s in lines if s.startswith(("UX003 ", "PASS batch "))]
        require(len(rows) == 2 and rows[-1] == "PASS batch apply button staged=1 restored=1 published=0",
                "expected batch rollback before publication")
        frame_deadline(rows[0], "UX003 batch-apply button")
    elif stage == "script:extract-progress":
        rows = [s for s in lines if s.startswith(("extract-", "PASS extract-progress"))]
        require(len(rows) == 7 and rows[-1] == "PASS extract-progress 2/2 real-sync cancelled before publication",
                "expected complete extract proof")
        for reduced, motion in enumerate(("normal", "reduced")):
            prefix = f"extract-{motion}"
            frame_deadline(rows.pop(0), f"{prefix} UX003 archive extract")
            hold = re.fullmatch(rf"{prefix} HOLD archive extract after_sync_ns=([0-9]+) reduced={reduced}", rows.pop(0))
            require(hold and int(hold[1]) > 200_000_000, f"invalid sync hold {prefix}")
            require(rows.pop(0) == f"{prefix} PASS archive extract sync-held UI-stop unpublished undo-bytes",
                    f"incomplete extract stop {prefix}")
    elif stage == "script:archive-open":
        rows = [line for line in lines if line.startswith(("UX003 ", "PASS archive open"))]
        require(len(rows) == 2 and rows[-1] == "PASS archive open held cancelled back retry inside.txt",
                "missing or duplicate archive open and retry proof")
        frame_deadline(rows[0], "UX003 archive-open escape")
    elif stage == "script:mount-keyboard":
        rows = [line for line in lines if line.startswith(("UX003 ", "PASS keyboard mount"))]
        require(len(rows) == 2 and rows[-1] == "PASS keyboard mount denied retry busy unmount eject and private bus trace",
                "missing or duplicate UDisks cancel and retry proof")
        frame_deadline(rows[0], "UX003 mount keyboard")
    elif stage == "script:namespace-cancel":
        events = [line for line in lines if line.startswith(("UX003 ", "PASS namespace "))]
        require(len(events) == 12, "expected six namespace frame/result pairs")
        for route in ("mkdir", "create", "rename"):
            for mode in ("button", "escape"):
                frame_deadline(events.pop(0), f"UX003 {route} {mode}")
                require(events.pop(0) == f"PASS namespace {route} {mode} held cancel retry",
                        f"missing namespace cancellation and retry: {route} {mode}")
    elif stage in ("script:mime-normal", "script:mime-reduced"):
        event, = values("PASS UX-003 MIME progress_ns=")
        stamp = re.fullmatch(r"([0-9]+) cancel stale-rejected sibling-crc32c retry-png", event)
        require(stamp and 0 < int(stamp[1]) <= 200_000_000, "invalid MIME cancellation proof")
        require(lines.count("PASS: properties Detect type used content magic for extensionless hdr") == 1,
                "missing MIME positive control")
    elif stage in ("script:report-operations", "script:review-cancel"):
        records = [line for line in lines if line.startswith(("UX003 review", "PASS report cancellation"))]
        review = stage == "script:review-cancel"
        require(len(records) == (2 if review else 3), "missing or duplicate report evidence")
        verify = runpy.run_path(str(Path(__file__).resolve().parents[1] / "qa/report-cancel/check.py"))["verify"]
        if review:
            verify("review", text)
        else:
            for mode, line in zip(("search", "page", "export"), records, strict=True):
                verify(mode, line)
    elif stage == "script:search-cancel-frame":
        trace = runpy.run_path(str(Path(__file__).resolve().parents[1] / "qa/search-cancel/verify.py"))["trace"]
        records = [line for line in lines if line.startswith(("HELD ", "UX003 ", "CANCEL ", "RETRY ", "REPLACE ", "PASS "))]
        require(len(records) == 13 and records[-1] == "PASS UX003 search button escape frame retry stale-reply",
                "missing search cancellation events")
        for mode, group in (("button", records[:6]), ("escape", records[6:12])):
            pid = re.search(r" pid=([0-9]+) ", group[0])
            require(pid, "missing held worker")
            trace("\n".join(group), mode, pid[1])
    elif stage == "script:settings-stop":
        records = [line for line in lines if line.startswith(("HELD settings ", "UX003 ", "PASS settings "))]
        require(len(records) == 12, "incomplete settings proof")
        for mode in ("setting", "save", "remove", "compare"):
            hold = re.fullmatch(rf"HELD settings {mode} duration_ns=([0-9]+)", records.pop(0))
            require(hold and int(hold[1]) > 200_000_000, f"invalid settings hold {mode}")
            frame_deadline(records.pop(0), f"UX003 settings {mode}")
            require(records.pop(0) == f"PASS settings {mode} cancel and retry", f"missing settings retry {mode}")
    elif stage == "script:archive-progress":
        archive_progress(lines)
    elif stage == "script:network-transfer":
        rows = [line for line in lines if line.startswith(("UX003 ", "PASS UX003 "))]
        require(len(rows) == 2 and rows[-1] == "PASS UX003 network davs transfer cancelled unpublished",
                "missing or duplicate transfer progress")
        frame_deadline(rows[0], "UX003 davs transfer")
    elif stage.startswith("script:network-connect-"):
        mode = stage.rsplit("-", 1)[1]
        records = [line for line in lines if line.startswith(("UX003 ", "PASS UX003 "))]
        outcome = "disconnected" if mode == "button" else "late-attempt"
        require(len(records) == 3 and records[-1] == f"PASS UX003 network davs {mode} {outcome} retry",
                "missing or duplicate connection progress")
        frame_deadline(records[0], f"UX003 davs {mode}")
        frame_deadline(records[1], "UX003 davs retry")
    elif stage == "script:quickview-progress":
        verify = runpy.run_path(str(Path(__file__).resolve().parents[1] / "qa/ux-preview/check.py"))["verify"]
        summary = "PASS UX003 QuickView control escape mouse worker-exit next-frame"
        require(lines.count(summary) == 1 and lines[-1] == summary, "missing or duplicate preview summary")
        records = [line for line in lines if line.startswith(
            ("UX003 ", "REAPED ", "SUCCESSOR ", "WORKER ", "PASS QuickView "))]
        require(len(records) == 14, "missing or duplicate preview evidence")
        for mode, group in (("control", records[:4]), ("escape", records[4:9]), ("mouse", records[9:])):
            verify(mode, "\n".join(group))
    elif stage == "script:cancel-connect":
        audit_connect(lines)
    elif stage in SPECIAL_TESTS:
        expected = SPECIAL_TESTS[stage]
        for test in expected:
            require(lines.count(f"test {test} ... ok") == 1, f"{stage}: missing or duplicate test {test}")
        summary, = values("test result: ")
        require(summary.startswith(f"ok. {len(expected)} passed; 0 failed; 0 ignored;"), summary)
    elif stage in ("script:report-cancel", "script:permissions-progress", "script:restore-progress", "script:templates-progress", "script:recent-progress"):
        if stage == "script:report-cancel":
            prefix, actions = "PASS report cancellation", ("button", "escape")
        else:
            route = stage.removeprefix("script:").removesuffix("-progress")
            prefix = f"UX003 {route}"
            actions = ("mode", "acl", "acl-escape") if route == "permissions" else ("button", "escape")
            values("UX003 ", len(actions))
        for action in actions:
            stamp, = values(f"{prefix} {action} ready_ns=")
            pair = re.fullmatch(r"([0-9]+) frame_ns=([0-9]+)", stamp)
            require(pair and 0 < int(pair[1]) <= int(pair[2]) <= 200_000_000,
                    f"invalid {action} timing: {stamp}")
    elif stage == "script:cancel-search":
        sample, = values("walk cancellation after 5000 entries: ")
        require(sample.startswith("[") and sample.endswith("]"), sample)
        times = sample[1:-1].split(", ")
        require(len(times) == 5 and all(duration_ns(t) < 100_000_000 for t in times), sample)
    elif stage == "script:cancel-sftp":
        elapsed, = values("PASS: cancelled READDIR, peer observed transport close, zero in flight in ")
        require(duration_ns(elapsed) <= 100_000_000, elapsed)
    elif stage == "script:cancel-nfs":
        before, after = values("PASS: mounted live ", 2)
        duration_ns(before)
        duration_ns(after)
        cancelled, = values("PASS: frozen NFS copy cancelled ")
        require(duration_ns(cancelled) < 2_000_000_000, cancelled)
        # Mounted timings include reap. The guest checks the request deadline separately.
        order = ["PASS: mounted live " + before]
        for mode in ("cancel", "timeout"):
            prefix = f"PASS: mounted {mode} "
            times = [s for s in values(prefix, 3) if s and s[0].isdigit()]
            require(len(times) == 1, f"missing {mode} timing")
            total = duration_ns(times[0])
            require(total < 2_000_000_000 if mode == "cancel" else 30_000_000_000 <= total < 33_000_000_000,
                    f"invalid elapsed time including cleanup: {mode} {total}")
            order.extend([prefix + "returned slots and reaped child", prefix + times[0]])
        order.append("PASS: mounted live " + after)
        cursor = -1
        for line in order:
            cursor = lines.index(line, cursor + 1)
    elif stage == "script:ux-cancel-frames":
        locale, = values("UX003 alternate ")
        require(re.fullmatch(r"(ru|en) [0-9a-f]{64}", locale), locale)
        listing = (1, 2, 3, 4, 6, 7, 8, 9, 11, 12, 13, 14, 21, 22, 23, 24)
        values("UX003 listing-cancel/", count=len(listing))
        for group, modes in (("listing-cancel", listing), ("mounted-cancel", (1, 2, 5)),
                             ("trash-cancel", (1, 2))):
            for mode in modes:
                stamp, = values(f"UX003 {group}/{mode} ")
                require(re.fullmatch("[0-9]+ [0-9]+", stamp), stamp)
                ready, frame = map(int, stamp.split())
                minimum = 1 if group == "trash-cancel" else 175_000_000
                require(minimum <= ready <= frame <= 200_000_000, f"{group}/{mode}: {stamp}")


def frame_deadline(line, name):
    stamp = re.fullmatch(re.escape(name) + r" ready_ns=([0-9]+) frame_ns=([0-9]+)", line)
    require(stamp and 0 < int(stamp[1]) <= int(stamp[2]) <= 200_000_000,
            f"missing or late frame for {name}: {line}")


def copy_progress(text, summary):
    rows = [s for s in text.splitlines() if s.startswith(("UX003 ", "PASS copyCancel", "PASS: long real copy"))]
    require(len(rows) == 3 and rows[-1] == summary, "missing or duplicate copy evidence")
    frame_deadline(rows[0], "UX003 copy button")
    counts = re.fullmatch(r"PASS copyCancel button phase=4 sources=([0-9]+) copied=([0-9]+) verified bytes and cleanup", rows[1])
    require(counts and 514 <= int(counts[1]) <= 1026 and 0 < int(counts[2]) < int(counts[1]),
            "invalid partial copy result")


def archive_progress(lines):
    rows = [s for s in lines if "UX003 archive" in s or "HOLD archive" in s or "PASS archive" in s]
    require(len(rows) == 25 and rows[-1] == "PASS archive-progress 8/8 real-sync cancelled before publication",
            "expected complete archive proof")
    for mode in ("tar", "aes", "add-tar", "add-zip"):
        for reduced, motion in enumerate(("normal", "reduced")):
            prefix = f"{mode}-{motion}"
            frame_deadline(rows.pop(0), f"{prefix} UX003 archive {mode}")
            hold = re.fullmatch(rf"{prefix} HOLD archive {mode} after_sync_ns=([0-9]+) reduced={reduced}", rows.pop(0))
            require(hold and int(hold[1]) > 200_000_000, f"invalid sync hold {prefix}")
            require(rows.pop(0) == f"{prefix} PASS archive {mode} sync-held UI-stop status=3 unpublished part-removed",
                    f"incomplete archive stop {prefix}")
