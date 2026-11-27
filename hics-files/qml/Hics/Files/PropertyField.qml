pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
ColumnLayout {
    id: field
    required property string label
    required property string value
    spacing: 4
    Label { text: field.label; color: Theme.mOnSurfaceVariant; textFormat: Text.PlainText }
    TextArea {
        Layout.fillWidth: true
        text: field.value
        readOnly: true
        selectByMouse: true
        wrapMode: TextEdit.Wrap
        textFormat: TextEdit.PlainText
        color: Theme.mOnSurface
        selectionColor: Theme.primaryContainer
        selectedTextColor: Theme.mOnSurface
        font.family: Theme.fontFamily
        padding: Theme.small
        Accessible.name: field.label
        background: Rectangle {
            color: Theme.surfaceContainer
            radius: Theme.radiusSmall
            border.width: parent.activeFocus ? 2 : 0
            border.color: Theme.primary
        }
    }
}
