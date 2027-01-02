"""Additional REQ-ENG-065 probes, grouped by the operation under test."""

OPERATIONS = {
    "projection": (
        "rust:dpfm-core:filter::tests::cancelled_filter_preserves_last_complete_projection",
        "rust:dpfm-qt:model::ordering::tests::projection::cancelled_sort_discards_partial_merge",
        "rust:dpfm-qt:model::ordering::tests::projection::cancelled_projection_stops_sparse_scan_and_discards_tail",
    ),
    "search": (
        "rust:dpfm-search:provider::tests::cancelled_provider_decode_discards_prefix_and_preserves_original_ranks",
        "rust:dpfm-search:tests::cancelled_disabled_index_cleanup_stops_search_and_maintenance",
        "rust:dpfm-search:scope::tests::cancellation_precedes_root_io",
        "rust:dpfm-search:execution::tests::marker_cycles_and_cancelled_traversal",
        "rust:dpfm-search:execution::tests::branch_depth_bytes_exclusions_and_cancellation",
    ),
    "listing": (
        "script:listing-cancel",
        "rust:dpfm-qt:model::templates::tests::cancelled_template_picker_stops_stream_and_rejects_late_rows",
        "rust:dpfm-vfs:cancelled_listing_never_publishes_buffered_rows",
        "rust:dpfm-backend-local:cancellation_releases_a_backpressured_producer",
        "script:gvfs-deadline",
    ),
    "trash": (
        "script:trash-cancel",
        "rust:dpfm-qt:trash_model::tests::purge_stop_reaches_waiting_worker_without_cancelling_siblings_on_cleanup",
    ),
    "mounted volumes": (
        "script:mount-probe-app",
        "rust:dpfm-storage:shares::isolated::tests::completion_loses_to_cancellation_or_expiry",
        "rust:dpfm-storage:shares::isolated::tests::stall_is_killed_and_reaped_before_budget_is_returned",
        "rust:dpfm-storage:shares::isolated::tests::cancellation_stops_running_reader_and_returns_budget",
        "rust:dpfm-vfs:mounts::priority::tests::priority_is_local_nested_and_cancellable",
    ),
    "mutations": (
        "rust:dpfm-backend-archive:edit::parallel::tests::changed_second_input_and_cancelled_writer_stop_the_pair",
        "rust:dpfm-qt:bookmarks::import::tests::cancelled_gtk_import_stops_between_records",
        "rust:dpfm-qt:bookmarks::tests::cancelled_bookmark_import_stops_duplicate_only_merge",
        "rust:dpfm-vfs:queued_blocking_request_cannot_mutate_after_parent_cancellation",
        "rust:dpfm-ops:paused_copy_allows_unrelated_work_and_cancels_within_one_second",
        "rust:dpfm-ops:replacement_directory_cancellation_and_journal_capacity_prevent_unlink",
        "rust:dpfm-backend-archive:cancellation_at_first_last_compressible_and_finish_never_publishes",
    ),
}


def stages(common):
    """Keep the shared copy/stream checkpoints alongside operation-specific checks."""
    return tuple(dict.fromkeys((*common, *(stage for group in OPERATIONS.values() for stage in group))))
