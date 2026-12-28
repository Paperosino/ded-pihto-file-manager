pragma ComponentBehavior: Bound
import QtQuick
import Hics.Files 1.0

/// The accessible container of a file view (REQ-A11Y-003/011).
///
/// Details and grid expose the complete projection through virtual_rows.cpp.
Item {
    id: host
    property Item rowOwner: null
    readonly property var rowModel: rowOwner?.directoryModel ?? null
    readonly property string rowTitle: rowOwner?.accessibilityName ?? ""
    readonly property string rowSummary: rowOwner?.accessibilityDescription ?? ""
    readonly property int focusedRow: rowOwner?.activeFocus ? rowOwner.cursorRow : -1
    /// "table" for the Details view, "list" for the icon grid and the tree (spec 21 §3.2,
    /// REQ-A11Y-011: a grid of icons is never announced as a table).
    property string role: "list"
    /// The view this host publishes. The file view keeps addressing `loader.item` for the
    /// viewport API (`indexAt`, `contentY`, `positionViewAtIndex`) — blank-space clicks,
    /// refresh anchors, type-ahead — so the host answers with its child instead of
    /// becoming a different object those call sites would have to be rewritten against.
    property Item viewport: null
    property Item verticalScrollBar: null
    property Item horizontalScrollBar: null
    // Pointer admission excludes both scrollbar tracks before an exclusive grab.
    readonly property real backgroundWidth: width - (verticalScrollBar && verticalScrollBar.visible
                                                     ? verticalScrollBar.width : 0)
    readonly property real backgroundHeight: height - (horizontalScrollBar
                                                       && horizontalScrollBar.visible
                                                       ? horizontalScrollBar.height : 0)
    property real contentY: 0
    readonly property real contentX: viewport ? viewport.contentX : 0
    readonly property real contentHeight: viewport ? viewport.contentHeight : 0
    readonly property real originY: viewport ? viewport.originY : 0
    /// The delegate of the cursor row, exactly as the view's other call sites read it.
    readonly property Item currentItem: viewport ? viewport.currentItem : null
    /// The cursor row of the view. Assigning it moves the cursor of the viewport, the way
    /// the file view and the loader already do it; reading gives `-1` while no view is
    /// loaded.
    // Explicit synchronization survives imperative assignments from FileView;
    // a binding here would be removed by its first cursor write.
    property int currentIndex: -1
    function rowCommand(index, command) {
        const owner = rowOwner;
        const window = host.Window.window;
        if (!owner || !window || window.anyModalOpen || !visible || !enabled || rowModel.busy
                || owner.switching || index < 0 || index >= rowModel.count)
            return;
        owner.activated();
        owner.focusContent();
        owner.currentIndex = index;
        rowModel.moveSelectionCursor(index);
        viewport.positionViewAtIndex(index, ListView.Contain);
        if (command === "focus")
            return;
        rowModel.selectRow(index, 0);
        window.dispatchRowAction(owner, command);
    }
    function rowDetails(index, kind, directory, bytes, modified) {
        const item = itemAtIndex(index);
        if (item && item.accessibilityItemDescription)
            return item.accessibilityItemDescription;
        const parts = [kind || (directory ? qsTranslate("FileDelegate", "Folder") : qsTranslate(
                                                "FileDelegate", "File"))];
        if (!directory && bytes)
            parts.push(Format.dataSizeText(bytes));
        if (modified)
            parts.push(qsTranslate("FileDelegate", "modified %1").arg(Format.relativeTimeText(
                                                                          modified)));
        return parts.join(", ");
    }
    function indexAt(x, y) {
        return viewport ? viewport.indexAt(x, y) : -1;
    }
    function itemAtIndex(index) {
        return viewport ? viewport.itemAtIndex(index) : null;
    }
    function positionViewAtIndex(index, mode) {
        if (viewport)
            viewport.positionViewAtIndex(index, mode);
    }
    function forceLayout() {
        if (viewport)
            viewport.forceLayout();
    }
    onRowModelChanged: if (rowModel)
                           rowModel.bindAccessibleView(host)
    // Cursor movement is spoken once through the debounced window announcement
    // (cursorSpeech, 120 ms). Emitting a separate row Focus event for every
    // intermediate key press made Orca read each passed row as well. The
    // focused state stays queryable through the virtual row interface.
    onContentYChanged: if (viewport && viewport.contentY !== contentY)
                           viewport.contentY = contentY
    onCurrentIndexChanged: if (viewport && viewport.currentIndex !== currentIndex)
                               viewport.currentIndex = currentIndex
    onViewportChanged: {
        currentIndex = viewport ? viewport.currentIndex : -1;
        contentY = viewport ? viewport.contentY : 0;
    }
    implicitWidth: childrenRect.width
    implicitHeight: childrenRect.height
    Accessible.role: host.role === "table" ? Accessible.Table : Accessible.List
    Connections {
        function onContentYChanged() {
            if (host.contentY !== host.viewport.contentY)
                host.contentY = host.viewport.contentY;
        }
        function onCurrentIndexChanged() {
            if (host.currentIndex !== host.viewport.currentIndex)
                host.currentIndex = host.viewport.currentIndex;
        }
        target: host.viewport
    }
}
