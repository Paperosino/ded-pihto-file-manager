pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

/// Directory filter bar (docs/spec/09-search-and-index.md §4).
///
/// The filter narrows the list that is already loaded; it never touches the disk
/// (REQ-SEARCH-008) and it never reorders what is shown (REQ-SEARCH-009). Input is
/// debounced so a fast typist does not trigger a pass per keystroke (§4.3).
Item {
    id: bar
    objectName: "filterBar"
    required property var directoryModel
    property bool visibleBar: false
    /// The list focus returns to when the bar closes.
    property Item returnFocusItem
    /// Case sensitivity, off by default (the spec's default).
    property bool caseSensitive: false
    /// Debounce before the filter is applied, from §4.3.
    readonly property int debounceMs: 50
    visible: visibleBar
    implicitHeight: visible ? row.implicitHeight + Theme.spaceM * 2 : 0
    function open() {
        visibleBar = true
        needle.forceActiveFocus()
    }
    function close() {
        // Escape clears the filter without touching the selection (REQ-SEARCH-019).
        visibleBar = false
        needle.text = ""
        directoryModel.clearFilter()
        if (returnFocusItem) returnFocusItem.forceActiveFocus()
    }
    function applyNow() {
        directoryModel.setFilter(needle.text, modeBox.currentIndex, caseBox.checked)
    }
    RowLayout {
        id: row
        anchors.fill: parent
        anchors.leftMargin: Theme.space2XL
        anchors.rightMargin: Theme.space2XL
        anchors.topMargin: Theme.spaceM
        anchors.bottomMargin: Theme.spaceM
        spacing: Theme.spaceS
        MaterialIcon { symbol: "search"; color: Theme.primary; font.pixelSize: 18 }
        Rectangle {
            Layout.fillWidth: true
            implicitHeight: needle.implicitHeight + 8
            radius: Theme.radiusSmall
            color: Theme.surfaceContainer
            TextInput {
                id: needle
                objectName: "filterNeedle"
                anchors.fill: parent
                anchors.leftMargin: Theme.spaceS
                anchors.rightMargin: Theme.spaceS
            color: Theme.mOnSurface
            selectionColor: Theme.primaryContainer
            selectedTextColor: Theme.mOnPrimaryContainer
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontLarger
                verticalAlignment: TextInput.AlignVCenter
                onTextChanged: debounce.restart()
                Keys.onEscapePressed: {
                    if (text.length > 0) {
                        text = ""
                        directoryModel.clearFilter()
                    } else {
                        bar.close()
                    }
                }
            }
            //: Placeholder shown while the filter needle is empty.
            Label {
                anchors.fill: parent
                anchors.leftMargin: Theme.spaceS
                verticalAlignment: Text.AlignVCenter
                visible: needle.text.length === 0
                text: qsTr("Filter by name…")
                color: Theme.mOnSurfaceVariant
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontLarger
            }
        }
        //: Aa toggles case sensitivity; off means case-insensitive (the default).
        ToolbarButton {
            objectName: "filterCase"
            text: qsTr("Aa")
            compact: true
            onClicked: { bar.caseSensitive = !bar.caseSensitive; bar.applyNow() }
        }
        ComboBox {
            id: modeBox
            objectName: "filterMode"
            // Plain, Glob, Regex, Fuzzy — the mode is explicit, never guessed
            // (REQ-SEARCH-001).
            model: [qsTr("Plain"), qsTr("Glob"), qsTr("Regex"), qsTr("Fuzzy")]
            currentIndex: 0
            onActivated: bar.applyNow()
        }
        Label {
            objectName: "filterError"
            visible: bar.directoryModel.filterError.length > 0
            text: bar.directoryModel.filterError
            color: Theme.error
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontSmall
        }
    }
    Timer {
        id: debounce
        interval: bar.debounceMs
        onTriggered: bar.applyNow()
    }
}