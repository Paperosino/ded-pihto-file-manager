pragma ComponentBehavior: Bound
import QtQuick
import Hics.Files 1.0
Text {
    required property string symbol
    text: symbol
    font.family: Theme.symbolFamily
    font.pixelSize: Theme.scaled(24)
    font.variableAxes: ({ "FILL": 0, "wght": 400, "GRAD": -25, "opsz": 24 })
    // Qt rasterises curves at the window DPR. Cache a live layer only on
    // accelerated backends. The software renderer paints the glyph directly.
    renderType: Text.CurveRendering
    layer.enabled: visible && GraphicsInfo.api !== GraphicsInfo.Software && width > 0 && height > 0
    layer.textureSize: Qt.size(Math.ceil(width * Screen.devicePixelRatio),
                               Math.ceil(height * Screen.devicePixelRatio))
    antialiasing: true
    textFormat: Text.PlainText
    color: Theme.mOnSurface
    horizontalAlignment: Text.AlignHCenter
    verticalAlignment: Text.AlignVCenter
    Accessible.ignored: true
}
