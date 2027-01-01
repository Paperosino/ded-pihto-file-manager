pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

Dialog {
    id: pair
    required property FileView left
    required property FileView right
    required property int tab
    readonly property bool linked: leftRoot.length > 0
    readonly property bool available: !!left && !!right && usable(left) && usable(right)
    readonly property string commandText: linked ? qsTr("Unlink panels") : qsTr("Link panel navigation")
    property string leftRoot: ""
    property string rightRoot: ""
    property string missing: ""
    property string problem: ""
    property bool creating: false
    property FileView follower: null
    property string expected: ""
    function usable(pane: FileView): bool {
        const model = pane.activeDirectoryModel
        return !!model && !model.busy && !model.creatingDirectory && !model.listingFailure
                && model.canonicalLocation(pane.activeLocation).startsWith("file:///")
    }
    function unlink(): void {
        leftRoot = ""
        rightRoot = ""
        expected = ""
        follower = null
        creating = false
        missing = ""
        problem = ""
        if (left)
            left.directoryModel.checkPairedFolder("", "", "")
        close()
    }
    function toggle(): void {
        if (linked) {
            unlink()
        } else if (available) {
            rightRoot = right.activeLocation
            leftRoot = left.activeLocation
        }
    }
    function changed(pane: FileView): void {
        if (!linked || !right || !pane)
            return
        if (pane === follower && expected && pane.directoryModel.canonicalLocation(pane.activeLocation) === expected) {
            expected = ""
            follower = null
            return
        }
        close()
        creating = false
        problem = ""
        missing = ""
        expected = ""
        follower = pane === left ? right : left
        left.directoryModel.checkPairedFolder(pane === left ? leftRoot : rightRoot, pane.activeLocation,
                                              pane === left ? rightRoot : leftRoot)
    }
    function receive(state: string, uri: string): void {
        if (!linked || !follower)
            return
        creating = false
        if (state === "ready") {
            close()
            if (follower.directoryModel.canonicalLocation(follower.activeLocation) === uri) {
                follower = null
                return
            }
            expected = uri
            if (follower.navigateTo(uri))
                return
            expected = ""
        }
        missing = state === "missing" ? uri : ""
        problem = missing ? "" : state === "outside" ? qsTr("This folder is outside the linked roots.")
                                                     : qsTr("The matching folder cannot be opened. Check access and folder type.")
        open()
    }
    onRightChanged: if (linked) unlink()
    onTabChanged: if (linked) unlink()
    onRejected: unlink()
    onOpened: releaseButton.forceActiveFocus()
    objectName: "pairedNavigation"
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.scaled(520), parent ? parent.width - Theme.spaceL : Theme.scaled(520))
    modal: true
    padding: Theme.dialogInset
    closePolicy: Popup.CloseOnEscape
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusDialog
        border.color: Theme.outline
        border.width: 1
    }
    contentItem: ColumnLayout {
        spacing: Theme.spaceM
        Label {
            Layout.fillWidth: true
            text: pair.missing ? qsTr("Matching folder not found") : qsTr("Linked navigation paused")
            color: Theme.onSurface
            font.pixelSize: Theme.iconStandard
            wrapMode: Text.Wrap
        }
        Label {
            objectName: "pairedPath"
            Layout.fillWidth: true
            text: pair.missing ? Format.displayPath(pair.missing) : pair.problem
            textFormat: Text.PlainText
            color: Theme.onSurfaceVariant
            maximumLineCount: 4
            elide: Text.ElideMiddle
            wrapMode: Text.WrapAnywhere
            Accessible.name: text
        }
        ToolbarButton {
            id: releaseButton
            onClicked: pair.unlink()
            objectName: "pairedDisconnect"
            Layout.fillWidth: true
            text: pair.commandText
            symbol: "link"
            wrapText: true
        }
        ToolbarButton {
            onClicked: {
                pair.creating = true
                pair.left.directoryModel.createPairedFolder()
            }
            objectName: "pairedCreate"
            Layout.fillWidth: true
            visible: !!pair.missing
            enabled: !pair.creating
            text: pair.creating ? qsTr("Creating folder…") : qsTr("Create matching folder")
            symbol: "create_new_folder"
            wrapText: true
        }
    }
    Connections {
        function onActiveLocationChanged() { pair.changed(pair.left) }
        target: pair.left
    }
    Connections {
        function onActiveLocationChanged() { pair.changed(pair.right) }
        target: pair.right
    }
    Connections {
        function onPairedResult(state, uri) { pair.receive(state, uri) }
        target: pair.left?.directoryModel ?? null
    }
}
