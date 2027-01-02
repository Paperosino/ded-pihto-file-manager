pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import Hics.Files 1.0

Label {
    id: message
    textFormat: Text.PlainText
    wrapMode: Text.Wrap
    activeFocusOnTab: text.length > 0

    // The existing publisher snapshots plain text without URI conversion.
    // Copy only the user-facing string, never the underlying error object.
    Keys.onPressed: event => {
        if (event.matches(StandardKey.Copy) && message.text.length) {
            event.accepted = true;
            if (!event.isAutoRepeat)
                Format.copyPlainPath(message.text);
        }
    }
    Rectangle {
        anchors.fill: parent
        visible: message.activeFocus
        color: "transparent"
        border.width: Theme.focusStrokeWidth
        border.color: Theme.focusRingColor
        radius: Theme.radiusSmall
    }
    ContextMenu.menu: HicsMenu {
        id: actions
        property string snapshot: ""
        onAboutToShow: snapshot = message.text
        popupType: Popup.Item
        exitFocusTarget: message
        HicsMenuItem {
            onTriggered: Format.copyPlainPath(actions.snapshot)
            objectName: "copyMessageText"
            text: qsTranslate("NewFolderEditor", "Copy")
            symbol: "content_copy"
        }
    }
}
