// Message catalog for texts that originate in Rust.
//
// The spec forbids translatable strings in the Rust core (REQ-I18N-002): the backend and
// the Qt bridge report a *code* plus parameters, and the text is produced here, where
// lupdate sees it under the single context `Hics::Files::Errors`.
//
// Codes are stable identifiers, never display text. A code with no entry here falls back
// to a translatable "unexpected problem" sentence that names the code for bug reports,
// instead of leaking a bare identifier or an empty string.
#include "messages.h"

#include <QCoreApplication>
#include <QStringList>

namespace {
// lupdate derives the context from the enclosing namespace of a `tr()` call, which is
// `hics` here; the catalog therefore stores these messages under that context. The spec's
// document name for the group is `Hics::Files::Errors` (see docs/implementation/I18N.md).
constexpr char kContext[] = "hics";
constexpr char kArgSeparator[] = "\x1f";

QString tr(const char* source)
{
    return QCoreApplication::translate(kContext, source);
}

/// Plural variant: Qt selects the `numerusform` for `count`.
QString trn(const char* source, int count)
{
    return QCoreApplication::translate(kContext, source, nullptr, count);
}

} // namespace

namespace hics {
QString hics_message(const QString& code, const QString& arguments)
{
    const QString key = code;
    static constexpr struct {const char* code; const char* source;} plain[] = {
        {"trash_append_only", QT_TRANSLATE_NOOP("hics", "This object is append-only and cannot be removed.")},
        {"trash_immutable", QT_TRANSLATE_NOOP("hics", "The immutable flag prevents removing this object.")},
        {"invalid_entry_name", QT_TRANSLATE_NOOP("hics", "A name cannot be empty, be “.” or “..”, or contain / or NUL.")},
        {"rename_permission", QT_TRANSLATE_NOOP("hics", "You do not have permission to rename items in this folder.")},
        {"create_file_permission", QT_TRANSLATE_NOOP("hics", "You do not have permission to create a file here.")},
        {"create_directory_permission", QT_TRANSLATE_NOOP("hics", "You do not have permission to create a folder here.")},
        {"rename_source_changed", QT_TRANSLATE_NOOP("hics", "The source changed or its identity could not be confirmed. The rename was refused. Your draft was kept; cancel editing, refresh the folder and select the object again.")},
        {"rename_source_missing", QT_TRANSLATE_NOOP("hics", "The item no longer exists. Cancel editing and refresh the folder.")},
        {"namespace_recovery_required", QT_TRANSLATE_NOOP("hics", "The journal needs recovery. No new file change was started.")},
        {"rename_draft_stale", QT_TRANSLATE_NOOP("hics", "The source changed or disappeared. Your draft was kept; cancel editing and select the object again.")},
        {"source_changed", QT_TRANSLATE_NOOP("hics", "The source has changed. Refresh the folder and select the object again.")},
        {"paste_source_unavailable", QT_TRANSLATE_NOOP("hics", "The source is unavailable or its identity could not be confirmed. This item was skipped.")},
        {"paste_moved", QT_TRANSLATE_NOOP("hics", "Moved.")},
        {"move_retained_unknown", QT_TRANSLATE_NOOP("hics", "Not confirmed; inspect the operation journal.")},
        {"acl_invalid", QT_TRANSLATE_NOOP("hics", "The ACL is invalid. Keep one owner, group and other entry; named entries require a mask; duplicate entries and unknown ids are not allowed.")},
        {"acl_unsupported", QT_TRANSLATE_NOOP("hics", "This filesystem does not support ACLs.")},
        {"acl_permission", QT_TRANSLATE_NOOP("hics", "You do not have permission to change this ACL. Ask the owner or an administrator.")},
        {"acl_changed", QT_TRANSLATE_NOOP("hics", "The ACL or the object changed while the editor was open. Reopen Properties and try again.")},
        {"acl_read_only", QT_TRANSLATE_NOOP("hics", "The volume is mounted read-only, so its ACL cannot be changed.")},
        {"acl_refused", QT_TRANSLATE_NOOP("hics", "The filesystem refused the ACL change.")},
        {"acl_unavailable", QT_TRANSLATE_NOOP("hics", "ACL editing is not available for this object.")},
        {"filter_invalid_regex", QT_TRANSLATE_NOOP("hics", "Invalid or overly complex regular expression.")},
        {"filter_invalid_glob", QT_TRANSLATE_NOOP("hics", "The glob pattern is not valid.")},
        {"filter_normalization_failed", QT_TRANSLATE_NOOP("hics", "Unicode filter text could not be normalized.")},
        {"query.unclosed_quote", QT_TRANSLATE_NOOP("hics", "A quoted search term is not closed.")},
        {"query.unbalanced_parenthesis", QT_TRANSLATE_NOOP("hics", "A bracket is not closed.")},
        {"query.empty_value", QT_TRANSLATE_NOOP("hics", "A value is required after the colon.")},
        {"query.bad_number", QT_TRANSLATE_NOOP("hics", "A size needs a number with a known unit, such as 10M.")},
        {"query.bad_date", QT_TRANSLATE_NOOP("hics", "A date needs the form YYYY-MM-DD or YYYY-MM-DDTHH:MM.")},
        {"query.bad_range", QT_TRANSLATE_NOOP("hics", "The lower bound of a range is above the upper bound.")},
        {"query.too_deep", QT_TRANSLATE_NOOP("hics", "The search has too many nested brackets.")},
    };
    for (const auto& message : plain)
        if (key == QLatin1String(message.code)) return tr(message.source);
    // Positional arguments travel as a unit-separator list so a value may itself contain
    // any other character. Each message below is one whole sentence (REQ-I18N-003).
    const QStringList parts =
        arguments.isEmpty() ? QStringList() : arguments.split(QLatin1String(kArgSeparator));

    //: %1 is a technical diagnostic; the user-facing explanation is translated.
    if (key == QLatin1String("batch_undo_changed")) return tr("Cannot undo the rename because this item changed: %1").arg(parts.value(0));
    if (key == QLatin1String("rename.reserved_device")) return tr("This name is reserved by the file system.");
    if (key == QLatin1String("rename.forbidden_character")) return tr("This character is not allowed on this file system.");
    if (key == QLatin1String("rename.regex_invalid")) return tr("Check the regular expression and its complexity.");
    if (key == QLatin1String("rename.spec_limit")) return tr("The rename rules exceed the size limit.");
    if (key == QLatin1String("rename.duplicate_source")) return tr("The same item was selected twice.");
    if (key == QLatin1String("rename.suffix_overflow")) return tr("No available number for a unique name.");
    //: %1 is diagnostic detail supplied by the operation or system service.
    if (key == QLatin1String("batch_rename_preview_failed")) return tr("Could not preview the selected renames: %1").arg(parts.value(0));
    //: %1 is diagnostic detail supplied by the operation or system service.
    if (key == QLatin1String("batch_rename_failed")) return tr("Could not complete the batch rename: %1").arg(parts.value(0));
    //: %1 is diagnostic detail supplied by the operation or system service.
    if (key == QLatin1String("batch_rename_undo_failed")) return tr("Could not undo the batch rename: %1").arg(parts.value(0));
    //: %1 is the filename length in bytes, %2 the filesystem limit.
    if (key == QLatin1String("entry_name_too_long")) return tr("The name is too long for this folder (%1 bytes, maximum %2 bytes).").arg(parts.value(0), parts.value(1));
    //: %1 is diagnostic detail supplied by the operation or system service.
    if (key == QLatin1String("create_file_failed")) return tr("Could not create the file: %1").arg(parts.value(0));
    //: %1 is the operation ID, %2 the diagnostic detail.
    if (key == QLatin1String("namespace_uncertain")) return tr("The outcome of operation %1 is unconfirmed. Files may have changed. Cancel editing and refresh the folder. %2").arg(parts.value(0), parts.value(1));
    //: %1 is diagnostic detail supplied by the operation or system service.
    if (key == QLatin1String("namespace_worker_failed")) return tr("The engine did not confirm the outcome. Files may have changed. Cancel editing and refresh the folder. %1").arg(parts.value(0));
    //: %1 is diagnostic detail supplied by the operation or system service.
    if (key == QLatin1String("namespace_journal_failed")) return tr("The operation journal is unavailable; no file change was started. %1").arg(parts.value(0));
    //: %1 is diagnostic detail supplied by the operation or system service.
    if (key == QLatin1String("rename_failed")) return tr("Could not rename: %1").arg(parts.value(0));
    //: %1 is diagnostic detail supplied by the operation or system service.
    if (key == QLatin1String("create_directory_failed")) return tr("Could not create the folder: %1").arg(parts.value(0));
    //: %1 is diagnostic detail supplied by the operation or system service.
    if (key == QLatin1String("paste_failed")) return tr("Could not paste this item.\n%1").arg(parts.value(0));
    //: %1 is the operation identifier.
    if (key == QLatin1String("paste_retained")) return tr("The copy was created, but the move was not completed. The source was kept. Operation: %1").arg(parts.value(0));
    //: %1 source, %2 destination, %3 retained location, %4 diagnostic detail.
    if (key == QLatin1String("move_retained_review")) return tr("The copy was created, but the move needs review. Source data was retained; nothing was purged.\nSource: %1\nDestination: %2\nRetained location: %3\n%4").arg(parts.value(0), parts.value(1), parts.value(2), parts.value(3));
    //: %1 is the source and %2 the destination. Where present, %3 gives diagnostic detail.
    if (key == QLatin1String("move_links_incomplete")) return tr("Move stopped. Hard link preservation could not be confirmed. The source was kept at %1. Check the partial copy at %2.\n%3").arg(parts.value(0), parts.value(1), parts.value(2));
    //: %1 is diagnostic detail supplied by the operation or system service.
    if (key == QLatin1String("move_tree_incomplete")) return tr("The move was not completed. Check the source and destination before retrying.\n%1").arg(parts.value(0));
    //: %1 is the source and %2 the destination. Where present, %3 gives diagnostic detail.
    if (key == QLatin1String("move_source_kept")) return tr("The copy was created, but the move was not completed. The source was not removed. Check both locations before retrying.\nSource: %1\nDestination: %2\n%3").arg(parts.value(0), parts.value(1), parts.value(2));
    //: %1 is a folder or file location. Preserve its spelling.
    if (key == QLatin1String("restore_source_done")) return tr("The source was restored to %1. The destination copy was kept.").arg(parts.value(0));
    //: %1 is diagnostic detail supplied by the operation or system service.
    if (key == QLatin1String("restore_source_failed")) return tr("The source restore was not confirmed. Check the operation journal before retrying.\n%1").arg(parts.value(0));
    //: %1 is the recorded claim, %2 the observed path, %3 diagnostic detail.
    if (key == QLatin1String("restore_source_unknown")) return tr("The restore outcome is unknown; no rollback is assumed. Check these locations before reviewing the operation.\nRecorded claim: %1\nLast observed location: %2\n%3").arg(parts.value(0), parts.value(1), parts.value(2));
    if (key == QLatin1String("purge_source_done")) return tr("The reviewed retained payload was permanently removed. The destination copy was kept.");
    //: %1 is diagnostic detail supplied by the operation or system service.
    if (key == QLatin1String("purge_source_failed")) return tr("The retained-source purge was refused or not confirmed. Check the operation journal and the retained location before retrying.\n%1").arg(parts.value(0));
    //: %1 is the recorded payload, %2 the last observed location, %3 diagnostic detail.
    if (key == QLatin1String("purge_source_unknown")) return tr("The purge outcome is unknown; no rollback is assumed. Check the retained payload and journal before reviewing the operation.\nRecorded payload: %1\nLast observed location: %2\n%3").arg(parts.value(0), parts.value(1), parts.value(2));
    if (key == QLatin1String("invalid_byte_name")) {
        return tr("Invalid byte name. Use \\xHH, \\n, \\r, \\t, \\u{HEX} or \\\\. "
                  "A name cannot contain / or NUL.");
    }
    if (key == QLatin1String("missing_source_identity")) {
        return tr("The source object has no verified identity. Cancel, refresh the folder (F5) "
                  "and select the object again.");
    }
    if (key == QLatin1String("bidi_controls_in_name")) {
        return tr("Remove bidirectional control characters from the new name. "
                  "Ordinary Arabic and Hebrew letters are allowed.");
    }
    if (key == QLatin1String("properties_invalid_uri")) return tr("Cannot show properties for this address.");
    if (key == QLatin1String("copy_target_identity")) return tr("Cannot verify the destination folder’s identity.");
    if (key == QLatin1String("copy_target_kind")) return tr("Choose an existing folder instead of a link or file.");
    //: %1 is diagnostic detail supplied by the operation or system service.
    if (key == QLatin1String("copy_unavailable")) return tr("The destination folder is unavailable. %1").arg(arguments);
    if (key == QLatin1String("copy_paste_changed")) return tr("The destination folder changed. Paste stopped.");
    if (key == QLatin1String("copy_missing_source")) return tr("Refresh the folder and select the item again to confirm its identity.");
    if (key == QLatin1String("copy_folder_identity")) return tr("Cannot verify the folder’s identity.");
    if (key == QLatin1String("copy_limit")) return tr("The copy plan exceeds 100,000 items or 16 MiB of paths. Select fewer items.");
    if (key == QLatin1String("copy_readonly")) return tr("The destination file system is read-only.");
    //: %1 is diagnostic detail supplied by the operation or system service.
    if (key == QLatin1String("copy_lost")) return tr("The destination folder is no longer available. %1").arg(arguments);
    if (key == QLatin1String("copy_special")) return tr("Copying special files is not supported yet.");
    if (key == QLatin1String("copy_invalid_name")) return tr("The source name is invalid.");
    if (key == QLatin1String("copy_empty_result")) return tr("The folder copy returned no results.");
    if (key == QLatin1String("symlink_done")) return tr("Symbolic link created");
    //: %1 is the final link name. Keep the bidi isolates.
    if (key == QLatin1String("symlink_renamed")) return tr("Symbolic link created as ⁨%1⁩").arg(arguments);
    if (key == QLatin1String("hardlink_done")) return tr("Hard link created");
    //: %1 is the new file name selected to avoid a conflict.
    if (key == QLatin1String("hardlink_renamed")) return tr("Hard link created as ⁨%1⁩").arg(arguments);
    if (key == QLatin1String("copy_done")) return tr("Copied");
    //: %1 is the final filename. Preserve surrounding bidi isolates.
    if (key == QLatin1String("copy_renamed")) return tr("Copied as ⁨%1⁩").arg(arguments);
    //: %1 is the backup filename. Preserve surrounding bidi isolates.
    if (key == QLatin1String("copy_backup")) return tr("Backup: ⁨%1⁩").arg(arguments);
    //: %1 is diagnostic detail supplied by the operation or system service.
    if (key == QLatin1String("copy_stopped")) return tr("Operations stopped. Some files may have been copied. Check the log before retrying. %1").arg(arguments);
    if (key == QLatin1String("copy_empty_copy")) return tr("The copy returned no results.");
    if (key == QLatin1String("copy_empty_tree")) return tr("The folder copy plan is empty.");
    if (key == QLatin1String("copy_invalid_target")) return tr("The destination is invalid.");
    if (key == QLatin1String("copy_name_limit")) return tr("Cannot find a name within the file system’s length limit.");
    if (key == QLatin1String("copy_no_identity")) return tr("The destination identity is missing.");
    if (key == QLatin1String("copy_exhausted")) return tr("The first 10,000 names are taken. Free a name or choose another folder.");
    if (key == QLatin1String("copy_source_identity")) return tr("The source changed or could not be verified. Refresh the folder and select the item again.");
    if (key == QLatin1String("copy_undo_stopped")) return tr("Undo stopped. Some copies may already have been removed. Check the destination.");
    if (key == QLatin1String("copy_undo_unavailable")) return tr("Could not save Undo for this copy. Created files remain in place.");
    if (key == QLatin1String("copy_conflict")) return tr("The destination already exists. Nothing was overwritten.");
    if (key == QLatin1String("copy_nfs_denied"))
        return QCoreApplication::translate("CopyReportDialog", "The NFS server restricts changes to file metadata.");
    if (key == QLatin1String("copy_denied")) return tr("You do not have permission to copy this item.");
    if (key == QLatin1String("copy_recursive")) return tr("Choose a destination outside the folder you are copying.");
    if (key == QLatin1String("copy_target_changed")) return tr("The destination folder changed. Copying stopped. Completed copies were kept.");
    if (key == QLatin1String("copy_changed")) return tr("The source changed. Refresh the folder and try copying again.");
    if (key == QLatin1String("copy_cancelled")) return tr("Copying cancelled. Completed copies were kept.");
    if (key == QLatin1String("copy_done_metadata")) return tr("Copied. Some metadata could not be copied. Check the log.");
    //: %1 is the final filename. Preserve surrounding bidi isolates.
    if (key == QLatin1String("copy_renamed_metadata")) return tr("Copied as ⁨%1⁩. Some metadata could not be copied. Check the log.").arg(arguments);
    if (key == QLatin1String("copy_done_attributes")) return tr("Copied. Some extended attributes were lost. Check the log.");
    //: %1 is the final filename. Preserve surrounding bidi isolates.
    if (key == QLatin1String("copy_renamed_attributes")) return tr("Copied as ⁨%1⁩. Some extended attributes were lost. Check the log.").arg(arguments);
    if (key == QLatin1String("report_limit")) return tr("The report exceeds 64 MiB. The previous file is unchanged.");
    if (key == QLatin1String("report_private")) return tr("Use a private directory for reports, not a symbolic link. The existing file is unchanged.");
    if (key == QLatin1String("report_owner")) return tr("The saved report folder must be private and belong to you.");
    if (key == QLatin1String("report_file")) return tr("The saved report must be a private regular file that belongs to you.");
    if (key == QLatin1String("report_size")) return tr("The saved report exceeds 64 MiB.");
    if (key == QLatin1String("report_format")) return tr("The saved report format is unsupported or incomplete.");
    if (key == QLatin1String("report_sources_missing")) return tr("The list of sources is missing.");
    if (key == QLatin1String("report_results_missing")) return tr("The list of results is missing.");
    if (key == QLatin1String("report_entries")) return tr("The report contains too many entries.");
    if (key == QLatin1String("report_uri_type")) return tr("The URI must be a string.");
    if (key == QLatin1String("report_uri")) return tr("The report contains an invalid URI.");
    if (key == QLatin1String("report_canonical")) return tr("The report URI is not in canonical form.");
    if (key == QLatin1String("report_duplicate")) return tr("The report contains a duplicate source.");
    if (key == QLatin1String("report_mismatch")) return tr("The result does not match the sources.");
    if (key == QLatin1String("report_text")) return tr("A result contains an invalid text field.");
    if (key == QLatin1String("report_outcome")) return tr("Unknown result status.");
    if (key == QLatin1String("report_operation")) return tr("Invalid operation data.");
    if (key == QLatin1String("report_bytes")) return tr("Invalid data size.");
    if (key == QLatin1String("report_uncertain")) return tr("Invalid indeterminate outcome flag.");
    if (key == QLatin1String("report_steps")) return tr("Invalid list of folder copy steps.");
    if (key == QLatin1String("report_many_steps")) return tr("Too many steps in the folder copy.");
    if (key == QLatin1String("report_missing_id")) return tr("A folder copy step is missing its ID.");
    if (key == QLatin1String("report_step_id")) return tr("Invalid folder copy step ID.");
    if (key == QLatin1String("report_warnings")) return tr("Invalid metadata warnings.");
    if (key == QLatin1String("report_counters")) return tr("Report totals do not match the results.");
    if (key == QLatin1String("report_incomplete")) return tr("The report does not contain a finished job.");
    if (key == QLatin1String("report_reason")) return tr("Invalid completion reason.");
    //: %1 is the diagnostic returned by the operation.
    if (key == QLatin1String("report_truncated")) return tr("%1… See the JSON report for the full explanation.").arg(arguments);
    if (key == QLatin1String("source_limit")) return tr("Too many sources.");
    if (key == QLatin1String("source_save")) return tr("Could not save the selection.");
    if (key == QLatin1String("source_size")) return tr("The selection snapshot is too large.");
    if (key == QLatin1String("source_fields")) return tr("Invalid source snapshot fields.");
    if (key == QLatin1String("source_decimal")) return tr("The identifier must be a decimal string.");
    if (key == QLatin1String("source_id")) return tr("Invalid identifier.");
    if (key == QLatin1String("source_id_range")) return tr("Identifier out of range.");
    if (key == QLatin1String("source_identity_invalid")) return tr("Invalid source identity.");
    if (key == QLatin1String("source_device")) return tr("Invalid source device.");
    if (key == QLatin1String("source_birth")) return tr("Invalid creation time.");
    if (key == QLatin1String("source_seconds")) return tr("Invalid creation time in seconds.");
    if (key == QLatin1String("source_seconds_range")) return tr("Creation time seconds out of range.");
    if (key == QLatin1String("source_nanos")) return tr("Creation time nanoseconds out of range.");
    if (key == QLatin1String("source_snapshot")) return tr("Invalid selection snapshot.");
    if (key == QLatin1String("document_selection")) return tr("Select up to 32 distinct portal documents separately from local files.");
    if (key == QLatin1String("document_changed")) return tr("A selected document changed. Refresh the folder and try again.");
    if (key == QLatin1String("source_count")) return tr("Invalid number of sources.");
    if (key == QLatin1String("source_uri")) return tr("Invalid source URI.");
    if (key == QLatin1String("source_conflict")) return tr("Conflicting snapshots for the same source.");
    if (key == QLatin1String("report_cancelled")) return tr("Search cancelled.");
    //: %1 is the diagnostic returned by the operation.
    if (key == QLatin1String("report_query")) return tr("Could not prepare the search query. %1").arg(arguments);
    //: %1 is the diagnostic returned by the operation.
    if (key == QLatin1String("report_field")) return tr("Could not prepare the report field. %1").arg(arguments);
    if (key == QLatin1String("report_unprocessed")) return tr("The job ended before this item was processed.");
    if (key == QLatin1String("report_number")) return tr("Invalid page number.");
    if (key == QLatin1String("report_unavailable")) return tr("This report page is no longer available.");
    if (key == QLatin1String("paste_folder")) return tr("Choose a folder as the destination, not a link or file.");
    if (key == QLatin1String("paste_identity")) return tr("Could not verify the item’s identity.");
    if (key == QLatin1String("paste_size")) return tr("The file list is too large.");
    if (key == QLatin1String("paste_list")) return tr("Invalid file list.");
    if (key == QLatin1String("paste_runtime")) return tr("The runtime is unavailable.");
    if (key == QLatin1String("paste_path")) return tr("The destination path is too long.");
    if (key == QLatin1String("report_loading")) return tr("Reading the saved report…");
    if (key == QLatin1String("report_state")) return tr("Could not find the application state folder.");
    if (key == QLatin1String("report_loaded")) return tr("Loaded a saved report. It may be from an earlier session.");
    if (key == QLatin1String("report_absent")) return tr("No saved report yet. Save one from the report window after copying.");
    //: %1 is the diagnostic returned by the operation.
    if (key == QLatin1String("report_load_failed")) return tr("Could not load the saved report. %1").arg(arguments);
    if (key == QLatin1String("report_saving")) return tr("Saving the report…");
    //: %1 is the diagnostic returned by the operation.
    if (key == QLatin1String("report_durability")) return tr("The report was written, but it might not survive a power failure. %1").arg(arguments);
    if (key == QLatin1String("report_saved")) return tr("Report saved.");
    //: %1 is the diagnostic returned by the operation.
    if (key == QLatin1String("report_save_failed")) return tr("Could not save the report. %1").arg(arguments);
    if (key == QLatin1String("report_requests")) return tr("Request limit reached. Restart the application.");
    //: %1 is the diagnostic returned by the operation.
    if (key == QLatin1String("report_read")) return tr("Failed to read the report page. %1").arg(arguments);
    if (key == QLatin1String("job_snapshot")) return tr("Invalid destination snapshot.");
    if (key == QLatin1String("job_identity")) return tr("Destination identity is missing.");
    if (key == QLatin1String("job_changed")) return tr("The destination changed.");
    if (key == QLatin1String("job_runtime")) return tr("The runtime is unavailable. Restart the application.");
    if (key == QLatin1String("job_limit")) return tr("Operation limit reached. Restart the application.");
    if (key == QLatin1String("job_size")) return tr("The list or path is too large.");
    if (key == QLatin1String("job_absolute")) return tr("Choose an absolute path to a local folder.");
    if (key == QLatin1String("job_parent")) return tr("Paths containing “..” are unsupported. Choose the folder directly.");
    //: %1 is the failure description, %2 is the number of completed steps.
    if (key == QLatin1String("job_partial")) return tr("%1 Completed steps: %2. Part of the folder tree was created and will not be rolled back automatically.").arg(arguments.section(QChar(0x1f), 1), parts.value(0));
    if (key == QLatin1String("refresh_model")) return tr("Could not reconcile the folder model. Reloading the folder.");
    if (key == QLatin1String("refresh_rows")) return tr("Could not update the rows. Reloading the folder.");
    if (key == QLatin1String("refresh_search")) return tr("The list was refreshed. Press F3 to repeat the search.");
    if (key == QLatin1String("refresh_result")) return tr("The result changed. Press F3 to repeat the search.");
    //: %1 is the diagnostic returned by the operation.
    if (key == QLatin1String("refresh_previous")) return tr("Could not refresh the folder. Showing the previous listing. %1").arg(arguments);
    if (key == QLatin1String("watch_limit")) return tr("Watch limit reached. Refresh the folder manually.");
    //: %1 is the diagnostic returned by the operation.
    if (key == QLatin1String("watch_unavailable")) return tr("Automatic refresh is unavailable. Press F5 to refresh manually. %1").arg(arguments);
    //: %1 is the diagnostic returned by the operation.
    if (key == QLatin1String("watch_stopped")) return tr("Automatic refresh stopped. Reopen the folder. %1").arg(arguments);
    if (key == QLatin1String("watch_gone")) return tr("The watched folder was moved, deleted or disconnected. Reopen it.");
    if (key == QLatin1String("selection_duplicate")) return tr("Duplicate source in selection snapshot.");
    if (key == QLatin1String("folder_trash_only")) return tr("Move folders to the Trash. Permanent folder deletion is not supported yet.");
    if (key == QLatin1String("trash_portal_denied")) return tr("The system Trash is unavailable or refused this file. The original was kept.");
    if (key == QLatin1String("trash_portal_uncertain")) return tr("The system Trash did not confirm the result. Check the original folder and Trash before retrying.");
    if (key == QLatin1String("trash_home_missing")) return tr("The host has not configured the home Trash directory.");
    if (key == QLatin1String("recovery_invalid")) return tr("Invalid operation ID.");
    if (key == QLatin1String("journal_incomplete")) return tr("Cannot acknowledge an incomplete journal tail. The original data was preserved.");
    if (key == QLatin1String("activation_limit")) return tr("Too many activation requests. Restart the application.");
    if (key == QLatin1String("refresh_limit")) return tr("Too many refresh requests. Restart the application.");
    if (key == QLatin1String("refresh_generation")) return tr("The folder update limit has been reached. Restart the application.");
    if (key == QLatin1String("batch_parent_missing")) return tr("The parent folder is missing.");
    if (key == QLatin1String("batch_parent_identity")) return tr("Cannot verify the parent folder’s identity.");
    if (key == QLatin1String("batch_name_missing")) return tr("The new name is missing.");
    if (key == QLatin1String("batch_selection_changed")) return tr("The selected file changed. Refresh and select it again.");
    if (key == QLatin1String("batch_settings_limit")) return tr("The rename settings exceed the size limit.");
    if (key == QLatin1String("batch_no_undo")) return tr("There is no batch operation to undo.");
    if (key == QLatin1String("batch_no_receipt")) return tr("The move receipt is missing.");
    if (key == QLatin1String("activation_loop")) return tr("Cannot open this item. A symbolic link forms a loop.");
    if (key == QLatin1String("activation_missing")) return tr("The item or its link target no longer exists.");
    if (key == QLatin1String("activation_denied")) return tr("You do not have permission to open this item.");
    //: %1 is the diagnostic returned by the operation.
    if (key == QLatin1String("action_open")) return tr("Could not open this item. %1").arg(arguments);
    if (key == QLatin1String("archive_solid_limit")) return tr("Opening a single file may require decoding a solid 7z block larger than 1 GiB. This exceeds the preview limit.");
    if (key == QLatin1String("archive_rar_disabled")) return tr("This build does not support RAR archives.");
    //: %1 is the diagnostic returned by the operation.
    if (key == QLatin1String("action_location")) return tr("Could not open this location. %1").arg(arguments);
    //: %1 is the diagnostic returned by the operation.
    if (key == QLatin1String("action_sort")) return tr("Could not sort the folder. %1").arg(arguments);
    //: %1 is the diagnostic returned by the operation.
    if (key == QLatin1String("action_hidden")) return tr("Could not change hidden file visibility. %1").arg(arguments);
    //: %1 is the diagnostic returned by the operation.
    if (key == QLatin1String("action_find")) return tr("Could not find a matching name. %1").arg(arguments);
    //: %1 is the diagnostic returned by the operation.
    if (key == QLatin1String("action_create")) return tr("Could not prepare the new folder’s address. %1").arg(arguments);
    //: %1 is the diagnostic returned by the operation.
    if (key == QLatin1String("copy_space_failed")) return tr("Could not measure the available destination space. %1").arg(arguments);
    //: %1 is the diagnostic returned by the operation.
    if (key == QLatin1String("copy_address_failed")) return tr("Could not construct the destination address. %1").arg(arguments);
    //: %1 is the diagnostic returned by the operation.
    if (key == QLatin1String("copy_source_failed")) return tr("Could not check the source. %1").arg(arguments);
    if (key == QLatin1String("vfs_diagnostic"))
        return parts.value(0) + QStringLiteral(" [") + parts.value(1) + QLatin1Char(']');
    if (key == QLatin1String("vfs.backend_unavailable")) return tr("Storage unavailable. Check the connection and sign in again.");
    if (key == QLatin1String("vfs.protocol")) return tr("Protocol error. Check the server address and connection settings.");
    if (key == QLatin1String("vfs.not_found")) return tr("Item not found. Refresh the folder and check the path.");
    if (key == QLatin1String("vfs.immutable")) return tr("Changes are blocked. Ask the owner to check the immutable flag.");
    if (key == QLatin1String("vfs.append_only")) return tr("Only appending is allowed. Choose a different file.");
    if (key == QLatin1String("vfs.permission_denied")) return tr("Access denied. Check the file and folder permissions.");
    if (key == QLatin1String("vfs.unsupported")) return tr("Operation unavailable. Choose another storage location.");
    if (key == QLatin1String("vfs.io")) return tr("Input/output error. Check the device and the operation report.");
    if (key == QLatin1String("vfs.published")) return tr("The item was published. Check both locations before retrying.");
    if (key == QLatin1String("vfs.source_changed")) return tr("Source changed. Refresh the folder and select the item again.");
    if (key == QLatin1String("vfs.destination_changed")) return tr("Destination changed. Inspect the current version before continuing.");
    if (key == QLatin1String("vfs.destination_inside_source")) return tr("Destination inside source. Choose a folder outside the source.");
    if (key == QLatin1String("vfs.cancelled")) return tr("Cancelled. Check completed items in the report.");
    if (key == QLatin1String("vfs.timeout")) return tr("Time limit reached. Check the connection and the operation status.");
    if (key == QLatin1String("vfs.worker")) return tr("Background task interrupted. Check the operation status before retrying.");
    if (key == QLatin1String("vfs.unsupported_release")) return tr("Unsupported version. Check the system requirements.");
    if (key == QLatin1String("vfs.invalid_input")) return tr("Invalid input. Check the name and path.");
    if (key == QLatin1String("vfs.ESTALE")) return tr("Folder information is stale. Refresh the folder before retrying.");
    if (key == QLatin1String("vfs.ENODEV")) return tr("Device unavailable. Reconnect it and reopen the folder.");
    if (key == QLatin1String("vfs.ENOTCONN")) return tr("Storage disconnected. Reconnect and check the operation status.");
    if (key == QLatin1String("vfs.ETIMEDOUT")) return tr("Connection timed out. Check the server and verify the result before retrying.");
    if (key == QLatin1String("vfs.EXDEV")) return tr("Cannot perform this operation across volumes. Choose a destination on the same volume.");
    if (key == QLatin1String("vfs.ENOTEMPTY")) return tr("Folder is not empty. Check its contents, including hidden files.");
    if (key == QLatin1String("vfs.EMFILE")) return tr("Application file limit reached. Close unused tabs and retry.");
    if (key == QLatin1String("vfs.ENFILE")) return tr("System file limit reached. Close unused applications and retry.");
    if (key == QLatin1String("vfs.ENOMEM")) return tr("Insufficient memory. Close unused applications and retry.");
    if (key == QLatin1String("vfs.EOPNOTSUPP")) return tr("Operation not supported here. Choose a compatible location or another operation.");
    if (key == QLatin1String("vfs.ENOSPC") || key == QLatin1String("vfs.no_space")) return tr("No space left. Free space or choose another volume.");
    if (key == QLatin1String("vfs.EDQUOT") || key == QLatin1String("vfs.quota")) return tr("Storage quota exceeded. Free space within your quota or request an increase.");
    if (key == QLatin1String("vfs.EROFS")) return tr("Read-only storage. Choose a writable volume.");
    if (key == QLatin1String("vfs.EBUSY")) return tr("Item busy. Close applications using it before retrying.");
    if (key == QLatin1String("vfs.ELOOP")) return tr("Too many symbolic links. Check the link chain.");
    if (key == QLatin1String("vfs.ENAMETOOLONG")) return tr("Name or path too long. Shorten it or choose a closer folder.");
    if (key == QLatin1String("vfs.ENOTDIR")) return tr("Part of the path is not a folder. Check the parent path.");
    if (key == QLatin1String("vfs.EISDIR")) return tr("A file was expected. Select a file instead of a folder.");
    if (key == QLatin1String("vfs.EFBIG")) return tr("File size limit reached. Check the volume and process limits.");
    if (key == QLatin1String("vfs.EEXIST")) return tr("Name already taken. Check the existing item or choose a new name.");
    //: %1 is the diagnostic returned by the operation.
    if (key == QLatin1String("copy_operation_failed")) return tr("Could not complete the copy. %1").arg(arguments);
    if (key == QLatin1String("properties_gone")) return tr("The item no longer exists. Refresh the folder.");
    if (key == QLatin1String("properties_denied")) return tr("You do not have permission to read these properties.");
    if (key == QLatin1String("properties_timeout")) return tr("Reading properties took too long. Try again.");
    if (key == QLatin1String("properties_unavailable")) return tr("Could not read the properties of this item.");
    if (key == QLatin1String("runtime_unavailable")) {
        return tr("The file service is not running. Restart the application.");
    }
    if (key == QLatin1String("home_not_absolute")) {
        return tr("The home folder setting must be an absolute path.");
    }
    if (key == QLatin1String("nothing_to_trash")) {
        return tr("There is nothing to move to the trash.");
    }
    if (key == QLatin1String("nothing_to_move")) {
        return tr("There is nothing to move.");
    }
    if (key == QLatin1String("invalid_destination")) {
        return tr("The destination folder is not valid.");
    }
    if (key == QLatin1String("search_text_too_long")) {
        return tr("The search text is too long.");
    }
    if (key == QLatin1String("directory_busy")) {
        return tr("The folder is still loading. Try again in a moment.");
    }
    if (key == QLatin1String("folder_moved_out")) {
        //: %1 is the object's displayed name.
        return tr("\"%1\" has left the folder since it was listed.").arg(parts.value(0));
    }
    if (key == QLatin1String("destination_exists")) {
        //: %1 is the object's name in the destination.
        return tr("An object with this name already exists in the destination: %1")
            .arg(parts.value(0));
    }
    if (key == QLatin1String("trash_copy_retained")) {
        //: %1 is the retained copy URI; %2 is a technical diagnostic.
        return tr("The source was kept. A possibly incomplete copy remains in the trash at %1. "
                  "Review both locations before continuing.\nDetails: %2").arg(parts.value(0), parts.value(1));
    }
    if (key == QLatin1String("trash_published_uncertain")) {
        //: %1 is the possible trash destination URI; %2 is a technical diagnostic.
        return tr("The object may have moved to %1, but its identity could not be confirmed. "
                  "Check the original location and the trash before continuing.\nDetails: %2")
            .arg(parts.value(0), parts.value(1));
    }
    if (key == QLatin1String("trash_refused")) {
        //: %1 is the file name or path that was refused.
        return tr("The trash refused this object: %1").arg(parts.value(0));
    }
    if (key == QLatin1String("operation_cancelled")) {
        return tr("The operation was cancelled.");
    }
    if (key == QLatin1String("move_directory_across_filesystems")) {
        return tr("Folders can only be moved within one filesystem for now.");
    }
    // REQ-META-048: the two permissions failures a person can actually act on are named.
    // "Permission denied" alone leaves them guessing whether to ask the owner or the
    // administrator, and which one is true depends on who owns the file.
    if (key == QLatin1String("permissions_not_owner")) {
        return tr("Only the owner of this object can change its permissions. Ask the owner or an administrator.");
    }
    if (key == QLatin1String("permissions_invalid_mode")) {
        return tr("Enter permissions in octal using digits 0 to 7, for example 640.");
    }
    if (key == QLatin1String("permissions_refused")) {
        return tr("The filesystem refused the change. The object may be protected by an attribute or by a security policy.");
    }
    if (key == QLatin1String("permissions_read_only")) {
        return tr("The volume is mounted read-only, so permissions cannot be changed.");
    }
    if (key == QLatin1String("permissions_changed")) {
        return tr("The object changed on disk while its properties were open. Open the properties again.");
    }
    if (key == QLatin1String("permissions_special_cleared")) {
        return tr("The system removed the set-user-ID, set-group-ID or sticky bit when the permissions changed, because the owner is not allowed to hold it.");
    }
    if (key == QLatin1String("trash_permission")) {
        return tr("You do not have permission to move this object to the trash.");
    }
    if (key == QLatin1String("trash_missing")) {
        return tr("The object no longer exists.");
    }
    if (key == QLatin1String("trash_read_only")) {
        return tr("The filesystem is read-only.");
    }
    if (key == QLatin1String("busy_open_by")) {
        //: %1 is the numeric ID of a process with the file open, not necessarily a lock owner.
        return tr("The item is busy. A process has it open (PID %1).").arg(parts.value(0));
    }
    if (key == QLatin1String("busy_unknown")) {
        return tr("The item is busy. The process could not be identified.");
    }
    if (key == QLatin1String("trash_busy")) {
        return tr("Another process is using this object.");
    }
    if (key == QLatin1String("trash_no_access")) {
        return tr("Access to the object or to the trash was denied.");
    }
    if (key == QLatin1String("trash_other_filesystem")) {
        return tr("The trash is on another filesystem; moving it by copying is not supported yet.");
    }
    if (key == QLatin1String("move_partial")) {
        //: %1 is the backend's diagnostic detail.
        return tr("The move is incomplete: %1").arg(parts.value(0));
    }
    if (key == QLatin1String("move_refused")) {
        //: %1 is the backend's diagnostic detail.
        return tr("The move was refused: %1").arg(parts.value(0));
    }
    if (key == QLatin1String("relative_just_now")) {
        return tr("Just now");
    }
    if (key == QLatin1String("relative_minutes_ago_n")) {
        // lupdate cannot see through the trn() wrapper, so each plural literal is also
        // declared for extraction with its context spelled out (REQ-I18N-004).
        //: %n is the number of minutes since the object changed.
        static const char* const kContext_kMinutesAgo =
            QT_TRANSLATE_N_NOOP("hics", "%n minutes ago");
        Q_UNUSED(kContext_kMinutesAgo);
        return trn("%n minutes ago", parts.value(0).toInt());
    }
    if (key == QLatin1String("relative_in_minutes_n")) {
        //: %n is the number of minutes until the object changes.
        static const char* const kContext_kInMinutes =
            QT_TRANSLATE_N_NOOP("hics", "in %n minutes");
        Q_UNUSED(kContext_kInMinutes);
        return trn("in %n minutes", parts.value(0).toInt());
    }
    if (key == QLatin1String("relative_today")) {
        //: %1 is a locale-formatted clock time, e.g. 14:32.
        return tr("today, %1").arg(parts.value(0));
    }
    if (key == QLatin1String("relative_yesterday")) {
        //: %1 is a locale-formatted clock time, e.g. 14:32.
        return tr("yesterday, %1").arg(parts.value(0));
    }
    if (key == QLatin1String("relative_tomorrow")) {
        //: %1 is a locale-formatted clock time, e.g. 14:32.
        return tr("tomorrow, %1").arg(parts.value(0));
    }
    if (key == QLatin1String("relative_weekday_ago")) {
        //: %1 is a locale weekday name, e.g. Monday.
        return tr("on %1").arg(parts.value(0));
    }
    if (key == QLatin1String("relative_weekday_ahead")) {
        //: %1 is a locale weekday name, e.g. Monday.
        return tr("next %1").arg(parts.value(0));
    }
    if (key == QLatin1String("relative_day_and_month")) {
        //: %1 is a locale-formatted day and month, e.g. 12 November.
        return tr("%1").arg(parts.value(0));
    }
    if (key == QLatin1String("relative_full_date")) {
        //: %1 is a locale-formatted full date, e.g. 12.11.2026.
        return tr("%1").arg(parts.value(0));
    }
    if (key == QLatin1String("internal_state")) {
        //: %1 is an internal diagnostic detail, shown after the sentence.
        return tr("Unexpected state: %1").arg(parts.join(QStringLiteral(" ")));
    }
    //: %1 is the untranslated message code, kept for bug reports.
    return tr("An unexpected problem occurred (%1). Please report it.").arg(key);
}
} // namespace hics
