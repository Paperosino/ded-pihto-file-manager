pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import QMLTermWidget 2.0

FocusScope {
    id: panel
    property var toggleKeys: []
    signal hideRequested()
    signal sessionEnded()
    function start(directory: string): bool {
        shell.initialWorkingDirectory = directory;
        shell.startShellProgram();
        // Session::run signals started before returning, except on launch failure.
        if (display.launched)
            resume();
        return display.launched;
    }
    function resume() {
        display.forceActiveFocus();
    }
    objectName: "terminalPanel"
    Accessible.role: Accessible.Pane
    Accessible.name: qsTr("Terminal panel")
    Rectangle {
        anchors.fill: parent
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusLarge
        border.width: panel.activeFocus ? 2 : 1
        border.color: panel.activeFocus ? Theme.focusRingColor : Theme.mOutline
    }
    ColumnLayout {
        anchors.fill: parent
        anchors.margins: Theme.spaceS
        spacing: Theme.spaceXS
        RowLayout {
            Layout.fillWidth: true
            spacing: Theme.spaceS
            MaterialIcon {
                Layout.leftMargin: Theme.spaceS
                symbol: "terminal"
                color: Theme.primary
            }
            Label {
                Layout.fillWidth: true
                text: qsTr("Terminal panel")
                elide: Text.ElideRight
                color: Theme.onSurface
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontNormal
                font.weight: Font.DemiBold
            }
            ToolbarButton {
                onClicked: panel.hideRequested()
                symbol: "expand_more"
                text: qsTr("Hide terminal")
                compact: true
                focusPolicy: Qt.NoFocus
            }
        }
        QMLTermWidget {
            id: display
            property bool launched: false
            // TerminalDisplay only overrides a subset of Qt shortcuts itself.
            Keys.onShortcutOverride: event => event.accepted = true
            Keys.onPressed: event => {
                if (panel.toggleKeys.includes(Format.chord(event.key, event.modifiers))) {
                    event.accepted = true;
                    if (!event.isAutoRepeat)
                        panel.hideRequested();
                }
            }
            Layout.fillWidth: true
            Layout.fillHeight: true
            focus: true
            clip: true
            Accessible.role: Accessible.Terminal
            Accessible.name: panel.Accessible.name
            font.family: "Monospace"
            font.pixelSize: Theme.fontNormal
            colorScheme: "BreezeModified"
            session: QMLTermSession {
                id: shell
                onStarted: display.launched = true
                onFinished: panel.sessionEnded()
            }
            // The plugin reads PRIMARY synchronously on selection drag and middle paste.
            MouseArea {
                onPressed: panel.resume()
                anchors.fill: parent
                acceptedButtons: Qt.LeftButton | Qt.MiddleButton
                cursorShape: Qt.IBeamCursor
            }
        }
    }
}
