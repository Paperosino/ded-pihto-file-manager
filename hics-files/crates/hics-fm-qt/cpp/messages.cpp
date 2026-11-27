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

} // namespace

namespace hics {
QString hics_message(const QString& code, const QString& arguments)
{
    const QString key = code;
    // Positional arguments travel as a unit-separator list so a value may itself contain
    // any other character. Each message below is one whole sentence (REQ-I18N-003).
    const QStringList parts =
        arguments.isEmpty() ? QStringList() : arguments.split(QLatin1String(kArgSeparator));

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
    if (key == QLatin1String("trash_permission")) {
        return tr("You do not have permission to move this object to the trash.");
    }
    if (key == QLatin1String("trash_missing")) {
        return tr("The object no longer exists.");
    }
    if (key == QLatin1String("trash_read_only")) {
        return tr("The filesystem is read-only.");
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
    if (key == QLatin1String("internal_state")) {
        //: %1 is an internal diagnostic detail, shown after the sentence.
        return tr("Unexpected state: %1").arg(parts.join(QStringLiteral(" ")));
    }
    //: %1 is the untranslated message code, kept for bug reports.
    return tr("An unexpected problem occurred (%1). Please report it.").arg(key);
}
} // namespace hics
