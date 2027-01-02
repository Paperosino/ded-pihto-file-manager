pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import Hics.Files 1.0

// Keep the natural width until the action row runs out of space.
// Leave room for the glyph and at least one character when wrapping.
ToolbarButton {
    wrapText: true
    Layout.minimumHeight: Theme.touchTargetSize
    Layout.fillWidth: true
    Layout.minimumWidth: Math.min(implicitWidth, Math.max(Theme.touchTargetSize,
        leftPadding + rightPadding + font.pixelSize + (symbol ? Theme.iconStandard + Theme.small : 0)))
    Layout.maximumWidth: implicitWidth
}
