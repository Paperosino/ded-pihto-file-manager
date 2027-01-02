pragma ComponentBehavior: Bound
import QtQuick
import Hics.Files 1.0

// Keyboard navigation within one loaded page. A report's server-side pages
// remain separate, as do the shortcuts of editors inside a row.
ListView {
    id: view
    property bool markCurrent: false
    activeFocusOnTab: count > 0
    keyNavigationEnabled: true
    highlightMoveDuration: 0
    highlightResizeDuration: 0
    highlight: Rectangle {
        visible: view.markCurrent && view.activeFocus
        color: "transparent"
        border.width: Theme.focusStrokeWidth
        border.color: Theme.focusRingColor
        radius: Theme.radiusSmall
    }
    function resetPosition(): void {
        currentIndex = count ? 0 : -1;
        positionViewAtBeginning();
    }
    signal otherKey(var event)
    Keys.onPressed: event => {
        if (event.modifiers !== Qt.NoModifier || !count || !height) {
            view.otherKey(event);
            return;
        }
        const down = event.key === Qt.Key_PageDown;
        if (event.key === Qt.Key_Home || event.key === Qt.Key_End) {
            event.accepted = true;
            currentIndex = event.key === Qt.Key_Home ? 0 : count - 1;
            if (event.key === Qt.Key_Home)
                positionViewAtBeginning();
            else
                positionViewAtEnd();
        } else if (down || event.key === Qt.Key_PageUp) {
            event.accepted = true;
            const y = contentY + (down ? height - 1 : 1);
            const edge = indexAt(1, y);
            const step = Math.max(1, Math.floor(height / Math.max(1, (currentItem?.height ?? height) + spacing)));
            const next = edge >= 0 && (down ? edge > currentIndex : edge < currentIndex)
                       ? edge : currentIndex + (down ? step : -step);
            currentIndex = Math.max(0, Math.min(count - 1, next));
            positionViewAtIndex(currentIndex, down ? ListView.Beginning : ListView.End);
        } else {
            view.otherKey(event);
        }
    }
}
