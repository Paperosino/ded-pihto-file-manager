pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import Hics.Files 1.0
import Hics.Native

// One local shortcut per active popup. A nested confirmation owns its own focus.
ToolbarButton {
    id: reset
    required property TextField editor
    required property bool scopeFocused
    required property FilenamePastePolicy pastePolicy
    objectName: editor.objectName + "Reset"
    width: Theme.touchTargetSize
    height: Math.min(editor.height, Theme.touchTargetSize)
    x: mirrored ? 0 : editor.width - width
    anchors.verticalCenter: parent.verticalCenter
    compact: true
    symbol: "close"
    text: qsTranslate("FilterBar", "Clear filter")
    visible: editor.length > 0 && !editor.readOnly
    enabled: !editor.inputMethodComposing
    onClicked: {
        pastePolicy.invalidateScope();
        editor.clear();
        editor.forceActiveFocus();
    }
    Binding {
        target: reset.editor
        property: reset.mirrored ? "leftPadding" : "rightPadding"
        when: reset.visible
        value: reset.width + Theme.spaceXS
    }
    Shortcut {
        sequence: "Ctrl+F"
        enabled: reset.scopeFocused && reset.editor.visible && reset.editor.enabled
                 && !reset.editor.readOnly && !reset.editor.inputMethodComposing
                 && !reset.pastePolicy.confirmationBlocked
        onActivated: {
            reset.editor.forceActiveFocus();
            reset.editor.selectAll();
        }
    }
}
