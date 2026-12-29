pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

TextField {
    id: secret
    Keys.onEscapePressed: event => {
        event.accepted = false;
        if (!inputMethodComposing)
            resetSecret();
    }
    readonly property bool blocked: inputMethodComposing || pastePolicy.confirmationBlocked
    readonly property bool pasting: pastePolicy.busy
    readonly property bool pasteFailed: pastePolicy.readError.length > 0
                                        || pastePolicy.pasteRejected
    function resetSecret() {
        pastePolicy.invalidateScope();
        text = ""; // Reset undo history as well as the visible value.
    }
    onVisibleChanged: if (!visible && pastePolicy)
                          resetSecret()
    FilenamePastePolicy {
        id: pastePolicy
        target: secret
        plainText: true
    }
    echoMode: TextInput.Password
    passwordMaskDelay: 0
    placeholderText: qsTr("Archive password")
    ContextMenu.menu: TextPasteMenu {
        editor: secret
        policy: pastePolicy
    }
    Layout.fillWidth: true
    Layout.minimumWidth: Theme.spaceXL
    implicitHeight: Theme.rowHeights[4]
    leftPadding: Theme.padM
    rightPadding: Theme.padM
    color: Theme.onSurface
    placeholderTextColor: Theme.onSurfaceVariant
    Accessible.name: placeholderText
    font.family: Theme.fontFamily
    inputMethodHints: Qt.ImhNoPredictiveText | Qt.ImhSensitiveData
    background: Rectangle {
        radius: height / 2
        color: Theme.surfaceContainerLow
        border.width: parent.activeFocus ? Theme.focusStrokeWidth : 1
        border.color: parent.activeFocus ? Theme.focusRingColor : Theme.outline
    }
}
