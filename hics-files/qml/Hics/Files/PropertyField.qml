pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

/// Read-only labelled value. Values are selectable and copyable but deliberately do
/// not look like editable inputs: tonal grouping comes from the owning section card.
ColumnLayout {
    id: field
    required property string label
    required property string value
    spacing: Theme.spaceXS

    Label {
        Layout.fillWidth: true
        text: field.label
        color: Theme.mOnSurfaceVariant
        font.family: Theme.fontFamily
        font.pixelSize: Theme.fontNormal
        textFormat: Text.PlainText
    }
    TextArea {
        Layout.fillWidth: true
        Layout.minimumHeight: Theme.touchTargetSize
        text: field.value
        id: propertyText
        persistentSelection: true
        ContextMenu.menu: ReadOnlyTextMenu { editor: propertyText }
        readOnly: true
        selectByMouse: true
        wrapMode: TextEdit.Wrap
        textFormat: TextEdit.PlainText
        color: Theme.mOnSurface
        selectionColor: Theme.primaryContainer
        selectedTextColor: Theme.onPrimaryContainer
        font.family: Theme.fontFamily
        font.pixelSize: Theme.fontNormal
        padding: Theme.spaceXS
        Accessible.name: field.label
        background: Rectangle {
            color: "transparent"
            border.width: parent.activeFocus ? Theme.focusStrokeWidth : 0
            border.color: Theme.focusRingColor
            radius: Theme.radiusXS
        }
    }
}
