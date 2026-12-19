pragma ComponentBehavior: Bound
import QtQuick
import Hics.Files 1.0

/// The accessible container of a file view (REQ-A11Y-003/011).
///
/// Qt publishes the accessibility tree from `QAccessibleInterface`s, and `Accessible`
/// attached properties reach the tree only when they are set on a `Control`, on an item
/// that owns a block of them, or on an item with a visible accessibility child. A bare
/// `Item` that stores only its own name/role in attached properties stays invisible to a
/// screen reader, and a role can never be set on the `ListView` itself because the view
/// would then stop publishing its rows as children.
///
/// This element is that container: it carries the role, the name and the description of
/// the folder view, and the view is its child. The role therefore belongs to the
/// container while every row delegate stays an accessible child of it. `role` is a plain
/// string so the view can pick the role from its mode; an unknown value falls back to
/// `List`.
Item {
    id: host
    implicitWidth: childrenRect.width
    implicitHeight: childrenRect.height
    /// "table" for the Details view, "list" for the icon grid and the tree (spec 21 §3.2,
    /// REQ-A11Y-011: a grid of icons is never announced as a table).
    property string role: "list"
    Accessible.role: host.role === "table" ? Accessible.Table : Accessible.List
    /// The view this host publishes. The file view keeps addressing `loader.item` for the
    /// viewport API (`indexAt`, `contentY`, `positionViewAtIndex`) — blank-space clicks,
    /// refresh anchors, type-ahead — so the host answers with its child instead of
    /// becoming a different object those call sites would have to be rewritten against.
    property Item viewport: null
    property Item verticalScrollBar: null
    property Item horizontalScrollBar: null
    // Pointer admission excludes both scrollbar tracks before an exclusive grab.
    readonly property real backgroundWidth: width - (verticalScrollBar && verticalScrollBar.visible ? verticalScrollBar.width : 0)
    readonly property real backgroundHeight: height - (horizontalScrollBar && horizontalScrollBar.visible ? horizontalScrollBar.height : 0)
    function indexAt(x, y) { return viewport ? viewport.indexAt(x, y) : -1 }
    function itemAtIndex(index) { return viewport ? viewport.itemAtIndex(index) : null }
    function positionViewAtIndex(index, mode) { if (viewport) viewport.positionViewAtIndex(index, mode) }
    function forceLayout() { if (viewport) viewport.forceLayout() }
    property real contentY: 0
    onContentYChanged: if (viewport && viewport.contentY !== contentY) viewport.contentY = contentY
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
    onCurrentIndexChanged: if (viewport && viewport.currentIndex !== currentIndex) viewport.currentIndex = currentIndex
    onViewportChanged: {
        currentIndex = viewport ? viewport.currentIndex : -1
        contentY = viewport ? viewport.contentY : 0
    }
    Connections {
        target: host.viewport
        function onContentYChanged() {
            if (host.contentY !== host.viewport.contentY)
                host.contentY = host.viewport.contentY
        }
        function onCurrentIndexChanged() {
            if (host.currentIndex !== host.viewport.currentIndex)
                host.currentIndex = host.viewport.currentIndex
        }
    }
}
