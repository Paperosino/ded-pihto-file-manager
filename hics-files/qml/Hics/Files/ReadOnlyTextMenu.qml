pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import Hics.Files 1.0

HicsMenu {
    id: menu
    required property TextEdit editor
    popupType: Popup.Item
    exitFocusTarget: editor
    HicsMenuItem {
        onTriggered: menu.editor.copy()
        objectName: "readOnlyCopy"
        text: qsTranslate("NewFolderEditor", "Copy")
        symbol: "content_copy"
        enabled: menu.editor && menu.editor.enabled && menu.editor.selectionStart !== menu.editor.selectionEnd
    }
    HicsMenuItem {
        onTriggered: menu.editor.selectAll()
        objectName: "readOnlySelectAll"
        text: qsTranslate("NewFolderEditor", "Select all")
        symbol: "select_all"
        enabled: menu.editor && menu.editor.enabled && menu.editor.length > 0
    }
}
