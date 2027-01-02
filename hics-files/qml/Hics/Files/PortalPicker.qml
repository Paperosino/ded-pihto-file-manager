pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

// One window for the service, one fresh dialog and FolderModel for each request.
// Never use the caller's free-form strings for the window title or consent action.
ApplicationWindow {
    id: host
    property FilePicker activePicker: null
    function syncRequest() {
        const input = portalProvider.request;
        if (activePicker && activePicker.input.token === input.token)
            return;
        if (activePicker) {
            const retired = activePicker;
            activePicker = null;
            retired.close();
            retired.destroy();
        }
        if (!input.token) {
            hide();
            return;
        }
        activePicker = factory.createObject(contentItem, {
                                                input: input
                                            });
        if (!activePicker) {
            portalProvider.finish(input.token, [], true, 0, []);
            return;
        }
        show();
        portalProvider.attach(host, input.token);
        activePicker.open();
        requestActivate();
    }
    function respond(sender, uris) {
        if (sender !== activePicker || sender.input.token !== portalProvider.request.token)
            return;
        portalProvider.finish(sender.input.token, uris, uris.length === 0, sender.groupIndex, sender.answers);
    }
    onClosing: event => {
        event.accepted = false;
        if (activePicker)
            respond(activePicker, []);
    }
    Component.onCompleted: syncRequest()
    objectName: "portalPickerWindow"
    title: qsTr("File access")
    visible: false
    color: Theme.surface
    font.family: Theme.fontFamily
    minimumWidth: Math.min(Theme.scaled(440), Screen.width)
    minimumHeight: Math.min(Theme.scaled(520), Screen.height)
    width: Math.min(Theme.scaled(680), Screen.width)
    height: Math.min(Theme.scaled(680), Screen.height)
    Connections {
        function onRequestChanged() {
            host.syncRequest();
        }
        target: portalProvider
    }
    Component {
        id: factory
        FilePicker {
            id: picker
            required property var input
            property int groupIndex: input.selected
            property var answers: input.choices.map(choice => choice.initial)
            readonly property bool batch: input.files.length > 0
            readonly property bool saving: !!input.save
            readonly property string targetUri: batch ? currentUri : saving && nameField.text.length
                                                && currentUri.length ? portalProvider.saveUri(
                                                                           currentUri,
                                                                           nameField.text) : ""
            property list<string> resultUris: []
            property int serial: 0
            property bool checking: false
            property bool checkFailed: false
            property string reviewed: ""
            readonly property var collisions: reviewed ? JSON.parse(reviewed).map(item => item.name) : []
            function clearReview(): void {
                ++serial;
                checking = false;
                checkFailed = false;
                reviewed = "";
                replaceConsent.checked = false;
            }
            function changeGroup(index: int): void {
                if (index === groupIndex)
                    return;
                destination.clearSelection();
                clearReview();
                groupIndex = index;
            }
            onTargetUriChanged: clearReview()
            onPathEditedChanged: if (pathEdited) clearReview()
            onPicked: uris => {
                if (!saving) {
                    resultUris = uris;
                    return;
                }
                if (!confirmationAllowed || !targetUri.length || checking)
                    return;
                const names = batch ? input.files : [nameField.text];
                checking = destination.reviewPortalTargets(++serial, JSON.stringify(names));
                checkFailed = !checking;
            }
            initialNameField: saving && !batch ? nameField : null
            deferLocalClose: saving
            objectName: "portalPicker"
            controlPrefix: "portalPicker"
            localOnly: true
            filteredRows: input.labels.length && !foldersOnly ? portalProvider.filtered(destination, groupIndex) : null
            mode: input.directory && input.multiple ? FilePicker.SelectFolders : saving || input.directory ? FilePicker.SelectFolder : input.multiple ? FilePicker.OpenFiles :
                                                                                         FilePicker.OpenFile
            startDirectory: input.currentFolder ?? ""
            confirmText: pickDirectories ? qsTr("Select folders") : saving ? qsTr("Save") : foldersOnly ? qsTr("Select folder") : qsTr("Open")
            confirmationAllowed: !saving || (targetUri.length > 0 &&
                                             !nameField.inputMethodComposing &&
                                             !namePaste.confirmationBlocked
                                             && !checking && (!reviewed || replaceConsent.checked))
            width: parent ? parent.width - Theme.spaceXL : host.width
            height: parent ? parent.height - Theme.spaceXL : host.height
            //: %1 is the application ID verified by the desktop portal.
            requestingApplication: input.appId ? qsTr("Requested by %1").arg(input.appId) : qsTr("Local application")
            header: ColumnLayout {
                spacing: Theme.spaceS
                Label {
                    objectName: "portalPickerTitle"
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    Layout.leftMargin: Theme.space2XL
                    Layout.rightMargin: Theme.space2XL
                    Layout.topMargin: Theme.spaceXL
                    text: picker.input.title || picker.confirmText
                    textFormat: Text.PlainText
                    font.pixelSize: Theme.fontDialogTitle
                    elide: Text.ElideRight
                    color: Theme.mOnSurface
                }
                ToolbarButton {
                    id: filterButton
                    onClicked: formats.popup()
                    objectName: "portalCurrentFilter"
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    Layout.leftMargin: Theme.space2XL
                    Layout.rightMargin: Theme.space2XL
                    visible: picker.input.labels.length > 0
                    text: picker.input.labels[picker.groupIndex] ?? ""
                    symbol: "filter_alt"
                    trailingSymbol: "expand_more"
                    HicsMenu {
                        id: formats
                        exitFocusTarget: filterButton
                        Instantiator {
                            onObjectAdded: (index, object) => formats.insertItem(index, object)
                            onObjectRemoved: (index, object) => formats.removeItem(object)
                            model: picker.input.labels
                            delegate: MenuItem {
                                id: option
                                required property int index
                                required property string modelData
                                onTriggered: picker.changeGroup(index)
                                objectName: "portalFormat" + index
                                text: modelData
                                checked: picker.groupIndex === index
                                Accessible.name: text
                                Accessible.checkable: true
                                Accessible.checked: checked
                                indicator: null
                                padding: Theme.spaceS
                                contentItem: Label {
                                    text: option.text
                                    textFormat: Text.PlainText
                                    elide: Text.ElideRight
                                    font.bold: option.checked
                                    color: option.highlighted ? Theme.onPrimaryContainer : Theme.onSurface
                                }
                                background: Rectangle {
                                    implicitHeight: Theme.touchTargetSize
                                    radius: Theme.radiusSmall
                                    color: option.highlighted ? Theme.primaryContainer : "transparent"
                                }
                            }
                        }
                    }
                }
                ListView {
                    Layout.fillWidth: true
                    Layout.leftMargin: Theme.space2XL
                    Layout.rightMargin: Theme.space2XL
                    Layout.preferredHeight: Math.min(contentHeight, Theme.touchTargetSize * 2)
                    visible: count > 0
                    clip: true
                    model: picker.input.choices
                    ScrollBar.vertical: ScrollBar {}
                    delegate: ToolbarButton {
                        required property int index
                        required property var modelData
                        function choice(): int { return modelData.ids.indexOf(picker.answers[index]); }
                        onClicked: {
                            const values = picker.answers.slice();
                            values[index] = modelData.ids[(choice() + 1) % modelData.ids.length];
                            picker.answers = values;
                        }
                        onActiveFocusChanged: if (activeFocus)
                            ListView.view.positionViewAtIndex(index, ListView.Contain)
                        width: ListView.view.width - Theme.spaceM
                        symbol: modelData.labels.length ? "chevron_right" : choice() ? "check_box" : "check_box_outline_blank"
                        text: modelData.label + (modelData.labels.length ? " · " + modelData.labels[choice()] : "")
                        Accessible.role: modelData.labels.length ? Accessible.Button : Accessible.CheckBox
                        Accessible.checked: !modelData.labels.length && choice() === 1
                    }
                }
                ListView {
                    objectName: "portalFiles"
                    Layout.fillWidth: true
                    Layout.leftMargin: Theme.space2XL
                    Layout.rightMargin: Theme.space2XL
                    Layout.preferredHeight: Math.min(contentHeight, Theme.touchTargetSize * 2)
                    visible: picker.batch
                    clip: true
                    model: picker.input.files
                    activeFocusOnTab: true
                    ScrollBar.vertical: ScrollBar {}
                    delegate: Label {
                        required property string modelData
                        width: ListView.view.width - Theme.spaceM
                        //: %1 is the file name that already exists in the destination.
                        text: picker.collisions.includes(modelData) ? qsTr("Already exists · %1").arg(modelData) : modelData
                        textFormat: Text.PlainText
                        wrapMode: Text.WrapAnywhere
                        color: Theme.onSurface
                    }
                }
                TextField {
                    id: nameField
                    onAccepted: if (!inputMethodComposing && !namePaste.confirmationBlocked) picker.submit()
                    objectName: "portalPickerSaveName"
                    Keys.onEscapePressed: event => {
                        event.accepted = !inputMethodComposing;
                        if (event.accepted)
                            picker.reject();
                    }
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    Layout.leftMargin: Theme.space2XL
                    Layout.rightMargin: Theme.space2XL
                    visible: picker.saving && !picker.batch
                    implicitHeight: Math.max(Theme.touchTargetSize, Theme.scaled(40))
                    text: picker.input.currentName || ""
                    placeholderText: qsTr("File name")
                    placeholderTextColor: Theme.mOnSurfaceVariant
                    Accessible.name: placeholderText
                    selectByMouse: true
                    color: Theme.mOnSurface
                    selectedTextColor: Theme.mOnPrimaryContainer
                    selectionColor: Theme.primaryContainer
                    font.family: Theme.fontFamily
                    background: Rectangle {
                        color: Theme.surfaceContainer
                        radius: Theme.radiusSmall
                        border.color: nameField.activeFocus ? Theme.focusRingColor : Theme.outline
                        border.width: nameField.activeFocus ? Theme.focusStrokeWidth : 1
                    }
                    ContextMenu.menu: TextPasteMenu {
                        editor: nameField
                        policy: namePaste
                    }
                }
                FilenamePastePolicy {
                    id: namePaste
                    target: nameField
                    plainText: true
                }
                TextPasteStatus {
                    Layout.leftMargin: Theme.space2XL
                    Layout.rightMargin: Theme.space2XL
                    policy: namePaste
                }
                Label {
                    Layout.fillWidth: true
                    Layout.leftMargin: Theme.space2XL
                    Layout.rightMargin: Theme.space2XL
                    visible: picker.saving && !!nameField.text && !!picker.currentUri &&
                             !picker.targetUri
                    text: qsTr("Enter a valid file name without slashes.")
                    textFormat: Text.PlainText
                    color: Theme.error
                    wrapMode: Text.Wrap
                    Accessible.role: Accessible.AlertMessage
                }
                Label {
                    Layout.fillWidth: true
                    Layout.leftMargin: Theme.space2XL
                    Layout.rightMargin: Theme.space2XL
                    visible: picker.checking || picker.checkFailed
                    text: picker.checking ? qsTr("Checking destination…") : qsTr("Cannot verify the destination. Check access or choose another folder.")
                    color: picker.checkFailed ? Theme.error : Theme.onSurfaceVariant
                    wrapMode: Text.Wrap
                }
                ToolbarButton {
                    id: replaceConsent
                    objectName: "portalPickerReplaceConsent"
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    Layout.leftMargin: Theme.space2XL
                    Layout.rightMargin: Theme.space2XL
                    visible: picker.collisions.length > 0
                    enabled: !picker.checking && picker.settled && !picker.pathEdited && !!picker.targetUri
                    //: %1 is the number of conflicting files or a single file name.
                    text: picker.batch ? qsTr("Replace existing files (%1)").arg(picker.collisions.length) :
                                         //: %1 is the existing file name.
                                         qsTr("Replace %1").arg(nameField.text)
                    symbol: checked ? "check_box" : "check_box_outline_blank"
                    checkable: true
                    wrapText: true
                    Accessible.role: Accessible.CheckBox
                    Accessible.checked: checked
                }
            }
            Connections {
                function onPortalTargetsReviewed(serial, report) {
                    if (serial !== picker.serial || !picker.opened)
                        return;
                    picker.checking = false;
                    if (!report || !picker.settled || picker.pathEdited) {
                        picker.clearReview();
                        picker.checkFailed = true;
                        return;
                    }
                    if (report !== "[]" && (report !== picker.reviewed || !replaceConsent.checked)) {
                        replaceConsent.checked = false;
                        picker.reviewed = report;
                        replaceConsent.forceActiveFocus();
                        return;
                    }
                    if (!picker.confirmationAllowed)
                        return;
                    picker.resultUris = [picker.targetUri];
                    picker.close();
                }
                target: picker.destination
            }
            Connections {
                function onClosed() {
                    host.respond(picker, picker.resultUris);
                }
                function onAboutToHide() {
                    namePaste.invalidateScope();
                }
                target: picker
            }
        }
    }
}
