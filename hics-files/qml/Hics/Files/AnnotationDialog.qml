pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

Dialog {
    id: editor
    required property var metadata
    required property var values
    required property Item trigger
    readonly property string accessibleName: qsTr("Edit metadata")
    property int group: 0
    property int choice: 0
    property bool submitted: false
    readonly property bool pending: metadata.annotationStatus === 1
    readonly property var categories: [qsTr("Tags"), qsTr("Fields"), qsTr("Rating"), qsTr(
            "Comments")]
    readonly property var actions: [[["tag-add", qsTr("Add")], ["tag-remove", qsTr("Remove")], ["tag-move",
                                                                                                qsTr("Rename")],
                                     ["tag-color", qsTr("Color")]], [["field-create", qsTr(
                                                                          "Create")],
                                                                     ["field-update", qsTr(
                                                                          "Update")],
                                                                     ["field-rename", qsTr(
                                                                          "Rename")],
                                                                     ["field-remove", qsTr(
                                                                          "Remove")]], [["rating",
                                                                                         qsTr("HICS (0–5)")],
                                                                                        ["xdg-rating",
                                                                                         qsTr("XDG (0–10)")]],
        [["comment", qsTr("HICS")], ["comment-append", qsTr("Append to HICS")], ["xdg-comment", qsTr(
                                                                                     "XDG")], ["xdg-comment-append",
                                                                                               qsTr("Append to XDG")]]]
    readonly property string action: actions[group][choice]?.[0] || ""
    readonly property bool pair: action === "tag-move" || (group === 1 && action !== "field-remove")
    readonly property bool rename: action === "field-rename" || action === "tag-move"
    readonly property string current: {
        if (group === 0)
            return (values.tags || []).join(", ");
        if (group === 1)
            return Object.entries(values.fields || {}).map(([key, text]) => key + " = " + text).join(
                        "\n");
        return String(values[action.replace("-append", "")] ?? "");
    }
    readonly property string issue: {
        if (!submitted && metadata.annotationStatus !== 4 && metadata.annotationStatus !== 6)
            return "";
        if (action === "tag-color" && metadata.annotationStatus >= 3)
            return qsTr(
                        "Check tags.toml and its permissions, then reopen properties to verify the color.");
        switch (metadata.annotationStatus) {
        case 3:
            return qsTr("Check the value, limits and existing names.");
        case 4:
            return qsTr("The file changed. Reopen its properties.");
        case 5:
            return qsTr("Cannot save metadata. Check storage and the operation journal.");
        case 6:
            return qsTr("Check the file and journal before retrying.");
        case 7:
            return qsTr("Permission denied.");
        case 8:
            return qsTranslate("CopyReportDialog",
                               "The NFS server restricts changes to file metadata.");
        default:
            return "";
        }
    }

    function reveal(item) {
        if (!opened || !item.visible)
            return;
        const viewport = scroll.contentItem;
        const y = item.mapToItem(viewport.contentItem, 0, 0).y;
        const bottom = y + item.height + Theme.spaceS;
        if (bottom > viewport.contentY + viewport.height)
            viewport.contentY = Math.max(0, Math.min(viewport.contentHeight, bottom)
                                         - viewport.height);
        else if (y < viewport.contentY)
            viewport.contentY = Math.max(0, y - Theme.spaceS);
    }
    function choose(category, index) {
        firstPaste.invalidateScope();
        secondPaste.invalidateScope();
        submitted = false;
        choice = 0;
        group = category;
        choice = index;
        tagPicker.select(0);
        first.clear();
        second.clear();
        if (group === 2 || (group === 3 && !action.endsWith("-append")))
            first.text = current;
    }
    function submit() {
        if (!save.enabled)
            return;
        submitted = true;
        metadata.editAnnotation(action, tagPicker.visible ? JSON.stringify(
                                                                [tagPicker.names[tagPicker.selected],
                                                                 tagPicker.tone]) : pair
                                                            ? JSON.stringify([first.text,
                                                                              second.text]) :
                                                              first.text);
    }
    onAboutToShow: choose(0, 0)
    onOpened: first.forceActiveFocus()
    onClosed: {
        firstPaste.invalidateScope();
        secondPaste.invalidateScope();
        first.clear();
        second.clear();
        if (trigger.visible)
            trigger.forceActiveFocus();
    }

    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.scaled(620), parent.width - Theme.space2XL)
    height: Math.min(Theme.scaled(510), parent.height - Theme.space2XL)
    padding: Theme.spaceL
    modal: true
    closePolicy: Popup.CloseOnEscape
    font.family: Theme.fontFamily
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusDialog
        border.color: Theme.outline
        border.width: 1
    }
    header: Label {
        text: editor.accessibleName
        font.family: Theme.fontFamily
        font.pixelSize: Theme.fontHeadline
        color: Theme.mOnSurface
        padding: Theme.spaceL
        bottomPadding: Theme.spaceS
        wrapMode: Text.Wrap
    }
    contentItem: ScrollView {
        id: scroll
        onContentHeightChanged: if (editor.issue.length)
                                    Qt.callLater(editor.reveal, feedback)
        objectName: "annotationScroll"
        clip: true
        contentWidth: availableWidth
        ColumnLayout {
            width: scroll.availableWidth
            spacing: Theme.spaceS
            Label {
                font.pixelSize: Theme.fontNormal
                Layout.fillWidth: true
                color: Theme.mOnSurfaceVariant
                textFormat: Text.PlainText
                elide: Text.ElideMiddle
                FullTextHint {}
                text: editor.metadata.displayName
            }
            Flow {
                Layout.fillWidth: true
                spacing: Theme.spaceS
                Repeater {
                    model: editor.categories
                    delegate: ToolbarButton {
                        required property int index
                        required property string modelData
                        onClicked: if (!checked)
                                       editor.choose(index, 0)
                        objectName: "annotationGroup" + index
                        text: modelData
                        checked: editor.group === index
                        enabled: !editor.pending
                        width: Math.min(implicitWidth, scroll.availableWidth)
                    }
                }
            }
            Rectangle {
                Layout.fillWidth: true
                implicitHeight: 1
                color: Theme.outlineVariant
            }
            Label {
                Layout.fillWidth: true
                text: qsTr("Action")
                font.pixelSize: Theme.fontSmaller
                font.bold: true
                color: Theme.mOnSurfaceVariant
                wrapMode: Text.Wrap
            }
            Flow {
                Layout.fillWidth: true
                spacing: Theme.spaceS
                Repeater {
                    model: editor.actions[editor.group]
                    delegate: ToolbarButton {
                        required property int index
                        required property var modelData
                        onClicked: if (!checked)
                                       editor.choose(editor.group, index)
                        objectName: "annotationAction" + index
                        text: modelData[1]
                        checked: editor.choice === index
                        enabled: !editor.pending
                        width: Math.min(implicitWidth, scroll.availableWidth)
                    }
                }
            }
            Label {
                font.pixelSize: Theme.fontNormal
                Layout.fillWidth: true
                visible: !tagPicker.visible && text.length > 0
                text: editor.current
                textFormat: Text.PlainText
                wrapMode: Text.WrapAnywhere
                maximumLineCount: 3
                elide: Text.ElideRight
                color: Theme.mOnSurfaceVariant
            }
            ColumnLayout {
                id: tagPicker
                Layout.fillWidth: true
                spacing: Theme.spaceS
                visible: editor.action === "tag-color"
                enabled: !editor.pending
                readonly property var names: editor.values.tags || []
                property int selected: 0
                property string tone: ""
                readonly property string original: (editor.values.tagColors || [])[selected] || ""
                function select(index) {
                    selected = index;
                    tone = original;
                }
                Label {
                    Layout.fillWidth: true
                    color: Theme.mOnSurfaceVariant
                    font.pixelSize: Theme.fontNormal
                    wrapMode: Text.Wrap
                    text: tagPicker.names.length ? qsTr(
                                                       "Choose a tag. Its color applies to all files with that tag in this profile.") :
                                                   qsTr("Add a tag first.")
                }
                Flow {
                    Layout.fillWidth: true
                    spacing: Theme.spaceS
                    Repeater {
                        model: tagPicker.visible ? tagPicker.names : []
                        delegate: ToolbarButton {
                            required property int index
                            required property string modelData
                            objectName: "annotationTag" + index
                            text: modelData
                            width: Math.min(implicitWidth, scroll.availableWidth)
                            wrapText: true
                            checked: tagPicker.selected === index
                            onClicked: tagPicker.select(index)
                            onActiveFocusChanged: if (activeFocus)
                                                      Qt.callLater(editor.reveal, this)
                        }
                    }
                }
                Flow {
                    Layout.fillWidth: true
                    spacing: Theme.spaceS
                    Repeater {
                        model: tagPicker.visible && tagPicker.names.length ? [["red", qsTr("Red")], ["orange",
                                                                                                     qsTr("Orange")],
                                                                              ["yellow", qsTr(
                                                                                   "Yellow")],
                                                                              ["green", qsTr(
                                                                                   "Green")],
                                                                              ["blue", qsTr("Blue")],
                                                                              ["purple", qsTr(
                                                                                   "Purple")],
                                                                              ["gray", qsTr("Gray")],
                                                                              ["pink", qsTr("Pink")],
                                                                              ["", qsTr(
                                                                                   "No color")]] :
                                                                             []
                        delegate: ToolbarButton {
                            id: swatch
                            objectName: "annotationColor-" + (modelData[0] || "none")
                            leftPadding: horizontalPadding + (modelData[0] ? dot.width
                                                                             + Theme.spaceS : 0)
                            wrapText: true
                            Rectangle {
                                id: dot
                                anchors.left: parent.left
                                anchors.leftMargin: swatch.horizontalPadding
                                anchors.verticalCenter: parent.verticalCenter
                                width: Theme.fontNormal
                                height: width
                                radius: width / 2
                                visible: swatch.modelData[0].length > 0
                                color: swatch.modelData[0] || Theme.surfaceContainer
                                border.color: Theme.outline
                            }

                            required property var modelData
                            text: (checked ? "✓ " : "") + modelData[1]
                            checked: tagPicker.tone === modelData[0]
                            width: Math.min(implicitWidth, scroll.availableWidth)
                            onClicked: tagPicker.tone = modelData[0]
                            onActiveFocusChanged: if (activeFocus)
                                                      Qt.callLater(editor.reveal, this)
                        }
                    }
                }
            }
            Input {
                id: first
                visible: !tagPicker.visible
                onAccepted: {
                    if (inputMethodComposing || firstPaste.confirmationBlocked)
                        return;
                    if (second.visible) {
                        second.forceActiveFocus(Qt.TabFocusReason);
                        second.selectAll();
                    } else if (save.enabled) {
                        save.forceActiveFocus(Qt.TabFocusReason);
                    }
                }
                objectName: "annotationFirst"
                ContextMenu.menu: TextPasteMenu {
                    editor: first
                    policy: firstPaste
                }
                placeholderText: [qsTr("Tag"), qsTr("Field key"), qsTr("Rating"), qsTr(
                        "Comment")][editor.group]
            }
            TextPasteStatus {
                policy: firstPaste
            }
            Input {
                id: second
                onAccepted: if (save.enabled) save.forceActiveFocus(Qt.TabFocusReason)
                objectName: "annotationSecond"
                ContextMenu.menu: TextPasteMenu {
                    editor: second
                    policy: secondPaste
                }
                visible: editor.pair
                placeholderText: editor.rename ? qsTr("New name") : qsTr("Value")
            }
            TextPasteStatus {
                policy: secondPaste
            }
            Label {
                font.pixelSize: Theme.fontNormal
                Layout.fillWidth: true
                visible: editor.group === 1 && !editor.issue.length
                color: Theme.mOnSurfaceVariant
                text: qsTr("Keys use a–z, digits, dot, hyphen or underscore. Up to 64 characters.")
                wrapMode: Text.Wrap
            }
            CopyableMessage {
                id: feedback
                onTextChanged: if (feedback.text.length)
                                   Qt.callLater(editor.reveal, feedback)
                onHeightChanged: if (feedback.text.length)
                                     Qt.callLater(editor.reveal, feedback)
                font.pixelSize: Theme.fontNormal
                Layout.fillWidth: true
                visible: text.length > 0
                objectName: "annotationIssue"
                text: editor.issue
                wrapMode: Text.Wrap
                color: Theme.mOnErrorContainer
                padding: Theme.spaceS
                background: Rectangle {
                    color: Theme.mErrorContainer
                    radius: Theme.radiusSmall
                }
            }
        }
    }
    footer: RowLayout {
        Item {
            Layout.fillWidth: true
        }
        DialogActionButton {
            onClicked: editor.close()
            Layout.bottomMargin: Theme.spaceM
            objectName: "annotationCancel"
            text: qsTr("Cancel")
            enabled: !editor.pending
        }
        DialogActionButton {
            id: save
            onClicked: editor.submit()
            objectName: "annotationSave"
            Layout.rightMargin: Theme.spaceL
            Layout.bottomMargin: Theme.spaceM
            text: editor.pending ? qsTr("Saving…") : qsTr("Apply")
            symbol: "check"
            destructive: !tagPicker.visible
            enabled: !editor.pending && editor.metadata.annotationStatus !== 6
                     && !first.inputMethodComposing && !second.inputMethodComposing
                     && !firstPaste.confirmationBlocked && !secondPaste.confirmationBlocked
                     && editor.metadata.annotationStatus !== 4 && (tagPicker.visible
                                                                   ? tagPicker.names.length > 0
                                                                     && tagPicker.tone
                                                                     !== tagPicker.original :
                                                                     first.text.length > 0 && (
                                                                         !editor.pair
                                                                         || second.text.length > 0))
        }
    }
    Connections {
        function onAnnotationStatusChanged() {
            if (editor.metadata.annotationStatus === 2 && editor.visible)
                editor.close();
        }
        function onRequestedUriChanged() {
            editor.close();
        }
        target: editor.metadata
    }
    FilenamePastePolicy {
        id: firstPaste
        target: first
        plainText: true
        blocked: editor.pending
    }
    FilenamePastePolicy {
        id: secondPaste
        target: second
        plainText: true
        blocked: editor.pending
    }

    component Input: TextField {
        id: field
        onActiveFocusChanged: if (activeFocus)
                                  Qt.callLater(editor.reveal, field)
        Layout.fillWidth: true
        Layout.preferredHeight: Theme.scaled(Theme.touchTargetSize)
        font.pixelSize: Theme.fontLarger
        padding: Theme.small
        font.family: Theme.fontFamily
        color: Theme.mOnSurface
        selectedTextColor: Theme.onSurface
        selectionColor: Theme.primaryContainer
        selectByMouse: true
        placeholderTextColor: Theme.mOnSurfaceVariant
        Accessible.name: placeholderText
        enabled: !editor.pending
        background: Rectangle {
            color: Theme.surfaceContainer
            radius: Theme.radiusSmall
            border.width: field.activeFocus ? Theme.focusStrokeWidth : 1
            border.color: field.activeFocus ? Theme.focusRingColor : Theme.outline
        }
    }
}
