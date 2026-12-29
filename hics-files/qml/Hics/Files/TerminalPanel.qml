pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import QMLTermWidget 2.0

FocusScope {
    id: panel
    property var toggleKeys: []
    signal hideRequested
    signal sessionEnded
    function start(directory: string): bool {
        shell.initialWorkingDirectory = directory;
        shell.startShellProgram();
        // Session::run signals started before returning, except on launch failure.
        if (display.launched)
            resume();
        return display.launched;
    }
    function resume() {
        if (display.sessionAlive())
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
                id: hideButton
                onClicked: panel.hideRequested()
                Keys.onShortcutOverride: event => event.accepted = true
                Keys.onEscapePressed: panel.resume()
                Keys.onReturnPressed: panel.hideRequested()
                objectName: "terminalHide"
                symbol: "expand_more"
                text: panel.toggleKeys.length ? qsTr("Hide terminal") :
                                                //: %1 is the key that focuses the Hide terminal button.
                                                qsTr("Hide terminal (%1)").arg(Format.chord(
                                                                                   Qt.Key_F6,
                                                                                   Qt.NoModifier))
                compact: panel.toggleKeys.length > 0
                focusPolicy: Qt.NoFocus
            }
        }
        QMLTermWidget {
            id: display
            property bool launched: false
            // QMLTermWidget 2.0 omits finished on abnormal process termination.
            // Query QProcess state on demand, without polling or touching /proc.
            function sessionAlive() {
                if (launched && shell.getShellPID() > 0)
                    return true;
                panel.sessionEnded();
                return false;
            }
            // TerminalDisplay only overrides a subset of Qt shortcuts itself.
            Keys.onShortcutOverride: event => event.accepted = true
            Keys.onPressed: event => {
                if (!display.sessionAlive()) {
                    event.accepted = true;
                    return;
                }
                // A palette launch remains escapable when the toggle is unbound.
                if (!panel.toggleKeys.length && event.key === Qt.Key_F6 && event.modifiers
                        === Qt.NoModifier) {
                    event.accepted = true;
                    hideButton.forceActiveFocus(Qt.TabFocusReason);
                } else if (panel.toggleKeys.includes(Format.chord(event.key, event.modifiers))) {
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
