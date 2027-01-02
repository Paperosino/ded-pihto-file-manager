pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls

ScrollView {
    // Reset only for new content or a new dialog session, never on resize.
    function rewind(): void {
        const viewport = contentItem;
        if (viewport instanceof Flickable) {
            viewport.cancelFlick();
            viewport.contentX = viewport.originX;
            viewport.contentY = viewport.originY;
        }
    }
}
