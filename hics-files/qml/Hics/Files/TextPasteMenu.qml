pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import Hics.Files 1.0

// REQ-UX-023: shared context menu for plain-text fields covered by
// FilenamePastePolicy. Clipboard entries call the policy so Cut/Copy publish
// immutable owned text and Paste uses the bounded asynchronous reader; Ctrl+C/
// Ctrl+X/Ctrl+V take the same path through the policy event filter.
HicsMenu {
    id: menu
    required property var editor
    required property var policy
    readonly property bool hasSelection: editor && editor.selectionStart < editor.selectionEnd
    // Password-style echo must not expose selected text through Copy/Cut, but
    // Paste and editing still work in a masked field.
    readonly property bool masked: editor && editor.echoMode !== TextInput.Normal
    readonly property bool editable: editor && editor.enabled && !editor.readOnly
    readonly property string ownerName: editor && editor.objectName ? editor.objectName : "text"
    popupType: Popup.Item
    objectName: ownerName + "TextMenu"
    exitFocusTarget: editor
    HicsMenuItem {
        onTriggered: menu.editor.undo()
        objectName: menu.ownerName + "TextUndoAction"
        text: qsTranslate("NewFolderEditor", "Undo")
        symbol: "undo"
        enabled: menu.editor && menu.editor.enabled && !menu.editor.readOnly && menu.editor.canUndo
    }
    HicsMenuItem {
        onTriggered: menu.editor.redo()
        objectName: menu.ownerName + "TextRedoAction"
        text: qsTranslate("NewFolderEditor", "Redo")
        symbol: "redo"
        enabled: menu.editor && menu.editor.enabled && !menu.editor.readOnly && menu.editor.canRedo
    }
    MenuSeparator {}
    HicsMenuItem {
        onTriggered: menu.policy.cut()
        objectName: menu.ownerName + "TextCutAction"
        text: qsTranslate("NewFolderEditor", "Cut", "verb")
        symbol: "content_cut"
        enabled: menu.editable && !menu.masked && menu.hasSelection && !menu.policy.busy
    }
    HicsMenuItem {
        onTriggered: menu.policy.copy()
        objectName: menu.ownerName + "TextCopyAction"
        text: qsTranslate("NewFolderEditor", "Copy")
        symbol: "content_copy"
        enabled: menu.editor && menu.editor.enabled && menu.hasSelection && !menu.masked
    }
    HicsMenuItem {
        onTriggered: menu.policy.paste()
        objectName: menu.ownerName + "TextPasteAction"
        text: qsTranslate("NewFolderEditor", "Paste")
        symbol: "content_paste"
        enabled: menu.editable && menu.editor.canPaste && !menu.policy.busy
    }
    HicsMenuItem {
        onTriggered: menu.editor.remove(menu.editor.selectionStart, menu.editor.selectionEnd)
        objectName: menu.ownerName + "TextDeleteAction"
        text: qsTranslate("NewFolderEditor", "Delete")
        symbol: "delete"
        enabled: menu.editable && menu.hasSelection && !menu.policy.busy
    }
    MenuSeparator {}
    HicsMenuItem {
        onTriggered: menu.editor.selectAll()
        objectName: menu.ownerName + "TextSelectAllAction"
        text: qsTranslate("NewFolderEditor", "Select all")
        symbol: "select_all"
        enabled: menu.editor && menu.editor.enabled && menu.editor.length > 0
    }
}
