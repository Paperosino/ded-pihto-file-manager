pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

/// Same-window preview. The helper receives a pinned file descriptor, never this URI.
Dialog {
    id: quickView
    objectName: "quickView"
    property string entryName: ""
    property string entryUri: ""
    property bool directory: false
    signal openRequested(string uri, string name)
    Shortcut {
        sequences: ["Return", "Enter"]
        enabled: quickView.opened && !quickView.directory
        onActivated: {
            const uri = quickView.entryUri
            const name = quickView.entryName
            quickView.close()
            quickView.openRequested(uri, name)
        }
    }
    /// The name a screen reader hears: the dialog kind and the file being previewed.
    //: %1 is a displayed file or folder name.
    readonly property string accessibleName: entryName.length ? qsTr("Quick view: %1").arg(Format.displayName(entryName)) : qsTr("Quick view")
    property bool imageFailed: false
    property Item returnFocusItem
    readonly property string bodyText: directory
        ? qsTr("A folder. Open it to see what is inside.")
        : (preview.busy || (preview.kind === "image" && image.status === Image.Loading)) ? qsTr("Preparing preview…")
        : preview.kind === "text" ? preview.text
        : preview.kind === "image" ? (imageFailed ? qsTr("The image could not be decoded.") : qsTr("Image preview"))
        : errorText(preview.errorCode)
    function errorText(code) {
        switch (code) {
        case "": return qsTr("No preview is available for this type. Open the file to view it.")
        case "unsupported": return qsTr("No preview is available for this type. Open the file to view it.")
        case "encoding_unsupported": return qsTr("This text encoding is not supported by quick preview.")
        case "image_too_large": return qsTr("The image is too large for quick preview.")
        case "source_changed": return qsTr("The file changed while the preview was being prepared. Try again.")
        case "not_regular": return qsTr("Quick preview supports regular files. Symbolic links and special files are not followed.")
        case "timeout": return qsTr("Preparing the preview took too long. Try again.")
        case "helper_unavailable": return qsTr("The preview helper is not installed or could not be started.")
        case "read_failed": return qsTr("The file could not be read for preview.")
        case "decode_failed": return qsTr("The image could not be decoded.")
        default: return qsTr("The preview could not be prepared.")
        }
    }
    function showFor(name, uri, isDirectory) {
        // Stop rendering the old source before either of the new identifying fields changes.
        preview.cancel()
        imageFailed = false
        image.source = ""
        entryName = name
        entryUri = uri
        directory = isDirectory
        if (!directory) preview.inspect(uri)
        open()
    }
    /// Reported once the dialog is open: whether the keyboard focus really moved inside
    /// it. The probe and the accessibility bridge use this instead of reading focus
    /// themselves (REQ-A11Y-016).
    signal a11yOpened(bool focusInside)
    /// What a screen reader hears for this modal (REQ-A11Y-008/016). Qt publishes a Popup
    /// as a nameless `Dialog` for its popup item, and that item cannot be reached from QML
    /// to carry an attached name. The dialog therefore publishes its *content* as the
    /// named object: the column below is the dialog body, and the title names the entry.
    /// The header is where the visible dialog title lives, so both say the same thing.
    onOpened: {
        forceActiveFocus()
        // `Qt.callLater` waits for the content to be laid out, then reports the focus.
        Qt.callLater(() => quickView.a11yOpened(quickView.activeFocus || (quickView.contentItem && quickView.contentItem.activeFocus)))
    }
    PreviewModel { id: preview; objectName: "previewModel" }
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(800, parent ? parent.width - 32 : 800)
    height: Math.min(600, parent ? parent.height - 32 : 600)
    padding: Theme.space2XL
    modal: true
    closePolicy: Popup.CloseOnPressOutside | Popup.CloseOnEscape
    onClosed: {
        preview.cancel()
        image.source = ""
        if (returnFocusItem) returnFocusItem.forceActiveFocus()
    }
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.blobLargeRadius
        border.width: 1
        border.color: Theme.outline
    }
    header: Label {
        objectName: "quickViewHeader"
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
        BusyIndicator {
            Layout.alignment: Qt.AlignHCenter
            running: (preview.busy || image.status === Image.Loading) && !Motion.reduced
            visible: preview.busy || image.status === Image.Loading
            Accessible.name: qsTr("Preparing preview")
        }
        Item {
            Layout.fillWidth: true
            Layout.fillHeight: true
            Image {
                id: image
                objectName: "quickViewImage"
                anchors.fill: parent
                visible: !quickView.directory && !preview.busy && preview.kind === "image" && !quickView.imageFailed
                asynchronous: true
                cache: false
                onStatusChanged: {
                    if (status === Image.Error) {
                        quickView.imageFailed = true
                        source = ""
                    }
                }
                fillMode: Image.PreserveAspectFit
                sourceSize.width: 1600
                sourceSize.height: 1200
                Accessible.role: Accessible.Graphic
                Accessible.name: quickView.entryName
                Connections {
                    target: preview
                    function onImageSourceChanged() { quickView.imageFailed = false; image.source = preview.imageSource }
                }
            }
            ScrollView {
                anchors.fill: parent
                visible: !quickView.directory && !preview.busy && preview.kind === "text"
                clip: true
                TextArea {
                    id: quickText
                    objectName: "quickViewText"
                    text: preview.text
                    readOnly: true
                    selectByMouse: true
                    persistentSelection: true
                    FontMetrics { id: quickMetrics; font: quickText.font }
                    implicitHeight: Math.min(
                        Math.max(Theme.touchTargetSize, contentHeight + topPadding + bottomPadding),
                        Math.max(Theme.touchTargetSize, 40 * quickMetrics.height + topPadding + bottomPadding))
                    height: implicitHeight
                    font.pixelSize: Theme.fontNormal
                    wrapMode: TextEdit.Wrap
                    textFormat: TextEdit.PlainText
                    color: Theme.mOnSurface
                    selectionColor: Theme.primaryContainer
                    selectedTextColor: Theme.mOnPrimaryContainer
                    font.family: Theme.fontFamily
                    Accessible.name: qsTr("File text preview")
                    background: Rectangle {
                        color: Theme.surfaceContainer
                        radius: Theme.radiusSmall
                        border.width: parent.activeFocus ? Theme.focusStrokeWidth : 0
                        border.color: Theme.focusRingColor
                    }
                }
            }
            Label {
                objectName: "quickViewBody"
                anchors.fill: parent
                visible: quickView.directory || preview.busy || image.status === Image.Loading || quickView.imageFailed || (preview.kind !== "image" && preview.kind !== "text")
                text: quickView.bodyText
                color: Theme.mOnSurfaceVariant
                wrapMode: Text.Wrap
                verticalAlignment: Text.AlignTop
                font.family: Theme.fontFamily
                textFormat: Text.PlainText
            }
        }
        Label {
            Layout.fillWidth: true
            visible: !quickView.directory && preview.kind === "text" && preview.truncated
            text: qsTr("Only the first 64 KiB or 40 lines are shown.")
            color: Theme.mOnSurfaceVariant
            wrapMode: Text.Wrap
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
        implicitHeight: Theme.scaled(64)
        RowLayout {
            anchors.fill: parent
            anchors.margins: Theme.space2XL
            anchors.topMargin: Theme.spaceM
            Item { Layout.fillWidth: true }
            ToolbarButton {
                objectName: "quickViewRetry"
                text: qsTr("Retry")
                visible: !quickView.directory && !preview.busy && (preview.kind === "error" || quickView.imageFailed)
                onClicked: { quickView.imageFailed = false; preview.inspect(quickView.entryUri) }
            }
            ToolbarButton { objectName: "quickViewClose"; text: qsTr("Close"); onClicked: quickView.close() }
        }
    }
    enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
    exit: Transition { NumberAnimation { property: "opacity"; from: 1; to: 0; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
}
