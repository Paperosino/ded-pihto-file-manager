"""Additional REQ-ENG-065 probes, grouped by the operation under test."""

OPERATIONS = {
    "projection": (
        "rust:hics-fm-core:filter::tests::cancelled_filter_preserves_last_complete_projection",
        "rust:hics-fm-qt:model::ordering::tests::projection::cancelled_sort_discards_partial_merge",
        "rust:hics-fm-qt:model::ordering::tests::projection::cancelled_projection_stops_sparse_scan_and_discards_tail",
    ),
    "search": (
        "rust:hics-fm-search:provider::tests::cancelled_provider_decode_discards_prefix_and_preserves_original_ranks",
        "rust:hics-fm-search:tests::cancelled_disabled_index_cleanup_stops_search_and_maintenance",
        "rust:hics-fm-search:scope::tests::cancellation_precedes_root_io",
        "rust:hics-fm-search:execution::tests::marker_cycles_and_cancelled_traversal",
        "rust:hics-fm-search:execution::tests::branch_depth_bytes_exclusions_and_cancellation",
    ),
    "listing": (
        "script:listing-cancel",
        "rust:hics-fm-qt:model::templates::tests::cancelled_template_picker_stops_stream_and_rejects_late_rows",
        "rust:hics-fm-vfs:cancelled_listing_never_publishes_buffered_rows",
        "rust:hics-fm-backend-local:cancellation_releases_a_backpressured_producer",
        "script:gvfs-deadline",
    ),
    "trash": (
        "script:trash-cancel",
        "rust:hics-fm-qt:trash_model::tests::purge_stop_reaches_waiting_worker_without_cancelling_siblings_on_cleanup",
    ),
    "mounted volumes": (
        "script:mount-probe-app",
        "rust:hics-fm-storage:shares::isolated::tests::completion_loses_to_cancellation_or_expiry",
        "rust:hics-fm-storage:shares::isolated::tests::stall_is_killed_and_reaped_before_budget_is_returned",
        "rust:hics-fm-storage:shares::isolated::tests::cancellation_stops_running_reader_and_returns_budget",
        "rust:hics-fm-vfs:mounts::priority::tests::priority_is_local_nested_and_cancellable",
    ),
    "mutations": (
        "rust:hics-fm-backend-archive:edit::parallel::tests::changed_second_input_and_cancelled_writer_stop_the_pair",
        "rust:hics-fm-qt:bookmarks::import::tests::cancelled_gtk_import_stops_between_records",
        "rust:hics-fm-qt:bookmarks::tests::cancelled_bookmark_import_stops_duplicate_only_merge",
        "rust:hics-fm-vfs:queued_blocking_request_cannot_mutate_after_parent_cancellation",
        "rust:hics-fm-ops:paused_copy_allows_unrelated_work_and_cancels_within_one_second",
        "rust:hics-fm-ops:replacement_directory_cancellation_and_journal_capacity_prevent_unlink",
        "rust:hics-fm-backend-archive:cancellation_at_first_last_compressible_and_finish_never_publishes",
    ),
}


def stages(common):
    """Keep the shared copy/stream checkpoints alongside operation-specific checks."""
    return tuple(dict.fromkeys((*common, *(stage for group in OPERATIONS.values() for stage in group))))
