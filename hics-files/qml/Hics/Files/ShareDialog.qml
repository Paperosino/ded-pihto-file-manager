pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

Dialog {
    id: dialog
    required property FileActivation launcher
    property var owner
    property string identity
    property string uri
    property string filename
    property string snapshot
    property bool singleSelection: false
    property string route
    property string device
    property string destination
    property var devices: []
    property int generation: 0
    property bool sending: false
    signal phone(var view)
    signal notice(string message)
    function showFor(view, row) {
        const model = view.activeDirectoryModel;
        if (sending || row < 0 || view.treeActive || model.isDirectoryRow(row)
                || !model.rowUri(row).startsWith("file:///")) {
            notice(qsTr("Choose a local file."));
            return;
        }
        owner = view;
        identity = model.rowIdentity(row);
        uri = model.rowUri(row);
        filename = model.rowName(row);
        snapshot = view.selectionSourcesJson();
        const selected = JSON.parse(model.selectedUrisJson() || "[]");
        singleSelection = selected.length === 1 && selected[0] === uri;
        route = "";
        devices = [];
        const serial = ++generation;
        open();
        Format.shareDevices(data => {
            if (serial === generation && visible)
                devices = JSON.parse(data);
        });
    }
    function choose(kind, label, key = "") {
        route = kind;
        destination = label;
        device = key;
        if (kind === "mail") {
            address.forceActiveFocus();
            address.selectAll();
        } else
            cancel.forceActiveFocus();
    }
    function confirm() {
        const model = owner?.activeDirectoryModel;
        const row = model ? model.rowForIdentity(identity) : -1;
        if (row < 0 || model.rowUri(row) !== uri || owner.selectionSourcesJson() !== snapshot) {
            reject();
            notice(qsTr("The selection changed. Choose the file again."));
            return;
        }
        if (!proceed.enabled)
            return;
        if (route === "device") {
            sending = true;
            Format.shareDevice(device, uri, ok => {
                sending = false;
                notice(ok ? qsTr("Request handed to KDE Connect.") : qsTr("KDE Connect could not accept the request."));
            });
        } else if (route === "mail") {
            launcher.shareMail(uri, filename, address.text);
        } else if (route === "app") {
            launcher.openExternal(uri, filename);
        } else if (route === "phone") {
            phone(owner);
        }
        accept();
    }
    onOpened: {
        shareScroll.rewind();
        app.forceActiveFocus();
    }
    onAboutToHide: {
        ++generation;
        paste.invalidateScope();
        address.clear();
    }
    objectName: "shareDialog"
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.scaled(480), parent.width - Theme.spaceL)
    height: Math.min(Theme.scaled(500), parent.height - Theme.spaceL)
    padding: Theme.spaceL
    modal: true
    closePolicy: Popup.CloseOnEscape
    title: qsTr("Send to…")
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusDialog
        border.color: Theme.outline
    }
    header: Label {
        padding: Theme.spaceL
        text: dialog.title
        color: Theme.mOnSurface
        font.family: Theme.fontFamily
        font.pixelSize: Theme.fontHeadline
    }
    contentItem: ColumnLayout {
        Label {
            Layout.fillWidth: true
            text: dialog.filename
            textFormat: Text.PlainText
            elide: Text.ElideMiddle
            FullTextHint {}
            color: Theme.primary
            font.family: Theme.fontFamily
        }
        DocumentScroll {
            id: shareScroll
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            contentWidth: availableWidth
            ColumnLayout {
                FormFocus { viewport: shareScroll.contentItem }
                width: dialog.availableWidth
                ToolbarButton {
                    id: app
                    onClicked: dialog.choose("app", text)
                    objectName: "shareApp"
                    Layout.fillWidth: true
                    symbol: "apps"
                    text: qsTr("Another application")
                    checked: dialog.route === "app"
                }
                ToolbarButton {
                    onClicked: dialog.choose("mail", text)
                    objectName: "shareMail"
                    Layout.fillWidth: true
                    symbol: "mail"
                    text: qsTr("Email draft")
                    checked: dialog.route === "mail"
                }
                TextField {
                    id: address
                    onAccepted: if (proceed.enabled) proceed.forceActiveFocus(Qt.TabFocusReason)
                    objectName: "shareAddress"
                    Layout.fillWidth: true
                    visible: dialog.route === "mail"
                    maximumLength: 254
                    implicitHeight: Math.max(Theme.touchTargetSize, Theme.scaled(40))
                    leftPadding: Theme.spaceM
                    rightPadding: Theme.spaceM
                    placeholderText: qsTr("Recipient email")
                    Accessible.name: placeholderText
                    validator: RegularExpressionValidator { regularExpression: /[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+/ }
                    color: Theme.onSurface
                    placeholderTextColor: Theme.onSurfaceVariant
                    font.family: Theme.fontFamily
                    background: Rectangle {
                        radius: Theme.radiusSmall
                        color: Theme.surfaceContainer
                        border.color: address.activeFocus ? Theme.focusRingColor : Theme.outline
                    }
                    ContextMenu.menu: TextPasteMenu { editor: address; policy: paste }
                }
                FilenamePastePolicy { id: paste; target: address; plainText: true }
                TextPasteStatus { policy: paste }
                Repeater {
                    model: dialog.devices
                    delegate: ToolbarButton {
                        required property var modelData
                        onClicked: dialog.choose("device", text, modelData.key)
                        objectName: "shareDevice"
                        Layout.fillWidth: true
                        symbol: "devices"
                        //: %1 is the paired device name and %2 its identifier.
                        text: qsTr("KDE Connect · %1 · %2").arg(modelData.name).arg(modelData.key)
                        checked: dialog.route === "device" && dialog.device === modelData.key
                    }
                }
                ToolbarButton {
                    onClicked: dialog.choose("phone", text)
                    objectName: "sharePhone"
                    Layout.fillWidth: true
                    visible: dialog.singleSelection
                    symbol: "smartphone"
                    text: qsTr("Connected phone (MTP)")
                    checked: dialog.route === "phone"
                }
            }
        }
        Label {
            Layout.fillWidth: true
            visible: dialog.route.length > 0
            textFormat: Text.PlainText
            //: %1 identifies the receiving device.
            text: dialog.route === "mail" ? qsTr("Review and send the draft in your email app.")
                  //: %1 identifies the receiving device.
                  : dialog.route === "device" ? qsTr("Send now to %1?").arg(dialog.destination)
                  : qsTr("Choose the recipient in the next window.")
            color: Theme.mOnSurface
            font.family: Theme.fontFamily
            wrapMode: Text.Wrap
        }
        RowLayout {
            ToolbarButton {
                id: cancel
                onClicked: dialog.reject()
                text: qsTr("Cancel")
            }
            Item { Layout.fillWidth: true }
            ToolbarButton {
                id: proceed
                onClicked: dialog.confirm()
                objectName: "shareConfirm"
                enabled: !!dialog.route && !dialog.sending && !dialog.launcher.preparing
                         && !dialog.launcher.portalBusy && (dialog.route !== "mail" ||
                            (address.acceptableInput && !address.inputMethodComposing && !paste.confirmationBlocked))
                text: dialog.route === "device" ? qsTr("Send") : qsTr("Continue")
                checked: enabled
            }
        }
    }
}
