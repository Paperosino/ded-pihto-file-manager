pragma ComponentBehavior: Bound
import QtQuick

// Follow the active control, never the scroll offset itself. A wheel gesture
// can therefore move the form away from the focused control for inspection.
QtObject {
    id: tracker
    required property Flickable viewport
    readonly property Item field: {
        if (!viewport?.visible)
            return null;
        const focus = viewport.Window.window?.activeFocusItem;
        for (let node = focus; node; node = node.parent) {
            if (node === viewport.contentItem)
                return focus === node ? null : focus;
            if (node instanceof Flickable)
                break;
        }
        return null;
    }
    readonly property real extent: field ? viewport.height : 0
    readonly property real bodyHeight: field ? viewport.contentHeight : 0
    onFieldChanged: Qt.callLater(reveal)
    onExtentChanged: Qt.callLater(reveal)
    onBodyHeightChanged: Qt.callLater(reveal)

    function reveal(): void {
        if (!field?.visible || !field.activeFocus || !extent || viewport.dragging)
            return;
        const top = field.mapToItem(viewport.contentItem, 0, 0).y;
        const bottom = top + field.height;
        const start = viewport.contentY;
        if (top >= start && bottom <= start + extent)
            return;
        const wanted = top < start || field.height >= extent ? top : bottom - extent;
        const origin = viewport.originY;
        viewport.cancelFlick();
        viewport.contentY = Math.max(origin, Math.min(wanted, origin + bodyHeight - extent));
    }
}
