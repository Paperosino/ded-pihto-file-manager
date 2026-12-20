pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

// A picker owns its own FolderModel. Only the host acts on the frozen result.
Dialog {
    id: dialog
    enum Mode { SelectFolder, OpenFile, OpenFiles }
    property int mode: FilePicker.OpenFile
    property bool localOnly: false
    readonly property bool inArchive: picker.location.startsWith("archive://")
    readonly property string currentUri: inArchive && !localOnly ? picker.location : picker.canonicalLocation(picker.location)
    property string category: ""
    property string startDirectory: ""
    property string controlPrefix: "picker"
    property bool confirmationAllowed: true
    property Item returnFocusItem
    property string confirmText: foldersOnly ? qsTr("Select folder") : qsTr("Open")
    property string accessibleName: foldersOnly ? qsTr("Select folder") : qsTr("Choose files")
    readonly property bool foldersOnly: mode === FilePicker.SelectFolder
    readonly property alias destination: picker
    property bool pathEdited: false
    property string previousFolder: ""
    readonly property bool settled: !picker.busy && !picker.refreshing && !picker.sorting
    signal picked(var uris, string sources)
    function navigate(path) {
        if (destinationInput.inputMethodComposing || destinationPaste.confirmationBlocked) return
        picker.clearSelection()
        pathEdited = !(path.startsWith("archive://") && !localOnly
            ? picker.openPickerArchive(path) : picker.openDirectory(path))
        if (!pathEdited) destinationInput.text = picker.location
    }
    function activate(row, toggle) {
        if (!settled || row < 0) return
        if (picker.isDirectoryRow(row)) {
            pathEdited = false
            picker.clearSelection()
            picker.openRow(row)
        } else if (!foldersOnly && picker.isFileRow(row)) {
            picker.selectRow(row, mode === FilePicker.OpenFiles && toggle ? 1 : 0)
        }
    }
    function submit() {
        if (!confirmButton.enabled || !opened) return
        const folder = currentUri
        const sources = foldersOnly || inArchive ? "[]" : picker.selectedSourcesJson()
        const uris = foldersOnly ? [folder] : JSON.parse(picker.selectedUrisJson() || "[]")
        if (!folder || !sources || !uris.length || (!foldersOnly && uris.length !== picker.selectedCount)) return
        if (!foldersOnly && !inArchive && JSON.parse(sources).length !== uris.length) return
        if (!inArchive) picker.rememberPickerFolder(category)
        picked(uris, sources)
        close()
    }
    // REQ-UX-023: product-owned bounded async clipboard publication/paste for
    // the destination text.
    FilenamePastePolicy {
        id: destinationPaste
        target: destinationInput
        plainText: true
    }

    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(560, parent ? parent.width - 32 : 560)
    height: Math.min(520, parent ? parent.height - 32 : 520)
    padding: Theme.space2XL
    modal: true
    focus: true
    // Embedded consumers can share the window shortcut guard without knowing its panels.
    Binding {
        readonly property var host: dialog.ApplicationWindow.window
        target: host && "pickerOpen" in host ? host : null
        property: "pickerOpen"
        value: true
        when: dialog.visible && !!target
        restoreMode: Binding.RestoreBindingOrValue
    }
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
    onOpened: {
        pathEdited = false
        picker.clearSelection()
        previousFolder = picker.pickerFolder(category)
        if (startDirectory.length) navigate(startDirectory)
        else if (previousFolder.length) picker.restoreDirectory(previousFolder)
        else picker.goHome()
        destinationInput.text = picker.location
        cancelButton.forceActiveFocus()
    }
    onAboutToHide: destinationPaste.invalidateScope()
    onClosed: { destinationPaste.invalidateScope(); picker.stopWatching(); if (returnFocusItem) returnFocusItem.forceActiveFocus() }

    font.family: Theme.fontFamily
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.blobLargeRadius
        border.width: 1
        border.color: Theme.outline
    }
    header: Label {
        text: dialog.accessibleName
        textFormat: Text.PlainText
        elide: Text.ElideRight
        font.pixelSize: Theme.fontLarge
        color: Theme.mOnSurface
        padding: Theme.space2XL
        bottomPadding: Theme.spaceM
    }
    contentItem: ColumnLayout {
        spacing: Theme.spaceM
        RowLayout {
            Layout.fillWidth: true
            spacing: Theme.spaceS
            TextField {
                id: destinationInput
                objectName: dialog.controlPrefix + "DestinationInput"
                ContextMenu.menu: TextPasteMenu { editor: destinationInput; policy: destinationPaste }
                Layout.fillWidth: true
                implicitHeight: Math.max(Theme.touchTargetSize, Theme.scaled(40))
                placeholderText: qsTr("Folder path")
                placeholderTextColor: Theme.mOnSurfaceVariant
                Accessible.name: qsTr("Folder path")
                selectByMouse: true
                color: Theme.mOnSurface
                selectedTextColor: Theme.mOnPrimaryContainer
                selectionColor: Theme.primaryContainer
                font.family: Theme.fontFamily
                background: Rectangle { color: Theme.surfaceContainer; radius: Theme.radiusSmall; border.color: destinationInput.activeFocus ? Theme.focusRingColor : Theme.outline; border.width: destinationInput.activeFocus ? Theme.focusStrokeWidth : 1 }
                onTextEdited: dialog.pathEdited = true
                onAccepted: dialog.navigate(text)
            }
            ToolbarButton {
                objectName: dialog.controlPrefix + "OpenDestination"
                text: qsTr("Go")
                symbol: "arrow_forward"
                compact: true
                enabled: dialog.settled && destinationInput.text.length > 0 && !destinationPaste.confirmationBlocked
                onClicked: dialog.navigate(destinationInput.text)
            }
        }

        TextPasteStatus {
            objectName: dialog.controlPrefix + "PasteStatus"
            policy: destinationPaste
        }

        RowLayout {
            Layout.fillWidth: true
            spacing: Theme.spaceS
            ToolbarButton { objectName: dialog.controlPrefix + "UpButton"; text: qsTr("Up"); symbol: "arrow_upward"; compact: true; enabled: dialog.settled && picker.location !== "/" && !(dialog.inArchive && picker.location.endsWith("!/")); onClicked: { dialog.pathEdited = false; picker.clearSelection(); picker.goUp() } }
            Label {
                objectName: dialog.controlPrefix + "DestinationPath"
                Layout.fillWidth: true
                text: picker.location
                textFormat: Text.PlainText
                color: Theme.mOnSurfaceVariant
                elide: Text.ElideMiddle
            }
            ToolbarButton {
                objectName: dialog.controlPrefix + "PreviousFolder"
                visible: dialog.previousFolder.length > 0
                enabled: dialog.settled
                symbol: "history"
                toolTipText: qsTr("Last folder")
                Accessible.name: toolTipText
                onClicked: dialog.navigate(dialog.previousFolder)
            }
        }
        Label {
            Layout.fillWidth: true
            visible: picker.error.length > 0
            text: picker.error
            textFormat: Text.PlainText
            maximumLineCount: 3
            elide: Text.ElideRight
            color: Theme.error
            wrapMode: Text.Wrap
        }
        ScrollView {
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            ScrollBar.vertical.policy: ScrollBar.AsNeeded
            ListView {
                id: moveFolderList
                objectName: dialog.controlPrefix + "FolderList"
                model: picker
                spacing: 2
                activeFocusOnTab: true
                enabled: visible
                keyNavigationEnabled: true
                currentIndex: count > 0 ? 0 : -1
                Keys.onReturnPressed: dialog.activate(currentIndex, false)
                Keys.onEnterPressed: dialog.activate(currentIndex, false)
                Keys.onSpacePressed: dialog.activate(currentIndex, true)
                Keys.onEscapePressed: event => { event.accepted = true; dialog.reject() }
                delegate: Rectangle {
                    id: folderRow
                    required property int index
                    required property string name
                    required property bool isDirectory
                    required property bool isSelected
                    objectName: dialog.controlPrefix + "Row" + index
                    visible: folderRow.isDirectory || !dialog.foldersOnly
                    enabled: dialog.settled && (folderRow.isDirectory || picker.isFileRow(index))
                    Accessible.selected: isSelected
                    Accessible.onPressAction: dialog.activate(index, true)
                    height: (folderRow.isDirectory || !dialog.foldersOnly) ? Math.max(Theme.touchTargetSize, Theme.scaled(40)) : 0
                    width: ListView.view.width
                    radius: Theme.radiusSmall
                    color: isSelected ? Theme.primaryContainer : folderHover.hovered ? Theme.surfaceContainer : "transparent"
                    border.width: moveFolderList.activeFocus && moveFolderList.currentIndex === folderRow.index ? Theme.focusStrokeWidth : 0
                    border.color: Theme.focusRingColor
                    Accessible.role: Accessible.ListItem
                    Accessible.name: folderRow.name
                    HoverHandler { id: folderHover }
                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: Theme.spaceM
                        anchors.rightMargin: Theme.spaceM
                        spacing: Theme.spaceS
                        MaterialIcon { symbol: folderRow.isDirectory ? "folder" : "description"; color: folderRow.isSelected ? Theme.onPrimaryContainer : Theme.primary; font.pixelSize: Theme.scaled(20) }
                        Label {
                            Layout.fillWidth: true
                            text: folderRow.name
                            textFormat: Text.PlainText
                            color: folderRow.isSelected ? Theme.onPrimaryContainer : Theme.mOnSurface
                            elide: Text.ElideMiddle
                            font.family: Theme.fontFamily
                        }
                    }
                    TapHandler {
                        onTapped: {
                            moveFolderList.currentIndex = folderRow.index
                            moveFolderList.forceActiveFocus()
                            dialog.activate(folderRow.index, true)
                        }
                    }
                }
            }
        }
    }
    footer: Item {
        implicitHeight: Theme.scaled(80)
        RowLayout {
            anchors.fill: parent
            anchors.margins: Theme.space2XL
            anchors.topMargin: Theme.spaceM
            spacing: Theme.spaceS
            Item { Layout.fillWidth: true }
            ToolbarButton {
                id: cancelButton
                objectName: dialog.controlPrefix + "Cancel"
                text: qsTr("Cancel")
                onClicked: dialog.reject()
            }
            ToolbarButton {
                objectName: dialog.controlPrefix + "Confirm"
                id: confirmButton
                text: dialog.confirmText
                enabled: dialog.confirmationAllowed && dialog.settled && !picker.error.length
                    && !dialog.pathEdited && !destinationPaste.confirmationBlocked && !destinationInput.inputMethodComposing
                    && dialog.currentUri.length > 0
                    && (dialog.foldersOnly || (dialog.mode === FilePicker.OpenFile && picker.selectedCount === 1)
                        || (dialog.mode === FilePicker.OpenFiles && picker.selectedCount > 0))
                onClicked: dialog.submit()
            }
        }
    }
    FolderModel {
        id: picker
        objectName: dialog.controlPrefix + "DestinationModel"
        onLocationChanged: if (!dialog.pathEdited) destinationInput.text = location
    }
    enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
    exit: Transition { NumberAnimation { property: "opacity"; from: 1; to: 0; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
}
