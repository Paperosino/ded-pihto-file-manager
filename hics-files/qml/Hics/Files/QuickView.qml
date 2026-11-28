pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

/// Quick view (REQ-SEL-015): Space previews the selected entry without launching an
/// application.
///
/// The preview is deliberately conservative: it shows what the application can display
/// without executing anything, and says so when it cannot preview the type. Opening the
/// file in an application stays a separate, explicit action.
Dialog {
    id: quickView
    objectName: "quickView"
    property string entryName: ""
    property string entryUri: ""
    property bool directory: false
    /// The preview sentence, exposed so a probe can assert it without reading the UI tree.
    readonly property string bodyText: directory
        ? qsTr("A folder. Open it to see what is inside.")
        : qsTr("No preview is available for this type. Open the file to view it.")
    property Item returnFocusItem

    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(640, parent ? parent.width - 32 : 640)
    height: Math.min(480, parent ? parent.height - 32 : 480)
    padding: Theme.space2XL
    modal: true
    closePolicy: Popup.CloseOnEscape
    function showFor(name, uri, isDirectory) {
        entryName = name
        entryUri = uri
        directory = isDirectory
        open()
    }
    onClosed: if (returnFocusItem) returnFocusItem.forceActiveFocus()

    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.blobLargeRadius
        border.width: 1
        border.color: Theme.outlineVariant
    }
    header: Label {
        text: quickView.entryName
        elide: Text.ElideMiddle
        textFormat: Text.PlainText
        font.pixelSize: Theme.fontLarge
        font.family: Theme.fontFamily
        color: Theme.mOnSurface
        padding: Theme.space2XL
        bottomPadding: Theme.spaceM
    }
    contentItem: ColumnLayout {
        spacing: Theme.spaceM
        Label {
            objectName: "quickViewBody"
            Layout.fillWidth: true
            Layout.fillHeight: true
            //: %1 is the entry's name; the preview cannot render this type.
            text: quickView.bodyText
            color: Theme.mOnSurfaceVariant
            wrapMode: Text.Wrap
            verticalAlignment: Text.AlignTop
            font.family: Theme.fontFamily
            textFormat: Text.PlainText
        }
        Label {
            Layout.fillWidth: true
            text: quickView.entryUri
            color: Theme.mOnSurfaceVariant
            elide: Text.ElideMiddle
            font.pixelSize: Theme.fontSmall
            textFormat: Text.PlainText
        }
    }
    footer: Item {
        implicitHeight: 64
        RowLayout {
            anchors.fill: parent
            anchors.margins: Theme.space2XL
            anchors.topMargin: Theme.spaceM
            Item { Layout.fillWidth: true }
            ToolbarButton { objectName: "quickViewClose"; text: qsTr("Close"); onClicked: quickView.close() }
        }
    }
    enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
    exit: Transition { NumberAnimation { property: "opacity"; from: 1; to: 0; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
}