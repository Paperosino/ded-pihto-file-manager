pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

// REQ-UX-023: visible, inline feedback for plain-text clipboard work. Uses
// existing translated strings; `policy` is the usual source, while aggregate
// dialogs with several fields may override busy/failed from their own binding.
Label {
    id: root
    property var policy: null
    property bool busy: policy ? policy.busy : false
    property bool failed: policy ? (policy.readError.length > 0 || policy.pasteRejected) : false
    Layout.fillWidth: true
    visible: busy || failed
    text: busy ? qsTranslate("NewFolderEditor", "Reading clipboard…") : qsTranslate(
                     "NewFolderEditor", "Could not read clipboard. Try copying the text again.")
    color: busy ? Theme.mOnSurfaceVariant : Theme.error
    font.family: Theme.fontFamily
    textFormat: Text.PlainText
    wrapMode: Text.Wrap
    Accessible.role: busy ? Accessible.StaticText : Accessible.AlertMessage
    Accessible.name: visible ? text : ""
}
