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
    if (key == QLatin1String("rename.regex_invalid")) return tr("Check the regular expression and its complexity.");
    if (key == QLatin1String("rename.spec_limit")) return tr("The rename rules exceed the size limit.");
    if (key == QLatin1String("rename.duplicate_source")) return tr("The same item was selected twice.");
    if (key == QLatin1String("rename.suffix_overflow")) return tr("No available number for a unique name.");
    if (key == QLatin1String("batch_rename_preview_failed")) return tr("Could not preview the selected renames: %1").arg(parts.value(0));
    if (key == QLatin1String("batch_rename_failed")) return tr("Could not complete the batch rename: %1").arg(parts.value(0));
    if (key == QLatin1String("batch_rename_undo_failed")) return tr("Could not undo the batch rename: %1").arg(parts.value(0));
    if (key == QLatin1String("entry_name_too_long")) return tr("The name is too long for this folder (%1 bytes, %2 characters).").arg(parts.value(0), parts.value(1));
    if (key == QLatin1String("create_file_failed")) return tr("Could not create the file: %1").arg(parts.value(0));
    if (key == QLatin1String("namespace_uncertain")) return tr("The outcome of operation %1 is unconfirmed. Files may have changed. Cancel editing and refresh the folder. %2").arg(parts.value(0), parts.value(1));
    if (key == QLatin1String("namespace_worker_failed")) return tr("The engine did not confirm the outcome. Files may have changed. Cancel editing and refresh the folder. %1").arg(parts.value(0));
    if (key == QLatin1String("namespace_journal_failed")) return tr("The operation journal is unavailable; no file change was started. %1").arg(parts.value(0));
    if (key == QLatin1String("rename_failed")) return tr("Could not rename: %1").arg(parts.value(0));
    if (key == QLatin1String("create_directory_failed")) return tr("Could not create the folder: %1").arg(parts.value(0));
    if (key == QLatin1String("paste_failed")) return tr("Could not paste this item.\n%1").arg(parts.value(0));
    if (key == QLatin1String("paste_retained")) return tr("The copy was created, but the move was not completed. The source was kept. Operation: %1").arg(parts.value(0));
    if (key == QLatin1String("move_retained_review")) return tr("The copy was created, but the move needs review. Source data was retained; nothing was purged.\nSource: %1\nDestination: %2\nRetained location: %3\n%4").arg(parts.value(0), parts.value(1), parts.value(2), parts.value(3));
    if (key == QLatin1String("move_links_incomplete")) return tr("Move stopped. Hard link preservation could not be confirmed. The source was kept at %1. Check the partial copy at %2.\n%3").arg(parts.value(0), parts.value(1), parts.value(2));
    if (key == QLatin1String("move_tree_incomplete")) return tr("The move was not completed. Check the source and destination before retrying.\n%1").arg(parts.value(0));
    if (key == QLatin1String("move_source_kept")) return tr("The copy was created, but the move was not completed. The source was not removed. Check both locations before retrying.\nSource: %1\nDestination: %2\n%3").arg(parts.value(0), parts.value(1), parts.value(2));
    if (key == QLatin1String("restore_source_done")) return tr("The source was restored to %1. The destination copy was kept.").arg(parts.value(0));
    if (key == QLatin1String("restore_source_failed")) return tr("The source restore was not confirmed. Check the operation journal before retrying.\n%1").arg(parts.value(0));
    if (key == QLatin1String("restore_source_unknown")) return tr("The restore outcome is unknown; no rollback is assumed. Check these locations before reviewing the operation.\nRecorded claim: %1\nLast observed location: %2\n%3").arg(parts.value(0), parts.value(1), parts.value(2));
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
    if (key == QLatin1String("copy_unavailable")) return tr("The destination folder is unavailable. %1").arg(arguments);
    if (key == QLatin1String("copy_paste_changed")) return tr("The destination folder changed. Paste stopped.");
    if (key == QLatin1String("copy_missing_source")) return tr("Refresh the folder and select the item again to confirm its identity.");
    if (key == QLatin1String("copy_folder_identity")) return tr("Cannot verify the folder’s identity.");
    if (key == QLatin1String("copy_limit")) return tr("The copy plan exceeds 100,000 items or 16 MiB of paths. Select fewer items.");
    if (key == QLatin1String("copy_readonly")) return tr("The destination file system is read-only.");
    if (key == QLatin1String("copy_lost")) return tr("The destination folder is no longer available. %1").arg(arguments);
    if (key == QLatin1String("copy_special")) return tr("Copying special files is not supported yet.");
    if (key == QLatin1String("copy_invalid_name")) return tr("The source name is invalid.");
    if (key == QLatin1String("copy_empty_result")) return tr("The folder copy returned no results.");
    if (key == QLatin1String("copy_done")) return tr("Copied");
    if (key == QLatin1String("copy_renamed")) return tr("Copied as ⁨%1⁩").arg(arguments);
    if (key == QLatin1String("copy_stopped")) return tr("Operations stopped. Some files may have been copied. Check the log before retrying. %1").arg(arguments);
    if (key == QLatin1String("copy_empty_copy")) return tr("The copy returned no results.");
    if (key == QLatin1String("copy_empty_tree")) return tr("The folder copy plan is empty.");
    if (key == QLatin1String("copy_invalid_target")) return tr("The destination is invalid.");
    if (key == QLatin1String("copy_name_limit")) return tr("Cannot find a name within the file system’s length limit.");
    if (key == QLatin1String("copy_no_identity")) return tr("The destination identity is missing.");
    if (key == QLatin1String("copy_exhausted")) return tr("The first 10,000 names are taken. Free a name or choose another folder.");
    if (key == QLatin1String("copy_source_identity")) return tr("The source changed or could not be verified. Refresh the folder and select the item again.");
    if (key == QLatin1String("copy_conflict")) return tr("The destination already exists. Nothing was overwritten.");
    if (key == QLatin1String("copy_denied")) return tr("You do not have permission to copy this item.");
    if (key == QLatin1String("copy_recursive")) return tr("Choose a destination outside the folder you are copying.");
    if (key == QLatin1String("copy_target_changed")) return tr("The destination folder changed. Copying stopped. Completed copies were kept.");
    if (key == QLatin1String("copy_changed")) return tr("The source changed. Refresh the folder and try copying again.");
    if (key == QLatin1String("copy_cancelled")) return tr("Copying cancelled. Completed copies were kept.");
    if (key == QLatin1String("copy_done_metadata")) return tr("Copied. Some metadata could not be copied. Check the log.");
    if (key == QLatin1String("copy_renamed_metadata")) return tr("Copied as ⁨%1⁩. Some metadata could not be copied. Check the log.").arg(arguments);
    if (key == QLatin1String("copy_done_attributes")) return tr("Copied. Some extended attributes were lost. Check the log.");
    if (key == QLatin1String("copy_renamed_attributes")) return tr("Copied as ⁨%1⁩. Some extended attributes were lost. Check the log.").arg(arguments);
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
