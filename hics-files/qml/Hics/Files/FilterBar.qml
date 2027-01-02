pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Controls.Basic as Basic
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

/// Directory filter bar (docs/spec/09-search-and-index.md §4).
///
/// The filter narrows the list that is already loaded; it never touches the disk
/// (REQ-SEARCH-008) and it never reorders what is shown (REQ-SEARCH-009). Input is
/// debounced so a fast typist does not trigger a pass per keystroke (§4.3).
Item {
    id: bar
    required property var directoryModel
    property bool visibleBar: false
    property string searchHint: ""
    signal searchRequested()
    /// The list focus returns to when the bar closes.
    property Item returnFocusItem
    readonly property TextInput navigationItem: needle
    /// Case sensitivity, off by default (the spec's default).
    property bool caseSensitive: false
    /// Debounce before the filter is applied, from §4.3.
    readonly property int debounceMs: 50
    // A draft belongs to the model being edited, even while directoryModel changes.
    property var editedOwner: null
    property bool stateReady: false
    property bool loadingState: false
    property bool draftPending: false
    /// Byte range of the failing text, already converted by the model into the units of
    /// the needle string (REQ-SEARCH-002). -1 means "no particular text".
    readonly property int errorStart: directoryModel.filterErrorStart
    readonly property int errorLength: directoryModel.filterErrorLength
    /// A query that did not parse (as opposed to an unavailable mode): the needle text
    /// itself is wrong, so the offending characters are marked inside the field.
    readonly property bool errorHasRange: errorStart >= 0 && errorLength > 0
    function open() {
        visibleBar = true;
        needle.forceActiveFocus();
    }
    function loadState() {
        if (!editedOwner || loadingState || draftPending)
            return;
        const state = JSON.parse(editedOwner.filterStateJson());
        loadingState = true;
        // Avoid resetting the caret/selection when our own apply emits the signal.
        if (needle.text !== state.text)
            needle.text = state.text;
        if (modeBox.currentIndex !== state.mode)
            modeBox.currentIndex = state.mode;
        caseSensitive = state.caseSensitive;
        if (state.text.length > 0)
            visibleBar = true;
        loadingState = false;
    }
    function handoff() {
        debounce.stop();
        if (editedOwner && draftPending)
            applyNow();
        draftPending = false;
        editedOwner = directoryModel;
        loadState();
    }
    function clear() {
        debounce.stop();
        draftPending = false;
        if (editedOwner)
            editedOwner.clearFilter();
        loadState();
    }
    function close() {
        // Escape clears only this owner's filter, without touching its selection.
        const focusItem = returnFocusItem;
        visibleBar = false;
        filterPaste.invalidateScope();
        clear();
        needle.deselect();
        if (focusItem)
            focusItem.forceActiveFocus();
    }
    function applyNow() {
        debounce.stop();
        if (!editedOwner || loadingState)
            return;
        draftPending = false;
        editedOwner.setFilter(needle.text, modeBox.currentIndex, caseSensitive);
    }
    /// Rectangle covering the marked range, in the needle field's coordinates.
    function rangeRect(start, length) {
        // A range that runs to the end of the text is drawn up to the last drawn
        // character: an unclosed quote is highlighted from its opening quote onwards,
        // and the edit cursor itself sits past that.
        var x0 = Math.max(0, needle.positionToRectangle(start).x);
        var x1 = start + length >= needle.text.length ? needle.positionToRectangle(Math.max(0,
                                                                                            needle.text.length
                                                                                            - 1)).x + needle.cursorRectangle.width :
                                                        needle.positionToRectangle(start
                                                                                   + length).x;
        return {
            "x": x0,
            "width": Math.max(2, x1 - x0),
            "height": needle.contentHeight
        };
    }
    onDirectoryModelChanged: if (stateReady)
                                 handoff()
    Component.onCompleted: {
        stateReady = true;
        handoff();
    }
    onVisibleChanged: if (!visible && filterPaste)
                          filterPaste.invalidateScope()
    objectName: "filterBar"
    visible: visibleBar
    implicitHeight: visible ? row.implicitHeight + Theme.spaceM * 2 : 0
    FilenamePastePolicy {
        id: filterPaste
        target: needle
        plainText: true
    }
    Connections {
        function onFilterStateChanged() {
            bar.loadState();
        }
        function onLocationChanged() {
            // A timer started in the previous directory cannot own this draft.
            debounce.stop();
            bar.draftPending = false;
            bar.loadState();
        }
        function onFilterFlushRequested() {
            if (bar.draftPending)
                bar.applyNow();
        }
        target: bar.editedOwner
    }
    RowLayout {
        id: row
        anchors.fill: parent
        anchors.leftMargin: Theme.space2XL
        anchors.rightMargin: Theme.space2XL
        anchors.topMargin: Theme.spaceM
        anchors.bottomMargin: Theme.spaceM
        spacing: Theme.spaceS
        ToolbarButton {
            objectName: "filterFindBelow"
            visible: bar.searchHint.length > 0 && bar.width >= Theme.scaled(640)
            text: bar.searchHint
            compact: bar.width < Theme.scaled(1200)
            symbol: "search"
            enabled: !needle.inputMethodComposing && !filterPaste.confirmationBlocked
            onClicked: bar.searchRequested()
        }
        MaterialIcon {
            visible: !bar.searchHint.length || bar.width < Theme.scaled(640)
            symbol: "filter_list"
            color: Theme.primary
            font.pixelSize: Theme.fontLarge
        }
        Label {
            objectName: "filterScope"
            visible: bar.width >= Theme.scaled(780)
            text: qsTranslate("HicsFileManager", "Filter this folder")
            color: Theme.onSurfaceVariant
            font.family: Theme.fontFamily
        }
        Rectangle {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            Layout.minimumHeight: Theme.inputMinimum
            // REQ-A11Y-035/037: the field keeps a 44 px touch target and a >= 2 px focus ring.
            implicitHeight: Math.max(Theme.fieldHeight, needle.implicitHeight + Theme.spaceS)
            radius: Theme.radiusSmall
            color: Theme.surfaceContainer
            border.width: needle.activeFocus ? Theme.focusStrokeWidth : 0
            border.color: Theme.focusRingColor
            // The range the query parser rejected, marked like a spell-check squiggle:
            // a translucent error wash under the text plus an error underline, so the
            // caret and the text stay readable. Shown instead of the caret while the
            // error stands, and clicking it puts the caret at the start of the problem.
            Rectangle {
                id: errorWash
                objectName: "filterErrorRange"
                visible: bar.errorHasRange
                x: bar.errorHasRange ? needle.x + bar.rangeRect(bar.errorStart, bar.errorLength).x
                                       - 1 : 0
                y: needle.y + (needle.height - bar.rangeRect(bar.errorStart,
                                                             bar.errorLength).height) / 2
                width: bar.errorHasRange ? bar.rangeRect(bar.errorStart, bar.errorLength).width + 2 :
                                           0
                height: bar.errorHasRange ? needle.contentHeight : 0
                radius: Theme.radiusSmall
                color: Theme.errorContainer

                Rectangle {
                    objectName: "filterErrorUnderline"
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.bottom: parent.bottom
                    height: Math.max(1, Math.round(Theme.spaceXS / 2))
                    color: Theme.error
                }
            }
            TextInput {
                id: needle
                /// Select the offending range so a click or F3-like navigation lands on
                /// the text the message is about, then keep typing over it.
                function focusError() {
                    if (!bar.errorHasRange)
                        return;
                    forceActiveFocus();
                    const start = Math.min(bar.errorStart, text.length);
                    select(start, Math.min(start + bar.errorLength, text.length));
                }
                onTextChanged: {
                    if (!bar.stateReady || bar.loadingState)
                        return;
                    bar.draftPending = true;
                    debounce.restart();
                }
                Keys.onEscapePressed: if (!inputMethodComposing)
                                          bar.close()
                objectName: "filterNeedle"
                activeFocusOnTab: true
                KeyNavigation.tab: resetFilter.visible ? resetFilter : caseButton
                Accessible.name: filterPlaceholder.text
                ContextMenu.menu: TextPasteMenu {
                    editor: needle
                    policy: filterPaste
                }
                anchors.fill: parent
                anchors.leftMargin: Theme.spaceS
                anchors.rightMargin: Theme.spaceS
                color: Theme.mOnSurface
                selectionColor: Theme.primaryContainer
                selectedTextColor: Theme.mOnPrimaryContainer
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontLarger
                verticalAlignment: TextInput.AlignVCenter
                clip: true
            }
            Label {
                id: filterPlaceholder
                anchors.fill: parent
                anchors.leftMargin: Theme.spaceS
                verticalAlignment: Text.AlignVCenter
                visible: needle.text.length === 0
                //: Placeholder shown while the filter is empty.
                text: qsTr("Filter by name…")
                color: Theme.mOnSurfaceVariant
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontLarger
            }
            // The marked range is also a mouse and touch target: clicking it puts the caret
            // there and selects the text the message is about. The hit area is expanded and
            // clamped inside the field to at least 44×44 (REQ-A11Y-035), while the
            // visible error wash keeps its exact text range geometry.
            MouseArea {
                onClicked: needle.focusError()
                objectName: "filterErrorRangeClick"
                width: Math.max(Theme.touchTargetSize, errorWash.width)
                height: Math.max(Theme.touchTargetSize, errorWash.height)
                x: Math.max(0, Math.min(Math.max(0, parent.width - width), errorWash.x - (width
                                                                                          - errorWash.width)
                                        / 2))
                y: Math.max(0, Math.min(Math.max(0, parent.height - height), errorWash.y - (height
                                                                                            - errorWash.height)
                                        / 2))
                enabled: bar.errorHasRange
                visible: enabled
                cursorShape: Qt.IBeamCursor
            }
        }
        ToolbarButton {
            id: resetFilter
            onClicked: {
                filterPaste.invalidateScope();
                bar.clear();
                needle.forceActiveFocus();
            }
            objectName: "resetFilter"
            visible: needle.text.length > 0
            enabled: !needle.inputMethodComposing
            text: qsTr("Clear filter")
            symbol: "close"
            compact: true
        }
        ToolbarButton {
            id: caseButton
            KeyNavigation.tab: modeBox
            KeyNavigation.backtab: resetFilter.visible ? resetFilter : needle
            onClicked: {
                bar.caseSensitive = checked;
                bar.applyNow();
            }
            objectName: "filterCase"
            //: Aa toggles case sensitivity, off by default.
            text: qsTr("Aa")
            checkable: true
            checked: bar.caseSensitive
        }
        Basic.ComboBox {
            id: modeBox
            KeyNavigation.tab: bar.errorHasRange ? errorAction : null
            KeyNavigation.backtab: caseButton
            onActivated: bar.applyNow()
            objectName: "filterMode"
            font.family: Theme.fontFamily
            font.pointSize: Theme.menuTextPointSize
            font.variableAxes: ({
                                    "opsz": Theme.menuTextPointSize
                                })
            padding: Theme.spaceM
            spacing: Theme.spaceS
            hoverEnabled: true
            palette.button: Theme.surfaceContainerHigh
            palette.buttonText: Theme.mOnSurface
            palette.base: Theme.surfaceContainerHigh
            palette.text: Theme.mOnSurface
            palette.window: Theme.surfaceContainerHigh
            palette.windowText: Theme.mOnSurface
            palette.highlight: Theme.primaryContainer
            palette.highlightedText: Theme.mOnPrimaryContainer
            palette.light: Theme.primaryContainer
            palette.midlight: Theme.primaryContainer
            palette.mid: Theme.outline
            palette.dark: Theme.mOnSurface
            indicator: MaterialIcon {
                symbol: "expand_more"
                width: Theme.iconSizes[1]
                height: width
                font.pixelSize: width
                x: modeBox.mirrored ? modeBox.padding : modeBox.width - width - modeBox.padding
                y: (modeBox.height - height) / 2
                opacity: modeBox.enabled ? 1 : 0.72
            }
            background: Rectangle {
                implicitWidth: Theme.space4XL * 3
                implicitHeight: Theme.rowHeights[3]
                color: Theme.surfaceContainerHigh
                radius: modeBox.down ? Theme.radiusSmall : Theme.radiusMedium
                border.width: modeBox.activeFocus ? Theme.focusStrokeWidth : 0
                border.color: Theme.focusRingColor
                Rectangle {
                    anchors.fill: parent
                    radius: parent.radius
                    color: Theme.mOnSurface
                    opacity: !modeBox.enabled ? 0 : modeBox.down ? 0.1 : modeBox.hovered ? 0.08 : 0
                }
            }
            popup.padding: Theme.spaceS
            popup.height: Math.min(modeBox.popup.contentItem.implicitHeight
                                   + modeBox.popup.topPadding + modeBox.popup.bottomPadding,
                                   modeBox.Window.height - modeBox.popup.topMargin
                                   - modeBox.popup.bottomMargin)
            popup.background: Rectangle {
                color: Theme.surfaceContainerHigh
                radius: Theme.radiusMedium
                border.width: 1
                border.color: Theme.outline
            }
            // Plain, Glob, Regex, Fuzzy — the mode is explicit, never guessed
            // (REQ-SEARCH-001).
            model: [qsTr("Plain"), qsTr("Glob"), qsTr("Regex"), qsTr("Fuzzy")]
            currentIndex: 0
        }
        Label {
            objectName: "filterResultCount"
            visible: !bar.directoryModel.filterError.length && needle.text.length > 0
            Layout.maximumWidth: bar.width / 4
            elide: Text.ElideRight
            //: Number of visible entries followed by the total in the folder.
            text: qsTr("%1 of %2").arg(Format.number(bar.directoryModel.count)).arg(Format.number(
                                                                                        bar.directoryModel.filterCandidateCount))
            color: Theme.mOnSurfaceVariant
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontSmall
        }
        Label {
            id: errorAction
            activeFocusOnTab: bar.errorHasRange
            Accessible.role: bar.errorHasRange ? Accessible.Button : Accessible.StaticText
            Accessible.name: text
            Accessible.onPressAction: needle.focusError()
            Keys.onReturnPressed: needle.focusError()
            Keys.onEnterPressed: needle.focusError()
            Keys.onSpacePressed: needle.focusError()
            background: Rectangle {
                color: "transparent"
                radius: Theme.radiusMedium
                border.width: errorAction.activeFocus ? Theme.focusStrokeWidth : 0
                border.color: Theme.focusRingColor
            }
            leftPadding: Theme.spaceS
            rightPadding: Theme.spaceS
            objectName: "filterError"
            Layout.maximumWidth: bar.width / 3
            // REQ-A11Y-035: the clickable sentence keeps a 44 px touch hit area even
            // when its text is a single short line; wrapping stays within maximumWidth.
            Layout.minimumWidth: Math.min(Theme.touchTargetSize, bar.width / 3)
            Layout.minimumHeight: Theme.touchTargetSize
            verticalAlignment: Text.AlignVCenter
            wrapMode: Text.Wrap
            visible: bar.directoryModel.filterError.length > 0
            text: bar.directoryModel.filterError
            color: Theme.error
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontSmall
            // The sentence names the rule; the range inside the field shows where.
            // Clicking the sentence reaches the same selection for keyboard/AT users.
            MouseArea {
                onClicked: needle.focusError()
                anchors.fill: parent
                enabled: bar.errorHasRange
                cursorShape: Qt.PointingHandCursor
            }
        }
        TextPasteStatus {
            objectName: "filterPasteStatus"
            policy: filterPaste
            Layout.maximumWidth: bar.width / 3
            Layout.fillWidth: false
            font.pixelSize: Theme.fontSmall
        }
    }
    Timer {
        id: debounce
        onTriggered: bar.applyNow()
        interval: bar.debounceMs
    }
}
