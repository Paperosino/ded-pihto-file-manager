pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

// Confirmation for irreversible deletion (REQ-OPS-062).
//
// Permanent removal must never be the default action: this dialog names the objects,
// states that the trash is bypassed, and only the second, explicitly worded button acts.
// Cancel receives the initial focus, so a mistaken Enter cannot destroy anything.
Dialog {
    id: dialog
    // REQ-A11Y-016/026: destructive confirmation is announced as an alert.
    property bool otherLinks: false
    readonly property string linkWarning: qsTr(
                                              "This selection includes hard links. Unselected links will still give access to the file data.")
    //: %1 explains that unselected hard links still reference the data.
    readonly property string accessibleName: otherLinks ? qsTr("Delete permanently? %1").arg(
                                                              linkWarning) : qsTr(
                                                              "Delete permanently?")
    property var names: []
    // Captured before open; confirmation must never read the live selection.
    property bool writeAllowed: true
    property string sourcesJson: ""
    property Item returnFocusItem

    readonly property int count: names.length
    readonly property string summary: {
        if (count === 0)
            return "";
        const listed = names.slice(0, 5).map(name => Format.displayName(name)).join(", ");
        //: %1 summarizes the visible names. %Ln counts additional entries.
        return count > 5 ? qsTr("%1 and %Ln more", "", Number(count - 5) || 0).arg(listed) : listed;
    }
    signal confirmed(string sourcesJson)
    onOpened: {
        cancelButton.forceActiveFocus();
    }
    onClosed: if (returnFocusItem)
                  returnFocusItem.forceActiveFocus()
    objectName: "permanentDeleteDialog"

    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(560, parent ? parent.width - 32 : 560)
    padding: Theme.space2XL
    modal: true
    closePolicy: Popup.CloseOnEscape

    font.family: Theme.fontFamily
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.blobLargeRadius
        border.width: 1
        border.color: Theme.error
    }
    header: Label {
        text: qsTr("Delete permanently?")
        font.pixelSize: Theme.fontLarge
        color: Theme.mOnSurface
        padding: Theme.space2XL
        bottomPadding: Theme.spaceM
    }
    contentItem: ColumnLayout {
        spacing: Theme.spaceM
        Label {
            Layout.fillWidth: true
            text: qsTr("Files will be deleted, bypassing the trash. They cannot be restored.")
            color: Theme.mOnSurfaceVariant
            wrapMode: Text.Wrap
        }
        Label {
            objectName: "permanentDeleteLinkWarning"
            Layout.fillWidth: true
            visible: dialog.otherLinks
            text: dialog.linkWarning
            color: Theme.mOnErrorContainer
            background: Rectangle {
                radius: Theme.radiusMedium
                color: Theme.mErrorContainer
            }
            padding: Theme.spaceM
            wrapMode: Text.Wrap
        }
        Label {
            id: summaryLabel
            objectName: "permanentDeleteSummary"
            textFormat: Text.PlainText
            Layout.fillWidth: true
            //: %n is the number of objects; %1 is the list of their names.
            text: dialog.summary.length ? qsTr("To be deleted: %n — %1", "", dialog.count).arg(
                                              dialog.summary) :
                                          //: The numerus argument counts entries in this operation or view. Use the plural forms of the target language.
                                          qsTr("To be deleted: %n", "", dialog.count)
            color: Theme.mOnSurface
            wrapMode: Text.WrapAnywhere
            maximumLineCount: 6
            elide: Text.ElideRight
        }
        ListView {
            id: allNames
            objectName: "permanentDeleteNames"
            visible: dialog.count > 5 || summaryLabel.truncated
            Layout.fillWidth: true
            Layout.preferredHeight: Math.min(Theme.scaled(180), Math.max(Theme.scaled(64),
                                                                         dialog.parent.height
                                                                         * 0.2))
            clip: true
            activeFocusOnTab: visible
            model: visible ? dialog.names : []
            ScrollBar.vertical: ScrollBar {}
            delegate: Label {
                required property string modelData
                width: allNames.width - Theme.space2XL
                padding: Theme.spaceS
                text: Format.displayName(modelData)
                textFormat: Text.PlainText
                wrapMode: Text.WrapAnywhere
                color: Theme.mOnSurface
                background: Rectangle {
                    radius: Theme.medium
                    color: parent.ListView.isCurrentItem && allNames.activeFocus
                           ? Theme.primaryContainer : Theme.surfaceContainerHigh
                    // REQ-A11Y-037: the focus stop keeps a visible >= 2 px ring.
                    border.width: parent.ListView.isCurrentItem && allNames.activeFocus
                                  ? Theme.focusStrokeWidth : 0
                    border.color: Theme.focusRingColor
                }
            }
        }
    }
    footer: Item {
        implicitHeight: Theme.scaled(72)
        RowLayout {
            anchors.fill: parent
            anchors.margins: Theme.space2XL
            anchors.topMargin: Theme.spaceS
            spacing: Theme.spaceS
            Item {
                Layout.fillWidth: true
            }
            ToolbarButton {
                id: cancelButton
                onClicked: dialog.close()
                objectName: "permanentDeleteCancel"
                text: qsTr("Cancel")
            }
            ToolbarButton {
                id: deleteButton
                onClicked: {
                    const sources = dialog.sourcesJson;
                    dialog.confirmed(sources);
                    dialog.close();
                }
                objectName: "permanentDeleteConfirm"
                destructive: true
                text: qsTr("Delete forever")
                enabled: dialog.writeAllowed && dialog.sourcesJson.length > 0 && dialog.sourcesJson
                         !== "[]"
                // §13 #107: deliberate activation of this focused button only.
                // Keep the click path and its captured sources for all inputs.
                Shortcut {
                    onActivated: if (enabled)
                                     deleteButton.click()
                    sequences: ["Ctrl+Return", "Ctrl+Enter"]
                    autoRepeat: false
                    enabled: dialog.opened && dialog.count > 0 && deleteButton.activeFocus
                             && deleteButton.visible && deleteButton.enabled
                }
            }
        }
    }
    enter: Transition {
        NumberAnimation {
            property: "opacity"
            from: 0
            to: 1
            duration: Motion.popupEffectsDuration
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Motion.popupEffectsCurve
        }
    }
    exit: Transition {
        NumberAnimation {
            property: "opacity"
            from: 1
            to: 0
            duration: Motion.popupEffectsDuration
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Motion.popupEffectsCurve
        }
    }
}
