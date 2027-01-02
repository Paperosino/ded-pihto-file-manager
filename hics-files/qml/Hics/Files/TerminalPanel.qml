pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import QMLTermWidget 2.0

FocusScope {
    id: panel
    property var toggleKeys: []
    property var bridge: null
    property string folderPath: ""
    property string promptPath: ""
    property bool connected: false
    property bool original: false
    property bool paused: false
    property bool failed: false
    readonly property bool linked: syncShell.active && !original && !paused && visible && folderPath.length > 0
    signal navigate(string uri)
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
        if (syncShell.item && !original)
            syncShell.item.forceActiveFocus();
        else if (display.sessionAlive())
            display.forceActiveFocus();
    }
    function syncDirectory() {
        if (bridge && syncShell.active && !bridge.followFolder(linked ? folderPath : ""))
            failed = true;
    }
    function toggleLink() {
        if (!syncShell.active) {
            syncShell.channel = bridge.startTerminalLink();
            failed = !syncShell.channel.length;
            if (failed)
                return;
            connected = false;
            original = false;
            paused = false;
            syncShell.active = true;
        } else {
            failed = false;
            paused = !paused;
        }
        resume();
    }
    function routeKey(event, alive) {
        if (!alive) {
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
    onLinkedChanged: Qt.callLater(panel.syncDirectory)
    onFolderPathChanged: Qt.callLater(panel.syncDirectory)
    objectName: "terminalPanel"
    Accessible.role: Accessible.Pane
    Accessible.name: qsTr("Terminal panel")
    Timer {
        onTriggered: panel.failed = true
        interval: 5000
        running: syncShell.active && !panel.connected && !panel.failed
    }
    Connections {
        function onTerminalLinkReady() {
            panel.connected = true;
            panel.failed = false;
        }
        function onTerminalPromptPath(path) {
            panel.promptPath = path;
        }
        function onTerminalLocation(uri) {
            if (panel.linked)
                panel.navigate(uri);
        }
        function onTerminalLinkFailed() {
            panel.failed = true;
        }
        target: panel.bridge
    }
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
            ColumnLayout {
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                spacing: 0
                Label {
                    Layout.fillWidth: true
                    text: panel.failed ? qsTr("Directory link failed. Check Zsh and folder access.") :
                          syncShell.active && !panel.connected ? qsTr("Connecting…") :
                          syncShell.visible ? (panel.linked ? qsTr("Zsh · Linked") : qsTr("Zsh · Paused")) :
                                             qsTr("Terminal panel")
                    elide: Text.ElideRight
                    color: Theme.onSurface
                    font.family: Theme.fontFamily
                    font.pixelSize: Theme.fontNormal
                    font.weight: Font.DemiBold
                }
                Label {
                    objectName: "terminalPromptPath"
                    Layout.fillWidth: true
                    visible: syncShell.visible && panel.promptPath.length > 0 && panel.promptPath !== panel.folderPath
                    text: Format.displayPath(panel.promptPath)
                    textFormat: Text.PlainText
                    elide: Text.ElideMiddle
                    color: Theme.mOnSurfaceVariant
                    font.family: Theme.fontFamily
                }
            }
            ToolbarButton {
                onClicked: panel.toggleLink()
                objectName: "terminalLink"
                visible: !syncShell.active || !panel.original
                enabled: syncShell.active || panel.folderPath.length > 0
                symbol: panel.linked ? "pause" : "link"
                text: !syncShell.active ? qsTr("Link in new Zsh") :
                      panel.paused ? qsTr("Resume link") : qsTr("Pause link")
            }
            ToolbarButton {
                onClicked: {
                    panel.original = !panel.original;
                    panel.resume();
                }
                objectName: "terminalOriginal"
                visible: syncShell.active
                symbol: "swap_horiz"
                compact: true
                text: qsTr("Switch shell · Both sessions keep running")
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
            Keys.onPressed: event => panel.routeKey(event, display.sessionAlive())
            visible: !syncShell.active || panel.original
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
        Loader {
            id: syncShell
            property string channel: ""
            active: false
            visible: active && !panel.original
            Layout.fillWidth: true
            Layout.fillHeight: true
            sourceComponent: Component {
                QMLTermWidget {
                    id: linkedDisplay
                    function linkedSessionAlive() {
                        if (linkedSession.getShellPID() > 0)
                            return true;
                        panel.failed = true;
                        return false;
                    }
                    Component.onCompleted: {
                        linkedSession.startShellProgram();
                        if (linkedSession.getShellPID() <= 0)
                            panel.failed = true;
                    }
                    Keys.onShortcutOverride: event => event.accepted = true
                    Keys.onPressed: event => panel.routeKey(event, linkedDisplay.linkedSessionAlive())
                    objectName: "linkedTerminal"
                    clip: true
                    Accessible.role: Accessible.Terminal
                    Accessible.name: panel.Accessible.name
                    font.family: "Monospace"
                    font.pixelSize: Theme.fontNormal
                    colorScheme: "BreezeModified"
                    session: QMLTermSession {
                        id: linkedSession
                        onFinished: Qt.callLater(function() {
                            if (syncShell.item === linkedDisplay) {
                                syncShell.active = false;
                                panel.promptPath = "";
                                panel.bridge.stopTerminalLink();
                                panel.resume();
                            }
                        })
                        shellProgram: "/usr/bin/env"
                        shellProgramArgs: ["ZDOTDIR=" + syncShell.channel, "/usr/bin/zsh", "-i"]
                        initialWorkingDirectory: "/"
                    }
                    MouseArea {
                        onPressed: panel.resume()
                        anchors.fill: parent
                        acceptedButtons: Qt.LeftButton | Qt.MiddleButton
                        cursorShape: Qt.IBeamCursor
                    }
                }
            }
        }
    }
}
