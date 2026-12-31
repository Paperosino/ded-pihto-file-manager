pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Templates as Controls

// Bind popup.popupType to placement before opening. Never synthesize a popup.
QtObject {
    id: policy
    required property Controls.Popup popup
    property int placement: Controls.Popup.Item
    readonly property Item surface: placement === Controls.Popup.Item
        && popup && popup.popupType === Controls.Popup.Item && popup.visible
        ? popup.contentItem : null

    function localSurface(anchor: Item): Item {
        if (!surface || !anchor || !anchor.Window.window
            || anchor.Window.window !== surface.Window.window)
            return null
        return surface
    }
}
