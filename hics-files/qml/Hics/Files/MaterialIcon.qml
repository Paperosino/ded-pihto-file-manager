pragma ComponentBehavior: Bound
import QtQuick
import Hics.Files 1.0
Text {
    required property string symbol
    text: symbol
    font.family: Theme.symbolFamily
    font.pixelSize: Theme.scaled(24)
    font.variableAxes: ({ "FILL": 0, "wght": 400, "GRAD": -25, "opsz": 24 })
    renderType: Text.CurveRendering
    antialiasing: true
    textFormat: Text.PlainText
    color: Theme.mOnSurface
    horizontalAlignment: Text.AlignHCenter
    verticalAlignment: Text.AlignVCenter
    Accessible.ignored: true
}
